use crate::qr;
use crate::render::{DrawSurface, GradientRoundedSpec, VectorIcon};
use crate::settings::{OverlayShape, Settings};
use crate::{ButtonRect, MediaSnapshot, is_cursor_hovering, resolve_accent_color, theme};

pub(crate) fn draw_glass_card(
    surface: &mut DrawSurface<'_>,
    x: f32,
    y: f32,
    w: f32,
    h: f32,
    radius: f32,
    theme: theme::Theme,
) {
    let liquid = theme.effect == theme::ShaderEffect::LiquidGlass && !theme.is_light();
    if liquid {
        // Mirrors CSS `[data-theme="liquid-glass"] .card`:
        // rgba(255,255,255,.08) surface + 1px rgba(255,255,255,.18) border + inset 0 1px 0 rgba(255,255,255,.25)
        surface.fill_rounded_rect_f(x, y, w, h, radius, 0xFFFFFF, 0.08);
        surface.draw_rounded_rect_f(x, y, w, h, radius, 1.0, 0xFFFFFF, 0.18);
        let inset = (radius * 0.55).clamp(4.0, w * 0.25);
        if w > inset * 2.0 + 4.0 {
            surface.draw_line_alpha(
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
        surface.fill_rounded_rect_f(x, y, w, h, radius, theme.card_rgb(), 0.72);
        surface.draw_rounded_rect_f(x, y, w, h, radius, 1.0, theme.border_rgb(), 0.36);
    }
}

pub(crate) fn draw_button_state(
    surface: &mut DrawSurface<'_>,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
    hovered: bool,
) {
    let radius = (rect.height as f32 * 0.42).min(11.0);
    let card = theme.card_rgb();
    let liquid = theme.effect == theme::ShaderEffect::LiquidGlass && !theme.is_light();
    if selected {
        let top = theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16);
        let bottom = if hovered {
            theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.08)
        } else {
            theme.accent
        };
        surface.fill_rounded_gradient_v(GradientRoundedSpec {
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
        surface.draw_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            1.0,
            0xFFFFFF,
            if hovered { 0.36 } else { 0.22 },
        );
        let fg = theme::Theme::contrast_fg(theme.accent);
        surface.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, fg);
    } else if liquid {
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            0xFFFFFF,
            if hovered { 0.15 } else { 0.08 },
        );
        surface.draw_rounded_rect_f(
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
            surface.draw_line_alpha(
                rect.x as f32 + inset,
                rect.y as f32 + 1.0,
                rect.x as f32 + rect.width as f32 - inset,
                rect.y as f32 + 1.0,
                1.0,
                0xFFFFFF,
                0.25,
            );
        }
        surface.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, theme.text);
    } else {
        let fill = if hovered {
            theme::Theme::mix_rgb(card, theme.text, 0.13)
        } else {
            card
        };
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            if hovered { 0.95 } else { 0.84 },
        );
        surface.draw_rounded_rect_f(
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
        surface.draw_centered_text(text, rect.x, rect.y, rect.width, rect.height, theme.text);
    }
}

pub(crate) fn draw_button(
    surface: &mut DrawSurface<'_>,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
) {
    draw_button_state(
        surface,
        text,
        rect,
        theme,
        selected,
        is_cursor_hovering(rect),
    );
}

