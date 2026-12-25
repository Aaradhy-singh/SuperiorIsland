use crate::calendar;
use crate::i18n;
use crate::layout::*;
use crate::lyrics::{self, LyricsStatus};
use crate::models::{
    AudioAvailability, Availability, BatteryStatus, ClipboardFilterKind, ExpandedSnapshots,
    LaunchTarget, LookupSnapshot, LookupStatus, NotificationAccess, PlaybackState, SPECTRUM_BANDS,
    SpectrumSnapshot, filter_clips,
};
use crate::notes_store::NotesStore;
use crate::qr;
use crate::settings::{
    AccentMode, AnimatedBackground, BackdropMaterial, CollapsedPillMode, EdgePosition,
    MonitorFollowMode, OverlayShape, SCALE_PRESETS, Settings, SpectrumStyle,
};
use crate::shelf::MAX_SHELF_ITEMS;
use crate::surface::{
    Canvas2d, ChromeSpec, GradientRoundedSpec, RadialGlowSpec, RoundedBounds, ThumbnailSpec,
    VectorIcon,
};
use crate::tasks::{
    self, TaskRow, format_due_compact, now_unix_epoch_seconds, sorted_open_then_done_rows,
    task_counts,
};
use crate::theme::{ShaderEffect, Theme};
use crate::timer::FocusPhase;
use crate::weather::{self, WeatherStatus};

pub type ColorPickPreview = crate::tools::ColorPickResult;

pub struct PaintState<'a> {
    pub settings: &'a Settings,
    pub snapshots: &'a ExpandedSnapshots,
    pub expanded: bool,
    pub pinned: bool,
    pub active_tab: u32,
    pub style_page: u32,
    pub style_theme_scroll_px: i32,
    pub timer_mode: u32,
    pub media_lyrics_view: bool,
    pub lyrics_plain_scroll: usize,
    pub clipboard_filter: ClipboardFilterKind,
    pub clipboard_search_focused: bool,
    pub clipboard_search_query: &'a str,
    pub plan_page: u32,
    pub tasks_rows: &'a [TaskRow],
    pub tasks_scroll: usize,
    pub task_input: &'a str,
    pub task_input_focused: bool,
    pub task_due_preset: u8,
    pub task_editing_line: Option<usize>,
    pub task_status_msg: &'a str,
    pub notes_store: &'a NotesStore,
    pub selected_note_idx: usize,
    pub note_editor_focused: bool,
    pub note_status_msg: &'a str,
    pub tool_page: u32,
    pub calendar_offset_months: i32,
    pub shelf_app_picker_open: bool,
    pub shelf_app_scroll: i32,
    pub qr_use_custom: bool,
    pub slim_maximized: bool,
    pub lookup_open: bool,
    pub lookup_query: &'a str,
    pub lookup_result: &'a LookupSnapshot,
    pub hover_pos: Option<(i32, i32)>,
    pub tab_pill_slot: f32,
    pub tab_slide_px: f32,
    pub hover_glow_pct: f32,
    pub countdown_seconds: u64,
    pub countdown_running: bool,
    pub countdown_finished: bool,
    pub stopwatch_seconds: u64,
    pub stopwatch_running: bool,
    pub stopwatch_laps: &'a [u64],
    pub focus_phase: FocusPhase,
    pub focus_completed_sessions: u32,
    pub focus_remaining_seconds: u64,
    pub focus_running: bool,
    pub water_seconds: u64,
    pub water_running: bool,
    pub water_due: bool,
    pub spark_cpu: &'a [u8],
    pub spark_gpu: &'a [u8],
    pub spark_net: &'a [u8],
    pub launch_targets: &'a [LaunchTarget],
    pub system_accent: Option<u32>,
    pub autostart_enabled: bool,
    pub color_pick_preview: Option<&'a ColorPickPreview>,
    pub ocr_text: &'a str,
    pub shot_message: &'a str,
    pub now_ticks: i64,
}

fn is_hovering(hover_pos: Option<(i32, i32)>, rect: ButtonRect) -> bool {
    hover_pos.is_some_and(|(hx, hy)| rect.contains(hx, hy))
}

fn shape_radius_dip(shape: OverlayShape, body_h_dip: i32) -> f32 {
    match shape {
        OverlayShape::Pill => (body_h_dip as f32 * 0.5).min(24.0),
        OverlayShape::Rounded | OverlayShape::Floating => (body_h_dip as f32 * 0.5).min(20.0),
        OverlayShape::Notch => (body_h_dip as f32 * 0.5).min(22.0),
        OverlayShape::Square => 4.0,
    }
}

fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

fn draw_glass_card(
    canvas: &mut dyn Canvas2d,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    theme: Theme,
) {
    let liquid = theme.effect == ShaderEffect::LiquidGlass && !theme.is_light();
    if liquid {
        canvas.fill_rounded_rect_f(x, y, w, h, radius, 0xFFFFFF, 0.08);
        canvas.draw_rounded_rect_f(x, y, w, h, radius, 1.0, 0xFFFFFF, 0.18);
        let inset = (radius * 0.55).clamp(4.0, w * 0.25);
        if w > inset * 2.0 + 4.0 {
            canvas.draw_line_alpha(
                x + inset,
                y + 1.0,
                x + w - inset,
                y + 1.0,
                1.0,
                0xFFFFFF,
                0.25,
            );
        }
    } else {
        canvas.fill_rounded_rect_f(x, y, w, h, radius, theme.card_rgb(), 0.72);
        canvas.draw_rounded_rect_f(x, y, w, h, radius, 1.0, theme.border_rgb(), 0.36);
    }
}

fn draw_button_state(
    canvas: &mut dyn Canvas2d,
    text: &str,
    rect: ButtonRect,
    theme: Theme,
    selected: bool,
    hovered: bool,
) {
    let radius = (rect.height as f32 * 0.42).min(11.0);
    let card = theme.card_rgb();
    let liquid = theme.effect == ShaderEffect::LiquidGlass && !theme.is_light();
    if selected {
        let top = Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16);
        let bottom = if hovered {
            Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.08)
        } else {
            theme.accent
        };
        canvas.fill_rounded_gradient_v(GradientRoundedSpec {
            x: rect.x as f32,
            y: rect.y as f32,
            width: rect.width as f32,
            height: rect.height as f32,
            radius,
            top_rgb: top,
            top_alpha: 0.98,
            bottom_rgb: bottom,
            bottom_alpha: 0.96,
        });
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            0xFFFFFF,
            if hovered { 0.36 } else { 0.22 },
        );
        let fg = Theme::contrast_fg(theme.accent);
        canvas.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, fg);
    } else if liquid {
        canvas.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            0xFFFFFF,
            if hovered { 0.15 } else { 0.08 },
        );
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered { theme.accent } else { 0xFFFFFF },
            if hovered { 0.68 } else { 0.18 },
        );
        let inset = (radius * 0.55).clamp(4.0, rect.width as f32 * 0.25);
        if rect.width as f32 > inset * 2.0 + 4.0 {
            canvas.draw_line_alpha(
                rect.x as f32 + inset,
                rect.y as f32 + 1.0,
                rect.x as f32 + rect.width as f32 - inset,
                rect.y as f32 + 1.0,
                1.0,
                0xFFFFFF,
                0.25,
            );
        }
        canvas.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, theme.text);
    } else {
        let fill = if hovered {
            Theme::mix_rgb(card, theme.text, 0.13)
        } else {
            card
        };
        canvas.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            if hovered { 0.95 } else { 0.84 },
        );
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if hovered { 0.65 } else { 0.38 },
        );
        canvas.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, theme.text);
    }
}

fn draw_button(
    canvas: &mut dyn Canvas2d,
    text: &str,
    rect: ButtonRect,
    theme: Theme,
    selected: bool,
    hover_pos: Option<(i32, i32)>,
) {
    draw_button_state(
        canvas,
        text,
        rect,
        theme,
        selected,
        is_hovering(hover_pos, rect),
    );
}

fn draw_icon_pill(
    canvas: &mut dyn Canvas2d,
    icon: VectorIcon,
    rect: ButtonRect,
    theme: Theme,
    active: bool,
    danger: bool,
    hover_pos: Option<(i32, i32)>,
) {
    let hovered = is_hovering(hover_pos, rect);
    let radius = (rect.height as f32 * 0.44).min(10.0);
    let liquid = theme.effect == ShaderEffect::LiquidGlass && !theme.is_light();
    if active || (danger && hovered) {
        let fill = if danger && hovered {
            0xE11D48
        } else {
            theme.accent
        };
        canvas.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            0.95,
        );
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if danger && hovered {
                0xFDA4AF
            } else {
                0xFFFFFF
            },
            if hovered { 0.42 } else { 0.24 },
        );
    } else if liquid {
        canvas.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            0xFFFFFF,
            if hovered { 0.16 } else { 0.08 },
        );
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered { theme.accent } else { 0xFFFFFF },
            if hovered { 0.65 } else { 0.18 },
        );
        let inset = (radius * 0.55).clamp(4.0, rect.width as f32 * 0.25);
        if rect.width as f32 > inset * 2.0 + 4.0 {
            canvas.draw_line_alpha(
                rect.x as f32 + inset,
                rect.y as f32 + 1.0,
                rect.x as f32 + rect.width as f32 - inset,
                rect.y as f32 + 1.0,
                1.0,
                0xFFFFFF,
                0.25,
            );
        }
    } else {
        let fill = if hovered {
            Theme::mix_rgb(theme.card_rgb(), theme.text, 0.15)
        } else {
            theme.card_rgb()
        };
        canvas.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            if hovered { 0.92 } else { 0.78 },
        );
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if hovered { 0.60 } else { 0.35 },
        );
    }
    let fg = if danger && hovered {
        0xFFFFFF
    } else if active {
        Theme::contrast_fg(theme.accent)
    } else {
        theme.text
    };
    let icon_sz = (rect.height.min(rect.width) as f32 * 0.62).clamp(16.0, 22.0);
    canvas.draw_icon(
        icon,
        rect.x as f32 + rect.width as f32 * 0.5,
        rect.y as f32 + rect.height as f32 * 0.5,
        icon_sz,
        fg,
        1.0,
    );
}

#[allow(clippy::too_many_arguments)]
fn draw_icon_label_pill(
    canvas: &mut dyn Canvas2d,
    icon: VectorIcon,
    text: &str,
    rect: ButtonRect,
    theme: Theme,
    selected: bool,
    hover_pos: Option<(i32, i32)>,
) {
    let hovered = is_hovering(hover_pos, rect);
    let radius = (rect.height as f32 * 0.42).min(11.0);
    let card = theme.card_rgb();
    if selected {
        canvas.fill_rounded_gradient_v(GradientRoundedSpec {
            x: rect.x as f32,
            y: rect.y as f32,
            width: rect.width as f32,
            height: rect.height as f32,
            radius,
            top_rgb: Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16),
            top_alpha: 0.98,
            bottom_rgb: if hovered {
                Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.08)
            } else {
                theme.accent
            },
            bottom_alpha: 0.96,
        });
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            0xFFFFFF,
            if hovered { 0.36 } else { 0.18 },
        );
    } else {
        canvas.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            if hovered {
                Theme::mix_rgb(card, theme.text, 0.13)
            } else {
                card
            },
            if hovered { 0.95 } else { 0.84 },
        );
        canvas.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            if hovered {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if hovered { 0.65 } else { 0.38 },
        );
    }
    let fg = if selected {
        Theme::contrast_fg(theme.accent)
    } else {
        theme.text
    };
    let ix = rect.x as f32 + 15.0;
    let iy = rect.y as f32 + rect.height as f32 * 0.5;
    canvas.draw_icon(icon, ix, iy, 14.5, fg, 1.0);
    canvas.draw_centered_text(
        text,
        rect.x + 27,
        rect.y,
        (rect.width - 30).max(16),
        rect.height,
        fg,
    );
}

fn pill_mode_icon(mode: CollapsedPillMode) -> VectorIcon {
    match mode {
        CollapsedPillMode::ClockMedia => VectorIcon::ModeClock,
        CollapsedPillMode::Telemetry => VectorIcon::ModeCpu,
        CollapsedPillMode::NetSpeed => VectorIcon::ModeNet,
        CollapsedPillMode::Weather => VectorIcon::ModeWeather,
        CollapsedPillMode::Battery => VectorIcon::ModeBattery,
    }
}

/// Paints body chrome + morphing UI onto `canvas` inside a canvas sized `(body_w + pad*2) x (body_h + pad*2)`.
pub fn paint_layered(
    canvas: &mut dyn Canvas2d,
    body_w: i32,
    body_h: i32,
    pad: i32,
    expand_mix: f32,
    state: &PaintState<'_>,
) {
    let theme = effective_theme(state.settings, &state.snapshots.media, state.system_accent);
    let radius = shape_radius_dip(state.settings.shape, body_h);
    let glass_alpha = if state.settings.backdrop_material == BackdropMaterial::None {
        theme.glass_alpha()
    } else {
        (theme.glass_alpha() - 0.14).clamp(0.62, 0.88)
    };
    canvas.draw_island_chrome(ChromeSpec {
        body_x: pad as f32,
        body_y: pad as f32,
        body_w: body_w as f32,
        body_h: body_h as f32,
        radius,
        top_rgb: theme.top_grad_rgb(),
        bottom_rgb: theme.background,
        border_rgb: theme.border_rgb(),
        accent_rgb: theme.accent,
        glass_alpha,
        light_theme: theme.is_light(),
        clip_top_shadow: state.settings.shape == OverlayShape::Notch
            && state.settings.edge == EdgePosition::Top,
    });
    canvas.set_origin(pad as f32, pad as f32);
    paint_morph_content(canvas, body_w, body_h, expand_mix, pad as f32, state);
}

/// Paints only the foreground content (collapsed, morphing, or expanded), leaving any GPU shader backdrop behind it.
pub fn paint_morph_content(
    canvas: &mut dyn Canvas2d,
    width_dip: i32,
    height_dip: i32,
    expand_mix: f32,
    base_origin_dip: f32,
    state: &PaintState<'_>,
) {
    let theme = effective_theme(state.settings, &state.snapshots.media, state.system_accent);
    let strings = i18n::strings(state.settings.language);
    let mix = expand_mix.clamp(0.0, 1.0);

    if mix <= 0.02 && height_dip <= 70 {
        paint_collapsed(canvas, width_dip, height_dip, state, theme, strings);
        return;
    }
    if mix >= 0.96 && width_dip >= EXPANDED_WIDTH - 2 && height_dip >= EXPANDED_HEIGHT - 2 {
        paint_expanded_surface(canvas, width_dip, height_dip, state, theme, strings);
        return;
    }

    canvas.push_clip_translate(0.0, 0.0, width_dip as f32, height_dip as f32, 0.0);
    let collapsed_alpha = (1.0 - mix / 0.34).clamp(0.0, 1.0);
    if collapsed_alpha > 0.03 {
        let (cw, ch) =
            active_collapsed_dims_from_snaps(state.settings, state.snapshots, state.slim_maximized);
        let dx_c = (width_dip as f32 - cw as f32) * 0.5;
        let dy_c = ((height_dip as f32 - ch as f32) * 0.14).clamp(0.0, 6.0);
        canvas.set_origin(base_origin_dip + dx_c, base_origin_dip + dy_c);
        canvas.push_alpha_layer(collapsed_alpha, 0.0, 0.0, cw as f32, ch as f32);
        paint_collapsed(canvas, cw, ch, state, theme, strings);
        canvas.pop_alpha_layer();
        canvas.set_origin(base_origin_dip, base_origin_dip);
    }

    let expanded_alpha = smoothstep(0.18, 0.90, mix);
    if expanded_alpha > 0.03 {
        let scale_e = 0.94 + 0.06 * smoothstep(0.18, 0.96, mix);
        let dx_e = (width_dip as f32 - EXPANDED_WIDTH as f32) * 0.5;
        let dy_e = -5.0 * (1.0 - smoothstep(0.18, 0.96, mix));
        canvas.set_origin(base_origin_dip + dx_e, base_origin_dip + dy_e);
        if expanded_alpha < 0.97 {
            canvas.push_alpha_layer(
                expanded_alpha,
                0.0,
                0.0,
                EXPANDED_WIDTH as f32,
                EXPANDED_HEIGHT as f32,
            );
        }
        canvas.push_clip_scale_translate(
            0.0,
            0.0,
            EXPANDED_WIDTH as f32,
            EXPANDED_HEIGHT as f32,
            EXPANDED_WIDTH as f32 * 0.5,
            20.0,
            scale_e,
            0.0,
        );
        paint_expanded_surface(
            canvas,
            EXPANDED_WIDTH,
            EXPANDED_HEIGHT,
            state,
            theme,
            strings,
        );
        canvas.pop_clip_translate(0.0);
        if expanded_alpha < 0.97 {
            canvas.pop_alpha_layer();
        }
        canvas.set_origin(base_origin_dip, base_origin_dip);
    }
    canvas.pop_clip_translate(0.0);
}

