# SuperiorIsland Architecture

## Goal

SuperiorIsland is a native, modular top-edge overlay with a minimal idle cost,
monitor/DPI-safe positioning, and optional features that can be disabled
without affecting the window or message loop.

## Stack

- Rust 2024, stable MSVC toolchain, static CRT
- Win32 window, input, and message-loop APIs
- Direct3D 11 + DirectComposition swapchain with an HLSL pixel shader (src/shader.hlsl, 9 shader modes) for the glass backdrop
- Direct2D and DirectWrite for the UI overlay, with a GDI UpdateLayeredWindow fallback
- Windows Media Control (GSMTC) for media sessions
- Core Audio / WASAPI, DDC/CI and WMI for volume and brightness
- Windows notification listener API (requires package identity; see PACKAGING_SPIKE.md)
- Win32 clipboard format listener
- PDH/WMI/WinRT for hardware and privacy state
- WinHTTP for the opt-in weather and lookup calls
- JSON local settings
- SQLite only if a future module needs durable indexed history

Rust is preferred over Electron and WPF for a desktop island because it avoids
a browser/runtime process, keeps binary and memory overhead low, and permits
strict ownership and panic boundaries around native callback code.

## Runtime principles

1. The overlay owns one native window and one Windows message loop.
2. The message loop draws only while a transition or requested animation runs.
3. A state provider can wake the UI, but providers do not own rendering.
4. Every module has an enable/disable lifecycle and local data.
5. A failed provider is isolated and must not shut down the overlay.
6. Fullscreen apps, lock screen, presentation mode and focus mode can suppress
   the expanded island and all nonessential popups.
7. Clipboard collection is opt-in and local to memory by default.
8. Clipboard text and image previews are local; no cloud sync by default.
9. Windows theme, accent, monitor and DPI changes invalidate layout lazily.

## Render pacing

There are three states:

- **Idle:** no frame work; wait for a Win32 message or state event.
- **Animation:** target refresh rate, optionally adapting to the active monitor (passive collapsed visualizers cap drive cadence at `30 fps` via `effective_drive_target_fps`, while hovered, transitioning, and expanded panels run up to `target_fps`).
- **Ambient:** low-frequency timer for content that visibly changes, such as
  a running stopwatch or media playback progress.

The frame loop must use high-resolution scheduling and must never poll every
millisecond. It also must stop ambient timers while hidden or fullscreen.

## Modules

Core modules:

- Media
- Volume and brightness
- Focus Assist / DND suppression
- Clipboard
- Shelf
- Timer and stopwatch
- System monitor
- Calendar
- Weather
- Privacy indicators
- Focus mode
- Quick search

Implemented optional modules (all privacy-sensitive network/local monitors default to `false`):

- Battery and Bluetooth
- App shortcuts (Shelf and launcher)
- File shelf
- Synced LRC & plain lyrics (`lrclib.net` `/api/get` + `/api/search`, bounded disk cache, `±500 ms` offset tuning)
- Tasks & checklist (`tasks.txt`, single-fire UTC due reminders & startup overdue summary, Plan calendar day dots)
- Bounded local Notes editor (`notes.txt` via Plan `NOTES` subpage and native Win32 editor `src/notes.rs`)
- Configurable Water reminder (`30/45/60/90/120m`, Dismiss/Snooze, Focus & DND aware, persisted)
- Clipboard search & type filter chips (`ALL/TEXT/IMG/PIN`, password-manager exclusion on Windows, Linux, and macOS)
- Coding-agent passive mtime metadata monitor (`src/agents.rs` / `crates/superior-core/src/agents.rs`)
- Incoming notification pill banners (opt-in: Windows `UserNotificationListener` when MSIX-packaged, Linux D-Bus `BecomeMonitor`, and internal timer/tool/water/task banners across Windows/Linux/macOS; macOS blocks third-party OS notification reading)

Diagnostic-only (`--probe`):

- Lock-key status helper (`privacy::read_lock_keys` in `src/privacy.rs`, printed in `--probe`)

Planned, no code yet:

- AI assistant
- Pixel/mascot companion

