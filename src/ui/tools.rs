use super::ExpandedSnapshots;
use super::common::{draw_button, draw_icon_label_pill, render_qr_matrix};
use crate::qr;
use crate::render::{DrawSurface, VectorIcon};
use crate::{
    ButtonRect, LAST_COLOR_PICK, LAST_OCR_TEXT, LAST_SHOT_MSG, QR_USE_CUSTOM, TOOL_COLOR,
    TOOL_PAGE, TOOL_QR, TOOL_SHOT_OCR, i18n, theme, truncate_text,
};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

pub(crate) fn paint_tools_tab(
    surface: &mut DrawSurface<'_>,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let page = TOOL_PAGE.load(Ordering::SeqCst);
    for (icon, label, bx, idx) in [
        (VectorIcon::ColorPicker, strings.color_label, 20, TOOL_COLOR),
        (VectorIcon::CameraShot, "SHOT / OCR", 175, TOOL_SHOT_OCR),
        (VectorIcon::QrCode, strings.qr_label, 330, TOOL_QR),
    ] {
        draw_icon_label_pill(
            surface,
            icon,
            label,
            ButtonRect::new(bx, 92, 146, 32),
            theme,
            page == idx,
        );
    }

    match page {
        TOOL_COLOR => {
            draw_button(
                surface,
                "PICK SCREEN COLOR",
                ButtonRect::new(20, 132, 206, 30),
                theme,
                true,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::Copy,
                "COPY HEX",
                ButtonRect::new(236, 132, 114, 30),
                theme,
                false,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::Copy,
                "COPY RGB",
                ButtonRect::new(360, 132, 116, 30),
                theme,
                false,
            );
            let picked = LAST_COLOR_PICK
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            if let Some(c) = picked {
                let rgb = ((c.r as u32) << 16) | ((c.g as u32) << 8) | (c.b as u32);
                surface.fill_rounded_rect(20, 174, 96, 96, 14.0, rgb);
                surface.draw_text(&c.hex, 132, 176, 260, theme.accent, true);
                surface.draw_text(&c.rgb_css, 132, 200, 330, theme.text, false);
                surface.draw_text(&c.hsl_css, 132, 222, 330, theme.muted, false);
                surface.draw_text(
                    &format!("WCAG: {}  ·  {}", c.contrast_white, c.contrast_black),
                    132,
                    246,
                    330,
                    theme.text,
                    false,
                );
            } else {
                surface.fill_rounded_rect_f(20.0, 174.0, 456.0, 96.0, 12.0, theme.card_rgb(), 0.52);
                surface.draw_icon(
                    VectorIcon::ColorPicker,
                    248.0,
                    206.0,
                    18.0,
                    theme.accent,
                    0.9,
                );
                surface.draw_centered_text(
                    "Sample any screen pixel for CSS/Design (#HEX & rgb). Click copies #HEX.",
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
                surface,
                "REGION SCREENSHOT",
                ButtonRect::new(20, 132, 222, 32),
                theme,
                true,
            );
            draw_button(
                surface,
                "REGION OCR TEXT",
                ButtonRect::new(254, 132, 222, 32),
                theme,
                true,
            );
            let ocr_txt = LAST_OCR_TEXT
                .get_or_init(|| Mutex::new(String::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            let shot_msg = LAST_SHOT_MSG
                .get_or_init(|| Mutex::new(String::new()))
                .lock()
                .unwrap_or_else(|p| p.into_inner())
                .clone();
            surface.draw_text(
                "Capture & Offline Windows OCR",
                20,
                175,
                320,
                theme.accent,
                true,
            );
            draw_icon_label_pill(
                surface,
                VectorIcon::Copy,
                "COPY OCR",
                ButtonRect::new(362, 172, 114, 26),
                theme,
                false,
            );
            surface.fill_rounded_rect_f(20.0, 204.0, 456.0, 80.0, 10.0, theme.card_rgb(), 0.62);
            let body = if !ocr_txt.is_empty() {
                ocr_txt
            } else if !shot_msg.is_empty() {
                shot_msg
            } else {
                "Screenshots save to Pictures\\SuperiorIsland + Clipboard + File Shelf.".to_owned()
            };
            surface.draw_text(&truncate_text(&body, 108), 28, 214, 440, theme.text, false);
        }
        TOOL_QR => {
            let use_url = QR_USE_CUSTOM.load(Ordering::SeqCst);
            let payload = if !use_url && let Some(clip) = snaps.clipboard.items.first() {
                clip.clone()
            } else {
                "https://github.com/Aaradhy-singh/SuperiorIsland".to_owned()
            };
            draw_button(
                surface,
                if use_url {
                    "SOURCE: REPO URL"
                } else {
                    "SOURCE: CLIPBOARD"
                },
                ButtonRect::new(20, 132, 216, 30),
                theme,
                true,
            );
            surface.draw_text("Offline ISO 18004 QR", 20, 172, 280, theme.accent, true);
            surface.draw_text(
                &truncate_text(&payload, 72),
                20,
                194,
                286,
                theme.text,
                false,
            );
            surface.draw_caption("Up to 134 bytes encoded locally", 20, 244, 280, theme.muted);
            if let Some(matrix) = qr::encode_qr(payload.as_bytes()) {
                render_qr_matrix(surface, &matrix, 326, 130, 146);
            } else {
                surface.draw_text("Text > 134 B", 340, 180, 120, theme.warning, false);
            }
        }
        _ => {}
    }
}
