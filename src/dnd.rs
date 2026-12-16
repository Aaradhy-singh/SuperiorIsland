use windows::Win32::UI::Shell::{
    QUNS_BUSY, QUNS_PRESENTATION_MODE, QUNS_QUIET_TIME, QUNS_RUNNING_D3D_FULL_SCREEN,
    SHQueryUserNotificationState,
};

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum DndReason {
    None,
    Busy,
    FullscreenD3d,
    Presentation,
    QuietTime,
}

impl DndReason {
    pub fn short_label(self) -> &'static str {
        match self {
            Self::None => "",
            Self::Busy => "DND",
            Self::FullscreenD3d => "GAME",
            Self::Presentation => "PRES",
            Self::QuietTime => "QUIET",
        }
    }
}

#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct DndStatus {
    pub active: bool,
    pub reason: DndReason,
}

/// Maps Windows `QUERY_USER_NOTIFICATION_STATE` code to a normalized DND state.
pub fn dnd_status_from_quns(state_code: i32) -> DndStatus {
    let reason = if state_code == QUNS_BUSY.0 {
        DndReason::Busy
    } else if state_code == QUNS_RUNNING_D3D_FULL_SCREEN.0 {
        DndReason::FullscreenD3d
    } else if state_code == QUNS_PRESENTATION_MODE.0 {
        DndReason::Presentation
    } else if state_code == QUNS_QUIET_TIME.0 {
        DndReason::QuietTime
    } else {
        DndReason::None
    };

    DndStatus {
        active: reason != DndReason::None,
        reason,
    }
}

/// Queries Windows Focus Assist / user notification state without polling overhead.
pub fn query_dnd_status() -> DndStatus {
    match unsafe { SHQueryUserNotificationState() } {
        Ok(state) => dnd_status_from_quns(state.0),
        Err(_) => DndStatus {
            active: false,
            reason: DndReason::None,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::{DndReason, dnd_status_from_quns};

    #[test]
    fn maps_windows_notification_states_cleanly() {
        let idle = dnd_status_from_quns(5); // QUNS_ACCEPTS_NOTIFICATIONS
        assert!(!idle.active);
        assert_eq!(idle.reason, DndReason::None);

        let quiet = dnd_status_from_quns(6); // QUNS_QUIET_TIME
        assert!(quiet.active);
        assert_eq!(quiet.reason, DndReason::QuietTime);
        assert_eq!(quiet.reason.short_label(), "QUIET");

        let pres = dnd_status_from_quns(4); // QUNS_PRESENTATION_MODE
        assert!(pres.active);
        assert_eq!(pres.reason, DndReason::Presentation);
    }
}
