use std::collections::VecDeque;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

/// User-triggered actions emitted by the Linux `StatusNotifierItem` tray icon.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TrayCommand {
    ToggleVisible,
    ToggleExpand,
    Quit,
}

/// Builds a 32x32 big-endian ARGB32 icon matching the SuperiorIsland Horizon Pill mark.
pub fn build_argb32_tray_pixmap() -> (i32, i32, Vec<u8>) {
    const SIZE: i32 = 32;
    let mut data = vec![0u8; (SIZE * SIZE * 4) as usize];
    for y in 0..SIZE {
        for x in 0..SIZE {
            let fx = (x as f32 + 0.5) / SIZE as f32;
            let fy = (y as f32 + 0.5) / SIZE as f32;
            let dx = (fx - 0.5).abs() - 0.34;
            let dy = (fy - 0.5).abs() - 0.34;
            let dist = dx.max(0.0).hypot(dy.max(0.0)) + dx.max(dy).min(0.0) - 0.12;
            let alpha = if dist <= 0.0 {
                255
            } else if dist < 0.04 {
                ((1.0 - dist / 0.04) * 255.0) as u8
            } else {
                0
            };

            let idx = ((y * SIZE + x) * 4) as usize;
            if alpha == 0 {
                continue;
            }

            // Soft cyan-violet aurora underglow inside dark obsidian squircle.
            let glow_cyan = (1.0 - ((fx - 0.36).hypot(fy - 0.62) * 2.1)).clamp(0.0, 1.0);
            let glow_violet = (1.0 - ((fx - 0.66).hypot(fy - 0.58) * 2.1)).clamp(0.0, 1.0);
            let mut r = (14.0 + glow_cyan * 30.0 + glow_violet * 95.0) as u8;
            let mut g = (17.0 + glow_cyan * 110.0 + glow_violet * 45.0) as u8;
            let mut b = (25.0 + glow_cyan * 135.0 + glow_violet * 145.0) as u8;

            // Centered obsidian pill cutout + subtle top rim highlight.
            let pdx = (fx - 0.5).abs() - 0.17;
            let pdy = (fy - 0.5).abs();
            let pill_dist = pdx.max(0.0).hypot(pdy) - 0.115;
            if pill_dist <= 0.0 {
                r = 6;
                g = 8;
                b = 12;
            } else if pill_dist <= 0.032 {
                r = r.saturating_add(48);
                g = g.saturating_add(54);
                b = b.saturating_add(64);
            }

            // StatusNotifierItem expects network byte order (A, R, G, B).
            data[idx] = alpha;
            data[idx + 1] = r;
            data[idx + 2] = g;
            data[idx + 3] = b;
        }
    }
    (SIZE, SIZE, data)
}

#[cfg(target_os = "linux")]
type SniPixmap = (i32, i32, Vec<u8>);
#[cfg(target_os = "linux")]
type SniToolTip = (String, Vec<SniPixmap>, String, String);

#[cfg(target_os = "linux")]
struct StatusNotifierItem {
    queue: Arc<Mutex<VecDeque<TrayCommand>>>,
    wake_cb: Arc<dyn Fn() + Send + Sync>,
    pixmap: SniPixmap,
}

#[cfg(target_os = "linux")]
impl StatusNotifierItem {
    fn push(&self, cmd: TrayCommand) {
        if let Ok(mut q) = self.queue.lock() {
            q.push_back(cmd);
        }
        (self.wake_cb)();
    }
}

#[cfg(target_os = "linux")]
#[zbus::interface(name = "org.kde.StatusNotifierItem")]
impl StatusNotifierItem {
    fn activate(&self, _x: i32, _y: i32) {
        self.push(TrayCommand::ToggleVisible);
    }

    fn secondary_activate(&self, _x: i32, _y: i32) {
        self.push(TrayCommand::ToggleExpand);
    }

    fn context_menu(&self, _x: i32, _y: i32) {
        self.push(TrayCommand::ToggleVisible);
    }