fn paint_collapsed(
    canvas: &mut dyn Canvas2d,
    width_dip: i32,
    height_dip: i32,
    state: &PaintState<'_>,
    theme: Theme,
    strings: &i18n::Strings,
) {
    let settings = state.settings;
    let snaps = state.snapshots;
    if !(settings.slim_on_maximized && state.slim_maximized)
        && let Some(banner) = &snaps.notifications.active_banner
    {
        canvas.fill_circle_alpha(22.0, 21.0, 12.0, theme.accent, 0.20);
        canvas.draw_icon(VectorIcon::Bell, 22.0, 21.0, 15.0, theme.accent, 0.98);
        let title = banner.banner_title();
        let sub = banner.banner_subtitle();
        let has_sub = !sub.is_empty() && sub != title;
        let text_w = (width_dip - 92).max(110);
        if has_sub {
            canvas.draw_text(&truncate_text(&title, 26), 40, 5, text_w, theme.text, true);
            canvas.draw_caption(&truncate_text(&sub, 34), 40, 22, text_w, theme.muted);
        } else {
            canvas.draw_text(&truncate_text(&title, 26), 40, 12, text_w, theme.text, true);
        }
        let badge_x = (width_dip - 48) as f32;
        canvas.fill_rounded_rect_f(badge_x, 12.0, 36.0, 18.0, 9.0, theme.accent, 0.22);
        canvas.draw_rounded_rect_f(badge_x, 12.0, 36.0, 18.0, 9.0, 1.0, theme.accent, 0.55);
        canvas.draw_caption_centered("NEW", badge_x as i32, 13, 36, 16, theme.accent);
        return;
    }
    match effective_pill_mode(settings) {
        CollapsedPillMode::Telemetry => {
            let cpu = snaps.system.cpu_percent.unwrap_or(0);
            let gpu = snaps.system.gpu_percent.unwrap_or(0);
            let ram = snaps.system.memory_percent.unwrap_or(0);
            canvas.fill_circle_alpha(22.0, 21.0, 11.0, theme.accent, 0.14);
            canvas.draw_icon(VectorIcon::ModeCpu, 22.0, 21.0, 14.0, theme.accent, 0.95);
            let avail_w = (width_dip - 54).max(160);
            let stride = avail_w / 3;
            let bar_w = (stride - 10).max(46) as f32;
            for (lbl, pct, col, mx) in [
                ("CPU", cpu, theme.accent, 39),
                ("GPU", gpu, theme.secondary, 39 + stride),
                ("RAM", ram, theme.success, 39 + stride * 2),
            ] {
                if mx + bar_w as i32 > width_dip - 12 {
                    continue;
                }
                canvas.draw_caption(&format!("{lbl} {pct}%"), mx, 6, stride - 4, theme.text);
                canvas.fill_rounded_rect_f(
                    mx as f32,
                    26.0,
                    bar_w,
                    5.0,
                    2.5,
                    theme.card_rgb(),
                    0.75,
                );
                let fw = (bar_w * (pct.min(100) as f32 / 100.0)).max(5.0);
                canvas.fill_rounded_rect_f(mx as f32, 26.0, fw, 5.0, 2.5, col, 0.92);
            }
            if snaps.privacy.camera_active || snaps.privacy.microphone_active {
                canvas.fill_circle((width_dip - 11) as f32, 21.0, 3.2, theme.warning);
            }
            return;
        }
        CollapsedPillMode::NetSpeed => {
            let (down_str, up_str, down_bps, up_bps) = match (
                snaps.system.download_bytes_per_second,
                snaps.system.upload_bytes_per_second,
            ) {
                (Some(d), Some(u)) => (
                    format_network_rate(d),
                    format_network_rate(u),
                    d as f32,
                    u as f32,
                ),
                _ => ("--".to_owned(), "--".to_owned(), 0.0, 0.0),
            };
            canvas.fill_circle_alpha(22.0, 21.0, 11.0, theme.accent, 0.14);
            canvas.draw_icon(VectorIcon::ModeNet, 22.0, 21.0, 14.0, theme.accent, 0.95);
            let avail_w = (width_dip - 56).max(140);
            let half_w = avail_w / 2;
            let bar_w = (half_w - 12).max(52) as f32;
            canvas.draw_caption(&format!("DN {down_str}"), 39, 6, half_w - 6, theme.text);
            canvas.fill_rounded_rect_f(39.0, 26.0, bar_w, 5.0, 2.5, theme.card_rgb(), 0.75);
            let d_frac = (down_bps / 2_000_000.0).clamp(0.08, 1.0);
            canvas.fill_rounded_rect_f(
                39.0,
                26.0,
                (bar_w * d_frac).max(5.0),
                5.0,
                2.5,
                theme.accent,
                0.92,
            );
            let div_x = (39 + half_w - 4) as f32;
            canvas.draw_line_alpha(div_x, 11.0, div_x, 31.0, 1.0, theme.border_rgb(), 0.36);
            let ux = 39 + half_w + 4;
            canvas.draw_caption(&format!("UP {up_str}"), ux, 6, half_w - 6, theme.muted);
            canvas.fill_rounded_rect_f(ux as f32, 26.0, bar_w, 5.0, 2.5, theme.card_rgb(), 0.75);
            let u_frac = (up_bps / 1_000_000.0).clamp(0.08, 1.0);
            canvas.fill_rounded_rect_f(
                ux as f32,
                26.0,
                (bar_w * u_frac).max(5.0),
                5.0,
                2.5,
                theme.secondary,
                0.85,
            );
            return;
        }
        CollapsedPillMode::Weather => {
            let now_local = calendar::current_local_datetime();
            let clock = calendar::format_clock(now_local, settings.clock_24h, false);
            let short_date = calendar::format_short_date(now_local);
            canvas.fill_circle_alpha(22.0, 21.0, 11.0, theme.accent, 0.14);
            canvas.draw_icon(
                VectorIcon::ModeWeather,
                22.0,
                21.0,
                14.5,
                theme.accent,
                0.95,
            );
            if settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready {
                let temp =
                    weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit);
                let split_x = (width_dip - 88).max(122);
                canvas.draw_text(&clock, 39, 5, split_x - 45, theme.text, true);
                canvas.draw_caption(
                    &truncate_text(&short_date, 12),
                    39,
                    22,
                    split_x - 45,
                    theme.muted,
                );
                canvas.draw_line_alpha(
                    split_x as f32,
                    11.0,
                    split_x as f32,
                    31.0,
                    1.0,
                    theme.border_rgb(),
                    0.42,
                );
                canvas.draw_text(&temp, split_x + 10, 5, 68, theme.accent, true);
                canvas.draw_caption(
                    &truncate_text(&snaps.weather.condition, 11),
                    split_x + 10,
                    22,
                    68,
                    theme.muted,
                );
            } else {
                canvas.draw_text(&clock, 39, 5, width_dip - 54, theme.text, true);
                let sub = if !settings.weather_enabled {
                    format!("{short_date} · Weather Off")
                } else if settings.weather_city.trim().is_empty() {
                    format!("{short_date} · Set City")
                } else {
                    format!("{short_date} · {}", settings.weather_city.trim())
                };
                canvas.draw_caption(
                    &truncate_text(&sub, 20),
                    39,
                    22,
                    width_dip - 54,
                    theme.muted,
                );
            }
            return;
        }
        CollapsedPillMode::Battery => {
            let (pct, label, col) = match snaps.system.battery {
                BatteryStatus::Percent(v) => (
                    v,
                    format!("{v}%"),
                    if v <= 20 {
                        theme.warning
                    } else {
                        theme.success
                    },
                ),
                BatteryStatus::NoBattery => (100, "AC".to_owned(), theme.accent),
                BatteryStatus::Unavailable => (0, "--".to_owned(), theme.muted),
            };
            canvas.fill_circle_alpha(22.0, 21.0, 11.0, col, 0.16);
            canvas.draw_icon(VectorIcon::ModeBattery, 22.0, 21.0, 14.5, col, 0.96);
            canvas.draw_text("Battery", 39, 5, 90, theme.text, true);
            canvas.draw_caption_centered(&label, width_dip - 56, 4, 42, 18, col);
            let bar_w = (width_dip - 56).max(40) as f32;
            canvas.fill_rounded_rect_f(39.0, 26.0, bar_w, 5.0, 2.5, theme.card_rgb(), 0.78);
            let bw = (bar_w * (pct.min(100) as f32 / 100.0)).max(6.0);
            canvas.fill_rounded_rect_f(39.0, 26.0, bw, 5.0, 2.5, col, 0.92);
            return;
        }
        CollapsedPillMode::ClockMedia => {}
    }

    if settings.slim_on_maximized && state.slim_maximized && width_dip <= SLIM_COLLAPSED_WIDTH {
        let now_local = calendar::current_local_datetime();
        let slim_lbl = if snaps.media.availability == Availability::Ready
            && snaps.media.playback == PlaybackState::Playing
        {
            truncate_text(&snaps.media.title, 13)
        } else {
            calendar::format_clock(now_local, settings.clock_24h, false)
        };
        canvas.draw_text(&slim_lbl, 24, 9, width_dip - 32, theme.text, true);
        return;
    }

    let now_local = calendar::current_local_datetime();
    let (title, subtitle, warn_sub) = if state.countdown_finished {
        ("Timer Done".to_owned(), "Tap to restart".to_owned(), true)
    } else if state.timer_mode == TIMER_MODE_STOPWATCH && state.stopwatch_running {
        (
            "Stopwatch".to_owned(),
            format_stopwatch(state.stopwatch_seconds),
            false,
        )
    } else if state.timer_mode == TIMER_MODE_POMODORO && state.focus_running {
        (
            match state.focus_phase {
                FocusPhase::Focus => "Focus".to_owned(),
                FocusPhase::Break => "Break".to_owned(),
            },
            format_timer(state.focus_remaining_seconds),
            false,
        )
    } else if state.countdown_running {
        (
            "Timer".to_owned(),
            format_timer(state.countdown_seconds),
            false,
        )
    } else if snaps.media.availability == Availability::Ready
        && snaps.media.playback == PlaybackState::Playing
    {
        let sub = if !snaps.media.artist.is_empty() {
            snaps.media.artist.clone()
        } else {
            "Playing".to_owned()
        };
        (
            media_title(&snaps.media, strings),
            truncate_text(&sub, 20),
            false,
        )
    } else if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        let active = match (snaps.privacy.camera_active, snaps.privacy.microphone_active) {
            (true, true) => "Camera + Mic",
            (true, false) => "Camera Active",
            (false, true) => "Mic Active",
            (false, false) => unreachable!(),
        };
        (active.to_owned(), "Privacy Guard".to_owned(), true)
    } else {
        (
            calendar::format_clock(now_local, settings.clock_24h, false),
            calendar::format_short_date(now_local),
            false,
        )
    };

    let media_playing_pill = snaps.media.availability == Availability::Ready
        && snaps.media.playback == PlaybackState::Playing;
    let glow_mix = (state.hover_glow_pct / 100.0).clamp(0.0, 1.0);
    if glow_mix > 0.02 {
        let pill_radius = (height_dip as f32 * 0.5).min(24.0);
        canvas.fill_radial_glow_in_rounded(
            RadialGlowSpec {
                cx: width_dip as f32 * 0.5,
                cy: height_dip as f32 * 0.5,
                rx: width_dip as f32 * 0.48,
                ry: height_dip as f32 * 0.85,
                rgb: theme.accent,
                center_alpha: 0.16 * glow_mix,
            },
            RoundedBounds {
                x: 0.0,
                y: 0.0,
                width: width_dip as f32,
                height: height_dip as f32,
                radius: pill_radius,
            },
        );
    }
    if media_playing_pill && let Some(art) = snaps.media.art.as_ref() {
        canvas.fill_rounded_rect_f(10.0, 8.0, 26.0, 26.0, 7.0, theme.card_rgb(), 0.9);
        canvas.draw_bgra_thumbnail(ThumbnailSpec {
            x: 10,
            y: 8,
            width: 26,
            height: 26,
            img_w: art.width,
            img_h: art.height,
            bgra_top_down: &art.bgra,
        });
        canvas.draw_rounded_rect_f(10.0, 8.0, 26.0, 26.0, 7.0, 1.0, theme.border_rgb(), 0.5);
    } else {
        let cy = height_dip as f32 * 0.5;
        canvas.fill_circle_alpha(20.0, cy, 11.5 + glow_mix * 2.0, theme.accent, 0.22);
        canvas.draw_icon(VectorIcon::ModeClock, 20.0, cy, 14.5, theme.accent, 1.0);
    }

    let left_x = if media_playing_pill && snaps.media.art.is_some() {
        42
    } else {
        39
    };
    let weather_ready = settings.weather_enabled && snaps.weather.status == WeatherStatus::Ready;
    let bat_ready = matches!(snaps.system.battery, BatteryStatus::Percent(_));
    let right_reserve = if weather_ready {
        104
    } else if bat_ready {
        72
    } else {
        42
    };
    let text_w = (width_dip - left_x - right_reserve).max(86);
    canvas.draw_text(
        &truncate_text(&title, 18),
        left_x,
        5,
        text_w,
        theme.text,
        true,
    );
    canvas.draw_caption(
        &truncate_text(&subtitle, 22),
        left_x,
        22,
        text_w + 4,
        if warn_sub { theme.warning } else { theme.muted },
    );

    if weather_ready {
        let div_x = (width_dip - 96).max(left_x + 76) as f32;
        canvas.draw_line_alpha(div_x, 11.0, div_x, 31.0, 1.0, theme.border_rgb(), 0.42);
        let temp = weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit);
        canvas.draw_icon(
            VectorIcon::ModeWeather,
            div_x + 17.0,
            13.0,
            13.5,
            theme.accent,
            0.94,
        );
        canvas.draw_text(&temp, (div_x + 28.0) as i32, 5, 56, theme.accent, true);
        let cond = if !snaps.weather.condition.trim().is_empty() {
            snaps.weather.condition.trim()
        } else {
            settings.weather_city.trim()
        };
        canvas.draw_caption(
            &truncate_text(cond, 12),
            (div_x + 10.0) as i32,
            22,
            72,
            theme.muted,
        );
    } else if let BatteryStatus::Percent(bat) = snaps.system.battery {
        let div_x = (width_dip - 68).max(left_x + 76) as f32;
        let bat_col = if bat <= 20 {
            theme.warning
        } else {
            theme.muted
        };
        canvas.draw_line_alpha(div_x, 11.0, div_x, 31.0, 1.0, theme.border_rgb(), 0.36);
        canvas.draw_icon(
            VectorIcon::ModeBattery,
            div_x + 14.0,
            13.0,
            13.0,
            bat_col,
            0.92,
        );
        canvas.draw_text(
            &format!("{bat}%"),
            (div_x + 24.0) as i32,
            5,
            40,
            bat_col,
            true,
        );
        canvas.fill_rounded_rect_f(div_x + 9.0, 26.5, 40.0, 4.0, 2.0, theme.card_rgb(), 0.78);
        let fw = (40.0 * (bat.min(100) as f32 / 100.0)).max(5.0);
        canvas.fill_rounded_rect_f(div_x + 9.0, 26.5, fw, 4.0, 2.0, bat_col, 0.90);
    } else if media_playing_pill
        && settings.spectrum_style != SpectrumStyle::Off
        && snaps.spectrum.active
    {
        for i in 0..5usize {
            let lvl = snaps.spectrum.bands[(i * 2) % SPECTRUM_BANDS].clamp(0.15, 1.0);
            let bh = (4.0 + lvl * 14.0).round();
            let bx = (width_dip - 36 + i as i32 * 5) as f32;
            let by = 21.0 - bh * 0.5;
            canvas.fill_rounded_rect_f(bx, by, 3.0, bh, 1.5, theme.accent, 0.90);
        }
    } else if !(snaps.privacy.camera_active || snaps.privacy.microphone_active) {
        canvas.fill_rounded_rect_f(
            (width_dip - 32) as f32,
            19.0,
            16.0,
            4.0,
            2.0,
            theme.accent,
            0.42,
        );
    }

    if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        canvas.fill_circle((width_dip - 10) as f32, 21.0, 3.4, theme.warning);
    } else if settings.respect_dnd && snaps.dnd.active {
        canvas.fill_circle((width_dip - 10) as f32, 21.0, 3.0, theme.accent);
    }
}

fn hovered_tooltip(state: &PaintState<'_>) -> Option<String> {
    let (hx, hy) = state.hover_pos?;
    let settings = state.settings;
    if HEADER_THEME_BUTTON.contains(hx, hy) {
        let name = settings
            .theme
            .preset_name()
            .map(Theme::display_label)
            .unwrap_or("Custom");
        return Some(format!("Theme · {name}"));
    }
    if HEADER_PILL_MODE_BUTTON.contains(hx, hy) {
        return Some(format!(
            "Collapsed · {}",
            effective_pill_mode(settings).label()
        ));
    }
    if HEADER_GAP_BUTTON.contains(hx, hy) {
        return Some(format!(
            "Top Spacing · {}px",
            settings.effective_top_gap_dip()
        ));
    }
    if HEADER_SIZE_BUTTON.contains(hx, hy) {
        return Some(format!("Overlay Scale · {}%", settings.scale_percent));
    }
    if PIN_BUTTON.contains(hx, hy) {
        return Some(
            if state.pinned {
                "Unpin Panel"
            } else {
                "Pin Panel Open"
            }
            .to_owned(),
        );
    }
    if HIDE_BUTTON.contains(hx, hy) {
        return Some("Collapse Pill".to_owned());
    }
    if QUIT_BUTTON.contains(hx, hy) {
        return Some("Quit SuperiorIsland".to_owned());
    }
    if (96..=308).contains(&hx) && (12..=38).contains(&hy) {
        return Some("Quick Lookup · Ctrl+Alt+Space".to_owned());
    }
    if let Some(tab) = tab_at(hx, hy) {
        let label = match tab {
            TAB_MEDIA => "Media Controls",
            TAB_VOLUME => "Volume, Display & Controls",
            TAB_CLIPBOARD => "Clipboard History",
            TAB_TIMER => "Countdown, Stopwatch & Focus",
            TAB_SYSTEM => "System Telemetry",
            TAB_PLAN => "Calendar & Live Weather",
            TAB_SHELF => "File Shelf",
            TAB_TOOLS => "Tools · Color · Shot · QR",
            TAB_SETTINGS => "Themes, Shader FX & Shell",
            _ => "",
        };
        if !label.is_empty() {
            return Some(label.to_owned());
        }
    }
    if hy >= 88
        && state.active_tab == TAB_SETTINGS
        && state.style_page == STYLE_PAGE_COLORS
        && let Some(idx) = settings_palette_index_at(hx, hy, state.style_theme_scroll_px)
        && let Some(name) = Theme::PRESET_NAMES.get(idx)
        && let Some(th) = Theme::named(name)
    {
        return Some(format!(
            "{} · {}",
            Theme::display_label(name),
            th.effect.label()
        ));
    }
    if state.active_tab == TAB_SETTINGS
        && state.style_page == STYLE_PAGE_SHELL
        && SHELL_NOTIF_BUTTON.contains(hx, hy)
    {
        return Some("Incoming App Notification Banners".to_owned());
    }
    None
}