pub(crate) fn draw_icon_pill(
    surface: &mut DrawSurface<'_>,
    icon: VectorIcon,
    rect: ButtonRect,
    theme: theme::Theme,
    active: bool,
    danger: bool,
) {
    let hovered = is_cursor_hovering(rect);
    let radius = (rect.height as f32 * 0.44).min(10.0);
    let liquid = theme.effect == theme::ShaderEffect::LiquidGlass && !theme.is_light();
    if active || (danger && hovered) {
        let fill = if danger && hovered {
            0xE11D48
        } else {
            theme.accent
        };
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            0.95,
        );
        surface.draw_rounded_rect_f(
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
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            0xFFFFFF,
            if hovered { 0.16 } else { 0.08 },
        );
        surface.draw_rounded_rect_f(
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
            surface.draw_line_alpha(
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
            theme::Theme::mix_rgb(theme.card_rgb(), theme.text, 0.15)
        } else {
            theme.card_rgb()
        };
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            fill,
            if hovered { 0.92 } else { 0.78 },
        );
        surface.draw_rounded_rect_f(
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
        theme::Theme::contrast_fg(theme.accent)
    } else {
        theme.text
    };
    let icon_sz = (rect.height.min(rect.width) as f32 * 0.62).clamp(16.0, 22.0);
    surface.draw_icon(
        icon,
        rect.x as f32 + rect.width as f32 * 0.5,
        rect.y as f32 + rect.height as f32 * 0.5,
        icon_sz,
        fg,
        1.0,
    );
}

pub(crate) fn shape_radius_dip(shape: OverlayShape, body_h_dip: i32) -> f32 {
    match shape {
        OverlayShape::Pill => (body_h_dip as f32 * 0.5).min(24.0),
        OverlayShape::Rounded | OverlayShape::Floating => (body_h_dip as f32 * 0.5).min(20.0),
        OverlayShape::Notch => (body_h_dip as f32 * 0.5).min(22.0),
        OverlayShape::Square => 4.0,
    }
}

pub(crate) fn smoothstep(edge0: f32, edge1: f32, x: f32) -> f32 {
    if (edge1 - edge0).abs() <= 1e-6 {
        return if x >= edge1 { 1.0 } else { 0.0 };
    }
    let t = ((x - edge0) / (edge1 - edge0)).clamp(0.0, 1.0);
    t * t * (3.0 - 2.0 * t)
}

pub(crate) fn effective_theme(settings: &Settings, media: &MediaSnapshot) -> theme::Theme {
    let mut theme = settings.theme;
    theme.accent = resolve_accent_color(settings, media);
    theme
}

