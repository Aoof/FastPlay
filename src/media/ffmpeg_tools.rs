//! Locating, and when necessary installing, the `ffmpeg`/`ffprobe` command-line
//! tools used by clip export.
//!
//! This is independent of the linked FFmpeg libraries used for playback. The
//! caller owns the worker thread: [`install`] blocks while it runs.

use std::{
    ffi::OsString,
    fs,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WINGET_PACKAGE_ID: &str = "Gyan.FFmpeg";
/// Fallback when winget is unavailable: gyan.dev's "essentials" release build.
const FALLBACK_ZIP_URL: &str = "https://www.gyan.dev/ffmpeg/builds/ffmpeg-release-essentials.zip";

pub const FFMPEG: &str = "ffmpeg.exe";
pub const FFPROBE: &str = "ffprobe.exe";

pub(crate) fn hidden_command(program: &Path) -> Command {
    let mut command = Command::new(program);
    command.creation_flags(CREATE_NO_WINDOW);
    command
}

/// Find `name` (`ffmpeg.exe` or `ffprobe.exe`) on disk. Returns a path only if
/// the file exists.
pub fn locate(name: &str) -> Option<PathBuf> {
    if name == FFMPEG {
        if let Some(path) = std::env::var_os("FASTPLAY_FFMPEG_PATH").map(PathBuf::from) {
            if path.is_file() {
                return Some(path);
            }
        }
    }
    find_in_dirs(name, &search_dirs())
}

/// Whether the export tools are ready to use.
pub fn is_available() -> bool {
    locate(FFMPEG).is_some()
}

fn find_in_dirs(name: &str, dirs: &[PathBuf]) -> Option<PathBuf> {
    dirs.iter()
        .map(|dir| dir.join(name))
        .find(|candidate| candidate.is_file())
}

/// Directories searched in priority order: beside FastPlay, the user's PATH,
/// then the places package managers and our own installer put the tools. The
/// package-manager folders matter right after a winget install, when this
/// process's PATH has not been refreshed yet.
fn search_dirs() -> Vec<PathBuf> {
    let mut dirs = Vec::new();
    if let Ok(executable) = std::env::current_exe() {
        if let Some(directory) = executable.parent() {
            dirs.push(directory.to_path_buf());
        }
    }
    if let Some(path) = std::env::var_os("PATH") {
        dirs.extend(std::env::split_paths(&path));
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA").map(PathBuf::from) {
        dirs.push(local.join("Microsoft").join("WinGet").join("Links"));
        dirs.extend(winget_package_bins(
            &local.join("Microsoft").join("WinGet").join("Packages"),
        ));
    }
    if let Some(data) = std::env::var_os("ProgramData").map(PathBuf::from) {
        dirs.push(data.join("chocolatey").join("bin"));
    }
    if let Some(profile) = std::env::var_os("USERPROFILE").map(PathBuf::from) {
        dirs.push(profile.join("scoop").join("shims"));
    }
    if let Some(managed) = managed_bin_dir() {
        dirs.push(managed);
    }
    dirs
}

/// `Packages\Gyan.FFmpeg*\ffmpeg-*\bin` folders left by a winget install.
fn winget_package_bins(packages: &Path) -> Vec<PathBuf> {
    let mut bins = Vec::new();
    let Ok(packages) = fs::read_dir(packages) else {
        return bins;
    };
    for package in packages.flatten() {
        let name = package.file_name().to_string_lossy().to_ascii_lowercase();
        if !name.starts_with("gyan.ffmpeg") {
            continue;
        }
        let Ok(builds) = fs::read_dir(package.path()) else {
            continue;
        };
        for build in builds.flatten() {
            let bin = build.path().join("bin");
            if bin.is_dir() {
                bins.push(bin);
            }
        }
    }
    bins
}

/// `%LOCALAPPDATA%\FastPlay\ffmpeg\bin`, where the fallback installer puts the tools.
pub fn managed_bin_dir() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .map(|local| local.join("FastPlay").join("ffmpeg").join("bin"))
}

/// Install FFmpeg for the current user and return the path to `ffmpeg.exe`.
/// Tries winget first, then a direct download. Blocks; run it off the UI thread.
pub fn install() -> Result<PathBuf, String> {
    let winget_error = match install_with_winget() {
        Ok(()) => {
            if let Some(path) = locate(FFMPEG) {
                return Ok(path);
            }
            "winget finished but ffmpeg.exe was not found".to_string()
        }
        Err(error) => error,
    };
    install_from_download().map_err(|download_error| {
        format!("Could not install FFmpeg (winget: {winget_error}; download: {download_error})")
    })
}

