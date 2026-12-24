use std::collections::VecDeque;
#[cfg(target_os = "linux")]
use std::sync::atomic::AtomicU64;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use superior_core::models::{AppNotification, NotificationAccess};

#[cfg(target_os = "linux")]
const MAX_PENDING_NOTIFICATIONS: usize = 16;

/// Removes simple Pango/HTML markup tags (`<b>`, `<i>`, `<a href=...>`) and decodes
/// common XML entities from freedesktop `org.freedesktop.Notifications` strings.
pub fn strip_basic_pango_markup(input: &str) -> String {
    let mut plain = String::with_capacity(input.len());
    let mut in_tag = false;
    for ch in input.chars() {
        match ch {
            '<' => in_tag = true,
            '>' => in_tag = false,
            _ if !in_tag => plain.push(ch),
            _ => {}
        }
    }
    plain
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'")
        .replace("&apos;", "'")
}

/// Converts a freedesktop `org.freedesktop.Notifications.Notify` payload into an `AppNotification`.
/// Self-notifications emitted by `SuperiorIsland` are filtered out cleanly.
pub fn parse_notify_payload(
    id: u64,
    app_name: &str,
    _app_icon: &str,
    summary: &str,
    body: &str,
) -> Option<AppNotification> {
    let app = app_name.trim();
    if app.eq_ignore_ascii_case("SuperiorIsland") {
        return None;
    }
    let title = strip_basic_pango_markup(summary).trim().to_owned();
    let clean_body = strip_basic_pango_markup(body).trim().to_owned();
    if app.is_empty() && title.is_empty() && clean_body.is_empty() {
        return None;
    }
    Some(AppNotification {
        id,
        app: if app.is_empty() {
            "App".to_owned()
        } else {
            app.to_owned()
        },
        title,
        body: clean_body,
    })
}

/// Passive D-Bus `BecomeMonitor` client that observes session-bus notification calls
/// on Linux when explicitly enabled by the user.
pub struct LinuxNotificationClient {
    enabled: Arc<AtomicBool>,
    #[cfg(target_os = "linux")]
    started: AtomicBool,
    access: Arc<Mutex<NotificationAccess>>,
    incoming: Arc<Mutex<VecDeque<AppNotification>>>,
    #[cfg(target_os = "linux")]
    next_id: Arc<AtomicU64>,
    #[cfg(target_os = "linux")]
    wake_cb: Arc<dyn Fn() + Send + Sync>,
}

impl LinuxNotificationClient {
    pub fn start(initial_enabled: bool, wake: impl Fn() + Send + Sync + 'static) -> Self {
        #[cfg(not(target_os = "linux"))]
        let _ = (&wake, MAX_PENDING_HINT);
        let client = Self {
            enabled: Arc::new(AtomicBool::new(initial_enabled)),
            #[cfg(target_os = "linux")]
            started: AtomicBool::new(false),
            access: Arc::new(Mutex::new(if initial_enabled {
                NotificationAccess::Allowed
            } else {
                NotificationAccess::Disabled
            })),
            incoming: Arc::new(Mutex::new(VecDeque::new())),
            #[cfg(target_os = "linux")]
            next_id: Arc::new(AtomicU64::new(1)),
            #[cfg(target_os = "linux")]
            wake_cb: Arc::new(wake),
        };
        if initial_enabled {
            client.ensure_monitor_started();
        }
        client
    }

    pub fn set_enabled(&self, enabled: bool) {
        self.enabled.store(enabled, Ordering::SeqCst);
        if !enabled {
            if let Ok(mut guard) = self.access.lock() {
                *guard = NotificationAccess::Disabled;
            }
            if let Ok(mut q) = self.incoming.lock() {
                q.clear();
            }
            return;
        }
        if let Ok(mut guard) = self.access.lock()
            && *guard == NotificationAccess::Disabled
        {
            *guard = NotificationAccess::Allowed;
        }
        self.ensure_monitor_started();
    }

    pub fn access(&self) -> NotificationAccess {
        self.access
            .lock()
            .map(|g| *g)
            .unwrap_or(NotificationAccess::Unavailable)
    }

    pub fn drain_incoming(&self) -> Vec<AppNotification> {
        self.incoming
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }

    #[cfg(not(target_os = "linux"))]
    fn ensure_monitor_started(&self) {}

