//! Fast, lossless export of a marked media range through FFmpeg stream copy.
//!
//! Export is deliberately independent of playback. The caller owns the worker
//! thread and completion routing; this module only validates/plans/runs one
//! file operation.

use std::{
    ffi::OsString,
    fs,
    path::{Path, PathBuf},
    process::Stdio,
    sync::atomic::{AtomicU64, Ordering},
    time::Duration,
};

use super::ffmpeg_tools::{self, hidden_command};

static TEMP_SEQUENCE: AtomicU64 = AtomicU64::new(0);

/// Edits applied on top of the trim: playback speed and audio removal.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ExportOptions {
    /// Output speed multiplier (1.0 = unchanged).
    pub speed: f64,
    /// Drop the audio track.
    pub mute: bool,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            speed: 1.0,
            mute: false,
        }
    }
}

impl ExportOptions {
    pub fn changes_speed(&self) -> bool {
        (self.speed - 1.0).abs() >= 0.01
    }

    /// Filename tag such as `2x`, `0.5x` or `muted`, joined with `_`.
    fn filename_suffix(&self) -> String {
        let mut parts = Vec::new();
        if self.changes_speed() {
            parts.push(format!("{}x", format_number(self.speed)));
        }
        if self.mute {
            parts.push("muted".to_string());
        }
        if parts.is_empty() {
            String::new()
        } else {
            format!("_{}", parts.join("_"))
        }
    }
}

/// Up to three decimals, without trailing zeros (`2`, `1.5`, `0.25`).
fn format_number(value: f64) -> String {
    let text = format!("{value:.3}");
    text.trim_end_matches('0').trim_end_matches('.').to_string()
}

#[derive(Clone, Debug, PartialEq)]
pub struct ExportRange {
    pub source: PathBuf,
    pub start: Duration,
    pub end: Duration,
    pub options: ExportOptions,
}

impl ExportRange {
    pub fn new(
        source: impl Into<PathBuf>,
        start: Option<Duration>,
        end: Option<Duration>,
    ) -> Result<Self, &'static str> {
        let start = start.ok_or("Set In and Out points before exporting.")?;
        let end = end.ok_or("Set In and Out points before exporting.")?;
        if end <= start {
            return Err("Out point must be after the In point.");
        }
        Ok(Self {
            source: source.into(),
            start,
            end,
            options: ExportOptions::default(),
        })
    }

    pub fn with_options(mut self, options: ExportOptions) -> Self {
        self.options = options;
        self
    }

    pub fn duration(&self) -> Duration {
        self.end - self.start
    }
}

pub fn suggested_filename(
    source: &Path,
    start: Duration,
    end: Duration,
    options: &ExportOptions,
) -> String {
    let stem = source
        .file_stem()
        .and_then(|value| value.to_str())
        .filter(|value| !value.is_empty())
        .unwrap_or("clip");
    format!(
        "{stem}_clip_{}-{}{}.mp4",
        filename_timestamp(start),
        filename_timestamp(end),
        options.filename_suffix()
    )
}

fn filename_timestamp(value: Duration) -> String {
    let total_seconds = value.as_secs();
    let hours = total_seconds / 3600;
    let minutes = (total_seconds % 3600) / 60;
    let seconds = total_seconds % 60;
    if hours > 0 {
        format!("{hours:02}h{minutes:02}m{seconds:02}s")
    } else {
        format!("{minutes:02}m{seconds:02}s")
    }
}

