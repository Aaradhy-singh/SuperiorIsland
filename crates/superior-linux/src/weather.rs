use superior_core::weather::{GeoCache, WeatherSnapshot, WeatherStatus, fetch_weather_with};

const ALLOWED_HOSTS: &[&str] = &["geocoding-api.open-meteo.com", "api.open-meteo.com"];
const MAX_RESPONSE_BYTES: usize = 512 * 1024;

pub fn build_open_meteo_url(host: &str, path: &str) -> Option<String> {
    if !ALLOWED_HOSTS.contains(&host)
        || !path.starts_with('/')
        || path.contains('\r')
        || path.contains('\n')
    {
        return None;
    }
    Some(format!("https://{host}{path}"))
}

#[cfg(target_os = "linux")]
pub fn https_get_json(host: &str, path: &str) -> Option<String> {
    let url = build_open_meteo_url(host, path)?;
    let out = std::process::Command::new("curl")
        .args(["-fsSL", "--max-time", "6", "--max-filesize", "524288", &url])
        .output()
        .ok()?;
    if !out.status.success() || out.stdout.len() > MAX_RESPONSE_BYTES {
        return None;
    }
    String::from_utf8(out.stdout).ok()
}

#[cfg(not(target_os = "linux"))]
pub fn https_get_json(_host: &str, _path: &str) -> Option<String> {
    let _ = MAX_RESPONSE_BYTES;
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

#[cfg(test)]
mod tests {
    use super::build_open_meteo_url;

    #[test]
    fn url_builder_restricts_to_open_meteo_hosts() {
        assert_eq!(
            build_open_meteo_url("api.open-meteo.com", "/v1/forecast?latitude=1").as_deref(),
            Some("https://api.open-meteo.com/v1/forecast?latitude=1")
        );
        assert!(build_open_meteo_url("evil.example.com", "/v1/forecast").is_none());
        assert!(build_open_meteo_url("api.open-meteo.com", "http://bad").is_none());
    }
}
