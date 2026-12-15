# Roadmap

## Phase 1: stable native shell

- [ ] Direct2D/DirectWrite rendering
- [ ] layered click-through window
- [x] foreground-monitor positioning and per-monitor DPI scaling
- [x] foreground fullscreen suppression
- [x] lock/unlock suppression via Windows session notifications
- [ ] VSYNC/adaptive frame pacing
- [x] settings persistence
- [x] per-user startup toggle
- [x] notification-area tray menu and Explorer restart recovery
- [x] single-instance mutex with existing-window activation on relaunch

The shell now includes a 180x48 logical-pixel collapsed pill and a 380x224
expanded panel with separate Media, Volume, Clipboard, Timer, System, Files,
and Style tabs, persisted color presets, privacy-safe clipboard/notification defaults,
and a headless self-test. The Media panel uses Windows GSMTC for current track
metadata and playback controls, refreshing on a 750 ms timer only while its tab
is active, expanded, and visible. It runs on a background COM worker; live
media-player integration has not been verified.
Launching the executable again signals the existing instance and reveals its
overlay instead of silently starting another copy.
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
interaction remains unverified. CPU utilization, memory load, and battery
status are available in a separate System tab. Sampling runs on a worker and
is requested once per second only while that tab is visible; CPU is unavailable
until two valid samples exist.
Battery status has not been verified on physical battery hardware.
The file shelf accepts up to four dropped paths, opens an item only after a
user click, and keeps paths in memory without copying or persisting files.

## Phase 2: core utility

- [x] Windows media sessions, track metadata, and transport controls
- [x] Core Audio master volume/mute state and user controls
- [x] countdown timer with presets, pause/resume, adjustment, and restart
- [x] stopwatch with pause/resume and reset
- [x] Pomodoro focus and break cycles
- [x] opt-in system sound on countdown completion and focus/break transitions
- [x] opt-in session-only hourly water reminder with tray notification
- [x] CPU, memory, battery, and aggregate network throughput panel
- [ ] immediate volume/device event notifications
- [x] refresh active volume/brightness providers on device-change messages
- [x] monitor brightness controls where supported by Windows
- [ ] device events
- [x] opt-in clipboard text history (bounded and memory-only)
- [ ] clipboard image history
- [x] bounded local file shelf with drag-in and click-to-open
- [ ] notification opt-in listener
- [x] privacy camera/microphone indicators (event-driven CapabilityAccessManager watcher) and Caps/Num Lock state in System tab

## Phase 3: polish

- [x] in-app palette picker with eight color themes
- [x] custom accent color picker
- [x] colors/options subpages in Style settings
- [x] selectable pill, rounded-rectangle, square, notch, and floating overlay shapes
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

## Phase 5: feature suite

The reference projects combine many distinct utilities. Add them as focused,
opt-in modules while keeping the island compact and the shared shell responsive:

- [x] session-only hourly water reminder
- [x] bounded local notes and plain-text checklist editor
- [x] explicit UTC due-time task reminders through the notification-area icon
- [ ] device status/events
- [ ] event-driven volume/device alerts
- [x] lock-key status (Caps/Num Lock in System tab)
- [ ] Windows notification listener with explicit privacy controls
- [ ] clipboard images/snippets with explicit opt-in, limits, and clear controls
- [ ] onboarding, comprehensive settings center, and keyboard navigation
- [ ] reduced-motion option and per-monitor placement
- [ ] optional AI integrations only after the core modules and permission model
  are established

The Windows notification listener is intentionally not exposed in the current
portable executable: Microsoft's API requires a manifest capability and user
permission, and the standalone binary has no package identity. See
[PACKAGING_SPIKE.md](PACKAGING_SPIKE.md) for the evaluated sparse/full MSIX path
and signing requirements; do not silently scrape notification contents from other applications.

Do not copy source code or assets from reference projects. Preserve the MIT
license of SuperiorIsland and review third-party licenses before any reuse.
