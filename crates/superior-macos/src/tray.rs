use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

/// User-triggered actions emitted by the macOS `NSStatusItem` menu bar item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MacTrayCommand {
    ToggleVisible,
    ToggleExpand,
    ToggleWater,
    Quit,
}

#[cfg(target_os = "macos")]
mod imp {
    use super::MacTrayCommand;
    use objc2::rc::Retained;
    use objc2::runtime::AnyObject;
    use objc2::{ClassType, DeclaredClass, declare_class, msg_send_id, mutability, sel};
    use objc2_app_kit::{NSImage, NSMenu, NSMenuItem, NSStatusBar, NSStatusItem};
    use objc2_foundation::{MainThreadMarker, NSObject, NSObjectProtocol, NSString};
    use std::collections::VecDeque;
    use std::sync::{Arc, Mutex};

    #[derive(Clone)]
    struct Ivars {
        queue: Arc<Mutex<VecDeque<MacTrayCommand>>>,
        wake_cb: Arc<dyn Fn() + Send + Sync>,
    }

    declare_class!(
        struct MacTrayTarget;

        unsafe impl ClassType for MacTrayTarget {
            type Super = NSObject;
            type Mutability = mutability::InteriorMutable;
            const NAME: &'static str = "SuperiorIslandMacTrayTarget";
        }

        impl DeclaredClass for MacTrayTarget {
            type Ivars = Ivars;
        }

        unsafe impl MacTrayTarget {
            #[method(onToggleVisible:)]
            fn on_toggle_visible(&self, _sender: Option<&AnyObject>) {
                self.push(MacTrayCommand::ToggleVisible);
            }

            #[method(onToggleExpand:)]
            fn on_toggle_expand(&self, _sender: Option<&AnyObject>) {
                self.push(MacTrayCommand::ToggleExpand);
            }

            #[method(onToggleWater:)]
            fn on_toggle_water(&self, _sender: Option<&AnyObject>) {
                self.push(MacTrayCommand::ToggleWater);
            }

            #[method(onQuit:)]
            fn on_quit(&self, _sender: Option<&AnyObject>) {
                self.push(MacTrayCommand::Quit);
            }
        }

        unsafe impl NSObjectProtocol for MacTrayTarget {}
    );

    impl MacTrayTarget {
        fn new(
            queue: Arc<Mutex<VecDeque<MacTrayCommand>>>,
            wake_cb: Arc<dyn Fn() + Send + Sync>,
        ) -> Retained<Self> {
            let this = Self::alloc().set_ivars(Ivars { queue, wake_cb });
            unsafe { msg_send_id![super(this), init] }
        }

        fn push(&self, cmd: MacTrayCommand) {
            if let Ok(mut q) = self.ivars().queue.lock() {
                q.push_back(cmd);
            }
            (self.ivars().wake_cb)();
        }
    }

    pub struct PlatformTray {
        status_item: Retained<NSStatusItem>,
        _menu: Retained<NSMenu>,
        _target: Retained<MacTrayTarget>,
    }

    impl Drop for PlatformTray {
        fn drop(&mut self) {
            unsafe {
                let bar = NSStatusBar::systemStatusBar();
                bar.removeStatusItem(&self.status_item);
            }
        }
    }

    impl PlatformTray {
        pub fn start(
            mtm: MainThreadMarker,
            queue: Arc<Mutex<VecDeque<MacTrayCommand>>>,
            wake_cb: Arc<dyn Fn() + Send + Sync>,
        ) -> Self {
            unsafe {
                let target = MacTrayTarget::new(queue, wake_cb);
                let target_obj: &AnyObject = &*((&*target as *const MacTrayTarget).cast());
                let bar = NSStatusBar::systemStatusBar();
                let status_item = bar.statusItemWithLength(-1.0);
                if let Some(btn) = status_item.button(mtm) {
                    let sym_name = NSString::from_str("capsule.fill");
                    let acc = NSString::from_str("SuperiorIsland");
                    if let Some(img) = NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        &sym_name,
                        Some(&acc),
                    ) {
                        img.setTemplate(true);
                        btn.setImage(Some(&img));
                    } else {
                        btn.setTitle(&NSString::from_str("◐"));
                    }
                    btn.setToolTip(Some(&acc));
                }

                let menu =
                    NSMenu::initWithTitle(mtm.alloc(), &NSString::from_str("SuperiorIsland"));
                let empty = NSString::from_str("");

                let add_item = |label: &str, sel: objc2::runtime::Sel| {
                    let item = NSMenuItem::initWithTitle_action_keyEquivalent(
                        mtm.alloc(),
                        &NSString::from_str(label),
                        Some(sel),
                        &empty,
                    );
                    item.setTarget(Some(target_obj));
                    menu.addItem(&item);
                };

                add_item("Show / Hide SuperiorIsland", sel!(onToggleVisible:));
                add_item("Expand / Collapse Panel", sel!(onToggleExpand:));
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                add_item("Toggle Water Reminder", sel!(onToggleWater:));
                menu.addItem(&NSMenuItem::separatorItem(mtm));
                add_item("Quit SuperiorIsland", sel!(onQuit:));

                status_item.setMenu(Some(&menu));
                Self {
                    status_item,
                    _menu: menu,
                    _target: target,
                }
            }
        }
    }
}

/// Native macOS `NSStatusBar` menu bar item client.
pub struct MacTrayClient {
    queue: Arc<Mutex<VecDeque<MacTrayCommand>>>,
    #[cfg(target_os = "macos")]
    _platform: Option<imp::PlatformTray>,
}

impl MacTrayClient {
    pub fn start(wake: impl Fn() + Send + Sync + 'static) -> Self {
        let queue = Arc::new(Mutex::new(VecDeque::new()));
        #[cfg(target_os = "macos")]
        let _platform = objc2_foundation::MainThreadMarker::new()
            .map(|mtm| imp::PlatformTray::start(mtm, Arc::clone(&queue), Arc::new(wake)));
        #[cfg(not(target_os = "macos"))]
        let _ = wake;

        Self {
            queue,
            #[cfg(target_os = "macos")]
            _platform,
        }
    }

    pub fn drain_commands(&self) -> Vec<MacTrayCommand> {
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
    fn tray_command_queue_drains_in_fifo_order() {
        let client = MacTrayClient::start(|| {});
        if let Ok(mut q) = client.queue.lock() {
            q.push_back(MacTrayCommand::ToggleVisible);
            q.push_back(MacTrayCommand::ToggleExpand);
            q.push_back(MacTrayCommand::ToggleWater);
        }
        assert_eq!(
            client.drain_commands(),
            vec![
                MacTrayCommand::ToggleVisible,
                MacTrayCommand::ToggleExpand,
                MacTrayCommand::ToggleWater,
            ]
        );
        assert!(client.drain_commands().is_empty());
    }
}
