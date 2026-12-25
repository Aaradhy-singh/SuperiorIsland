pub use superior_core::lyrics::*;

use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;

#[derive(Clone, Debug, Eq, PartialEq)]
struct FetchRequest {
    enabled: bool,
    title: String,
    artist: String,
    album: String,
    duration_ms: u64,
    cache_max_mb: u32,
    force: bool,
}

enum WorkerCommand {
    Request(FetchRequest),
    SetDisabled,
    Shutdown,
}

/// Non-blocking Windows lyrics client backed by an isolated worker thread,
/// querying `lrclib.net` via WinHTTP and maintaining a bounded local disk cache.
pub struct LyricsClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<LyricsSnapshot>>,
}

impl LyricsClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(LyricsSnapshot::default()));
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "lyrics",
            "superior-lyrics",
            notify_hwnd,
            notify_message,
            move || {
                let mut last_fetched_key = String::new();
                while let Ok(cmd) = receiver.recv() {
                    match cmd {
                        WorkerCommand::SetDisabled => {
                            last_fetched_key.clear();
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                LyricsSnapshot {
                                    status: LyricsStatus::Disabled,
                                    status_note: "Lyrics off (enable in Style > Options)"
                                        .to_owned(),
                                    ..LyricsSnapshot::default()
                                },
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Request(mut req) => {
                            while let Ok(newer) = receiver.try_recv() {
                                match newer {
                                    WorkerCommand::Request(r) => req = r,
                                    WorkerCommand::SetDisabled => {
                                        last_fetched_key.clear();
                                        crate::modules::publish_if_changed(
                                            &worker_snapshot,
                                            LyricsSnapshot {
                                                status: LyricsStatus::Disabled,
                                                status_note:
                                                    "Lyrics off (enable in Style > Options)"
                                                        .to_owned(),
                                                ..LyricsSnapshot::default()
                                            },
                                            notify_hwnd,
                                            notify_message,
                                        );
                                        continue;
                                    }
                                    WorkerCommand::Shutdown => return,
                                }
                            }
                            if !req.enabled {
                                last_fetched_key.clear();
                                crate::modules::publish_if_changed(
                                    &worker_snapshot,
                                    LyricsSnapshot {
                                        status: LyricsStatus::Disabled,
                                        status_note: "Lyrics off (enable in Style > Options)"
                                            .to_owned(),
                                        ..LyricsSnapshot::default()
                                    },
                                    notify_hwnd,
                                    notify_message,
                                );
                                continue;
                            }
                            let key =
                                track_key(&req.title, &req.artist, &req.album, req.duration_ms);
                            if !req.force && key == last_fetched_key {
                                continue;
                            }
                            if req.title.trim().is_empty() {
                                last_fetched_key.clear();
                                crate::modules::publish_if_changed(
                                    &worker_snapshot,
                                    LyricsSnapshot {
                                        status: LyricsStatus::Unavailable,
                                        status_note: "Play a track to fetch lyrics".to_owned(),
                                        ..LyricsSnapshot::default()
                                    },
                                    notify_hwnd,
                                    notify_message,
                                );
                                continue;
                            }
                            last_fetched_key = key.clone();
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                LyricsSnapshot {
                                    track_key: key,
                                    status: LyricsStatus::Loading,
                                    status_note: "Fetching lyrics from lrclib.net...".to_owned(),
                                    ..LyricsSnapshot::default()
                                },
                                notify_hwnd,
                                notify_message,
                            );
                            let root = cache_dir();
                            let result = fetch_lyrics_with(
                                true,
                                &req.title,
                                &req.artist,
                                &req.album,
                                req.duration_ms,
                                req.cache_max_mb,
                                &root,
                                |path_and_query| {
                                    crate::net::https_get_json("lrclib.net", path_and_query)
                                },
                            );
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                result,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        WorkerCommand::Shutdown => break,
                    }
                }
            },
        );

        (Self { sender, snapshot }, worker)
    }

    pub fn snapshot(&self) -> LyricsSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    #[allow(clippy::too_many_arguments)]
    pub fn request_for_track(
        &self,
        enabled: bool,
        title: &str,
        artist: &str,
        album: &str,
        duration_ms: u64,
        cache_max_mb: u32,
        force: bool,
    ) {
        if !enabled {
            let _ = self.sender.send(WorkerCommand::SetDisabled);
            return;
        }
        let _ = self.sender.send(WorkerCommand::Request(FetchRequest {
            enabled,
            title: title.to_owned(),
            artist: artist.to_owned(),
            album: album.to_owned(),
            duration_ms,
            cache_max_mb,
            force,
        }));
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}
