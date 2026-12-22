use super::ExpandedSnapshots;
use super::common::{draw_button, draw_glass_card, draw_icon_pill};
use crate::calendar;
use crate::render::{DrawSurface, VectorIcon};
use crate::settings::Settings;
use crate::weather::WeatherStatus;
use crate::{
    CAL_NEXT_BUTTON, CAL_PREV_BUTTON, CALENDAR_OFFSET_MONTHS, PLAN_WEATHER_CITY_BUTTON,
    PLAN_WEATHER_REFRESH_BUTTON, PLAN_WEATHER_TOGGLE_BUTTON, PLAN_WEATHER_UNIT_BUTTON, i18n, theme,
    truncate_text, weather,
};
use std::sync::atomic::Ordering;

pub(crate) fn paint_plan_tab(
    surface: &mut DrawSurface<'_>,
    settings: &Settings,
    snaps: &ExpandedSnapshots,
    _strings: &i18n::Strings,
    theme: theme::Theme,
) {
    let now = calendar::current_local_datetime();
    let total_months =
        now.year * 12 + (now.month as i32 - 1) + CALENDAR_OFFSET_MONTHS.load(Ordering::SeqCst);
    let view_year = total_months.div_euclid(12);
    let view_month = (total_months.rem_euclid(12) + 1) as u8;
    let empty_task_days = std::collections::HashSet::new();
    let grid = calendar::month_grid(
        view_year,
        view_month,
        (now.year, now.month, now.day),
        settings.first_day_monday,
        &empty_task_days,
    );

    surface.fill_rounded_rect_f(16.0, 88.0, 216.0, 198.0, 12.0, theme.card_rgb(), 0.55);
    draw_icon_pill(
        surface,
        VectorIcon::ChevronLeft,
        CAL_PREV_BUTTON,
        theme,
        false,
        false,
    );
    surface.draw_centered_text(
        &format!("{} {}", calendar::month_full_name(view_month), view_year),
        52,
        92,
        142,
        22,
        theme.text,
    );
    draw_icon_pill(
        surface,
        VectorIcon::ChevronRight,
        CAL_NEXT_BUTTON,
        theme,
        false,
        false,
    );

    for (col, label) in calendar::weekday_headers(settings.first_day_monday)
        .iter()
        .enumerate()
    {
        surface.draw_caption_centered(label, 20 + col as i32 * 29, 122, 28, 16, theme.muted);
    }
    for (idx, cell) in grid.iter().enumerate() {
        let col = (idx % 7) as i32;
        let row = (idx / 7) as i32;
        let cx = 20 + col * 29;
        let cy = 142 + row * 23;
        if cell.is_today {
            surface.fill_rounded_rect(cx, cy, 26, 20, 6.0, theme.accent);
        }
        let fg = if cell.is_today {
            theme::Theme::contrast_fg(theme.accent)
        } else if cell.in_month {
            theme.text
        } else {
            theme.muted
        };
        surface.draw_centered_text(&cell.day.to_string(), cx, cy, 26, 20, fg);
    }

    draw_glass_card(surface, 240.0, 88.0, 236.0, 198.0, 12.0, theme);
    surface.draw_icon(
        VectorIcon::ModeWeather,
        256.0,
        104.0,
        16.5,
        theme.accent,
        1.0,
    );
    surface.draw_text("Time & Weather", 271, 94, 158, theme.accent, true);
    draw_button(
        surface,
        if settings.weather_fahrenheit {
            "F"
        } else {
            "C"
        },
        PLAN_WEATHER_UNIT_BUTTON,
        theme,
        false,
    );

    let clock_str = calendar::format_clock(now, settings.clock_24h, false);
    let date_str = calendar::format_short_date(now);
    surface.draw_text(
        &format!("{clock_str}  ·  {date_str}"),
        248,
        124,
        220,
        theme.text,
        true,
    );

    if !settings.weather_enabled {
        surface.draw_caption(
            "Weather is off by default (opt-in).",
            248,
            148,
            220,
            theme.muted,
        );
        draw_button(
            surface,
            "ENABLE WEATHER",
            PLAN_WEATHER_TOGGLE_BUTTON,
            theme,
            true,
        );
    } else {
        match snaps.weather.status {
            WeatherStatus::Ready => {
                let temp =
                    weather::format_temperature(snaps.weather.temp_c, settings.weather_fahrenheit);
                let feels = weather::format_temperature(
                    snaps.weather.feels_like_c,
                    settings.weather_fahrenheit,
                );
                surface.draw_text(
                    &format!("{temp}  ·  {}", snaps.weather.condition),
                    248,
                    154,
                    220,
                    theme.accent,
                    true,
                );
                surface.draw_caption(
                    &format!(
                        "Feels {feels}  ·  Hum {}%  ·  {:.0} km/h",
                        snaps.weather.humidity_pct, snaps.weather.wind_kmh
                    ),
                    248,
                    182,
                    220,
                    theme.muted,
                );
            }
            WeatherStatus::Loading => {
                surface.draw_text("Updating forecast...", 248, 160, 220, theme.muted, false);
            }
            WeatherStatus::NeedsCity => {
                surface.draw_text("Pick a city below", 248, 160, 220, theme.muted, false);
            }
            WeatherStatus::Unavailable | WeatherStatus::Disabled => {
                surface.draw_text("Weather unavailable", 248, 160, 220, theme.warning, false);
            }
        }
        let city_lbl = if settings.weather_city.trim().is_empty() {
            "SET CITY".to_owned()
        } else {
            truncate_text(&settings.weather_city, 16)
        };
        draw_button(surface, &city_lbl, PLAN_WEATHER_CITY_BUTTON, theme, false);
        draw_icon_pill(
            surface,
            VectorIcon::Refresh,
            PLAN_WEATHER_REFRESH_BUTTON,
            theme,
            false,
            false,
        );
    }
}