pub(crate) fn draw_icon_label_pill(
    surface: &mut DrawSurface<'_>,
    icon: VectorIcon,
    text: &str,
    rect: ButtonRect,
    theme: theme::Theme,
    selected: bool,
) {
    let hovered = is_cursor_hovering(rect);
    let radius = (rect.height as f32 * 0.42).min(11.0);
    let card = theme.card_rgb();
    if selected {
        surface.fill_rounded_gradient_v(GradientRoundedSpec {
            x: rect.x as f32,
            y: rect.y as f32,
            width: rect.width as f32,
            height: rect.height as f32,
            radius,
            top_rgb: theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.16),
            top_alpha: 0.98,
            bottom_rgb: if hovered {
                theme::Theme::mix_rgb(theme.accent, 0xFFFFFF, 0.08)
            } else {
                theme.accent
            },
            bottom_alpha: 0.96,
        });
        surface.draw_rounded_rect_f(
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
        surface.fill_rounded_rect_f(
            rect.x as f32,
            rect.y as f32,
            rect.width as f32,
            rect.height as f32,
            radius,
            if hovered {
                theme::Theme::mix_rgb(card, theme.text, 0.13)
            } else {
                card
            },
            if hovered { 0.95 } else { 0.84 },
        );
        surface.draw_rounded_rect_f(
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
        theme::Theme::contrast_fg(theme.accent)
    } else {
        theme.text
    };
    let ix = rect.x as f32 + 15.0;
    let iy = rect.y as f32 + rect.height as f32 * 0.5;
    surface.draw_icon(icon, ix, iy, 14.5, fg, 1.0);
    surface.draw_centered_text(
        text,
        rect.x + 27,
        rect.y,
        (rect.width - 30).max(16),
        rect.height,
        fg,
    );
}

pub(crate) fn render_qr_matrix(
    surface: &mut DrawSurface<'_>,
    qr: &qr::QrMatrix,
    ox: i32,
    oy: i32,
    target_px: i32,
) {
    let total_mods = (qr.size + 4) as i32;
    let cell = (target_px / total_mods).max(2);
    let box_px = total_mods * cell;
    surface.fill_rect(ox, oy, box_px, box_px, 0xFFFFFF);
    for my in 0..qr.size {
        for mx in 0..qr.size {
            if qr.get(mx, my) {
                surface.fill_rect(
                    ox + (mx as i32 + 2) * cell,
                    oy + (my as i32 + 2) * cell,
                    cell,
                    cell,
                    0x000000,
                );
            }
        }
    }
}

pub(crate) struct SparklineSpec {
    pub(crate) x: i32,
    pub(crate) y: i32,
    pub(crate) w: i32,
    pub(crate) h: i32,
    pub(crate) color: u32,
    pub(crate) bg: u32,
}

pub(crate) fn render_sparkline(surface: &mut DrawSurface<'_>, samples: &[u8], spec: SparklineSpec) {
    surface.fill_rounded_rect_f(
        spec.x as f32,
        spec.y as f32,
        spec.w as f32,
        spec.h as f32,
        8.0,
        spec.bg,
        0.55,
    );
    let pad_x = 6.0;
    let pad_y = 6.0;
    let span_x = (spec.w as f32 - pad_x * 2.0).max(6.0);
    let span_y = (spec.h as f32 - pad_y * 2.0).max(6.0);
    let bottom = spec.y as f32 + spec.h as f32 - pad_y;

    // Subtle horizontal threshold grid lines at 33% & 66%
    for frac in [0.33_f32, 0.66_f32] {
        let gy = bottom - span_y * frac;
        surface.draw_line_alpha(
            spec.x as f32 + pad_x,
            gy,
            spec.x as f32 + spec.w as f32 - pad_x,
            gy,
            0.9,
            spec.color,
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

    // Shaded translucent area under curve using smooth interpolated vertical columns
    let cols = ((span_x / 3.0).round() as usize).clamp(8, 48);
    let col_w = (span_x / cols as f32).max(1.5);
    for c in 0..cols {
        let u = (c as f32 + 0.5) / cols as f32;
        let fidx = u * denom;
        let i0 = (fidx.floor() as usize).min(n - 1);
        let i1 = (i0 + 1).min(n - 1);
        let frac = fidx - i0 as f32;
        let v = pts_buf[i0] as f32 + (pts_buf[i1] as f32 - pts_buf[i0] as f32) * frac;
        let col_x = spec.x as f32 + pad_x + u * span_x - col_w * 0.5;
        let top_y = bottom - span_y * (v.clamp(2.0, 100.0) / 100.0);
        let bar_h = (bottom - top_y).max(2.0);
        surface.fill_rounded_rect_f(col_x, top_y, col_w * 0.86, bar_h, 1.0, spec.color, 0.22);
        let cap_h = (bar_h * 0.35).max(1.5);
        surface.fill_rounded_rect_f(col_x, top_y, col_w * 0.86, cap_h, 1.0, spec.color, 0.16);
    }

    // Crisp top curve line
    for idx in 0..(n - 1) {
        let x1 = spec.x as f32 + pad_x + span_x * (idx as f32 / denom);
        let y1 = bottom - span_y * (pts_buf[idx].clamp(2, 100) as f32 / 100.0);
        let x2 = spec.x as f32 + pad_x + span_x * ((idx + 1) as f32 / denom);
        let y2 = bottom - span_y * (pts_buf[idx + 1].clamp(2, 100) as f32 / 100.0);
        surface.draw_line_alpha(x1, y1, x2, y2, 2.0, spec.color, 0.96);
    }

    // Glowing head marker at latest sample
    let lx = spec.x as f32 + pad_x + span_x;
    let ly = bottom - span_y * (pts_buf[n - 1].clamp(2, 100) as f32 / 100.0);
    surface.fill_circle_alpha(lx, ly, 5.2, spec.color, 0.32);
    surface.fill_circle(lx, ly, 2.5, 0xFFFFFF);
}
