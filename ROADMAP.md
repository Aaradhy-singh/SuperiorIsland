# Roadmap

## Phase 1: stable native shell

- [ ] Direct2D/DirectWrite rendering
- [ ] layered click-through window
- [x] foreground-monitor positioning and per-monitor DPI scaling
- [x] foreground fullscreen suppression
- [x] lock/unlock suppression via Windows session notifications
- [ ] VSYNC/adaptive frame pacing
- [x] settings persistence
- [ ] tray menu and single-instance IPC

The shell now includes a 180x48 logical-pixel collapsed pill and a 380x224
expanded panel with separate Media, Volume, and Clipboard tabs, persisted color
presets, privacy-safe clipboard/notification defaults, and a headless self-test. The
Media panel uses Windows GSMTC for current track metadata and playback controls,
refreshing on a 750 ms timer only while its tab is active, expanded, and visible.
It runs on a
background COM worker; live media-player integration has not been verified.
Master volume/mute state and 5% adjustment/mute controls use the default Core
Audio render endpoint on a separate worker; default endpoint lookup repeats
while the Volume tab is active. Physical audio-device behavior is unverified.
The window follows the foreground app's monitor, scales layout dimensions on
`WM_DPICHANGED`, and suppresses itself when the foreground client area covers the
monitor. Explorer desktop and shell windows are excluded from fullscreen
detection, and fullscreen comparison uses the foreground client area, so the
overlay remains visible on the desktop. Those monitor/fullscreen behaviors
have geometry unit tests but still need physical multi-monitor and
fullscreen integration testing. Lock/unlock notifications also suppress and
restore the overlay; a locked-desktop test
remains outstanding. Clipboard is now an explicit opt-in, text-only, bounded
in-memory history in its own tab with delete/clear controls; capture is disabled
by default, clipboard contents are never persisted or logged, and live clipboard
interaction remains unverified. System remains an explicitly planned placeholder.

## Phase 2: core utility

- [x] Windows media sessions, track metadata, and transport controls
- [x] Core Audio master volume/mute state and user controls
- [ ] immediate volume/device event notifications
- [ ] brightness controls
- [ ] battery and network events
- [x] opt-in clipboard text history (bounded and memory-only)
- [ ] clipboard image history
- [ ] file shelf drag-in and drag-out
- [ ] notification opt-in listener
- [ ] privacy camera/microphone indicators

## Phase 3: polish

- [x] theme presets
- [ ] custom accent
- [ ] pill, notch and floating-window shapes
- [ ] spring/settle animation curve
- [ ] reduced-motion setting
- [ ] multi-monitor follow cursor and per-monitor memory
- [ ] keyboard navigation
- [ ] localization
- [ ] screenshot/diagnostic self-test

## Phase 4: reliability

- [ ] provider watchdogs
- [ ] device-loss recovery
- [ ] high-DPI screenshot tests
- [ ] fullscreen integration tests
- [ ] unplugged monitor tests
- [ ] sleep/resume tests
- [ ] crash and module-failure isolation
