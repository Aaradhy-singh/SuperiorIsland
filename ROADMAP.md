# Roadmap

## Phase 1: stable native shell

- [x] Direct3D 11 + DirectComposition + HLSL pixel shader glass compositor with Direct2D/DirectWrite UI overlay, DXGI frame-latency waitable swapchain VSync pacing, and automatic `UpdateLayeredWindow` + GDI fallback
- [x] layered/composited click-through window (collapsed click-through toggle & switchable Collapsed Pill modes: Time & Media, Telemetry HUD, Net Speed, Weather, Battery)
- [x] foreground-monitor positioning, dynamic idle sizing, `14` DIP default top-edge spacing (`10/14/18/24` presets), and per-monitor DPI scaling
- [x] foreground fullscreen suppression
- [x] lock/unlock suppression via Windows session notifications
- [x] VSYNC waitable swapchain frame pacing (`MsgWaitForMultipleObjectsEx` + `timeBeginPeriod(1)` only in `FrameDriveMode::Drive`; passive collapsed visualizer drive capped at `30 fps` via `effective_drive_target_fps`; at `ff86c18` baseline before this cap, idle `Liquid Glass` measured `0.0276%–0.0465%` avg CPU / `0.0744%–0.0768%` GPU, continuous `Always` ~50 fps, and `MicaFrost` `0.0138%–0.0255%` avg CPU; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md))
- [x] settings persistence
- [x] per-user startup toggle
- [x] notification-area tray menu and Explorer restart recovery
- [x] single-instance mutex (checked prior to GPU/window creation) with existing-window activation on relaunch

The shell now includes a `204x42` logical-pixel collapsed pill (expanding dynamically up to `280x42` for weather/DND, switchable across `Time & Media`, `Net Speed`, `CPU / GPU / RAM`, `Time & Weather`, and `Battery` modes, or shrinking to `144x30` in optional Slim-on-Maximized mode) and a `496x304` icon-first expanded panel (live scalable `85%`–`130%`, morphing smoothly with cross-fade and hover tooltips) across nine tabs (`Media`, `Volume`, `Clipboard`, `Timer`, `System`, `Plan`, `Shelf`, overflow `Tools`, `Style`), 16 scrollable theme presets across 9 HLSL shader modes (including `Liquid Glass`, `Snowfall`, and `Pitch Dark`), privacy-safe opt-in defaults, hover-to-expand by default, custom embedded app/tray branding (`assets/superior-island.ico`), direct island right-click/header Hide, Pin, & Power Quit controls, and headless `--selftest` / `--probe` / `--screenshot` modes. The Media panel uses Windows GSMTC for current track metadata, WIC album artwork, interactive seek scrubbing, multi-source session switching, and playback controls, refreshing only while active, expanded, and visible (plus event-driven updates). It runs on a background COM worker and was probed against a live desktop session, while full multi-player interactive verification remains open.
Launching the executable again signals the existing instance and reveals its
overlay instead of silently starting another copy.
Master volume/mute, per-app WASAPI audio session mixing, microphone mute, and 5% adjustment/mute controls use Core Audio on a separate worker.
The window follows the foreground app's or cursor's monitor, docks cleanly on Top/Bottom/Left/Right edges, scales layout dimensions on
`WM_DPICHANGED`, and suppresses itself when the foreground client area covers the
monitor. Explorer desktop and shell windows are excluded from fullscreen
detection, and fullscreen comparison uses the foreground client area, so the
overlay remains visible on the desktop. Those monitor/fullscreen behaviors
have geometry unit tests but still need physical multi-monitor and
fullscreen integration testing. Lock/unlock notifications also suppress and
restore the overlay; a locked-desktop test remains outstanding. Clipboard is an explicit opt-in bounded
in-memory history in its own tab with delete/clear/pin controls, password-manager exclusion filters, and separate opt-in DIB image thumbnails; capture is disabled
by default, clipboard contents are never persisted or logged, and live interactive desktop verification remains open. CPU, GPU, disk, network throughput, and battery
status are available in the System tab with live sparklines. Sampling runs on a worker and
is requested once per second only while that tab is visible; CPU and network counters require two samples.
Battery status has not been verified on physical battery hardware.
The file shelf accepts up to six items (`MAX_SHELF_ITEMS = 6`) across dropped paths, pasted text snippets, desktop/Start Menu apps, and Store/UWP (`shell:AppsFolder\...`) apps with live Windows shell icons (`src/icons.rs`), opens or drags items via native OLE drag-out (`DoDragDrop`), and defaults to memory-only (with optional `shelf.json` persistence).

