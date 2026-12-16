# SuperiorIsland

SuperiorIsland is an original, native Windows top-edge island based on the
best architectural ideas found in open-source Dynamic Island projects:

- modular feature tabs
- event-driven toast and alert handling
- idle sleeping and refresh-rate pacing
- per-monitor DPI awareness
- fullscreen suppression
- privacy-first opt-in clipboard and notification modules
- native Win32 overlays instead of Electron or Windhawk process hooks
- zero idle animation rendering

## Current status

The repository currently contains a native Rust/Win32 MVP:

- one-instance mutex
- per-monitor DPI awareness
- compact, topmost overlay (`180x48` collapsed; `380x224` expanded, logical pixels) with spring/settle transitions, reduced-motion option, and adaptive refresh pacing
- layered window (`WS_EX_LAYERED`) with optional collapsed click-through mode (`WS_EX_TRANSPARENT`) toggled in Style or the tray menu
- seven compact tabs for Media, Volume, Clipboard, Timer, System, Files, and Style (with Colors, Options, and Prefs subpages)
- `Ctrl+Alt+D` show/hide hotkey plus opt-in keyboard navigation (`Focus Overlay` in tray menu) and first-run onboarding tip
- notification-area icon with double-click show/hide, context menu, and Explorer restart recovery
- foreground-app or follow-cursor monitor placement, per-monitor horizontal offset memory, and per-monitor DPI scaling
- fullscreen suppression driven by foreground/window-size events, excluding Explorer desktop and shell windows
- lock/unlock and sleep/resume suppression/recovery via Windows session and power notifications
- JSON settings in `%LOCALAPPDATA%\SuperiorIsland` with 4-language UI strings (`en`, `es`, `fr`, `de`)
- eight selectable color palettes, including a light theme, plus a native custom accent picker
- Style subpages for colors, options, and prefs, including fullscreen suppression, per-user startup, timer sound, pill/rounded/square/notch/floating shapes, reduced motion, click-through, follow-cursor, language, and notification listener opt-in
- Direct2D + DirectWrite renderer with automatic GDI fallback on device loss and offscreen double-buffering
- event-driven camera and microphone privacy indicators via Windows `CapabilityAccessManager`, plus Caps Lock / Num Lock state in the System tab
- event-driven Core Audio callbacks (`IAudioEndpointVolumeCallback` & `IMMNotificationClient`) for immediate volume/mute/device alerts
- bounded worker watchdogs with panic isolation (`catch_unwind`) and bounded automatic recovery
- opt-in `UserNotificationListener` runtime gated by package identity (`GetCurrentPackageFullName`) plus sparse MSIX scaffolding under `packaging/`
- opt-in timer/focus completion sound, disabled by default
- timer tab with countdown presets, stopwatch, and automatic focus/break cycles
- optional hourly water reminder with pause/resume/reset and a Windows tray alert
- privacy-safe defaults for clipboard text/images and notifications
- Windows media-session title/artist/status plus previous, play/pause, and next controls
- Windows master output volume/mute state with 5% step and mute controls
- Windows monitor brightness controls on displays that expose the standard monitor API
- CPU, memory, battery, and aggregate network throughput in a dedicated System tab
- explicit opt-in, memory-only clipboard history (text up to 4 items / 2 KiB + optional DIB image thumbnails up to 2 items), click-to-re-copy, per-item `[X]` delete, and clear
- local-only file shelf with drag-and-drop, four-item bound, click-to-open, and clear
- local Notes and Tasks editor with a guided quick-task/due-time toolbar; each file is capped at 4096 UTF-16 units and 8 KiB under `%LOCALAPPDATA%\SuperiorIsland\`
- explicit UTC due-time task reminders delivered through the notification-area icon
- modular feature registry
- headless `--selftest`, live Windows `--probe`, and `--screenshot <dir>` BMP render modes

The media provider uses Windows Global System Media Transport Controls on a
background COM worker. It refreshes every 750 ms only while the Media tab is
active and the island is expanded and visible; no-session and provider-
unavailable states are shown without blocking the window thread. The
integration has not been validated against a live media player/session in this
environment.

Master volume and mute use Core Audio's default render endpoint on a separate
COM worker with `IAudioEndpointVolumeCallback` and `IMMNotificationClient`
callbacks for immediate external volume/device alerts. Brightness controls
target the overlay's current monitor and show unavailable when Windows or the
display does not expose brightness control; DDC/CI physical monitor adjustment
remains unverified where displays do not expose it.

System status uses Windows APIs on a background worker, refreshing once per
second only while the System tab is open and visible. CPU and network rates need
two samples, so they are initially shown as unavailable; memory load, battery,
and network counters are reported as unavailable when Windows cannot provide
them. Battery behavior on physical hardware has not been validated here.

Clipboard capture is off by default and can be enabled from its separate tab
(with a separate opt-in toggle for DIB image thumbnails). When enabled, clipboard
notifications are handled by a worker that captures bounded Unicode text (up to
4 items, 2 KiB each) and optional thumbnails (up to 2 images), held strictly in
memory and cleared when disabled. Clicking a text item re-copies it to the
clipboard, `[X]` deletes an item, and Clear removes all history. Clipboard
contents are never written to settings or logs.

Windows `UserNotificationListener` support is implemented behind a runtime
package-identity check (`GetCurrentPackageFullName`); the standalone portable
`.exe` safely reports `"needs MSIX"` until registered via a signed sparse/full
MSIX package (see [PACKAGING_SPIKE.md](PACKAGING_SPIKE.md) and
`packaging/build-sparse-msix.ps1`). Interactive multi-monitor, fullscreen game,
locked-desktop, and sleep/resume GUI sessions still need end-to-end physical
validation.

## Download

The Windows x64 preview executable is published on the
[GitHub Releases page](https://github.com/Aaradhy-singh/SuperiorIsland/releases).
It is a portable preview build, not an installer. The repository is private, so
only users with repository access can download it.

## Build

Requirements:

- Windows 10/11
- Rust stable MSVC
- Visual Studio Build Tools with C++ workload or Windows SDK

```powershell
cargo run -- --selftest
cargo run -- --probe
cargo run -- --screenshot .\screenshots
cargo run -- --theme ocean
cargo build --release
```

Available themes are `midnight`, `ocean`, `sunset`, `forest`, `rose`,
`lavender`, `graphite`, and `light`. Select them in the Style tab or use
`--theme <name>`. In-app selections are saved and applied immediately; the
command-line option updates the saved choice before the app starts.

The startup option adds or removes a per-user Windows Run entry and does not
require administrator access. The countdown, stopwatch, Pomodoro cycle, and hourly water reminder are
session-only; they continue while the island is hidden but are not restored
after the app exits. Timers sleep until their next deadline when no live
countdown display needs per-second updates; hidden windows are not repainted.
The water reminder is started from the System tab and
notifies through the Windows notification-area icon. Timer/focus sound is
opt-in in Style settings; listening for notifications from other apps is not
implemented. Microsoft's notification-listener API requires a manifest
capability and user permission; the current standalone portable executable has
no package identity. Supporting it will require an identity-bearing package
option in addition to the portable executable. See the
[Windows notification listener requirements](https://learn.microsoft.com/windows/apps/develop/notifications/app-notifications/notification-listener).
Pomodoro mode runs
25-minute focus sessions, 5-minute short breaks, and a 15-minute break after
every four completed focus sessions. The file shelf stores up to four paths in memory; it does not copy, persist, or
inspect dropped file contents. Notes and tasks are stored locally in
`%LOCALAPPDATA%\SuperiorIsland\notes.txt` and `tasks.txt`; both are capped at
4096 UTF-16 units and 8 KiB, and are never synced or logged by the app. Tasks
use a plain-text checklist (one item per line, using `- [ ]` for open and
`- [x]` for complete). To opt into a due alert, write an open task as
`- [ ] @2026-12-17T09:30Z | Task title`; the timestamp must be UTC. The app
checks reminders while running and alerts once per unchanged open task; removing
or completing and re-adding a task can re-arm it. Overdue open tasks can alert
again after restart.

## Design inspirations

- [WinUltra](https://github.com/Gxmi2006/WinUltra): simple startup and privacy controls
- [WindyLand](https://github.com/shabab239/WindyLand): MIT module architecture and pacing
- [Tomte](https://github.com/xditya/tomte-windows): MIT shelf, search and privacy UX
- [Windhawk Dynamic Island](https://github.com/ramensoftware/windhawk-mods): theme concepts
- [FluentFlyout](https://github.com/unchihugo/FluentFlyout): GPL media and volume UX

These repositories are design references only; SuperiorIsland does not copy
their code or assets. FluentFlyout is GPL-3.0-or-later, so its implementation
must remain separate from this MIT-licensed project.
