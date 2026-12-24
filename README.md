<div align="center">

<img src="assets/superior-island.png" alt="SuperiorIsland Logo" width="108" height="108" />

# SuperiorIsland

**A native, GPU-composited Dynamic Island for Windows 10/11, Linux (Wayland & X11), and macOS.**  
Built in **Rust 2024** — **Direct3D 11 + DirectComposition + HLSL + Direct2D** on Windows (`~2.1 MiB` standalone `.exe` at `v0.3.0`, static CRT) and **`wgpu` + WGSL + `tiny-skia`** on Linux & macOS — with low idle CPU when nothing is playing and the default `ActiveOnly` mode is on (`0.0276%–0.0465%` avg CPU, `0.0744%–0.0768%` GPU, `47.984–48.861 MiB` median Private Bytes measured on Windows); playing media with a visible visualizer returns to about 50 fps ([benchmarks](docs/BENCHMARKS.md)).

[![Platforms](https://img.shields.io/badge/Platforms-Windows%2010%2F11%20%7C%20Linux%20%7C%20macOS-0078D4?style=for-the-badge)](#download)
[![Built With](https://img.shields.io/badge/Rust_2024-D3D11_%2B_wgpu-A78BFA?style=for-the-badge&logo=rust&logoColor=white)](#build-from-source)
[![Runtime](https://img.shields.io/badge/Native_Standalone-No_Electron-34D399?style=for-the-badge)](#architecture--portability-notes)
[![License](https://img.shields.io/badge/License-MIT-38BDF8?style=for-the-badge)](LICENSE)

<h3>
  <a href="https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-windows-x64.exe">Download for Windows (x64 .exe)</a>
  &nbsp;&middot;&nbsp;
  <a href="https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-linux-x86_64">Download for Linux (x86_64)</a>
  &nbsp;&middot;&nbsp;
  <a href="https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-macos-arm64">Download for macOS (arm64)</a>
</h3>

<br />

<img src="assets/screenshots/hero-overview.png" alt="SuperiorIsland Collapsed Pill and Expanded Liquid Glass Workbench" width="920" />

</div>

---

## Collapsed Pill Modes

Click the header mode icon (or use the Windows right-click / tray menu) to switch what stays glanceable while collapsed (`204x42` DIP idle up to `272x42` Telemetry / `304x42` notification banner, or `144x30` Slim when maximized; `14` DIP default top-edge clearance):

<div align="center">
  <img src="assets/screenshots/collapsed-modes.png" alt="Five Collapsed Pill Modes: Time and Media, Time and Weather, Net Speed, CPU GPU RAM, Battery" width="920" />
</div>

- **Hover to open:** Rest your cursor over the capsule to spring-expand (`Fluid`, `Bouncy`, `Snappy`, or `Minimal` physics), and move away to smoothly collapse back (or click **Pin** to keep it open).
- **Measured idle footprint (mode-dependent):** Uses a hardware-composited `WS_EX_NOREDIRECTIONBITMAP` DXGI swapchain with automatic GDI `UpdateLayeredWindow` recovery on Windows, and a cross-platform `wgpu` + WGSL compositor (with automatic software-adapter + `tiny-skia` fallback) on Linux & macOS. On Windows when nothing is playing and the default **`ActiveOnly`** mode is on, `Liquid Glass` freezes the shader at a `1 Hz` static heartbeat (`1000 ms`, with a `2000 ms` collapsed media poll in `ClockMedia` mode) and measures **`0.0276%–0.0465%` avg CPU** (`0.0744%–0.0768%` GPU, `60` frames/60 s, **`47.984–48.861 MiB` median Private Bytes**); **`Always`** (about 50 fps (measured) continuous) measures `0.9197%–0.9649%` CPU and `3.5580%–3.5937%` GPU (`3,103` frames/60 s); static **`MicaFrost`** measures `0.0138%–0.0255%` CPU (`0.0012%–0.0015%` GPU, `5` clock-rollover frames/5 min, `47.406–47.621 MiB` median Private Bytes); playing media with a visible visualizer returns to about 50 fps (`0.7294%` mean CPU and `3.6912%` mean GPU across three silent-WAV A/B runs, `3,081` frames/60 s; live browser media measured `1.5787%–1.6937%` CPU depending on player update frequency); and playing media with `SPECTRUM: OFF` (`0.0633%–0.0737%` CPU) or in `Weather` pill mode (`0.0484%–0.0611%` CPU) remains in `Heartbeat`. Working set (`71.605–77.320 MiB`) is affected by OS page trimming and post-collapse `EmptyWorkingSet`, so Private Bytes is reported above ([docs/BENCHMARKS.md](docs/BENCHMARKS.md)).

---

## 9-Tab Utility Workbench

<div align="center">
  <img src="assets/screenshots/workbench-grid.png" alt="SuperiorIsland File Shelf with Real App Icons, Animated Snowfall Shader, 16 Themes, and Offline Tools" width="920" />
</div>

| Tab | Capabilities |
| --- | --- |
| **Media** | Transport controls (Previous, Play/Pause, Next), album art, contrast-safe auto accenting, interactive click/drag timeline seekbar, multi-source switcher (`AUTO` + up to 3 players), and audio spectrum visualizer (`Bars`, `Orb`, `Led`, `Off`): **GSMTC + WIC + WASAPI loopback** on Windows, **MPRIS2 (`zbus`)** (`file://` / cached `https://` art) + playback-modulated visualizer on Linux, **Apple Music & Spotify (`AppleScript` + `sips`)** + playback-modulated visualizer on macOS |
| **Volume** | Master output slider & mute (`Core Audio` on Windows, `pactl` PipeWire/PulseAudio on Linux, CoreAudio AppleScript on macOS), display brightness (`DDC/CI` + `WMI` on Windows, `sysfs`/`brightnessctl`/`ddcutil` on Linux, `ioreg`/`brightness` + key fallback on macOS), per-app stream mixer (all render sessions on Windows & Linux; `Music` & `Spotify` on macOS), and **8 Quick Action tiles** (Wi-Fi, Bluetooth, Mic Mute, Night Tint, Color Picker, Region Shot, Offline OCR, Lock Screen) |
| **Clipboard** | Privacy-first opt-in history (off by default): skips password managers & Cloud Clipboard excluded items on Windows, holds up to `4` Unicode text entries (`2 KiB` each), supports pinning, and captures optional memory-only image thumbnails (up to `2` images via `CF_DIB`/`PNG`/`CF_HDROP` on Windows, `wl-paste`/`xclip` PNG on Linux, `NSPasteboard` PNG on macOS) |
| **Timer** | Countdown presets (`5`, `10`, `25 MIN` + `-1`/`+1 MIN`), Stopwatch with split laps, and Focus Pomodoro (`25m / 5m / 15m`) cycles with opt-in completion alerts and in-pill banners |
| **System** | Real-time 24-sample **CPU**, **GPU** (where exposed by OS telemetry), and **Network** area-line charts paired with **RAM**, **Disk**, and **Battery / Power** bar meters (PDH/Win32 on Windows, `/proc` + `/sys/class/drm` on Linux, `pmset`/`vm_stat`/`top`/`netstat` on macOS) |
| **Plan** | Interactive monthly calendar paired with live local clock and opt-in **Open-Meteo weather** (`°C` / `°F`, preset & custom cities) |
| **Shelf** | Pin up to **6** items (`MAX_SHELF_ITEMS = 6`) via **`ADD FILE / APP`**, **`ADD APP`** (Windows Start Menu, Desktop & Store `shell:AppsFolder\...` apps with live shell icons & OLE drag-out; Linux XDG/Flatpak/Snap `.desktop` apps; macOS `/Applications` bundles), drag-and-drop in, or **`PASTE`**, with optional `shelf.json` persistence |
| **Tools** (`...`) | Offline utilities: `11x11` magnifier **Color Picker** (`#HEX` / `rgb()` / `hsl()` + WCAG contrast + Copy HEX/RGB), lossless PNG **Region Screenshot**, offline **OCR** (`Windows.Media.Ocr` on Windows, `tesseract` on Linux, macOS Vision `swift`/`tesseract` on macOS), and pure-Rust ISO 18004 **QR Code Generator** |
| **Style** | **16 scrollable themes across 9 real-time HLSL / WGSL shader modes** (`Liquid Glass` default, `Snowfall`, `Pitch Dark`, `Midnight Obsidian`, `Tokyo Night`, `Nord`, `Midnight Slate`, `Obsidian Gold`, `Obsidian Interface`, `GitHub Dark`, `Night Owl`, `Everforest`, `Gruvbox`, `Monokai`, `One Dark`, `Solarized Dark`), custom accent picker, **`ANIMATED BG: ACTIVE / ALWAYS / OFF`** (`ActiveOnly` default), opt-in **`NOTIFS: OFF / ON`** phone-style alert banners (`Style → Shell`), scale (`85%`–`130%`), top-edge gap (`10`–`24` px), collapsed pill view, shapes (`Pill`, `Rounded`, `Square`, `Notch`, `Floating`), translucent backdrop (`DWM` Blur/Acrylic on Windows, `wgpu` on Linux/macOS), edge docking (`Top`/`Bottom`/`Left`/`Right`), 4 languages (`en`/`es`/`fr`/`de`), Startup/Autostart, Hide & Quit controls |

---

## Keyboard Shortcuts & Controls

| Action | Trigger |
| --- | --- |
| Expand / Collapse / Show / Hide | Hover or click pill, `Ctrl+Alt+D` (global on Windows; toggles hide when focused on Linux, or `Cmd+D` / `Ctrl+Alt+D` when focused on macOS; re-launch binary to reveal if hidden), or `Esc` to collapse |
| Command & Lookup Palette | `Ctrl+Alt+Space` (global on Windows; focused on Linux/macOS — `Cmd+Space` when focused or press `/` while expanded on Linux & macOS) — `=<expr>` math, `><app>` app launcher, `@city` weather, or Dictionary / Wikipedia lookup |
| Toggle Telemetry / Game HUD Strip | `Ctrl+Alt+G` (`Cmd+G` when focused on macOS) — switches Telemetry HUD vs Time & Media; `ArrowLeft`/`ArrowRight`/`Tab` cycle expanded tabs & `Space` toggles Play/Pause when focused |
| Cycle Collapsed Pill Modes | Header pill-mode icon or Windows tray menu (Time & Media, Telemetry HUD, Net Speed, Weather, Battery) |
| Toggle Microphone Mute | `Ctrl+Alt+M` (`Cmd+M` when focused on macOS) |
| Quick Menu / Collapse | Right-click anywhere on the island (opens context/tray menu on Windows; collapses when expanded or hides when collapsed on Linux & macOS) |

---

## Download

<div align="center">

| Platform | Direct Download | SHA-256 Checksum | Notes |
| --- | --- | --- | --- |
| **Windows (x64)** | [**Download Windows (`x64 .exe`)**](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-windows-x64.exe) | [`.sha256`](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-windows-x64.exe.sha256) | Unsigned portable `.exe` (about `2.1 MiB`), no installer, zero VC++ redistributables |
| **Linux (`x86_64`)** | [**Download Linux (`x86_64`)**](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-linux-x86_64) | [`.sha256`](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-linux-x86_64.sha256) | Standalone Wayland/X11 binary (`chmod +x ./SuperiorIsland-v0.3.0-linux-x86_64`) |
| **macOS (`arm64`)** | [**Download macOS (`arm64`)**](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-macos-arm64) | [`.sha256`](https://github.com/Aaradhy-singh/SuperiorIsland/releases/download/v0.3.0/SuperiorIsland-v0.3.0-macos-arm64.sha256) | Unsigned Apple Silicon binary (`chmod +x ./SuperiorIsland-v0.3.0-macos-arm64`) |

</div>

> **Notes for first-time downloaders:**
> - **Windows 10 & Windows 11:** Links the MSVC runtime statically (`+crt-static`) and automatically falls back from `Segoe Fluent Icons` (Windows 11) to `Segoe MDL2 Assets` (Windows 10) and crisp vector geometry. Because the `.exe` is unsigned, Windows Defender SmartScreen will show an "Unknown publisher" prompt on first launch.
> - **Linux (Wayland & X11):** Mark executable with `chmod +x SuperiorIsland-v0.3.0-linux-x86_64 && ./SuperiorIsland-v0.3.0-linux-x86_64`. Uses system session tools where installed (`pactl`, `nmcli`, `bluetoothctl`, `wl-paste`/`xclip`, `tesseract`, `notify-send`, `curl`).
> - **macOS (Apple Silicon `arm64`):** Mark executable with `chmod +x SuperiorIsland-v0.3.0-macos-arm64 && ./SuperiorIsland-v0.3.0-macos-arm64`. Unsigned binaries require Gatekeeper approval on first run (System Settings → Privacy & Security → Open Anyway).
> - **Privacy defaults:** Clipboard capture, clipboard images, weather network calls, incoming notification capture (`NOTIFS`), and startup launch are **off by default** unless explicitly enabled in the island. Captured notifications stay strictly in memory (up to 4 items on Windows, 16 on Linux/macOS) and are never logged or saved to disk. Settings and any local `panic.log` (size-capped at 256 KB; may contain file paths or error text from a caught failure; never uploaded) are saved locally in `%LOCALAPPDATA%\SuperiorIsland` (Windows), `$XDG_CONFIG_HOME/superior-island` or `~/.config/superior-island` (Linux), and `~/Library/Application Support/SuperiorIsland` (macOS).

---

## Build from Source

Requirements:
- **Windows 10 or Windows 11** (x64)
- **Rust stable MSVC** (`rustfmt`, `clippy`)
- **Visual Studio Build Tools** with C++ workload / Windows SDK (provides `rc.exe` used by [`build.rs`](build.rs) to embed [`assets/superior-island.ico`](assets/superior-island.ico))

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo run -- --selftest
cargo run -- --probe
cargo run -- --screenshot .\screenshots
cargo build --release
```

### Linux & macOS (Cross-Platform Workspace)

SuperiorIsland uses a shared workspace architecture so Windows, Linux, and macOS share the same core state, spring physics, 9-mode shader visuals, and utility tabs (`Media`, `Volume`, `Clipboard`, `Timer`, `System`, `Plan`, `Shelf`, `Tools`, `Style`, plus `Quick Lookup`) while keeping native windowing and OS integrations per platform:

- **`crates/superior-core`**: platform-neutral settings, themes, springs, layouts, vector canvas trait (`Canvas2d`), shared painter (including Quick Lookup bar & mini collapsed spectrum visualizers), timers with alert hooks, PNG image encode/decode & dominant accent extraction, QR/tools, color WCAG analyzer, weather/lookup parsing, and `IslandController`.
- **`crates/superior-wgpu`**: cross-platform `wgpu` GPU compositor (with automatic software-adapter fallback), 9-mode WGSL backdrop shader (`shader.wgsl`), live overlay scaling (`85%`–`130%`), and `tiny-skia` + `fontdue` UI rasterizer (`SkiaCanvas`) with offline software `--screenshot` support.
- **`crates/superior-linux`**: `winit` Wayland/X11 floating utility windowing with click-through & cursor-monitor follow, `zbus` MPRIS2 media + `file://` & cached `https://` album art (`png` / optional `magick`/`convert`/`ffmpeg`) + `SetPosition`/`Seek`, passive D-Bus `BecomeMonitor` incoming notification pill banners, `pactl` PipeWire/PulseAudio mixer & streams, `sysfs`/`brightnessctl`/`ddcutil` brightness, `nmcli`/`bluetoothctl`/GNOME Night Light (`redshift`/`gammastep`/`xrandr`) controls, `gsettings` DND & accent sync, persistent `/proc` + `/sys/class/drm` telemetry, `wl-paste`/`xclip` text & PNG image clipboard, region screenshot/color picker/`tesseract` OCR, `notify-send` + in-island timer alerts, Open-Meteo & Dictionary/Wikipedia via `curl`, XDG/Flatpak/Snap `.desktop` apps (with POSIX Exec unquoting) & autostart, and `$XDG_RUNTIME_DIR` single-instance socket.
- **`crates/superior-macos`**: `winit` + `objc2-app-kit` `Accessory` floating translucent `NSWindow` (no Dock icon, `first-mouse` click activation, monitor-matched notch & Dock clearance, click-through collapsed option), `pgrep` + AppleScript Apple Music/Spotify media + cached `sips` artwork + timeline seek, CoreAudio + Music/Spotify volume sliders, `ioreg`/`brightness` + key fallback, `networksetup`/Focus/Apple Accent controls, persistent `pmset`/`vm_stat`/`top`/`netstat` telemetry, native UTF-8 `NSPasteboard` text & PNG history, `screencapture` + macOS Vision (`swift` when Xcode CLT present) / `tesseract` OCR & color picker, in-island timer/tool completion banners (external Notification Center reading unavailable due to Apple OS API limits), `/Applications` launcher, `LaunchAgents` plist, `display notification` timer alerts, and `$TMPDIR` single-instance socket.

On Linux or macOS with Rust stable installed:

```bash
cargo clippy --workspace --all-targets -- -D warnings
cargo test --workspace --all-targets
cargo run -- --selftest
cargo run -- --probe
cargo run -- --screenshot ./screenshots
cargo build --release
```

Launch with a specific theme anytime via `--theme <id>` (e.g. `liquid-glass`, `snowfall`, `pitch-dark`, `midnight-obsidian`, `tokyo-night`, `nord`, `obsidian-gold`).

---

## Architecture & Portability Notes

- **Single-instance & clean lifecycle:** Mutex (Windows) or Unix domain socket (`$XDG_RUNTIME_DIR` / `$TMPDIR`) checked prior to window creation; re-launching signals and reveals the active instance. Includes fullscreen exclusion (desktop/shell windows never trigger hiding), lock/unlock suppression, sleep/resume recovery, and Explorer tray icon recovery (`TaskbarCreated`) on Windows.
- **Background workers:** GSMTC / MPRIS2 / Apple Music media, Core Audio / PipeWire, DDC/CI / WMI / sysfs / `ioreg` brightness, Shell icon extraction (`IShellItemImageFactory` + `SHGetFileInfoW`), system telemetry, Bluetooth, weather, and clipboard run asynchronously or off the hot paint path so UI composition stays responsive.
- **Standalone Windows PE imports:** Verified via `.cargo/config.toml` (`+crt-static`) to depend solely on inbox Windows OS DLLs (`kernel32`, `user32`, `shell32`, `ole32`, `d3d11`, `d2d1`, `dcomp`, `dwrite`, `d3dcompiler_47`, `winhttp`, etc.) with no external files or runtimes required beside the executable.

## Known Limitations

- **Unsigned portable binaries:** The distributed Windows `.exe` and macOS `arm64` binary are unsigned, so Windows Defender SmartScreen or macOS Gatekeeper will prompt on first launch.
- **Linux & macOS runtime verification pending physical hardware:** The Linux (`superior-linux`) and macOS (`superior-macos`) workspace crates compile cleanly under cross-target `cargo clippy -- -D warnings`, pass their pure-Rust unit tests, and share the verified `superior-core` and `superior-wgpu` rendering pipeline (including offscreen `SkiaCanvas` software BMP output). Live interactive GUI runs on Wayland/X11 and macOS AppKit/Metal desktops—plus physical MPRIS2, PipeWire, `sysfs`/`ddcutil`, Apple Music/CoreAudio, `NSPasteboard`, and native tray/`NSStatusItem` / global-hotkey integrations—remain unverified on physical Linux/macOS machines (see [ROADMAP.md](ROADMAP.md)).
- **Incoming notifications (OS permission & API limits):** Phone-style incoming alert banners (`304×42` collapsed pill expansion, `Bell` icon, `6s` auto-expiry or click-to-dismiss, Focus/DND gating, opt-in `NOTIFS` toggle in **`Style → Shell`**) are wired across all three OS targets, with platform-enforced boundaries:
  - **Windows:** Uses `Windows.UI.Notifications.Management.UserNotificationListener`, which requires **MSIX package identity** ([`packaging/build-sparse-msix.ps1`](packaging/build-sparse-msix.ps1), [`PACKAGING_SPIKE.md`](PACKAGING_SPIKE.md)) and explicit OS permission; unpackaged portable `.exe` builds show `NOTIF: MSIX ID` cleanly without scraping UIA trees or polling in the background. (`agents_enabled` remains a serde-compatible schema field with no active GUI toggle.)
  - **Linux:** Uses passive freedesktop D-Bus monitoring (`org.freedesktop.DBus.Monitoring.BecomeMonitor` filtering `org.freedesktop.Notifications.Notify`) when opted in, stripping basic Pango/HTML markup and ignoring SuperiorIsland self-notifications; restricted sandboxes report `NOTIF: DENIED`.
  - **macOS:** Apple provides no public, non-scraping API for reading third-party Notification Center alerts (without Accessibility tree scraping or private TCC-protected SQLite databases), so `NOTIFS` reports `NOTIF: N/A OS` cleanly while timer/focus and tool completions still banner inside the island pill.
- **`ActiveOnly` heartbeat vs continuous rendering:** When nothing is playing and the default `ActiveOnly` mode is on, `SuperiorIsland` freezes shader time and refreshes once per `1000 ms` (`0.0276%–0.0465%` avg CPU, `0.0744%–0.0768%` GPU). Switching **`ANIMATED BG`** to **`ALWAYS`**, hovering/expanding, or playing media with a visible visualizer (`visualizer_visible`: collapsed `ClockMedia` with spectrum `Bars`/`Orb`/`Led`, or expanded on the `Media` tab) returns to about 50 fps (`~51 fps` VSync; `0.7294%` mean CPU with silent WAV, `1.5787%–1.6937%` avg CPU with a live browser session); playing media in non-visualizer collapsed modes (`Weather`, `Telemetry`, `NetSpeed`, `Battery`) or with `SPECTRUM: OFF` stays in `Heartbeat` mode ([`docs/BENCHMARKS.md`](docs/BENCHMARKS.md)). In `Stopped` mode (`MicaFrost`, `reduced_motion`, or `ANIMATED BG: OFF`), a one-shot timer aligned to the next minute boundary (`CLOCK_ROLLOVER_TIMER_ID`) wakes once per minute when visible and rendering `HH:MM`.
- **Unfinished / unchecked items in [`ROADMAP.md`](ROADMAP.md):**
  - Opt-in synced LRC & plain lyrics (`lrclib.net`): `src/lyrics.rs` is compiled only under `#[cfg(test)]`; `lyrics_*` settings and `LyricsModule` are inactive placeholders.
  - Calendar highlights for scheduled tasks (`calendar::open_task_days_in_month` is `#[cfg(test)]` only).
  - Bounded local notes and plain-text checklist editor (`src/notes.rs` is not declared as a module in `src/main.rs`).
  - Explicit UTC due-time task reminders (`src/tasks.rs` is `#[cfg(test)]` only; `TasksModule` / `TaskReminderModule` are inactive placeholders).
  - Session-only hourly water reminder with tray notification (`timer::WaterReminder` exists in `src/timer.rs` with zero runtime callers).
  - Lock-key (Caps/Num Lock) indicator in the `System` tab (`privacy::read_lock_keys` is `--probe`-only).
  - Clipboard history search UI (`clipboard::filter_clips` is `#[cfg(test)]` only).
  - Physical interactive hardware & multi-display verification (fullscreen integration tests, unplugged monitor tests, live media players, MSIX-packaged Windows toast listener & Linux `BecomeMonitor` live sessions, physical Wi-Fi/BT hardware toggles, OCR language packs).

## Design Inspirations

- [WinUltra](https://github.com/Gxmi2006/WinUltra): simple startup and privacy controls
- [WindyLand](https://github.com/shabab239/WindyLand): MIT module architecture and pacing
- [Tomte](https://github.com/xditya/tomte-windows): MIT shelf, search and privacy UX
- [Windhawk Dynamic Island](https://github.com/ramensoftware/windhawk-mods) (`dynamic-island-for-windows` v1.4.0 by Himanshu, MIT): dynamic pill sizing, DWM backdrop, album-art accenting, spectrum/lyrics, calendar/weather, Quick Lookup, Bluetooth, and Game HUD concepts
- [FluentFlyout](https://github.com/unchihugo/FluentFlyout): GPL media and volume UX

These repositories served strictly as product design references; SuperiorIsland does not copy their code or assets, and keeps this repository MIT-licensed and separate from GPL components.
