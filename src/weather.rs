use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};
pub use superior_core::weather::{
    GeoCache, WeatherSnapshot, WeatherStatus, fetch_weather_with, format_temperature,
};

const REFRESH_INTERVAL: Duration = Duration::from_secs(20 * 60);

enum WorkerCommand {
    Configure { enabled: bool, city: String },
    RefreshNow,
    Shutdown,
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
                    let next =
                        fetch_weather_with(&city, &mut geo_cache, crate::net::https_get_json);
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