    fn scroll(&self, _delta: i32, _orientation: &str) {}

    #[zbus(property)]
    fn category(&self) -> &str {
        "ApplicationStatus"
    }

    #[zbus(property)]
    fn id(&self) -> &str {
        "superior-island"
    }

    #[zbus(property)]
    fn title(&self) -> &str {
        "SuperiorIsland"
    }

    #[zbus(property)]
    fn status(&self) -> &str {
        "Active"
    }

    #[zbus(property)]
    fn icon_name(&self) -> &str {
        "preferences-desktop-display"
    }

    #[zbus(property)]
    fn icon_pixmap(&self) -> Vec<SniPixmap> {
        vec![self.pixmap.clone()]
    }

    #[zbus(property)]
    fn tool_tip(&self) -> SniToolTip {
        (
            "preferences-desktop-display".to_owned(),
            Vec::new(),
            "SuperiorIsland".to_owned(),
            "Click: show/hide • Middle-click: expand/collapse".to_owned(),
        )
    }

    #[zbus(property)]
    fn item_is_menu(&self) -> bool {
        false
    }
}

/// Pure-Rust `org.kde.StatusNotifierItem` D-Bus tray client (no GTK/C dependencies).
pub struct LinuxTrayClient {
    queue: Arc<Mutex<VecDeque<TrayCommand>>>,
    shutdown: Arc<AtomicBool>,
}

impl Drop for LinuxTrayClient {
    fn drop(&mut self) {
        self.shutdown.store(true, Ordering::SeqCst);
    }
}

impl LinuxTrayClient {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        let shutdown = Arc::new(AtomicBool::new(false));
        #[cfg(not(target_os = "linux"))]
        let _ = wake;

        #[cfg(target_os = "linux")]
        {
            let worker_queue = Arc::clone(&queue);
            let worker_shutdown = Arc::clone(&shutdown);
            let wake_cb: Arc<dyn Fn() + Send + Sync> = Arc::new(wake);
            let _ = std::thread::Builder::new()
                .name("superior-linux-sni".to_owned())
                .spawn(move || {
                    let pid = std::process::id();
                    let bus_name = format!("org.kde.StatusNotifierItem-{pid}-1");
                    let item = StatusNotifierItem {
                        queue: worker_queue,
                        wake_cb,
                        pixmap: build_argb32_tray_pixmap(),
                    };
                    let Ok(builder) = zbus::blocking::connection::Builder::session() else {
                        return;
                    };
                    let Ok(builder) = builder.name(bus_name.as_str()) else {
                        return;
                    };
                    let Ok(builder) = builder.serve_at("/StatusNotifierItem", item) else {
                        return;
                    };
                    let Ok(conn) = builder.build() else {
                        return;
                    };
                    let _ = conn.call_method(
                        Some("org.kde.StatusNotifierWatcher"),
                        "/StatusNotifierWatcher",
                        Some("org.kde.StatusNotifierWatcher"),
                        "RegisterStatusNotifierItem",
                        &(bus_name.as_str(),),
                    );
                    while !worker_shutdown.load(Ordering::SeqCst) {
                        std::thread::sleep(std::time::Duration::from_millis(500));
                    }
                    drop(conn);
                });
        }

        Self { queue, shutdown }
    }

    pub fn drain_commands(&self) -> Vec<TrayCommand> {
        self.queue
            .lock()
            .map(|mut q| q.drain(..).collect())
            .unwrap_or_default()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn argb32_tray_pixmap_has_expected_dimensions_and_alpha() {
        let (w, h, bytes) = build_argb32_tray_pixmap();
        assert_eq!((w, h), (32, 32));
        assert_eq!(bytes.len(), 32 * 32 * 4);
        // Corner pixel should be transparent; center pixel should be opaque dark pill.
        assert_eq!(bytes[0], 0);
        let center = ((16 * 32 + 16) * 4) as usize;
        assert_eq!(bytes[center], 255);
    }
}
