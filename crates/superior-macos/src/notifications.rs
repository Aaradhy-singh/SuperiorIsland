use superior_core::models::{AppNotification, NotificationAccess};

/// Queries notification access on macOS.
///
/// Apple does not expose a public, non-scraping API for reading third-party
/// Notification Center alerts (`UNUserNotificationCenter` only manages this app's
/// own notifications; external reading requires Accessibility UI scraping or
/// private TCC-protected databases). When opted in, SuperiorIsland honestly
/// reports `NotificationAccess::Unavailable` instead of scraping.
pub fn poll_macos_notification_access(enabled: bool) -> NotificationAccess {
    if !enabled {
        NotificationAccess::Disabled
    } else {
        NotificationAccess::Unavailable
    }
}

/// Builds an in-island phone-style banner for SuperiorIsland's own internal alerts
/// (timers, Pomodoro transitions, screenshots, color picks, and OCR results).
pub fn internal_banner(app: &str, title: &str, body: &str) -> AppNotification {
    AppNotification {
        id: 0,
        app: app.to_owned(),
        title: title.to_owned(),
        body: body.to_owned(),
    }
}

/// Returns the user-facing pill notice shown when toggling incoming app
/// notifications on macOS.
pub fn access_explanation_banner() -> AppNotification {
    internal_banner(
        "Notifications",
        "Not Available on macOS",
        "macOS blocks reading other apps",
    )
}

#[cfg(test)]
mod tests {
    use super::{access_explanation_banner, internal_banner, poll_macos_notification_access};
    use superior_core::models::NotificationAccess;

    #[test]
    fn macos_notification_access_is_honestly_unavailable_without_scraping() {
        assert_eq!(
            poll_macos_notification_access(false),
            NotificationAccess::Disabled
        );
        assert_eq!(
            poll_macos_notification_access(true),
            NotificationAccess::Unavailable
        );

        let info = access_explanation_banner();
        assert_eq!(info.app, "Notifications");
        assert!(info.body.contains("macOS blocks"));

        let timer = internal_banner("Timer", "Countdown Complete", "Done");
        assert_eq!(timer.banner_title(), "Timer · Countdown Complete");
        assert_eq!(timer.banner_subtitle(), "Done");
    }
}