## Phase 2: core utility

- [x] Windows media sessions, WIC album artwork, dynamic contrast accenting, timeline scrubber seek, multi-source dock, and transport controls
- [x] gated WASAPI loopback audio spectrum visualizer (`Bars` / `Orb` / `Led` / `Off`, gated off when idle or set to `Off`)
- [x] opt-in synced LRC & plain lyrics (`lrclib.net`): wired across `crates/superior-core/src/lyrics.rs`, `src/lyrics.rs`, `crates/superior-linux/src/lyrics.rs`, and `crates/superior-macos/src/lyrics.rs`, with `/api/get` + `/api/search`, bounded disk cache, `±500 ms` offset tuning, `Style -> Options` `LYRICS` toggle, and track-change auto-refresh
- [x] Core Audio master volume/mute state and user controls
- [x] Bluetooth connected device & PnP battery watcher with connect/disconnect alerts
- [x] CPU, memory, GPU 3D engine %, Disk %, battery, and aggregate network throughput panel + compact `Ctrl+Alt+G` Telemetry / Game HUD strip toggle
- [x] Focus Assist / Do Not Disturb awareness (`SHQueryUserNotificationState`)
- [x] interactive monthly calendar & opt-in Open-Meteo weather
- [x] calendar highlights for scheduled tasks (`calendar::open_task_days_in_month` and `tasks::local_task_days_in_month` rendered in `src/ui/plan.rs` & `crates/superior-core/src/painter.rs`)
- [x] explicit `Ctrl+Alt+Space` Quick Lookup card (Dictionary + Wikipedia REST summary)
- [x] countdown timer with presets, pause/resume, adjustment, and restart
- [x] stopwatch with pause/resume and reset
- [x] Pomodoro focus and break cycles
- [x] opt-in system sound on countdown completion and focus/break transitions
- [x] opt-in configurable water reminder (`30`/`45`/`60`/`90`/`120m` presets, `60m` default, Dismiss + Snooze `+10m`, single-fire alert, Focus/DND aware, persisted) wired across `timer::WaterReminder`, `src/window.rs`, `src/ui/timer.rs`, `src/tray.rs`, and `crates/superior-core/src/controller.rs`
- [x] immediate volume/device event notifications (Core Audio `IAudioEndpointVolumeCallback` & `IMMNotificationClient`)
- [x] refresh active volume/brightness providers on device-change messages
- [x] monitor brightness controls where supported by Windows
- [x] device events (audio endpoint connect/disconnect/default-change alerts)
- [x] opt-in clipboard text history (bounded and memory-only)
- [x] clipboard image history (separate opt-in, bounded DIB thumbnails, memory-only)
- [x] bounded local file shelf with drag-in and click-to-open
- [x] notification opt-in listener overlay UI (phone-style expanded `304×42` collapsed pill banner with Bell icon, click/6s dismiss, Focus/DND gating, `Style -> Shell` `NOTIFS` toggle, Windows `UserNotificationListener` + `GetAt(1)` body extraction with MSIX identity reporting, Linux D-Bus `BecomeMonitor` monitor, and honest macOS `Unavailable` status + internal alert banners)
- [x] privacy camera/microphone indicators (event-driven `CapabilityAccessManager` registry watcher in `src/privacy.rs`)

## Phase 3: polish

- [x] in-app scrollable palette picker with 16 themes across 9 HLSL shader modes (`Liquid Glass` default, `Snowfall`, `Pitch Dark`, `Midnight Obsidian`, `Tokyo Night`, `Nord`, `Midnight Slate`, `Obsidian Gold`, `Obsidian Interface`, `GitHub Dark`, `Night Owl`, `Everforest`, `Gruvbox`, `Monokai`, `One Dark`, `Solarized Dark`)
- [x] custom accent color picker
- [x] colors/options/prefs/shell subpages in Style settings + live scaling (`85%`/`100%`/`115%`/`130%`), top-edge gap presets (`10/14/18/24` px), collapsed pill mode switching, and right-click/header Hide, Pin, & Power Quit controls
- [x] selectable pill, rounded-rectangle, square, notch, and floating overlay shapes
- [x] 2nd-order physics spring animations (`Fluid`, `Bouncy`, `Snappy`, `Minimal`) with morphing cross-fade, directional tab slides & sliding tab indicator
- [x] reduced-motion setting
- [x] multi-monitor follow cursor and per-monitor memory
- [x] hover-to-expand (`20` ms dwell / `110` ms leave collapse) enabled by default with legacy settings migration
- [x] keyboard navigation (tray Focus command, mouse-wheel tab cycling, hotkeys, and arrow/digit/Space/Escape keys)
- [x] localization (`en`, `es`, `fr`, `de`)
- [x] screenshot/diagnostic self-test (`--screenshot`, `--selftest`, `--probe`)
- [x] enhanced file shelf (clipboard paste, text snippets, per-item remove, and opt-in `shelf.json` persistence)