fn ffmpeg_timestamp(value: Duration) -> String {
    format!("{}.{:06}", value.as_secs(), value.subsec_micros())
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ExportStrategy {
    StreamCopy,
    AccurateTranscode,
}

pub fn ffmpeg_arguments(
    range: &ExportRange,
    temporary: &Path,
    strategy: ExportStrategy,
) -> Vec<OsString> {
    let options = range.options;
    // Changing speed re-times every frame, so it can never be a stream copy.
    let strategy = if options.changes_speed() {
        ExportStrategy::AccurateTranscode
    } else {
        strategy
    };
    // `-t` is an input option so it measures the *source* range; as an output
    // option it would be applied after the speed filters and cut slow-motion
    // exports short.
    let mut args: Vec<OsString> = vec![
        "-hide_banner".into(),
        "-loglevel".into(),
        "error".into(),
        "-nostdin".into(),
        "-ss".into(),
        ffmpeg_timestamp(range.start).into(),
        "-t".into(),
        ffmpeg_timestamp(range.duration()).into(),
        "-i".into(),
        range.source.as_os_str().to_owned(),
        "-map".into(),
        "0:v?".into(),
    ];
    if options.mute {
        args.push("-an".into());
    } else {
        args.extend(["-map".into(), "0:a?".into()]);
    }
    args.extend([
        "-map_metadata".into(),
        "0".into(),
        "-avoid_negative_ts".into(),
        "make_zero".into(),
        "-fflags".into(),
        "+genpts".into(),
    ]);
    if options.changes_speed() {
        args.extend([
            "-filter:v".into(),
            format!("setpts=PTS/{}", format_number(options.speed)).into(),
        ]);
        if !options.mute {
            args.extend(["-filter:a".into(), atempo_chain(options.speed).into()]);
        }
    }
    match strategy {
        ExportStrategy::StreamCopy => args.extend(["-c".into(), "copy".into()]),
        ExportStrategy::AccurateTranscode => {
            args.extend([
                "-c:v".into(),
                "libx264".into(),
                "-preset".into(),
                "veryfast".into(),
                "-crf".into(),
                "18".into(),
            ]);
            if !options.mute {
                args.extend(["-c:a".into(), "aac".into(), "-b:a".into(), "192k".into()]);
            }
            args.extend(["-movflags".into(), "+faststart".into()]);
        }
    }
    args.extend(["-y".into(), temporary.as_os_str().to_owned()]);
    args
}

/// `atempo` only accepts 0.5–2.0 per instance, so chain instances to reach
/// other speeds (0.25× → `atempo=0.5,atempo=0.5`).
fn atempo_chain(speed: f64) -> String {
    let mut remaining = speed.clamp(0.1, 16.0);
    let mut stages = Vec::new();
    while remaining > 2.0 {
        stages.push(2.0);
        remaining /= 2.0;
    }
    while remaining < 0.5 {
        stages.push(0.5);
        remaining /= 0.5;
    }
    stages.push(remaining);
    stages
        .iter()
        .map(|stage| format!("atempo={}", format_number(*stage)))
        .collect::<Vec<_>>()
        .join(",")
}

pub fn export_range(range: &ExportRange, destination: &Path) -> Result<(), String> {
    if same_file_path(&range.source, destination) {
        return Err("Choose a different filename from the source media.".into());
    }
    if destination.exists() {
        return Err("That file already exists. Choose a new filename.".into());
    }
    if !destination
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| value.eq_ignore_ascii_case("mp4"))
    {
        return Err("Export clips must use the .mp4 filename extension.".into());
    }
    let parent = destination
        .parent()
        .filter(|path| !path.as_os_str().is_empty())
        .unwrap_or_else(|| Path::new("."));
    if !parent.exists() {
        return Err("The selected export folder no longer exists.".into());
    }

    let temporary = temporary_path(destination);
    let ffmpeg = ffmpeg_tools::locate(ffmpeg_tools::FFMPEG).ok_or_else(|| {
        "FFmpeg was not found. Press Enter in edit mode to install it.".to_string()
    })?;
    let strategy = choose_strategy(range);
    let output = hidden_command(&ffmpeg)
        .args(ffmpeg_arguments(range, &temporary, strategy))
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::piped())
        .output()
        .map_err(|error| format!("Could not start FFmpeg: {error}"));

    let result = match output {
        Ok(output) if output.status.success() => fs::rename(&temporary, destination)
            .map_err(|error| format!("Could not finalize the exported clip: {error}")),
        Ok(output) => {
            let detail = String::from_utf8_lossy(&output.stderr)
                .lines()
                .last()
                .unwrap_or("FFmpeg could not copy this media range")
                .trim()
                .to_string();
            Err(format!("Clip export failed: {detail}"))
        }
        Err(error) => Err(error),
    };

    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

fn choose_strategy(range: &ExportRange) -> ExportStrategy {
    if range.options.changes_speed() {
        return ExportStrategy::AccurateTranscode;
    }
    let mp4_family = range
        .source
        .extension()
        .and_then(|value| value.to_str())
        .is_some_and(|value| matches!(value.to_ascii_lowercase().as_str(), "mp4" | "mov" | "m4v"));
    if !mp4_family || range.start == Duration::ZERO {
        return if mp4_family && range.start == Duration::ZERO {
            ExportStrategy::StreamCopy
        } else {
            ExportStrategy::AccurateTranscode
        };
    }
    if in_point_is_keyframe(range) {
        ExportStrategy::StreamCopy
    } else {
        ExportStrategy::AccurateTranscode
    }
}

