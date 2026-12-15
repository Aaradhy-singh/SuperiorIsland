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

The repository currently contains a native Rust/Win32 executable skeleton:

- one-instance mutex
- per-monitor DPI awareness
- topmost overlay window
- `Ctrl+Alt+D` show/hide hotkey
- JSON settings in `%LOCALAPPDATA%\SuperiorIsland`
- modular feature registry
- event bus
- headless `--selftest` mode

The next implementation phase is media integration, notifications, clipboard,
themes, Direct2D rendering, monitor-safe positioning, and a settings UI.

## Build

Requirements:

- Windows 10/11
- Rust stable MSVC
- Visual Studio Build Tools with C++ workload or Windows SDK

```powershell
cargo run -- --selftest
cargo build --release
```

## Design inspirations

- [WinUltra](https://github.com/Gxmi2006/WinUltra): simple startup and privacy controls
- [WindyLand](https://github.com/shabab239/WindyLand): MIT module architecture and pacing
- [Tomte](https://github.com/xditya/tomte-windows): MIT shelf, search and privacy UX
- [Windhawk Dynamic Island](https://github.com/ramensoftware/windhawk-mods): theme concepts
- [FluentFlyout](https://github.com/unchihugo/FluentFlyout): GPL media and volume UX

GPL-covered concepts require review and attribution before direct implementation reuse.
