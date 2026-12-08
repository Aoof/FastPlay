# Editor redesign plan (Clipchamp-style layout, no new features)

Status: proposal, not started. Branch context: `feature/edit-mode-trim`.

## Goal

Make the existing edit features (trim, speed, mute, export) discoverable and
mouse-first, the way Clipchamp lays out an editor: a preview stage in the
middle, a timeline docked at the bottom, a properties panel on the right and a
single Export button top-right. **No new capabilities.** Every control maps to
a `SessionCommand` / `InputEvent` that already exists.

Player mode stays exactly as it is today (full-bleed video, auto-hiding
timeline). The redesign applies only while edit mode is on, so first-frame,
seek and present performance in normal playback are untouched.

## What exists today (inventory)

| Feature | How it is reached now |
| --- | --- |
| Open file / drop / folder queue | Ctrl+O, drag-drop, PageUp/PageDown |
| Recent files + resume | Ctrl+Shift+O modal list |
| Play / pause, ±5 s seek, frame step | Space, arrows, Ctrl+F / Ctrl+B |
| Scrub | Hover bottom 48 px, drag the thin track |
| In / Out (trim) | I / O, Shift+I / Shift+O, drag markers in edit mode |
| Loop range / auto-replay | R |
| Speed | `[` `]` `\` |
| Mute | M |
| Volume | Wheel / menu |
| Export (trim + speed + mute) | Enter in edit mode, Ctrl+Shift+E, edit-bar button |
| FFmpeg missing -> install | Yes/No prompt on export |
| Rotate, zoom/pan, reset view | Ctrl+R / Ctrl+E, wheel, Ctrl+drag, Ctrl+0 |
| Screenshot, subtitles, decode info | Ctrl+S, S, backtick |
| Fullscreen / frameless / fit / half | Ctrl+H, Ctrl+Shift+S, Ctrl+W, Ctrl+Q |
| Help | Hold H |
| Edit mode | E, Media > Edit Mode; a 40 px bar of text buttons over the video |

Pain points: edit controls are text pills floating over the video; In/Out is
a "set marker at playhead" model with no visual clip; speed is `-`/`+` with no
idea of the range; export has no visible home; the timeline is a 4 px track
that only shows on hover.

## Target layout (editor view)

```
+-----------------------------------------------------------------------+
| [<- Back to player]   clip-name.mp4                      [ Export  ] |  top bar 48 px
+-----------------------------------------------------------+-----------+
|                                                           | [Speed ]  |
|                                                           |  0.25x .. |
|                     preview stage                         |  slider   |
|               (video aspect-fit, dark backdrop)           |  presets  |
|                                                           |-----------|
|                                                           | [Audio ]  |
|            [rotate L] [rotate R] [reset view]  (on hover) |  Mute     |
+-----------------------------------------------------------+-----------+
|   |<   <<5   [>]   5>>   >|     00:12.4 / 01:30.0     [loop] [full]  |  player controls 44 px
+-----------------------------------------------------------------------+
| [trim start here] [trim end here] [clear trim]      kept 19.0 s -> 12.7 s |  timeline toolbar 36 px
| 0:00    0:10    0:20    0:30    0:40    0:50    1:00    1:10    1:20 |  ruler 20 px
| [spk] |####[=========== kept clip ===========]#####################| |  track 56 px
|            ^ handle                          ^ handle     | playhead |
+-----------------------------------------------------------------------+
```

Mapping each Clipchamp element to an existing feature:

| Clipchamp element | FastPlay control | Existing command |
| --- | --- | --- |
| Top-right Export button | Export (accent, primary) | `run_export` / `ExportRange` |
| Export progress screen | Button becomes "Exporting..." with indeterminate bar; status toast on finish/fail | existing export `SessionEvent`s |
| Back to home | "Back to player" leaves edit mode | `ToggleEditMode` |
| Player controls under preview | Start, -5 s, play/pause, +5 s, end, time readout, loop, fullscreen | `SeekRelativeSeconds`, `TogglePause`, `ToggleLoopRange`, `ToggleBorderlessFullscreen`; start/end = seek to In/Out (existing seek path) |
| Clip on track with green edge handles | One clip bar spanning the file; handles are In/Out; outside region dimmed | `SetInPointAt` / `SetOutPointAt` (drag already exists) |
| Scissors / trim actions in timeline toolbar | "Trim start here" / "Trim end here" / "Clear trim" | `SetInPoint`, `SetOutPoint`, `ClearInPoint` + `ClearOutPoint` |
| Playhead with grab handle | Taller playhead line + top knob, drag to scrub | existing scrub path in `timeline_ui` |
| Track header speaker icon | Mute toggle at track start | `ToggleMute` |
| Right panel "Speed" tab | Slider snapping to the existing rate steps, preset chips (0.5x, 1x, 1.5x, 2x), reset | `StepPlaybackRate`, `ResetPlaybackRate` |
| Right panel "Audio" tab | Mute switch (same state as the track icon) | `ToggleMute` |
| Floating toolbar over preview | Rotate L/R, reset view (shown on stage hover) | `RotateCounterClockwise`, `RotateClockwise`, `ResetView` |
| Home "your videos" / import | Empty state: big drop zone + "Open file" button + recent list | `OpenFileDialog`, recent overlay data |
| Keyboard shortcuts dialog | "?" button in top bar opens the help overlay | `ShowHelp` / `HideHelp` |

All keyboard shortcuts keep working unchanged.

## Interaction rules

- **Trim is the clip.** The track shows one bar for the whole file. When
  In/Out are unset the handles sit at the file ends (matches
  `edit_mode::resolve_range`). Dragging a handle moves the mark and previews
  that frame (already implemented); the region outside is dimmed and hatched.
- **Playhead and handles never fight.** Handle grab zone is the 12 px handle
  itself, not a radius around a 1 px line; anywhere else on the track scrubs.
  Clicking the ruler jumps the playhead.
- **Live summary.** The toolbar always shows kept length and, if speed is not
  1x, the resulting length (reuse `edit_bar::summary_text`).
- **Active states are visible.** Muted track turns the clip bar's audio stripe
  grey and the speaker icon struck through; non-1x speed shows a badge on the
  clip bar ("1.5x").
- **Export states.** Idle -> "Export"; FFmpeg missing -> same button, first
  click shows the existing install prompt; running -> disabled "Exporting...";
  done -> toast "Saved clip-name_trim.mp4"; error -> toast with the message.
- **Hover feedback** on every button; tooltips show the keyboard shortcut
  ("Trim start here (I)").
- **Entering edit view** grows the window to at least 1100x700 client if it is
  smaller (existing `set_window_client_size`), centred; leaving restores the
  previous size. Below 900 px wide the right panel collapses and its two
  controls move into the timeline toolbar.
- **Fullscreen in editor view** hides the panels (pure preview); Esc returns.

## Visual language

Own palette, not Clipchamp's: near-black stage `#111`, panels `#1b1b1f`,
dividers `#2a2a30`, text `#e8e8ea` / secondary `#9a9aa2`, single accent (the
current orange `[246,120,52]`) for Export, clip handles, playhead and active
toggles. Segoe UI Variable 13 px for text; icons from the system
**Segoe Fluent Icons** font (fallback **Segoe MDL2 Assets** on Windows 10), so
no image assets ship. 8 px corner radius on panels and the clip bar, 6 px on
buttons. Dark title bar via `DWMWA_USE_IMMERSIVE_DARK_MODE` while in editor view.

