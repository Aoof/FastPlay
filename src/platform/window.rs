use crate::{
    ffi::dxgi::{NativeWindowInner, ResizeRequest},
    platform::{input::InputEvent, menu::MenuBarMode},
};

pub struct NativeWindow {
    inner: NativeWindowInner,
}

impl NativeWindow {
    pub fn create(
        title: &str,
        width: u32,
        height: u32,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Self::create_with_preferences(title, width, height, false, MenuBarMode::Visible)
    }

    pub fn create_with_preferences(
        title: &str,
        width: u32,
        height: u32,
        frameless_windowed: bool,
        menu_bar_mode: MenuBarMode,
    ) -> Result<Self, Box<dyn std::error::Error>> {
        Ok(Self {
            inner: NativeWindowInner::create(
                title,
                width,
                height,
                frameless_windowed,
                menu_bar_mode,
            )?,
        })
    }

    pub fn set_title(&self, title: &str) {
        self.inner.set_title(title);
    }

    pub fn pump_messages(&self) -> Result<(), Box<dyn std::error::Error>> {
        self.inner.pump_messages()?;
        Ok(())
    }

    pub fn is_open(&self) -> bool {
        self.inner.is_open()
    }

    pub fn wait_for_messages(&self, timeout_ms: u32) {
        self.inner.wait_for_messages(timeout_ms);
    }

    pub fn take_resize_request(&self) -> Option<ResizeRequest> {
        self.inner.take_resize_request()
    }

    pub fn clear_modal_tick(&self) {
        self.inner.clear_modal_tick();
    }

    pub fn take_input_events(&self, out: &mut Vec<InputEvent>) {
        self.inner.take_input_events(out);
    }

    pub fn resize_for_content(&self, content_width: u32, content_height: u32, center: bool) {
        self.inner
            .resize_for_content(content_width, content_height, center);
    }

    pub fn fit_window_to_content(&self, content_width: u32, content_height: u32) {
        self.inner
            .fit_window_to_content(content_width, content_height);
    }

    pub fn set_window_client_size(&self, content_width: u32, content_height: u32) {
        self.inner
            .set_window_client_size(content_width, content_height);
    }

    pub fn toggle_borderless_fullscreen(&self) {
        self.inner.toggle_borderless_fullscreen();
    }

    pub fn toggle_frameless_windowed(&self) -> bool {
        self.inner.toggle_frameless_windowed()
    }

    /// Advance the menu bar to its next mode and return the new mode.
    pub fn cycle_menu_bar_mode(&self) -> MenuBarMode {
        self.inner.cycle_menu_bar_mode()
    }

    pub fn is_frameless_windowed(&self) -> bool {
        self.inner.is_frameless_windowed()
    }

    pub fn is_borderless(&self) -> bool {
        self.inner.is_borderless()
    }

    pub fn client_size(&self) -> Result<(u32, u32), Box<dyn std::error::Error>> {
        self.inner.client_size()
    }

    /// Editor view geometry for click routing; `None` when it is off.
    pub fn set_editor_stage(&self, stage: Option<crate::render::Rect>) {
        self.inner
            .set_editor_stage(stage.map(|r| (r.left, r.top, r.right, r.bottom)));
    }

    /// Largest client size that fits the monitor's work area.
    pub fn max_client_size(&self) -> Option<(u32, u32)> {
        self.inner.max_client_size()
    }

    /// DPI of the window's current monitor (96 = 100%).
    pub fn dpi(&self) -> u32 {
        self.inner.dpi()
    }

    pub fn cursor_client_position(&self) -> Result<Option<(i32, i32)>, Box<dyn std::error::Error>> {
        self.inner.cursor_client_position()
    }

    /// A left press (without Ctrl) since the last call, as a client position.
    pub fn take_left_press(&self) -> Option<(i32, i32)> {
        self.inner.take_left_press()
    }

    pub fn is_left_button_down(&self) -> bool {
        self.inner.is_left_button_down()
    }

    pub fn is_ctrl_held(&self) -> bool {
        self.inner.is_ctrl_held()
    }

    pub(crate) fn raw_window(&self) -> &NativeWindowInner {
        &self.inner
    }
}
