use serde_json::Value;
use std::fmt::Write as _;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum WeatherStatus {
    Disabled,
    NeedsCity,
    Loading,
    Ready,
    Unavailable,
}

#[derive(Clone, Debug, PartialEq)]
pub struct WeatherSnapshot {
    pub status: WeatherStatus,
    pub city: String,
    pub temp_c: f32,
    pub feels_like_c: f32,
    pub humidity_pct: u8,
    pub wind_kmh: f32,
    pub weather_code: u16,
    pub condition: String,
}

impl Default for WeatherSnapshot {
    fn default() -> Self {
        Self {
            status: WeatherStatus::Disabled,
            city: String::new(),
            temp_c: 0.0,
            feels_like_c: 0.0,
            humidity_pct: 0,
            wind_kmh: 0.0,
            weather_code: 0,
            condition: String::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct GeoCache {
    pub query: String,
    pub resolved_name: String,
    pub lat: f64,
    pub lon: f64,
}

pub fn format_temperature(temp_c: f32, fahrenheit: bool) -> String {
    if fahrenheit {
        let f = (temp_c * 9.0 / 5.0 + 32.0).round() as i32;
        format!("{f}°F")
    } else {
        let c = temp_c.round() as i32;
        format!("{c}°C")
    }
}

pub fn condition_label(code: u16) -> &'static str {
    match code {
        0 => "Clear",
        1 => "Mostly Clear",
        2 => "Partly Cloudy",
        3 => "Overcast",
        45 | 48 => "Fog",
        51..=57 => "Drizzle",
        61..=67 | 80..=82 => "Rain",
        71..=77 | 85 | 86 => "Snow",
        95..=99 => "Thunderstorm",
        _ => "Cloudy",
    }
}

const ALLOWED_OPEN_METEO_HOSTS: &[&str] = &["geocoding-api.open-meteo.com", "api.open-meteo.com"];

pub fn build_open_meteo_url(host: &str, path: &str) -> Option<String> {
    if !ALLOWED_OPEN_METEO_HOSTS.contains(&host)
        || !path.starts_with('/')
        || path.contains('\r')
        || path.contains('\n')
    {
        return None;
    }
    Some(format!("https://{host}{path}"))
}

pub fn url_encode(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for byte in value.as_bytes() {
        match *byte {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                out.push(*byte as char);
            }
            b' ' => out.push_str("%20"),
            other => {
                out.push('%');
                let _ = write!(&mut out, "{other:02X}");
            }
        }
    }
    out
}

pub fn parse_geocode_json(raw: &str) -> Option<(String, f64, f64)> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let first = val.get("results")?.as_array()?.first()?;
    let name = first.get("name")?.as_str()?.trim().to_string();
    let lat = first.get("latitude")?.as_f64()?;
    let lon = first.get("longitude")?.as_f64()?;
    if name.is_empty() {
        return None;
    }
    Some((name, lat, lon))
}

pub fn parse_forecast_json(raw: &str, city: &str) -> Option<WeatherSnapshot> {
    let val: Value = serde_json::from_str(raw).ok()?;
    let cur = val.get("current")?;
    let temp_c = cur.get("temperature_2m")?.as_f64()? as f32;
    let feels_like_c = cur
        .get("apparent_temperature")
        .and_then(Value::as_f64)
        .unwrap_or(temp_c as f64) as f32;
    let humidity_pct = cur
        .get("relative_humidity_2m")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .clamp(0.0, 100.0)
        .round() as u8;
    let wind_kmh = cur
        .get("wind_speed_10m")
        .and_then(Value::as_f64)
        .unwrap_or(0.0)
        .max(0.0) as f32;
    let weather_code = cur
        .get("weather_code")
        .and_then(Value::as_u64)
        .unwrap_or(0)
        .min(u16::MAX as u64) as u16;

    Some(WeatherSnapshot {
        status: WeatherStatus::Ready,
        city: city.to_string(),
        temp_c,
        feels_like_c,
        humidity_pct,
        wind_kmh,
        weather_code,
        condition: condition_label(weather_code).to_string(),
    })
}

pub fn unavailable_for(city: &str) -> WeatherSnapshot {
    WeatherSnapshot {
        status: WeatherStatus::Unavailable,
        city: city.to_string(),
        ..WeatherSnapshot::default()
    }
}

