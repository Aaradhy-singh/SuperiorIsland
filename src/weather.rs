use serde_json::Value;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

const REFRESH_INTERVAL: Duration = Duration::from_secs(20 * 60);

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

enum WorkerCommand {
    Configure { enabled: bool, city: String },
    RefreshNow,
    Shutdown,
}

struct GeoCache {
    query: String,
    resolved_name: String,
    lat: f64,
    lon: f64,
}

pub struct WeatherClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<WeatherSnapshot>>,
}

impl WeatherClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(WeatherSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "weather",
            "superior-weather",
            notify_hwnd,
            notify_message,
            move || {
                let mut enabled = false;
                let mut city = String::new();
                let mut geo_cache: Option<GeoCache> = None;
                let mut last_fetch: Option<Instant> = None;

                loop {
                    let cmd = if enabled && !city.trim().is_empty() {
                        match receiver.recv_timeout(Duration::from_secs(60)) {
                            Ok(cmd) => Some(cmd),
                            Err(RecvTimeoutError::Timeout) => None,
                            Err(RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match receiver.recv() {
                            Ok(cmd) => Some(cmd),
                            Err(_) => break,
                        }
                    };

                    let mut force_fetch = false;
                    if let Some(cmd) = cmd {
                        match cmd {
                            WorkerCommand::Configure {
                                enabled: next_en,
                                city: next_city,
                            } => {
                                let cleaned = next_city.trim().to_string();
                                if next_en != enabled || cleaned != city {
                                    enabled = next_en;
                                    city = cleaned;
                                    if geo_cache.as_ref().is_some_and(|g| g.query != city) {
                                        geo_cache = None;
                                    }
                                    last_fetch = None;
                                    force_fetch = true;
                                }
                            }
                            WorkerCommand::RefreshNow => {
                                force_fetch = true;
                            }
                            WorkerCommand::Shutdown => break,
                        }
                    }

                    if !enabled {
                        crate::modules::publish_if_changed(
                            &worker_snapshot,
                            WeatherSnapshot {
                                status: WeatherStatus::Disabled,
                                ..WeatherSnapshot::default()
                            },
                            notify_hwnd,
                            notify_message,
                        );
                        continue;
                    }

                    if city.is_empty() {
                        crate::modules::publish_if_changed(
                            &worker_snapshot,
                            WeatherSnapshot {
                                status: WeatherStatus::NeedsCity,
                                ..WeatherSnapshot::default()
                            },
                            notify_hwnd,
                            notify_message,
                        );
                        continue;
                    }

                    let due =
                        force_fetch || last_fetch.is_none_or(|ts| ts.elapsed() >= REFRESH_INTERVAL);
                    if !due {
                        continue;
                    }

                    crate::modules::publish_if_changed(
                        &worker_snapshot,
                        WeatherSnapshot {
                            status: WeatherStatus::Loading,
                            city: city.clone(),
                            ..WeatherSnapshot::default()
                        },
                        notify_hwnd,
                        notify_message,
                    );

                    last_fetch = Some(Instant::now());
                    let next = fetch_weather(&city, &mut geo_cache);
                    crate::modules::publish_if_changed(
                        &worker_snapshot,
                        next,
                        notify_hwnd,
                        notify_message,
                    );
                }
            },
        );

        (Self { sender, snapshot }, worker)
    }

    pub fn configure(&self, enabled: bool, city: &str) {
        let _ = self.sender.send(WorkerCommand::Configure {
            enabled,
            city: city.to_string(),
        });
    }

    pub fn refresh_now(&self) {
        let _ = self.sender.send(WorkerCommand::RefreshNow);
    }

    pub fn snapshot(&self) -> WeatherSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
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

fn fetch_weather(city: &str, geo_cache: &mut Option<GeoCache>) -> WeatherSnapshot {
    let resolved = if let Some(cached) = geo_cache.as_ref().filter(|g| g.query == city) {
        (cached.resolved_name.clone(), cached.lat, cached.lon)
    } else {
        let geo_path = format!(
            "/v1/search?name={}&count=1&language=en&format=json",
            crate::net::url_encode(city)
        );
        let Some(geo_raw) = crate::net::https_get_json("geocoding-api.open-meteo.com", &geo_path)
        else {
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
    let Some(forecast_raw) = crate::net::https_get_json("api.open-meteo.com", &forecast_path)
    else {
        return unavailable_for(&resolved.0);
    };
    parse_forecast_json(&forecast_raw, &resolved.0).unwrap_or_else(|| unavailable_for(&resolved.0))
}

fn unavailable_for(city: &str) -> WeatherSnapshot {
    WeatherSnapshot {
        status: WeatherStatus::Unavailable,
        city: city.to_string(),
        ..WeatherSnapshot::default()
    }
}

#[cfg(test)]
mod tests {
    use super::{
        WeatherStatus, condition_label, format_temperature, parse_forecast_json, parse_geocode_json,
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
}
