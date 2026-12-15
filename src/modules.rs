use crate::settings::Settings;

pub trait Module: Send {
    fn id(&self) -> &'static str;
    fn title(&self) -> &'static str;
    fn on_enable(&mut self, _settings: &Settings) {}
    fn on_disable(&mut self) {}
}

macro_rules! module {
    ($type_name:ident, $id:literal, $title:literal) => {
        pub struct $type_name;
        impl Module for $type_name {
            fn id(&self) -> &'static str {
                $id
            }
            fn title(&self) -> &'static str {
                $title
            }
        }
    };
}

module!(MediaModule, "media", "Media");
module!(VolumeModule, "volume", "Volume");
module!(BrightnessModule, "brightness", "Brightness");
module!(ClipboardModule, "clipboard", "Clipboard");
module!(SystemModule, "system", "System");
module!(TimerModule, "timer", "Timer");
module!(ShelfModule, "shelf", "Shelf");
module!(NotesModule, "notes", "Notes & Tasks");
module!(TaskReminderModule, "task-reminders", "Task Reminders");
module!(
    NotificationModule,
    "notifications",
    "Notifications (planned)"
);

pub fn defaults() -> Vec<Box<dyn Module>> {
    vec![
        Box::new(MediaModule),
        Box::new(VolumeModule),
        Box::new(BrightnessModule),
        Box::new(ClipboardModule),
        Box::new(SystemModule),
        Box::new(TimerModule),
        Box::new(ShelfModule),
        Box::new(NotesModule),
        Box::new(TaskReminderModule),
        Box::new(NotificationModule),
    ]
}
