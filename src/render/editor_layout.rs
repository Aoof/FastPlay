//! Editor-view geometry: where the top bar, preview stage, properties panel,
//! player controls and timeline sit for a given client size and display scale.
//!
//! Pure integer math, no GDI or COM. All metrics are authored in logical
//! pixels (96 DPI) and multiplied by the display scale, so the same layout is
//! correct on a 100% monitor and a 200% one. The layout is recomputed from the
//! live client size and DPI every tick, which is what makes it follow the
//! window across monitors (`WM_DPICHANGED` changes both).

use super::Rect;

/// DPI Windows reports for a 100% display.
pub const BASE_DPI: u32 = 96;

const TOP_BAR_H: i32 = 48;
const PANEL_W: i32 = 280;
const CONTROLS_H: i32 = 44;
const TOOLBAR_H: i32 = 36;
const RULER_H: i32 = 20;
const TRACK_H: i32 = 56;
const GAP: i32 = 8;
/// Below this logical client width the properties panel is dropped and its
/// controls move into the timeline toolbar.
const COMPACT_BELOW_W: i32 = 900;
/// The stage never shrinks below this (logical px) however small the window.
const MIN_STAGE_W: i32 = 160;
const MIN_STAGE_H: i32 = 90;

/// Display scale factor from a window DPI (`96` -> 1.0, `192` -> 2.0).
pub fn scale_from_dpi(dpi: u32) -> f32 {
    dpi.max(BASE_DPI) as f32 / BASE_DPI as f32
}

