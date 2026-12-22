use super::common::draw_button;
use crate::lookup::{LookupClient, LookupStatus};
use crate::render::{DrawSurface, RectStrokeSpec, VectorIcon};
use crate::search_targets;
use crate::tools::{convert_text_query, evaluate_expression, format_calc_result};
use crate::{
    ButtonRect, LOOKUP, LOOKUP_CLEAR_BUTTON, LOOKUP_CLOSE_BUTTON, LOOKUP_INPUT,
    LOOKUP_SEARCH_BUTTON, i18n, launch_index, theme, truncate_text,
};
use std::sync::Mutex;

pub(crate) fn paint_lookup_overlay(
    surface: &mut DrawSurface<'_>,
    theme: theme::Theme,
    strings: &i18n::Strings,
) {
    surface.fill_circle_alpha(24.0, 26.0, 9.0, theme.accent, 0.18);
    surface.draw_icon(VectorIcon::Search, 24.0, 26.0, 10.5, theme.accent, 1.0);
    surface.draw_text("Quick Lookup", 40, 14, 240, theme.accent, true);
    draw_button(surface, strings.hide, LOOKUP_CLOSE_BUTTON, theme, false);
    surface.fill_rounded_rect(20, 52, 366, 30, 8.0, theme.background);
    surface.draw_rounded_rect(RectStrokeSpec {
        x: 20,
        y: 52,
        width: 366,
        height: 30,
        radius: 8.0,
        stroke_width: 1.0,
        rgb: theme.accent,
    });
    let input = LOOKUP_INPUT
        .get_or_init(|| Mutex::new(String::new()))
        .lock()
        .unwrap_or_else(|p| p.into_inner())
        .clone();
    let display = if input.is_empty() {
        "Word, =calc, >app, or @city London".to_owned()
    } else {
        format!("{input}_")
    };
    surface.draw_text(
        &truncate_text(&display, 46),
        28,
        58,
        350,
        if input.is_empty() {
            theme.muted
        } else {
            theme.text
        },
        false,
    );
    draw_button(surface, "RUN", LOOKUP_SEARCH_BUTTON, theme, true);

    if let Some(expr) = input.strip_prefix('=') {
        let trimmed = expr.trim();
        surface.draw_text(
            "Calculator & Converter (=)",
            20,
            92,
            380,
            theme.accent,
            true,
        );
        let preview = if trimmed.is_empty() {
            "Examples: =200+10%, =1250*15%, =2^10, =100 km to mi".to_owned()
        } else if let Some(conv) = convert_text_query(trimmed) {
            conv
        } else {
            match evaluate_expression(trimmed) {
                Ok(val) => format!("= {}", format_calc_result(val)),
                Err(err) => err,
            }
        };
        surface.fill_rounded_rect(20, 118, 456, 68, 10.0, theme.background);
        surface.draw_text(&truncate_text(&preview, 54), 32, 140, 432, theme.text, true);
        surface.draw_text(
            "Press Enter to copy result & open Calculator.",
            20,
            198,
            456,
            theme.muted,
            false,
        );
        return;
    }

    if let Some(app_q) = input.strip_prefix('>') {
        surface.draw_text(
            "Apps & Settings Launcher (>)",
            20,
            92,
            380,
            theme.accent,
            true,
        );
        let matches = search_targets(launch_index(), app_q, 4);
        if matches.is_empty() {
            surface.draw_text(
                "No Start Menu app or setting matched.",
                20,
                122,
                456,
                theme.muted,
                false,
            );
        } else {
            for (idx, item) in matches.iter().enumerate() {
                let ry = 114 + idx as i32 * 26;
                draw_button(
                    surface,
                    &truncate_text(&format!("[{}] {}", item.kind_badge, item.title), 38),
                    ButtonRect::new(20, ry, 326, 22),
                    theme,
                    idx == 0,
                );
                draw_button(
                    surface,
                    "PIN",
                    ButtonRect::new(352, ry, 124, 22),
                    theme,
                    false,
                );
            }
            surface.draw_text(
                "Enter launches top match · PIN adds to File Shelf",
                20,
                228,
                456,
                theme.muted,
                false,
            );
        }
        return;
    }

    let snap = LOOKUP.get().map(LookupClient::snapshot).unwrap_or_default();
    match snap.status {
        LookupStatus::Idle => {
            surface.draw_text(
                "Recent Lookups (Memory Only)",
                20,
                92,
                320,
                theme.muted,
                true,
            );
            draw_button(surface, strings.clear, LOOKUP_CLEAR_BUTTON, theme, false);
            if snap.recent.is_empty() {
                surface.draw_text(
                    "Type word (Dict/Wiki), =math, >app, or @city London.",
                    20,
                    128,
                    456,
                    theme.text,
                    false,
                );
            } else {
                for (idx, item) in snap.recent.iter().enumerate() {
                    let row_y = 114 + idx as i32 * 22;
                    draw_button(
                        surface,
                        &truncate_text(
                            &format!("{} ({}) - {}", item.title, item.source, item.definition),
                            58,
                        ),
                        ButtonRect::new(20, row_y, 456, 20),
                        theme,
                        false,
                    );
                }
            }
        }
        LookupStatus::Loading => {
            surface.draw_text(
                &format!("Searching for \"{}\"...", snap.query),
                20,
                118,
                456,
                theme.text,
                false,
            );
        }
        LookupStatus::Found => {
            surface.draw_text(
                &truncate_text(&format!("{} [{}]", snap.title, snap.source), 48),
                20,
                94,
                456,
                theme.accent,
                true,
            );
            if !snap.subtitle.is_empty() {
                surface.draw_text(
                    &truncate_text(&snap.subtitle, 58),
                    20,
                    114,
                    456,
                    theme.muted,
                    false,
                );
            }
            surface.fill_rounded_rect(20, 138, 456, 84, 8.0, theme.background);
            let chars: Vec<char> = snap.definition.chars().collect();
            let line1: String = chars.iter().take(62).collect();
            let line2: String = chars.iter().skip(62).take(62).collect();
            let line3: String = chars.iter().skip(124).take(62).collect();
            surface.draw_text(&line1, 28, 144, 440, theme.text, false);
            if !line2.is_empty() {
                surface.draw_text(&line2, 28, 165, 440, theme.text, false);
            }
            if !line3.is_empty() {
                surface.draw_text(&truncate_text(&line3, 58), 28, 186, 440, theme.text, false);
            }
            if !snap.example.is_empty() {
                surface.draw_text(
                    &truncate_text(&format!("Ex: {}", snap.example), 62),
                    20,
                    232,
                    456,
                    theme.muted,
                    false,
                );
            }
        }
        LookupStatus::NotFound => {
            surface.draw_text(
                &format!("No dictionary or Wikipedia match for \"{}\".", snap.query),
                20,
                118,
                456,
                theme.warning,
                false,
            );
        }
    }
}