    #[cfg(target_os = "linux")]
    fn ensure_monitor_started(&self) {
        if self.started.swap(true, Ordering::SeqCst) {
            return;
        }
        let enabled = Arc::clone(&self.enabled);
        let access = Arc::clone(&self.access);
        let incoming = Arc::clone(&self.incoming);
        let next_id = Arc::clone(&self.next_id);
        let wake = Arc::clone(&self.wake_cb);

        let _ = std::thread::Builder::new()
            .name("superior-dbus-notif".to_owned())
            .spawn(move || {
                type NotifyArgs = (
                    String,
                    u32,
                    String,
                    String,
                    String,
                    Vec<String>,
                    std::collections::HashMap<String, zbus::zvariant::OwnedValue>,
                    i32,
                );

                let set_access = |slot: &Arc<Mutex<NotificationAccess>>,
                                  val: NotificationAccess| {
                    if let Ok(mut g) = slot.lock() {
                        *g = val;
                    }
                };

                let Ok(conn) = zbus::blocking::Connection::session() else {
                    set_access(&access, NotificationAccess::Unavailable);
                    wake();
                    return;
                };
                let Ok(rule) = zbus::MatchRule::builder()
                    .msg_type(zbus::message::Type::MethodCall)
                    .interface("org.freedesktop.Notifications")
                    .and_then(|b| b.member("Notify"))
                    .map(|b| b.build())
                else {
                    set_access(&access, NotificationAccess::Unavailable);
                    wake();
                    return;
                };

                let monitor_ok = zbus::blocking::fdo::MonitoringProxy::new(&conn)
                    .is_ok_and(|proxy| proxy.become_monitor(&[rule], 0).is_ok());
                if !monitor_ok {
                    set_access(&access, NotificationAccess::PermissionDenied);
                    wake();
                    return;
                }

                if enabled.load(Ordering::SeqCst) {
                    set_access(&access, NotificationAccess::Allowed);
                    wake();
                }

                for msg in zbus::blocking::MessageIterator::from(&conn) {
                    let Ok(msg) = msg else {
                        break;
                    };
                    if !enabled.load(Ordering::SeqCst) {
                        continue;
                    }
                    if let Ok((
                        app_name,
                        replaces_id,
                        app_icon,
                        summary,
                        body,
                        _actions,
                        _hints,
                        _timeout,
                    )) = msg.body().deserialize::<NotifyArgs>()
                    {
                        let id = if replaces_id != 0 {
                            replaces_id as u64
                        } else {
                            next_id.fetch_add(1, Ordering::Relaxed)
                        };
                        if let Some(notif) =
                            parse_notify_payload(id, &app_name, &app_icon, &summary, &body)
                        {
                            if let Ok(mut queue) = incoming.lock() {
                                if queue.len() >= MAX_PENDING_NOTIFICATIONS {
                                    queue.pop_front();
                                }
                                queue.push_back(notif);
                            }
                            wake();
                        }
                    }
                }
            });
    }
}

#[cfg(not(target_os = "linux"))]
const MAX_PENDING_HINT: usize = 0;

/// Checks whether session D-Bus notification monitoring (`BecomeMonitor`) is permitted.
#[cfg(target_os = "linux")]
pub fn probe_dbus_monitor_access() -> NotificationAccess {
    let Ok(conn) = zbus::blocking::Connection::session() else {
        return NotificationAccess::Unavailable;
    };
    let Ok(rule) = zbus::MatchRule::builder()
        .msg_type(zbus::message::Type::MethodCall)
        .interface("org.freedesktop.Notifications")
        .and_then(|b| b.member("Notify"))
        .map(|b| b.build())
    else {
        return NotificationAccess::Unavailable;
    };
    match zbus::blocking::fdo::MonitoringProxy::new(&conn) {
        Ok(proxy) => {
            if proxy.become_monitor(&[rule], 0).is_ok() {
                NotificationAccess::Allowed
            } else {
                NotificationAccess::PermissionDenied
            }
        }
        Err(_) => NotificationAccess::Unavailable,
    }
}

#[cfg(not(target_os = "linux"))]
pub fn probe_dbus_monitor_access() -> NotificationAccess {
    NotificationAccess::Unavailable
}

#[cfg(test)]
mod tests {
    use super::{parse_notify_payload, strip_basic_pango_markup};

    #[test]
    fn dbus_notify_parser_strips_markup_and_filters_self_notifications() {
        assert_eq!(
            strip_basic_pango_markup("<b>New message</b> from &lt;Alex&gt; &amp; Co"),
            "New message from <Alex> & Co"
        );
        assert!(parse_notify_payload(1, "SuperiorIsland", "", "Timer", "Done").is_none());

        let parsed = parse_notify_payload(
            9,
            "WhatsApp",
            "",
            "Aaradhy",
            "<i>Running 5 mins late</i> &amp; omw",
        )
        .expect("external app notification should parse");
        assert_eq!(parsed.id, 9);
        assert_eq!(parsed.app, "WhatsApp");
        assert_eq!(parsed.title, "Aaradhy");
        assert_eq!(parsed.body, "Running 5 mins late & omw");
    }
}