## Implementation plan

Constraints honoured: native Win32, CPU-rasterised BGRA overlays composited
by the GPU (same as today), no UI framework, unsafe code only in `src/ffi/*`,
all actions through `SessionCommand`, no change to decode, clock or queues.

### Phase 1: layout model and stage inset (foundation)

1. New `src/render/editor_layout.rs` (pure, unit-tested): from client size,
   return rects for top bar, stage, properties panel, player controls,
   timeline toolbar, ruler, track; plus the compact variant under 900 px.
2. Stage inset for video: pass an optional stage `RECT` to the present path
   so `aspect_fit_rect` fits into the stage instead of the full output. Both
   `render_video_surface` and `render_video_surface_tone_mapped` call
   `aspect_fit_rect`, so this is one parameter threaded through
   `Presenter::render` -> `ffi::d3d11`. Zoom/pan clamp and `screen_to_content`
   math in `viewport.rs` use the stage rect too. Clear-colour for the area
   outside the stage becomes the panel colour.
3. Generalise `timeline_quad_vertices` into `rect_quad_vertices(rect, viewport)`
   so any overlay bitmap can be placed at an arbitrary client rect.

### Phase 2: widget kit (pure + raster)

4. `src/render/widgets.rs`: a tiny immediate-mode description, e.g.
   `enum Widget { Button{id, rect, icon, label, state}, Toggle, Slider{steps}, Text, ClipBar{...} }`
   and `hit_test(widgets, x, y) -> Option<WidgetId>`. Pure, tested.
5. Extend `overlay_raster.rs` with icon-glyph and text drawing helpers backed
   by the existing GDI `DrawTextW` path in `ffi::d3d11` (add the icon font).
