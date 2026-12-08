//! Edit-mode state: a modal layer over playback for trimming, speeding up and
//! muting a clip before export.
//!
//! The mode itself holds no playback state. Speed comes from the session's
//! playback rate and mute from the audio path, so what you preview is exactly
//! what gets exported. `PlaybackSession` owns one `EditModeState`.

use std::time::Duration;

/// Hint shown when edit mode is entered.
pub const ENTER_HINT: &str = "EDIT: I/O mark, [ ] speed, M mute, Enter export, Esc exit";

#[derive(Debug, Default)]
pub struct EditModeState {
    active: bool,
}

impl EditModeState {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn is_active(&self) -> bool {
        self.active
    }

    /// Flip the mode and return the new state.
    pub fn toggle(&mut self) -> bool {
        self.active = !self.active;
        self.active
    }

    pub fn exit(&mut self) {
        self.active = false;
    }
}

/// The export range in edit mode: a missing In defaults to the start of the
/// file and a missing Out to its end, so speed and mute can be applied to a
/// whole file without marking anything.
pub fn resolve_range(
    in_point: Option<Duration>,
    out_point: Option<Duration>,
    duration: Option<Duration>,
) -> (Option<Duration>, Option<Duration>) {
    (
        Some(in_point.unwrap_or(Duration::ZERO)),
        out_point.or(duration),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn toggles_and_exits() {
        let mut mode = EditModeState::new();
        assert!(!mode.is_active());
        assert!(mode.toggle());
        assert!(mode.is_active());
        assert!(!mode.toggle());
        mode.toggle();
        mode.exit();
        assert!(!mode.is_active());
    }

    #[test]
    fn no_marks_means_whole_file() {
        assert_eq!(
            resolve_range(None, None, Some(secs(90))),
            (Some(Duration::ZERO), Some(secs(90)))
        );
    }

    #[test]
    fn one_mark_defaults_the_other_end() {
        assert_eq!(
            resolve_range(Some(secs(10)), None, Some(secs(90))),
            (Some(secs(10)), Some(secs(90)))
        );
        assert_eq!(
            resolve_range(None, Some(secs(30)), Some(secs(90))),
            (Some(Duration::ZERO), Some(secs(30)))
        );
    }

    #[test]
    fn explicit_marks_win_and_unknown_duration_stays_open() {
        assert_eq!(
            resolve_range(Some(secs(5)), Some(secs(8)), Some(secs(90))),
            (Some(secs(5)), Some(secs(8)))
        );
        assert_eq!(
            resolve_range(None, None, None),
            (Some(Duration::ZERO), None)
        );
    }
}
