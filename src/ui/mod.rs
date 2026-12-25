pub(crate) mod clipboard;
pub(crate) mod collapsed;
pub(crate) mod common;
pub(crate) mod lookup;
pub(crate) mod media;
pub(crate) mod overlay;
pub(crate) mod plan;
pub(crate) mod shelf;
pub(crate) mod style;
pub(crate) mod system;
pub(crate) mod timer;
pub(crate) mod tools;
pub(crate) mod volume;

use crate::clipboard::ClipboardSnapshot;
use crate::lyrics::LyricsSnapshot;
use crate::system::SystemSnapshot;
use crate::{
    AudioSnapshot, MediaSnapshot, ShelfItem, WeatherSnapshot, agents, brightness, controls, dnd,
    notifications, privacy, spectrum,
};

pub(crate) struct ExpandedSnapshots {
    pub(crate) media: MediaSnapshot,
    pub(crate) lyrics: LyricsSnapshot,
    pub(crate) audio: AudioSnapshot,
    pub(crate) controls: controls::ControlsSnapshot,
    pub(crate) brightness: brightness::BrightnessSnapshot,
    pub(crate) clipboard: ClipboardSnapshot,
    pub(crate) system: SystemSnapshot,
    pub(crate) agents: agents::AgentsSnapshot,
    pub(crate) privacy: privacy::PrivacySnapshot,
    pub(crate) spectrum: spectrum::SpectrumSnapshot,
    pub(crate) weather: WeatherSnapshot,
    pub(crate) dnd: dnd::DndStatus,
    pub(crate) notifications: notifications::NotificationSnapshot,
    pub(crate) shelf_items: Vec<ShelfItem>,
}

pub(crate) use common::effective_theme;
#[cfg(test)]
pub(crate) use overlay::paint_layered_overlay;
pub(crate) use overlay::{
    paint_layered_overlay_with_snaps, paint_morph_overlay, paint_overlay_surface_with_snaps,
};
