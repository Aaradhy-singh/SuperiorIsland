use crate::launcher::{execute_target, search_targets};
use crate::settings::CollapsedPillMode;
use crate::state::*;
use crate::tools::{convert_text_query, evaluate_expression, format_calc_result};
use crate::{
    begin_expand_transition, copy_unicode_text_to_clipboard, present_overlay, repaint_overlay,
    set_high_res_timer, set_hover_pos, settings_snapshot, stop_clock_rollover_timer,
    stop_heartbeat_timer, sync_backdrop, sync_clock_rollover_timer, sync_spectrum_gate,
    update_active_provider_timer, update_click_through_style, update_countdown_timer,
    update_fullscreen_state, update_saved_settings, wake_from_heartbeat,
};
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    MOD_ALT, MOD_CONTROL, RegisterHotKey, UnregisterHotKey, VK_D, VK_G, VK_M, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    IsWindowVisible, SW_HIDE, SW_SHOWNOACTIVATE, SetForegroundWindow, ShowWindow,
};

pub(crate) unsafe fn register_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = RegisterHotKey(hwnd, HOTKEY_ID, MOD_CONTROL | MOD_ALT, VK_D.0 as u32);
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_LOOKUP_ID,
            MOD_CONTROL | MOD_ALT,
            VK_SPACE.0 as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_GAME_HUD_ID,
            MOD_CONTROL | MOD_ALT,
            VK_G.0 as u32,
        );
        let _ = RegisterHotKey(
            hwnd,
            HOTKEY_MIC_MUTE_ID,
            MOD_CONTROL | MOD_ALT,
            VK_M.0 as u32,
        );
    }
}

pub(crate) unsafe fn unregister_hotkeys(hwnd: HWND) {
    unsafe {
        let _ = UnregisterHotKey(hwnd, HOTKEY_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_LOOKUP_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_GAME_HUD_ID);
        let _ = UnregisterHotKey(hwnd, HOTKEY_MIC_MUTE_ID);
    }
}

pub(crate) unsafe fn toggle_overlay(hwnd: HWND) {
    unsafe {
        if IsWindowVisible(hwnd).as_bool() {
            LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
            set_hover_pos(None);
            update_active_provider_timer(hwnd, false);
            sync_spectrum_gate(hwnd, false);
            stop_heartbeat_timer(hwnd);
            stop_clock_rollover_timer(hwnd);
            set_high_res_timer(false);
            let _ = ShowWindow(hwnd, SW_HIDE);
            sync_backdrop(hwnd, 0, 0, 1, 1);
        } else {
            wake_from_heartbeat(hwnd);
            present_overlay(hwnd);
            let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
            present_overlay(hwnd);
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
            update_fullscreen_state(hwnd);
            sync_clock_rollover_timer(hwnd);
        }
    }
}

pub(crate) unsafe fn open_quick_lookup(hwnd: HWND) {
    if !settings_snapshot().is_some_and(|s| s.quick_lookup_enabled) {
        return;
    }
    unsafe {
        reveal_overlay(hwnd);
        LOOKUP_UI_OPEN.store(true, Ordering::SeqCst);
        *LOOKUP_INPUT
            .get_or_init(|| Mutex::new(String::new()))
            .lock()
            .unwrap_or_else(|p| p.into_inner()) = String::new();
        if let Some(lookup) = LOOKUP.get() {
            lookup.reset_view();
        }
        update_click_through_style(hwnd);
        begin_expand_transition(hwnd, true);
        let _ = SetForegroundWindow(hwnd);
        repaint_overlay(hwnd);
    }
}

pub(crate) unsafe fn close_quick_lookup(hwnd: HWND) {
    LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
    unsafe {
        update_click_through_style(hwnd);
        begin_expand_transition(hwnd, false);
        update_active_provider_timer(hwnd, false);
        update_countdown_timer(hwnd);
        repaint_overlay(hwnd);
    }
}

pub(crate) unsafe fn submit_quick_lookup(hwnd: HWND) {
    let query = LOOKUP_INPUT
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .trim()
        .to_string();
    if query.is_empty() {
        return;
    }
    if let Some(expr) = query.strip_prefix('=') {
        let trimmed = expr.trim();
        if let Some(conv) = convert_text_query(trimmed) {
            let _ = copy_unicode_text_to_clipboard(hwnd, &conv);
            unsafe { close_quick_lookup(hwnd) };
            return;
        }
        if let Ok(val) = evaluate_expression(trimmed) {
            let _ = copy_unicode_text_to_clipboard(hwnd, &format_calc_result(val));
            unsafe { close_quick_lookup(hwnd) };
            return;
        }
    }
    if let Some(app_q) = query.strip_prefix('>') {
        let matches = search_targets(launch_index(), app_q, 1);
        if let Some(first) = matches.first() {
            let _ = execute_target(&first.target);
            unsafe { close_quick_lookup(hwnd) };
        }
        return;
    }
    if let Some(city_raw) = query
        .strip_prefix("@city ")
        .or_else(|| query.strip_prefix("@weather "))
    {
        let city = city_raw.trim().to_string();
        if !city.is_empty()
            && update_saved_settings(|s| {
                s.weather_city = city.clone();
                s.weather_enabled = true;
            })
            && let Some(weather) = WEATHER.get()
        {
            weather.configure(true, &city);
        }
        unsafe { close_quick_lookup(hwnd) };
        ACTIVE_TAB.store(TAB_PLAN, Ordering::SeqCst);
        unsafe {
            begin_expand_transition(hwnd, true);
            update_active_provider_timer(hwnd, true);
        }
        return;
    }
    if let Some(lookup) = LOOKUP.get() {
        lookup.lookup(&query);
    }
    unsafe { repaint_overlay(hwnd) };
}

pub(crate) unsafe fn toggle_game_hud(hwnd: HWND) {
    let cur_mode = settings_snapshot()
        .map(|s| effective_pill_mode(&s))
        .unwrap_or_default();
    let next_mode = if cur_mode == CollapsedPillMode::Telemetry {
        CollapsedPillMode::ClockMedia
    } else {
        CollapsedPillMode::Telemetry
    };
    if update_saved_settings(|s| {
        s.pill_mode = next_mode;
        s.game_overlay_enabled = next_mode == CollapsedPillMode::Telemetry;
    }) {
        if next_mode == CollapsedPillMode::Telemetry {
            EXPANDED.store(false, Ordering::SeqCst);
            LOOKUP_UI_OPEN.store(false, Ordering::SeqCst);
        }
        unsafe {
            update_click_through_style(hwnd);
            wake_from_heartbeat(hwnd);
            begin_expand_transition(hwnd, EXPANDED.load(Ordering::SeqCst));
            update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
            sync_clock_rollover_timer(hwnd);
        }
    }
}

pub(crate) unsafe fn reveal_overlay(hwnd: HWND) {
    unsafe {
        if settings_snapshot().is_some_and(|s| s.click_through_collapsed) {
            let _ = update_saved_settings(|s| s.click_through_collapsed = false);
            update_click_through_style(hwnd);
        }
        wake_from_heartbeat(hwnd);
        present_overlay(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        update_active_provider_timer(hwnd, EXPANDED.load(Ordering::SeqCst));
        update_countdown_timer(hwnd);
        update_fullscreen_state(hwnd);
        sync_clock_rollover_timer(hwnd);
        repaint_overlay(hwnd);
    }
}
