# FastPlay v0.5.1

FastPlay `0.5.1` adds a full editor view for trim, speed, mute and export, and
keeps the keyboard-first player unchanged.

## Highlights

### Editor view (press `E`)

- The window grows to fill the screen and the video sits in a preview stage;
  leaving edit mode restores the previous window size.
- Top bar with **Back to player**, the file name and **Export**.
- Timeline with a ruler, one clip bar with draggable trim handles, a draggable
  playhead, **Trim start / Trim end / Clear trim**, and the kept length
  (including the length after a speed change).
- Right panel for **Speed** (slider, 0.5x / 1x / 1.5x / 2x chips, reset) and
  **Audio** (mute switch). Narrow windows fold the panel into the toolbar.
- Everything scales with display DPI and follows the window between monitors.
- Every control mirrors an existing shortcut; keyboard handling is unchanged.

### Edit mode

- Trim, speed up and mute, then export to MP4. Speed changes re-encode
  (H.264/AAC); plain trims and mute-only exports stream-copy when the cut allows.

## Packaging

- This release ships the portable ZIP only (`fastplay-0.5.1-windows-x86_64-portable.zip`).
  No MSI is attached to this release.
- Built against the current FFmpeg 8.1 shared build (`avcodec-63`). The
  portable bundle no longer includes `pkgconf`, which that FFmpeg build does
  not ship.
