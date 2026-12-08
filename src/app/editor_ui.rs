//! Mouse interaction for the editor view.
//!
//! The display list and widget table come from `render::editor_ui`; this turns
//! presses, drags and hovers on those widgets into the same `SessionCommand`s
//! the keyboard sends, so mouse and keyboard stay in step. Keyboard shortcuts
//! are untouched and keep working everywhere in the editor.

use std::time::{Duration, Instant};

use crate::app::commands::SessionCommand;
use crate::app::session::PlaybackSession;
use crate::media::seek::SeekTarget;
use crate::render::editor_ui::{self, EditorFrame, EditorModel, WidgetId, SPEED_STEPS};

/// How far the +5 s / -5 s buttons move, matching the arrow keys.
const SEEK_STEP: Duration = Duration::from_secs(5);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Drag {
    Scrub,
    TrimIn,
    TrimOut,
    Speed,
}

pub struct EditorUiState {
    hover: Option<WidgetId>,
    pressed: Option<WidgetId>,
    drag: Option<Drag>,
    was_down: bool,
    scrub_was_paused: bool,
    scrub_origin: Option<Duration>,
    preview: Option<Duration>,
    help_open: bool,
    export_requested: bool,
    shown: bool,
}

impl EditorUiState {
    pub fn new() -> Self {
        Self {
            hover: None,
            pressed: None,
            drag: None,
            was_down: false,
            scrub_was_paused: false,
            scrub_origin: None,
            preview: None,
            help_open: false,
            export_requested: false,
            shown: false,
        }
    }

    pub fn is_dragging(&self) -> bool {
        matches!(self.drag, Some(Drag::Scrub | Drag::TrimIn | Drag::TrimOut))
    }

    /// The Export button was pressed since the last call; the event loop owns
    /// the FFmpeg and save-dialog flow.
    pub fn take_export_request(&mut self) -> bool {
        std::mem::take(&mut self.export_requested)
    }

    /// Remove the editor's controls (leaving edit mode, borderless fullscreen).
    pub fn hide(
        &mut self,
        session: &mut PlaybackSession,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.shown || self.drag.is_some() || self.help_open {
            self.drag = None;
            self.pressed = None;
            self.hover = None;
            self.preview = None;
            self.scrub_origin = None;
            if self.help_open {
                self.help_open = false;
                session.apply_command(SessionCommand::HideHelp, Instant::now())?;
            }
            session.set_editor_frame(None)?;
            self.shown = false;
        }
        Ok(())
    }

    /// Backspace during a drag puts the playhead back where it started.
    pub fn cancel_drag(
        &mut self,
        session: &mut PlaybackSession,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if let Some(origin) = self.scrub_origin {
            session.scrub_seek(SeekTarget::new(origin), self.scrub_was_paused, now)?;
            if !self.scrub_was_paused && session.is_paused() {
                session.apply_command(SessionCommand::TogglePause, now)?;
            }
        }
        self.drag = None;
        self.pressed = None;
        self.scrub_origin = None;
        self.preview = None;
        Ok(())
    }

    fn model(
        &self,
        session: &PlaybackSession,
        position: Duration,
        duration: Duration,
        size: (u32, u32),
        stage_hover: bool,
    ) -> EditorModel {
        EditorModel {
            width: size.0,
            height: size.1,
            scale_pct: session.display_scale_pct(),
            position_ms: position.min(duration).as_millis() as u64,
            duration_ms: duration.as_millis() as u64,
            in_ms: session.in_point().map(|d| d.as_millis() as u64),
            out_ms: session.out_point().map(|d| d.as_millis() as u64),
            paused: session.is_paused(),
            looping: session.auto_replay() || session.loop_range(),
            muted: session.is_muted(),
            speed_centi: session.speed_centi(),
            exporting: session.is_exporting(),
            file_name: session
                .current_source()
                .and_then(|s| {
                    s.path()
                        .file_name()
                        .map(|n| n.to_string_lossy().into_owned())
                })
                .unwrap_or_default(),
            hover: self.hover,
            pressed: self.pressed,
            stage_hover,
        }
    }

