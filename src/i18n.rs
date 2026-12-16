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
    pub tap_to_open: &'static str,
    pub now_playing: &'static str,
    pub no_media: &'static str,
    pub media_unavailable: &'static str,
    pub master_output: &'static str,
    pub output_unavailable: &'static str,
    pub system_status: &'static str,
    pub file_shelf: &'static str,
    pub notes: &'static str,
    pub clear: &'static str,
    pub colors: &'static str,
    pub options: &'static str,
    pub prefs: &'static str,
    pub capture_on: &'static str,
    pub capture_off: &'static str,
    pub clipboard_off_msg: &'static str,
    pub clipboard_empty: &'static str,
    pub shelf_drop_hint: &'static str,
    pub shelf_click_hint: &'static str,
    pub onboarding_msg: &'static str,
    pub got_it: &'static str,
    pub lyrics_btn: &'static str,
    pub paste: &'static str,
    pub weather_label: &'static str,
    pub lookup_hint: &'static str,
    pub dnd_active: &'static str,
}

const EN: Strings = Strings {
    hide: "HIDE",
    tap_to_open: "Tap to open controls",
    now_playing: "NOW PLAYING",
    no_media: "No active media session",
    media_unavailable: "Media controls unavailable",
    master_output: "MASTER OUTPUT",
    output_unavailable: "Output unavailable",
    system_status: "SYSTEM STATUS",
    file_shelf: "FILE SHELF",
    notes: "NOTES",
    clear: "CLEAR",
    colors: "COLORS",
    options: "OPTIONS",
    prefs: "PREFS",
    capture_on: "CAPTURE ON",
    capture_off: "CAPTURE OFF",
    clipboard_off_msg: "Capture is off; clipboard is not read.",
    clipboard_empty: "No copied items yet.",
    shelf_drop_hint: "Drop files or paste snippets here.",
    shelf_click_hint: "Click an item to open or copy it.",
    onboarding_msg: "Ctrl+Alt+D toggle · Space lookup · G HUD",
    got_it: "GOT IT",
    lyrics_btn: "LYR",
    paste: "PASTE",
    weather_label: "WEATHER",
    lookup_hint: "Type query & press Enter (Esc closes)",
    dnd_active: "DND ACTIVE",
};

const ES: Strings = Strings {
    hide: "OCULTAR",
    tap_to_open: "Toca para abrir",
    now_playing: "REPRODUCIENDO",
    no_media: "Sin sesion multimedia",
    media_unavailable: "Controles no disponibles",
    master_output: "SALIDA PRINCIPAL",
    output_unavailable: "Salida no disponible",
    system_status: "ESTADO DEL SISTEMA",
    file_shelf: "ARCHIVOS",
    notes: "NOTAS",
    clear: "LIMPIAR",
    colors: "COLORES",
    options: "OPCIONES",
    prefs: "AJUSTES",
    capture_on: "CAPTURA ON",
    capture_off: "CAPTURA OFF",
    clipboard_off_msg: "Captura desactivada; sin lectura.",
    clipboard_empty: "Sin elementos copiados.",
    shelf_drop_hint: "Suelta archivos o pega texto aqui.",
    shelf_click_hint: "Haz clic abajo para abrir o copiar.",
    onboarding_msg: "Ctrl+Alt+D oculta · Espacio busca · G HUD",
    got_it: "LISTO",
    lyrics_btn: "LET",
    paste: "PEGAR",
    weather_label: "CLIMA",
    lookup_hint: "Escribe y pulsa Enter (Esc cierra)",
    dnd_active: "NO MOLESTAR",
};

const FR: Strings = Strings {
    hide: "MASQUER",
    tap_to_open: "Cliquer pour ouvrir",
    now_playing: "LECTURE EN COURS",
    no_media: "Aucune session media",
    media_unavailable: "Controles indisponibles",
    master_output: "SORTIE PRINCIPALE",
    output_unavailable: "Sortie indisponible",
    system_status: "ETAT DU SYSTEME",
    file_shelf: "FICHIERS",
    notes: "NOTES",
    clear: "VIDER",
    colors: "COULEURS",
    options: "OPTIONS",
    prefs: "PREFS",
    capture_on: "CAPTURE ON",
    capture_off: "CAPTURE OFF",
    clipboard_off_msg: "Capture inactive; presse-papiers ignore.",
    clipboard_empty: "Aucun element copie.",
    shelf_drop_hint: "Deposez des fichiers ou collez du texte.",
    shelf_click_hint: "Cliquez pour ouvrir ou copier.",
    onboarding_msg: "Ctrl+Alt+D bascule · Espace cherche · G HUD",
    got_it: "COMPRIS",
    lyrics_btn: "PAR",
    paste: "COLLER",
    weather_label: "METEO",
    lookup_hint: "Tapez et Entree (Echap ferme)",
    dnd_active: "NE PAS DERANGER",
};

const DE: Strings = Strings {
    hide: "AUSBL.",
    tap_to_open: "Tippen zum Oeffnen",
    now_playing: "AKTUELLE WIEDERGABE",
    no_media: "Keine Mediensitzung",
    media_unavailable: "Steuerung nicht verfuegbar",
    master_output: "HAUPTAUSGANG",
    output_unavailable: "Ausgang nicht verfuegbar",
    system_status: "SYSTEMSTATUS",
    file_shelf: "DATEIABLAGE",
    notes: "NOTIZEN",
    clear: "LEEREN",
    colors: "FARBEN",
    options: "OPTIONEN",
    prefs: "EINST.",
    capture_on: "ERFASSUNG AN",
    capture_off: "ERFASSUNG AUS",
    clipboard_off_msg: "Erfassung aus; Zwischenablage geschuetzt.",
    clipboard_empty: "Noch keine Eintraege.",
    shelf_drop_hint: "Dateien ablegen oder Text einfuegen.",
    shelf_click_hint: "Zum Oeffnen oder Kopieren klicken.",
    onboarding_msg: "Ctrl+Alt+D umschalten · Space Suche · G HUD",
    got_it: "OK",
    lyrics_btn: "TXT",
    paste: "EINF.",
    weather_label: "WETTER",
    lookup_hint: "Eingabe + Enter (Esc schliesst)",
    dnd_active: "BITTE NICHT STOEREN",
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
            assert!(!s.system_status.is_empty());
            assert!(!s.weather_label.is_empty());
            assert!(!lang.label().is_empty());
            lang = lang.next();
        }
        assert_eq!(lang, Language::En);
    }
}
