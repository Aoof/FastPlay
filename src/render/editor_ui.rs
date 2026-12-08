//! The editor view as data: a display list (rectangles, circles, text) per
//! screen region plus the clickable widgets, built from a plain model.
//!
//! Nothing here touches GDI or D3D11. `overlay_raster` paints the shapes, the
//! D3D11 seam paints the text, and `app::editor_ui` turns clicks and drags on
//! the widgets into the same `SessionCommand`s the keyboard sends. Every
//! metric is authored at 96 DPI and scaled, so the same code lays out
//! correctly on any monitor.

use super::editor_layout::EditorLayout;
use super::timeline::format_timestamp;
use super::Rect;

/// BGRA, straight alpha (the order the overlay bitmaps use).
pub type Color = [u8; 4];

const fn rgb(r: u8, g: u8, b: u8) -> Color {
    [b, g, r, 255]
}
const fn rgba(r: u8, g: u8, b: u8, a: u8) -> Color {
    [b, g, r, a]
}

const BAR: Color = rgb(22, 22, 26);
const PANEL: Color = rgb(30, 30, 36);
const CHIP: Color = rgb(46, 46, 54);
const CHIP_HOVER: Color = rgb(64, 64, 74);
const TEXT: Color = rgb(238, 238, 242);
const TEXT_DIM: Color = rgb(150, 150, 162);
const ACCENT: Color = rgb(52, 120, 246);
const ACCENT_HOVER: Color = rgb(88, 148, 255);
const ACCENT_DISABLED: Color = rgb(52, 70, 110);
const CLIP_DIM: Color = rgb(52, 52, 60);
const CLIP_KEPT: Color = rgb(40, 82, 168);
const CLIP_KEPT_EDGE: Color = rgb(88, 148, 255);
const HANDLE: Color = rgb(246, 246, 250);
const PLAYHEAD: Color = rgb(255, 255, 255);
const FLOAT_BG: Color = rgba(18, 18, 22, 220);

/// Speeds the session already supports, in hundredths (`[`/`]` walk this list).
pub const SPEED_STEPS: [u32; 8] = [25, 50, 75, 100, 125, 150, 175, 200];
/// The one-click chips in the Speed panel.
pub const SPEED_PRESETS: [u32; 4] = [50, 100, 150, 200];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WidgetId {
    Back,
    Help,
    Export,
    Start,
    SeekBack,
    PlayPause,
    SeekForward,
    End,
    Loop,
    Fullscreen,
    RotateLeft,
    RotateRight,
    ResetView,
    TrimStart,
    TrimEnd,
    ClearTrim,
    TrackMute,
    AudioMute,
    SpeedSlider,
    SpeedPreset(u8),
    SpeedReset,
    SpeedDown,
    SpeedUp,
    Ruler,
    Track,
    HandleIn,
    HandleOut,
}

