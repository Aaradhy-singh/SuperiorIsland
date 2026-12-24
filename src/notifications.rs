use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use windows::UI::Notifications::Management::{
    UserNotificationListener, UserNotificationListenerAccessStatus,
};
use windows::UI::Notifications::{KnownNotificationBindings, NotificationKinds};
use windows::Win32::Foundation::ERROR_INSUFFICIENT_BUFFER;
use windows::Win32::Storage::Packaging::Appx::GetCurrentPackageFullName;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx, CoUninitialize};
use windows::core::PWSTR;

const MAX_NOTIFICATIONS: usize = 4;

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum NotificationAccess {
    Disabled,
    RequiresPackageIdentity,
    PermissionDenied,
    Allowed,
    Unavailable,
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct AppNotification {
    pub id: u32,
    pub app: String,
    pub title: String,
    pub body: String,
}

impl AppNotification {
    pub fn banner_title(&self) -> String {
        let app = self.app.trim();
        let title = self.title.trim();
        let body = self.body.trim();
        if !app.is_empty() && !title.is_empty() && !body.is_empty() {
            format!("{app} · {title}")
        } else if !app.is_empty() {
            app.to_owned()
        } else if !title.is_empty() {
            title.to_owned()
        } else {
            "Notification".to_owned()
        }
    }

    pub fn banner_subtitle(&self) -> String {
        let body = self.body.trim();
        if !body.is_empty() {
            body.to_owned()
        } else {
            self.title.trim().to_owned()
        }
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct NotificationSnapshot {
    pub enabled: bool,
    pub access: NotificationAccess,
    pub items: Vec<AppNotification>,
}

impl Default for NotificationSnapshot {
    fn default() -> Self {
        Self {
            enabled: false,
            access: NotificationAccess::Disabled,
            items: Vec::new(),
        }
    }
}

enum WorkerCommand {
    SetEnabled(bool),
    Refresh,
    Shutdown,
}

pub struct NotificationClient {
    sender: Sender<WorkerCommand>,
    enabled: Arc<AtomicBool>,
    snapshot: Arc<Mutex<NotificationSnapshot>>,
}

impl NotificationClient {
    pub fn start_with_notify(
        enabled: bool,
        notify_hwnd: isize,
        notify_message: u32,
    ) -> (Self, JoinHandle<()>) {
        let (sender, receiver) = mpsc::channel();
        let enabled_flag = Arc::new(AtomicBool::new(enabled));
        let initial_access = if !enabled {
            NotificationAccess::Disabled
        } else if !has_package_identity() {
            NotificationAccess::RequiresPackageIdentity
        } else {
            NotificationAccess::Unavailable
        };
        let snapshot = Arc::new(Mutex::new(NotificationSnapshot {
            enabled,
            access: initial_access,
            items: Vec::new(),
        }));
        let worker_enabled = Arc::clone(&enabled_flag);
        let worker_snapshot = Arc::clone(&snapshot);

        let worker = crate::modules::spawn_isolated_worker(
            "notifications",
            "superior-notifications",
            notify_hwnd,
            notify_message,
            move || {
                let initialized = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
                if initialized.is_err() {
                    return;
                }
                if worker_enabled.load(Ordering::SeqCst) {
                    let next = poll_notifications(true);
                    crate::modules::publish_if_changed(
                        &worker_snapshot,
                        next,
                        notify_hwnd,
                        notify_message,
                    );
                }

                loop {
                    let poll_now = worker_enabled.load(Ordering::SeqCst) && has_package_identity();
                    let next_cmd = if poll_now {
                        match receiver.recv_timeout(std::time::Duration::from_millis(1200)) {
                            Ok(command) => Some(command),
                            Err(mpsc::RecvTimeoutError::Timeout) => None,
                            Err(mpsc::RecvTimeoutError::Disconnected) => break,
                        }
                    } else {
                        match receiver.recv() {
                            Ok(command) => Some(command),
                            Err(_) => break,
                        }
                    };
                    match next_cmd {
                        Some(WorkerCommand::SetEnabled(next_enabled)) => {
                            worker_enabled.store(next_enabled, Ordering::SeqCst);
                            let next = poll_notifications(next_enabled);
                            crate::modules::publish_if_changed(
                                &worker_snapshot,
                                next,
                                notify_hwnd,
                                notify_message,
                            );
                        }
                        Some(WorkerCommand::Refresh) | None => {
                            if worker_enabled.load(Ordering::SeqCst) {
                                let next = poll_notifications(true);
                                crate::modules::publish_if_changed(
                                    &worker_snapshot,
                                    next,
                                    notify_hwnd,
                                    notify_message,
                                );
                            }
                        }
                        Some(WorkerCommand::Shutdown) => break,
                    }
                }
                unsafe { CoUninitialize() };
            },
        );

        (
            Self {
                sender,
                enabled: enabled_flag,
                snapshot,
            },
            worker,
        )
    }

    pub fn snapshot(&self) -> NotificationSnapshot {
        self.snapshot
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner())
            .clone()
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        let _ = self.sender.send(WorkerCommand::SetEnabled(enabled));
    }

    pub fn refresh(&self) {
        if self.enabled.load(Ordering::SeqCst) {
            let _ = self.sender.send(WorkerCommand::Refresh);
        }
    }

    pub fn shutdown(&self) {
        let _ = self.sender.send(WorkerCommand::Shutdown);
    }
}

pub fn has_package_identity() -> bool {
    let mut len = 0u32;
    let status = unsafe { GetCurrentPackageFullName(&mut len, PWSTR::null()) };
    status == ERROR_INSUFFICIENT_BUFFER && len > 0
}

fn poll_notifications(enabled: bool) -> NotificationSnapshot {
    if !enabled {
        return NotificationSnapshot::default();
    }
    if !has_package_identity() {
        return NotificationSnapshot {
            enabled: true,
            access: NotificationAccess::RequiresPackageIdentity,
            items: Vec::new(),
        };
    }

    let Ok(listener) = UserNotificationListener::Current() else {
        return NotificationSnapshot {
            enabled: true,
            access: NotificationAccess::Unavailable,
            items: Vec::new(),
        };
    };

    let status = match listener.GetAccessStatus() {
        Ok(UserNotificationListenerAccessStatus::Unspecified) => listener
            .RequestAccessAsync()
            .and_then(|op| op.get())
            .unwrap_or(UserNotificationListenerAccessStatus::Denied),
        Ok(status) => status,
        Err(_) => {
            return NotificationSnapshot {
                enabled: true,
                access: NotificationAccess::Unavailable,
                items: Vec::new(),
            };
        }
    };

    if status != UserNotificationListenerAccessStatus::Allowed {
        return NotificationSnapshot {
            enabled: true,
            access: NotificationAccess::PermissionDenied,
            items: Vec::new(),
        };
    }

    let Ok(list) = listener
        .GetNotificationsAsync(NotificationKinds::Toast)
        .and_then(|op| op.get())
    else {
        return NotificationSnapshot {
            enabled: true,
            access: NotificationAccess::Allowed,
            items: Vec::new(),
        };
    };

    let mut items = Vec::new();
    let toast_binding = KnownNotificationBindings::ToastGeneric().ok();
    let count = list.Size().unwrap_or(0);
    for index in (0..count).rev().take(MAX_NOTIFICATIONS) {
        let Ok(item) = list.GetAt(index) else {
            continue;
        };
        let id = item.Id().unwrap_or(0);
        let app = item
            .AppInfo()
            .and_then(|info| info.DisplayInfo())
            .and_then(|display| display.DisplayName())
            .map(|name| name.to_string_lossy())
            .unwrap_or_else(|_| "App".to_owned());
        let text_elements = toast_binding.as_ref().and_then(|binding_name| {
            item.Notification()
                .ok()?
                .Visual()
                .ok()?
                .GetBinding(binding_name)
                .ok()?
                .GetTextElements()
                .ok()
        });
        let read_line = |line_idx: u32| -> String {
            text_elements
                .as_ref()
                .and_then(|elems| elems.GetAt(line_idx).ok())
                .and_then(|el| el.Text().ok())
                .map(|text| text.to_string_lossy())
                .unwrap_or_default()
        };
        let title = read_line(0);
        let body_line1 = read_line(1);
        let body_line2 = read_line(2);
        let body = match (body_line1.trim().is_empty(), body_line2.trim().is_empty()) {
            (false, false) => format!("{} {}", body_line1.trim(), body_line2.trim()),
            (false, true) => body_line1.trim().to_owned(),
            (true, false) => body_line2.trim().to_owned(),
            (true, true) => String::new(),
        };
        if !title.is_empty() || !body.is_empty() {
            items.push(AppNotification {
                id,
                app,
                title,
                body,
            });
        }
    }

    NotificationSnapshot {
        enabled: true,
        access: NotificationAccess::Allowed,
        items,
    }
}

#[cfg(test)]
mod tests {
    use super::{
        NotificationAccess, NotificationSnapshot, has_package_identity, poll_notifications,
    };

    #[test]
    fn disabled_notification_listener_stays_empty() {
        let snap = poll_notifications(false);
        assert_eq!(snap, NotificationSnapshot::default());
        assert_eq!(snap.access, NotificationAccess::Disabled);
    }

    #[test]
    fn unpackaged_binary_reports_requires_package_identity_without_scraping() {
        if !has_package_identity() {
            let snap = poll_notifications(true);
            assert!(snap.enabled);
            assert_eq!(snap.access, NotificationAccess::RequiresPackageIdentity);
            assert!(snap.items.is_empty());
        }
    }

    #[test]
    fn notification_banner_formatting_combines_app_title_and_body() {
        let full = super::AppNotification {
            id: 42,
            app: "WhatsApp".into(),
            title: "Aaradhy".into(),
            body: "On my way".into(),
        };
        assert_eq!(full.banner_title(), "WhatsApp · Aaradhy");
        assert_eq!(full.banner_subtitle(), "On my way");

        let title_only = super::AppNotification {
            id: 43,
            app: "System Settings".into(),
            title: "Restart required".into(),
            body: String::new(),
        };
        assert_eq!(title_only.banner_title(), "System Settings");
        assert_eq!(title_only.banner_subtitle(), "Restart required");
    }
}