6. Replace `EditButton` with a `WidgetId` enum covering every control in the
   mapping table; keep a single `handle_widget_click` in `main.rs` that maps to
   commands (successor of `handle_edit_button`).

### Phase 3: panels

7. Top bar + Export button states (reuse `exporting` flag; add toast on the
   existing completion event).
8. Player controls row (time readout with tenths, reuses snapshot position).
9. Timeline panel: ruler with adaptive tick spacing, clip bar with handles,
   dimmed outside-trim region, playhead with knob, speaker icon, speed badge.
   Move marker drag and scrub logic in `timeline_ui.rs` to the new track rect;
   replace radius grabbing with handle-rect grabbing.
10. Properties panel: Speed (slider over the existing rate step table + presets)
    and Audio (mute switch). Slider drag issues repeated `StepPlaybackRate`
    toward the target step, so no new rate values are introduced.
11. Stage hover toolbar: rotate L/R, reset view.

### Phase 4: entry, exit and empty state

12. Editor view enter/exit: window grow/restore, dark title bar, hide the
    floating player timeline, Esc / "Back to player" to leave.
13. Empty state (no media): drop zone + "Open file" button + up to 5 recent
    entries (data from `RecentFiles`), replacing the text-only idle overlay.
14. Remove the old 40 px edit bar (`render/edit_bar.rs`), keeping its
    `summary_text` / `speed_label` helpers (move to the timeline toolbar).

### Phase 5: polish and validation

15. Tooltips with shortcut hints; keyboard focus untouched.
16. Re-raster only on model change (dedup like `sync_overlay`); the playhead
    is a separate small overlay so moving it does not re-raster the track.
17. Validate: unit tests for layout/hit-testing; manual runs at 1100x700,
    900 px compact, 4K/HiDPI (scale all px by DPI), HDR file in editor view
    (stage inset on the tone-mapped and PQ paths), software-fallback file,
    resize while exporting, device loss while in editor view.

## Explicitly not included (would be new features)

Split/cut in the middle, multiple clips, undo/redo, timeline zoom, thumbnail
filmstrip, audio waveform, export resolution/quality picker, export progress
percentage, fades, text, media library, "show in folder". Each can be a
separate request; thumbnails and waveform would need a second decoder or
FFmpeg pass and should be judged against the hot-path rules first.

## Conflicts with ARCHITECTURE.md / AGENTS.md to sign off

- **Present path change**: the stage inset alters the video dest rect in both
  SDR and HDR present paths (§17, §21). It is geometry only, no new copies or
  formats, but it touches the hot path and needs re-validation of the HDR
  and software-fallback paths.
- **UI scope**: §4 says "minimal custom controls". This adds a custom widget
  kit (still no framework, no webview). Needs explicit approval.
- **DPI**: overlays are currently in raw pixels; the new panels must scale
  with DPI, which the current overlays do not.
- Player mode is unchanged, so performance priorities 1-4 are not affected
  outside edit mode.

## Decisions (resolved)

- Editor view is never the default: the app always starts in player view; E / Media > Edit Mode enters it.
- Speed and Audio live in the right-hand properties panel (collapsing into the timeline toolbar when compact).
- On entering the editor the window grows to fill the screen's width or height, whichever the video's aspect ratio reaches first (`editor_layout::fit_window_client_size`, wired in Phase 4).
- Fitting the video into the stage is accepted: geometry only (stage rect threaded through `ViewTransform`, used by both the SDR video-processor and HDR/tone-map paths).
- "Minimal custom controls" and other design rules are waived for the editor. The keyboard-first setup must keep working unchanged: every control stays a mirror of an existing shortcut.
- All editor metrics scale with the window's DPI and are recomputed every tick from the live client size and `GetDpiForWindow`, so moving the window to another monitor re-lays-out (and re-presents) automatically.

## Status: implemented

Phases 1-5 are done: DPI-aware layout and stage inset (`render::editor_layout`), display-list UI and widgets (`render::editor_ui`), region-wise overlay painting (`Presenter::set_editor_frame`), mouse handling (`app::editor_ui`), window grow/restore on entering and leaving the editor, and click routing so editor controls do not drag a frameless window or toggle fullscreen.

Verified: unit tests, a headless render of the editor through the real rasterizer, and a scripted run of the app with a generated clip (enter editor, presets, mute, handle drag, scrub, Esc restores the window).

Deferred: a clickable empty state with recent files (the existing "Drop a file to play" screen is unchanged; the editor refuses to open with no file), a dark title bar, and tooltips beyond the hover hint in the top bar. The accent colour is blue (the earlier text said orange; the colours in the old edit bar were BGRA).