impl WidgetId {
    /// What the status hint says while the widget is hovered.
    pub fn hint(self) -> &'static str {
        match self {
            Self::Back => "Back to player (Esc)",
            Self::Help => "Keyboard shortcuts (hold H)",
            Self::Export => "Export clip (Enter)",
            Self::Start => "Go to start of clip",
            Self::SeekBack => "Back 5 seconds (Left)",
            Self::PlayPause => "Play / pause (Space)",
            Self::SeekForward => "Forward 5 seconds (Right)",
            Self::End => "Go to end of clip",
            Self::Loop => "Loop the clip (R)",
            Self::Fullscreen => "Fullscreen preview (Ctrl+H)",
            Self::RotateLeft => "Rotate left (Ctrl+E)",
            Self::RotateRight => "Rotate right (Ctrl+R)",
            Self::ResetView => "Reset zoom and rotation (Ctrl+0)",
            Self::TrimStart => "Trim start at playhead (I)",
            Self::TrimEnd => "Trim end at playhead (O)",
            Self::ClearTrim => "Clear trim (Shift+I, Shift+O)",
            Self::TrackMute | Self::AudioMute => "Mute audio (M)",
            Self::SpeedSlider => "Playback and export speed ([ ] \\)",
            Self::SpeedPreset(_) => "Set speed",
            Self::SpeedReset => "Reset speed to 1x (\\)",
            Self::SpeedDown => "Slower ([)",
            Self::SpeedUp => "Faster (])",
            Self::Ruler => "Jump to time",
            Self::Track => "Drag to scrub",
            Self::HandleIn => "Drag to trim the start",
            Self::HandleOut => "Drag to trim the end",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Align {
    Left,
    Center,
    Right,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Font {
    Ui,
    UiBold,
    /// Segoe MDL2 Assets glyphs.
    Icons,
    /// Segoe UI Symbol, for arrows and the like.
    Symbols,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DrawOp {
    Rect {
        rect: Rect,
        color: Color,
        radius: i32,
    },
    Circle {
        cx: i32,
        cy: i32,
        radius: i32,
        color: Color,
    },
    Text {
        rect: Rect,
        text: String,
        color: Color,
        px: i32,
        align: Align,
        font: Font,
    },
}

/// Independently repainted slices of the screen. Only a region whose display
/// list changed is re-rasterized and re-uploaded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RegionId {
    TopBar,
    Panel,
    StageTools,
    Controls,
    Toolbar,
    Timeline,
}

pub const REGION_COUNT: usize = 6;

impl RegionId {
    pub fn index(self) -> usize {
        self as usize
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Region {
    pub id: RegionId,
    pub rect: Rect,
    pub ops: Vec<DrawOp>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorFrame {
    pub regions: Vec<Region>,
    pub widgets: Vec<(WidgetId, Rect)>,
    pub layout: EditorLayout,
    pub scale_pct: u32,
}

impl EditorFrame {
    /// The widget under a client-space point; later (topmost) entries win.
    pub fn hit_test(&self, x: i32, y: i32) -> Option<WidgetId> {
        self.widgets
            .iter()
            .rev()
            .find(|(_, rect)| rect.contains(x, y))
            .map(|(id, _)| *id)
    }

    pub fn widget_rect(&self, id: WidgetId) -> Option<Rect> {
        self.widgets
            .iter()
            .find(|(widget, _)| *widget == id)
            .map(|(_, rect)| *rect)
    }

    /// Horizontal extent of the time axis (ruler and clip bar) in client px.
    pub fn time_span(&self) -> (i32, i32) {
        time_span(&self.layout, self.scale())
    }

    pub fn scale(&self) -> f32 {
        self.scale_pct as f32 / 100.0
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct EditorModel {
    pub width: u32,
    pub height: u32,
    /// Display scale in percent (100 = 96 DPI).
    pub scale_pct: u32,
    pub position_ms: u64,
    pub duration_ms: u64,
    pub in_ms: Option<u64>,
    pub out_ms: Option<u64>,
    pub paused: bool,
    pub looping: bool,
    pub muted: bool,
    pub speed_centi: u32,
    pub exporting: bool,
    pub file_name: String,
    pub hover: Option<WidgetId>,
    /// Widget currently held down by the mouse (for the pressed look).
    pub pressed: Option<WidgetId>,
    pub stage_hover: bool,
}

impl EditorModel {
    pub fn scale(&self) -> f32 {
        self.scale_pct as f32 / 100.0
    }

    /// Trim range with the file ends as defaults, clamped and ordered.
    pub fn range_ms(&self) -> (u64, u64) {
        let start = self.in_ms.unwrap_or(0).min(self.duration_ms);
        let end = self
            .out_ms
            .unwrap_or(self.duration_ms)
            .min(self.duration_ms);
        (start, end.max(start))
    }
}

fn px(logical: i32, scale: f32) -> i32 {
    (logical as f32 * scale).round() as i32
}

/// Width of the speaker header at the start of the track.
const TRACK_HEADER_W: i32 = 44;
const SPAN_RIGHT_INSET: i32 = 14;
const HANDLE_W: i32 = 12;

pub fn time_span(layout: &EditorLayout, scale: f32) -> (i32, i32) {
    let left = layout.track.left + px(TRACK_HEADER_W, scale) + px(8, scale);
    let right = layout.track.right - px(SPAN_RIGHT_INSET, scale);
    (left, right.max(left + 1))
}

/// Client x of media time `ms` on the time axis.
pub fn x_at_ms(span: (i32, i32), ms: u64, duration_ms: u64) -> i32 {
    if duration_ms == 0 {
        return span.0;
    }
    let ratio = (ms.min(duration_ms) as f64 / duration_ms as f64).clamp(0.0, 1.0);
    span.0 + ((span.1 - span.0) as f64 * ratio).round() as i32
}

/// Media time at client x, clamped to the axis.
pub fn ms_at_x(span: (i32, i32), x: i32, duration_ms: u64) -> u64 {
    let width = (span.1 - span.0).max(1) as f64;
    let ratio = ((x.clamp(span.0, span.1) - span.0) as f64 / width).clamp(0.0, 1.0);
    (duration_ms as f64 * ratio).round() as u64
}

/// Index into [`SPEED_STEPS`] closest to `centi`.
pub fn speed_index(centi: u32) -> usize {
    SPEED_STEPS
        .iter()
        .enumerate()
        .min_by_key(|(_, step)| step.abs_diff(centi))
        .map_or(3, |(index, _)| index)
}

/// Speed under client x on a slider occupying `rect`, snapped to a step.
pub fn speed_from_slider_x(rect: &Rect, x: i32) -> u32 {
    let last = (SPEED_STEPS.len() - 1) as f32;
    let width = rect.width().max(1) as f32;
    let ratio = ((x - rect.left) as f32 / width).clamp(0.0, 1.0);
    SPEED_STEPS[(ratio * last).round() as usize]
}

/// Spacing of ruler ticks in seconds: the smallest nice step that keeps ticks
/// at least `min_px` apart.
pub fn ruler_step_secs(duration_ms: u64, span_px: i32, min_px: i32) -> u64 {
    const STEPS: [u64; 14] = [
        1, 2, 5, 10, 15, 30, 60, 120, 300, 600, 900, 1800, 3600, 7200,
    ];
    let px_per_sec = span_px.max(1) as f64 / (duration_ms.max(1) as f64 / 1000.0);
    STEPS
        .iter()
        .copied()
        .find(|step| *step as f64 * px_per_sec >= min_px as f64)
        .unwrap_or(7200)
}

/// `150` -> `1.5x`, `100` -> `1x`, `25` -> `0.25x`.
pub fn speed_label(centi: u32) -> String {
    let text = format!("{:.2}", centi as f64 / 100.0);
    format!(
        "{}\u{00D7}",
        text.trim_end_matches('0').trim_end_matches('.')
    )
}

/// `00:12.4`-style readout with tenths.
pub fn format_tenths(ms: u64) -> String {
    let tenths = ms / 100;
    let secs = tenths / 10;
    let hours = secs / 3600;
    let minutes = (secs % 3600) / 60;
    let seconds = secs % 60;
    if hours > 0 {
        format!("{hours}:{minutes:02}:{seconds:02}.{}", tenths % 10)
    } else {
        format!("{minutes:02}:{seconds:02}.{}", tenths % 10)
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

/// Kept length, and the resulting length when sped up or slowed down.
pub fn summary_text(model: &EditorModel) -> String {
    let (start, end) = model.range_ms();
    if end <= start {
        return "Nothing selected: set the trim start and end".into();
    }
    let kept = (end - start) as f64 / 1000.0;
    let result = kept / (model.speed_centi.max(1) as f64 / 100.0);
    let range = format!(
        "{} \u{2192} {}",
        format_timestamp(start / 1000),
        format_timestamp(end / 1000)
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

// ---- builder -------------------------------------------------------------

struct Builder<'a> {
    model: &'a EditorModel,
    scale: f32,
    widgets: Vec<(WidgetId, Rect)>,
}

impl Builder<'_> {
    fn s(&self, logical: i32) -> i32 {
        px(logical, self.scale)
    }

    fn hovered(&self, id: WidgetId) -> bool {
        self.model.hover == Some(id) || self.model.pressed == Some(id)
    }

    fn text(
        &self,
        ops: &mut Vec<DrawOp>,
        rect: Rect,
        text: impl Into<String>,
        color: Color,
        logical_px: i32,
        align: Align,
        font: Font,
    ) {
        ops.push(DrawOp::Text {
            rect,
            text: text.into(),
            color,
            px: self.s(logical_px),
            align,
            font,
        });
    }

    /// A rounded chip button with centered text; registers the widget.
    fn chip(
        &mut self,
        ops: &mut Vec<DrawOp>,
        id: WidgetId,
        rect: Rect,
        label: &str,
        font: Font,
        active: bool,
    ) {
        let hovered = self.hovered(id);
        let color = match (active, hovered) {
            (true, true) => ACCENT_HOVER,
            (true, false) => ACCENT,
            (false, true) => CHIP_HOVER,
            (false, false) => CHIP,
        };
        ops.push(DrawOp::Rect {
            rect,
            color,
            radius: self.s(6),
        });
        self.text(
            ops,
            rect,
            label,
            TEXT,
            if font == Font::Icons { 15 } else { 13 },
            Align::Center,
            font,
        );
        self.widgets.push((id, rect));
    }

    fn top_bar(&mut self, layout: &EditorLayout) -> Region {
        let mut ops = Vec::new();
        let rect = layout.top_bar;
        ops.push(DrawOp::Rect {
            rect,
            color: BAR,
            radius: 0,
        });
        let pad = self.s(12);
        let h = self.s(32);
        let top = rect.top + (rect.height() - h) / 2;

        let back = Rect::new(pad, top, pad + self.s(160), top + h);
        // Icon and words use different fonts, so the chip is drawn by hand.
        ops.push(DrawOp::Rect {
            rect: back,
            color: if self.hovered(WidgetId::Back) {
                CHIP_HOVER
            } else {
                CHIP
            },
            radius: self.s(6),
        });
        self.widgets.push((WidgetId::Back, back));
        let icon = Rect::new(back.left, back.top, back.left + self.s(34), back.bottom);
        self.text(
            &mut ops,
            icon,
            "\u{E72B}",
            TEXT,
            15,
            Align::Center,
            Font::Icons,
        );
        let words = Rect::new(back.left + self.s(30), back.top, back.right, back.bottom);
        self.text(
            &mut ops,
            words,
            "Back to player",
            TEXT,
            13,
            Align::Left,
            Font::Ui,
        );

        let export_w = self.s(104);
        let export = Rect::new(rect.right - pad - export_w, top, rect.right - pad, top + h);
        let (color, label) = if self.model.exporting {
            (ACCENT_DISABLED, "Exporting\u{2026}")
        } else if self.hovered(WidgetId::Export) {
            (ACCENT_HOVER, "Export")
        } else {
            (ACCENT, "Export")
        };
        ops.push(DrawOp::Rect {
            rect: export,
            color,
            radius: self.s(6),
        });
        self.text(
            &mut ops,
            export,
            label,
            TEXT,
            13,
            Align::Center,
            Font::UiBold,
        );
        self.widgets.push((WidgetId::Export, export));

        let help_d = h;
        let help = Rect::new(
            export.left - self.s(8) - help_d,
            top,
            export.left - self.s(8),
            top + h,
        );
        self.chip(&mut ops, WidgetId::Help, help, "?", Font::UiBold, false);

        // File name, then the hover hint, in the space between.
        let name_left = back.right + self.s(16);
        let name_right = help.left - self.s(16);
        let mid = (name_left + name_right) / 2;
        let name_rect = Rect::new(name_left, rect.top, mid, rect.bottom);
        self.text(
            &mut ops,
            name_rect,
            self.model.file_name.clone(),
            TEXT,
            13,
            Align::Left,
            Font::UiBold,
        );
        if let Some(hover) = self.model.hover {
            let hint = Rect::new(mid, rect.top, name_right, rect.bottom);
            self.text(
                &mut ops,
                hint,
                hover.hint(),
                TEXT_DIM,
                12,
                Align::Right,
                Font::Ui,
            );
        }
        Region {
            id: RegionId::TopBar,
            rect,
            ops,
        }
    }

    fn panel(&mut self, layout: &EditorLayout) -> Option<Region> {
        let rect = layout.panel?;
        let mut ops = Vec::new();
        ops.push(DrawOp::Rect {
            rect,
            color: PANEL,
            radius: self.s(8),
        });
        let pad = self.s(16);
        let left = rect.left + pad;
        let right = rect.right - pad;
        let mut y = rect.top + pad;

        // Speed
        let line = self.s(20);
        self.text(
            &mut ops,
            Rect::new(left, y, right, y + line),
            "Speed",
            TEXT,
            14,
            Align::Left,
            Font::UiBold,
        );
        let reset = Rect::new(
            right - self.s(56),
            y - self.s(2),
            right,
            y + line + self.s(2),
        );
        let active = self.model.speed_centi != 100;
        if active {
            self.chip(
                &mut ops,
                WidgetId::SpeedReset,
                reset,
                "Reset",
                Font::Ui,
                false,
            );
        }
        y += line + self.s(10);
        let big = self.s(34);
        self.text(
            &mut ops,
            Rect::new(left, y, right, y + big),
            speed_label(self.model.speed_centi),
            if active { ACCENT_HOVER } else { TEXT },
            26,
            Align::Left,
            Font::UiBold,
        );
        y += big + self.s(8);

        // Slider with a tick per supported step.
        let slider = Rect::new(left, y, right, y + self.s(24));
        let mid = (slider.top + slider.bottom) / 2;
        let track_h = self.s(4);
        ops.push(DrawOp::Rect {
            rect: Rect::new(
                slider.left,
                mid - track_h / 2,
                slider.right,
                mid + track_h / 2 + 1,
            ),
            color: CHIP_HOVER,
            radius: track_h / 2,
        });
        let last = (SPEED_STEPS.len() - 1) as i32;
        let x_of = |i: i32| slider.left + (slider.width() * i) / last;
        let index = speed_index(self.model.speed_centi) as i32;
        for i in 0..=last {
            ops.push(DrawOp::Circle {
                cx: x_of(i),
                cy: mid,
                radius: self.s(2).max(1),
                color: TEXT_DIM,
            });
        }
        ops.push(DrawOp::Rect {
            rect: Rect::new(
                slider.left,
                mid - track_h / 2,
                x_of(index),
                mid + track_h / 2 + 1,
            ),
            color: ACCENT,
            radius: track_h / 2,
        });
        let thumb_r = if self.hovered(WidgetId::SpeedSlider) {
            9
        } else {
            8
        };
        ops.push(DrawOp::Circle {
            cx: x_of(index),
            cy: mid,
            radius: self.s(thumb_r),
            color: TEXT,
        });
        self.widgets.push((WidgetId::SpeedSlider, slider));
        y += slider.height() + self.s(6);
        // End labels.
        self.text(
            &mut ops,
            Rect::new(left, y, right, y + self.s(16)),
            "0.25\u{00D7}",
            TEXT_DIM,
            11,
            Align::Left,
            Font::Ui,
        );
        self.text(
            &mut ops,
            Rect::new(left, y, right, y + self.s(16)),
            "2\u{00D7}",
            TEXT_DIM,
            11,
            Align::Right,
            Font::Ui,
        );
        y += self.s(24);

        // Preset chips.
        let gap = self.s(6);
        let count = SPEED_PRESETS.len() as i32;
        let chip_w = (right - left - gap * (count - 1)) / count;
        for (i, preset) in SPEED_PRESETS.iter().enumerate() {
            let x = left + i as i32 * (chip_w + gap);
            let chip = Rect::new(x, y, x + chip_w, y + self.s(30));
            self.chip(
                &mut ops,
                WidgetId::SpeedPreset(i as u8),
                chip,
                &speed_label(*preset),
                Font::Ui,
                *preset == self.model.speed_centi,
            );
        }
        y += self.s(30) + self.s(22);

        // Divider
        ops.push(DrawOp::Rect {
            rect: Rect::new(left, y, right, y + 1),
            color: CHIP,
            radius: 0,
        });
        y += self.s(18);

        // Audio
        self.text(
            &mut ops,
            Rect::new(left, y, right, y + line),
            "Audio",
            TEXT,
            14,
            Align::Left,
            Font::UiBold,
        );
        y += line + self.s(10);
        let row = Rect::new(left, y, right, y + self.s(34));
        let icon = Rect::new(row.left, row.top, row.left + self.s(28), row.bottom);
        self.text(
            &mut ops,
            icon,
            if self.model.muted {
                "\u{E74F}"
            } else {
                "\u{E767}"
            },
            if self.model.muted { TEXT_DIM } else { TEXT },
            17,
            Align::Left,
            Font::Icons,
        );
        self.text(
            &mut ops,
            Rect::new(row.left + self.s(32), row.top, row.right, row.bottom),
            if self.model.muted {
                "Muted"
            } else {
                "Sound on"
            },
            TEXT,
            13,
            Align::Left,
            Font::Ui,
        );
        // Switch
        let sw_w = self.s(40);
        let sw_h = self.s(22);
        let sw = Rect::new(
            row.right - sw_w,
            row.top + (row.height() - sw_h) / 2,
            row.right,
            row.top + (row.height() - sw_h) / 2 + sw_h,
        );
        let on = !self.model.muted;
        ops.push(DrawOp::Rect {
            rect: sw,
            color: if on { ACCENT } else { CHIP_HOVER },
            radius: sw_h / 2,
        });
        let knob_r = sw_h / 2 - self.s(3);
        let knob_x = if on {
            sw.right - sw_h / 2
        } else {
            sw.left + sw_h / 2
        };
        ops.push(DrawOp::Circle {
            cx: knob_x,
            cy: (sw.top + sw.bottom) / 2,
            radius: knob_r,
            color: TEXT,
        });
        self.widgets.push((WidgetId::AudioMute, row));
        if self.hovered(WidgetId::AudioMute) {
            ops.insert(
                1,
                DrawOp::Rect {
                    rect: row,
                    color: rgba(255, 255, 255, 14),
                    radius: self.s(6),
                },
            );
        }
        Some(Region {
            id: RegionId::Panel,
            rect,
            ops,
        })
    }

    fn stage_tools(&mut self, layout: &EditorLayout) -> Region {
        let mut ops = Vec::new();
        let stage = layout.stage;
        let w = self.s(3 * 40 + 2 * 6 + 16);
        let h = self.s(44);
        let left = stage.left + (stage.width() - w) / 2;
        let top = stage.bottom - h - self.s(14);
        let rect = Rect::new(left, top, left + w, top + h);
        if !self.model.stage_hover || stage.width() < w + self.s(20) || stage.height() < h * 3 {
            return Region {
                id: RegionId::StageTools,
                rect,
                ops,
            };
        }
        ops.push(DrawOp::Rect {
            rect,
            color: FLOAT_BG,
            radius: self.s(10),
        });
        let btn = self.s(40);
        let mut x = rect.left + self.s(8);
        let y = rect.top + (h - btn) / 2;
        for (id, glyph, font) in [
            (WidgetId::RotateLeft, "\u{21BA}", Font::Symbols),
            (WidgetId::RotateRight, "\u{21BB}", Font::Symbols),
            (WidgetId::ResetView, "\u{E73F}", Font::Icons),
        ] {
            let r = Rect::new(x, y, x + btn, y + btn);
            if self.hovered(id) {
                ops.push(DrawOp::Rect {
                    rect: r,
                    color: rgba(255, 255, 255, 40),
                    radius: self.s(8),
                });
            }
            let size = if font == Font::Icons { 17 } else { 22 };
            self.text(&mut ops, r, glyph, TEXT, size, Align::Center, font);
            self.widgets.push((id, r));
            x += btn + self.s(6);
        }
        Region {
            id: RegionId::StageTools,
            rect,
            ops,
        }
    }

    fn controls(&mut self, layout: &EditorLayout) -> Region {
        let band = Rect::new(
            0,
            layout.controls.top,
            self.model.width as i32,
            layout.toolbar.top,
        );
        let mut ops = vec![DrawOp::Rect {
            rect: band,
            color: BAR,
            radius: 0,
        }];
        let c = layout.controls;
        let cy = (c.top + c.bottom) / 2;
        let size = self.s(34);
        let pad = self.s(12);

        // Time readout on the left.
        let readout = format!(
            "{} / {}",
            format_tenths(self.model.position_ms),
            format_tenths(self.model.duration_ms)
        );
        self.text(
            &mut ops,
            Rect::new(c.left + pad, c.top, c.left + pad + self.s(190), c.bottom),
            readout,
            TEXT,
            13,
            Align::Left,
            Font::Ui,
        );

        // Transport, centred on the stage's centre line.
        let center = (layout.stage.left + layout.stage.right) / 2;
        let gap = self.s(8);
        let wide = self.s(46);
        let play = self.s(40);
        let total = size + wide + play + wide + size + gap * 4;
        let mut x = center - total / 2;
        let place = |b: &mut Self,
                     ops: &mut Vec<DrawOp>,
                     x: &mut i32,
                     id: WidgetId,
                     w: i32,
                     label: &str,
                     font: Font| {
            let r = Rect::new(*x, cy - size / 2, *x + w, cy + size / 2);
            let hovered = b.hovered(id);
            if hovered {
                ops.push(DrawOp::Rect {
                    rect: r,
                    color: rgba(255, 255, 255, 30),
                    radius: b.s(8),
                });
            }
            let text_px = if font == Font::Icons { 16 } else { 12 };
            b.text(ops, r, label, TEXT, text_px, Align::Center, font);
            b.widgets.push((id, r));
            *x += w + gap;
        };
        place(
            self,
            &mut ops,
            &mut x,
            WidgetId::Start,
            size,
            "\u{E892}",
            Font::Icons,
        );
        place(
            self,
            &mut ops,
            &mut x,
            WidgetId::SeekBack,
            wide,
            "\u{2212}5s",
            Font::Ui,
        );
        // Play / pause is the one filled control.
        let r = Rect::new(x, cy - play / 2, x + play, cy + play / 2);
        ops.push(DrawOp::Circle {
            cx: (r.left + r.right) / 2,
            cy,
            radius: play / 2,
            color: if self.hovered(WidgetId::PlayPause) {
                ACCENT_HOVER
            } else {
                ACCENT
            },
        });
        self.text(
            &mut ops,
            r,
            if self.model.paused {
                "\u{E768}"
            } else {
                "\u{E769}"
            },
            TEXT,
            17,
            Align::Center,
            Font::Icons,
        );
        self.widgets.push((WidgetId::PlayPause, r));
        x += play + gap;
        place(
            self,
            &mut ops,
            &mut x,
            WidgetId::SeekForward,
            wide,
            "+5s",
            Font::Ui,
        );
        place(
            self,
            &mut ops,
            &mut x,
            WidgetId::End,
            size,
            "\u{E893}",
            Font::Icons,
        );

        // Loop and fullscreen on the right.
        let mut rx = c.right - pad - size;
        for (id, glyph, active) in [
            (WidgetId::Fullscreen, "\u{E740}", false),
            (WidgetId::Loop, "\u{E8EE}", self.model.looping),
        ] {
            let r = Rect::new(rx, cy - size / 2, rx + size, cy + size / 2);
            let hovered = self.hovered(id);
            if active || hovered {
                ops.push(DrawOp::Rect {
                    rect: r,
                    color: if active {
                        ACCENT
                    } else {
                        rgba(255, 255, 255, 30)
                    },
                    radius: self.s(8),
                });
            }
            self.text(&mut ops, r, glyph, TEXT, 16, Align::Center, Font::Icons);
            self.widgets.push((id, r));
            rx -= size + gap;
        }
        Region {
            id: RegionId::Controls,
            rect: band,
            ops,
        }
    }

    fn toolbar(&mut self, layout: &EditorLayout) -> Region {
        let rect = Rect::new(
            0,
            layout.toolbar.top,
            self.model.width as i32,
            layout.ruler.top,
        );
        let mut ops = vec![DrawOp::Rect {
            rect,
            color: PANEL,
            radius: 0,
        }];
        let t = layout.toolbar;
        let h = self.s(26);
        let top = t.top + (t.height() - h) / 2;
        let pad = self.s(12);
        let gap = self.s(8);
        let mut x = t.left + pad;
        for (id, label, w) in [
            (WidgetId::TrimStart, "Trim start", 92),
            (WidgetId::TrimEnd, "Trim end", 84),
            (WidgetId::ClearTrim, "Clear trim", 88),
        ] {
            let width = self.s(w);
            let r = Rect::new(x, top, x + width, top + h);
            self.chip(&mut ops, id, r, label, Font::Ui, false);
            x += width + gap;
        }
        let mut right = t.right - pad;
        if layout.compact {
            // The right-hand panel is gone: speed and mute live here instead.
            let mute_w = self.s(34);
            let r = Rect::new(right - mute_w, top, right, top + h);
            self.chip(
                &mut ops,
                WidgetId::AudioMute,
                r,
                if self.model.muted {
                    "\u{E74F}"
                } else {
                    "\u{E767}"
                },
                Font::Icons,
                self.model.muted,
            );
            right = r.left - gap;
            let step = self.s(28);
            let up = Rect::new(right - step, top, right, top + h);
            self.chip(&mut ops, WidgetId::SpeedUp, up, "+", Font::Ui, false);
            right = up.left - gap;
            let label_w = self.s(54);
            let r = Rect::new(right - label_w, top, right, top + h);
            self.chip(
                &mut ops,
                WidgetId::SpeedReset,
                r,
                &speed_label(self.model.speed_centi),
                Font::Ui,
                self.model.speed_centi != 100,
            );
            right = r.left - gap;
            let down = Rect::new(right - step, top, right, top + h);
            self.chip(
                &mut ops,
                WidgetId::SpeedDown,
                down,
                "\u{2212}",
                Font::Ui,
                false,
            );
            right = down.left - self.s(16);
        }
        let summary = Rect::new(x + self.s(8), t.top, right, t.bottom);
        if summary.width() > 0 {
            self.text(
                &mut ops,
                summary,
                summary_text(self.model),
                TEXT_DIM,
                12,
                Align::Right,
                Font::Ui,
            );
        }
        Region {
            id: RegionId::Toolbar,
            rect,
            ops,
        }
    }

    fn timeline(&mut self, layout: &EditorLayout) -> Region {
        let rect = Rect::new(
            0,
            layout.ruler.top,
            self.model.width as i32,
            self.model.height as i32,
        );
        let mut ops = vec![DrawOp::Rect {
            rect,
            color: BAR,
            radius: 0,
        }];
        let m = self.model;
        let span = time_span(layout, self.scale);
        let dur = m.duration_ms;

        // Ruler
        let ruler = layout.ruler;
        let step = ruler_step_secs(dur, span.1 - span.0, self.s(72));
        let mut t = 0u64;
        while t * 1000 <= dur {
            let x = x_at_ms(span, t * 1000, dur);
            ops.push(DrawOp::Rect {
                rect: Rect::new(x, ruler.bottom - self.s(7), x + 1, ruler.bottom - 1),
                color: TEXT_DIM,
                radius: 0,
            });
            let label = Rect::new(x + self.s(4), ruler.top, x + self.s(70), ruler.bottom);
            self.text(
                &mut ops,
                label,
                format_timestamp(t),
                TEXT_DIM,
                10,
                Align::Left,
                Font::Ui,
            );
            t += step;
        }
        self.widgets.push((
            WidgetId::Ruler,
            Rect::new(span.0, ruler.top, span.1 + 1, ruler.bottom),
        ));

        // Track header: the speaker toggles mute.
        let track = layout.track;
        let header = Rect::new(
            track.left + self.s(4),
            track.top + self.s(8),
            track.left + self.s(TRACK_HEADER_W),
            track.bottom - self.s(8),
        );
        let hovered = self.hovered(WidgetId::TrackMute);
        ops.push(DrawOp::Rect {
            rect: header,
            color: if hovered { CHIP_HOVER } else { CHIP },
            radius: self.s(6),
        });
        self.text(
            &mut ops,
            header,
            if m.muted { "\u{E74F}" } else { "\u{E767}" },
            if m.muted { TEXT_DIM } else { TEXT },
            16,
            Align::Center,
            Font::Icons,
        );
        self.widgets.push((WidgetId::TrackMute, header));

        // Clip bar: dim outside the trim, accent inside.
        let bar = Rect::new(
            span.0,
            track.top + self.s(8),
            span.1,
            track.bottom - self.s(8),
        );
        let (start, end) = m.range_ms();
        let x_in = x_at_ms(span, start, dur);
        let x_out = x_at_ms(span, end, dur);
        ops.push(DrawOp::Rect {
            rect: bar,
            color: CLIP_DIM,
            radius: self.s(6),
        });
        if x_out > x_in {
            ops.push(DrawOp::Rect {
                rect: Rect::new(x_in, bar.top, x_out, bar.bottom),
                color: CLIP_KEPT,
                radius: self.s(4),
            });
            ops.push(DrawOp::Rect {
                rect: Rect::new(x_in, bar.top, x_out, bar.top + self.s(3)),
                color: CLIP_KEPT_EDGE,
                radius: 0,
            });
            // Name and speed badge inside the kept region when there is room.
            let label_rect = Rect::new(
                x_in + self.s(18),
                bar.top + self.s(4),
                x_out - self.s(18),
                bar.bottom,
            );
            if label_rect.width() > self.s(60) {
                let mut label = m.file_name.clone();
                if m.speed_centi != 100 {
                    label = format!("{}   {}", speed_label(m.speed_centi), label);
                }
                self.text(&mut ops, label_rect, label, TEXT, 12, Align::Left, Font::Ui);
            }
        }
        self.widgets.push((WidgetId::Track, bar));

        // Trim handles.
        let hw = self.s(HANDLE_W);
        for (id, x) in [(WidgetId::HandleIn, x_in), (WidgetId::HandleOut, x_out)] {
            let left = x - hw / 2;
            let r = Rect::new(left, bar.top - self.s(2), left + hw, bar.bottom + self.s(2));
            ops.push(DrawOp::Rect {
                rect: r,
                color: if self.hovered(id) {
                    ACCENT_HOVER
                } else {
                    HANDLE
                },
                radius: self.s(4),
            });
            let grip = Rect::new(
                (r.left + r.right) / 2 - 1,
                bar.top + self.s(8),
                (r.left + r.right) / 2 + 1,
                bar.bottom - self.s(8),
            );
            ops.push(DrawOp::Rect {
                rect: grip,
                color: rgb(120, 120, 134),
                radius: 0,
            });
            self.widgets.push((
                id,
                Rect::new(r.left - self.s(3), r.top, r.right + self.s(3), r.bottom),
            ));
        }

        // Playhead: line through the ruler and track with a knob on top.
        let px_x = x_at_ms(span, m.position_ms, dur);
        ops.push(DrawOp::Rect {
            rect: Rect::new(
                px_x - 1,
                ruler.top + self.s(10),
                px_x + 1,
                track.bottom - self.s(4),
            ),
            color: PLAYHEAD,
            radius: 0,
        });
        ops.push(DrawOp::Circle {
            cx: px_x,
            cy: ruler.top + self.s(8),
            radius: self.s(6),
            color: PLAYHEAD,
        });
        Region {
            id: RegionId::Timeline,
            rect,
            ops,
        }
    }
}

/// Build every region's display list and the widget table for `model`.
pub fn build(model: &EditorModel) -> EditorFrame {
    let scale = model.scale().max(1.0);
    let layout = EditorLayout::compute(model.width, model.height, scale);
    let mut b = Builder {
        model,
        scale,
        widgets: Vec::new(),
    };
    let mut regions = Vec::with_capacity(REGION_COUNT);
    regions.push(b.top_bar(&layout));
    if let Some(panel) = b.panel(&layout) {
        regions.push(panel);
    }
    regions.push(b.stage_tools(&layout));
    regions.push(b.controls(&layout));
    regions.push(b.toolbar(&layout));
    regions.push(b.timeline(&layout));
    EditorFrame {
        regions,
        widgets: b.widgets,
        layout,
        scale_pct: model.scale_pct,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn model() -> EditorModel {
        EditorModel {
            width: 1280,
            height: 800,
            scale_pct: 100,
            position_ms: 12_400,
            duration_ms: 90_000,
            in_ms: None,
            out_ms: None,
            paused: true,
            looping: false,
            muted: false,
            speed_centi: 100,
            exporting: false,
            file_name: "clip.mp4".into(),
            hover: None,
            pressed: None,
            stage_hover: false,
        }
    }

    fn rect_of(frame: &EditorFrame, id: WidgetId) -> Rect {
        frame
            .widget_rect(id)
            .unwrap_or_else(|| panic!("{id:?} missing"))
    }

    #[test]
    fn every_main_control_exists_in_the_wide_layout() {
        let frame = build(&model());
        for id in [
            WidgetId::Back,
            WidgetId::Help,
            WidgetId::Export,
            WidgetId::Start,
            WidgetId::SeekBack,
            WidgetId::PlayPause,
            WidgetId::SeekForward,
            WidgetId::End,
            WidgetId::Loop,
            WidgetId::Fullscreen,
            WidgetId::TrimStart,
            WidgetId::TrimEnd,
            WidgetId::ClearTrim,
            WidgetId::TrackMute,
            WidgetId::AudioMute,
            WidgetId::SpeedSlider,
            WidgetId::SpeedPreset(0),
            WidgetId::SpeedPreset(3),
            WidgetId::Ruler,
            WidgetId::Track,
            WidgetId::HandleIn,
            WidgetId::HandleOut,
        ] {
            assert!(frame.widget_rect(id).is_some(), "{id:?} missing");
        }
    }

    #[test]
    fn widgets_stay_inside_the_window_at_several_sizes_and_scales() {
        for (w, h, pct) in [
            (1280, 800, 100),
            (1100, 700, 100),
            (2560, 1600, 200),
            (1920, 1080, 150),
            (800, 600, 100),
        ] {
            let mut m = model();
            m.width = w;
            m.height = h;
            m.scale_pct = pct;
            let frame = build(&m);
            for (id, r) in &frame.widgets {
                assert!(
                    r.left >= 0 && r.top >= 0 && r.right <= w as i32 && r.bottom <= h as i32,
                    "{id:?} {r:?} outside {w}x{h}@{pct}"
                );
                assert!(r.width() > 0 && r.height() > 0, "{id:?} empty");
            }
        }
    }

    #[test]
    fn compact_layout_moves_speed_and_audio_into_the_toolbar() {
        let mut m = model();
        m.width = 800;
        m.height = 600;
        let frame = build(&m);
        assert!(frame.layout.compact);
        assert!(frame.widget_rect(WidgetId::SpeedSlider).is_none());
        for id in [
            WidgetId::SpeedDown,
            WidgetId::SpeedUp,
            WidgetId::SpeedReset,
            WidgetId::AudioMute,
        ] {
            assert!(frame.widget_rect(id).is_some(), "{id:?}");
        }
    }

    #[test]
    fn controls_do_not_overlap_each_other() {
        let frame = build(&model());
        let ids = [
            WidgetId::Back,
            WidgetId::Help,
            WidgetId::Export,
            WidgetId::Start,
            WidgetId::SeekBack,
            WidgetId::PlayPause,
            WidgetId::SeekForward,
            WidgetId::End,
            WidgetId::Loop,
            WidgetId::Fullscreen,
            WidgetId::TrimStart,
            WidgetId::TrimEnd,
            WidgetId::ClearTrim,
        ];
        for (i, a) in ids.iter().enumerate() {
            for b in &ids[i + 1..] {
                let (ra, rb) = (rect_of(&frame, *a), rect_of(&frame, *b));
                let apart = ra.right <= rb.left
                    || rb.right <= ra.left
                    || ra.bottom <= rb.top
                    || rb.bottom <= ra.top;
                assert!(apart, "{a:?} {ra:?} overlaps {b:?} {rb:?}");
            }
        }
    }

    #[test]
    fn hit_test_prefers_handles_over_the_track_and_finds_buttons() {
        let mut m = model();
        m.in_ms = Some(30_000);
        let frame = build(&m);
        let handle = rect_of(&frame, WidgetId::HandleIn);
        let (cx, cy) = (
            (handle.left + handle.right) / 2,
            (handle.top + handle.bottom) / 2,
        );
        assert_eq!(frame.hit_test(cx, cy), Some(WidgetId::HandleIn));
        let track = rect_of(&frame, WidgetId::Track);
        assert_eq!(
            frame.hit_test(track.left + 4, (track.top + track.bottom) / 2),
            Some(WidgetId::Track)
        );
        let play = rect_of(&frame, WidgetId::PlayPause);
        assert_eq!(
            frame.hit_test((play.left + play.right) / 2, (play.top + play.bottom) / 2),
            Some(WidgetId::PlayPause)
        );
        assert_eq!(
            frame.hit_test(frame.layout.stage.left + 40, frame.layout.stage.top + 40),
            None
        );
    }

    #[test]
    fn time_axis_round_trips_and_clamps() {
        let span = (100, 1100);
        assert_eq!(x_at_ms(span, 0, 60_000), 100);
        assert_eq!(x_at_ms(span, 60_000, 60_000), 1100);
        assert_eq!(x_at_ms(span, 30_000, 60_000), 600);
        assert_eq!(ms_at_x(span, 600, 60_000), 30_000);
        assert_eq!(ms_at_x(span, -50, 60_000), 0);
        assert_eq!(ms_at_x(span, 5000, 60_000), 60_000);
        assert_eq!(x_at_ms(span, 10, 0), 100);
    }

    #[test]
    fn handles_default_to_the_file_ends_and_follow_the_marks() {
        let mut m = model();
        let frame = build(&m);
        let span = frame.time_span();
        let center = |r: Rect| (r.left + r.right) / 2;
        let hin = rect_of(&frame, WidgetId::HandleIn);
        let hout = rect_of(&frame, WidgetId::HandleOut);
        assert_eq!(center(hin), span.0);
        assert_eq!(center(hout), span.1);
        m.in_ms = Some(45_000);
        let moved = build(&m);
        assert!(center(rect_of(&moved, WidgetId::HandleIn)) > center(hin));
        assert_eq!(center(rect_of(&moved, WidgetId::HandleOut)), span.1);
    }

    #[test]
    fn speed_slider_snaps_to_supported_steps() {
        let rect = Rect::new(0, 0, 700, 20);
        assert_eq!(speed_from_slider_x(&rect, -10), 25);
        assert_eq!(speed_from_slider_x(&rect, 0), 25);
        assert_eq!(speed_from_slider_x(&rect, 700), 200);
        assert_eq!(speed_from_slider_x(&rect, 300), 100);
        for centi in SPEED_STEPS {
            assert_eq!(SPEED_STEPS[speed_index(centi)], centi);
        }
        assert_eq!(SPEED_STEPS[speed_index(110)], 100);
    }

    #[test]
    fn ruler_picks_sparse_enough_ticks() {
        // 90 s over 1000 px is ~11 px/s: 72 px apart needs 10 s.
        assert_eq!(ruler_step_secs(90_000, 1000, 72), 10);
        assert_eq!(ruler_step_secs(3_600_000, 1000, 72), 300);
        assert_eq!(ruler_step_secs(0, 1000, 72), 1);
    }

    #[test]
    fn labels_and_summary_text() {
        assert_eq!(speed_label(100), "1\u{00D7}");
        assert_eq!(speed_label(150), "1.5\u{00D7}");
        assert_eq!(speed_label(25), "0.25\u{00D7}");
        assert_eq!(format_tenths(12_450), "00:12.4");
        assert_eq!(format_tenths(3_725_000), "1:02:05.0");
        let mut m = model();
        assert_eq!(summary_text(&m), "00:00 \u{2192} 01:30  \u{00B7}  1m30s");
        m.in_ms = Some(12_000);
        m.out_ms = Some(31_000);
        m.speed_centi = 150;
        assert_eq!(
            summary_text(&m),
            "00:12 \u{2192} 00:31  \u{00B7}  19s \u{2192} 13s"
        );
        m.in_ms = Some(50_000);
        m.out_ms = Some(50_000);
        assert!(summary_text(&m).starts_with("Nothing selected"));
    }

    #[test]
    fn state_changes_only_touch_the_regions_they_affect() {
        let base = build(&model());
        let mut m = model();
        m.position_ms += 5_000;
        let moved = build(&m);
        let changed: Vec<RegionId> = base
            .regions
            .iter()
            .zip(&moved.regions)
            .filter(|(a, b)| a.ops != b.ops)
            .map(|(a, _)| a.id)
            .collect();
        assert_eq!(changed, vec![RegionId::Controls, RegionId::Timeline]);

        let mut m = model();
        m.speed_centi = 150;
        let sped = build(&m);
        let changed: Vec<RegionId> = base
            .regions
            .iter()
            .zip(&sped.regions)
            .filter(|(a, b)| a.ops != b.ops)
            .map(|(a, _)| a.id)
            .collect();
        assert!(changed.contains(&RegionId::Panel));
        assert!(!changed.contains(&RegionId::TopBar));
    }

    #[test]
    fn stage_tools_only_appear_while_the_stage_is_hovered() {
        let hidden = build(&model());
        let tools = hidden
            .regions
            .iter()
            .find(|r| r.id == RegionId::StageTools)
            .unwrap();
        assert!(tools.ops.is_empty());
        assert!(hidden.widget_rect(WidgetId::RotateLeft).is_none());
        let mut m = model();
        m.stage_hover = true;
        let shown = build(&m);
        assert!(shown.widget_rect(WidgetId::RotateLeft).is_some());
        assert!(shown.widget_rect(WidgetId::ResetView).is_some());
    }

    #[test]
    fn exporting_disables_the_export_look_and_every_widget_has_a_hint() {
        let mut m = model();
        m.exporting = true;
        let frame = build(&m);
        let top = frame
            .regions
            .iter()
            .find(|r| r.id == RegionId::TopBar)
            .unwrap();
        assert!(top
            .ops
            .iter()
            .any(|op| matches!(op, DrawOp::Text { text, .. } if text.starts_with("Exporting"))));
        for (id, _) in &frame.widgets {
            assert!(!id.hint().is_empty());
        }
    }
}