## Source synthesis

| Source | Adopted idea | Not adopted |
|---|---|---|
| WinUltra | setup choices, no-admin model, memory trimming | WPF-only manual UI and 120/144 FPS fixed builds |
| WindyLand | module trait, VSYNC pacing, layered Direct2D, per-state timers | full Rust feature set, because it is a separate MIT project |
| Tomte | shelf/search/copy-text UX, privacy and settings detail | AI/provider execution until separately threat-modeled |
| Windhawk island | themes, monitor selection, privacy dots, hardware dashboards | process-hook architecture and external module injection |
| FluentFlyout | external volume/input separation, fullscreen suppression, native flyout UX | GPL source reuse until direct portions are isolated and licensed |

## Cross-platform workspace architecture

- `crates/superior-core`: platform-neutral core (settings, themes, springs, layouts, `Canvas2d`, shared UI painter, LRCLIB lyrics cache/parser, `tasks.rs` checklist/due queue, `notes_store.rs`, passive `agents.rs`, Quick Lookup command palette, PNG thumbnailing/accenting, timers + water reminder, tools, weather/lookup parsers, `IslandController`).
- `crates/superior-wgpu`: `wgpu` swapchain compositor (with software adapter fallback), 9-mode WGSL shader (`shader.wgsl`), DPI scaling (`effective_dpi`), and `tiny-skia` + `fontdue` foreground rasterizer (`SkiaCanvas`) with offline software BMP export.
- `crates/superior-linux`: `winit` Wayland/X11 floating utility overlay (`click-through`, multi-monitor cursor follow), pure-Rust `org.kde.StatusNotifierItem` D-Bus tray (`src/tray.rs`), and Linux providers (`zbus` MPRIS2 + art + seek, `curl` LRCLIB lyrics, `pactl` PipeWire/PulseAudio, `sysfs`/`brightnessctl`/`ddcutil`, `nmcli`/`bluetoothctl`/Night Tint, `gsettings` DND & accent, `/proc` telemetry, `wl-paste`/`xclip` text/PNG clipboard with password-manager MIME exclusion, `grim`/`slurp`/`maim`/`tesseract` tools, Open-Meteo & Lookup `curl`, XDG `.desktop` apps/autostart, `$XDG_RUNTIME_DIR` single-instance socket).
- `crates/superior-macos`: `winit` + `objc2-app-kit` `Accessory` translucent `NSWindow` shell (notch & Dock clearance, non-hiding, `first-mouse`, click-through collapsed), native `NSStatusBar` / `NSStatusItem` Cocoa menu bar item (`src/tray.rs`), and macOS providers (Apple Music/Spotify/CoreAudio AppleScript + `sips` art + seek + per-app sliders, `/usr/bin/curl` LRCLIB lyrics, `ioreg`/`brightness`, `networksetup`/Focus/`AppleAccentColor`, `pmset`/`vm_stat`/`top`/`netstat`, `NSPasteboard` text/PNG clipboard with `ConcealedType`/`TransientType` exclusion, `screencapture` + Vision `swift`/`tesseract` OCR & color picker, `/Applications`, `LaunchAgents`, `$TMPDIR` single-instance socket).
- Root crate (`src/main.rs`): dispatches the native Win32/D3D11/Direct2D shell on Windows (`#[cfg(target_os = "windows")]`, delegating layout/frame-drive policy to `superior_core::layout`) and `superior-linux` / `superior-macos` shells on Linux and macOS.

## Glitch prevention rules

- One window per overlay role; never create competing top-edge windows.
- Register one global hotkey and release it on shutdown.
- Use a single-instance mutex and named IPC for show/open-tab commands.
- Coalesce clipboard, volume and battery events.
- Never mutate UI state from worker threads; post events to the main thread.
- Add a stale-event generation number for media sessions.
- Hide before moving between monitors and recompute DPI/work-area first.
- Recreate D3D/D2D resources on device-loss only, with an explicit fallback.
- Keep popups below a bounded queue and replace same-key alerts.
- Restore the previous foreground window behavior and never steal focus.
