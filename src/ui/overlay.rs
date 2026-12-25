use super::ExpandedSnapshots;
use super::clipboard::paint_clipboard_tab;
use super::collapsed::paint_collapsed_overlay;
use super::common::{
    draw_glass_card, draw_icon_pill, effective_theme, shape_radius_dip, smoothstep,
};
use super::lookup::paint_lookup_overlay;
use super::media::paint_media_tab;
use super::plan::paint_plan_tab;
use super::shelf::paint_shelf_tab;
use super::style::paint_settings_tab;
use super::system::paint_system_tab;
use super::timer::paint_timer_tab;
use super::tools::paint_tools_tab;
use super::volume::paint_volume_tab;
#[cfg(test)]
use crate::build_snapshots_now;
use crate::render::{ChromeSpec, DrawSurface, GradientRoundedSpec, VectorIcon};
use crate::settings::{BackdropMaterial, CollapsedPillMode, EdgePosition, OverlayShape, Settings};
use crate::{
    ACTIVE_TAB, ButtonRect, CAL_NEXT_BUTTON, CAL_PREV_BUTTON, CLIP_CLEAR_BUTTON, EXPANDED_HEIGHT,
    EXPANDED_WIDTH, HEADER_GAP_BUTTON, HEADER_PILL_MODE_BUTTON, HEADER_SIZE_BUTTON,
    HEADER_THEME_BUTTON, HIDE_BUTTON, HOVER_POS, LAST_BODY_ORIGIN_OFFSET, LOOKUP_UI_OPEN,
    PIN_BUTTON, PINNED_EXPANDED, PLAN_WEATHER_REFRESH_BUTTON, QUIT_BUTTON, SHADOW_PAD,
    SHELF_ADD_APP_BUTTON, SHELF_ADD_FILE_BUTTON, SHELF_CLEAR_BUTTON, SHELF_PASTE_BUTTON,
    SPRING_RIG, STYLE_PAGE, STYLE_PAGE_COLORS, TAB_CLIPBOARD, TAB_COUNT, TAB_MEDIA, TAB_PLAN,
    TAB_SETTINGS, TAB_SHELF, TAB_SYSTEM, TAB_TIMER, TAB_TOOLS, TAB_VOLUME,
    active_collapsed_dims_from_snaps, effective_pill_mode, i18n, is_cursor_hovering,
    settings_palette_index, tab_at, theme, truncate_text,
};
use std::sync::atomic::Ordering;