    /// Run once per UI-loop pass while the editor view is up.
    pub fn update(
        &mut self,
        session: &mut PlaybackSession,
        duration: Duration,
        latched_press: Option<(i32, i32)>,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let size = session.window().client_size()?;
        let cursor = session.window().cursor_client_position()?;
        let down = session.window().is_left_button_down();
        let ctrl = session.window().is_ctrl_held();

        let snapshot = session.snapshot(now);
        let shown_position = self
            .preview
            .or(self.scrub_origin.map(|_| snapshot.position))
            .unwrap_or(snapshot.position)
            .min(duration);

        // Hover is resolved against the previous frame's geometry; widget
        // rectangles do not depend on hover state, so one rebuild settles it.
        let mut model = self.model(session, shown_position, duration, size, false);
        let mut frame = editor_ui::build(&model);
        let hover = cursor.and_then(|(x, y)| frame.hit_test(x, y));
        let stage_hover = cursor.is_some_and(|(x, y)| frame.layout.stage.contains(x, y));
        if hover != self.hover || stage_hover != model.stage_hover {
            self.hover = hover;
            model = self.model(session, shown_position, duration, size, stage_hover);
            frame = editor_ui::build(&model);
        }

        // A press acts on the latched position so quick clicks are never lost.
        let pressed_at = if ctrl {
            None
        } else {
            latched_press.or_else(|| (!self.was_down && down).then_some(cursor).flatten())
        };
        if let Some((x, y)) = pressed_at {
            if let Some(widget) = frame.hit_test(x, y) {
                self.press(session, &frame, &model, widget, x, now)?;
            }
        } else if down && self.drag.is_some() {
            if let Some((x, _)) = cursor {
                self.drag_to(session, &frame, &model, x, now)?;
            }
        }
        if !down && self.was_down {
            self.release(session, now)?;
        }
        self.was_down = down;

        // Rebuild once more if the interaction changed what is drawn.
        let fresh_position = self
            .preview
            .unwrap_or_else(|| session.snapshot(now).position)
            .min(duration);
        let final_model = self.model(session, fresh_position, duration, size, stage_hover);
        let final_frame = editor_ui::build(&final_model);
        session.set_editor_frame(Some(&final_frame))?;
        self.shown = true;
        Ok(())
    }

    fn press(
        &mut self,
        session: &mut PlaybackSession,
        frame: &EditorFrame,
        model: &EditorModel,
        widget: WidgetId,
        x: i32,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        let duration = Duration::from_millis(model.duration_ms);
        let span = frame.time_span();
        self.pressed = Some(widget);
        match widget {
            WidgetId::Track | WidgetId::Ruler => {
                self.begin_drag(session, Drag::Scrub, now);
                self.drag_to(session, frame, model, x, now)?;
            }
            WidgetId::HandleIn => {
                self.begin_drag(session, Drag::TrimIn, now);
                self.drag_to(session, frame, model, x, now)?;
            }
            WidgetId::HandleOut => {
                self.begin_drag(session, Drag::TrimOut, now);
                self.drag_to(session, frame, model, x, now)?;
            }
            WidgetId::SpeedSlider => {
                self.drag = Some(Drag::Speed);
                self.drag_to(session, frame, model, x, now)?;
            }
            WidgetId::Export => {
                if !model.exporting {
                    self.export_requested = true;
                }
            }
            WidgetId::Back => session.apply_command(SessionCommand::ToggleEditMode, now)?,
            WidgetId::Help => {
                self.help_open = !self.help_open;
                session.apply_command(
                    if self.help_open {
                        SessionCommand::ShowHelp
                    } else {
                        SessionCommand::HideHelp
                    },
                    now,
                )?;
            }
            WidgetId::Start => {
                let to = Duration::from_millis(model.range_ms().0);
                session.apply_command(SessionCommand::Seek(SeekTarget::new(to)), now)?;
            }
            WidgetId::End => {
                let (_, end) = model.range_ms();
                let to = Duration::from_millis(end)
                    .min(duration.saturating_sub(Duration::from_millis(250)));
                session.apply_command(SessionCommand::Seek(SeekTarget::new(to)), now)?;
            }
            WidgetId::SeekBack => {
                let to = session.snapshot(now).position.saturating_sub(SEEK_STEP);
                session.apply_command(SessionCommand::Seek(SeekTarget::new(to)), now)?;
            }
            WidgetId::SeekForward => {
                let to = (session.snapshot(now).position + SEEK_STEP).min(duration);
                session.apply_command(SessionCommand::Seek(SeekTarget::new(to)), now)?;
            }
            WidgetId::PlayPause => session.apply_command(SessionCommand::TogglePause, now)?,
            WidgetId::Loop => session.apply_command(SessionCommand::ToggleLoopRange, now)?,
            WidgetId::Fullscreen => {
                session.apply_command(SessionCommand::ToggleBorderlessFullscreen, now)?
            }
            WidgetId::RotateLeft => {
                session.apply_command(SessionCommand::RotateCounterClockwise, now)?
            }
            WidgetId::RotateRight => session.apply_command(SessionCommand::RotateClockwise, now)?,
            WidgetId::ResetView => session.apply_command(SessionCommand::ResetView, now)?,
            WidgetId::TrimStart => session.apply_command(SessionCommand::SetInPoint, now)?,
            WidgetId::TrimEnd => session.apply_command(SessionCommand::SetOutPoint, now)?,
            WidgetId::ClearTrim => {
                session.apply_command(SessionCommand::ClearInPoint, now)?;
                session.apply_command(SessionCommand::ClearOutPoint, now)?;
            }
            WidgetId::TrackMute | WidgetId::AudioMute => {
                session.apply_command(SessionCommand::ToggleMute, now)?
            }
            WidgetId::SpeedPreset(index) => {
                let preset = editor_ui::SPEED_PRESETS
                    .get(index as usize)
                    .copied()
                    .unwrap_or(100);
                set_speed(session, preset, now)?;
            }
            WidgetId::SpeedReset => {
                session.apply_command(SessionCommand::ResetPlaybackRate, now)?
            }
            WidgetId::SpeedDown => {
                session.apply_command(SessionCommand::StepPlaybackRate(-1), now)?
            }
            WidgetId::SpeedUp => session.apply_command(SessionCommand::StepPlaybackRate(1), now)?,
        }
        let _ = span;
        Ok(())
    }

