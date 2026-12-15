#[derive(Clone, Debug)]
pub enum Event {
    Expanded,
    Collapsed,
    ThemeChanged,
    FullscreenChanged(bool),
    MediaChanged,
    ClipboardChanged,
    VolumeChanged,
    BatteryChanged,
    Quit,
}

pub struct EventBus {
    queue: std::sync::mpsc::Sender<Event>,
    receiver: std::sync::mpsc::Receiver<Event>,
}

impl Default for EventBus {
    fn default() -> Self {
        let (queue, receiver) = std::sync::mpsc::channel();
        Self { queue, receiver }
    }
}

impl EventBus {
    pub fn sender(&self) -> std::sync::mpsc::Sender<Event> {
        self.queue.clone()
    }

    pub fn try_recv(&self) -> Option<Event> {
        self.receiver.try_iter().last()
    }
}
