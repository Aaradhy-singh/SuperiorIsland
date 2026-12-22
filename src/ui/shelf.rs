use super::ExpandedSnapshots;
use super::common::{draw_icon_label_pill, draw_icon_pill};
use crate::icons::CachedIcon;
use crate::render::{DrawSurface, ThumbnailSpec, VectorIcon};
use crate::settings::Settings;
use crate::shelf::ShelfItem;
use crate::{
    ButtonRect, ICON_CACHE, MAX_SHELF_ITEMS, SHELF_ADD_APP_BUTTON, SHELF_ADD_FILE_BUTTON,
    SHELF_APP_PICKER_OPEN, SHELF_APP_SCROLL, SHELF_CLEAR_BUTTON, SHELF_OPEN_ERROR,
    SHELF_PASTE_BUTTON, i18n, is_cursor_hovering, launch_index, theme, truncate_text,
};
use std::sync::atomic::Ordering;

pub(crate) fn lookup_app_icon(target: &str) -> Option<CachedIcon> {
    ICON_CACHE
        .get()
        .and_then(|cache| cache.lookup_or_request(target))
}

pub(crate) fn lookup_shelf_item_icon(item: &ShelfItem) -> (Option<CachedIcon>, VectorIcon) {
    match item {
        ShelfItem::File(path) => {
            let target = path.to_string_lossy();
            (lookup_app_icon(&target), VectorIcon::Plus)
        }
        ShelfItem::Shortcut { target, .. } => (lookup_app_icon(target), VectorIcon::ModeCpu),
        ShelfItem::Snippet(_) => (None, VectorIcon::Copy),
    }
}

pub(crate) fn draw_shelf_row_icon(
    surface: &mut DrawSurface<'_>,
    x: i32,
    y: i32,
    icon: Option<&CachedIcon>,
    fallback: VectorIcon,
    theme: theme::Theme,
) {
    if let Some(ic) = icon {
        surface.draw_bgra_thumbnail(ThumbnailSpec {
            x,
            y,
            width: 16,
            height: 16,
            img_w: ic.width,
            img_h: ic.height,
            bgra_top_down: &ic.bgra,
        });
    } else {
        surface.fill_rounded_rect_f(x as f32, y as f32, 16.0, 16.0, 4.0, theme.accent, 0.16);
        surface.draw_icon(
            fallback,
            x as f32 + 8.0,
            y as f32 + 8.0,
            10.0,
            theme.accent,
            0.90,
        );
    }
}

pub(crate) fn paint_shelf_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let picker_open = SHELF_APP_PICKER_OPEN.load(Ordering::SeqCst);
    draw_icon_label_pill(
        surface,
        VectorIcon::Plus,
        strings.add_file_label,
        SHELF_ADD_FILE_BUTTON,
        theme,
        false,
    );
    draw_icon_label_pill(
        surface,
        VectorIcon::ModeCpu,
        "ADD APP",
        SHELF_ADD_APP_BUTTON,
        theme,
        picker_open,
    );
    draw_icon_label_pill(
        surface,
        VectorIcon::Copy,
        "PASTE",
        SHELF_PASTE_BUTTON,
        theme,
        false,
    );
    draw_icon_pill(
        surface,
        VectorIcon::Trash,
        SHELF_CLEAR_BUTTON,
        theme,
        false,
        false,
    );

    if picker_open {
        let apps = launch_index();
        let offset = SHELF_APP_SCROLL.load(Ordering::SeqCst).max(0) as usize;
        for (vis, app) in apps.iter().skip(offset).take(6).enumerate() {
            let row_y = 128 + vis as i32 * 22;
            let row_rect = ButtonRect::new(20, row_y, 444, 20);
            let hov = is_cursor_hovering(row_rect);
            surface.fill_rounded_rect_f(
                20.0,
                row_y as f32,
                444.0,
                20.0,
                6.0,
                if hov {
                    theme::Theme::mix_rgb(theme.card_rgb(), theme.accent, 0.22)
                } else {
                    theme.card_rgb()
                },
                if hov { 0.92 } else { 0.72 },
            );
            let app_icon = lookup_app_icon(&app.target);
            draw_shelf_row_icon(
                surface,
                24,
                row_y + 2,
                app_icon.as_ref(),
                VectorIcon::ModeCpu,
                theme,
            );
            surface.fill_rounded_rect_f(
                44.0,
                row_y as f32 + 3.0,
                32.0,
                14.0,
                4.0,
                theme.accent,
                0.24,
            );
            surface.draw_caption_centered(app.kind_badge, 44, row_y + 3, 32, 14, theme.accent);
            surface.draw_caption(
                &truncate_text(&app.title, 40),
                82,
                row_y + 2,
                360,
                theme.text,
            );
        }
        surface.draw_caption(
            "Scroll to browse installed & Store apps · Click any app to pin.",
            20,
            268,
            456,
            theme.muted,
        );
    } else if snaps.shelf_items.is_empty() {
        surface.draw_text(strings.shelf_drop_hint, 20, 148, 456, theme.text, false);
        surface.draw_text(
            "Supports .docx, .pdf, .pptx, .png, .jpg, .mp3, .mp4, folders, .exe & Store apps.",
            20,
            174,
            456,
            theme.muted,
            false,
        );
    } else {
        for (index, item) in snaps.shelf_items.iter().take(MAX_SHELF_ITEMS).enumerate() {
            let row_y = 128 + index as i32 * 22;
            let row_rect = ButtonRect::new(20, row_y, 414, 20);
            let hov = is_cursor_hovering(row_rect);
            surface.fill_rounded_rect_f(
                20.0,
                row_y as f32,
                414.0,
                20.0,
                6.0,
                if hov {
                    theme::Theme::mix_rgb(theme.card_rgb(), theme.accent, 0.22)
                } else {
                    theme.card_rgb()
                },
                if hov { 0.90 } else { 0.72 },
            );
            let (item_icon, fallback_icon) = lookup_shelf_item_icon(item);
            draw_shelf_row_icon(
                surface,
                24,
                row_y + 2,
                item_icon.as_ref(),
                fallback_icon,
                theme,
            );
            surface.fill_rounded_rect_f(
                44.0,
                row_y as f32 + 3.0,
                34.0,
                14.0,
                4.0,
                theme.accent,
                0.24,
            );
            surface.draw_caption_centered(item.kind_badge(), 44, row_y + 3, 34, 14, theme.accent);
            surface.draw_caption(
                &truncate_text(&item.label(), 40),
                84,
                row_y + 2,
                344,
                theme.text,
            );
            draw_icon_pill(
                surface,
                VectorIcon::Close,
                ButtonRect::new(440, row_y, 36, 20),
                theme,
                false,
                false,
            );
        }
    }

    if !picker_open {
        if SHELF_OPEN_ERROR.load(Ordering::SeqCst) {
            surface.draw_caption(
                "Could not open or copy that item.",
                20,
                268,
                456,
                theme.warning,
            );
        } else {
            let mode = if settings.shelf_persist {
                "Saved in shelf.json · Drag out or click to open."
            } else {
                "Memory-only shelf · Drag files out or click to launch."
            };
            surface.draw_caption(mode, 20, 268, 456, theme.muted);
        }
    }
}