## Phase 4: reliability

- [x] provider watchdogs (bounded automatic restart budget & isolation)
- [x] device-loss recovery (`classify_present_error` for `DXGI_STATUS_OCCLUDED` / `D2DERR_RECREATE_TARGET` / `DXGI_ERROR_DEVICE_REMOVED` / `DXGI_ERROR_DEVICE_RESET`, GDI `UpdateLayeredWindow` fallback + rate-limited `3/30s` `GpuCompositor` rebuild, and Core Audio endpoint rebind; `Win+Ctrl+Shift+B` desktop reset verification pending)
- [x] high-DPI screenshot tests (automated 144-DPI BMP render test + `--screenshot`)
- [ ] fullscreen integration tests (requires physical interactive desktop session)
- [ ] unplugged monitor tests (requires physical multi-display hardware)
- [x] sleep/resume handler (`WM_POWERBROADCAST` suspend/resume recovery; physical hardware check pending)
- [x] crash and module-failure isolation (`catch_unwind` worker boundary)
- [x] reduce default `Liquid Glass` idle CPU via `AnimatedBackground::ActiveOnly` (`src/settings.rs`, `src/window.rs`, `src/main.rs`): collapsed idle drops from `0.9197%–0.9649%` avg CPU / `3.5580%–3.5937%` GPU (`3,103` frames in `60 s` under `Always`) to **`0.0276%–0.0465%` avg CPU / `0.0744%–0.0768%` GPU** (`60` static `1 Hz` heartbeat frames in `60 s`; `47.984–48.861 MiB` median Private Bytes; playing media with a visible visualizer returns to about 50 fps, while `SPECTRUM: OFF` or `Weather` mode stays in `Heartbeat`; see [docs/BENCHMARKS.md](docs/BENCHMARKS.md))

## Phase 5: feature suite

The reference projects combine many distinct utilities. Add them as focused,
opt-in modules while keeping the island compact and the shared shell responsive:

- [x] opt-in configurable water reminder (`30/45/60/90/120m`, `60m` default, Dismiss/Snooze, Focus/DND aware, persisted across restarts)
- [x] bounded local notes (`notes_store.rs` / `src/notes.rs`) and plain-text checklist editor (`src/ui/plan.rs`, `crates/superior-core/src/controller.rs`, plus Win32 native popout via `mod notes;` in `src/main.rs`)
- [x] explicit UTC due-time task reminders (`src/tasks.rs` / `TaskReminderQueue` with `seed_on_startup` overdue consolidation & single-fire `poll_due` notifications wired in `src/window.rs` & `controller.rs`)
- [x] device status/events
- [x] event-driven volume/device alerts
- [ ] lock-key status in System tab (`privacy::read_lock_keys` remains `--probe`-only to keep System visuals clean)
- [x] opt-in passive local coding-agent mtime metadata monitor (`agents::sample_local_agents`, `AGENTS` toggle in `Style -> Options`, footer in `System` tab)
- [x] cross-platform notification overlay banner with explicit opt-in privacy controls (Windows `UserNotificationListener` in `src/notifications.rs` when MSIX-packaged, Linux D-Bus `BecomeMonitor` in `crates/superior-linux/src/notifications.rs`, and internal alert banners in `crates/superior-macos/src/notifications.rs`; unpackaged Windows EXEs report `RequiresPackageIdentity` and macOS reports `Unavailable` without scraping)
- [x] clipboard images/snippets with explicit opt-in, limits, and clear controls
- [x] onboarding, comprehensive settings center, and keyboard navigation
- [x] reduced-motion option and per-monitor placement
- [x] per-app WASAPI audio session mixer, mic mute hotkey (`Ctrl+Alt+M`), Wi-Fi/Bluetooth radio toggles, reversible `SetDeviceGammaRamp` Night Tint, and Focus Mode alert queue
- [x] password-manager clipboard filter and pinned clips (`CLIP`)
- [x] clipboard history search & type filter UI (`clipboard::filter_clips` and `ClipboardFilterKind` wired across `src/ui/clipboard.rs`, `src/window.rs`, `crates/superior-core/src/{controller.rs,painter.rs}`, plus Linux `x-kde-passwordManagerHint` and macOS `NSPasteboard.ConcealedType` filtering)
- [x] offline power tools (`TLS`): `11x11` loupe color picker, lossless PNG region capture, `Windows.Media.Ocr`, and ISO 18004 QR generator
- [x] unified `Ctrl+Alt+Space` command/launcher palette (`=`, `>`, `@city`, Dictionary/Wiki)
- [x] File Shelf OLE drag-out and pinned desktop/Store app shortcuts with live Windows shell icons (`src/icons.rs`)
- [x] hover-open dwell/leave, Slim-on-Maximized mode, multi-edge docking, post-collapse RAM trim, telemetry sparklines, and stopwatch laps
- [ ] full interactive physical desktop verification (live media players, multi-monitor unplugging, fullscreen games, physical Wi-Fi/BT hardware toggles, OCR language packs)

