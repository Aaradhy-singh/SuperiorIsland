use super::ExpandedSnapshots;
use super::common::{SparklineSpec, draw_glass_card, render_sparkline};
use crate::render::{DrawSurface, VectorIcon};
use crate::system::BatteryStatus;
use crate::{
    SPARK_CPU, SPARK_GPU, SPARK_NET, format_network_rate, spark_samples, theme, truncate_text,
};

pub(crate) fn paint_system_tab(
    surface: &mut DrawSurface<'_>,
    snaps: &ExpandedSnapshots,
    theme: theme::Theme,
) {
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
        (Some(d), Some(u)) => {
            format!("NET {}/{}", format_network_rate(d), format_network_rate(u))
        }
        _ => "NET  --".to_owned(),
    };

    let cpu_hist = spark_samples(&SPARK_CPU);
    let gpu_hist = spark_samples(&SPARK_GPU);
    let net_hist = spark_samples(&SPARK_NET);

    // Top Row: 3 large visual area-line telemetry cards (CPU, GPU, NET)
    draw_glass_card(surface, 20.0, 90.0, 146.0, 86.0, 11.0, theme);
    surface.draw_icon(VectorIcon::ModeCpu, 34.0, 103.0, 14.0, theme.accent, 1.0);
    surface.draw_text(&cpu_pct, 46, 94, 114, theme.accent, true);
    render_sparkline(
        surface,
        &cpu_hist,
        SparklineSpec {
            x: 26,
            y: 115,
            w: 134,
            h: 55,
            color: theme.accent,
            bg: theme.background,
        },
    );

    draw_glass_card(surface, 175.0, 90.0, 146.0, 86.0, 11.0, theme);
    surface.draw_text(&gpu_pct, 185, 94, 126, theme.warning, true);
    render_sparkline(
        surface,
        &gpu_hist,
        SparklineSpec {
            x: 181,
            y: 115,
            w: 134,
            h: 55,
            color: theme.warning,
            bg: theme.background,
        },
    );

    draw_glass_card(surface, 330.0, 90.0, 146.0, 86.0, 11.0, theme);
    surface.draw_icon(
        VectorIcon::ModeNet,
        344.0,
        103.0,
        14.0,
        theme.secondary,
        1.0,
    );
    surface.draw_text(
        &truncate_text(&net_txt, 17),
        356,
        94,
        114,
        theme.secondary,
        true,
    );
    render_sparkline(
        surface,
        &net_hist,
        SparklineSpec {
            x: 336,
            y: 115,
            w: 134,
            h: 55,
            color: theme.secondary,
            bg: theme.background,
        },
    );

    // Bottom Row: 3 generous visual meter cards (RAM, DISK, BATTERY/POWER)
    let ram_pct = snaps.system.memory_percent.unwrap_or(0).min(100);
    let ram_txt = snaps
        .system
        .memory_percent
        .map(|v| format!("RAM  {v}%"))
        .unwrap_or_else(|| "RAM  --".to_owned());
    draw_glass_card(surface, 20.0, 184.0, 146.0, 92.0, 11.0, theme);
    surface.draw_text(&ram_txt, 30, 194, 126, theme.text, true);
    surface.draw_caption("Active Memory", 30, 214, 126, theme.muted);
    surface.fill_rounded_rect(30, 242, 126, 12, 6.0, theme.background);
    let ram_w = ((126 * ram_pct as i32) / 100).max(if ram_pct > 0 { 8 } else { 0 });
    if ram_w > 0 {
        surface.fill_rounded_rect(30, 242, ram_w, 12, 6.0, theme.accent);
        surface.fill_circle(30.0 + ram_w as f32, 248.0, 4.5, 0xFFFFFF);
    }

    let disk_pct = snaps.system.disk_used_percent.unwrap_or(0).min(100);
    let disk_txt = snaps
        .system
        .disk_used_percent
        .map(|v| format!("DISK  {v}%"))
        .unwrap_or_else(|| "DISK  --".to_owned());
    draw_glass_card(surface, 175.0, 184.0, 146.0, 92.0, 11.0, theme);
    surface.draw_text(&disk_txt, 185, 194, 126, theme.text, true);
    surface.draw_caption("System Storage", 185, 214, 126, theme.muted);
    surface.fill_rounded_rect(185, 242, 126, 12, 6.0, theme.background);
    let disk_w = ((126 * disk_pct as i32) / 100).max(if disk_pct > 0 { 8 } else { 0 });
    if disk_w > 0 {
        surface.fill_rounded_rect(185, 242, disk_w, 12, 6.0, theme.secondary);
        surface.fill_circle(185.0 + disk_w as f32, 248.0, 4.5, 0xFFFFFF);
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
    draw_glass_card(surface, 330.0, 184.0, 146.0, 74.0, 11.0, theme);
    surface.draw_icon(VectorIcon::ModeBattery, 344.0, 203.0, 15.0, bat_col, 1.0);
    surface.draw_text(&bat_txt, 358, 194, 110, theme.text, true);
    surface.draw_caption(bat_sub, 340, 214, 126, theme.muted);
    surface.fill_rounded_rect(340, 236, 126, 12, 6.0, theme.background);
    let bat_w = ((126 * bat_pct as i32) / 100).max(if bat_pct > 0 { 8 } else { 0 });
    if bat_w > 0 {
        surface.fill_rounded_rect(340, 236, bat_w, 12, 6.0, bat_col);
        surface.fill_circle(340.0 + bat_w as f32, 242.0, 4.5, 0xFFFFFF);
    }

    let settings = crate::settings_snapshot().unwrap_or_default();
    let footer = if settings.agents_enabled {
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
    } else if snaps.privacy.camera_active || snaps.privacy.microphone_active {
        "Privacy: Mic/Cam Active".to_owned()
    } else {
        "Privacy: Idle · Enable Agents in Style > Options".to_owned()
    };
    surface.draw_caption(
        &crate::truncate_text(&footer, 62),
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