fn paint_expanded_surface(
    canvas: &mut dyn Canvas2d,
    width_dip: i32,
    height_dip: i32,
    state: &PaintState<'_>,
    theme: Theme,
    strings: &i18n::Strings,
) {
    let settings = state.settings;
    let snaps = state.snapshots;

    draw_icon_pill(
        canvas,
        VectorIcon::Palette,
        HEADER_THEME_BUTTON,
        theme,
        false,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        pill_mode_icon(effective_pill_mode(settings)),
        HEADER_PILL_MODE_BUTTON,
        theme,
        effective_pill_mode(settings) != CollapsedPillMode::ClockMedia,
        false,
        state.hover_pos,
    );

    if let Some(tip) = hovered_tooltip(state) {
        canvas.fill_rounded_rect_f(96.0, 14.0, 212.0, 24.0, 12.0, theme.card_rgb(), 0.92);
        canvas.draw_rounded_rect_f(96.0, 14.0, 212.0, 24.0, 12.0, 1.0, theme.accent, 0.55);
        canvas.draw_caption_centered(&truncate_text(&tip, 32), 102, 16, 200, 20, theme.text);
    } else if settings.focus_mode {
        canvas.fill_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, theme.accent, 0.22);
        canvas.draw_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, 1.0, theme.accent, 0.5);
        canvas.draw_caption_centered(strings.focus_mode_label, 124, 16, 156, 20, theme.accent);
    } else if settings.respect_dnd && snaps.dnd.active {
        canvas.fill_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, theme.accent, 0.22);
        canvas.draw_caption_centered(
            snaps.dnd.reason.short_label(),
            124,
            16,
            156,
            20,
            theme.accent,
        );
    } else {
        canvas.fill_rounded_rect_f(132.0, 14.0, 140.0, 24.0, 12.0, theme.card_rgb(), 0.62);
        canvas.fill_circle(152.0, 26.0, 3.2, theme.accent);
        canvas.draw_caption_centered("SuperiorIsland", 158, 16, 102, 20, theme.muted);
    }

    let gap_hov = is_hovering(state.hover_pos, HEADER_GAP_BUTTON);
    let liquid_hdr = theme.effect == ShaderEffect::LiquidGlass && !theme.is_light();
    if liquid_hdr {
        canvas.fill_rounded_rect_f(
            HEADER_GAP_BUTTON.x as f32,
            HEADER_GAP_BUTTON.y as f32,
            HEADER_GAP_BUTTON.width as f32,
            HEADER_GAP_BUTTON.height as f32,
            10.0,
            0xFFFFFF,
            if gap_hov { 0.16 } else { 0.08 },
        );
        canvas.draw_rounded_rect_f(
            HEADER_GAP_BUTTON.x as f32,
            HEADER_GAP_BUTTON.y as f32,
            HEADER_GAP_BUTTON.width as f32,
            HEADER_GAP_BUTTON.height as f32,
            10.0,
            1.0,
            if gap_hov { theme.accent } else { 0xFFFFFF },
            if gap_hov { 0.65 } else { 0.18 },
        );
    } else {
        canvas.fill_rounded_rect_f(
            HEADER_GAP_BUTTON.x as f32,
            HEADER_GAP_BUTTON.y as f32,
            HEADER_GAP_BUTTON.width as f32,
            HEADER_GAP_BUTTON.height as f32,
            10.0,
            if gap_hov {
                Theme::mix_rgb(theme.card_rgb(), theme.text, 0.15)
            } else {
                theme.card_rgb()
            },
            if gap_hov { 0.92 } else { 0.78 },
        );
        canvas.draw_rounded_rect_f(
            HEADER_GAP_BUTTON.x as f32,
            HEADER_GAP_BUTTON.y as f32,
            HEADER_GAP_BUTTON.width as f32,
            HEADER_GAP_BUTTON.height as f32,
            10.0,
            1.0,
            if gap_hov {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if gap_hov { 0.60 } else { 0.35 },
        );
    }
    canvas.draw_line_alpha(324.0, 19.0, 340.0, 19.0, 1.5, theme.text, 0.88);
    canvas.fill_rounded_rect_f(325.0, 24.0, 14.0, 6.0, 3.0, theme.accent, 0.95);

    draw_icon_pill(
        canvas,
        VectorIcon::Resize,
        HEADER_SIZE_BUTTON,
        theme,
        settings.scale_percent != 100,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::Pin,
        PIN_BUTTON,
        theme,
        state.pinned,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::Hide,
        HIDE_BUTTON,
        theme,
        false,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::PowerExit,
        QUIT_BUTTON,
        theme,
        false,
        true,
        state.hover_pos,
    );

    draw_glass_card(canvas, 16.0, 44.0, 464.0, 34.0, 12.0, theme);
    let indicator_x =
        20.0 + (state.tab_pill_slot / 100.0).clamp(0.0, (TAB_COUNT - 1) as f32) * 51.0;
    canvas.fill_rounded_gradient_v(GradientRoundedSpec {
        x: indicator_x,
        y: 46.0,
        width: 48.0,
        height: 30.0,
        radius: 10.0,
        top_rgb: Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16),
        top_alpha: 0.96,
        bottom_rgb: theme.accent,
        bottom_alpha: 0.94,
    });

    for (idx, (icon, tab)) in [
        (VectorIcon::TabMedia, TAB_MEDIA),
        (VectorIcon::TabVolume, TAB_VOLUME),
        (VectorIcon::TabClip, TAB_CLIPBOARD),
        (VectorIcon::TabTimer, TAB_TIMER),
        (VectorIcon::TabSystem, TAB_SYSTEM),
        (VectorIcon::TabPlan, TAB_PLAN),
        (VectorIcon::TabShelf, TAB_SHELF),
        (VectorIcon::TabTools, TAB_TOOLS),
        (VectorIcon::TabStyle, TAB_SETTINGS),
    ]
    .into_iter()
    .enumerate()
    {
        let rect = ButtonRect::new(20 + idx as i32 * 51, 46, 48, 30);
        let is_active = state.active_tab == tab;
        if !is_active && is_hovering(state.hover_pos, rect) {
            canvas.fill_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                10.0,
                theme.text,
                0.09,
            );
        }
        let fg = if is_active {
            Theme::contrast_fg(theme.accent)
        } else {
            theme.text
        };
        canvas.draw_icon(icon, rect.x as f32 + 24.0, 61.0, 18.5, fg, 1.0);
    }

    canvas.draw_line_alpha(
        18.0,
        82.5,
        (width_dip - 18) as f32,
        82.5,
        1.0,
        theme.border_rgb(),
        0.35,
    );

    canvas.push_clip_translate(
        0.0,
        84.0,
        width_dip as f32,
        (height_dip - 84).max(1) as f32,
        state.tab_slide_px,
    );

    if state.lookup_open {
        paint_lookup_overlay(canvas, state, theme);
    } else {
        match state.active_tab {
            TAB_MEDIA => paint_media_tab(canvas, state, strings, theme),
            TAB_VOLUME => paint_volume_tab(canvas, state, strings, theme),
            TAB_CLIPBOARD => paint_clipboard_tab(canvas, state, strings, theme),
            TAB_TIMER => paint_timer_tab(canvas, state, theme),
            TAB_SYSTEM => paint_system_tab(canvas, state, theme),
            TAB_PLAN => paint_plan_tab(canvas, state, theme),
            TAB_SHELF => paint_shelf_tab(canvas, state, strings, theme),
            TAB_TOOLS => paint_tools_tab(canvas, state, strings, theme),
            _ => paint_settings_tab(canvas, state, strings, theme),
        }
    }

    canvas.pop_clip_translate(state.tab_slide_px);
}

fn paint_lookup_overlay(canvas: &mut dyn Canvas2d, state: &PaintState<'_>, theme: Theme) {
    draw_glass_card(canvas, 20.0, 92.0, 456.0, 194.0, 12.0, theme);
    canvas.fill_rounded_rect_f(30.0, 102.0, 384.0, 32.0, 8.0, theme.background, 0.78);
    canvas.draw_rounded_rect_f(30.0, 102.0, 384.0, 32.0, 8.0, 1.0, theme.accent, 0.68);
    let q_disp = if state.lookup_query.is_empty() {
        "Type word, =math, 10 km to mi, @city, >app ...|".to_owned()
    } else {
        format!("{}|", state.lookup_query)
    };
    canvas.draw_text(
        &truncate_text(&q_disp, 52),
        40,
        109,
        366,
        if state.lookup_query.is_empty() {
            theme.muted
        } else {
            theme.text
        },
        false,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::Close,
        ButtonRect::new(422, 102, 42, 32),
        theme,
        false,
        false,
        state.hover_pos,
    );

    let res = state.lookup_result;
    match res.status {
        LookupStatus::Idle => {
            canvas.draw_text("Quick Command & Lookup", 32, 150, 430, theme.accent, true);
            canvas.draw_caption(
                "=expr Calculator  ·  10 km to mi Units  ·  @city Weather  ·  >app Launch",
                32,
                176,
                430,
                theme.muted,
            );
            canvas.draw_caption(
                "Press Enter on any word/topic for online Dictionary & Wikipedia",
                32,
                198,
                430,
                theme.muted,
            );
        }
        LookupStatus::Loading => {
            canvas.draw_text("Looking up...", 32, 154, 430, theme.accent, true);
        }
        LookupStatus::NotFound | LookupStatus::Found => {
            let col = if res.status == LookupStatus::Found {
                theme.accent
            } else {
                theme.warning
            };
            let hdr = if res.subtitle.is_empty() {
                res.title.clone()
            } else {
                format!("{}  ·  {}", res.title, res.subtitle)
            };
            canvas.draw_text(&truncate_text(&hdr, 46), 32, 146, 366, col, true);
            draw_icon_pill(
                canvas,
                VectorIcon::Copy,
                ButtonRect::new(422, 144, 42, 26),
                theme,
                false,
                false,
                state.hover_pos,
            );
            canvas.draw_text(
                &truncate_text(&res.definition, 128),
                32,
                176,
                430,
                theme.text,
                false,
            );
            canvas.draw_caption(
                &format!("Source: {}  ·  Esc to close", res.source),
                32,
                258,
                430,
                theme.muted,
            );
        }
    }
}

fn paint_spectrum(
    canvas: &mut dyn Canvas2d,
    style: SpectrumStyle,
    snap: &SpectrumSnapshot,
    rect: ButtonRect,
    theme: Theme,
) {
    if style == SpectrumStyle::Off {
        return;
    }
    match style {
        SpectrumStyle::Bars | SpectrumStyle::Led => {
            let count = SPECTRUM_BANDS as i32;
            let gap = 3;
            let bar_w = ((rect.width - gap * (count - 1)) / count).max(4);
            for (idx, level) in snap.bands.iter().enumerate() {
                let x = rect.x + idx as i32 * (bar_w + gap);
                let fill_h = ((rect.height as f32) * level.clamp(0.08, 1.0)).round() as i32;
                let y = rect.y + (rect.height - fill_h);
                let color = if style == SpectrumStyle::Led && *level > 0.72 {
                    theme.warning
                } else if *level > 0.12 {
                    theme.accent
                } else {
                    theme.background
                };
                if *level > 0.12 {
                    canvas.fill_rounded_rect(x, y, bar_w, fill_h, 2.0, color);
                } else {
                    canvas.fill_rounded_rect_f(
                        x as f32,
                        rect.y as f32 + rect.height as f32 - 4.0,
                        bar_w as f32,
                        3.0,
                        1.5,
                        theme.text,
                        0.15,
                    );
                }
            }
        }
        SpectrumStyle::Orb => {
            let cx = rect.x as f32 + rect.width as f32 * 0.5;
            let cy = rect.y as f32 + rect.height as f32 * 0.5;
            let r = (rect.height as f32 * 0.28) + snap.peak * (rect.height as f32 * 0.24);
            canvas.draw_circle(cx, cy, r + 4.0, 1.5, theme.background);
            canvas.fill_circle(cx, cy, r, theme.accent);
        }
        SpectrumStyle::Off => {}
    }
}

