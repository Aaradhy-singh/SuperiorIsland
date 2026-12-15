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
- separate Media, Volume, and Clipboard tabs instead of one tall stacked panel
- `Ctrl+Alt+D` show/hide hotkey
- foreground-monitor positioning with per-monitor DPI scaling
- fullscreen suppression driven by foreground/window-size events, excluding Explorer desktop and shell windows
- lock/unlock suppression driven by Windows session notifications
- JSON settings in `%LOCALAPPDATA%\SuperiorIsland`
- Midnight, Ocean, and Sunset color presets
- privacy-safe defaults for clipboard and notifications
- Windows media-session title/artist/status plus previous, play/pause, and next controls
- Windows master output volume/mute state with 5% step and mute controls
- explicit opt-in, text-only clipboard history with per-item delete and clear controls
- modular feature registry
- headless `--selftest` mode

The media provider uses Windows Global System Media Transport Controls on a
background COM worker. It refreshes every 750 ms only while the Media tab is
active and the island is expanded and visible; no-session and provider-
unavailable states are shown without blocking the window thread. The
integration has not been validated against a live media player/session in this
environment.

Master volume and mute use Core Audio's default render endpoint on a separate
COM worker. The default endpoint is re-enumerated on each Volume-tab refresh,
so device changes are reflected on the next 750 ms update; volume controls
only act after a user click. Physical audio-device behavior has not been
validated in this environment.

Clipboard capture is off by default and can be enabled from its separate tab.
When enabled, clipboard notifications are handled by a worker that reads only
Unicode text; history is limited to four items and 2 KiB per item, is held only
in memory, and is cleared when capture is disabled. Clicking an item deletes
it, and the Clear control removes the full history. Clipboard contents are
never written to settings or logs. Live clipboard interaction has not been
validated in this environment.

System, Timer, Shelf, and Notifications remain placeholders. Direct2D rendering,
adaptive refresh pacing, and a full settings UI remain future work. DPI/monitor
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
cargo run -- --theme ocean
cargo build --release
```

Available theme names are `midnight`, `ocean`, and `sunset`. A selected theme
is saved to the local settings file and takes effect the next time the app
starts.

## Design inspirations

- [WinUltra](https://github.com/Gxmi2006/WinUltra): simple startup and privacy controls
- [WindyLand](https://github.com/shabab239/WindyLand): MIT module architecture and pacing
- [Tomte](https://github.com/xditya/tomte-windows): MIT shelf, search and privacy UX
- [Windhawk Dynamic Island](https://github.com/ramensoftware/windhawk-mods): theme concepts
- [FluentFlyout](https://github.com/unchihugo/FluentFlyout): GPL media and volume UX

GPL-covered concepts require review and attribution before direct implementation reuse.