fn install_with_winget() -> Result<(), String> {
    let status = hidden_command(Path::new("winget.exe"))
        .args([
            "install",
            "-e",
            "--id",
            WINGET_PACKAGE_ID,
            "--scope",
            "user",
            "--silent",
            "--accept-package-agreements",
            "--accept-source-agreements",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map_err(|error| format!("winget unavailable: {error}"))?;
    if status.success() {
        Ok(())
    } else {
        Err(format!("winget exited with {status}"))
    }
}

fn system_tool(name: &str) -> PathBuf {
    let root = std::env::var_os("SystemRoot").unwrap_or_else(|| OsString::from(r"C:\Windows"));
    PathBuf::from(root).join("System32").join(name)
}

fn install_from_download() -> Result<PathBuf, String> {
    let bin_dir = managed_bin_dir().ok_or("LOCALAPPDATA is not set")?;
    let root = bin_dir
        .parent()
        .and_then(Path::parent)
        .ok_or("invalid install folder")?
        .to_path_buf();
    let staging = root.join("download");
    let _ = fs::remove_dir_all(&staging);
    fs::create_dir_all(&staging).map_err(|error| format!("cannot create {staging:?}: {error}"))?;
    let result = download_and_unpack(&staging, &bin_dir);
    let _ = fs::remove_dir_all(&staging);
    result?;
    locate(FFMPEG).ok_or_else(|| "ffmpeg.exe missing after download".to_string())
}

fn download_and_unpack(staging: &Path, bin_dir: &Path) -> Result<(), String> {
    let archive = staging.join("ffmpeg.zip");
    let status = hidden_command(&system_tool("curl.exe"))
        .args(["-L", "-f", "-s", "-S", "-o"])
        .arg(&archive)
        .arg(FALLBACK_ZIP_URL)
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("curl failed to start: {error}"))?;
    if !status.success() {
        return Err(format!("download failed ({status})"));
    }
    let extracted = staging.join("unpacked");
    fs::create_dir_all(&extracted).map_err(|error| error.to_string())?;
    // Windows' bundled bsdtar reads zip archives; GNU tar on PATH would not.
    let status = hidden_command(&system_tool("tar.exe"))
        .arg("-xf")
        .arg(&archive)
        .arg("-C")
        .arg(&extracted)
        .stdin(Stdio::null())
        .status()
        .map_err(|error| format!("tar failed to start: {error}"))?;
    if !status.success() {
        return Err(format!("unpacking failed ({status})"));
    }
    let source_bin = find_dir_containing(&extracted, FFMPEG, 3)
        .ok_or_else(|| "archive did not contain ffmpeg.exe".to_string())?;
    fs::create_dir_all(bin_dir).map_err(|error| error.to_string())?;
    for tool in [FFMPEG, FFPROBE] {
        let from = source_bin.join(tool);
        if from.is_file() {
            fs::copy(&from, bin_dir.join(tool))
                .map_err(|error| format!("cannot install {tool}: {error}"))?;
        }
    }
    Ok(())
}

fn find_dir_containing(root: &Path, file: &str, depth: u32) -> Option<PathBuf> {
    if root.join(file).is_file() {
        return Some(root.to_path_buf());
    }
    if depth == 0 {
        return None;
    }
    fs::read_dir(root)
        .ok()?
        .flatten()
        .filter(|entry| entry.path().is_dir())
        .find_map(|entry| find_dir_containing(&entry.path(), file, depth - 1))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static SEQ: AtomicU64 = AtomicU64::new(0);

    fn temp_dir(label: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!(
            "fastplay-ffmpeg-tools-{label}-{}-{}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn find_in_dirs_returns_first_existing_file_in_priority_order() {
        let first = temp_dir("first");
        let second = temp_dir("second");
        fs::write(second.join(FFMPEG), b"x").unwrap();
        let dirs = [first.clone(), second.clone()];
        assert_eq!(find_in_dirs(FFMPEG, &dirs), Some(second.join(FFMPEG)));
        fs::write(first.join(FFMPEG), b"x").unwrap();
        assert_eq!(find_in_dirs(FFMPEG, &dirs), Some(first.join(FFMPEG)));
        assert_eq!(find_in_dirs(FFPROBE, &dirs), None);
        let _ = fs::remove_dir_all(first);
        let _ = fs::remove_dir_all(second);
    }

    #[test]
    fn directories_do_not_count_as_tools() {
        let dir = temp_dir("dirs");
        fs::create_dir_all(dir.join(FFMPEG)).unwrap();
        assert_eq!(find_in_dirs(FFMPEG, std::slice::from_ref(&dir)), None);
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn winget_package_bins_finds_gyan_builds_only() {
        let packages = temp_dir("packages");
        let gyan = packages
            .join("Gyan.FFmpeg_Microsoft.Winget.Source_8wekyb3d8bbwe")
            .join("ffmpeg-7.1-full_build")
            .join("bin");
        let other = packages.join("Other.Tool_x").join("build").join("bin");
        fs::create_dir_all(&gyan).unwrap();
        fs::create_dir_all(&other).unwrap();
        assert_eq!(winget_package_bins(&packages), vec![gyan]);
        let _ = fs::remove_dir_all(packages);
    }

    #[test]
    fn find_dir_containing_searches_nested_folders() {
        let root = temp_dir("nested");
        let bin = root.join("ffmpeg-8.0-essentials_build").join("bin");
        fs::create_dir_all(&bin).unwrap();
        fs::write(bin.join(FFMPEG), b"x").unwrap();
        assert_eq!(find_dir_containing(&root, FFMPEG, 3), Some(bin));
        assert_eq!(find_dir_containing(&root, FFPROBE, 3), None);
        let _ = fs::remove_dir_all(root);
    }
}