pub(crate) fn paint_morph_overlay(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    expand_mix: f32,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    theme: theme::Theme,
) {
    let strings = i18n::strings(settings.language);
    let mix = expand_mix.clamp(0.0, 1.0);
    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) {
        if mix >= 0.99 && width_dip >= EXPANDED_WIDTH - 2 && height_dip >= EXPANDED_HEIGHT - 2 {
            paint_lookup_overlay(surface, theme, strings);
            return;
        }
        let alpha = smoothstep(0.18, 0.90, mix);
        if alpha > 0.02 {
            let base_ox = SHADOW_PAD as f32;
            let base_oy = SHADOW_PAD as f32;
            surface.push_clip_translate(0.0, 0.0, width_dip as f32, height_dip as f32, 0.0);
            surface.push_alpha_layer(
                alpha,
                0.0,
                0.0,
                EXPANDED_WIDTH as f32,
                EXPANDED_HEIGHT as f32,
            );
            let dx = (width_dip as f32 - EXPANDED_WIDTH as f32) * 0.5;
            let dy = -10.0 * (1.0 - smoothstep(0.18, 0.95, mix));
            surface.set_origin(base_ox + dx, base_oy + dy);
            paint_lookup_overlay(surface, theme, strings);
            surface.set_origin(base_ox, base_oy);
            surface.pop_alpha_layer();
            surface.pop_clip_translate(0.0);
        }
        return;
    }

    if mix <= 0.02 && height_dip <= 70 {
        paint_collapsed_overlay(
            surface, width_dip, height_dip, settings, theme, snaps, strings,
        );
        return;
    }
    if mix >= 0.96 && width_dip >= EXPANDED_WIDTH - 2 && height_dip >= EXPANDED_HEIGHT - 2 {
        paint_overlay_surface_with_snaps(surface, width_dip, height_dip, true, settings, snaps);
        return;
    }

    let base_ox = surface_origin_x_dip(surface);
    let base_oy = surface_origin_y_dip(surface);
    surface.push_clip_translate(0.0, 0.0, width_dip as f32, height_dip as f32, 0.0);

    let collapsed_alpha = (1.0 - mix / 0.34).clamp(0.0, 1.0);
    if collapsed_alpha > 0.03 {
        let (cw, ch) = active_collapsed_dims_from_snaps(settings, snaps);
        let dx_c = (width_dip as f32 - cw as f32) * 0.5;
        let dy_c = ((height_dip as f32 - ch as f32) * 0.14).clamp(0.0, 6.0);
        surface.set_origin(base_ox + dx_c, base_oy + dy_c);
        surface.push_alpha_layer(collapsed_alpha, 0.0, 0.0, cw as f32, ch as f32);
        paint_collapsed_overlay(surface, cw, ch, settings, theme, snaps, strings);
        surface.pop_alpha_layer();
        surface.set_origin(base_ox, base_oy);
    }

    let expanded_alpha = smoothstep(0.18, 0.90, mix);
    if expanded_alpha > 0.03 {
        let scale_e = 0.94 + 0.06 * smoothstep(0.18, 0.96, mix);
        let dx_e = (width_dip as f32 - EXPANDED_WIDTH as f32) * 0.5;
        let dy_e = -5.0 * (1.0 - smoothstep(0.18, 0.96, mix));
        surface.set_origin(base_ox + dx_e, base_oy + dy_e);
        if expanded_alpha < 0.97 {
            surface.push_alpha_layer(
                expanded_alpha,
                0.0,
                0.0,
                EXPANDED_WIDTH as f32,
                EXPANDED_HEIGHT as f32,
            );
        }
        surface.push_clip_scale_translate(
            0.0,
            0.0,
            EXPANDED_WIDTH as f32,
            EXPANDED_HEIGHT as f32,
            EXPANDED_WIDTH as f32 * 0.5,
            20.0,
            scale_e,
            0.0,
        );
        paint_overlay_surface_with_snaps(
            surface,
            EXPANDED_WIDTH,
            EXPANDED_HEIGHT,
            true,
            settings,
            snaps,
        );
        surface.pop_clip_translate(0.0);
        if expanded_alpha < 0.97 {
            surface.pop_alpha_layer();
        }
        surface.set_origin(base_ox, base_oy);
    }

    surface.pop_clip_translate(0.0);
}

pub(crate) fn surface_origin_x_dip(_surface: &DrawSurface<'_>) -> f32 {
    let delta = LAST_BODY_ORIGIN_OFFSET
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.0))
        .unwrap_or(0);
    (SHADOW_PAD + delta) as f32
}

pub(crate) fn surface_origin_y_dip(_surface: &DrawSurface<'_>) -> f32 {
    let delta = LAST_BODY_ORIGIN_OFFSET
        .get()
        .and_then(|m| m.lock().ok().map(|g| g.1))
        .unwrap_or(0);
    (SHADOW_PAD + delta) as f32
}

pub(crate) fn paint_layered_overlay_with_snaps(
    surface: &mut DrawSurface<'_>,
    body_w: i32,
    body_h: i32,
    pad: i32,
    expanded: bool,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
) {
    let theme = effective_theme(settings, &snaps.media);
    let radius = shape_radius_dip(settings.shape, body_h);
    let glass_alpha = if settings.backdrop_material == BackdropMaterial::None {
        theme.glass_alpha()
    } else {
        (theme.glass_alpha() - 0.14).clamp(0.62, 0.88)
    };
    surface.draw_island_chrome(ChromeSpec {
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
        clip_top_shadow: settings.shape == OverlayShape::Notch
            && settings.edge == EdgePosition::Top,
    });
    surface.set_origin(pad as f32, pad as f32);
    paint_overlay_surface_with_snaps(surface, body_w, body_h, expanded, settings, snaps);
}

#[cfg(test)]
pub(crate) fn paint_layered_overlay(
    surface: &mut DrawSurface<'_>,
    body_w: i32,
    body_h: i32,
    pad: i32,
    expanded: bool,
    settings: &Settings,
) {
    let snaps = build_snapshots_now();
    paint_layered_overlay_with_snaps(surface, body_w, body_h, pad, expanded, settings, &snaps);
}

pub(crate) fn pill_mode_icon(mode: CollapsedPillMode) -> VectorIcon {
    match mode {
        CollapsedPillMode::ClockMedia => VectorIcon::ModeClock,
        CollapsedPillMode::Telemetry => VectorIcon::ModeCpu,
        CollapsedPillMode::NetSpeed => VectorIcon::ModeNet,
        CollapsedPillMode::Weather => VectorIcon::ModeWeather,
        CollapsedPillMode::Battery => VectorIcon::ModeBattery,
    }
}

