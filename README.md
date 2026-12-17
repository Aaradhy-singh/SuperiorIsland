# SuperiorIsland

> **Download:** [SuperiorIsland v0.1.0-preview.12 (Portable Windows x64 .exe)](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.12/SuperiorIsland-v0.1.0-preview.12-windows-x64.exe) · [SHA-256](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.12/SuperiorIsland-v0.1.0-preview.12-windows-x64.exe.sha256) · [Latest Published (`preview.11`)](https://github.com/Aaradhy-singh/SuperiorIsland/releases/tag/v0.1.0-preview.11) · [All Releases](https://github.com/Aaradhy-singh/SuperiorIsland/releases) · [CI Builds](https://github.com/Aaradhy-singh/SuperiorIsland/actions/workflows/ci.yml)

**SuperiorIsland** is a native Windows 10/11 "Dynamic Island" overlay built in pure **Rust 2024 + Direct3D 11 + DirectComposition + HLSL Pixel Shaders + Direct2D/DirectWrite** (hardware-composited `WS_EX_NOREDIRECTIONBITMAP` DXGI flip-sequential swapchain with frame-latency VSync waitable object and automatic `UpdateLayeredWindow` + GDI fallback). Designed as a fast, privacy-first alternative to Electron overlays and Windhawk injection mods, it runs as a single standalone ~1.4 MB portable `.exe` with zero idle CPU usage.

At rest, it docks below the top screen edge with adjustable spacing (`14` DIP default; `10`/`14`/`18`/`24` DIP presets) as a compact `204x42` DIP pill (`280x42` max with weather/DND, or `144x30` in optional Slim mode on maximized windows) along the Top, Bottom, Left, or Right edge of your active monitor. Use the header mode icon or right-click menu to switch what the collapsed pill displays: **Time & Media** (default), **Telemetry HUD** (CPU/GPU/RAM/Disk), **Net Speed**, **Weather**, or **Battery**. Hover (expands on a 55 ms dwell and smoothly collapses back when the cursor leaves the body unless pinned open), click, right-click anywhere on the pill, or press a hotkey to smoothly morph into a **`496x304` DIP icon-first 9-tab utility workbench** with live header hover tooltips:

| Tab | What it does |
| --- | --- |
| `Media` | Windows GSMTC media controls, WIC album art, contrast-safe auto accent, interactive scrub seekbar, multi-source switcher, icon-only shuffle/repeat/lyrics controls, gated WASAPI audio spectrum visualizer, and opt-in synced LRC lyrics |
| `Volume` | Clickable Core Audio master volume & mute slider, clickable Display Brightness bar (DDC/CI external monitors + WMI internal laptop displays), per-app WASAPI session mixer, and 8 compact Quick Action icon tiles (Wi-Fi, Bluetooth, Mic Mute, Night Tint, Color Picker, Region Shot, Offline OCR, and Lock PC) |
| `Clipboard` | Privacy-first opt-in clipboard history (off by default): skips password managers & excluded Cloud Clipboard items, inline search filter, pinned clips, and optional memory-only DIB image thumbnails |
| `Timer` | Countdown timer presets, stopwatch with split laps, and automatic Pomodoro (`25m / 5m / 15m`) focus cycles |
| `System` | Visual 24-sample CPU, GPU, and Network area-line telemetry cards, visual RAM/Disk/Battery bar gauges, and session-only hourly Water reminder |
| `Plan` | Interactive monthly calendar with highlighted scheduled UTC tasks, clickable checklist items, inline `+ Quick Task` entry, UTC due reminders, and opt-in Open-Meteo weather |
| `Shelf` | Quick file shelf (`Paste`, `Pin App`, `LAN Drop`, `Clear`): drag-and-drop files, snippets, pinned apps, native Windows OLE drag-out (`DoDragDrop`), optional `shelf.json` persistence, and opt-in Wi-Fi LAN Drop phone-to-PC QR server |
| `Tools` (`...`) | Offline utility workbench: `11x11` magnifier Color Picker (`#RRGGBB`/`rgb()`/`hsl()`/WCAG contrast), lossless PNG region screenshot + clipboard copy, offline `Windows.Media.Ocr`, and ISO 18004 QR generator |
| `Style` | **18 HLSL-shaded themes** including `Liquid Glass` (`#0B0F19` blur + frosted cards), `Midnight Obsidian`, `Tokyo Night`, `Dracula`, `Rose Pine`, `Nord`, `Catppuccin Mocha`, `Midnight Slate`, `Obsidian Gold`, `Obsidian Interface`, plus custom accent picker, size presets (`85%`–`130%`), top-edge spacing (`10`–`24` px), collapsed pill mode selector, spring animations, shapes, DWM Blur/Acrylic backdrop, edge docking, hover-open, 4 languages (`en`/`es`/`fr`/`de`), and Hide/Startup/Quit controls |

### Key shortcuts & design principles

- **Hover or click**: Hover over the pill (`hover_open` is on by default) to spring-expand, and move your cursor off to smoothly collapse back (use the header Pin icon or right-click menu to keep it pinned open)
- **Right-click anywhere on the island** (or tray icon): Quick context menu to switch all **18 themes**, pick **Collapsed Pill View** (`Time & Media`, `Telemetry HUD`, `Net Speed`, `Weather`, `Battery`), set **Top Edge Spacing** (`10/14/18/24 px`), change UI scale (`85%`/`100%`/`115%`/`130%`), switch spring style/backdrop/shape/edge, Pin, Hide, Remove from Startup & Quit, or Exit
- **`Ctrl+Alt+D`**: Toggle show / hide overlay
- **`Ctrl+Alt+Space`**: Unified Command & Lookup Palette (`=<expr>` math/unit conversion, `><app>` offline Start Menu & `ms-settings:` launcher, `@city` weather switch, or on-demand Dictionary/Wikipedia lookup)
- **`Ctrl+Alt+G`**: Toggle compact `340x52` Game HUD performance strip
- **`Ctrl+Alt+M`**: Toggle microphone master mute
- **Architectural & privacy guarantees**:
  - modular 9-tab workbench with background COM/WinRT workers (UI never blocks on device queries)
  - event-driven toast/alert handling, idle sleeping, monitor refresh-rate pacing, and post-collapse RAM trimming
  - per-monitor DPI awareness and fullscreen app suppression (excluding Explorer desktop)
  - strict privacy-by-default opt-ins for clipboard capture, clipboard images, notifications, online lyrics, weather, and local agent status
  - native Win32 overlay instead of Electron or Windhawk process hooks, with zero idle animation rendering

## Current status

The repository currently contains a native Rust/Win32 release preview:

- one-instance mutex
- per-monitor DPI awareness
- compact, topmost overlay (`204x42` collapsed up to `280x42` with weather/DND, switchable across `Time & Media`, `Telemetry HUD`, `Net Speed`, `Weather`, and `Battery` modes, `144x30` Slim Maximized mode, `272x42` Telemetry strip, `496x304` expanded panel, scalable live from `85%` to `130%`) with 2nd-order physics spring transitions (`Fluid`, `Bouncy`, `Snappy`, `Minimal`), smooth morphing collapsed-to-expanded cross-fade, directional clipped tab-content slides, sliding active tab indicator, hover-glow bloom, reduced-motion option, default hover-to-expand dwell/leave, multi-edge docking (`Top`/`Bottom`/`Left`/`Right`) with `14` DIP default top-edge clearance (`10/14/18/24` presets), post-collapse RAM trim (`EmptyWorkingSet`), and VSync monitor-refresh pacing
- GPU Direct3D 11 + DirectComposition (`WS_EX_NOREDIRECTIONBITMAP`) compositor with custom HLSL pixel shaders (`src/shader.hlsl`), analytical signed-distance-field glass/shadow/caustics, waitable DXGI swapchain frame pacing (`MsgWaitForMultipleObjectsEx` + `timeBeginPeriod(1)` only while animating), and automatic `UpdateLayeredWindow` + GDI fallback (plus optional collapsed click-through mode and DWM Blur/Acrylic backdrop companion window)
- icon-first island header bar (Theme orb pill, Collapsed Pill Mode icon, Top Spacing icon, Scale icon, Pin, Hide, Power/Quit) with top-center hover tooltips, plus a right-click context menu on the island body or tray icon
- nine icon-only floating-dock tabs (`Media`, `Volume`, `Clipboard`, `Timer`, `System`, `Plan`, `Shelf`, overflow `Tools`, `Style` with Colors, Options, Prefs, and Shell subpages)
- hotkeys & navigation: `Ctrl+Alt+D` show/hide, `Ctrl+Alt+Space` unified Command/Lookup/Calc/Launcher palette, `Ctrl+Alt+G` quick Toggle Telemetry pill mode, `Ctrl+Alt+M` microphone mute toggle, mouse-wheel tab cycling, keyboard navigation (`1..9`, arrows, `Space`, `Esc`), and first-run onboarding tip
- notification-area icon with double-click show/hide, context menu, and Explorer restart recovery
- foreground-app or follow-cursor monitor placement, per-monitor horizontal offset memory, and per-monitor DPI scaling
- fullscreen suppression driven by foreground/window-size events, excluding Explorer desktop and shell windows
- lock/unlock, sleep/resume, and Focus Assist / Do Not Disturb (`SHQueryUserNotificationState`) integration
- JSON settings in `%LOCALAPPDATA%\SuperiorIsland` with automatic legacy migration (`ui_version = 4` upgrades legacy presets and switches transitions to smooth `Fluid` physics cleanly) and 4-language UI strings (`en`, `es`, `fr`, `de`)
- **eighteen selectable HLSL-shaded themes** (`Liquid Glass` default `#0B0F19`, `Midnight Obsidian`, `Tokyo Night`, `Dracula`, `Rose Pine`, `Prism`, `Frosted Ice` light mode, `Abyss`, `Emerald`, `Sunset`, `Crimson`, `Violet`, `Sakura`, `Obsidian Gold`, `Midnight Slate`, `Nord`, `Catppuccin Mocha`, and `Obsidian Interface`), dynamic WCAG-contrast media album-art / Windows accent tinting, and native custom accent picker
- Style subpages for Colors, Options, Prefs, and Shell: fullscreen suppression, per-user startup, timer sound, pill/rounded/square/notch/floating shapes, DWM backdrop mode, audio spectrum style, lyrics/weather opt-ins, Telemetry HUD toggle, calendar/clock preferences, reduced motion, click-through, follow-cursor, language, notification listener opt-in, docking edge, top-edge gap, collapsed pill mode, hover-open, and slim-on-maximized
- Direct3D 11 + HLSL + Direct2D/DirectWrite renderer with reusable brush caches, snapshot caching (`CACHED_SNAPS`), automatic layered/GDI fallback on device loss, and offscreen shader BMP screenshot verification
- upgraded Media tab (`MED`): WIC-decoded album artwork (`64x64`), vibrant accent color sampling, interactive click/drag timeline scrubber (`TryChangePlaybackPositionAsync`), multi-source session switcher dock, shuffle and repeat mode toggles with `SendInput` (`VK_MEDIA_*`) fallback, play/visibility-gated WASAPI loopback audio spectrum visualizer (`Bars` / `Orb` / `Led` / `Off`, zero idle CPU), and opt-in synced LRC / plain lyrics via `lrclib.net` with bounded local disk cache
- Volume & Quick Controls tab (`VOL`): clickable Core Audio master volume/mute slider, clickable per-monitor display brightness bar (DDC/CI physical monitors + Windows WMI `WmiMonitorBrightness` internal laptop panels), Per-App WASAPI Session Volume Mixer (up to 4 active playback streams), and 8 compact Quick Action tiles (Wi-Fi & Bluetooth radios, Mic Mute `Ctrl+Alt+M`, Night Tint, Color Picker, Region Screenshot, Offline OCR, and Lock PC)
- System tab (`SYS`): visual 24-sample CPU, GPU, and Network area-line chart cards, visual RAM/Disk/Battery meter bar cards, and hourly Water reminder
- Planner tab (`PLAN`): interactive monthly calendar highlighting dates with scheduled UTC tasks from `tasks.txt`, interactive clickable task checkboxes (`- [ ]` / `- [x]`), inline `+ Quick Task` entry, UTC reminders, and opt-in Open-Meteo weather (`°C`/`°F`)
- Offline Tools tab (`TLS`): virtual-screen `11x11` magnifier-loupe Color Picker (`#RRGGBB`/`rgb()`/`hsl()` & WCAG contrast), pure-Rust lossless PNG region screenshot + `CF_DIB` clipboard copy, offline Windows OCR (`Windows.Media.Ocr`), and pure-Rust ISO 18004 QR code generator
- unified `Ctrl+Alt+Space` Command & Lookup Palette: supports `=<expr>` live calculation/conversion, `><query>` offline Start Menu & `ms-settings:` app launcher (open or pin to Shelf), `@city <name>` weather switch, or on-demand `api.dictionaryapi.dev` + Wikipedia REST lookup
- timer tab (`TMR`) with countdown presets, stopwatch with split laps, and automatic Pomodoro focus/break cycles
- privacy-first clipboard history (`CLIP`, opt-in, off by default): skips password managers & Windows Cloud Clipboard excluded items (`ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInHistory == 0`), inline search filter, up to 2 pinned clips (preserved across Clear while capture stays on), and optional DIB image thumbnails (all memory-only, wiped when disabled)
- enhanced File Shelf (`FILE`): drag-and-drop files, paste snippets/paths, pin Start Menu apps/`ms-settings:` shortcuts, native Windows OLE file drag-out (`DoDragDrop`) onto Explorer/Chrome/Discord, opt-in `shelf.json` persistence, and opt-in session-scoped local Wi-Fi **LAN Drop** server (`TcpListener` + 16-hex token + QR sharing/upload into `Downloads\SuperiorIsland Drop`)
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

- **Next Release Tag (`v0.1.0-preview.12`, triggered on push/tag via GitHub Actions):** [SuperiorIsland-v0.1.0-preview.12-windows-x64.exe](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.12/SuperiorIsland-v0.1.0-preview.12-windows-x64.exe)
- **Published Preview (`v0.1.0-preview.11`):** [Download SuperiorIsland-v0.1.0-preview.11-windows-x64.exe](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.11/SuperiorIsland-v0.1.0-preview.11-windows-x64.exe) · [SHA-256](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.11/SuperiorIsland-v0.1.0-preview.11-windows-x64.exe.sha256)
- **All GitHub Releases & Previous Previews:** [GitHub Releases page](https://github.com/Aaradhy-singh/SuperiorIsland/releases)
- **Automated Branch Builds (`.exe` artifacts):** [Windows CI workflow runs](https://github.com/Aaradhy-singh/SuperiorIsland/actions/workflows/ci.yml)

It is an unsigned, standalone portable Windows 10/11 x64 executable (~1.4 MB; exact current local release build size: `1,409,536` bytes),
not an installer. Because this repository is private, you must be signed into a
GitHub account with repository access to download releases or CI artifacts.
If the `v0.1.0-preview.12` tag workflow has not been pushed/built yet, grab the local `target\release\superior-island.exe` build or download `v0.1.0-preview.11` from Releases.

## Build

Requirements:

- Windows 10/11
- Rust stable MSVC
- Visual Studio Build Tools with C++ workload or Windows SDK

```powershell
cargo run -- --selftest
cargo run -- --probe
cargo run -- --screenshot .\screenshots
cargo run -- --theme liquid
cargo build --release
```

Available themes are `liquid` (default), `obsidian`, `aurora`, `cyber`,
`nebula`, `prism`, `frosted`, `ocean`, `emerald`, `sunset`, `crimson`, `violet`,
`sakura`, `amber`, `carbon`, `nord`, `catppuccin`, and `porcelain` (light mode) —
plus legacy aliases (`midnight`, `graphite`, `tokyo`, `rosepine`, `light`).
Select them in the Style tab, the header theme pill, the right-click context menu,
or `--theme <name>`. In-app selections are saved and applied immediately; the
command-line option updates the saved choice before the app starts.

The startup option adds or removes a per-user Windows Run entry and does not
require administrator access. The countdown, stopwatch, Pomodoro cycle, and hourly water reminder are
session-only; they continue while the island is hidden but are not restored
after the app exits. Timers sleep until their next deadline when no live
countdown display needs per-second updates; hidden windows are not repainted.
The water reminder notifies through the Windows notification-area icon. Timer/focus sound is
opt-in in Style settings; listening for notifications from other apps is opt-in and gated
at runtime by package identity. Microsoft's notification-listener API requires a manifest
capability and user permission; the current standalone portable executable has
no package identity, while `packaging/` provides sparse MSIX scaffolding. See the
[Windows notification listener requirements](https://learn.microsoft.com/windows/apps/develop/notifications/app-notifications/notification-listener).
Pomodoro mode runs
25-minute focus sessions, 5-minute short breaks, and a 15-minute break after
every four completed focus sessions. The file shelf stores up to four file paths, pasted text snippets, or pinned app shortcuts in memory by default (with optional local `shelf.json` persistence when enabled); it does not copy or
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
- [Windhawk Dynamic Island](https://github.com/ramensoftware/windhawk-mods) (`dynamic-island-for-windows` v1.4.0 by Himanshu, MIT): dynamic pill sizing, DWM backdrop, album-art accenting, spectrum/lyrics, calendar/weather, Quick Lookup, Bluetooth, Game HUD concepts
- [FluentFlyout](https://github.com/unchihugo/FluentFlyout): GPL media and volume UX

These repositories are design references only; SuperiorIsland does not copy
their code or assets. FluentFlyout is GPL-3.0-or-later, so its implementation
must remain separate from this MIT-licensed project.
