use super::ExpandedSnapshots;
use super::common::{draw_button, draw_icon_label_pill, draw_icon_pill};
use crate::render::{DrawSurface, ThumbnailSpec, VectorIcon};
use crate::{
    ButtonRect, CLIP_CAPTURE_BUTTON, CLIP_CLEAR_BUTTON, CLIP_IMAGES_BUTTON,
    CLIPBOARD_SETTING_ERROR, i18n, theme, truncate_text,
};
use std::sync::atomic::Ordering;

pub(crate) fn paint_clipboard_tab(
    surface: &mut DrawSurface<'_>,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    draw_button(
        surface,
        if snaps.clipboard.enabled {
            strings.capture_on
        } else {
            strings.capture_off
        },
        CLIP_CAPTURE_BUTTON,
        theme,
        snaps.clipboard.enabled,
    );
    draw_icon_label_pill(
        surface,
        VectorIcon::ImageIcon,
        if snaps.clipboard.images_enabled {
            "IMAGES ON"
        } else {
            "IMAGES OFF"
        },
        CLIP_IMAGES_BUTTON,
        theme,
        snaps.clipboard.images_enabled,
    );
    draw_icon_pill(
        surface,
        VectorIcon::Trash,
        CLIP_CLEAR_BUTTON,
        theme,
        false,
        false,
    );

    if let Some(pin) = snaps.clipboard.pinned.first() {
        surface.fill_rounded_rect_f(20.0, 126.0, 414.0, 22.0, 7.0, theme.card_rgb(), 0.72);
        surface.fill_rounded_rect_f(26.0, 130.0, 38.0, 14.0, 4.0, theme.accent, 0.22);
        surface.draw_caption_centered("TEXT", 26, 130, 38, 14, theme.accent);
        surface.draw_caption(&truncate_text(pin, 44), 70, 129, 356, theme.text);
        draw_icon_pill(
            surface,
            VectorIcon::Close,
            ButtonRect::new(440, 126, 36, 22),
            theme,
            false,
            false,
        );
    }

    let list_top = if snaps.clipboard.pinned.is_empty() {
        128
    } else {
        156
    };
    if CLIPBOARD_SETTING_ERROR.load(Ordering::SeqCst) {
        surface.draw_text(
            "Could not save setting.",
            20,
            list_top + 10,
            456,
            theme.warning,
            false,
        );
    } else if !snaps.clipboard.enabled {
        surface.draw_text(
            strings.clipboard_off_msg,
            20,
            list_top + 16,
            456,
            theme.muted,
            false,
        );
    } else if snaps.clipboard.items.is_empty() && snaps.clipboard.images.is_empty() {
        surface.draw_text(
            strings.clipboard_empty,
            20,
            list_top + 16,
            456,
            theme.muted,
            false,
        );
    } else {
        let text_limit = if snaps.clipboard.images.is_empty() {
            4
        } else {
            2
        };
        for (vis_idx, item) in snaps.clipboard.items.iter().take(text_limit).enumerate() {
            let row_y = list_top + vis_idx as i32 * 24;
            surface.fill_rounded_rect_f(
                20.0,
                row_y as f32,
                374.0,
                21.0,
                6.0,
                theme.card_rgb(),
                0.50,
            );
            surface.fill_rounded_rect_f(
                26.0,
                row_y as f32 + 3.5,
                38.0,
                14.0,
                4.0,
                theme.accent,
                0.22,
            );
            surface.draw_caption_centered("TEXT", 26, row_y + 3, 38, 15, theme.accent);
            surface.draw_caption(&truncate_text(item, 42), 70, row_y + 2, 316, theme.text);
            draw_icon_pill(
                surface,
                VectorIcon::PinSmall,
                ButtonRect::new(400, row_y, 36, 21),
                theme,
                false,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Trash,
                ButtonRect::new(440, row_y, 36, 21),
                theme,
                false,
                false,
            );
        }
        if let Some(image) = snaps.clipboard.images.first() {
            surface.fill_rounded_rect_f(20.0, 212.0, 412.0, 46.0, 8.0, theme.card_rgb(), 0.50);
            surface.draw_bgra_thumbnail(ThumbnailSpec {
                x: 24,
                y: 217,
                width: 56,
                height: 36,
                img_w: image.thumb_w,
                img_h: image.thumb_h,
                bgra_top_down: &image.thumb_bgra,
            });
            surface.fill_rounded_rect_f(88.0, 224.0, 48.0, 16.0, 4.0, theme.secondary, 0.24);
            surface.draw_caption_centered("IMAGE", 88, 224, 48, 16, theme.secondary);
            surface.draw_text(
                &format!("{}x{} · Click to copy image", image.width, image.height),
                142,
                223,
                290,
                theme.text,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Trash,
                ButtonRect::new(440, 222, 36, 26),
                theme,
                false,
                false,
            );
        }
    }
    surface.draw_caption(
        "Password managers auto-skipped · Pin survives Clear · Memory only",
        20,
        272,
        456,
        theme.muted,
    );
}
