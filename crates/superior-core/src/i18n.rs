use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Language {
    #[default]
    En,
    Es,
    Fr,
    De,
}

impl Language {
    pub fn next(self) -> Self {
        match self {
            Self::En => Self::Es,
            Self::Es => Self::Fr,
            Self::Fr => Self::De,
            Self::De => Self::En,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::En => "ENGLISH",
            Self::Es => "ESPANOL",
            Self::Fr => "FRANCAIS",
            Self::De => "DEUTSCH",
        }
    }
}

pub struct Strings {
    pub hide: &'static str,
    pub now_playing: &'static str,
    pub no_media: &'static str,
    pub media_unavailable: &'static str,
    pub output_unavailable: &'static str,
    pub clear: &'static str,
    pub colors: &'static str,
    pub options: &'static str,
    pub prefs: &'static str,
    pub capture_on: &'static str,
    pub capture_off: &'static str,
    pub clipboard_off_msg: &'static str,
    pub clipboard_empty: &'static str,
    pub shelf_drop_hint: &'static str,
    pub onboarding_msg: &'static str,
    pub got_it: &'static str,
    pub color_label: &'static str,
    pub qr_label: &'static str,
    pub add_file_label: &'static str,
    pub focus_mode_label: &'static str,
}

const EN: Strings = Strings {
    hide: "HIDE",
    now_playing: "NOW PLAYING",
    no_media: "No active media session",
    media_unavailable: "Media controls unavailable",
    output_unavailable: "Output unavailable",
    clear: "CLEAR",
    colors: "THEMES",
    options: "OPTIONS",
    prefs: "PREFS",
    capture_on: "CAPTURE ON",
    capture_off: "CAPTURE OFF",
    clipboard_off_msg: "Capture is off; clipboard is not read.",
    clipboard_empty: "No copied items yet.",
    shelf_drop_hint: "Drop files or apps here (.docx, .pdf, .pptx, .mp3, .mp4, .exe, .lnk).",
    onboarding_msg: "Ctrl+Alt+D toggle · Space lookup · G HUD",
    got_it: "GOT IT",
    color_label: "COLOR",
    qr_label: "QR",
    add_file_label: "ADD FILE / APP",
    focus_mode_label: "FOCUS",
};

const ES: Strings = Strings {
    hide: "OCULTAR",
    now_playing: "REPRODUCIENDO",
    no_media: "Sin sesion multimedia",
    media_unavailable: "Controles no disponibles",
    output_unavailable: "Salida no disponible",
    clear: "LIMPIAR",
    colors: "TEMAS",
    options: "OPCIONES",
    prefs: "AJUSTES",
    capture_on: "CAPTURA ON",
    capture_off: "CAPTURA OFF",
    clipboard_off_msg: "Captura desactivada; sin lectura.",
    clipboard_empty: "Sin elementos copiados.",
    shelf_drop_hint: "Suelta archivos o apps aqui (.docx, .pdf, .pptx, .mp3, .exe, .lnk).",
    onboarding_msg: "Ctrl+Alt+D oculta · Espacio busca · G HUD",
    got_it: "LISTO",
    color_label: "COLOR",
    qr_label: "QR",
    add_file_label: "AGREGAR ARCHIVO",
    focus_mode_label: "ENFOQUE",
};

const FR: Strings = Strings {
    hide: "MASQUER",
    now_playing: "LECTURE EN COURS",
    no_media: "Aucune session media",
    media_unavailable: "Controles indisponibles",
    output_unavailable: "Sortie indisponible",
    clear: "VIDER",
    colors: "THEMES",
    options: "OPTIONS",
    prefs: "PREFS",
    capture_on: "CAPTURE ON",
    capture_off: "CAPTURE OFF",
    clipboard_off_msg: "Capture inactive; presse-papiers ignore.",
    clipboard_empty: "Aucun element copie.",
    shelf_drop_hint: "Deposez fichiers ou apps ici (.docx, .pdf, .pptx, .mp4, .exe).",
    onboarding_msg: "Ctrl+Alt+D bascule · Espace cherche · G HUD",
    got_it: "COMPRIS",
    color_label: "COUL",
    qr_label: "QR",
    add_file_label: "AJOUTER FICHIER",
    focus_mode_label: "FOCUS",
};

const DE: Strings = Strings {
    hide: "AUSBL.",
    now_playing: "AKTUELLE WIEDERGABE",
    no_media: "Keine Mediensitzung",
    media_unavailable: "Steuerung nicht verfuegbar",
    output_unavailable: "Ausgang nicht verfuegbar",
    clear: "LEEREN",
    colors: "THEMES",
    options: "OPTIONEN",
    prefs: "EINST.",
    capture_on: "ERFASSUNG AN",
    capture_off: "ERFASSUNG AUS",
    clipboard_off_msg: "Erfassung aus; Zwischenablage geschuetzt.",
    clipboard_empty: "Noch keine Eintraege.",
    shelf_drop_hint: "Dateien oder Apps hier ablegen (.docx, .pdf, .mp3, .mp4, .exe).",
    onboarding_msg: "Ctrl+Alt+D umschalten · Space Suche · G HUD",
    got_it: "OK",
    color_label: "FARBE",
    qr_label: "QR",
    add_file_label: "DATEI / APP",
    focus_mode_label: "FOKUS",
};

pub fn strings(language: Language) -> &'static Strings {
    match language {
        Language::En => &EN,
        Language::Es => &ES,
        Language::Fr => &FR,
        Language::De => &DE,
    }
}

#[cfg(test)]
mod tests {
    use super::{Language, strings};

    #[test]
    fn language_cycles_and_provides_non_empty_labels() {
        let mut lang = Language::En;
        for _ in 0..4 {
            let s = strings(lang);
            assert!(!s.hide.is_empty());
            assert!(!s.add_file_label.is_empty());
            assert!(!s.color_label.is_empty());
            assert!(!lang.label().is_empty());
            lang = lang.next();
        }
        assert_eq!(lang, Language::En);
    }
}