fn px(logical: i32, scale: f32) -> i32 {
    (logical as f32 * scale).round() as i32
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditorLayout {
    pub top_bar: Rect,
    /// Where the video is drawn.
    pub stage: Rect,
    /// Speed / Audio panel; `None` in the compact layout.
    pub panel: Option<Rect>,
    pub controls: Rect,
    pub toolbar: Rect,
    pub ruler: Rect,
    pub track: Rect,
    /// Gap between neighbouring regions, scaled.
    pub gap: i32,
    pub compact: bool,
}

impl EditorLayout {
    /// Total height of everything below the stage for `scale`.
    pub fn bottom_height(scale: f32) -> i32 {
        px(CONTROLS_H + TOOLBAR_H + RULER_H + TRACK_H + GAP * 3, scale)
    }

    pub fn compute(width: u32, height: u32, scale: f32) -> Self {
        let scale = scale.max(1.0);
        let w = width as i32;
        let h = height as i32;
        let gap = px(GAP, scale);
        let top_h = px(TOP_BAR_H, scale);
        let compact = (w as f32 / scale) < COMPACT_BELOW_W as f32;

        let track_h = px(TRACK_H, scale);
        let ruler_h = px(RULER_H, scale);
        let toolbar_h = px(TOOLBAR_H, scale);
        let controls_h = px(CONTROLS_H, scale);

        // Stack the bottom area upwards from the window's bottom edge.
        let track_bottom = h - gap;
        let track = Rect::new(gap, track_bottom - track_h, w - gap, track_bottom);
        let ruler = Rect::new(gap, track.top - ruler_h, w - gap, track.top);
        let toolbar = Rect::new(gap, ruler.top - toolbar_h, w - gap, ruler.top);
        let controls = Rect::new(
            gap,
            toolbar.top - gap - controls_h,
            w - gap,
            toolbar.top - gap,
        );

        let panel_w = if compact { 0 } else { px(PANEL_W, scale) };
        let area_top = top_h;
        let area_bottom = controls.top - gap;
        let area_right = if compact { w } else { w - panel_w - gap };

        let min_w = px(MIN_STAGE_W, scale);
        let min_h = px(MIN_STAGE_H, scale);
        // Very small windows: keep a usable stage even if it overlaps the
        // bottom area rather than collapsing to nothing.
        let stage_bottom = area_bottom.max(area_top + min_h);
        let stage_right = area_right.max(min_w);
        let stage = Rect::new(0, area_top, stage_right.min(w.max(min_w)), stage_bottom);

        let panel = (!compact).then(|| Rect::new(stage.right + gap, area_top, w, stage_bottom));

        Self {
            top_bar: Rect::new(0, 0, w, top_h),
            stage,
            panel,
            controls,
            toolbar,
            ruler,
            track,
            gap,
            compact,
        }
    }
}

/// Largest size with the video's aspect ratio that fits `max_w` x `max_h`
/// (client pixels) while leaving room for the editor chrome at `scale`.
/// Used to grow the window on entering the editor so it fills the screen's
/// width or height, whichever the video's aspect ratio hits first.
pub fn fit_window_client_size(
    video_w: u32,
    video_h: u32,
    max_w: u32,
    max_h: u32,
    scale: f32,
) -> (u32, u32) {
    let scale = scale.max(1.0);
    if video_w == 0 || video_h == 0 {
        return (max_w, max_h);
    }
    let gap = px(GAP, scale);
    let chrome_h = px(TOP_BAR_H, scale) + EditorLayout::bottom_height(scale);
    let panel_w = px(PANEL_W, scale) + gap;
    let stage_max_w = (max_w as i32 - panel_w).max(px(MIN_STAGE_W, scale));
    let stage_max_h = (max_h as i32 - chrome_h).max(px(MIN_STAGE_H, scale));
    let aspect = video_w as f64 / video_h as f64;
    let (stage_w, stage_h) = if stage_max_w as f64 / stage_max_h as f64 > aspect {
        ((stage_max_h as f64 * aspect).round() as i32, stage_max_h)
    } else {
        (stage_max_w, (stage_max_w as f64 / aspect).round() as i32)
    };
    let width = (stage_w + panel_w).min(max_w as i32).max(1) as u32;
    let height = (stage_h + chrome_h).min(max_h as i32).max(1) as u32;
    (width, height)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn disjoint(a: &Rect, b: &Rect) -> bool {
        a.right <= b.left || b.right <= a.left || a.bottom <= b.top || b.bottom <= a.top
    }

    #[test]
    fn scale_follows_dpi_and_never_drops_below_one() {
        assert_eq!(scale_from_dpi(96), 1.0);
        assert_eq!(scale_from_dpi(144), 1.5);
        assert_eq!(scale_from_dpi(192), 2.0);
        assert_eq!(scale_from_dpi(0), 1.0);
    }

    #[test]
    fn regions_do_not_overlap_in_the_wide_layout() {
        let l = EditorLayout::compute(1280, 800, 1.0);
        assert!(!l.compact);
        let panel = l.panel.unwrap();
        let rects = [
            l.top_bar, l.stage, panel, l.controls, l.toolbar, l.ruler, l.track,
        ];
        for (i, a) in rects.iter().enumerate() {
            for b in &rects[i + 1..] {
                assert!(disjoint(a, b), "{a:?} overlaps {b:?}");
            }
        }
        assert_eq!(panel.right, 1280);
        assert_eq!(l.track.bottom, 800 - l.gap);
    }

    #[test]
    fn metrics_double_at_200_percent() {
        let one = EditorLayout::compute(1280, 800, 1.0);
        let two = EditorLayout::compute(2560, 1600, 2.0);
        assert_eq!(two.top_bar.height(), one.top_bar.height() * 2);
        assert_eq!(two.track.height(), one.track.height() * 2);
        assert_eq!(two.panel.unwrap().width(), one.panel.unwrap().width() * 2);
        assert_eq!(two.stage.width(), one.stage.width() * 2);
        assert_eq!(two.stage.height(), one.stage.height() * 2);
    }

    #[test]
    fn same_pixel_window_gets_bigger_chrome_at_higher_dpi() {
        let a = EditorLayout::compute(1600, 900, 1.0);
        let b = EditorLayout::compute(1600, 900, 1.5);
        assert!(b.top_bar.height() > a.top_bar.height());
        assert!(b.stage.width() < a.stage.width());
        assert!(b.stage.height() < a.stage.height());
    }

    #[test]
    fn compact_threshold_is_in_logical_pixels() {
        // 1000 physical px at 150% is ~667 logical: compact.
        assert!(EditorLayout::compute(1000, 700, 1.5).compact);
        // The same 1000 px at 100% is wide enough for the panel.
        assert!(!EditorLayout::compute(1000, 700, 1.0).compact);
        let c = EditorLayout::compute(800, 600, 1.0);
        assert!(c.compact && c.panel.is_none());
        assert_eq!(c.stage.right, 800);
    }

    #[test]
    fn stage_survives_tiny_windows() {
        let l = EditorLayout::compute(300, 200, 1.0);
        assert!(l.stage.width() >= MIN_STAGE_W.min(300));
        assert!(l.stage.height() >= MIN_STAGE_H);
    }

    #[test]
    fn window_fit_fills_height_for_wide_screens_and_width_for_tall_video() {
        // 16:9 video on a 1920x1080 area: height-limited.
        let (w, h) = fit_window_client_size(1920, 1080, 1920, 1080, 1.0);
        assert!(h <= 1080 && w <= 1920);
        assert_eq!(h, 1080);
        assert!(w < 1920);
        // Portrait video: still height-limited, much narrower.
        let (pw, ph) = fit_window_client_size(1080, 1920, 1920, 1080, 1.0);
        assert_eq!(ph, 1080);
        assert!(pw < w);
        // Ultra-wide video on a narrow area: width-limited.
        let (ww, wh) = fit_window_client_size(3840, 800, 1200, 1080, 1.0);
        assert_eq!(ww, 1200);
        assert!(wh < 1080);
    }

    #[test]
    fn window_fit_stage_matches_video_aspect() {
        let (w, h) = fit_window_client_size(1920, 1080, 1700, 1000, 1.0);
        let l = EditorLayout::compute(w, h, 1.0);
        let ratio = l.stage.width() as f64 / l.stage.height() as f64;
        assert!((ratio - 16.0 / 9.0).abs() < 0.03, "stage ratio {ratio}");
    }
}
