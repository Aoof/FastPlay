pub mod editor_layout;
pub mod editor_ui;
pub mod hdr;
pub mod hdr_validate;
pub mod overlay_raster;
pub mod presenter;
pub mod surface_registry;
pub mod swapchain;
pub mod timeline;

/// An integer pixel rectangle in client coordinates (`right`/`bottom` exclusive).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Rect {
    pub left: i32,
    pub top: i32,
    pub right: i32,
    pub bottom: i32,
}

impl Rect {
    pub const fn new(left: i32, top: i32, right: i32, bottom: i32) -> Self {
        Self {
            left,
            top,
            right,
            bottom,
        }
    }

    pub fn width(&self) -> i32 {
        (self.right - self.left).max(0)
    }

    pub fn height(&self) -> i32 {
        (self.bottom - self.top).max(0)
    }

    pub fn contains(&self, x: i32, y: i32) -> bool {
        x >= self.left && x < self.right && y >= self.top && y < self.bottom
    }
}

/// View transform applied during presentation (zoom + pan).
#[derive(Clone, Copy, Debug)]
pub struct ViewTransform {
    pub zoom: f32,
    pub pan_x: f32,
    pub pan_y: f32,
    pub rotation_quarter_turns: u8,
    /// Where the video may be drawn. `None` means the whole output (player
    /// mode); the editor sets the preview stage so the video aspect-fits into
    /// it and zoom/pan clip to it.
    pub stage: Option<Rect>,
}

impl Default for ViewTransform {
    fn default() -> Self {
        Self {
            zoom: 1.0,
            pan_x: 0.0,
            pan_y: 0.0,
            rotation_quarter_turns: 0,
            stage: None,
        }
    }
}