fn in_point_is_keyframe(range: &ExportRange) -> bool {
    let Some(ffprobe) = ffmpeg_tools::locate(ffmpeg_tools::FFPROBE) else {
        return false;
    };
    let interval = format!("{}%+0.250000", ffmpeg_timestamp(range.start));
    let output = hidden_command(&ffprobe)
        .args([
            OsString::from("-v"),
            OsString::from("error"),
            OsString::from("-select_streams"),
            OsString::from("v:0"),
            OsString::from("-skip_frame"),
            OsString::from("nokey"),
            OsString::from("-read_intervals"),
            interval.into(),
            OsString::from("-show_entries"),
            OsString::from("frame=best_effort_timestamp_time"),
            OsString::from("-of"),
            OsString::from("default=noprint_wrappers=1:nokey=1"),
            range.source.as_os_str().to_owned(),
        ])
        .stdin(Stdio::null())
        .output();
    let Ok(output) = output else {
        return false;
    };
    if !output.status.success() {
        return false;
    }
    String::from_utf8_lossy(&output.stdout)
        .lines()
        .filter_map(|line| line.trim().parse::<f64>().ok())
        .any(|timestamp| (timestamp - range.start.as_secs_f64()).abs() <= 0.050)
}

fn temporary_path(destination: &Path) -> PathBuf {
    let parent = destination.parent().unwrap_or_else(|| Path::new("."));
    let stem = destination
        .file_stem()
        .and_then(|value| value.to_str())
        .unwrap_or("clip");
    let extension = destination
        .extension()
        .and_then(|value| value.to_str())
        .unwrap_or("mp4");
    let sequence = TEMP_SEQUENCE.fetch_add(1, Ordering::Relaxed);
    parent.join(format!(
        ".{stem}.fastplay-part-{}-{sequence}.{extension}",
        std::process::id()
    ))
}

