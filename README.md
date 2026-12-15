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
- compact, topmost rounded overlay (180x48 collapsed; 380x224 expanded, logical pixels)
- seven compact tabs for Media, Volume, Clipboard, Timer, System, Files, and Style
- `Ctrl+Alt+D` show/hide hotkey
- notification-area icon with double-click show/hide, a context menu, and Explorer restart recovery
- foreground-monitor positioning with per-monitor DPI scaling
- fullscreen suppression driven by foreground/window-size events, excluding Explorer desktop and shell windows
- lock/unlock suppression driven by Windows session notifications
- JSON settings in `%LOCALAPPDATA%\SuperiorIsland`
- eight selectable color palettes, including a light theme, plus a native custom accent picker
- Style subpages for colors and options, including fullscreen suppression, per-user startup, timer sound, and pill/rounded/square/notch/floating shapes
- double-buffered GDI rendering with DPI-scaled Segoe UI typography and immediate worker/clipboard updates
- event-driven camera and microphone privacy indicators via Windows CapabilityAccessManager, plus Caps Lock / Num Lock state in the System tab
- opt-in timer/focus completion sound, disabled by default
- timer tab with countdown presets, stopwatch, and automatic focus/break cycles
- optional hourly water reminder with pause/resume/reset and a Windows tray alert
- privacy-safe defaults for clipboard and notifications
- Windows media-session title/artist/status plus previous, play/pause, and next controls
- Windows master output volume/mute state with 5% step and mute controls
- Windows monitor brightness controls on displays that expose the standard monitor API
- CPU, memory, battery, and aggregate network throughput in a dedicated System tab
- explicit opt-in, text-only clipboard history with per-item delete and clear controls
- local-only file shelf with drag-and-drop, four-item bound, click-to-open, and clear
- local Notes and Tasks editor; each is capped at 4096 UTF-16 units and 8 KiB,
  and saved under `%LOCALAPPDATA%\SuperiorIsland\`
- explicit UTC due-time task reminders delivered through the notification-area icon
- modular feature registry
- headless `--selftest` mode and live Windows `--probe` diagnostic mode

The media provider uses Windows Global System Media Transport Controls on a
background COM worker. It refreshes every 750 ms only while the Media tab is
active and the island is expanded and visible; no-session and provider-
unavailable states are shown without blocking the window thread. The
integration has not been validated against a live media player/session in this
environment.

Master volume and mute use Core Audio's default render endpoint on a separate
COM worker. The default endpoint is re-enumerated on each Volume-tab refresh,
every 750 ms while the tab is active; active Volume/System providers also
refresh on Windows device-change messages. Volume controls only act after a
user click. Physical audio-device behavior has not been
validated in this environment. Brightness controls target the overlay's
current monitor and show unavailable when Windows or the display does not
expose brightness control; physical monitor behavior has not been validated.

System status uses Windows APIs on a background worker, refreshing once per
second only while the System tab is open and visible. CPU and network rates need
two samples, so they are initially shown as unavailable; memory load, battery,
and network counters are reported as unavailable when Windows cannot provide
them. Battery behavior on physical hardware has not been validated here.

Clipboard capture is off by default and can be enabled from its separate tab.
When enabled, clipboard notifications are handled by a worker that reads only
Unicode text; history is limited to four items and 2 KiB per item, is held only
in memory, and is cleared when capture is disabled. Clicking an item deletes
it, and the Clear control removes the full history. Clipboard contents are
never written to settings or logs. Live clipboard interaction has not been
validated in this environment.

Device events and Windows Notifications remain placeholders; see
[PACKAGING_SPIKE.md](PACKAGING_SPIKE.md) for the `UserNotificationListener` MSIX/signing feasibility evaluation. Direct2D rendering,
adaptive refresh pacing, and a comprehensive settings center remain future work.
The Style tab provides color and basic behavior/shape options, but not every
planned app preference. DPI/monitor
and fullscreen behavior have unit coverage for their geometry rules, but have not been
exercised on multiple physical displays or in fullscreen games/apps.
Lock/unlock suppression is implemented with Windows session notifications but
has not been tested on a locked desktop.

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