fn paint_media_tab(
    canvas: &mut dyn Canvas2d,
    state: &PaintState<'_>,
    strings: &i18n::Strings,
    theme: Theme,
) {
    let settings = state.settings;
    let snaps = state.snapshots;
    let live_pos = interpolated_position_ms(&snaps.media, state.now_ticks);

    if state.media_lyrics_view {
        draw_button(
            canvas,
            "< PLAYER",
            MEDIA_LYR_BACK_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.lyrics_enabled {
                "LYRICS: ON"
            } else {
                "LYRICS: OFF"
            },
            MEDIA_LYR_ENABLE_BUTTON,
            theme,
            settings.lyrics_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "-250ms",
            MEDIA_LYR_OFFSET_DOWN_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_glass_card(canvas, 282.0, 92.0, 76.0, 26.0, 7.0, theme);
        canvas.draw_caption_centered(
            &format!("{:+}ms", settings.lyrics_offset_ms),
            282,
            92,
            76,
            26,
            theme.text,
        );
        draw_button(
            canvas,
            "+250ms",
            MEDIA_LYR_OFFSET_UP_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_icon_pill(
            canvas,
            VectorIcon::Refresh,
            MEDIA_LYR_REFRESH_BUTTON,
            theme,
            false,
            false,
            state.hover_pos,
        );

        draw_glass_card(canvas, 20.0, 124.0, 456.0, 128.0, 11.0, theme);
        let track_hdr = if snaps.media.title.is_empty() {
            "No active track".to_owned()
        } else if snaps.media.artist.is_empty() {
            snaps.media.title.clone()
        } else {
            format!("{} — {}", snaps.media.title, snaps.media.artist)
        };
        canvas.draw_caption(&truncate_text(&track_hdr, 44), 30, 129, 320, theme.muted);
        let sync_badge = match snaps.lyrics.status {
            LyricsStatus::Ready if snaps.lyrics.is_synced => "SYNCED",
            LyricsStatus::Ready if snaps.lyrics.instrumental => "INSTRUMENTAL",
            LyricsStatus::Ready => "PLAIN",
            LyricsStatus::Loading => "LOADING",
            LyricsStatus::Disabled => "OFF",
            LyricsStatus::Unavailable => "UNAVAILABLE",
        };
        canvas.draw_caption_centered(sync_badge, 376, 128, 92, 16, theme.accent);

        match snaps.lyrics.status {
            LyricsStatus::Disabled => {
                canvas.draw_centered_text(
                    "Lyrics lookup (lrclib.net) is off by default.",
                    30,
                    162,
                    436,
                    22,
                    theme.text,
                );
                canvas.draw_caption_centered(
                    "Toggle LYRICS: ON above or in Style > Options.",
                    30,
                    190,
                    436,
                    18,
                    theme.muted,
                );
            }
            LyricsStatus::Loading => {
                canvas.draw_centered_text(
                    "Fetching lyrics from lrclib.net...",
                    30,
                    174,
                    436,
                    24,
                    theme.muted,
                );
            }
            LyricsStatus::Unavailable => {
                canvas.draw_centered_text(
                    &truncate_text(&snaps.lyrics.status_note, 52),
                    30,
                    174,
                    436,
                    24,
                    theme.muted,
                );
            }
            LyricsStatus::Ready if snaps.lyrics.instrumental => {
                canvas.draw_centered_text("Instrumental track", 30, 174, 436, 24, theme.accent);
            }
            LyricsStatus::Ready if snaps.lyrics.is_synced => {
                let (cur_opt, cur_line, next_line) = lyrics::active_and_next_lines(
                    &snaps.lyrics,
                    live_pos,
                    settings.lyrics_offset_ms,
                );
                if let Some(prev_idx) = cur_opt.and_then(|i| i.checked_sub(1))
                    && let Some(prev) = snaps.lyrics.lines.get(prev_idx)
                {
                    canvas.draw_caption_centered(
                        &truncate_text(&prev.text, 56),
                        28,
                        148,
                        440,
                        18,
                        theme.muted,
                    );
                }
                if let Some(cur) = cur_line {
                    canvas.fill_rounded_rect_f(28.0, 171.0, 440.0, 28.0, 8.0, theme.accent, 0.22);
                    canvas.draw_centered_text(
                        &truncate_text(&cur.text, 48),
                        34,
                        173,
                        428,
                        24,
                        theme.text,
                    );
                }
                if let Some(next) = next_line {
                    canvas.draw_caption_centered(
                        &truncate_text(&next.text, 56),
                        28,
                        204,
                        440,
                        18,
                        theme.muted,
                    );
                }
                if let Some(n2) = cur_opt.and_then(|i| snaps.lyrics.lines.get(i + 2)) {
                    canvas.draw_caption_centered(
                        &truncate_text(&n2.text, 56),
                        28,
                        226,
                        440,
                        18,
                        theme.muted,
                    );
                }
            }
            LyricsStatus::Ready => {
                let max_scroll = snaps.lyrics.lines.len().saturating_sub(4);
                let start = state.lyrics_plain_scroll.min(max_scroll);
                for (row, line) in snaps.lyrics.lines.iter().skip(start).take(4).enumerate() {
                    let y = 152 + row as i32 * 23;
                    canvas.draw_text(
                        &truncate_text(&line.text, 50),
                        30,
                        y,
                        404,
                        if row == 0 { theme.text } else { theme.muted },
                        row == 0,
                    );
                }
                draw_icon_pill(
                    canvas,
                    VectorIcon::ChevronLeft,
                    MEDIA_LYR_SCROLL_UP_BUTTON,
                    theme,
                    false,
                    false,
                    state.hover_pos,
                );
                draw_icon_pill(
                    canvas,
                    VectorIcon::ChevronRight,
                    MEDIA_LYR_SCROLL_DOWN_BUTTON,
                    theme,
                    false,
                    false,
                    state.hover_pos,
                );
            }
        }

        draw_icon_pill(
            canvas,
            VectorIcon::Prev,
            ButtonRect::new(20, 258, 144, 28),
            theme,
            false,
            false,
            state.hover_pos,
        );
        let play_icon = match snaps.media.playback {
            PlaybackState::Playing => VectorIcon::Pause,
            _ => VectorIcon::Play,
        };
        draw_icon_pill(
            canvas,
            play_icon,
            ButtonRect::new(176, 258, 144, 28),
            theme,
            true,
            false,
            state.hover_pos,
        );
        draw_icon_pill(
            canvas,
            VectorIcon::Next,
            ButtonRect::new(332, 258, 144, 28),
            theme,
            false,
            false,
            state.hover_pos,
        );
        return;
    }

    canvas.fill_radial_glow(53.0, 125.0, 56.0, 48.0, theme.accent, 0.22);
    if let Some(art) = snaps.media.art.as_ref() {
        canvas.draw_bgra_thumbnail(ThumbnailSpec {
            x: 20,
            y: 92,
            width: 66,
            height: 66,
            img_w: art.width,
            img_h: art.height,
            bgra_top_down: &art.bgra,
        });
        canvas.draw_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 10.0, 1.0, theme.border_rgb(), 0.55);
    } else {
        canvas.fill_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 12.0, theme.card_rgb(), 0.92);
        canvas.draw_rounded_rect_f(20.0, 92.0, 66.0, 66.0, 12.0, 1.0, theme.border_rgb(), 0.4);
        canvas.fill_circle_alpha(53.0, 125.0, 18.0, theme.accent, 0.16);
        canvas.draw_icon(VectorIcon::TabMedia, 53.0, 125.0, 22.0, theme.accent, 1.0);
    }

    draw_button(
        canvas,
        "AUTO",
        MEDIA_AUTO_BUTTON,
        theme,
        snaps.media.sources.len() <= 1,
        state.hover_pos,
    );
    for (idx, src) in snaps.media.sources.iter().take(2).enumerate() {
        let bx = 158 + idx as i32 * 92;
        draw_button(
            canvas,
            &truncate_text(&src.label, 9),
            ButtonRect::new(bx, 92, 86, 26),
            theme,
            src.aumid == snaps.media.source_id && snaps.media.sources.len() > 1,
            state.hover_pos,
        );
    }
    draw_button(
        canvas,
        "LYRICS",
        MEDIA_LYRICS_BUTTON,
        theme,
        settings.lyrics_enabled && snaps.lyrics.status == LyricsStatus::Ready,
        state.hover_pos,
    );

    let playback = match snaps.media.playback {
        PlaybackState::Playing => "Playing",
        PlaybackState::Paused => "Paused",
        PlaybackState::Stopped => "Stopped",
        PlaybackState::Unknown => strings.now_playing,
    };
    let subtitle = if snaps.media.artist.is_empty() {
        playback.to_owned()
    } else {
        format!("{playback} · {}", snaps.media.artist)
    };
    canvas.draw_text(
        &media_title(&snaps.media, strings),
        96,
        122,
        380,
        theme.text,
        true,
    );
    canvas.draw_text(
        &truncate_text(&subtitle, 46),
        96,
        140,
        380,
        theme.muted,
        false,
    );

    let frac = timeline_fraction(live_pos, snaps.media.duration_ms);
    canvas.fill_rounded_rect_f(20.0, 166.0, 456.0, 5.0, 2.5, theme.card_rgb(), 0.95);
    let fill_w = 456.0 * frac;
    if fill_w > 0.5 {
        canvas.fill_rounded_rect_f(20.0, 166.0, fill_w.max(5.0), 5.0, 2.5, theme.accent, 1.0);
    }
    if snaps.media.duration_ms > 0 {
        let kx = 20.0 + fill_w;
        canvas.fill_circle_alpha(kx, 168.5, 8.5, theme.accent, 0.28);
        canvas.fill_circle(kx, 168.5, 4.5, theme.text);
    }

    canvas.draw_caption(&format_duration_ms(live_pos), 20, 177, 56, theme.muted);
    canvas.draw_caption(
        &format_duration_ms(snaps.media.duration_ms),
        426,
        177,
        52,
        theme.muted,
    );
    paint_spectrum(
        canvas,
        settings.spectrum_style,
        &snaps.spectrum,
        ButtonRect::new(84, 177, 328, 20),
        theme,
    );

    let prev_rect = ButtonRect::new(20, 206, 142, 42);
    let play_rect = ButtonRect::new(177, 206, 142, 42);
    let next_rect = ButtonRect::new(334, 206, 142, 42);
    draw_button(canvas, "", prev_rect, theme, false, state.hover_pos);
    canvas.draw_icon(VectorIcon::Prev, 91.0, 227.0, 19.0, theme.text, 1.0);
    draw_button(canvas, "", play_rect, theme, true, state.hover_pos);
    let play_fg = Theme::contrast_fg(theme.accent);
    let play_icon = match snaps.media.playback {
        PlaybackState::Playing => VectorIcon::Pause,
        _ => VectorIcon::Play,
    };
    canvas.draw_icon(play_icon, 248.0, 227.0, 21.0, play_fg, 1.0);
    draw_button(canvas, "", next_rect, theme, false, state.hover_pos);
    canvas.draw_icon(VectorIcon::Next, 405.0, 227.0, 19.0, theme.text, 1.0);

    if !settings.onboarding_completed {
        canvas.draw_text(strings.onboarding_msg, 20, 266, 380, theme.muted, false);
        draw_button(
            canvas,
            strings.got_it,
            ONBOARDING_GOT_IT_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
    } else if settings.lyrics_enabled && snaps.lyrics.status == LyricsStatus::Ready {
        let (_, cur_line, _) =
            lyrics::active_and_next_lines(&snaps.lyrics, live_pos, settings.lyrics_offset_ms);
        if let Some(cur) = cur_line {
            canvas.draw_caption(
                &truncate_text(&format!("Lyrics: {}", cur.text), 60),
                20,
                268,
                456,
                theme.accent,
            );
            return;
        }
        let footer = if snaps.lyrics.instrumental {
            "Instrumental track · Tap LYRICS for details".to_owned()
        } else {
            "Lyrics ready · Tap LYRICS to view".to_owned()
        };
        canvas.draw_caption(&footer, 20, 268, 456, theme.muted);
    } else {
        let src_name = if snaps.media.source_label.is_empty() {
            "Auto"
        } else {
            &snaps.media.source_label
        };
        let footer = format!(
            "{}  ·  Spectrum: {}  ·  {}",
            src_name,
            settings.spectrum_style.label(),
            settings.theme.effect.label()
        );
        canvas.draw_caption(&footer, 20, 268, 456, theme.muted);
    }
}

fn paint_volume_tab(
    canvas: &mut dyn Canvas2d,
    state: &PaintState<'_>,
    strings: &i18n::Strings,
    theme: Theme,
) {
    let snaps = state.snapshots;
    draw_glass_card(canvas, 20.0, 90.0, 222.0, 68.0, 12.0, theme);
    let vol_lbl = match snaps.audio.availability {
        AudioAvailability::Ready => {
            let v = snaps
                .audio
                .volume_percent
                .map(|p| format!("{p}%"))
                .unwrap_or_else(|| "N/A".to_owned());
            let m = if snaps.audio.muted == Some(true) {
                "Muted"
            } else {
                "Live"
            };
            format!("Output {v} · {m}")
        }
        AudioAvailability::Unavailable => strings.output_unavailable.to_owned(),
    };
    canvas.draw_text(
        &truncate_text(&vol_lbl, 22),
        28,
        93,
        206,
        theme.accent,
        true,
    );
    canvas.fill_rounded_rect(28, 114, 206, 7, 3.5, theme.background);
    if let Some(pct) = snaps.audio.volume_percent {
        let fill = (206 * pct.min(100) as i32) / 100;
        if fill > 0 {
            canvas.fill_rounded_rect(28, 114, fill.max(6), 7, 3.5, theme.accent);
        }
        canvas.fill_circle(28.0 + fill as f32, 117.5, 4.5, theme.text);
    }
    draw_icon_pill(
        canvas,
        VectorIcon::VolDown,
        ButtonRect::new(28, 128, 62, 26),
        theme,
        false,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::VolMute,
        ButtonRect::new(97, 128, 68, 26),
        theme,
        snaps.audio.muted == Some(true),
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::VolUp,
        ButtonRect::new(172, 128, 62, 26),
        theme,
        false,
        false,
        state.hover_pos,
    );

    draw_glass_card(canvas, 254.0, 90.0, 222.0, 68.0, 12.0, theme);
    let bri_lbl = snaps
        .brightness
        .percent
        .map(|p| format!("Display {p}%"))
        .unwrap_or_else(|| "Display N/A".to_owned());
    canvas.draw_text(&bri_lbl, 262, 93, 206, theme.accent, true);
    canvas.fill_rounded_rect(262, 114, 206, 7, 3.5, theme.background);
    if let Some(bp) = snaps.brightness.percent {
        let fill = (206 * bp.min(100) as i32) / 100;
        if fill > 0 {
            canvas.fill_rounded_rect(262, 114, fill.max(6), 7, 3.5, theme.accent);
        }
        canvas.fill_circle(262.0 + fill as f32, 117.5, 4.5, theme.text);
    }
    draw_icon_pill(
        canvas,
        VectorIcon::BrightDown,
        ButtonRect::new(262, 128, 98, 26),
        theme,
        false,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::BrightUp,
        ButtonRect::new(370, 128, 98, 26),
        theme,
        false,
        false,
        state.hover_pos,
    );

    let quick_tiles = [
        (VectorIcon::Wifi, snaps.controls.wifi_on == Some(true)),
        (
            VectorIcon::Bluetooth,
            snaps.controls.bluetooth_on == Some(true),
        ),
        (
            if snaps.audio.mic_muted == Some(true) {
                VectorIcon::MicOff
            } else {
                VectorIcon::Mic
            },
            snaps.audio.mic_muted == Some(true),
        ),
        (VectorIcon::NightTint, snaps.controls.night_tint_on),
        (VectorIcon::ColorPicker, false),
        (VectorIcon::CameraShot, false),
        (VectorIcon::OcrScan, false),
        (VectorIcon::LockScreen, false),
    ];
    for (idx, (icon, active)) in quick_tiles.into_iter().enumerate() {
        draw_icon_pill(
            canvas,
            icon,
            ButtonRect::new(20 + idx as i32 * 58, 166, 50, 32),
            theme,
            active,
            false,
            state.hover_pos,
        );
    }

    if snaps.audio.sessions.is_empty() {
        draw_glass_card(canvas, 20.0, 206.0, 456.0, 74.0, 10.0, theme);
        canvas.draw_centered_text(
            "No active audio streams — play audio to mix per-app",
            28,
            224,
            440,
            36,
            theme.muted,
        );
    } else {
        for (idx, sess) in snaps.audio.sessions.iter().take(3).enumerate() {
            let ry = 206 + idx as i32 * 24;
            let muted_tag = if sess.muted { " [M]" } else { "" };
            canvas.fill_rounded_rect_f(20.0, ry as f32, 290.0, 21.0, 6.0, theme.card_rgb(), 0.45);
            canvas.draw_caption(
                &truncate_text(
                    &format!("{} {}%{muted_tag}", sess.label, sess.volume_percent),
                    34,
                ),
                28,
                ry + 2,
                274,
                if sess.muted { theme.muted } else { theme.text },
            );
            draw_icon_pill(
                canvas,
                VectorIcon::Minus,
                ButtonRect::new(316, ry, 46, 21),
                theme,
                false,
                false,
                state.hover_pos,
            );
            draw_icon_pill(
                canvas,
                VectorIcon::Plus,
                ButtonRect::new(368, ry, 46, 21),
                theme,
                false,
                false,
                state.hover_pos,
            );
            draw_icon_pill(
                canvas,
                VectorIcon::VolMute,
                ButtonRect::new(420, ry, 56, 21),
                theme,
                sess.muted,
                false,
                state.hover_pos,
            );
        }
    }
}

fn paint_clipboard_tab(
    canvas: &mut dyn Canvas2d,
    state: &PaintState<'_>,
    strings: &i18n::Strings,
    theme: Theme,
) {
    let snaps = state.snapshots;
    draw_button(
        canvas,
        if snaps.clipboard.enabled {
            "CAP: ON"
        } else {
            "CAP: OFF"
        },
        CLIP_CAPTURE_BUTTON,
        theme,
        snaps.clipboard.enabled,
        state.hover_pos,
    );
    draw_icon_label_pill(
        canvas,
        VectorIcon::ImageIcon,
        if snaps.clipboard.images_enabled {
            "IMG: ON"
        } else {
            "IMG: OFF"
        },
        CLIP_IMAGES_BUTTON,
        theme,
        snaps.clipboard.images_enabled,
        state.hover_pos,
    );
    canvas.fill_rounded_rect_f(
        CLIP_SEARCH_BOX.x as f32,
        CLIP_SEARCH_BOX.y as f32,
        CLIP_SEARCH_BOX.width as f32,
        CLIP_SEARCH_BOX.height as f32,
        7.0,
        theme.card_rgb(),
        0.92,
    );
    canvas.draw_rounded_rect_f(
        CLIP_SEARCH_BOX.x as f32,
        CLIP_SEARCH_BOX.y as f32,
        CLIP_SEARCH_BOX.width as f32,
        CLIP_SEARCH_BOX.height as f32,
        7.0,
        if state.clipboard_search_focused {
            1.4
        } else {
            1.0
        },
        if state.clipboard_search_focused {
            theme.accent
        } else {
            theme.border_rgb()
        },
        if state.clipboard_search_focused {
            0.95
        } else {
            0.45
        },
    );
    canvas.draw_icon(VectorIcon::Search, 293.0, 104.0, 11.0, theme.muted, 0.9);
    let search_txt = if state.clipboard_search_query.is_empty() {
        if state.clipboard_search_focused {
            "Type filter_".to_owned()
        } else {
            "Search clips".to_owned()
        }
    } else if state.clipboard_search_focused {
        format!("{}_", state.clipboard_search_query)
    } else {
        state.clipboard_search_query.to_owned()
    };
    canvas.draw_caption(
        &truncate_text(&search_txt, 16),
        304,
        96,
        106,
        if state.clipboard_search_query.is_empty() && !state.clipboard_search_focused {
            theme.muted
        } else {
            theme.text
        },
    );
    if !state.clipboard_search_query.is_empty() {
        draw_icon_pill(
            canvas,
            VectorIcon::Close,
            CLIP_SEARCH_CLEAR_BUTTON,
            theme,
            false,
            false,
            state.hover_pos,
        );
    }
    draw_icon_pill(
        canvas,
        VectorIcon::Trash,
        CLIP_CLEAR_BUTTON,
        theme,
        false,
        false,
        state.hover_pos,
    );

    for (kind, rect) in [
        (ClipboardFilterKind::All, CLIP_FILTER_ALL_BUTTON),
        (ClipboardFilterKind::Text, CLIP_FILTER_TEXT_BUTTON),
        (ClipboardFilterKind::Images, CLIP_FILTER_IMAGES_BUTTON),
        (ClipboardFilterKind::Pinned, CLIP_FILTER_PINNED_BUTTON),
    ] {
        draw_button(
            canvas,
            kind.label(),
            rect,
            theme,
            state.clipboard_filter == kind,
            state.hover_pos,
        );
    }

    let filtered_pinned = filter_clips(&snaps.clipboard.pinned, state.clipboard_search_query);
    let filtered_items = filter_clips(&snaps.clipboard.items, state.clipboard_search_query);
    let show_pin = matches!(
        state.clipboard_filter,
        ClipboardFilterKind::All | ClipboardFilterKind::Pinned
    ) && !filtered_pinned.is_empty();
    let show_text = matches!(
        state.clipboard_filter,
        ClipboardFilterKind::All | ClipboardFilterKind::Text
    );
    let show_img = matches!(
        state.clipboard_filter,
        ClipboardFilterKind::All | ClipboardFilterKind::Images
    );

    let count_summary = format!(
        "{} text · {} img · {} pin",
        filtered_items.len(),
        if show_img {
            snaps.clipboard.images.len()
        } else {
            0
        },
        filtered_pinned.len()
    );
    canvas.draw_caption(&count_summary, 294, 122, 182, theme.muted);

    if show_pin && let Some((_, pin)) = filtered_pinned.first() {
        canvas.fill_rounded_rect_f(20.0, 146.0, 414.0, 22.0, 7.0, theme.card_rgb(), 0.72);
        canvas.fill_rounded_rect_f(26.0, 150.0, 34.0, 14.0, 4.0, theme.accent, 0.22);
        canvas.draw_caption_centered("PIN", 26, 150, 34, 14, theme.accent);
        canvas.draw_caption(&truncate_text(pin, 44), 66, 149, 360, theme.text);
        draw_icon_pill(
            canvas,
            VectorIcon::Close,
            ButtonRect::new(440, 146, 36, 22),
            theme,
            false,
            false,
            state.hover_pos,
        );
    }

    let list_top = if show_pin { 174 } else { 146 };
    let visible_text = if show_text {
        &filtered_items[..]
    } else {
        &[][..]
    };
    let visible_img = if show_img {
        snaps.clipboard.images.first()
    } else {
        None
    };

    if !snaps.clipboard.enabled {
        canvas.draw_text(
            strings.clipboard_off_msg,
            20,
            list_top + 16,
            456,
            theme.muted,
            false,
        );
    } else if !show_pin && visible_text.is_empty() && visible_img.is_none() {
        let empty_msg = if !state.clipboard_search_query.trim().is_empty() {
            format!(
                "No items match \"{}\".",
                truncate_text(state.clipboard_search_query, 24)
            )
        } else if state.clipboard_filter == ClipboardFilterKind::Images {
            if snaps.clipboard.images_enabled {
                "No captured images yet.".to_owned()
            } else {
                "Image capture is off.".to_owned()
            }
        } else if state.clipboard_filter == ClipboardFilterKind::Pinned {
            "No pinned items yet.".to_owned()
        } else {
            strings.clipboard_empty.to_owned()
        };
        canvas.draw_text(&empty_msg, 20, list_top + 16, 456, theme.muted, false);
    } else {
        let text_limit = if visible_img.is_some() { 2 } else { 4 };
        for (vis_idx, (_, item)) in visible_text.iter().take(text_limit).enumerate() {
            let row_y = list_top + vis_idx as i32 * 24;
            canvas.fill_rounded_rect_f(
                20.0,
                row_y as f32,
                374.0,
                21.0,
                6.0,
                theme.card_rgb(),
                0.50,
            );
            canvas.fill_rounded_rect_f(
                26.0,
                row_y as f32 + 3.5,
                38.0,
                14.0,
                4.0,
                theme.accent,
                0.22,
            );
            canvas.draw_caption_centered("TEXT", 26, row_y + 3, 38, 15, theme.accent);
            canvas.draw_caption(&truncate_text(item, 42), 70, row_y + 2, 316, theme.text);
            draw_icon_pill(
                canvas,
                VectorIcon::PinSmall,
                ButtonRect::new(400, row_y, 36, 21),
                theme,
                false,
                false,
                state.hover_pos,
            );
            draw_icon_pill(
                canvas,
                VectorIcon::Trash,
                ButtonRect::new(440, row_y, 36, 21),
                theme,
                false,
                false,
                state.hover_pos,
            );
        }
        if let Some(image) = visible_img {
            let img_y = if visible_text.is_empty() {
                list_top
            } else {
                220
            };
            canvas.fill_rounded_rect_f(
                20.0,
                img_y as f32,
                412.0,
                44.0,
                8.0,
                theme.card_rgb(),
                0.50,
            );
            canvas.draw_bgra_thumbnail(ThumbnailSpec {
                x: 24,
                y: img_y + 4,
                width: 56,
                height: 36,
                img_w: image.thumb_w,
                img_h: image.thumb_h,
                bgra_top_down: &image.thumb_bgra,
            });
            canvas.fill_rounded_rect_f(
                88.0,
                (img_y + 12) as f32,
                48.0,
                16.0,
                4.0,
                theme.secondary,
                0.24,
            );
            canvas.draw_caption_centered("IMAGE", 88, img_y + 12, 48, 16, theme.secondary);
            canvas.draw_text(
                &format!("{}x{} · Click to copy image", image.width, image.height),
                142,
                img_y + 11,
                290,
                theme.text,
                false,
            );
            draw_icon_pill(
                canvas,
                VectorIcon::Trash,
                ButtonRect::new(440, img_y + 9, 36, 26),
                theme,
                false,
                false,
                state.hover_pos,
            );
        }
    }
    canvas.draw_caption(
        "Memory only · Excludes password managers",
        20,
        272,
        456,
        theme.muted,
    );
}

fn paint_timer_tab(canvas: &mut dyn Canvas2d, state: &PaintState<'_>, theme: Theme) {
    let countdown_selected = state.timer_mode == TIMER_MODE_COUNTDOWN;
    let stopwatch_selected = state.timer_mode == TIMER_MODE_STOPWATCH;
    let pomodoro_selected = state.timer_mode == TIMER_MODE_POMODORO;
    let water_selected = state.timer_mode == TIMER_MODE_WATER;
    draw_button(
        canvas,
        "TIMER",
        ButtonRect::new(20, 92, 108, 28),
        theme,
        countdown_selected,
        state.hover_pos,
    );
    draw_button(
        canvas,
        "WATCH",
        ButtonRect::new(136, 92, 108, 28),
        theme,
        stopwatch_selected,
        state.hover_pos,
    );
    draw_button(
        canvas,
        "FOCUS",
        ButtonRect::new(252, 92, 108, 28),
        theme,
        pomodoro_selected,
        state.hover_pos,
    );
    draw_button(
        canvas,
        if state.water_due { "WATER!" } else { "WATER" },
        ButtonRect::new(368, 92, 108, 28),
        theme,
        water_selected || state.water_due,
        state.hover_pos,
    );

    if countdown_selected {
        let timer_label = if state.countdown_finished {
            "00:00  ·  COMPLETE".to_owned()
        } else {
            format_timer(state.countdown_seconds)
        };
        canvas.draw_centered_text(&timer_label, 20, 128, 456, 30, theme.text);
        draw_button(
            canvas,
            "5 MIN",
            ButtonRect::new(20, 164, 144, 30),
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "10 MIN",
            ButtonRect::new(176, 164, 144, 30),
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "25 MIN",
            ButtonRect::new(332, 164, 144, 30),
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "- 1 MIN",
            ButtonRect::new(20, 204, 144, 42),
            theme,
            false,
            state.hover_pos,
        );
        let toggle_icon = if state.countdown_finished {
            VectorIcon::Reset
        } else if state.countdown_running {
            VectorIcon::Pause
        } else {
            VectorIcon::Play
        };
        draw_icon_pill(
            canvas,
            toggle_icon,
            ButtonRect::new(176, 204, 144, 42),
            theme,
            state.countdown_running,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "+ 1 MIN",
            ButtonRect::new(332, 204, 144, 42),
            theme,
            false,
            state.hover_pos,
        );
    } else if stopwatch_selected {
        canvas.draw_centered_text(
            &format_stopwatch(state.stopwatch_seconds),
            20,
            136,
            456,
            36,
            theme.text,
        );
        draw_icon_pill(
            canvas,
            VectorIcon::LapFlag,
            ButtonRect::new(20, 194, 144, 40),
            theme,
            false,
            false,
            state.hover_pos,
        );
        draw_icon_pill(
            canvas,
            VectorIcon::Reset,
            ButtonRect::new(176, 194, 144, 40),
            theme,
            false,
            false,
            state.hover_pos,
        );
        draw_icon_pill(
            canvas,
            if state.stopwatch_running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            ButtonRect::new(332, 194, 144, 40),
            theme,
            state.stopwatch_running,
            false,
            state.hover_pos,
        );
        let laps: Vec<String> = state
            .stopwatch_laps
            .iter()
            .enumerate()
            .map(|(i, s)| format!("L{}: {}", i + 1, format_stopwatch(*s)))
            .collect();
        let lap_line = if laps.is_empty() {
            "Tap Flag while running to record split laps.".to_owned()
        } else {
            laps.join("  ·  ")
        };
        canvas.draw_caption_centered(&truncate_text(&lap_line, 64), 20, 250, 456, 20, theme.muted);
    } else if pomodoro_selected {
        let title = match state.focus_phase {
            FocusPhase::Focus => format!("FOCUS  {} / 4", state.focus_completed_sessions % 4 + 1),
            FocusPhase::Break if state.focus_completed_sessions.is_multiple_of(4) => {
                "LONG BREAK".to_owned()
            }
            FocusPhase::Break => "SHORT BREAK".to_owned(),
        };
        canvas.draw_centered_text(&title, 20, 130, 456, 24, theme.accent);
        canvas.draw_centered_text(
            &format_timer(state.focus_remaining_seconds),
            20,
            156,
            456,
            32,
            theme.text,
        );
        draw_icon_pill(
            canvas,
            VectorIcon::Reset,
            ButtonRect::new(84, 198, 150, 40),
            theme,
            false,
            false,
            state.hover_pos,
        );
        draw_icon_pill(
            canvas,
            if state.focus_running {
                VectorIcon::Pause
            } else {
                VectorIcon::Play
            },
            ButtonRect::new(262, 198, 150, 40),
            theme,
            state.focus_running,
            false,
            state.hover_pos,
        );
    } else {
        let headline = if state.water_due {
            "TIME TO HYDRATE".to_owned()
        } else if !state.settings.water_reminder_enabled {
            format!(
                "OFF · {} MIN INTERVAL",
                state.settings.water_interval_minutes
            )
        } else {
            format_timer(state.water_seconds)
        };
        canvas.draw_centered_text(
            &headline,
            20,
            128,
            456,
            30,
            if state.water_due {
                theme.accent
            } else {
                theme.text
            },
        );
        draw_button(
            canvas,
            if state.settings.water_reminder_enabled {
                "REMINDER: ON"
            } else {
                "REMINDER: OFF"
            },
            WATER_TOGGLE_BUTTON,
            theme,
            state.settings.water_reminder_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            &format!("EVERY: {}M", state.settings.water_interval_minutes),
            WATER_INTERVAL_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "RESET",
            WATER_RESET_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if state.water_due {
                "DRANK WATER (DISMISS)"
            } else if state.water_running {
                "PAUSE REMINDER"
            } else {
                "START REMINDER"
            },
            WATER_PRIMARY_BUTTON,
            theme,
            state.water_due || state.water_running,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "POSTPONE +10M",
            WATER_SNOOZE_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        canvas.draw_caption(
            "Single-fire hydration reminder · Respects Focus & DND",
            20,
            258,
            456,
            theme.muted,
        );
    }
}

fn render_sparkline(
    canvas: &mut dyn Canvas2d,
    samples: &[u8],
    rect: ButtonRect,
    color: u32,
    bg: u32,
) {
    let (x, y, w, h) = (rect.x, rect.y, rect.width, rect.height);
    canvas.fill_rounded_rect_f(x as f32, y as f32, w as f32, h as f32, 8.0, bg, 0.55);
    let pad_x = 6.0;
    let pad_y = 6.0;
    let span_x = (w as f32 - pad_x * 2.0).max(6.0);
    let span_y = (h as f32 - pad_y * 2.0).max(6.0);
    let bottom = y as f32 + h as f32 - pad_y;
    for frac in [0.33_f32, 0.66_f32] {
        let gy = bottom - span_y * frac;
        canvas.draw_line_alpha(
            x as f32 + pad_x,
            gy,
            x as f32 + w as f32 - pad_x,
            gy,
            0.9,
            color,
            0.16,
        );
    }
    let pts_buf: Vec<u8> = match samples.len() {
        0 => vec![4, 4],
        1 => vec![samples[0], samples[0]],
        _ => samples.to_vec(),
    };
    let n = pts_buf.len();
    let denom = (n - 1) as f32;
    let cols = ((span_x / 3.0).round() as usize).clamp(8, 48);
    let col_w = (span_x / cols as f32).max(1.5);
    for c in 0..cols {
        let u = (c as f32 + 0.5) / cols as f32;
        let fidx = u * denom;
        let i0 = (fidx.floor() as usize).min(n - 1);
        let i1 = (i0 + 1).min(n - 1);
        let frac = fidx - i0 as f32;
        let v = pts_buf[i0] as f32 + (pts_buf[i1] as f32 - pts_buf[i0] as f32) * frac;
        let col_x = x as f32 + pad_x + u * span_x - col_w * 0.5;
        let top_y = bottom - span_y * (v.clamp(2.0, 100.0) / 100.0);
        let bar_h = (bottom - top_y).max(2.0);
        canvas.fill_rounded_rect_f(col_x, top_y, col_w * 0.86, bar_h, 1.0, color, 0.22);
    }
    for idx in 0..(n - 1) {
        let x1 = x as f32 + pad_x + span_x * (idx as f32 / denom);
        let y1 = bottom - span_y * (pts_buf[idx].clamp(2, 100) as f32 / 100.0);
        let x2 = x as f32 + pad_x + span_x * ((idx + 1) as f32 / denom);
        let y2 = bottom - span_y * (pts_buf[idx + 1].clamp(2, 100) as f32 / 100.0);
        canvas.draw_line_alpha(x1, y1, x2, y2, 2.0, color, 0.96);
    }
    let lx = x as f32 + pad_x + span_x;
    let ly = bottom - span_y * (pts_buf[n - 1].clamp(2, 100) as f32 / 100.0);
    canvas.fill_circle_alpha(lx, ly, 5.2, color, 0.32);
    canvas.fill_circle(lx, ly, 2.5, 0xFFFFFF);
}

fn paint_system_tab(canvas: &mut dyn Canvas2d, state: &PaintState<'_>, theme: Theme) {
    let snaps = state.snapshots;
    let cpu_pct = snaps
        .system
        .cpu_percent
        .map(|v| format!("CPU  {v}%"))
        .unwrap_or_else(|| "CPU  --".to_owned());
    let gpu_pct = snaps
        .system
        .gpu_percent
        .map(|v| format!("GPU  {v}%"))
        .unwrap_or_else(|| "GPU  --".to_owned());
    let net_txt = match (
        snaps.system.download_bytes_per_second,
        snaps.system.upload_bytes_per_second,
    ) {
        (Some(d), Some(u)) => format!("NET {}/{}", format_network_rate(d), format_network_rate(u)),
        _ => "NET  --".to_owned(),
    };

    draw_glass_card(canvas, 20.0, 90.0, 146.0, 86.0, 11.0, theme);
    canvas.draw_icon(VectorIcon::ModeCpu, 34.0, 103.0, 14.0, theme.accent, 1.0);
    canvas.draw_text(&cpu_pct, 46, 94, 114, theme.accent, true);
    render_sparkline(
        canvas,
        state.spark_cpu,
        ButtonRect::new(26, 115, 134, 55),
        theme.accent,
        theme.background,
    );

    draw_glass_card(canvas, 175.0, 90.0, 146.0, 86.0, 11.0, theme);
    canvas.draw_text(&gpu_pct, 185, 94, 126, theme.warning, true);
    render_sparkline(
        canvas,
        state.spark_gpu,
        ButtonRect::new(181, 115, 134, 55),
        theme.warning,
        theme.background,
    );

    draw_glass_card(canvas, 330.0, 90.0, 146.0, 86.0, 11.0, theme);
    canvas.draw_icon(
        VectorIcon::ModeNet,
        344.0,
        103.0,
        14.0,
        theme.secondary,
        1.0,
    );
    canvas.draw_text(
        &truncate_text(&net_txt, 17),
        356,
        94,
        114,
        theme.secondary,
        true,
    );
    render_sparkline(
        canvas,
        state.spark_net,
        ButtonRect::new(336, 115, 134, 55),
        theme.secondary,
        theme.background,
    );

    let ram_pct = snaps.system.memory_percent.unwrap_or(0).min(100);
    let ram_txt = snaps
        .system
        .memory_percent
        .map(|v| format!("RAM  {v}%"))
        .unwrap_or_else(|| "RAM  --".to_owned());
    draw_glass_card(canvas, 20.0, 184.0, 146.0, 92.0, 11.0, theme);
    canvas.draw_text(&ram_txt, 30, 194, 126, theme.text, true);
    canvas.draw_caption("Active Memory", 30, 214, 126, theme.muted);
    canvas.fill_rounded_rect(30, 242, 126, 12, 6.0, theme.background);
    let ram_w = ((126 * ram_pct as i32) / 100).max(if ram_pct > 0 { 8 } else { 0 });
    if ram_w > 0 {
        canvas.fill_rounded_rect(30, 242, ram_w, 12, 6.0, theme.accent);
        canvas.fill_circle(30.0 + ram_w as f32, 248.0, 4.5, 0xFFFFFF);
    }

    let disk_pct = snaps.system.disk_used_percent.unwrap_or(0).min(100);
    let disk_txt = snaps
        .system
        .disk_used_percent
        .map(|v| format!("DISK  {v}%"))
        .unwrap_or_else(|| "DISK  --".to_owned());
    draw_glass_card(canvas, 175.0, 184.0, 146.0, 92.0, 11.0, theme);
    canvas.draw_text(&disk_txt, 185, 194, 126, theme.text, true);
    canvas.draw_caption("System Storage", 185, 214, 126, theme.muted);
    canvas.fill_rounded_rect(185, 242, 126, 12, 6.0, theme.background);
    let disk_w = ((126 * disk_pct as i32) / 100).max(if disk_pct > 0 { 8 } else { 0 });
    if disk_w > 0 {
        canvas.fill_rounded_rect(185, 242, disk_w, 12, 6.0, theme.secondary);
        canvas.fill_circle(185.0 + disk_w as f32, 248.0, 4.5, 0xFFFFFF);
    }

    let (bat_pct, bat_txt, bat_sub, bat_col) = match snaps.system.battery {
        BatteryStatus::Percent(v) => {
            let col = if v <= 20 {
                theme.warning
            } else {
                theme.success
            };
            (v.min(100), format!("BAT  {v}%"), "Battery Level", col)
        }
        BatteryStatus::NoBattery => (100, "AC POWER".to_owned(), "External Supply", theme.success),
        BatteryStatus::Unavailable => (0, "BAT  --".to_owned(), "Unavailable", theme.muted),
    };
    draw_glass_card(canvas, 330.0, 184.0, 146.0, 74.0, 11.0, theme);
    canvas.draw_icon(VectorIcon::ModeBattery, 344.0, 203.0, 15.0, bat_col, 1.0);
    canvas.draw_text(&bat_txt, 358, 194, 110, theme.text, true);
    canvas.draw_caption(bat_sub, 340, 214, 126, theme.muted);
    canvas.fill_rounded_rect(340, 236, 126, 12, 6.0, theme.background);
    let bat_w = ((126 * bat_pct as i32) / 100).max(if bat_pct > 0 { 8 } else { 0 });
    if bat_w > 0 {
        canvas.fill_rounded_rect(340, 236, bat_w, 12, 6.0, bat_col);
        canvas.fill_circle(340.0 + bat_w as f32, 242.0, 4.5, 0xFFFFFF);
    }

    let footer = if state.settings.agents_enabled {
        if snaps.agents.entries.is_empty() {
            "Coding Agents: None detected (~/.claude, ~/.codex)".to_owned()
        } else {
            let summary: Vec<String> = snaps
                .agents
                .entries
                .iter()
                .map(|a| format!("{}: {:?} ({})", a.name, a.status, a.age_label))
                .collect();
            format!("Agents: {}", summary.join(" · "))
        }
    } else {
        let priv_txt = if snaps.privacy.camera_active || snaps.privacy.microphone_active {
            "Privacy: Mic/Cam Active"
        } else {
            "Privacy: Idle · Enable Agents in Style > Options"
        };
        priv_txt.to_owned()
    };
    canvas.draw_caption(
        &truncate_text(&footer, 62),
        20,
        266,
        456,
        if snaps.privacy.camera_active || snaps.privacy.microphone_active {
            theme.warning
        } else {
            theme.muted
        },
    );
}

fn paint_plan_tab(canvas: &mut dyn Canvas2d, state: &PaintState<'_>, theme: Theme) {
    let settings = state.settings;
    let snaps = state.snapshots;
    let now = calendar::current_local_datetime();
    let now_epoch = now_unix_epoch_seconds();
    let counts = task_counts(state.tasks_rows, now_epoch);

    draw_button(
        canvas,
        "CALENDAR",
        PLAN_CALENDAR_BUTTON,
        theme,
        state.plan_page == PLAN_PAGE_CALENDAR,
        state.hover_pos,
    );
    let tasks_tab_label = if counts.overdue > 0 {
        format!("TASKS ({} · {}!)", counts.open, counts.overdue)
    } else {
        format!("TASKS ({})", counts.open)
    };
    draw_button(
        canvas,
        &tasks_tab_label,
        PLAN_TASKS_BUTTON,
        theme,
        state.plan_page == PLAN_PAGE_TASKS,
        state.hover_pos,
    );
    draw_button(
        canvas,
        &format!("NOTES ({})", state.notes_store.notes.len()),
        PLAN_NOTES_BUTTON,
        theme,
        state.plan_page == PLAN_PAGE_NOTES,
        state.hover_pos,
    );

    if state.plan_page == PLAN_PAGE_CALENDAR {
        let total_months = now.year * 12 + (now.month as i32 - 1) + state.calendar_offset_months;
        let view_year = total_months.div_euclid(12);
        let view_month = (total_months.rem_euclid(12) + 1) as u8;
        let task_days =
            tasks::local_task_days_in_month(state.tasks_rows, view_year, view_month, now);
        let grid = calendar::month_grid(
            view_year,
            view_month,
            (now.year, now.month, now.day),
            settings.first_day_monday,
            &task_days,
        );

        canvas.fill_rounded_rect_f(16.0, 118.0, 216.0, 168.0, 12.0, theme.card_rgb(), 0.55);
        draw_icon_pill(
            canvas,
            VectorIcon::ChevronLeft,
            CAL_PREV_BUTTON,
            theme,
            false,
            false,
            state.hover_pos,
        );
        canvas.draw_centered_text(
            &format!("{} {}", calendar::month_short_name(view_month), view_year),
            52,
            122,
            142,
            20,
            theme.text,
        );
        draw_icon_pill(
            canvas,
            VectorIcon::ChevronRight,
            CAL_NEXT_BUTTON,
            theme,
            false,
            false,
            state.hover_pos,
        );

        for (col, label) in calendar::weekday_headers(settings.first_day_monday)
            .iter()
            .enumerate()
        {
            canvas.draw_caption_centered(label, 20 + col as i32 * 29, 145, 28, 15, theme.muted);
        }
        for (idx, cell) in grid.iter().enumerate() {
            let col = (idx % 7) as i32;
            let row = (idx / 7) as i32;
            let cx = 20 + col * 29;
            let cy = 162 + row * 20;
            if cell.is_today {
                canvas.fill_rounded_rect(cx, cy, 26, 18, 6.0, theme.accent);
            }
            let fg = if cell.is_today {
                Theme::contrast_fg(theme.accent)
            } else if cell.in_month {
                theme.text
            } else {
                theme.muted
            };
            canvas.draw_centered_text(&cell.day.to_string(), cx, cy, 26, 18, fg);
            if cell.has_task {
                canvas.fill_circle(
                    cx as f32 + 13.0,
                    cy as f32 + 16.5,
                    2.0,
                    if cell.is_today {
                        Theme::contrast_fg(theme.accent)
                    } else {
                        theme.accent
                    },
                );
            }
        }

        draw_glass_card(canvas, 240.0, 118.0, 236.0, 168.0, 12.0, theme);
        canvas.draw_icon(
            VectorIcon::ModeWeather,
            256.0,
            132.0,
            15.5,
            theme.accent,
            1.0,
        );
        canvas.draw_text("Time & Weather", 271, 122, 158, theme.accent, true);
        draw_button(
            canvas,
            if settings.weather_fahrenheit {
                "F"
            } else {
                "C"
            },
            PLAN_WEATHER_UNIT_BUTTON,
            theme,
            false,
            state.hover_pos,
        );

        let clock_str = calendar::format_clock(now, settings.clock_24h, false);
        let date_str = calendar::format_short_date(now);
        canvas.draw_text(
            &format!("{clock_str}  ·  {date_str}"),
            248,
            148,
            220,
            theme.text,
            true,
        );

        if !settings.weather_enabled {
            canvas.draw_caption(
                "Weather is off by default (opt-in).",
                248,
                168,
                220,
                theme.muted,
            );
            draw_button(
                canvas,
                "ENABLE WEATHER",
                PLAN_WEATHER_TOGGLE_BUTTON,
                theme,
                true,
                state.hover_pos,
            );
        } else {
            match snaps.weather.status {
                WeatherStatus::Ready => {
                    let temp = weather::format_temperature(
                        snaps.weather.temp_c,
                        settings.weather_fahrenheit,
                    );
                    let feels = weather::format_temperature(
                        snaps.weather.feels_like_c,
                        settings.weather_fahrenheit,
                    );
                    canvas.draw_text(
                        &format!("{temp}  ·  {}", snaps.weather.condition),
                        248,
                        172,
                        220,
                        theme.accent,
                        true,
                    );
                    canvas.draw_caption(
                        &format!(
                            "Feels {feels}  ·  Hum {}%  ·  {:.0} km/h",
                            snaps.weather.humidity_pct, snaps.weather.wind_kmh
                        ),
                        248,
                        196,
                        220,
                        theme.muted,
                    );
                }
                WeatherStatus::Loading => {
                    canvas.draw_text("Updating forecast...", 248, 178, 220, theme.muted, false)
                }
                WeatherStatus::NeedsCity => {
                    canvas.draw_text("Pick a city below", 248, 178, 220, theme.muted, false)
                }
                WeatherStatus::Unavailable | WeatherStatus::Disabled => {
                    canvas.draw_text("Weather unavailable", 248, 178, 220, theme.warning, false)
                }
            }
            let city_lbl = if settings.weather_city.trim().is_empty() {
                "SET CITY".to_owned()
            } else {
                truncate_text(&settings.weather_city, 16)
            };
            draw_button(
                canvas,
                &city_lbl,
                PLAN_WEATHER_CITY_BUTTON,
                theme,
                false,
                state.hover_pos,
            );
            draw_icon_pill(
                canvas,
                VectorIcon::Refresh,
                PLAN_WEATHER_REFRESH_BUTTON,
                theme,
                false,
                false,
                state.hover_pos,
            );
        }
        draw_button(
            canvas,
            &format!("{} OPEN · {} OVERDUE", counts.open, counts.overdue),
            PLAN_SUMMARY_TASKS_BUTTON,
            theme,
            counts.overdue > 0,
            state.hover_pos,
        );
        return;
    }

    if state.plan_page == PLAN_PAGE_TASKS {
        canvas.fill_rounded_rect_f(
            TASK_INPUT_BOX.x as f32,
            TASK_INPUT_BOX.y as f32,
            TASK_INPUT_BOX.width as f32,
            TASK_INPUT_BOX.height as f32,
            7.0,
            theme.card_rgb(),
            0.92,
        );
        canvas.draw_rounded_rect_f(
            TASK_INPUT_BOX.x as f32,
            TASK_INPUT_BOX.y as f32,
            TASK_INPUT_BOX.width as f32,
            TASK_INPUT_BOX.height as f32,
            7.0,
            if state.task_input_focused { 1.4 } else { 1.0 },
            if state.task_input_focused {
                theme.accent
            } else {
                theme.border_rgb()
            },
            if state.task_input_focused { 0.95 } else { 0.45 },
        );
        let input_disp = if state.task_input.is_empty() {
            if state.task_input_focused {
                "Type task title_".to_owned()
            } else {
                "+ Add task (click to type)".to_owned()
            }
        } else if state.task_input_focused {
            format!("{}_", state.task_input)
        } else {
            state.task_input.to_owned()
        };
        canvas.draw_caption(
            &truncate_text(&input_disp, 26),
            28,
            122,
            196,
            if state.task_input.is_empty() && !state.task_input_focused {
                theme.muted
            } else {
                theme.text
            },
        );
        let due_lbl = match state.task_due_preset {
            1 => "DUE: +15M",
            2 => "DUE: +1H",
            3 => "DUE: +1D",
            _ => "NO DUE",
        };
        draw_button(
            canvas,
            due_lbl,
            TASK_DUE_PRESET_BUTTON,
            theme,
            state.task_due_preset > 0,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if state.task_editing_line.is_some() {
                "SAVE"
            } else {
                "ADD"
            },
            TASK_ADD_SAVE_BUTTON,
            theme,
            !state.task_input.trim().is_empty(),
            state.hover_pos,
        );
        draw_button(
            canvas,
            "CLR DONE",
            TASK_CLEAR_DONE_BUTTON,
            theme,
            false,
            state.hover_pos,
        );

        let ordered = sorted_open_then_done_rows(state.tasks_rows);
        if ordered.is_empty() {
            canvas.draw_centered_text(
                "No tasks yet — click input above to add a task.",
                20,
                182,
                456,
                24,
                theme.muted,
            );
        } else {
            let max_s = ordered.len().saturating_sub(4);
            let start = state.tasks_scroll.min(max_s);
            for (idx, row) in ordered.iter().skip(start).take(4).enumerate() {
                let ry = 150 + idx as i32 * 28;
                draw_button(
                    canvas,
                    if row.completed { "x" } else { "" },
                    ButtonRect::new(20, ry, 24, 24),
                    theme,
                    row.completed,
                    state.hover_pos,
                );
                let row_editing = state.task_editing_line == Some(row.line_index);
                canvas.fill_rounded_rect_f(
                    48.0,
                    ry as f32,
                    290.0,
                    24.0,
                    6.0,
                    theme.card_rgb(),
                    if row_editing { 0.85 } else { 0.52 },
                );
                let due_badge = row
                    .due_epoch_seconds
                    .filter(|_| !row.completed)
                    .map(|e| format_due_compact(e, now_epoch));
                let title_fg = if row.completed {
                    theme.muted
                } else {
                    theme.text
                };
                canvas.draw_caption(
                    &truncate_text(&row.title, if due_badge.is_some() { 26 } else { 36 }),
                    56,
                    ry + 4,
                    210,
                    title_fg,
                );
                if let Some(badge) = due_badge {
                    let is_late = row.due_epoch_seconds.is_some_and(|e| e < now_epoch);
                    canvas.draw_caption_centered(
                        &badge,
                        270,
                        ry + 3,
                        64,
                        18,
                        if is_late { theme.warning } else { theme.accent },
                    );
                }
                draw_button(
                    canvas,
                    "+15M",
                    ButtonRect::new(342, ry, 44, 24),
                    theme,
                    false,
                    state.hover_pos,
                );
                draw_button(
                    canvas,
                    "EDIT",
                    ButtonRect::new(390, ry, 42, 24),
                    theme,
                    row_editing,
                    state.hover_pos,
                );
                draw_icon_pill(
                    canvas,
                    VectorIcon::Trash,
                    ButtonRect::new(436, ry, 40, 24),
                    theme,
                    false,
                    false,
                    state.hover_pos,
                );
            }
        }
        let footer = if !state.task_status_msg.is_empty() {
            state.task_status_msg.to_owned()
        } else {
            format!(
                "{} open · {} upcoming · {} overdue · tasks.txt",
                counts.open, counts.upcoming, counts.overdue
            )
        };
        canvas.draw_caption(&truncate_text(&footer, 56), 20, 268, 456, theme.muted);
        return;
    }

    // PLAN_PAGE_NOTES
    canvas.fill_rounded_rect_f(20.0, 118.0, 140.0, 140.0, 9.0, theme.card_rgb(), 0.55);
    for (idx, note) in state.notes_store.notes.iter().take(5).enumerate() {
        let ny = 122 + idx as i32 * 27;
        draw_button(
            canvas,
            &truncate_text(&note.title, 15),
            ButtonRect::new(24, ny, 132, 24),
            theme,
            idx == state.selected_note_idx,
            state.hover_pos,
        );
    }
    if state.notes_store.notes.is_empty() {
        canvas.draw_caption_centered("No notes", 24, 174, 132, 20, theme.muted);
    }
    draw_button(
        canvas,
        "+ NEW",
        NOTE_NEW_BUTTON,
        theme,
        true,
        state.hover_pos,
    );
    draw_button(
        canvas,
        "DEL",
        NOTE_DEL_BUTTON,
        theme,
        false,
        state.hover_pos,
    );

    canvas.fill_rounded_rect_f(
        NOTE_EDITOR_BOX.x as f32,
        NOTE_EDITOR_BOX.y as f32,
        NOTE_EDITOR_BOX.width as f32,
        NOTE_EDITOR_BOX.height as f32,
        9.0,
        theme.card_rgb(),
        0.72,
    );
    canvas.draw_rounded_rect_f(
        NOTE_EDITOR_BOX.x as f32,
        NOTE_EDITOR_BOX.y as f32,
        NOTE_EDITOR_BOX.width as f32,
        NOTE_EDITOR_BOX.height as f32,
        9.0,
        if state.note_editor_focused { 1.4 } else { 1.0 },
        if state.note_editor_focused {
            theme.accent
        } else {
            theme.border_rgb()
        },
        if state.note_editor_focused {
            0.95
        } else {
            0.45
        },
    );
    if let Some(note) = state.notes_store.notes.get(state.selected_note_idx) {
        canvas.draw_text(
            &truncate_text(&note.title, 30),
            178,
            124,
            288,
            theme.accent,
            true,
        );
        let mut cursor_y = 148;
        let display_body = if state.note_editor_focused {
            format!("{}_", note.body)
        } else {
            note.body.clone()
        };
        for line in display_body.lines().take(5) {
            canvas.draw_caption(&truncate_text(line, 40), 178, cursor_y, 288, theme.text);
            cursor_y += 20;
        }
        let used_chars = note.body.encode_utf16().count();
        let footer = if !state.note_status_msg.is_empty() {
            state.note_status_msg.to_owned()
        } else {
            format!("{used_chars}/4096 chars · notes.txt")
        };
        canvas.draw_caption(&truncate_text(&footer, 44), 168, 268, 308, theme.muted);
    } else {
        canvas.draw_centered_text(
            "Click box or + NEW to create a local note.",
            176,
            172,
            292,
            24,
            theme.muted,
        );
        canvas.draw_caption("Stored locally in notes.txt", 168, 268, 308, theme.muted);
    }
}

fn paint_shelf_tab(
    canvas: &mut dyn Canvas2d,
    state: &PaintState<'_>,
    strings: &i18n::Strings,
    theme: Theme,
) {
    let settings = state.settings;
    let snaps = state.snapshots;
    draw_icon_label_pill(
        canvas,
        VectorIcon::Plus,
        strings.add_file_label,
        SHELF_ADD_FILE_BUTTON,
        theme,
        false,
        state.hover_pos,
    );
    draw_icon_label_pill(
        canvas,
        VectorIcon::ModeCpu,
        "ADD APP",
        SHELF_ADD_APP_BUTTON,
        theme,
        state.shelf_app_picker_open,
        state.hover_pos,
    );
    draw_icon_label_pill(
        canvas,
        VectorIcon::Copy,
        "PASTE",
        SHELF_PASTE_BUTTON,
        theme,
        false,
        state.hover_pos,
    );
    draw_icon_pill(
        canvas,
        VectorIcon::Trash,
        SHELF_CLEAR_BUTTON,
        theme,
        false,
        false,
        state.hover_pos,
    );

    if state.shelf_app_picker_open {
        let offset = state.shelf_app_scroll.max(0) as usize;
        for (vis, app) in state.launch_targets.iter().skip(offset).take(6).enumerate() {
            let row_y = 128 + vis as i32 * 22;
            let hov = is_hovering(state.hover_pos, ButtonRect::new(20, row_y, 444, 20));
            canvas.fill_rounded_rect_f(
                20.0,
                row_y as f32,
                444.0,
                20.0,
                6.0,
                if hov {
                    Theme::mix_rgb(theme.card_rgb(), theme.accent, 0.22)
                } else {
                    theme.card_rgb()
                },
                if hov { 0.92 } else { 0.72 },
            );
            canvas.fill_rounded_rect_f(
                24.0,
                row_y as f32 + 2.0,
                16.0,
                16.0,
                4.0,
                theme.accent,
                0.16,
            );
            canvas.draw_icon(
                VectorIcon::ModeCpu,
                32.0,
                row_y as f32 + 10.0,
                10.0,
                theme.accent,
                0.90,
            );
            canvas.fill_rounded_rect_f(
                44.0,
                row_y as f32 + 3.0,
                32.0,
                14.0,
                4.0,
                theme.accent,
                0.24,
            );
            canvas.draw_caption_centered(app.kind_badge, 44, row_y + 3, 32, 14, theme.accent);
            canvas.draw_caption(
                &truncate_text(&app.title, 40),
                82,
                row_y + 2,
                360,
                theme.text,
            );
        }
        canvas.draw_caption(
            "Scroll to browse apps · Click any app to pin.",
            20,
            268,
            456,
            theme.muted,
        );
    } else if snaps.shelf_items.is_empty() {
        canvas.draw_text(strings.shelf_drop_hint, 20, 148, 456, theme.text, false);
        canvas.draw_text(
            "Supports documents, media, folders, and local apps.",
            20,
            174,
            456,
            theme.muted,
            false,
        );
    } else {
        for (index, item) in snaps.shelf_items.iter().take(MAX_SHELF_ITEMS).enumerate() {
            let row_y = 128 + index as i32 * 22;
            let hov = is_hovering(state.hover_pos, ButtonRect::new(20, row_y, 414, 20));
            canvas.fill_rounded_rect_f(
                20.0,
                row_y as f32,
                414.0,
                20.0,
                6.0,
                if hov {
                    Theme::mix_rgb(theme.card_rgb(), theme.accent, 0.22)
                } else {
                    theme.card_rgb()
                },
                if hov { 0.90 } else { 0.72 },
            );
            canvas.fill_rounded_rect_f(
                24.0,
                row_y as f32 + 2.0,
                16.0,
                16.0,
                4.0,
                theme.accent,
                0.16,
            );
            canvas.draw_icon(
                VectorIcon::Plus,
                32.0,
                row_y as f32 + 10.0,
                10.0,
                theme.accent,
                0.90,
            );
            canvas.fill_rounded_rect_f(
                44.0,
                row_y as f32 + 3.0,
                34.0,
                14.0,
                4.0,
                theme.accent,
                0.24,
            );
            canvas.draw_caption_centered(item.kind_badge(), 44, row_y + 3, 34, 14, theme.accent);
            canvas.draw_caption(
                &truncate_text(&item.label(), 40),
                84,
                row_y + 2,
                344,
                theme.text,
            );
            draw_icon_pill(
                canvas,
                VectorIcon::Close,
                ButtonRect::new(440, row_y, 36, 20),
                theme,
                false,
                false,
                state.hover_pos,
            );
        }
        let mode = if settings.shelf_persist {
            "Saved in shelf.json · Click to open."
        } else {
            "Memory-only shelf · Click item to launch."
        };
        canvas.draw_caption(mode, 20, 268, 456, theme.muted);
    }
}

fn paint_tools_tab(
    canvas: &mut dyn Canvas2d,
    state: &PaintState<'_>,
    strings: &i18n::Strings,
    theme: Theme,
) {
    for (icon, label, bx, idx) in [
        (VectorIcon::ColorPicker, strings.color_label, 20, TOOL_COLOR),
        (VectorIcon::CameraShot, "SHOT / OCR", 175, TOOL_SHOT_OCR),
        (VectorIcon::QrCode, strings.qr_label, 330, TOOL_QR),
    ] {
        draw_icon_label_pill(
            canvas,
            icon,
            label,
            ButtonRect::new(bx, 92, 146, 32),
            theme,
            state.tool_page == idx,
            state.hover_pos,
        );
    }

    match state.tool_page {
        TOOL_COLOR => {
            draw_button(
                canvas,
                "PICK SCREEN COLOR",
                ButtonRect::new(20, 132, 206, 30),
                theme,
                true,
                state.hover_pos,
            );
            draw_icon_label_pill(
                canvas,
                VectorIcon::Copy,
                "COPY HEX",
                ButtonRect::new(236, 132, 114, 30),
                theme,
                false,
                state.hover_pos,
            );
            draw_icon_label_pill(
                canvas,
                VectorIcon::Copy,
                "COPY RGB",
                ButtonRect::new(360, 132, 116, 30),
                theme,
                false,
                state.hover_pos,
            );
            if let Some(c) = state.color_pick_preview {
                let rgb = ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32);
                canvas.fill_rounded_rect(20, 174, 96, 96, 14.0, rgb);
                canvas.draw_text(&c.hex, 132, 176, 260, theme.accent, true);
                canvas.draw_text(&c.rgb_css, 132, 200, 330, theme.text, false);
                canvas.draw_text(&c.hsl_css, 132, 222, 330, theme.muted, false);
                canvas.draw_text(
                    &format!("WCAG: {}  ·  {}", c.contrast_white, c.contrast_black),
                    132,
                    246,
                    330,
                    theme.text,
                    false,
                );
            } else {
                canvas.fill_rounded_rect_f(20.0, 174.0, 456.0, 96.0, 12.0, theme.card_rgb(), 0.52);
                canvas.draw_icon(
                    VectorIcon::ColorPicker,
                    248.0,
                    206.0,
                    18.0,
                    theme.accent,
                    0.9,
                );
                canvas.draw_centered_text(
                    "Sample any screen pixel for #HEX & rgb.",
                    28,
                    224,
                    440,
                    24,
                    theme.muted,
                );
            }
        }
        TOOL_SHOT_OCR => {
            draw_button(
                canvas,
                "REGION SCREENSHOT",
                ButtonRect::new(20, 132, 222, 32),
                theme,
                true,
                state.hover_pos,
            );
            draw_button(
                canvas,
                "REGION OCR TEXT",
                ButtonRect::new(254, 132, 222, 32),
                theme,
                true,
                state.hover_pos,
            );
            canvas.draw_text("Capture & Offline OCR", 20, 175, 320, theme.accent, true);
            draw_icon_label_pill(
                canvas,
                VectorIcon::Copy,
                "COPY OCR",
                ButtonRect::new(362, 172, 114, 26),
                theme,
                false,
                state.hover_pos,
            );
            canvas.fill_rounded_rect_f(20.0, 204.0, 456.0, 80.0, 10.0, theme.card_rgb(), 0.62);
            let body = if !state.ocr_text.is_empty() {
                state.ocr_text
            } else if !state.shot_message.is_empty() {
                state.shot_message
            } else {
                "Screenshots save locally + Clipboard + File Shelf."
            };
            canvas.draw_text(&truncate_text(body, 108), 28, 214, 440, theme.text, false);
        }
        TOOL_QR => {
            let payload = if !state.qr_use_custom
                && let Some(clip) = state.snapshots.clipboard.items.first()
            {
                clip.as_str()
            } else {
                "https://github.com/Aaradhy-singh/SuperiorIsland"
            };
            draw_button(
                canvas,
                if state.qr_use_custom {
                    "SOURCE: REPO URL"
                } else {
                    "SOURCE: CLIPBOARD"
                },
                ButtonRect::new(20, 132, 216, 30),
                theme,
                true,
                state.hover_pos,
            );
            canvas.draw_text("Offline ISO 18004 QR", 20, 172, 280, theme.accent, true);
            canvas.draw_text(&truncate_text(payload, 72), 20, 194, 286, theme.text, false);
            canvas.draw_caption("Up to 134 bytes encoded locally", 20, 244, 280, theme.muted);
            if let Some(matrix) = qr::encode_qr(payload.as_bytes()) {
                let total_mods = (matrix.size + 4) as i32;
                let cell = (146 / total_mods).max(2);
                let box_px = total_mods * cell;
                canvas.fill_rect(326, 130, box_px, box_px, 0xFFFFFF);
                for my in 0..matrix.size {
                    for mx in 0..matrix.size {
                        if matrix.get(mx, my) {
                            canvas.fill_rect(
                                326 + (mx as i32 + 2) * cell,
                                130 + (my as i32 + 2) * cell,
                                cell,
                                cell,
                                0x000000,
                            );
                        }
                    }
                }
            } else {
                canvas.draw_text("Text > 134 B", 340, 180, 120, theme.warning, false);
            }
        }
        _ => {}
    }
}

fn paint_settings_tab(
    canvas: &mut dyn Canvas2d,
    state: &PaintState<'_>,
    strings: &i18n::Strings,
    theme: Theme,
) {
    let settings = state.settings;
    let page = state.style_page;
    draw_button(
        canvas,
        strings.colors,
        STYLE_COLORS_BUTTON,
        theme,
        page == STYLE_PAGE_COLORS,
        state.hover_pos,
    );
    draw_button(
        canvas,
        strings.options,
        STYLE_OPTIONS_BUTTON,
        theme,
        page == STYLE_PAGE_OPTIONS,
        state.hover_pos,
    );
    draw_button(
        canvas,
        strings.prefs,
        STYLE_PREFS_BUTTON,
        theme,
        page == STYLE_PAGE_PREFS,
        state.hover_pos,
    );
    draw_button(
        canvas,
        "SHELL",
        STYLE_SHELL_BUTTON,
        theme,
        page == STYLE_PAGE_SHELL,
        state.hover_pos,
    );

    if page == STYLE_PAGE_COLORS {
        let max_scroll = max_theme_scroll_px();
        let scroll_px = state.style_theme_scroll_px.clamp(0, max_scroll);
        canvas.push_clip_translate(
            18.0,
            THEME_VIEWPORT_TOP as f32 - 2.0,
            448.0,
            (THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP + 4) as f32,
            0.0,
        );
        for (index, name) in Theme::PRESET_NAMES.iter().enumerate() {
            let column = (index % THEME_GRID_COLS as usize) as i32;
            let row = (index / THEME_GRID_COLS as usize) as i32;
            let x = 20 + column * THEME_CARD_STRIDE_X;
            let y = THEME_VIEWPORT_TOP + row * THEME_CARD_STRIDE_Y - scroll_px;
            if y + THEME_CARD_H < THEME_VIEWPORT_TOP - 2 || y > THEME_VIEWPORT_BOTTOM + 2 {
                continue;
            }
            let rect = ButtonRect::new(x, y, THEME_CARD_W, THEME_CARD_H);
            let selected = settings.theme.preset_name() == Some(*name);
            let hovered = is_hovering(state.hover_pos, rect);
            let swatch = Theme::named(name).unwrap_or_default();
            let card_fill = if selected {
                Theme::mix_rgb(theme.card_rgb(), swatch.accent, 0.28)
            } else if hovered {
                Theme::mix_rgb(theme.card_rgb(), swatch.accent, 0.16)
            } else {
                theme.card_rgb()
            };
            canvas.fill_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                8.0,
                card_fill,
                0.92,
            );
            canvas.draw_rounded_rect_f(
                rect.x as f32,
                rect.y as f32,
                rect.width as f32,
                rect.height as f32,
                8.0,
                if selected { 1.5 } else { 1.0 },
                if selected || hovered {
                    theme.accent
                } else {
                    theme.border_rgb()
                },
                if selected {
                    0.95
                } else if hovered {
                    0.65
                } else {
                    0.38
                },
            );
            canvas.fill_circle_alpha(x as f32 + 15.0, y as f32 + 17.0, 6.2, swatch.surface, 0.96);
            canvas.fill_circle(x as f32 + 15.0, y as f32 + 17.0, 4.0, swatch.accent);
            canvas.fill_circle(x as f32 + 17.5, y as f32 + 14.0, 1.6, swatch.secondary);
            canvas.draw_caption(
                Theme::display_label(name),
                x + 26,
                y + 8,
                THEME_CARD_W - 30,
                theme.text,
            );
        }
        canvas.pop_clip_translate(0.0);

        if max_scroll > 0 {
            let track_h = (THEME_VIEWPORT_BOTTOM - THEME_VIEWPORT_TOP) as f32;
            canvas.fill_rounded_rect_f(
                470.0,
                THEME_VIEWPORT_TOP as f32,
                5.0,
                track_h,
                2.5,
                theme.card_rgb(),
                0.65,
            );
            let rows = (Theme::PRESET_NAMES.len() as f32 / THEME_GRID_COLS as f32).ceil();
            let total_h = (rows * THEME_CARD_STRIDE_Y as f32).max(track_h);
            let thumb_h = (track_h * (track_h / total_h)).max(24.0);
            let thumb_y = THEME_VIEWPORT_TOP as f32
                + ((scroll_px as f32 / max_scroll as f32) * (track_h - thumb_h));
            canvas.fill_rounded_rect_f(470.0, thumb_y, 5.0, thumb_h, 2.5, theme.accent, 0.85);
        }
        draw_button(
            canvas,
            &format!("ACCENT: {}", settings.accent_mode.label()),
            STYLE_ACCENT_MODE_BUTTON,
            theme,
            settings.accent_mode != AccentMode::Theme,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "CUSTOM",
            STYLE_CUSTOM_ACCENT_BUTTON,
            theme,
            settings.theme.preset_name().is_none(),
            state.hover_pos,
        );
        draw_button(
            canvas,
            &format!("MAT: {}", settings.backdrop_material.label()),
            STYLE_BACKDROP_BUTTON,
            theme,
            settings.backdrop_material != BackdropMaterial::None,
            state.hover_pos,
        );
        draw_button(
            canvas,
            &format!("ANIM: {}", settings.animation_style.label()),
            STYLE_ANIM_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
    } else if page == STYLE_PAGE_OPTIONS {
        draw_button(
            canvas,
            if settings.fullscreen_hidden {
                "FULLSCREEN HIDE: ON"
            } else {
                "FULLSCREEN HIDE: OFF"
            },
            STYLE_FULLSCREEN_BUTTON,
            theme,
            settings.fullscreen_hidden,
            state.hover_pos,
        );
        draw_button(
            canvas,
            &format!("SHAPE: {}", settings.shape.label()),
            STYLE_SHAPE_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if state.autostart_enabled {
                "STARTUP: ON"
            } else {
                "STARTUP: OFF"
            },
            STYLE_STARTUP_BUTTON,
            theme,
            state.autostart_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.timer_alerts_enabled {
                "TIMER SOUND: ON"
            } else {
                "TIMER SOUND: OFF"
            },
            STYLE_SOUND_BUTTON,
            theme,
            settings.timer_alerts_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            &format!("SPECTRUM: {}", settings.spectrum_style.label()),
            STYLE_SPECTRUM_BUTTON,
            theme,
            settings.spectrum_style != SpectrumStyle::Off,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.game_overlay_enabled {
                "TELEMETRY HUD: ON"
            } else {
                "TELEMETRY HUD: OFF"
            },
            STYLE_GAME_HUD_BUTTON,
            theme,
            settings.game_overlay_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.respect_dnd {
                "RESPECT DND: ON"
            } else {
                "RESPECT DND: OFF"
            },
            STYLE_DND_BUTTON,
            theme,
            settings.respect_dnd,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.weather_enabled {
                "WEATHER: ON"
            } else {
                "WEATHER: OFF"
            },
            STYLE_WEATHER_BUTTON,
            theme,
            settings.weather_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.lyrics_enabled {
                "LYRICS: ON"
            } else {
                "LYRICS: OFF"
            },
            STYLE_LYRICS_BUTTON,
            theme,
            settings.lyrics_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.water_reminder_enabled {
                "WATER: ON"
            } else {
                "WATER: OFF"
            },
            STYLE_WATER_BUTTON,
            theme,
            settings.water_reminder_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.agents_enabled {
                "AGENTS: ON"
            } else {
                "AGENTS: OFF"
            },
            STYLE_AGENTS_BUTTON,
            theme,
            settings.agents_enabled,
            state.hover_pos,
        );
    } else if page == STYLE_PAGE_PREFS {
        draw_button(
            canvas,
            if settings.reduced_motion {
                "REDUCED MOTION: ON"
            } else {
                "REDUCED MOTION: OFF"
            },
            PREFS_MOTION_BUTTON,
            theme,
            settings.reduced_motion,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.click_through_collapsed {
                "CLICK-THROUGH: ON"
            } else {
                "CLICK-THROUGH: OFF"
            },
            PREFS_CLICK_THROUGH_BUTTON,
            theme,
            settings.click_through_collapsed,
            state.hover_pos,
        );
        draw_button(
            canvas,
            settings.follow_mode.label(),
            PREFS_FOLLOW_BUTTON,
            theme,
            settings.follow_mode == MonitorFollowMode::MouseCursor,
            state.hover_pos,
        );
        draw_button(
            canvas,
            settings.language.label(),
            PREFS_LANG_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.shelf_persist {
                "SHELF SAVE: ON"
            } else {
                "SHELF SAVE: OFF"
            },
            PREFS_SHELF_PERSIST_BUTTON,
            theme,
            settings.shelf_persist,
            state.hover_pos,
        );
        draw_button(
            canvas,
            settings.animated_background.label(),
            PREFS_ANIMATED_BG_BUTTON,
            theme,
            settings.animated_background != AnimatedBackground::Off,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "SHIFT <",
            PREFS_OFFSET_LEFT_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "SHIFT >",
            PREFS_OFFSET_RIGHT_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.first_day_monday {
                "CAL: MON"
            } else {
                "CAL: SUN"
            },
            PREFS_WEEKDAY_BUTTON,
            theme,
            settings.first_day_monday,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.clock_24h {
                "CLK: 24H"
            } else {
                "CLK: 12H"
            },
            PREFS_CLOCK_24H_BUTTON,
            theme,
            settings.clock_24h,
            state.hover_pos,
        );
    } else {
        for (i, pct) in SCALE_PRESETS.iter().enumerate() {
            draw_button(
                canvas,
                &format!("{pct}%"),
                ButtonRect::new(20 + i as i32 * 78, 130, 74, 26),
                theme,
                settings.scale_percent == *pct,
                state.hover_pos,
            );
        }
        draw_button(
            canvas,
            &format!("TOP GAP: {}PX", settings.effective_top_gap_dip()),
            SHELL_TOP_GAP_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
        draw_button(
            canvas,
            settings.edge.label(),
            SHELL_EDGE_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.hover_open {
                "HOVER: ON"
            } else {
                "HOVER: OFF"
            },
            SHELL_HOVER_BUTTON,
            theme,
            settings.hover_open,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.slim_on_maximized {
                "SLIM MAX: ON"
            } else {
                "SLIM MAX: OFF"
            },
            SHELL_SLIM_MAX_BUTTON,
            theme,
            settings.slim_on_maximized,
            state.hover_pos,
        );
        draw_button(
            canvas,
            &format!("PILL: {}", effective_pill_mode(settings).label()),
            SHELL_PILL_MODE_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
        draw_button(
            canvas,
            if settings.focus_mode {
                "FOCUS: ON"
            } else {
                "FOCUS: OFF"
            },
            SHELL_FOCUS_BUTTON,
            theme,
            settings.focus_mode,
            state.hover_pos,
        );
        let notif_label = match state.snapshots.notifications.access {
            NotificationAccess::RequiresPackageIdentity => "NOTIF: MSIX ID",
            NotificationAccess::PermissionDenied => "NOTIF: DENIED",
            NotificationAccess::Unavailable => "NOTIF: N/A OS",
            NotificationAccess::Allowed | NotificationAccess::Disabled => {
                if settings.notifications_enabled {
                    "NOTIFS: ON"
                } else {
                    "NOTIFS: OFF"
                }
            }
        };
        draw_button(
            canvas,
            notif_label,
            SHELL_NOTIF_BUTTON,
            theme,
            settings.notifications_enabled,
            state.hover_pos,
        );
        draw_button(
            canvas,
            "HIDE PILL",
            SHELL_HIDE_NOW_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_icon_label_pill(
            canvas,
            VectorIcon::Startup,
            "RM STARTUP",
            SHELL_REMOVE_STARTUP_BUTTON,
            theme,
            false,
            state.hover_pos,
        );
        draw_icon_label_pill(
            canvas,
            VectorIcon::PowerExit,
            "QUIT APP",
            SHELL_QUIT_NOW_BUTTON,
            theme,
            true,
            state.hover_pos,
        );
    }
}

#[cfg(test)]
mod tests {
    use super::{PaintState, paint_layered};
    use crate::layout::{
        COLLAPSED_HEIGHT, COLLAPSED_WIDTH, EXPANDED_HEIGHT, EXPANDED_WIDTH, SHADOW_PAD,
        STYLE_PAGE_COLORS, STYLE_PAGE_OPTIONS, STYLE_PAGE_PREFS, STYLE_PAGE_SHELL, TAB_CLIPBOARD,
        TAB_MEDIA, TAB_PLAN, TAB_SETTINGS, TAB_SHELF, TAB_SYSTEM, TAB_TIMER, TAB_TOOLS, TAB_VOLUME,
        TIMER_MODE_COUNTDOWN, TIMER_MODE_POMODORO, TIMER_MODE_STOPWATCH, TOOL_COLOR, TOOL_QR,
        TOOL_SHOT_OCR,
    };
    use crate::models::{ClipboardFilterKind, ExpandedSnapshots, LookupSnapshot, MediaSnapshot};
    use crate::notes_store::NotesStore;
    use crate::settings::{CollapsedPillMode, Settings};
    use crate::surface::{
        Canvas2d, GradientRoundedSpec, RadialGlowSpec, RoundedBounds, ThumbnailSpec, VectorIcon,
    };
    use crate::tasks::parse_checklist_rows;
    use crate::timer::FocusPhase;

    #[derive(Default)]
    struct MockCanvas {
        origin: (f32, f32),
        texts: Vec<String>,
        icons: Vec<VectorIcon>,
        rounded_rects: usize,
        circles: usize,
        clip_depth: i32,
        layer_depth: i32,
    }

    impl Canvas2d for MockCanvas {
        fn origin(&self) -> (f32, f32) {
            self.origin
        }
        fn set_origin(&mut self, ox: f32, oy: f32) {
            self.origin = (ox, oy);
        }
        fn push_alpha_layer(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32) {
            self.layer_depth += 1;
        }
        fn pop_alpha_layer(&mut self) {
            self.layer_depth -= 1;
        }
        fn push_clip_scale_translate(
            &mut self,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
        ) {
            self.clip_depth += 1;
        }
        fn pop_clip_translate(&mut self, _: f32) {
            self.clip_depth -= 1;
        }
        fn fill_rect_alpha(&mut self, _: f32, _: f32, _: f32, _: f32, _: u32, _: f32) {}
        fn fill_rounded_rect_f(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: u32, _: f32) {
            self.rounded_rects += 1;
        }
        fn fill_rounded_gradient_v(&mut self, _: GradientRoundedSpec) {
            self.rounded_rects += 1;
        }
        fn fill_radial_glow(&mut self, _: f32, _: f32, _: f32, _: f32, _: u32, _: f32) {}
        fn fill_radial_glow_in_rounded(&mut self, _: RadialGlowSpec, _: RoundedBounds) {}
        fn draw_text(&mut self, text: &str, _: i32, _: i32, _: i32, _: u32, _: bool) {
            self.texts.push(text.to_owned());
        }
        fn draw_caption(&mut self, text: &str, _: i32, _: i32, _: i32, _: u32) {
            self.texts.push(text.to_owned());
        }
        fn draw_caption_centered(&mut self, text: &str, _: i32, _: i32, _: i32, _: i32, _: u32) {
            self.texts.push(text.to_owned());
        }
        fn draw_centered_text(&mut self, text: &str, _: i32, _: i32, _: i32, _: i32, _: u32) {
            self.texts.push(text.to_owned());
        }
        fn draw_bgra_thumbnail(&mut self, _: ThumbnailSpec<'_>) {}
        fn draw_rounded_rect_f(
            &mut self,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: f32,
            _: u32,
            _: f32,
        ) {
            self.rounded_rects += 1;
        }
        fn fill_circle_alpha(&mut self, _: f32, _: f32, _: f32, _: u32, _: f32) {
            self.circles += 1;
        }
        fn draw_line_alpha(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: u32, _: f32) {}
        fn draw_circle_alpha(&mut self, _: f32, _: f32, _: f32, _: f32, _: u32, _: f32) {
            self.circles += 1;
        }
        fn fill_triangle(&mut self, _: [(f32, f32); 3], _: u32, _: f32) {}
        fn draw_icon(&mut self, icon: VectorIcon, _: f32, _: f32, _: f32, _: u32, _: f32) {
            self.icons.push(icon);
        }
    }

    #[test]
    fn shared_painter_renders_all_collapsed_modes_and_expanded_tabs_cleanly() {
        let mut settings = Settings::default();
        let mut snaps = ExpandedSnapshots {
            media: MediaSnapshot::no_session(),
            ..ExpandedSnapshots::default()
        };
        snaps.system.cpu_percent = Some(22);
        snaps.system.gpu_percent = Some(14);
        snaps.system.memory_percent = Some(51);

        let empty_notes = NotesStore::default();
        for mode in [
            CollapsedPillMode::ClockMedia,
            CollapsedPillMode::Telemetry,
            CollapsedPillMode::NetSpeed,
            CollapsedPillMode::Weather,
            CollapsedPillMode::Battery,
        ] {
            settings.pill_mode = mode;
            let mut canvas = MockCanvas::default();
            let state = PaintState {
                settings: &settings,
                snapshots: &snaps,
                expanded: false,
                pinned: false,
                active_tab: TAB_MEDIA,
                style_page: STYLE_PAGE_COLORS,
                style_theme_scroll_px: 0,
                timer_mode: TIMER_MODE_COUNTDOWN,
                media_lyrics_view: false,
                lyrics_plain_scroll: 0,
                clipboard_filter: ClipboardFilterKind::All,
                clipboard_search_focused: false,
                clipboard_search_query: "",
                plan_page: crate::layout::PLAN_PAGE_CALENDAR,
                tasks_rows: &[],
                tasks_scroll: 0,
                task_input: "",
                task_input_focused: false,
                task_due_preset: 1,
                task_editing_line: None,
                task_status_msg: "",
                notes_store: &empty_notes,
                selected_note_idx: 0,
                note_editor_focused: false,
                note_status_msg: "",
                tool_page: TOOL_QR,
                calendar_offset_months: 0,
                shelf_app_picker_open: false,
                shelf_app_scroll: 0,
                qr_use_custom: false,
                slim_maximized: false,
                lookup_open: false,
                lookup_query: "",
                lookup_result: &LookupSnapshot::default(),
                hover_pos: None,
                tab_pill_slot: 0.0,
                tab_slide_px: 0.0,
                hover_glow_pct: 50.0,
                countdown_seconds: 300,
                countdown_running: false,
                countdown_finished: false,
                stopwatch_seconds: 12,
                stopwatch_running: false,
                stopwatch_laps: &[5],
                focus_phase: FocusPhase::Focus,
                focus_completed_sessions: 0,
                focus_remaining_seconds: 1500,
                focus_running: false,
                water_seconds: 3600,
                water_running: false,
                water_due: false,
                spark_cpu: &[10, 20, 30],
                spark_gpu: &[5, 15],
                spark_net: &[12, 40],
                launch_targets: &[],
                system_accent: None,
                autostart_enabled: false,
                color_pick_preview: None,
                ocr_text: "",
                shot_message: "",
                now_ticks: 0,
            };
            paint_layered(
                &mut canvas,
                COLLAPSED_WIDTH,
                COLLAPSED_HEIGHT,
                SHADOW_PAD,
                0.0,
                &state,
            );
            assert!(!canvas.texts.is_empty());
            assert_eq!(canvas.clip_depth, 0);
            assert_eq!(canvas.layer_depth, 0);
        }

        for tab in [
            TAB_MEDIA,
            TAB_VOLUME,
            TAB_CLIPBOARD,
            TAB_TIMER,
            TAB_SYSTEM,
            TAB_PLAN,
            TAB_SHELF,
            TAB_TOOLS,
            TAB_SETTINGS,
        ] {
            for (style_page, timer_mode, tool_page) in [
                (STYLE_PAGE_COLORS, TIMER_MODE_COUNTDOWN, TOOL_COLOR),
                (STYLE_PAGE_OPTIONS, TIMER_MODE_STOPWATCH, TOOL_SHOT_OCR),
                (STYLE_PAGE_PREFS, TIMER_MODE_POMODORO, TOOL_QR),
                (STYLE_PAGE_SHELL, crate::layout::TIMER_MODE_WATER, TOOL_QR),
            ] {
                let mut canvas = MockCanvas::default();
                let plan_page = match style_page {
                    STYLE_PAGE_OPTIONS => crate::layout::PLAN_PAGE_TASKS,
                    STYLE_PAGE_PREFS => crate::layout::PLAN_PAGE_NOTES,
                    _ => crate::layout::PLAN_PAGE_CALENDAR,
                };
                let state = PaintState {
                    settings: &settings,
                    snapshots: &snaps,
                    expanded: true,
                    pinned: false,
                    active_tab: tab,
                    style_page,
                    style_theme_scroll_px: 0,
                    timer_mode,
                    media_lyrics_view: style_page == STYLE_PAGE_OPTIONS,
                    lyrics_plain_scroll: 0,
                    clipboard_filter: ClipboardFilterKind::All,
                    clipboard_search_focused: false,
                    clipboard_search_query: "",
                    plan_page,
                    tasks_rows: &[],
                    tasks_scroll: 0,
                    task_input: "",
                    task_input_focused: false,
                    task_due_preset: 1,
                    task_editing_line: None,
                    task_status_msg: "",
                    notes_store: &empty_notes,
                    selected_note_idx: 0,
                    note_editor_focused: false,
                    note_status_msg: "",
                    tool_page,
                    calendar_offset_months: 0,
                    shelf_app_picker_open: false,
                    shelf_app_scroll: 0,
                    qr_use_custom: false,
                    slim_maximized: false,
                    lookup_open: false,
                    lookup_query: "",
                    lookup_result: &LookupSnapshot::default(),
                    hover_pos: Some((30, 60)),
                    tab_pill_slot: tab as f32 * 100.0,
                    tab_slide_px: 0.0,
                    hover_glow_pct: 0.0,
                    countdown_seconds: 300,
                    countdown_running: false,
                    countdown_finished: false,
                    stopwatch_seconds: 0,
                    stopwatch_running: false,
                    stopwatch_laps: &[],
                    focus_phase: FocusPhase::Focus,
                    focus_completed_sessions: 0,
                    focus_remaining_seconds: 1500,
                    focus_running: false,
                    water_seconds: 3600,
                    water_running: false,
                    water_due: style_page == STYLE_PAGE_SHELL,
                    spark_cpu: &[10, 22],
                    spark_gpu: &[14, 18],
                    spark_net: &[8, 12],
                    launch_targets: &[],
                    system_accent: None,
                    autostart_enabled: false,
                    color_pick_preview: None,
                    ocr_text: "",
                    shot_message: "",
                    now_ticks: 0,
                };
                paint_layered(
                    &mut canvas,
                    EXPANDED_WIDTH,
                    EXPANDED_HEIGHT,
                    SHADOW_PAD,
                    1.0,
                    &state,
                );
                assert!(!canvas.icons.is_empty());
                assert_eq!(canvas.clip_depth, 0);
                assert_eq!(canvas.layer_depth, 0);
            }
        }

        // Verify phone-style notification pill & NOTIF status button text.
        snaps.notifications = crate::models::NotificationSnapshot {
            enabled: true,
            access: crate::models::NotificationAccess::RequiresPackageIdentity,
            items: Vec::new(),
            active_banner: Some(crate::models::AppNotification {
                id: 9,
                app: "WhatsApp".into(),
                title: "Aaradhy".into(),
                body: "Call at 7pm".into(),
            }),
        };
        let sample_notes = NotesStore {
            notes: vec![crate::notes_store::NoteDocument {
                title: "Standup".to_owned(),
                body: "Review PRs".to_owned(),
            }],
            load_error: false,
        };
        let sample_tasks = parse_checklist_rows("- [ ] @2026-12-17T09:30Z | Ship preview\n");
        let notif_state = PaintState {
            settings: &settings,
            snapshots: &snaps,
            expanded: false,
            pinned: false,
            active_tab: TAB_SETTINGS,
            style_page: STYLE_PAGE_SHELL,
            style_theme_scroll_px: 0,
            timer_mode: TIMER_MODE_COUNTDOWN,
            media_lyrics_view: false,
            lyrics_plain_scroll: 0,
            clipboard_filter: ClipboardFilterKind::All,
            clipboard_search_focused: false,
            clipboard_search_query: "",
            plan_page: crate::layout::PLAN_PAGE_CALENDAR,
            tasks_rows: &sample_tasks,
            tasks_scroll: 0,
            task_input: "",
            task_input_focused: false,
            task_due_preset: 1,
            task_editing_line: None,
            task_status_msg: "",
            notes_store: &sample_notes,
            selected_note_idx: 0,
            note_editor_focused: false,
            note_status_msg: "",
            tool_page: TOOL_COLOR,
            calendar_offset_months: 0,
            shelf_app_picker_open: false,
            shelf_app_scroll: 0,
            qr_use_custom: false,
            slim_maximized: false,
            lookup_open: false,
            lookup_query: "",
            lookup_result: &LookupSnapshot::default(),
            hover_pos: None,
            tab_pill_slot: TAB_SETTINGS as f32 * 100.0,
            tab_slide_px: 0.0,
            hover_glow_pct: 0.0,
            countdown_seconds: 300,
            countdown_running: false,
            countdown_finished: false,
            stopwatch_seconds: 0,
            stopwatch_running: false,
            stopwatch_laps: &[],
            focus_phase: FocusPhase::Focus,
            focus_completed_sessions: 0,
            focus_remaining_seconds: 1500,
            focus_running: false,
            water_seconds: 3600,
            water_running: false,
            water_due: false,
            spark_cpu: &[10],
            spark_gpu: &[10],
            spark_net: &[10],
            launch_targets: &[],
            system_accent: None,
            autostart_enabled: false,
            color_pick_preview: None,
            ocr_text: "",
            shot_message: "",
            now_ticks: 0,
        };
        let mut collapsed_canvas = MockCanvas::default();
        paint_layered(
            &mut collapsed_canvas,
            crate::layout::NOTIFICATION_PILL_WIDTH,
            COLLAPSED_HEIGHT,
            SHADOW_PAD,
            0.0,
            &notif_state,
        );
        assert!(
            collapsed_canvas
                .texts
                .iter()
                .any(|t| t.contains("WhatsApp"))
        );
        assert!(
            collapsed_canvas
                .texts
                .iter()
                .any(|t| t.contains("Call at 7pm"))
        );
        assert!(collapsed_canvas.texts.iter().any(|t| t == "NEW"));
        assert!(collapsed_canvas.icons.contains(&VectorIcon::Bell));

        let mut shell_canvas = MockCanvas::default();
        let shell_state = PaintState {
            expanded: true,
            ..notif_state
        };
        paint_layered(
            &mut shell_canvas,
            EXPANDED_WIDTH,
            EXPANDED_HEIGHT,
            SHADOW_PAD,
            1.0,
            &shell_state,
        );
        assert!(shell_canvas.texts.iter().any(|t| t == "NOTIF: MSIX ID"));
    }
}