pub(crate) fn hovered_tooltip_text(
    settings: &Settings,
    _snaps: &ExpandedSnapshots,
    _strings: &i18n::Strings,
) -> Option<String> {
    let (hx, hy) = HOVER_POS
        .get()
        .and_then(|m| m.lock().ok().and_then(|g| *g))?;

    if HEADER_THEME_BUTTON.contains(hx, hy) {
        let name = settings
            .theme
            .preset_name()
            .map(theme::Theme::display_label)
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
            if PINNED_EXPANDED.load(Ordering::SeqCst) {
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

    if let Some(tab) = tab_at(hx, hy) {
        let label = match tab {
            TAB_MEDIA => "Media & Lyrics",
            TAB_VOLUME => "Volume, Display & Controls",
            TAB_CLIPBOARD => "Clipboard History",
            TAB_TIMER => "Timers & Water Reminder",
            TAB_SYSTEM => "System Telemetry",
            TAB_PLAN => "Plan · Calendar, Tasks, Notes & Weather",
            TAB_SHELF => "File Shelf",
            TAB_TOOLS => "Tools · Color · Shot · OCR · QR",
            TAB_SETTINGS => "Themes, Shader FX & Shell",
            _ => "",
        };
        if !label.is_empty() {
            return Some(label.to_owned());
        }
    }

    if hy >= 88 {
        match ACTIVE_TAB.load(Ordering::SeqCst) {
            TAB_MEDIA => {
                if (158..=180).contains(&hy) && (20..=476).contains(&hx) {
                    return Some("Scrub Track Timeline".to_owned());
                }
                if (206..=248).contains(&hy) {
                    if (20..162).contains(&hx) {
                        return Some("Previous Track".to_owned());
                    }
                    if (177..319).contains(&hx) {
                        return Some("Play / Pause".to_owned());
                    }
                    if (334..476).contains(&hx) {
                        return Some("Next Track".to_owned());
                    }
                }
            }
            TAB_VOLUME => {
                if (109..=126).contains(&hy) {
                    if (28..=234).contains(&hx) {
                        return Some("Set Output Volume Level".to_owned());
                    }
                    if (262..=468).contains(&hx) {
                        return Some("Set Display Brightness".to_owned());
                    }
                }
                if (128..=156).contains(&hy) {
                    if (28..90).contains(&hx) {
                        return Some("Volume -5%".to_owned());
                    }
                    if (97..165).contains(&hx) {
                        return Some("Toggle Output Mute".to_owned());
                    }
                    if (172..234).contains(&hx) {
                        return Some("Volume +5%".to_owned());
                    }
                    if (262..360).contains(&hx) {
                        return Some("Brightness -10%".to_owned());
                    }
                    if (370..468).contains(&hx) {
                        return Some("Brightness +10%".to_owned());
                    }
                }
                if (166..=198).contains(&hy) && hx >= 20 {
                    let idx = (hx - 20) / 58;
                    let offset = (hx - 20) % 58;
                    if (0..8).contains(&idx) && offset < 50 {
                        return Some(
                            match idx {
                                0 => "Toggle Wi-Fi",
                                1 => "Toggle Bluetooth",
                                2 => "Mute Microphone (Ctrl+Alt+M)",
                                3 => "Toggle Night Light",
                                4 => "Eyedropper Color Picker",
                                5 => "Region Screenshot",
                                6 => "Region Text OCR",
                                _ => "Lock Workstation",
                            }
                            .to_owned(),
                        );
                    }
                }
            }
            TAB_CLIPBOARD if CLIP_CLEAR_BUTTON.contains(hx, hy) => {
                return Some("Clear Unpinned Items".to_owned());
            }
            TAB_PLAN => {
                if CAL_PREV_BUTTON.contains(hx, hy) {
                    return Some("Previous Month".to_owned());
                }
                if CAL_NEXT_BUTTON.contains(hx, hy) {
                    return Some("Next Month".to_owned());
                }
                if PLAN_WEATHER_REFRESH_BUTTON.contains(hx, hy) {
                    return Some("Refresh Weather".to_owned());
                }
            }
            TAB_SHELF => {
                if SHELF_ADD_FILE_BUTTON.contains(hx, hy) {
                    return Some("Add Any File, Media, Document or App".to_owned());
                }
                if SHELF_ADD_APP_BUTTON.contains(hx, hy) {
                    return Some("Browse Installed Desktop & Store Apps".to_owned());
                }
                if SHELF_PASTE_BUTTON.contains(hx, hy) {
                    return Some("Paste Clipboard Text or File".to_owned());
                }
                if SHELF_CLEAR_BUTTON.contains(hx, hy) {
                    return Some("Clear Shelf".to_owned());
                }
            }
            TAB_TOOLS if (92..=124).contains(&hy) => {
                let name = match hx {
                    20..=166 => Some("Eyedropper Color Picker"),
                    175..=321 => Some("Region Screenshot & OCR"),
                    330..=476 => Some("Offline ISO QR Generator"),
                    _ => None,
                };
                if let Some(n) = name {
                    return Some(n.to_owned());
                }
            }
            TAB_SETTINGS if STYLE_PAGE.load(Ordering::SeqCst) == STYLE_PAGE_COLORS => {
                if let Some(idx) = settings_palette_index(hx, hy)
                    && let Some(name) = theme::Theme::PRESET_NAMES.get(idx)
                    && let Some(th) = theme::Theme::named(name)
                {
                    return Some(format!(
                        "{} · {}",
                        theme::Theme::display_label(name),
                        th.effect.label()
                    ));
                }
            }
            _ => {}
        }
    }
    None
}

pub(crate) fn paint_overlay_surface_with_snaps(
    surface: &mut DrawSurface<'_>,
    width_dip: i32,
    height_dip: i32,
    expanded: bool,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
) {
    let theme = effective_theme(settings, &snaps.media);
    let strings = i18n::strings(settings.language);

    if LOOKUP_UI_OPEN.load(Ordering::SeqCst) && expanded && height_dip >= 180 {
        paint_lookup_overlay(surface, theme, strings);
        return;
    }

    if !expanded || height_dip < 140 {
        paint_collapsed_overlay(
            surface, width_dip, height_dip, settings, theme, snaps, strings,
        );
        return;
    }

    // Header Row (pure icons + floating center tooltip/status capsule)
    draw_icon_pill(
        surface,
        VectorIcon::Palette,
        HEADER_THEME_BUTTON,
        theme,
        false,
        false,
    );
    draw_icon_pill(
        surface,
        pill_mode_icon(effective_pill_mode(settings)),
        HEADER_PILL_MODE_BUTTON,
        theme,
        effective_pill_mode(settings) != CollapsedPillMode::ClockMedia,
        false,
    );

    if let Some(tip) = hovered_tooltip_text(settings, snaps, strings) {
        surface.fill_rounded_rect_f(96.0, 14.0, 212.0, 24.0, 12.0, theme.card_rgb(), 0.92);
        surface.draw_rounded_rect_f(96.0, 14.0, 212.0, 24.0, 12.0, 1.0, theme.accent, 0.55);
        surface.draw_caption_centered(&truncate_text(&tip, 32), 102, 16, 200, 20, theme.text);
    } else if settings.focus_mode {
        surface.fill_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, theme.accent, 0.22);
        surface.draw_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, 1.0, theme.accent, 0.5);
        surface.draw_caption_centered(strings.focus_mode_label, 124, 16, 156, 20, theme.accent);
    } else if settings.respect_dnd && snaps.dnd.active {
        surface.fill_rounded_rect_f(118.0, 14.0, 168.0, 24.0, 12.0, theme.accent, 0.22);
        surface.draw_caption_centered(
            snaps.dnd.reason.short_label(),
            124,
            16,
            156,
            20,
            theme.accent,
        );
    } else {
        surface.fill_rounded_rect_f(132.0, 14.0, 140.0, 24.0, 12.0, theme.card_rgb(), 0.62);
        surface.fill_circle(152.0, 26.0, 3.2, theme.accent);
        surface.draw_caption_centered("SuperiorIsland", 158, 16, 102, 20, theme.muted);
    }

    // Top-spacing icon pill (top screen bar + floating pill indicator)
    let gap_hov = is_cursor_hovering(HEADER_GAP_BUTTON);
    let liquid_hdr = theme.effect == theme::ShaderEffect::LiquidGlass && !theme.is_light();
    if liquid_hdr {
        surface.fill_rounded_rect_f(
            HEADER_GAP_BUTTON.x as f32,
            HEADER_GAP_BUTTON.y as f32,
            HEADER_GAP_BUTTON.width as f32,
            HEADER_GAP_BUTTON.height as f32,
            10.0,
            0xFFFFFF,
            if gap_hov { 0.16 } else { 0.08 },
        );
        surface.draw_rounded_rect_f(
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
        surface.fill_rounded_rect_f(
            HEADER_GAP_BUTTON.x as f32,
            HEADER_GAP_BUTTON.y as f32,
            HEADER_GAP_BUTTON.width as f32,
            HEADER_GAP_BUTTON.height as f32,
            10.0,
            if gap_hov {
                theme::Theme::mix_rgb(theme.card_rgb(), theme.text, 0.15)
            } else {
                theme.card_rgb()
            },
            if gap_hov { 0.92 } else { 0.78 },
        );
        surface.draw_rounded_rect_f(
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
    surface.draw_line_alpha(324.0, 19.0, 340.0, 19.0, 1.5, theme.text, 0.88);
    surface.fill_rounded_rect_f(325.0, 24.0, 14.0, 6.0, 3.0, theme.accent, 0.95);

    draw_icon_pill(
        surface,
        VectorIcon::Resize,
        HEADER_SIZE_BUTTON,
        theme,
        settings.scale_percent != 100,
        false,
    );
    let pinned = PINNED_EXPANDED.load(Ordering::SeqCst);
    draw_icon_pill(surface, VectorIcon::Pin, PIN_BUTTON, theme, pinned, false);
    draw_icon_pill(surface, VectorIcon::Hide, HIDE_BUTTON, theme, false, false);
    draw_icon_pill(
        surface,
        VectorIcon::PowerExit,
        QUIT_BUTTON,
        theme,
        false,
        true,
    );

    // Floating Glass Icon-Only 9-Tab Rail (x=16, y=44, w=464, h=34)
    let (pill_slot, slide_dx) = SPRING_RIG
        .get()
        .and_then(|m| {
            m.lock()
                .ok()
                .map(|r| (r.tab_pill_slot.value / 100.0, r.tab_slide_px.value))
        })
        .unwrap_or_else(|| (ACTIVE_TAB.load(Ordering::SeqCst) as f32, 0.0));

    let active_tab = ACTIVE_TAB.load(Ordering::SeqCst);
    draw_glass_card(surface, 16.0, 44.0, 464.0, 34.0, 12.0, theme);

    let indicator_x = 20.0 + pill_slot.clamp(0.0, (TAB_COUNT - 1) as f32) * 51.0;
    surface.fill_rounded_gradient_v(GradientRoundedSpec {
        x: indicator_x,
        y: 46.0,
        width: 48.0,
        height: 30.0,
        radius: 10.0,
        top_rgb: theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16),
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
        let is_active = active_tab == tab;
        if !is_active && is_cursor_hovering(rect) {
            surface.fill_rounded_rect_f(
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
            theme::Theme::contrast_fg(theme.accent)
        } else {
            theme.text
        };
        surface.draw_icon(icon, rect.x as f32 + 24.0, 61.0, 18.5, fg, 1.0);
    }

    surface.draw_line_alpha(
        18.0,
        82.5,
        (width_dip - 18) as f32,
        82.5,
        1.0,
        theme.border_rgb(),
        0.35,
    );

    surface.push_clip_translate(
        0.0,
        84.0,
        width_dip as f32,
        (height_dip - 84).max(1) as f32,
        slide_dx,
    );

    match ACTIVE_TAB.load(Ordering::SeqCst) {
        TAB_MEDIA => paint_media_tab(
            surface,
            settings,
            snaps,
            strings,
            theme,
            crate::media::current_windows_ticks(),
        ),
        TAB_VOLUME => paint_volume_tab(surface, snaps, strings, theme),
        TAB_CLIPBOARD => paint_clipboard_tab(surface, snaps, strings, theme),
        TAB_TIMER => paint_timer_tab(surface, theme),
        TAB_SYSTEM => paint_system_tab(surface, snaps, theme),
        TAB_PLAN => paint_plan_tab(surface, settings, snaps, theme),
        TAB_TOOLS => paint_tools_tab(surface, snaps, strings, theme),
        TAB_SHELF => paint_shelf_tab(surface, settings, snaps, strings, theme),
        TAB_SETTINGS => paint_settings_tab(surface, settings, snaps, strings, theme),
        _ => {
            ACTIVE_TAB.store(TAB_MEDIA, Ordering::SeqCst);
        }
    }
    surface.pop_clip_translate(slide_dx);
}