## Cross-platform support (`feat/cross-platform`)

- [x] extract shared core crate (`crates/superior-core`) for settings, themes, springs, layout, vector painter, timers, QR/tools, weather, and `IslandController`
- [x] add `crates/superior-wgpu` with 9-mode WGSL backdrop shader (`shader.wgsl`), `WgpuCompositor`, and `tiny-skia` + `fontdue` software `SkiaCanvas`
- [x] implement Linux (`crates/superior-linux`) and macOS (`crates/superior-macos`) shells (album art, seek, LRCLIB lyrics, Wi-Fi/BT/Night Tint controls, text+PNG clipboard with password-manager filters, screenshot/color picker/OCR tools, live DPI scaling, Quick Lookup, water/task/timer alerts, passive agents, pure-Rust `zbus` `StatusNotifierItem` Linux tray & `objc2` `NSStatusItem` macOS menu bar extra, CLI `--selftest`/`--probe`/`--screenshot`), and unified `src/main.rs` dispatch passing 3-target `cargo clippy --workspace --all-targets -- -D warnings`
- [ ] live interactive desktop verification on physical Linux (Wayland & X11, MPRIS2, PipeWire, sysfs/ddcutil, D-Bus `BecomeMonitor` notifications, `StatusNotifierItem` tray, `wl-paste`/`xclip`) and macOS (Apple Silicon notch + Metal/AppKit, Apple Music/Spotify, CoreAudio, `NSPasteboard`, `NSStatusItem` menu bar) hardware, plus MSIX-packaged Windows toast delivery (`packaging/build-sparse-msix.ps1`)
- [ ] XDG GlobalShortcuts portal on Linux, macOS global shortcut monitor, and signed `.app` / `.dmg` / `.deb` / AppImage packaging

## Post-0.3.0

- [x] cap the visible-visualizer frame rate at 30 fps (`effective_drive_target_fps` in `crates/superior-core/src/layout.rs`, `src/window.rs`, Linux & macOS `shell.rs`) — re-measuring with `scripts/measure-idle.ps1` on this updated build remains pending
- [ ] profile why a real browser media session costs about 2x a silent WAV (what each provider update triggers in `src/media.rs`, `src/spectrum.rs`, and `src/window.rs`) — a live browser session measured 1.58%–1.69% avg CPU vs ~0.73% with a silent WAV at the same frame rate
- [x] wire in `src/lyrics.rs`, `src/tasks.rs`, `src/notes.rs` and their settings fields and module descriptors (`src/main.rs`, `src/window.rs`, `src/state.rs`, `crates/superior-core`)
- [ ] sign the executable so SmartScreen does not warn (`.github/workflows/release.yml`) — the unsigned portable binary triggers Windows Defender SmartScreen warnings on first launch

The Windows notification listener (`src/notifications.rs`) and sparse MSIX
kit (`packaging/`) are wired into the opt-in `NOTIFS` toggle (`Style -> Shell`) and
phone-style collapsed pill banner; when `notifications_enabled` is false or the
binary lacks package identity, the worker stays idle (`0%` polling overhead) and
unpackaged builds surface `NOTIF: MSIX ID`. See [PACKAGING_SPIKE.md](PACKAGING_SPIKE.md)
for the evaluated sparse/full MSIX path and signing requirements; external notification
capture never scrapes UI trees or private OS databases (so macOS remains limited to
internal timer/tool banners).

Do not copy source code or assets from reference projects. Preserve the MIT
license of SuperiorIsland and review third-party licenses before any reuse.
