<p align="center">
  <img src="assets/superior-island.png" alt="SuperiorIsland logo" width="96" height="96" />
</p>

# SuperiorIsland

> **Download:** [GitHub Releases](https://github.com/Aaradhy-singh/SuperiorIsland/releases) · [Latest Published Release (`v0.1.0-preview.11`)](https://github.com/Aaradhy-singh/SuperiorIsland/releases/tag/v0.1.0-preview.11) · [Automated Windows CI Builds](https://github.com/Aaradhy-singh/SuperiorIsland/actions/workflows/ci.yml)

**SuperiorIsland** is a native Windows 10/11 "Dynamic Island" overlay built in pure **Rust 2024 + Direct3D 11 + DirectComposition + HLSL Pixel Shaders + Direct2D/DirectWrite** (hardware-composited `WS_EX_NOREDIRECTIONBITMAP` DXGI flip-sequential swapchain with frame-latency VSync waitable pacing and automatic `UpdateLayeredWindow` + GDI fallback). Designed as a fast, privacy-first alternative to Electron overlays and Windhawk injection mods, it runs as a single standalone ~1.46 MB portable `.exe` with zero idle CPU usage and a custom embedded app & tray icon (`assets/superior-island.ico`).

At rest, it docks near the top screen edge with adjustable spacing (`14` DIP default; `10`/`14`/`18`/`24` DIP presets) as a compact `204x42` DIP pill (`280x42` max with weather/DND, or `144x30` in optional Slim mode on maximized windows) along the Top, Bottom, Left, or Right edge of your active monitor. Use the header mode icon or right-click menu to switch what the collapsed pill displays: **Time & Media** (`ClockMedia`, default), **Net Speed**, **CPU / GPU / RAM** (`Telemetry`), **Time & Weather**, or **Battery**. Hover (expands after dwell and smoothly collapses back when the cursor leaves unless pinned open), click, right-click anywhere on the pill, or press a hotkey to smoothly morph into a **`496x304` DIP icon-first 9-tab utility workbench** with live header hover tooltips:

| Tab | What it does |
| --- | --- |
| `Media` | Windows GSMTC playback controls (Previous, Play/Pause, Next), WIC album art, contrast-safe auto accent, interactive click/drag seekbar, multi-source session switcher (`AUTO` + up to 3 sources), and gated WASAPI loopback audio spectrum visualizer (`Bars`, `Orb`, `Led`, `Off`) |
| `Volume` | Core Audio master volume/mute slider, Display Brightness bar (DDC/CI external monitors + WMI laptop panels), per-app WASAPI playback mixer (up to 3 active streams), and 8 Quick Action icon tiles (Wi-Fi, Bluetooth, Mic Mute `Ctrl+Alt+M`, Night Light, Color Picker, Region Shot, Offline OCR, Lock PC) |
| `Clipboard` | Privacy-first opt-in clipboard history (off by default): skips password managers & Cloud Clipboard excluded items, keeps up to 4 Unicode text entries (2 KiB each), supports pinning, and includes opt-in memory-only image thumbnails (up to 2 images across `CF_DIB`/`CF_DIBV5`/`PNG`/`CF_BITMAP`/`CF_HDROP`) |
| `Timer` | Countdown timer presets (`5`, `10`, `25 MIN` + `-1`/`+1 MIN`), Stopwatch with split laps, and Focus Pomodoro (`25m / 5m / 15m`) cycles |
| `System` | Visual 24-sample CPU, GPU, and Network area-line chart cards plus RAM, Disk, and Battery/Power progress bar meters |
| `Plan` | Interactive monthly calendar paired with local clock and opt-in Open-Meteo weather (`°C`/`°F`, preset & custom cities) |
| `Shelf` | Quick file & app shelf (`MAX_SHELF_ITEMS = 6`): add any files, documents, media (`.docx`, `.pdf`, `.pptx`, `.png`, `.jpg`, `.mp3`, `.mp4`), folders, desktop shortcuts, or Store/UWP (`shell:AppsFolder\...`) apps via `ADD FILE / APP`, `ADD APP`, drag-and-drop, or clipboard `PASTE`, shown with live Windows shell icons (`src/icons.rs`), native OLE drag-out (`DoDragDrop`), and opt-in `shelf.json` persistence |
| `Tools` (`...`) | Offline utility workbench: `11x11` magnifier Color Picker (`#RRGGBB`/`rgb()`/`hsl()` + WCAG contrast + Copy HEX/RGB), lossless PNG region screenshot + offline `Windows.Media.Ocr`, and pure-Rust ISO 18004 QR code generator |
| `Style` | **16 scrollable theme presets across 9 HLSL pixel shaders** (`Liquid Glass` default, `Snowfall`, `Pitch Dark`, `Midnight Obsidian`, `Tokyo Night`, `Nord`, `Midnight Slate`, `Obsidian Gold`, `Obsidian Interface`, `GitHub Dark`, `Night Owl`, `Everforest`, `Gruvbox`, `Monokai`, `One Dark`, `Solarized Dark`), custom accent picker, UI scale (`85%`–`130%`), top-edge spacing (`10`–`24` px), collapsed pill view selector, spring animations, shapes, DWM Blur/Acrylic backdrop, edge docking, hover-open, 4 languages (`en`/`es`/`fr`/`de`), and Hide/Startup/Quit controls |

### Key shortcuts & design principles

- **Hover or click**: Hover over the pill (`hover_open` is on by default) to spring-expand, and move your cursor off to smoothly collapse back (use the header Pin icon or right-click menu to keep it pinned open)
- **Right-click anywhere on the island** (or tray icon): Quick context menu to switch all **16 themes**, pick **Collapsed Pill View** (`Time & Media`, `Net Speed`, `CPU / GPU / RAM`, `Time & Weather`, `Battery`), set **Top Edge Spacing** (`10/14/18/24 px`), change UI scale (`85%`/`100%`/`115%`/`130%`), switch spring style/backdrop/shape/edge, Pin, Hide, Remove from Startup & Quit, or Exit
- **`Ctrl+Alt+D`**: Toggle show / hide overlay
- **`Ctrl+Alt+Space`**: Unified Command & Lookup Palette (`=<expr>` math/unit conversion, `><app>` offline Start Menu & `ms-settings:` launcher, `@city` weather switch, or on-demand Dictionary/Wikipedia lookup)
- **`Ctrl+Alt+G`**: Toggle compact Telemetry pill / Game HUD strip
- **`Ctrl+Alt+M`**: Toggle microphone master mute
- **Architectural & privacy guarantees**:
  - Modular 9-tab workbench with background COM/WinRT workers (UI never blocks on device queries or Shell icon extraction)
  - Event-driven toast/alert handling, idle sleeping, monitor refresh-rate pacing, and post-collapse RAM trimming
  - Per-monitor DPI awareness and fullscreen app suppression (excluding Explorer desktop)
  - Strict privacy-by-default opt-ins for clipboard capture, clipboard images, notifications, weather, and local agent status
  - Native Win32 overlay instead of Electron or Windhawk process hooks, with zero idle CPU usage

## Current status

The repository contains a native Rust 2024 / Win32 release build with:

- Single-instance mutex (checked before GPU/window creation) with existing-window activation on relaunch
- Per-monitor DPI awareness (`WM_DPICHANGED`) and custom embedded multi-size **Obsidian Horizon Pill** logo (`assets/superior-island.ico`, `build.rs`, `assets/superior-island.rc`) for the executable and system tray
- Compact topmost overlay (`204x42` collapsed up to `280x42` with weather/DND across `Time & Media`, `Net Speed`, `CPU / GPU / RAM`, `Time & Weather`, and `Battery` modes; `144x30` Slim mode; `496x304` expanded panel, scalable `85%`–`130%`) with 2nd-order physics spring transitions (`Fluid`, `Bouncy`, `Snappy`, `Minimal`), clipped directional tab slides, and VSync swapchain pacing
- Direct3D 11 + DirectComposition (`WS_EX_NOREDIRECTIONBITMAP`) compositor with custom HLSL pixel shaders (`src/shader.hlsl` including animated `LiquidGlass` and `Snowfall`), Direct2D/DirectWrite UI rendering + `Segoe Fluent Icons`, and automatic `UpdateLayeredWindow` + GDI fallback
- Nine-tab icon rail (`Media`, `Volume`, `Clipboard`, `Timer`, `System`, `Plan`, `Shelf`, `Tools`, `Style`), right-click menu on both island and tray icon, Explorer restart recovery (`TaskbarCreated`), fullscreen suppression (excluding desktop), lock/unlock (`WTS`), sleep/resume (`WM_POWERBROADCAST`), and Focus Assist / Do Not Disturb awareness
- JSON settings persisted under `%LOCALAPPDATA%\SuperiorIsland` with 4-language strings (`en`, `es`, `fr`, `de`)
- Headless `--selftest`, live Windows `--probe`, and `--screenshot <dir>` verification modes

### Provider & packaging notes

- **Media (`GSMTC`)**: Refreshes every 750 ms only while visible and expanded on the Media tab, on a background COM worker.
- **Volume & Brightness**: Core Audio (`IAudioEndpointVolumeCallback` & `IMMNotificationClient`) controls output volume/mute and per-app streams; brightness supports DDC/CI external monitors and WMI `WmiMonitorBrightness` internal laptop displays.
- **System & Clipboard**: System counters refresh at 1 Hz only while the System tab is open; CPU and network rates require two samples. Clipboard capture is off by default (`MAX_HISTORY_ITEMS = 4`, `2 KiB` per text item, opt-in memory-only thumbnails up to `2` images) and never persists to disk.
- **Notifications**: Windows `UserNotificationListener` is gated behind a runtime `GetCurrentPackageFullName` check; the standalone portable `.exe` safely reports `"needs MSIX"` until packaged with package identity (see [PACKAGING_SPIKE.md](PACKAGING_SPIKE.md) and `packaging/build-sparse-msix.ps1`).
- **Integration gaps**: Multi-monitor/mixed-DPI live display transitions, physical battery hardware, fullscreen games, locked sessions, and sleep/resume remain manual desktop verification items.

## Download

- **All GitHub Releases:** [GitHub Releases page](https://github.com/Aaradhy-singh/SuperiorIsland/releases) (`v0.1.0-preview.11` is the latest published GitHub Release tag; push a `v*` tag or run `.github/workflows/release.yml` to publish a newer tagged build)
- **Automated Branch Builds (`.exe` artifacts):** [Windows CI workflow runs](https://github.com/Aaradhy-singh/SuperiorIsland/actions/workflows/ci.yml)

The compiled binary is an unsigned standalone portable Windows 10/11 x64 executable (~1.46 MB; `1,460,224` bytes), not an installer. Because this repository is private, you must be signed into GitHub with repository access to download releases or CI artifacts.

## Build

Requirements:

- Windows 10/11
- Rust stable MSVC (`rustfmt`, `clippy`)
- Visual Studio Build Tools with C++ workload or Windows SDK (provides `rc.exe` used by `build.rs` to embed `assets/superior-island.ico`)

```powershell
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
cargo test --all-targets
cargo run -- --selftest
cargo run -- --probe
cargo run -- --screenshot .\screenshots
cargo run -- --theme liquid-glass
cargo build --release
```

Available theme presets in the scrollable **Style → Themes** grid (also selectable via right-click menu or `--theme <name>`) are `liquid-glass` (default), `snowfall`, `pitch-dark`, `midnight-obsidian`, `tokyo-night`, `nord`, `midnight-slate`, `obsidian-gold`, `obsidian-interface`, `github-dark`, `night-owl`, `everforest`, `gruvbox`, `monokai`, `one-dark`, and `solarized-dark` (plus compatibility aliases such as `liquid`, `obsidian`, `aurora`, `cyber`, `prism`, `frosted`, `porcelain`, and `carbon`).

## Design inspirations

- [WinUltra](https://github.com/Gxmi2006/WinUltra): simple startup and privacy controls
- [WindyLand](https://github.com/shabab239/WindyLand): MIT module architecture and pacing
- [Tomte](https://github.com/xditya/tomte-windows): MIT shelf, search and privacy UX
- [Windhawk Dynamic Island](https://github.com/ramensoftware/windhawk-mods) (`dynamic-island-for-windows` v1.4.0 by Himanshu, MIT): dynamic pill sizing, DWM backdrop, album-art accenting, spectrum/lyrics, calendar/weather, Quick Lookup, Bluetooth, Game HUD concepts
- [FluentFlyout](https://github.com/unchihugo/FluentFlyout): GPL media and volume UX

These repositories are design references only; SuperiorIsland does not copy their code or assets. FluentFlyout is GPL-3.0-or-later, so its implementation must remain separate from this MIT-licensed project.
