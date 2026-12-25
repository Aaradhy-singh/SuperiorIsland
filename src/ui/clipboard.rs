use super::ExpandedSnapshots;
use super::common::{draw_button, draw_icon_label_pill, draw_icon_pill};
use crate::clipboard::{ClipboardFilterKind, filter_clips};
use crate::render::{DrawSurface, ThumbnailSpec, VectorIcon};
use crate::{
    ButtonRect, CLIP_CAPTURE_BUTTON, CLIP_CLEAR_BUTTON, CLIP_FILTER_ALL_BUTTON,
    CLIP_FILTER_IMAGES_BUTTON, CLIP_FILTER_PINNED_BUTTON, CLIP_FILTER_TEXT_BUTTON,
    CLIP_IMAGES_BUTTON, CLIP_SEARCH_BOX, CLIP_SEARCH_CLEAR_BUTTON, CLIP_SEARCH_FOCUSED,
    CLIP_SEARCH_QUERY, CLIPBOARD_SETTING_ERROR, clipboard_filter_kind, i18n, theme, truncate_text,
};
use std::sync::Mutex;
use std::sync::atomic::Ordering;

pub(crate) fn paint_clipboard_tab(
    surface: &mut DrawSurface<'_>,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let query = CLIP_SEARCH_QUERY
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let search_focused = CLIP_SEARCH_FOCUSED.load(Ordering::SeqCst);
    let filter_kind = clipboard_filter_kind();

    draw_button(
        surface,
        if snaps.clipboard.enabled {
            "CAP: ON"
        } else {
            "CAP: OFF"
        },
        CLIP_CAPTURE_BUTTON,
        theme,
        snaps.clipboard.enabled,
    );
    draw_icon_label_pill(
        surface,
        VectorIcon::ImageIcon,
        if snaps.clipboard.images_enabled {
            "IMG: ON"
        } else {
            "IMG: OFF"
        },
        CLIP_IMAGES_BUTTON,
        theme,
        snaps.clipboard.images_enabled,
    );
    surface.fill_rounded_rect_f(
        CLIP_SEARCH_BOX.x as f32,
        CLIP_SEARCH_BOX.y as f32,
        CLIP_SEARCH_BOX.width as f32,
        CLIP_SEARCH_BOX.height as f32,
        7.0,
        theme.card_rgb(),
        0.92,
    );
    surface.draw_rounded_rect_f(
        CLIP_SEARCH_BOX.x as f32,
        CLIP_SEARCH_BOX.y as f32,
        CLIP_SEARCH_BOX.width as f32,
        CLIP_SEARCH_BOX.height as f32,
        7.0,
        if search_focused { 1.4 } else { 1.0 },
        if search_focused {
            theme.accent
        } else {
            theme.border_rgb()
        },
        if search_focused { 0.95 } else { 0.45 },
    );
    surface.draw_icon(VectorIcon::Search, 293.0, 104.0, 11.0, theme.muted, 0.9);
    let search_txt = if query.is_empty() {
        if search_focused {
            "Type filter_".to_owned()
        } else {
            "Search clips".to_owned()
        }
    } else if search_focused {
        format!("{query}_")
    } else {
        query.clone()
    };
    surface.draw_caption(
        &truncate_text(&search_txt, 16),
        304,
        96,
        106,
        if query.is_empty() && !search_focused {
            theme.muted
        } else {
            theme.text
        },
    );
    if !query.is_empty() {
        draw_icon_pill(
            surface,
            VectorIcon::Close,
            CLIP_SEARCH_CLEAR_BUTTON,
            theme,
            false,
            false,
        );
    }
    draw_icon_pill(
        surface,
        VectorIcon::Trash,
        CLIP_CLEAR_BUTTON,
        theme,
        false,
        false,
    );

    for (kind, rect) in [
        (ClipboardFilterKind::All, CLIP_FILTER_ALL_BUTTON),
        (ClipboardFilterKind::Text, CLIP_FILTER_TEXT_BUTTON),
        (ClipboardFilterKind::Images, CLIP_FILTER_IMAGES_BUTTON),
        (ClipboardFilterKind::Pinned, CLIP_FILTER_PINNED_BUTTON),
    ] {
        draw_button(surface, kind.label(), rect, theme, filter_kind == kind);
    }

    let filtered_pinned = filter_clips(&snaps.clipboard.pinned, &query);
    let filtered_items = filter_clips(&snaps.clipboard.items, &query);
    let show_pin = matches!(
        filter_kind,
        ClipboardFilterKind::All | ClipboardFilterKind::Pinned
    ) && !filtered_pinned.is_empty();
    let show_text = matches!(
        filter_kind,
        ClipboardFilterKind::All | ClipboardFilterKind::Text
    );
    let show_img = matches!(
        filter_kind,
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
    surface.draw_caption(&count_summary, 294, 122, 182, theme.muted);

    if show_pin && let Some((_, pin)) = filtered_pinned.first() {
        surface.fill_rounded_rect_f(20.0, 146.0, 414.0, 22.0, 7.0, theme.card_rgb(), 0.72);
        surface.fill_rounded_rect_f(26.0, 150.0, 34.0, 14.0, 4.0, theme.accent, 0.22);
        surface.draw_caption_centered("PIN", 26, 150, 34, 14, theme.accent);
        surface.draw_caption(&truncate_text(pin, 44), 66, 149, 360, theme.text);
        draw_icon_pill(
            surface,
            VectorIcon::Close,
            ButtonRect::new(440, 146, 36, 22),
            theme,
            false,
            false,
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
        surface.draw_text(
            strings.clipboard_off_msg,
            20,
            list_top + 16,
            456,
            theme.muted,
            false,
        );
    } else if !show_pin && visible_text.is_empty() && visible_img.is_none() {
        let empty_msg = if !query.trim().is_empty() {
            format!("No items match \"{}\".", truncate_text(&query, 24))
        } else if filter_kind == ClipboardFilterKind::Images {
            if snaps.clipboard.images_enabled {
                "No captured images yet.".to_owned()
            } else {
                "Image capture is off.".to_owned()
            }
        } else if filter_kind == ClipboardFilterKind::Pinned {
            "No pinned items yet.".to_owned()
        } else {
            strings.clipboard_empty.to_owned()
        };
        surface.draw_text(&empty_msg, 20, list_top + 16, 456, theme.muted, false);
    } else {
        let text_limit = if visible_img.is_some() { 2 } else { 4 };
        for (vis_idx, (_, item)) in visible_text.iter().take(text_limit).enumerate() {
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
        if let Some(image) = visible_img {
            let img_y = if visible_text.is_empty() {
                list_top
            } else {
                220
            };
            surface.fill_rounded_rect_f(
                20.0,
                img_y as f32,
                412.0,
                44.0,
                8.0,
                theme.card_rgb(),
                0.50,
            );
            surface.draw_bgra_thumbnail(ThumbnailSpec {
                x: 24,
                y: img_y + 4,
                width: 56,
                height: 36,
                img_w: image.thumb_w,
                img_h: image.thumb_h,
                bgra_top_down: &image.thumb_bgra,
            });
            surface.fill_rounded_rect_f(
                88.0,
                (img_y + 12) as f32,
                48.0,
                16.0,
                4.0,
                theme.secondary,
                0.24,
            );
            surface.draw_caption_centered("IMAGE", 88, img_y + 12, 48, 16, theme.secondary);
            surface.draw_text(
                &format!("{}x{} · Click to copy image", image.width, image.height),
                142,
                img_y + 11,
                290,
                theme.text,
                false,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Trash,
                ButtonRect::new(440, img_y + 9, 36, 26),
                theme,
                false,
                false,
            );
        }
    }
    if CLIPBOARD_SETTING_ERROR.load(Ordering::SeqCst) {
        surface.draw_caption(
            "Could not save clipboard capture setting.",
            20,
            272,
            456,
            theme.warning,
        );
    } else {
        surface.draw_caption(
            "Memory only · Excludes password managers",
            20,
            272,
            456,
            theme.muted,
        );
    }
}
