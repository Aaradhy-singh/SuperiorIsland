# SuperiorIsland Claims Audit

Audit of every user-facing feature claim in [README.md](../README.md), every module descriptor in [`src/modules.rs`](../src/modules.rs), every `Settings` field without an external runtime reader, and public symbols with zero shipped runtime callers (`fixed` against `fix/claims-and-structure`).

## Summary Counts (`README.md` Claims)

| Status | Count |
| --- | ---: |
| `shipped` | 49 |
| `test-only` | 0 |
| `missing` | 0 |
| **Total rows** | **49** |

> Note: On `fix/claims-and-structure`, **6** claims/roadmap items were initially overstated (`Ctrl+Alt+G`, `UserNotificationListener` overlay UI, hourly water reminder, Caps/Num Lock UI, clipboard search, and hover timings). On `feat/cross-platform`, incoming notification pill banners (`notifications_enabled`, off by default) were wired into the overlay (`NOTIFS` in `Style -> Shell`) across Windows (`UserNotificationListener` with MSIX gating), Linux (D-Bus `BecomeMonitor`), and macOS (honest `Unavailable` status + internal banners), leaving `0` missing claims from this audit table.

---

## 1. README Feature Claims vs Binary Call Sites

| Claim | Reachable Call Site (`main()` / `src/`) | Status | Verification |
| --- | --- | --- | --- |
| D3D11 + DirectComposition + HLSL (`src/shader.hlsl`) glass compositor + D2D/DW + GDI fallback | `src/main.rs:8750` (`gpu::GpuCompositor`), `src/gpu.rs:404`, `src/render.rs:397`, `src/main.rs:4880` | `shipped` | `cargo build --release`, `gpu.rs:650` HLSL test, `--selftest` |
| Waitable swapchain VSync pacing + `ActiveOnly` 1 Hz idle heartbeat (`MsgWaitForMultipleObjectsEx`, `decide_frame_drive`) | `src/main.rs`, `src/window.rs` (`decide_frame_drive`, `HEARTBEAT_TIMER_ID`), `src/settings.rs` (`AnimatedBackground`) | `shipped` | Table-driven unit tests (`window.rs`), idle benchmark + `SUPERIORISLAND_FRAME_STATS=1` (`docs/BENCHMARKS.md`) |
| Single portable EXE (`+crt-static`, no VC++ redistributables) + embedded `assets/superior-island.ico` | `.cargo/config.toml:2`, `build.rs:43-50`, `Cargo.toml` | `shipped` | `cargo build --release` (`2,189,824` bytes / `2.1 MiB`) |
| Idle CPU / GPU / Private Bytes measured claim (`ActiveOnly` default `0.0276%–0.0465%` CPU / `0.0744%–0.0768%` GPU, playing media + visible visualizer ~50 fps `1.5787%–1.6937%` CPU, `47.406–50.895 MiB` Private Bytes) | `src/window.rs` (`decide_frame_drive`, `visualizer_visible`, `enter_heartbeat_mode`, `sync_clock_rollover_timer`), `src/main.rs`, `src/gpu.rs` | `shipped` | `scripts/measure-idle.ps1` × 3 across 5 scenarios (`30 s` warmup) + 5-min clock rollover capture (`docs/BENCHMARKS.md`) |
| Collapsed pill geometry (`204x42` up to `280x42`, `14` DIP gap presets `10/14/18/24`, Slim-on-Maximized `144x30`) | `src/main.rs:123-128`, `647-664`, `4866-4877` | `shipped` | Unit tests (`main.rs:9172-9210`), `--screenshot` |
| Hover-to-expand + leave collapse + Pin + physics springs (`Fluid`, `Bouncy`, `Snappy`, `Minimal`) | `src/main.rs:3821` (`20 ms`), `3836-3865` (`110 ms`), `4033`, `2655-2668` | `shipped` | Unit tests (`main.rs:9300-9313`) |
| Collapsed Pill Mode 1: **Time & Media** | `src/main.rs:655`, `5398`, `6962` | `shipped` | `--screenshot` |
| Collapsed Pill Mode 2: **Telemetry HUD** (`CPU / GPU / RAM`) | `src/main.rs:651`, `5220`, `6963` | `shipped` | `--screenshot` |
| Collapsed Pill Mode 3: **Net Speed** | `src/main.rs:652`, `5256`, `6964` | `shipped` | `--screenshot` |
| Collapsed Pill Mode 4: **Time & Weather** | `src/main.rs:653`, `5311`, `6965` | `shipped` | `--screenshot` |
| Collapsed Pill Mode 5: **Battery** | `src/main.rs:654`, `5374`, `6966` | `shipped` | Unit test (`main.rs:9216`), `--screenshot` |
| Tab 1: **Media** — GSMTC transport, WIC art, contrast accenting, scrub seekbar, multi-source switcher (`AUTO` + up to 3 players) | `src/main.rs:5889`, `2925`, `3740`, `8811`, `src/media.rs:498,554` | `shipped` | Unit tests (`media.rs`), `--probe`, `--screenshot` |
| Tab 1: **Media** — gated WASAPI loopback spectrum (`Bars`, `Orb`, `Led`, `Off`) | `src/main.rs:5164-5205`, `1941`, `8814`, `src/settings.rs:137` | `shipped` | Unit tests (`spectrum.rs`, `settings.rs:671-674`), `--screenshot` |
| Tab 2: **Volume** — master volume/mute (`Core Audio`), brightness (DDC/CI + WMI), per-app mixer (up to 3 streams) | `src/main.rs:7391`, `4130-4254`, `8828`, `8840` | `shipped` | Unit tests (`audio.rs`, `brightness.rs`), `--probe`, `--screenshot` |
| Tab 2: **Volume** — 8 Quick Action tiles (Wi-Fi, Bluetooth, Mic Mute `Ctrl+Alt+M`, Night Light, Color Picker, Region Shot, Offline OCR, Lock PC) | `src/main.rs:4177-4230`, `7483-7505`, `src/controls.rs:163-175,349`, `src/capture.rs:103` | `shipped` | Unit tests (`controls.rs`, `capture.rs`), `--screenshot` |
| Tab 3: **Clipboard** — opt-in text history (up to 4 items × 2 KiB, pin, delete, clear, password-manager filter) | `src/main.rs:7573`, `4257-4314`, `8842`, `src/clipboard.rs:595` | `shipped` | Unit tests (`clipboard.rs`, `settings.rs`), `--screenshot` |
| Tab 3: **Clipboard** — optional memory-only image thumbnails (up to 2 images via `CF_DIB`, `CF_DIBV5`, `PNG`, `CF_BITMAP`, `CF_HDROP`) | `src/main.rs:7585`, `4294-4302`, `src/clipboard.rs:49,469` | `shipped` | Unit tests (`clipboard.rs`), `--screenshot` |
| Tab 4: **Timer** — Countdown (`5`, `10`, `25 MIN` + `-1`/`+1 MIN`), Stopwatch with split laps, Pomodoro (`25m/5m/15m`) + sound | `src/main.rs:7753`, `4316-4373`, `3358`, `src/timer.rs` | `shipped` | Unit tests (`timer.rs`, `main.rs:9373`), `--screenshot` |
| Tab 5: **System** — 24-sample CPU, GPU 3D engine %, Network area charts + RAM, Disk, Battery/Power bar meters | `src/main.rs:7930-8074`, `514`, `8850`, `src/system.rs` | `shipped` | Unit tests (`system.rs`), `--probe`, `--screenshot` |
| Tab 6: **Plan** — monthly calendar, local clock, opt-in Open-Meteo weather (`°C`/`°F`, presets & custom cities) | `src/main.rs:6030`, `4375`, `8817`, `src/calendar.rs`, `src/weather.rs` | `shipped` | Unit tests (`calendar.rs`, `weather.rs`), `--screenshot` |
| Tab 7: **Shelf** — up to 6 items (`MAX_SHELF_ITEMS = 6`), `ADD FILE / APP`, `ADD APP` (Start Menu, Desktop, Store `shell:AppsFolder\`), drag-drop, `PASTE`, snippets, live shell icons (`src/icons.rs`), OLE `DoDragDrop`, `shelf.json` persistence | `src/main.rs:8077`, `4492-4505`, `2167`, `2210`, `3583`, `src/icons.rs`, `src/shelf.rs:107,252` | `shipped` | Unit tests (`shelf.rs`, `launcher.rs`), `--screenshot` |
| Tab 8: **Tools (`...`)** — `11x11` loupe Color Picker (`#HEX`, `rgb()`, `hsl()`, WCAG, Copy HEX/RGB), PNG Region Screenshot, Offline `Windows.Media.Ocr`, ISO 18004 QR | `src/main.rs:6359`, `4417`, `src/capture.rs:103,126,217,408,937`, `src/qr.rs` | `shipped` | Unit tests (`capture.rs`, `qr.rs`), `--screenshot` |
| Tab 9: **Style** — 16 scrollable themes across 9 HLSL shader modes (`src/shader.hlsl`) + custom accent picker | `src/main.rs:6534`, `6671`, `2581`, `src/theme.rs:97`, `src/shader.hlsl:55,92-231` | `shipped` | Unit tests (`theme.rs:446`, `gpu.rs:650`), `--screenshot` |
| Tab 9: **Style** — scale (`85%-130%`), top-edge gap (`10-24` px), collapsed pill mode, Hide/Pin/Quit controls, DWM Blur/Acrylic backdrop | `src/main.rs:4013-4047`, `4610`, `6854`, `src/backdrop.rs:205` | `shipped` | Unit tests (`backdrop.rs`, `settings.rs`), `--screenshot` |
| Tab 9: **Style** — edge docking (`Top`, `Bottom`, `Left`, `Right`) | `src/main.rs:1245`, `2672`, `4747`, `6871` | `shipped` | Unit test (`main.rs:9325`) |
| Shape 1: **Pill** (`OverlayShape::Pill`) | `src/main.rs:2619`, `4791`, `src/gpu.rs:535`, `src/settings.rs:9` | `shipped` | Unit tests (`settings.rs:652`), `--screenshot` |
| Shape 2: **Rounded** (`OverlayShape::Rounded`) | `src/main.rs:2620`, `4792`, `src/gpu.rs:536` | `shipped` | Unit tests (`settings.rs:652`), `--screenshot` |
| Shape 3: **Square** (`OverlayShape::Square`) | `src/main.rs:2623`, `4794`, `src/gpu.rs:538` | `shipped` | Unit tests (`settings.rs:654`), `--screenshot` |
| Shape 4: **Notch** (`OverlayShape::Notch`) | `src/main.rs:1071`, `2622`, `4793`, `5033`, `src/gpu.rs:537` | `shipped` | Unit tests (`settings.rs:655`), `--screenshot` |
| Shape 5: **Floating** (`OverlayShape::Floating`) | `src/main.rs:2621`, `4792`, `src/gpu.rs:536` | `shipped` | Unit tests (`settings.rs:656`), `--screenshot` |
| Language 1: **English (`en`)** | `src/i18n.rs:150`, `src/main.rs:4889,7167` | `shipped` | Unit test (`i18n.rs:163`), `--selftest` |
| Language 2: **Spanish (`es`)** | `src/i18n.rs:151`, `src/main.rs:4688,4889` | `shipped` | Unit test (`i18n.rs:163`) |
| Language 3: **French (`fr`)** | `src/i18n.rs:152`, `src/main.rs:4688,4889` | `shipped` | Unit test (`i18n.rs:163`) |
| Language 4: **German (`de`)** | `src/i18n.rs:153`, `src/main.rs:4688,4889` | `shipped` | Unit test (`i18n.rs:163`) |
| Hotkey 1: **`Ctrl+Alt+D`** (Show / Hide toggle) | `src/main.rs:118`, `2368`, `3511`, `8919` | `shipped` | `RegisterHotKey` wired at startup (manual desktop check pending) |
| Hotkey 2: **`Ctrl+Alt+Space`** (Command & Lookup Palette: `=`, `>`, `@city`, Dictionary/Wiki) | `src/main.rs:119`, `2428-2472`, `3515`, `5662`, `8920` | `shipped` | Unit tests (`lookup.rs`, `tools.rs`), `RegisterHotKey` wired |
| Hotkey 3: **`Ctrl+Alt+G`** (Toggle Telemetry / Game HUD strip; header icon cycles all 5 modes) | `src/main.rs:120`, `2477`, `3523`, `4002`, `8926` | `shipped` | `README.md` wording corrected to match `toggle_game_hud` vs `HEADER_PILL_MODE_BUTTON` |
| Hotkey 4: **`Ctrl+Alt+M`** (Toggle Microphone Mute) | `src/main.rs:121`, `3527`, `8932` | `shipped` | `RegisterHotKey` wired (`AudioAction::ToggleMicMute`) |
| Right-click / tray quick menu, Explorer restart recovery, single-instance activation, lock/unlock, fullscreen exclusion, sleep/resume | `src/main.rs:2515`, `8875`, `8690`, `3569`, `1475`, `3556` | `shipped` | Unit tests (`main.rs` geometry & `741`), physical desktop checks pending |
| CLI `--theme <id>`, `--selftest`, `--probe`, `--screenshot` | `src/main.rs:8664`, `--selftest`, `8290`, `8400+` | `shipped` | `--selftest`, `--probe`, `--screenshot` executed |
| Privacy default: Clipboard capture off by default | `src/settings.rs:343,400`, `src/main.rs:8843` | `shipped` | `cargo test` (`settings.rs`), `--selftest` |
| Privacy default: Clipboard images off by default | `src/settings.rs:344,401`, `src/main.rs:8844` | `shipped` | `cargo test` (`settings.rs`), `--selftest` |
| Privacy default: Weather network calls off by default | `src/settings.rs:359,414`, `src/main.rs:8818` | `shipped` | `cargo test` (`settings.rs`), `--selftest` |
| Privacy default: Startup launch off by default | `src/settings.rs:340,398`, `src/main.rs:2835` | `shipped` | `cargo test` (`settings.rs`, `startup.rs`), `--selftest` |
| Privacy default: Shelf persistence off by default | `src/settings.rs:372,424`, `src/main.rs:2152` | `shipped` | `cargo test` (`settings.rs`, `shelf.rs`), `--selftest` |
| Privacy default: Notification listener disabled & idle by default (`notifications_enabled = false`) | `crates/superior-core/src/settings.rs`, `src/main.rs`, `src/notifications.rs` (blocks without polling when disabled or unpackaged), `crates/superior-linux/src/notifications.rs`, `crates/superior-macos/src/notifications.rs` | `shipped` | `settings::tests::hidden_dead_toggle_fields_still_deserialize_from_legacy_json`, `notifications::tests::disabled_notification_listener_stays_empty`, `--selftest` |
| Cross-platform incoming notification pill banner (`304×42`, `NOTIFS` toggle in `Style -> Shell`, Focus/DND gating, Windows MSIX identity disclosure, Linux D-Bus `BecomeMonitor`, macOS `Unavailable` status + internal alerts) | `crates/superior-core/src/painter.rs`, `crates/superior-core/src/controller.rs`, `src/notifications.rs`, `src/window.rs`, `src/ui/collapsed.rs`, `crates/superior-linux/src/notifications.rs`, `crates/superior-macos/src/notifications.rs` | `shipped` | `controller::tests::incoming_notification_banner_widens_pill_and_dismisses`, `notifications::tests::*`, `--probe` |
| Color Picker / Screenshot / OCR / QR fallback UI + Segoe Fluent/MDL2 fallback | `src/render.rs:159-162`, `src/main.rs:6359` | `shipped` | `--screenshot`, unit tests (`main.rs:9409`) |
| Reference project independence (no code/assets copied from WinUltra/WindyLand/Tomte/Windhawk/FluentFlyout) | `PROVENANCE.md`, `Cargo.toml` | `shipped` | Static source & license audit |

---

## 2. Registered `src/modules.rs` Descriptors (`modules::defaults()`)

`src/modules.rs:211-235` registers **21** `Box<dyn Module>` descriptors. None of the descriptor structs themselves invoke provider workers (workers are orchestrated directly in `src/main.rs`); `modules::defaults()` is iterated in `selftest()` (`src/main.rs`) to invoke `on_enable()`.

| # | Struct (`src/modules.rs:189-209`) | ID | Name | Classification | Runtime Call Site (`main()` / `src/`) | Notes |
| --- | --- | --- | --- | --- | --- | --- |
| 1 | `MediaModule` | `media` | `Media` | `has runtime behaviour` | `src/main.rs:8811`, `5889` | GSMTC worker + Media tab |
| 2 | `LyricsModule` | `lyrics` | `Lyrics` | `descriptor only` | None (`src/lyrics.rs` is `#[cfg(test)]`) | Unwired placeholder |
| 3 | `VolumeModule` | `volume` | `Volume & Spectrum` | `has runtime behaviour` | `src/main.rs:8814`, `8828`, `7391` | WASAPI audio + spectrum visualizer |
| 4 | `BrightnessModule` | `brightness` | `Brightness` | `has runtime behaviour` | `src/main.rs:8840`, `4167` | DDC/CI + WMI brightness worker |
| 5 | `ClipboardModule` | `clipboard` | `Clipboard` | `has runtime behaviour` | `src/main.rs:8842`, `7573` | Clipboard listener + history UI |
| 6 | `SystemModule` | `system` | `System & GPU` | `has runtime behaviour` | `src/main.rs:8850`, `7930` | System telemetry + GPU 3D % |
| 7 | `BluetoothModule` | `bluetooth` | `Bluetooth` | `has runtime behaviour` | `src/main.rs:8824`, `3029`, `5456` | BT device watcher + island alert |
| 8 | `PrivacyModule` | `privacy` | `Privacy & Keys` | `has runtime behaviour` | `src/main.rs:8853`, `5251`, `8326` | Cam/mic dots live; `read_lock_keys` is `--probe`-only |
| 9 | `TimerModule` | `timer` | `Timer` | `has runtime behaviour` | `src/main.rs:3358`, `4316`, `7753` | Countdown/Stopwatch/Pomodoro (`WaterReminder` unused) |
| 10 | `CalendarModule` | `calendar` | `Calendar & Weather` | `has runtime behaviour` | `src/main.rs:6030`, `8817` | Monthly calendar + Open-Meteo weather |
| 11 | `LookupModule` | `lookup` | `Quick Lookup` | `has runtime behaviour` | `src/main.rs:8821`, `3515`, `5662` | Command/Lookup palette (`Ctrl+Alt+Space`) |
| 12 | `GameOverlayModule` | `game-overlay` | `Game Overlay` | `has runtime behaviour` | `src/main.rs:2477`, `3523`, `5220` | Telemetry HUD pill / `Ctrl+Alt+G` |
| 13 | `ShelfModule` | `shelf` | `Shelf` | `has runtime behaviour` | `src/main.rs:3583`, `4492`, `8077` | File shelf, apps, snippets, OLE drag-out |
| 14 | `TasksModule` | `tasks` | `Calendar & Quick Tasks` | `descriptor only` | None (`src/tasks.rs` is `#[cfg(test)]`) | Unwired placeholder |
| 15 | `TaskReminderModule` | `task-reminders` | `Task Reminders` | `descriptor only` | None (`src/tasks.rs` is `#[cfg(test)]`) | Unwired placeholder |
| 16 | `NotificationModule` | `notifications` | `Notifications & DND` | `has runtime behaviour` | `src/state.rs`, `src/window.rs`, `src/notifications.rs`, `crates/superior-linux/src/notifications.rs`, `crates/superior-macos/src/notifications.rs` | DND suppresses overlays; opt-in `NOTIFS` banner wired (`RequiresPackageIdentity` on unpackaged Windows, D-Bus `BecomeMonitor` on Linux, `Unavailable` + internal alerts on macOS) |
| 17 | `ControlsModule` | `controls` | `Controls & Night Tint` | `has runtime behaviour` | `src/main.rs:8831`, `4185-4200` | Wi-Fi, BT, Night Tint, Focus Queue |
| 18 | `ToolsModule` | `tools` | `Color, Shot, OCR & QR` | `has runtime behaviour` | `src/main.rs:6359`, `4417` | `Tools` tab + ISO QR generator |
| 19 | `OcrModule` | `capture-ocr` | `Color Picker, Shot & OCR` | `has runtime behaviour` | `src/main.rs:4204,4435,4463` | Color Picker, Region Shot, Offline OCR |
| 20 | `LauncherModule` | `launcher` | `App & Settings Launcher` | `has runtime behaviour` | `src/main.rs:2441,4492,3945` | `>` launcher & Shelf app picker |
| 21 | `AgentsModule` | `agents` | `Local Agent Watcher` | `has runtime behaviour` (`--probe`-only) | `src/main.rs` (`--probe` only) | Dead `AI AGENTS` UI toggle removed in `546e03e` |

---

## 3. `Settings` Fields Without External Readers & UI Toggle Bugs

Fields defined in `struct Settings` (`src/settings.rs:334-388`) with **zero readers outside `src/settings.rs` and its unit tests**:

| Field (`src/settings.rs`) | Default | External Readers | Status & Action Needed (Phase 4) |
| --- | --- | --- | --- |
| `lyrics_enabled` (`settings.rs:354`) | `false` | `0` | Dormant placeholder (`src/lyrics.rs` is `#[cfg(test)]`) |
| `lyrics_offset_ms` (`settings.rs:356`) | `0` | `0` | Dormant placeholder |
| `lyrics_cache_max_mb` (`settings.rs:358`) | `25` | `0` | Dormant placeholder |
| `ui_version` (`settings.rs:382`) | `CURRENT_UI_VERSION` (`2`) | `0` | Used internally inside `settings.rs:492` schema migration |
| `pinned_shortcuts` (`settings.rs:386`) | `vec![]` | `0` | Dormant placeholder (`PinnedShortcut` at `settings.rs:307` unused externally) |

> Clarifications:
> - `per_monitor_offsets` (`settings.rs:387`) has no direct external field reads, **but** is accessed indirectly via `Settings::monitor_offset_dip()` and `Settings::adjust_monitor_offset_dip()` at `src/main.rs:959` and `4717`.
> - **Previously flagged dead UI toggles & stale submenu label (resolved across Round 2 and `feat/cross-platform`):**
>   1. The non-functional `AI AGENTS` (`agents_enabled`) toggle was removed from `Style` (`546e03e`) while keeping serde compatibility (`hidden_dead_toggle_fields_still_deserialize_from_legacy_json`). `notifications_enabled` is now wired to the active **`Style → Shell → NOTIFS`** toggle and collapsed phone-style pill banner (with MSIX gating on Windows, D-Bus `BecomeMonitor` on Linux, and honest `N/A OS` status on macOS).
>   2. Tray submenu title now reads `"Themes (16)"` dynamically from `Theme::PRESET_NAMES.len()` (`3a54002`).

---

## 4. Unwired Modules & Public Symbols Without Shipped Callers

1. **Modules excluded from the shipped release binary (`src/main.rs`):**
   - `src/lyrics.rs` (`#[cfg(test)] mod lyrics;` at `src/main.rs:18-19`)
   - `src/tasks.rs` (`#[cfg(test)] mod tasks;` at `src/main.rs:32-33`)
   - `src/notes.rs` (no `mod notes;` declaration in `src/main.rs`; never compiled)
2. **Test-only / dead `pub` items inside compiled modules (`0` non-`#[cfg(test)]` callers):**
   - `calendar::open_task_days_in_month` (`src/calendar.rs:208`, `#[cfg(test)]`)
   - `calendar::open_and_done_task_counts` (`src/calendar.rs:230`, `#[cfg(test)]`)
   - `clipboard::filter_clips` (`src/clipboard.rs:577`, `#[cfg(test)]`)
   - `media::RepeatMode` (`src/media.rs:65`) and `media::next_repeat_mode` (`src/media.rs:82`, `#[cfg(test)]`)
   - `timer::WaterReminder` (`src/timer.rs:149`) and `WATER_INTERVAL` (`src/timer.rs:6`) — compiled without `#[cfg(test)]`, `0` callers in `src/main.rs`
   - `tools::CalcState` (`src/tools.rs:15`), `tools::CalcHistoryEntry` (`src/tools.rs:8`), `CalcState::evaluate_and_record` (`src/tools.rs:23`), and `tools::format_utc_offset_hm` (`src/tools.rs:543`, `#[cfg(test)]`)
   - `modules::Module::on_disable` (`src/modules.rs`, dead-code warning target)
3. **Diagnostic-only (`--probe` only, never called during interactive GUI execution):**
   - `privacy::read_lock_keys` (`src/privacy.rs:32` -> `src/main.rs:8326` only)
   - `agents::sample_local_agents` (`src/agents.rs:31` -> `src/main.rs:8327` only)
