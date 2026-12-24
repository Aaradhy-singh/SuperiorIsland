pub use superior_core::weather::build_open_meteo_url;
use superior_core::weather::{GeoCache, WeatherSnapshot, WeatherStatus, fetch_weather_with};

#[cfg(target_os = "macos")]
const MAX_RESPONSE_BYTES: usize = 512 * 1024;

#[cfg(target_os = "macos")]
pub fn https_get_json(host: &str, path: &str) -> Option<String> {
    let url = build_open_meteo_url(host, path)?;
    let out = std::process::Command::new("/usr/bin/curl")
        .args(["-fsSL", "--max-time", "6", "--max-filesize", "524288", &url])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() > MAX_RESPONSE_BYTES {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(not(target_os = "macos"))]
pub fn https_get_json(_host: &str, _path: &str) -> Option<String> {
    None
}

pub fn fetch_weather(
    city: &str,
    enabled: bool,
    geo_cache: &mut Option<GeoCache>,
) -> WeatherSnapshot {
    if !enabled {
        return WeatherSnapshot {
            status: WeatherStatus::Disabled,
            ..WeatherSnapshot::default()
        };
    }
    let clean = city.trim();
    if clean.is_empty() {
        return WeatherSnapshot {
            status: WeatherStatus::NeedsCity,
            ..WeatherSnapshot::default()
        };
    }
    fetch_weather_with(clean, geo_cache, https_get_json)
}
