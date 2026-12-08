use std::time::Duration;

use crate::media::seek::SeekTarget;

/// Commands that may be issued to the coordinator.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SessionCommand {
    TogglePause,
    ToggleSubtitles,
    SaveScreenshot,
    Seek(SeekTarget),
    StepFrameForward,
    StepFrameBackward,
    AdjustVolumeSteps(i16),
    RotateClockwise,
    RotateCounterClockwise,
    ToggleBorderlessFullscreen,
    ToggleFramelessWindowed,
    CycleMenuBarMode,
    ZoomAtCursor {
        delta: i16,
        cursor_x: i32,
        cursor_y: i32,
    },
    ResetView,
    SetInPoint,
    ClearInPoint,
    SetOutPoint,
    /// Move a mark to an explicit time (dragging a timeline handle).
    SetInPointAt(Duration),
    SetOutPointAt(Duration),
    ClearOutPoint,
    ToggleLoopRange,
    ToggleEditMode,
    ToggleMute,
    FitWindow,
    HalfSizeWindow,
    ToggleDecodeInfo,
    StepPlaybackRate(i8),
    ResetPlaybackRate,
    PanBy {
        dx: f32,
        dy: f32,
    },
    ShowHelp,
    HideHelp,
}
