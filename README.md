# SuperiorIsland

> **Download:** [SuperiorIsland v0.1.0-preview.10 (Portable Windows x64 .exe)](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.10/SuperiorIsland-v0.1.0-preview.10-windows-x64.exe) · [SHA-256](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.10/SuperiorIsland-v0.1.0-preview.10-windows-x64.exe.sha256) · [All Releases](https://github.com/Aaradhy-singh/SuperiorIsland/releases) · [CI Builds](https://github.com/Aaradhy-singh/SuperiorIsland/actions/workflows/ci.yml)

**SuperiorIsland** is a native Windows 10/11 "Dynamic Island" overlay built in pure **Rust 2024 + Win32 + Direct2D/DirectWrite** (with optional Windows DWM Blur/Acrylic and automatic GDI fallback). Designed as a fast, privacy-first alternative to Electron overlays and Windhawk injection mods, it runs as a single standalone ~1.2 MB portable `.exe` with zero idle animation CPU usage.

At rest, it docks as a compact pill (`180x48` DIP, or `140x32` optional Slim mode on maximized windows) along the Top, Bottom, Left, or Right edge of your active monitor, showing live time, media status, weather, Bluetooth alerts, privacy dots, or DND state. Hover, click, or press a hotkey to expand into a **`452x272` DIP 9-tab utility workbench**:

| Tab | What it does |
| --- | --- |
| `MED` | Windows GSMTC media controls, WIC album art, contrast-safe auto accent, interactive scrub seekbar, multi-source switcher, shuffle/repeat, gated WASAPI audio spectrum visualizer, and opt-in synced LRC lyrics |
| `VOL` | Core Audio master volume & mute, per-app WASAPI session volume mixer, microphone mute (`Ctrl+Alt+M`), per-monitor DDC/CI brightness, Wi-Fi & Bluetooth WinRT radio toggles, reversible Night Tint, and Focus Mode alert queue |
| `CLIP` | Privacy-first opt-in clipboard history (off by default): skips password managers & excluded Cloud Clipboard items, inline search filter, pinned clips, and optional memory-only DIB image thumbnails |
| `TMR` | Countdown timer presets, stopwatch with split laps, automatic Pomodoro (`25m / 5m / 15m`) focus cycles, and session-only hourly water reminder |
| `SYS` | 24-sample CPU, GPU, and network sparklines, RAM/Disk/Battery readout, Caps/Num Lock & mic/camera privacy indicators, connected Bluetooth device battery, worker watchdogs, and opt-in metadata-only local AI agent watcher |
| `PLAN` | Interactive monthly calendar with highlighted scheduled UTC tasks, clickable checklist items, quick task entry, Notes/Tasks editor, UTC due reminders, and opt-in Open-Meteo weather |
| `TLS` | Offline power workbench: scientific & financial expression calculator, unit & world timezone converter, `11x11` magnifier color picker (`#RRGGBB`/`HSL`/WCAG contrast), lossless PNG region screenshot + clipboard copy, offline `Windows.Media.Ocr`, and ISO 18004 QR generator |
| `FILE` | Quick file shelf (drag-and-drop files, snippets, pinned apps), native Windows OLE drag-out (`DoDragDrop`), optional `shelf.json` persistence, and opt-in session-scoped Wi-Fi LAN Drop server with QR sharing |
| `STYLE` | 8 themes + light mode + custom accent picker, pill/rounded/square/notch/floating shapes, DWM Blur/Acrylic backdrop, edge docking, hover-open, slim-on-maximized, reduced motion, 4 languages (`en`/`es`/`fr`/`de`), and startup toggle |

### Key shortcuts & design principles

- **`Ctrl+Alt+D`**: Toggle show / hide overlay
- **`Ctrl+Alt+Space`**: Unified Command & Lookup Palette (`=<expr>` math/unit conversion, `><app>` offline Start Menu & `ms-settings:` launcher, `@city` weather switch, or on-demand Dictionary/Wikipedia lookup)
- **`Ctrl+Alt+G`**: Toggle compact `340x54` Game HUD performance strip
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
- compact, topmost overlay (`180x48` collapsed up to `280x48` with weather/DND, `140x32` optional Slim Maximized mode, `340x54` Game HUD strip, `452x272` expanded panel) with spring/settle transitions, reduced-motion option, `hover_open` dwell/leave toggle, multi-edge docking (`Top`/`Bottom`/`Left`/`Right`), post-collapse RAM trim (`EmptyWorkingSet`), and adaptive refresh pacing
- layered window (`WS_EX_LAYERED`) with optional collapsed/Game-HUD/Slim-Maximized click-through mode (`WS_EX_TRANSPARENT`) plus optional GPU DWM Blur / Acrylic companion backdrop window
- nine compact tabs: `MED`, `VOL`, `CLIP`, `TMR`, `SYS`, `PLAN`, `TLS`, `FILE`, and `STYLE` (with Colors, Options, Prefs, and Shell subpages)
- hotkeys & navigation: `Ctrl+Alt+D` show/hide, `Ctrl+Alt+Space` unified Command/Lookup/Calc/Launcher palette, `Ctrl+Alt+G` compact Game HUD strip toggle, `Ctrl+Alt+M` microphone mute toggle, mouse-wheel tab cycling, keyboard navigation (`1..9`, arrows, `Space`, `Esc`), and first-run onboarding tip
- notification-area icon with double-click show/hide, context menu, and Explorer restart recovery
- foreground-app or follow-cursor monitor placement, per-monitor horizontal offset memory, and per-monitor DPI scaling
- fullscreen suppression driven by foreground/window-size events, excluding Explorer desktop and shell windows
- lock/unlock, sleep/resume, and Focus Assist / Do Not Disturb (`SHQueryUserNotificationState`) integration
- JSON settings in `%LOCALAPPDATA%\SuperiorIsland` with 4-language UI strings (`en`, `es`, `fr`, `de`)
- eight selectable color palettes (including a light theme), dynamic WCAG-contrast media album-art / Windows accent tinting, and native custom accent picker
- Style subpages for Colors, Options, Prefs, and Shell: fullscreen suppression, per-user startup, timer sound, pill/rounded/square/notch/floating shapes, DWM backdrop mode, audio spectrum style, lyrics/weather opt-ins, Game HUD toggle, calendar/clock preferences, reduced motion, click-through, follow-cursor, language, notification listener opt-in, docking edge, hover-open, slim-on-maximized, AI Agent watcher opt-in, and Focus Mode
- Direct2D + DirectWrite renderer with automatic GDI fallback on device loss and offscreen double-buffering
- upgraded Media tab (`MED`): WIC-decoded album artwork (`64x64`), vibrant accent color sampling, interactive click/drag timeline scrubber (`TryChangePlaybackPositionAsync`), multi-source session switcher dock, shuffle and repeat mode toggles with `SendInput` (`VK_MEDIA_*`) fallback, play/visibility-gated WASAPI loopback audio spectrum visualizer (`Bars` / `Orb` / `Led` / `Off`, zero idle CPU), and opt-in synced LRC / plain lyrics via `lrclib.net` with bounded local disk cache
- Volume & Quick Controls tab (`VOL`): Core Audio master volume/mute (`IAudioEndpointVolumeCallback` & `IMMNotificationClient`), per-monitor brightness, Per-App WASAPI Session Volume Mixer (up to 4 active playback streams), Wi-Fi & Bluetooth WinRT Radio toggles (`Windows.Devices.Radios`), Microphone master mute (`Ctrl+Alt+M`), reversible display Night Tint via `SetDeviceGammaRamp`, and in-app Focus Mode alert queue
- System tab (`SYS`): live 24-sample CPU, GPU, and Network sparkline charts, RAM/Disk/Battery/Caps+Num Lock/Camera+Mic privacy/DND/Bluetooth status, opt-in metadata-only AI Coding Agents Watcher (`~/.claude`, `~/.codex` timestamps only, `agents_enabled: false`), bounded worker watchdogs, and hourly Water reminder
- Planner tab (`PLAN`): interactive monthly calendar highlighting dates with scheduled UTC tasks from `tasks.txt`, interactive clickable task checkboxes (`- [ ]` / `- [x]`), inline `+ QUICK TASK` entry, Notes/Tasks editor, and opt-in Open-Meteo weather (`°C`/`°F`)
- Offline Power Tools tab (`TLS`): scientific & financial calculator (`200+10%`, `1250*15%`, `2^10`, `5!`, `0xFF`), unit & world timezone converter, virtual-screen `11x11` magnifier-loupe Color Picker (`#RRGGBB`/`rgb()`/`hsl()` & WCAG contrast), pure-Rust lossless PNG region screenshot + `CF_DIB` clipboard copy, offline Windows OCR (`Windows.Media.Ocr`), and pure-Rust ISO 18004 QR code generator
- unified `Ctrl+Alt+Space` Command & Lookup Palette: supports `=<expr>` live calculation/conversion, `><query>` offline Start Menu & `ms-settings:` app launcher (open or pin to Shelf), `@city <name>` weather switch, or on-demand `api.dictionaryapi.dev` + Wikipedia REST lookup
- timer tab (`TMR`) with countdown presets, stopwatch with split laps, and automatic Pomodoro focus/break cycles
- privacy-first clipboard history (`CLIP`, opt-in, off by default): skips password managers & Windows Cloud Clipboard excluded items (`ExcludeClipboardContentFromMonitorProcessing` / `CanIncludeInHistory == 0`), inline search filter, up to 2 pinned clips (preserved across Clear while capture stays on), and optional DIB image thumbnails (all memory-only, wiped when disabled)
- enhanced File Shelf (`FILE`): drag-and-drop files, paste snippets/paths, pin Start Menu apps/`ms-settings:` shortcuts, native Windows OLE file drag-out (`DoDragDrop`) onto Explorer/Chrome/Discord, opt-in `shelf.json` persistence, and opt-in session-scoped local Wi-Fi **LAN Drop** server (`TcpListener` + 16-hex token + QR sharing/upload into `Downloads\SuperiorIsland Drop`)
- local Notes and Tasks editor with a guided quick-task/due-time toolbar and UTC tray reminders (`notes.txt` & `tasks.txt`, capped at 4096 UTF-16 units / 8 KiB each)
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

- **Direct Portable Windows x64 EXE (`v0.1.0-preview.10`):** [Download SuperiorIsland-v0.1.0-preview.10-windows-x64.exe](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.10/SuperiorIsland-v0.1.0-preview.10-windows-x64.exe)
- **SHA-256 Checksum (`v0.1.0-preview.10`):** [SuperiorIsland-v0.1.0-preview.10-windows-x64.exe.sha256](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.1.0-preview.10/SuperiorIsland-v0.1.0-preview.10-windows-x64.exe.sha256)
- **All GitHub Releases & Previous Previews:** [GitHub Releases page](https://github.com/Aaradhy-singh/SuperiorIsland/releases)
- **Automated Branch Builds (`.exe` artifacts):** [Windows CI workflow runs](https://github.com/Aaradhy-singh/SuperiorIsland/actions/workflows/ci.yml)

It is an unsigned, standalone portable Windows 10/11 x64 executable (~1.2 MB),
not an installer. Because this repository is private, you must be signed into a
GitHub account with repository access to download releases or CI artifacts.
If the `v0.1.0-preview.10` tag workflow is still building, grab the latest
`SuperiorIsland-windows-x64` artifact directly from the Windows CI workflow run
or check the Releases page for `v0.1.0-preview.9`.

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
