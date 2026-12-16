use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession, GlobalSystemMediaTransportControlsSessionManager,
    GlobalSystemMediaTransportControlsSessionPlaybackStatus,
};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::Result;

const PLAYING_STATUS: i32 = 4;
const PAUSED_STATUS: i32 = 5;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum Availability {
    NoSession,
    Ready,
    Unavailable,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum PlaybackState {
    Playing,
    Paused,
    Stopped,
    Unknown,
}

impl PlaybackState {
    fn from_status(status: GlobalSystemMediaTransportControlsSessionPlaybackStatus) -> Self {
        Self::from_status_code(status.0)
    }

    fn from_status_code(status: i32) -> Self {
        match status {
            PLAYING_STATUS => Self::Playing,
            PAUSED_STATUS => Self::Paused,
            0..=3 => Self::Stopped,
            _ => Self::Unknown,
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct MediaSnapshot {
    pub availability: Availability,
    pub playback: PlaybackState,
    pub title: String,
    pub artist: String,
}

impl MediaSnapshot {
    pub fn no_session() -> Self {
        Self {
            availability: Availability::NoSession,
            playback: PlaybackState::Unknown,
            title: String::new(),
            artist: String::new(),
        }
    }

    fn unavailable() -> Self {
        Self {
            availability: Availability::Unavailable,
            ..Self::no_session()
        }
    }
}

#[derive(Clone, Copy)]
pub enum TransportAction {
    Previous,
    TogglePlayback,
    Next,
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum ToggleCommand {
    Play,
    Pause,
}

fn toggle_command(playback: PlaybackState) -> ToggleCommand {
    if playback == PlaybackState::Playing {
        ToggleCommand::Pause
    } else {
        ToggleCommand::Play
    }
}

enum WorkerCommand {
    Refresh,
    Transport(TransportAction),
    Shutdown,
}

pub struct MediaClient {
    sender: Sender<WorkerCommand>,
    snapshot: Arc<Mutex<MediaSnapshot>>,
    refresh_queued: Arc<AtomicBool>,
}

impl MediaClient {
    pub fn start_with_notify(notify_hwnd: isize, notify_message: u32) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let snapshot = Arc::new(Mutex::new(MediaSnapshot::no_session()));
        let refresh_queued = Arc::new(AtomicBool::new(false));
        let worker_snapshot = Arc::clone(&snapshot);
        let worker_refresh_queued = Arc::clone(&refresh_queued);

        let worker = crate::modules::spawn_isolated_worker(
            "media",
            "superior-media",
            notify_hwnd,
            notify_message,
            move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if let Err(error) = initialized.ok() {
                    eprintln!("Could not initialize the media worker COM apartment: {error}");
                    publish_and_notify(
                        &worker_snapshot,
                        MediaSnapshot::unavailable(),
                        notify_hwnd,
                        notify_message,
                    );
                    return;
                }

                match GlobalSystemMediaTransportControlsSessionManager::RequestAsync()
                    .and_then(|operation| operation.get())
                {
                    Ok(manager) => {
                        while let Ok(command) = receiver.recv() {
                            match command {
                                WorkerCommand::Refresh => {
                                    worker_refresh_queued.store(false, Ordering::SeqCst);
                                    publish_and_notify(
                                        &worker_snapshot,
                                        read_snapshot(&manager),
                                        notify_hwnd,
                                        notify_message,
                                    );
                                }
                                WorkerCommand::Transport(action) => {
                                    match send_transport(&manager, action) {
                                        Ok(Some(false)) => {
                                            eprintln!(
                                                "The active media session rejected a transport action."
                                            );
                                            publish_and_notify(
                                                &worker_snapshot,
                                                read_snapshot(&manager),
                                                notify_hwnd,
                                                notify_message,
                                            );
                                        }
                                        Ok(_) => publish_and_notify(
                                            &worker_snapshot,
                                            read_snapshot(&manager),
                                            notify_hwnd,
                                            notify_message,
                                        ),
                                        Err(error) => {
                                            eprintln!("Media transport command failed: {error}");
                                            publish_and_notify(
                                                &worker_snapshot,
                                                MediaSnapshot::unavailable(),
                                                notify_hwnd,
                                                notify_message,
                                            );
                                        }
                                    }
                                }
                                WorkerCommand::Shutdown => break,
                            }
                        }
                    }
                    Err(error) => {
                        eprintln!("Could not connect to Windows media sessions: {error}");
                        publish_and_notify(
                            &worker_snapshot,
                            MediaSnapshot::unavailable(),
                            notify_hwnd,
                            notify_message,
                        );
                    }
                }

                unsafe { CoUninitialize() };
            },
        );

        (
            Self {
                sender,
                snapshot,
                refresh_queued,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> MediaSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn refresh(&self) {
        if self
            .refresh_queued
            .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
            .is_ok()
            && self.sender.send(WorkerCommand::Refresh).is_err()
        {
            self.refresh_queued.store(false, Ordering::SeqCst);
            self.mark_unavailable();
        }
    }

    pub fn transport(&self, action: TransportAction) {
        if self.sender.send(WorkerCommand::Transport(action)).is_err() {
            self.mark_unavailable();
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }

    fn mark_unavailable(&self) {
        let _ =
            crate::modules::publish_if_changed(&self.snapshot, MediaSnapshot::unavailable(), 0, 0);
    }
}

fn publish_and_notify(
    snapshot: &Mutex<MediaSnapshot>,
    next: MediaSnapshot,
    notify_hwnd: isize,
    notify_message: u32,
) {
    crate::modules::publish_if_changed(snapshot, next, notify_hwnd, notify_message);
}

fn read_snapshot(manager: &GlobalSystemMediaTransportControlsSessionManager) -> MediaSnapshot {
    let session = match manager.GetCurrentSession() {
        Ok(session) => session,
        Err(_) => return MediaSnapshot::no_session(),
    };
    snapshot_for_session(&session)
}

fn snapshot_for_session(session: &GlobalSystemMediaTransportControlsSession) -> MediaSnapshot {
    let properties = match session
        .TryGetMediaPropertiesAsync()
        .and_then(|operation| operation.get())
    {
        Ok(properties) => properties,
        Err(error) => {
            eprintln!("Could not read current media metadata: {error}");
            return MediaSnapshot {
                availability: Availability::Ready,
                playback: playback_state(session),
                title: String::new(),
                artist: String::new(),
            };
        }
    };
    let artist = properties
        .Artist()
        .map(|artist| artist.to_string_lossy())
        .unwrap_or_default();
    let artist = if artist.is_empty() {
        properties
            .AlbumArtist()
            .map(|artist| artist.to_string_lossy())
            .unwrap_or_default()
    } else {
        artist
    };

    MediaSnapshot {
        availability: Availability::Ready,
        playback: playback_state(session),
        title: properties
            .Title()
            .map(|title| title.to_string_lossy())
            .unwrap_or_default(),
        artist,
    }
}

fn playback_state(session: &GlobalSystemMediaTransportControlsSession) -> PlaybackState {
    session
        .GetPlaybackInfo()
        .and_then(|info| info.PlaybackStatus())
        .map(PlaybackState::from_status)
        .unwrap_or(PlaybackState::Unknown)
}

fn send_transport(
    manager: &GlobalSystemMediaTransportControlsSessionManager,
    action: TransportAction,
) -> Result<Option<bool>> {
    let session = match manager.GetCurrentSession() {
        Ok(session) => session,
        Err(_) => return Ok(None),
    };
    let operation = match action {
        TransportAction::Previous => session.TrySkipPreviousAsync()?,
        TransportAction::Next => session.TrySkipNextAsync()?,
        TransportAction::TogglePlayback => match toggle_command(playback_state(&session)) {
            ToggleCommand::Pause => session.TryPauseAsync()?,
            ToggleCommand::Play => session.TryPlayAsync()?,
        },
    };
    operation.get().map(Some)
}

#[cfg(test)]
mod tests {
    use super::{Availability, MediaSnapshot, PlaybackState, ToggleCommand, toggle_command};

    #[test]
    fn playback_status_codes_map_to_safe_ui_states() {
        assert_eq!(PlaybackState::from_status_code(4), PlaybackState::Playing);
        assert_eq!(PlaybackState::from_status_code(5), PlaybackState::Paused);
        assert_eq!(PlaybackState::from_status_code(3), PlaybackState::Stopped);
        assert_eq!(PlaybackState::from_status_code(99), PlaybackState::Unknown);
    }

    #[test]
    fn no_session_has_explicit_empty_metadata() {
        let snapshot = MediaSnapshot::no_session();
        assert_eq!(snapshot.availability, Availability::NoSession);
        assert_eq!(snapshot.playback, PlaybackState::Unknown);
        assert!(snapshot.title.is_empty());
        assert!(snapshot.artist.is_empty());
    }

    #[test]
    fn unavailable_provider_does_not_masquerade_as_a_session() {
        let snapshot = MediaSnapshot::unavailable();
        assert_eq!(snapshot.availability, Availability::Unavailable);
        assert!(snapshot.title.is_empty());
        assert!(snapshot.artist.is_empty());
    }

    #[test]
    fn toggle_command_pauses_only_a_playing_session() {
        assert_eq!(toggle_command(PlaybackState::Playing), ToggleCommand::Pause);
        assert_eq!(toggle_command(PlaybackState::Paused), ToggleCommand::Play);
        assert_eq!(toggle_command(PlaybackState::Unknown), ToggleCommand::Play);
    }
}
