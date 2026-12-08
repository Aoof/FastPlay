//! The edit bar: a row of clickable controls drawn directly above the timeline
//! while edit mode is on.
//!
//! Everything here is pure layout and text: no GDI, no COM. The bar is part of
//! the timeline overlay bitmap (it is stacked on top of the timeline rows), so
//! hit testing works in the overlay's own coordinates and converts to client
//! coordinates through [`bar_top_client`].

use super::timeline::TIMELINE_HEIGHT_PX;

pub const EDIT_BAR_HEIGHT_PX: u32 = 40;
/// The timeline overlay quad sits this far above the bottom of the viewport
/// (see `timeline_quad_vertices`).
pub const OVERLAY_BOTTOM_LIFT_PX: i32 = 10;

const SIDE_MARGIN_PX: i32 = 12;
const GAP_PX: i32 = 6;
const GROUP_GAP_PX: i32 = 12;
const BUTTON_TOP_PX: i32 = 6;
const BUTTON_BOTTOM_PX: i32 = 34;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EditButton {
    SetIn,
    SetOut,
    SpeedDown,
    /// The speed readout; clicking it resets to 1×.
    SpeedReset,
    SpeedUp,
    Mute,
    Export,
    Done,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EditBarModel {
    /// Playback/export speed in hundredths (150 = 1.5×).
    pub speed_centi: u32,
    pub muted: bool,
    pub in_secs: Option<u64>,
    pub out_secs: Option<u64>,
    pub duration_secs: u64,
    pub hover: Option<EditButton>,
    pub exporting: bool,
}

/// A button's rectangle in bar-local pixels (`right`/`bottom` exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ButtonRect {
    pub button: EditButton,
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl ButtonRect {
    fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// Buttons laid out right-to-left from the bar's right edge, so the summary
/// text keeps whatever room is left on the left.
pub fn button_layout(width: u32) -> Vec<ButtonRect> {
    let widths: [(EditButton, i32, i32); 8] = [
        (EditButton::Done, 32, GROUP_GAP_PX),
        (EditButton::Export, 76, GROUP_GAP_PX),
        (EditButton::Mute, 60, GROUP_GAP_PX),
        (EditButton::SpeedUp, 28, GAP_PX),
        (EditButton::SpeedReset, 56, GAP_PX),
        (EditButton::SpeedDown, 28, GROUP_GAP_PX),
        (EditButton::SetOut, 44, GAP_PX),
        (EditButton::SetIn, 44, 0),
    ];
    let mut right = width as i32 - SIDE_MARGIN_PX;
    let mut rects = Vec::with_capacity(widths.len());
    for (button, button_width, gap_after) in widths {
        rects.push(ButtonRect {
            button,
            left: right - button_width,
            top: BUTTON_TOP_PX,
            right,
            bottom: BUTTON_BOTTOM_PX,
        });
        right -= button_width + gap_after;
    }
    rects
}

/// The button under a bar-local point, if any.
pub fn hit_test(width: u32, x: i32, y: i32) -> Option<EditButton> {
    button_layout(width)
        .into_iter()
        .find(|rect| rect.contains(x, y))
        .map(|rect| rect.button)
}

/// Client-space y of the bar's top edge for a viewport of `viewport_height`.
pub fn bar_top_client(viewport_height: u32) -> i32 {
    viewport_height as i32
        - OVERLAY_BOTTOM_LIFT_PX
        - (TIMELINE_HEIGHT_PX + EDIT_BAR_HEIGHT_PX) as i32
}

/// The button under a client-space point, if any.
pub fn hit_test_client(
    viewport_width: u32,
    viewport_height: u32,
    x: i32,
    y: i32,
) -> Option<EditButton> {
    hit_test(viewport_width, x, y - bar_top_client(viewport_height))
}

/// `150` → `1.5×`, `100` → `1×`, `25` → `0.25×`.
pub fn speed_label(centi: u32) -> String {
    let text = format!("{:.2}", centi as f64 / 100.0);
    format!(
        "{}\u{00D7}",
        text.trim_end_matches('0').trim_end_matches('.')
    )
}

pub fn button_label(model: &EditBarModel, button: EditButton) -> String {
    match button {
        EditButton::SetIn => "In".into(),
        EditButton::SetOut => "Out".into(),
        EditButton::SpeedDown => "\u{2212}".into(),
        EditButton::SpeedReset => speed_label(model.speed_centi),
        EditButton::SpeedUp => "+".into(),
        EditButton::Mute => if model.muted { "Muted" } else { "Mute" }.into(),
        EditButton::Export => if model.exporting {
            "Saving\u{2026}"
        } else {
            "Export"
        }
        .into(),
        EditButton::Done => "\u{2715}".into(),
    }
}

/// What the bar says on its left: the clip being kept and how long it will be
/// after the speed change, e.g. `00:12 \u{2192} 00:31  \u{00B7}  19s \u{2192} 12.7s`.
pub fn summary_text(model: &EditBarModel) -> String {
    let start = model.in_secs.unwrap_or(0);
    let end = model.out_secs.unwrap_or(model.duration_secs);
    if end <= start {
        return "Mark In and Out to trim".into();
    }
    let kept = (end - start) as f64;
    let result = kept / (model.speed_centi.max(1) as f64 / 100.0);
    let range = format!(
        "{} \u{2192} {}",
        super::timeline::format_timestamp(start),
        super::timeline::format_timestamp(end)
    );
    if model.speed_centi == 100 {
        format!("{range}  \u{00B7}  {}", format_length(kept))
    } else {
        format!(
            "{range}  \u{00B7}  {} \u{2192} {}",
            format_length(kept),
            format_length(result)
        )
    }
}

fn format_length(seconds: f64) -> String {
    if seconds >= 60.0 {
        format!(
            "{}m{:02}s",
            (seconds / 60.0) as u64,
            (seconds % 60.0) as u64
        )
    } else if seconds >= 10.0 {
        format!("{}s", seconds.round() as u64)
    } else {
        format!("{seconds:.1}s")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> EditBarModel {
        EditBarModel {
            speed_centi: 100,
            muted: false,
            in_secs: None,
            out_secs: None,
            duration_secs: 90,
            hover: None,
            exporting: false,
        }
    }

    #[test]
    fn buttons_fit_inside_the_narrowest_window_without_overlap() {
        let rects = button_layout(640);
        assert_eq!(rects.len(), 8);
        for rect in &rects {
            assert!(rect.left >= 0 && rect.right <= 640, "{rect:?}");
        }
        for pair in rects.windows(2) {
            // Laid out right to left, so each next rect ends left of the last.
            assert!(pair[1].right <= pair[0].left, "{pair:?}");
        }
        // The leftmost button leaves room for the summary text.
        assert!(rects.last().unwrap().left >= 180);
    }

    #[test]
    fn hit_test_finds_each_button_and_misses_gaps() {
        for rect in button_layout(800) {
            let (cx, cy) = ((rect.left + rect.right) / 2, (rect.top + rect.bottom) / 2);
            assert_eq!(hit_test(800, cx, cy), Some(rect.button));
        }
        assert_eq!(hit_test(800, 5, 20), None);
        let export = button_layout(800)
            .into_iter()
            .find(|r| r.button == EditButton::Export)
            .unwrap();
        assert_eq!(hit_test(800, export.left + 5, BUTTON_TOP_PX - 1), None);
    }

    #[test]
    fn client_hit_test_offsets_by_the_bar_position() {
        let top = bar_top_client(600);
        let done = button_layout(800)
            .into_iter()
            .find(|r| r.button == EditButton::Done)
            .unwrap();
        assert_eq!(
            hit_test_client(800, 600, done.left + 4, top + 20),
            Some(EditButton::Done)
        );
        assert_eq!(hit_test_client(800, 600, done.left + 4, top - 30), None);
    }

    #[test]
    fn speed_labels_trim_zeros() {
        assert_eq!(speed_label(100), "1\u{00D7}");
        assert_eq!(speed_label(150), "1.5\u{00D7}");
        assert_eq!(speed_label(25), "0.25\u{00D7}");
        assert_eq!(speed_label(200), "2\u{00D7}");
    }

    #[test]
    fn summary_defaults_to_the_whole_file_and_shows_the_sped_up_length() {
        let mut m = model();
        assert_eq!(summary_text(&m), "00:00 \u{2192} 01:30  \u{00B7}  1m30s");
        m.in_secs = Some(12);
        m.out_secs = Some(31);
        m.speed_centi = 150;
        assert_eq!(
            summary_text(&m),
            "00:12 \u{2192} 00:31  \u{00B7}  19s \u{2192} 13s"
        );
        m.speed_centi = 200;
        m.in_secs = Some(0);
        m.out_secs = Some(5);
        assert!(summary_text(&m).ends_with("5.0s \u{2192} 2.5s"));
    }

    #[test]
    fn inverted_or_empty_range_prompts_for_marks() {
        let mut m = model();
        m.in_secs = Some(50);
        m.out_secs = Some(50);
        assert_eq!(summary_text(&m), "Mark In and Out to trim");
    }

    #[test]
    fn labels_reflect_state() {
        let mut m = model();
        assert_eq!(button_label(&m, EditButton::Mute), "Mute");
        m.muted = true;
        assert_eq!(button_label(&m, EditButton::Mute), "Muted");
        m.exporting = true;
        assert_eq!(button_label(&m, EditButton::Export), "Saving\u{2026}");
    }
}