fn same_file_path(left: &Path, right: &Path) -> bool {
    let absolute = |path: &Path| {
        if path.is_absolute() {
            path.to_path_buf()
        } else {
            std::env::current_dir().unwrap_or_default().join(path)
        }
    };
    absolute(left)
        .to_string_lossy()
        .eq_ignore_ascii_case(&absolute(right).to_string_lossy())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seconds(value: u64) -> Duration {
        Duration::from_secs(value)
    }

    #[test]
    fn range_requires_both_marks_and_strict_order() {
        assert!(ExportRange::new("a.mp4", None, Some(seconds(2))).is_err());
        assert!(ExportRange::new("a.mp4", Some(seconds(1)), None).is_err());
        assert!(ExportRange::new("a.mp4", Some(seconds(2)), Some(seconds(2))).is_err());
        assert!(ExportRange::new("a.mp4", Some(seconds(3)), Some(seconds(2))).is_err());
        assert!(ExportRange::new("a.mp4", Some(seconds(1)), Some(seconds(2))).is_ok());
    }

    #[test]
    fn filename_keeps_source_container_and_formats_marks() {
        assert_eq!(
            suggested_filename(
                Path::new("video.mp4"),
                seconds(32),
                seconds(47),
                &ExportOptions::default()
            ),
            "video_clip_00m32s-00m47s.mp4"
        );
        assert_eq!(
            suggested_filename(
                Path::new("review.mkv"),
                seconds(3661),
                seconds(3723),
                &ExportOptions::default()
            ),
            "review_clip_01h01m01s-01h02m03s.mp4"
        );
    }

    #[test]
    fn filename_tags_speed_and_mute() {
        let name = |speed, mute| {
            suggested_filename(
                Path::new("v.mp4"),
                seconds(1),
                seconds(2),
                &ExportOptions { speed, mute },
            )
        };
        assert_eq!(name(2.0, false), "v_clip_00m01s-00m02s_2x.mp4");
        assert_eq!(name(0.5, true), "v_clip_00m01s-00m02s_0.5x_muted.mp4");
        assert_eq!(name(1.0, true), "v_clip_00m01s-00m02s_muted.mp4");
    }

    #[test]
    fn ffmpeg_timestamps_preserve_microseconds() {
        assert_eq!(
            ffmpeg_timestamp(Duration::new(32, 123_456_789)),
            "32.123456"
        );
    }

    #[test]
    fn command_uses_input_seek_stream_copy_and_duration() {
        let range = ExportRange::new(
            "source.mp4",
            Some(Duration::from_millis(1_250)),
            Some(Duration::from_millis(3_750)),
        )
        .unwrap();
        let args = ffmpeg_arguments(&range, Path::new("part.mp4"), ExportStrategy::StreamCopy);
        let args: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.windows(2).any(|pair| pair == ["-ss", "1.250000"]));
        assert!(args.windows(2).any(|pair| pair == ["-t", "2.500000"]));
        assert!(args.windows(2).any(|pair| pair == ["-c", "copy"]));
        assert_eq!(args.last().map(String::as_str), Some("part.mp4"));
    }

    #[test]
    fn accurate_strategy_uses_fast_high_quality_h264_and_aac() {
        let range = ExportRange::new("source.mkv", Some(seconds(1)), Some(seconds(2))).unwrap();
        assert_eq!(choose_strategy(&range), ExportStrategy::AccurateTranscode);
        let args = ffmpeg_arguments(
            &range,
            Path::new("part.mp4"),
            ExportStrategy::AccurateTranscode,
        );
        let args: Vec<String> = args
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect();
        assert!(args.windows(2).any(|pair| pair == ["-c:v", "libx264"]));
        assert!(args.windows(2).any(|pair| pair == ["-c:a", "aac"]));
        assert!(!args.windows(2).any(|pair| pair == ["-c", "copy"]));
    }

    #[test]
    fn mp4_range_from_start_is_safe_to_stream_copy() {
        let range = ExportRange::new("source.mp4", Some(Duration::ZERO), Some(seconds(2))).unwrap();
        assert_eq!(choose_strategy(&range), ExportStrategy::StreamCopy);
    }

    #[test]
    fn source_cannot_be_export_destination() {
        assert!(same_file_path(
            Path::new(r"C:\Videos\Clip.mp4"),
            Path::new(r"c:\videos\clip.mp4")
        ));
    }

    #[test]
    fn temporary_file_stays_beside_destination_and_keeps_extension() {
        let destination = Path::new(r"C:\Videos\clip.mp4");
        let temporary = temporary_path(destination);
        assert_eq!(temporary.parent(), destination.parent());
        assert_eq!(
            temporary.extension().and_then(|value| value.to_str()),
            Some("mp4")
        );
        assert!(temporary
            .file_name()
            .unwrap()
            .to_string_lossy()
            .contains("fastplay-part"));
    }

    fn args_for(source: &str, options: ExportOptions) -> Vec<String> {
        let range = ExportRange::new(source, Some(seconds(1)), Some(seconds(3)))
            .unwrap()
            .with_options(options);
        let strategy = choose_strategy(&range);
        ffmpeg_arguments(&range, Path::new("part.mp4"), strategy)
            .iter()
            .map(|arg| arg.to_string_lossy().into_owned())
            .collect()
    }

    fn has_pair(args: &[String], a: &str, b: &str) -> bool {
        args.windows(2).any(|pair| pair == [a, b])
    }

    #[test]
    fn atempo_chain_stays_within_ffmpeg_limits() {
        assert_eq!(atempo_chain(2.0), "atempo=2");
        assert_eq!(atempo_chain(1.5), "atempo=1.5");
        assert_eq!(atempo_chain(0.5), "atempo=0.5");
        assert_eq!(atempo_chain(0.25), "atempo=0.5,atempo=0.5");
        assert_eq!(atempo_chain(4.0), "atempo=2,atempo=2");
    }

    #[test]
    fn speed_forces_transcode_and_retimes_video_and_audio() {
        let args = args_for(
            "a.mp4",
            ExportOptions {
                speed: 2.0,
                mute: false,
            },
        );
        assert!(has_pair(&args, "-filter:v", "setpts=PTS/2"));
        assert!(has_pair(&args, "-filter:a", "atempo=2"));
        assert!(has_pair(&args, "-c:v", "libx264"));
        assert!(!has_pair(&args, "-c", "copy"));
    }

    #[test]
    fn slow_motion_keeps_input_duration_limit_before_the_input() {
        let args = args_for(
            "a.mp4",
            ExportOptions {
                speed: 0.5,
                mute: false,
            },
        );
        let t = args.iter().position(|a| a == "-t").unwrap();
        let i = args.iter().position(|a| a == "-i").unwrap();
        assert!(t < i, "-t must be an input option");
        assert!(has_pair(&args, "-filter:v", "setpts=PTS/0.5"));
        assert!(has_pair(&args, "-filter:a", "atempo=0.5"));
    }

    #[test]
    fn mute_drops_audio_but_can_still_stream_copy() {
        let args = args_for(
            "a.mp4",
            ExportOptions {
                speed: 1.0,
                mute: true,
            },
        );
        assert!(args.iter().any(|a| a == "-an"));
        assert!(!has_pair(&args, "-map", "0:a?"));
        assert!(has_pair(&args, "-map", "0:v?"));
        // Mid-file cut on an mp4 without ffprobe keyframe confirmation may
        // transcode, but must never carry an audio encoder or filter.
        assert!(!has_pair(&args, "-c:a", "aac"));
        assert!(!args.iter().any(|a| a == "-filter:a"));
    }

    #[test]
    fn muted_speed_change_has_no_audio_filter() {
        let args = args_for(
            "a.mp4",
            ExportOptions {
                speed: 1.5,
                mute: true,
            },
        );
        assert!(args.iter().any(|a| a == "-an"));
        assert!(!args.iter().any(|a| a == "-filter:a"));
        assert!(has_pair(&args, "-filter:v", "setpts=PTS/1.5"));
    }

    #[test]
    fn default_options_keep_original_arguments() {
        let args = args_for("a.mp4", ExportOptions::default());
        assert!(has_pair(&args, "-map", "0:a?"));
        assert!(!args.iter().any(|a| a.starts_with("-filter")));
        assert!(!args.iter().any(|a| a == "-an"));
    }

    /// Runs real FFmpeg against the repo's sample clip. Skipped when FFmpeg or
    /// the sample is unavailable.
    #[test]
    fn exports_trim_speed_and_mute_with_real_ffmpeg() {
        let sample = Path::new(env!("CARGO_MANIFEST_DIR")).join("validation/m5-smoke.mp4");
        let (Some(_), Some(ffprobe)) = (
            ffmpeg_tools::locate(ffmpeg_tools::FFMPEG),
            ffmpeg_tools::locate(ffmpeg_tools::FFPROBE),
        ) else {
            return;
        };
        if !sample.is_file() {
            return;
        }
        let probe = |path: &Path, entry: &str, select: &str| -> String {
            let output = hidden_command(&ffprobe)
                .args([
                    "-v",
                    "error",
                    "-select_streams",
                    select,
                    "-show_entries",
                    entry,
                ])
                .args(["-of", "default=noprint_wrappers=1:nokey=1"])
                .arg(path)
                .output()
                .unwrap();
            String::from_utf8_lossy(&output.stdout).trim().to_string()
        };
        let dir = std::env::temp_dir().join(format!("fastplay-export-test-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let total: f64 = probe(&sample, "format=duration", "v:0")
            .lines()
            .next()
            .and_then(|line| line.parse().ok())
            .expect("sample duration");
        assert!(total > 2.0, "sample too short: {total}");
        let end = Duration::from_secs_f64(total.min(4.0));
        let run = |name: &str, options: ExportOptions| -> PathBuf {
            let range = ExportRange::new(&sample, Some(Duration::ZERO), Some(end))
                .unwrap()
                .with_options(options);
            let destination = dir.join(name);
            export_range(&range, &destination).expect(name);
            destination
        };
        let length =
            |path: &Path| -> f64 { probe(path, "format=duration", "v:0").parse().unwrap() };
        let plain = run("plain.mp4", ExportOptions::default());
        let fast = run(
            "fast.mp4",
            ExportOptions {
                speed: 2.0,
                mute: false,
            },
        );
        let muted = run(
            "muted.mp4",
            ExportOptions {
                speed: 1.0,
                mute: true,
            },
        );
        let source_has_audio = !probe(&sample, "stream=codec_type", "a").is_empty();
        let expected = end.as_secs_f64();
        assert!(
            (length(&plain) - expected).abs() < 0.6,
            "plain {}",
            length(&plain)
        );
        assert!(
            (length(&fast) - expected / 2.0).abs() < 0.6,
            "fast {}",
            length(&fast)
        );
        assert!(
            probe(&muted, "stream=codec_type", "a").is_empty(),
            "muted has audio"
        );
        assert!(!probe(&muted, "stream=codec_type", "v").is_empty());
        if source_has_audio {
            assert!(!probe(&plain, "stream=codec_type", "a").is_empty());
            assert!(!probe(&fast, "stream=codec_type", "a").is_empty());
        }
        let _ = fs::remove_dir_all(dir);
    }
}