    fn begin_drag(&mut self, session: &mut PlaybackSession, drag: Drag, now: Instant) {
        self.drag = Some(drag);
        self.scrub_was_paused = session.is_paused();
        self.scrub_origin = Some(session.snapshot(now).position);
    }

    fn drag_to(
        &mut self,
        session: &mut PlaybackSession,
        frame: &EditorFrame,
        model: &EditorModel,
        x: i32,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        match self.drag {
            Some(Drag::Speed) => {
                if let Some(rect) = frame.widget_rect(WidgetId::SpeedSlider) {
                    set_speed(session, editor_ui::speed_from_slider_x(&rect, x), now)?;
                }
            }
            Some(drag) => {
                let ms = editor_ui::ms_at_x(frame.time_span(), x, model.duration_ms);
                let target = Duration::from_millis(ms);
                if self.preview == Some(target) {
                    return Ok(());
                }
                self.preview = Some(target);
                match drag {
                    Drag::TrimIn => {
                        session.apply_command(SessionCommand::SetInPointAt(target), now)?
                    }
                    Drag::TrimOut => {
                        session.apply_command(SessionCommand::SetOutPointAt(target), now)?
                    }
                    _ => {}
                }
                // Previews pause-after-seek, like timeline scrubbing: it avoids
                // resetting the audio sink on every intermediate target.
                session.scrub_seek(SeekTarget::new(target), true, now)?;
            }
            None => {}
        }
        Ok(())
    }

    fn release(
        &mut self,
        session: &mut PlaybackSession,
        now: Instant,
    ) -> Result<(), Box<dyn std::error::Error>> {
        if self.is_dragging() && !self.scrub_was_paused {
            if let Some(target) = self.preview {
                if session.position_is_in_active_range(target) {
                    session.scrub_seek(SeekTarget::new(target), false, now)?;
                }
            }
        }
        self.drag = None;
        self.pressed = None;
        self.scrub_origin = None;
        self.preview = None;
        Ok(())
    }
}

/// Walk the session's speed steps until `centi` is reached.
fn set_speed(
    session: &mut PlaybackSession,
    centi: u32,
    now: Instant,
) -> Result<(), Box<dyn std::error::Error>> {
    let current = editor_ui::speed_index(session.speed_centi()) as i32;
    let target = editor_ui::speed_index(centi) as i32;
    debug_assert!(SPEED_STEPS.len() > target as usize);
    let step: i8 = if target > current { 1 } else { -1 };
    for _ in 0..(target - current).abs() {
        session.apply_command(SessionCommand::StepPlaybackRate(step), now)?;
    }
    Ok(())
}