pub fn fetch_weather_with<F>(
    city: &str,
    geo_cache: &mut Option<GeoCache>,
    mut https_get: F,
) -> WeatherSnapshot
where
    F: FnMut(&str, &str) -> Option<String>,
{
    let resolved = if let Some(cached) = geo_cache.as_ref().filter(|g| g.query == city) {
        (cached.resolved_name.clone(), cached.lat, cached.lon)
    } else {
        let geo_path = format!(
            "/v1/search?name={}&count=1&language=en&format=json",
            url_encode(city)
        );
        let Some(geo_raw) = https_get("geocoding-api.open-meteo.com", &geo_path) else {
            return unavailable_for(city);
        };
        let Some((name, lat, lon)) = parse_geocode_json(&geo_raw) else {
            return unavailable_for(city);
        };
        *geo_cache = Some(GeoCache {
            query: city.to_string(),
            resolved_name: name.clone(),
            lat,
            lon,
        });
        (name, lat, lon)
    };

    let forecast_path = format!(
        "/v1/forecast?latitude={:.4}&longitude={:.4}&current=temperature_2m,apparent_temperature,relative_humidity_2m,wind_speed_10m,weather_code&timezone=auto",
        resolved.1, resolved.2
    );
    let Some(forecast_raw) = https_get("api.open-meteo.com", &forecast_path) else {
        return unavailable_for(&resolved.0);
    };
    parse_forecast_json(&forecast_raw, &resolved.0).unwrap_or_else(|| unavailable_for(&resolved.0))
}

#[cfg(test)]
mod tests {
    use super::{
        WeatherStatus, condition_label, fetch_weather_with, format_temperature,
        parse_forecast_json, parse_geocode_json, url_encode,
    };

    #[test]
    fn geocode_and_forecast_json_parse_cleanly() {
        let geo = r#"{"results":[{"name":"Tokyo","latitude":35.6895,"longitude":139.6917}]}"#;
        let (name, lat, lon) = parse_geocode_json(geo).expect("geocode");
        assert_eq!(name, "Tokyo");
        assert!((lat - 35.6895).abs() < 0.001);
        assert!((lon - 139.6917).abs() < 0.001);

        let forecast = r#"{"current":{"temperature_2m":21.6,"apparent_temperature":20.4,"relative_humidity_2m":64,"wind_speed_10m":11.2,"weather_code":2}}"#;
        let snap = parse_forecast_json(forecast, &name).expect("forecast");
        assert_eq!(snap.status, WeatherStatus::Ready);
        assert_eq!(snap.condition, "Partly Cloudy");
        assert_eq!(snap.humidity_pct, 64);
        assert_eq!(format_temperature(snap.temp_c, false), "22°C");
        assert_eq!(format_temperature(snap.temp_c, true), "71°F");
    }

    #[test]
    fn empty_or_malformed_json_degrades_safely() {
        assert!(parse_geocode_json("{}").is_none());
        assert!(parse_forecast_json("not-json", "Seattle").is_none());
        assert_eq!(condition_label(95), "Thunderstorm");
        assert_eq!(condition_label(73), "Snow");
    }

    #[test]
    fn url_encode_escapes_spaces_and_symbols() {
        assert_eq!(url_encode("New York & Co"), "New%20York%20%26%20Co");
        assert_eq!(url_encode("hello_world-1.2"), "hello_world-1.2");
    }

    #[test]
    fn fetch_weather_caches_geocode_across_refreshes() {
        let mut cache = None;
        let mut calls = 0usize;
        let snap = fetch_weather_with("London", &mut cache, |host, _path| {
            calls += 1;
            if host == "geocoding-api.open-meteo.com" {
                Some(
                    r#"{"results":[{"name":"London","latitude":51.5072,"longitude":-0.1276}]}"#
                        .into(),
                )
            } else {
                Some(r#"{"current":{"temperature_2m":14.0,"apparent_temperature":13.0,"relative_humidity_2m":72,"wind_speed_10m":9.5,"weather_code":1}}"#.into())
            }
        });
        assert_eq!(snap.status, WeatherStatus::Ready);
        assert_eq!(calls, 2);

        let snap2 = fetch_weather_with("London", &mut cache, |host, _path| {
            calls += 1;
            assert_eq!(host, "api.open-meteo.com");
            Some(r#"{"current":{"temperature_2m":15.0,"apparent_temperature":14.0,"relative_humidity_2m":70,"wind_speed_10m":8.0,"weather_code":0}}"#.into())
        });
        assert_eq!(snap2.condition, "Clear");
        assert_eq!(calls, 3);
    }
}
