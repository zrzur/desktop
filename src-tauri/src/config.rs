//! The desktop settings (was `src/native/config.ts`). The same file the
//! Electron app kept (`zrzur-desktop.json` in the system's settings folder
//! under `Zrzur`), with the same keys and defaults, so moving from the
//! Electron app keeps every setting and the Desktop settings page of the web
//! app works unchanged. Keys this app does not know (electron-store's own)
//! are kept as they were.

use std::path::PathBuf;

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct WindowState {
    /// Logical pixels (as Electron's `getPosition`), outer size
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub is_maximised: bool,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Config {
    pub first_launch: bool,
    /// The page draws the window's title bar and buttons (Windows, Linux;
    /// macOS keeps its own buttons over the page). Off: the system's frame.
    pub custom_frame: bool,
    pub minimise_to_tray: bool,
    pub start_minimised_to_tray: bool,
    pub spellchecker: bool,
    pub hardware_acceleration: bool,
    /// Sharing what the person plays (activity); kept under its old name
    pub discord_rpc: bool,
    /// The language chosen in the app ("" until the app says)
    pub language: String,
    pub window_state: WindowState,
    /// The game overlay (overlay.rs): shown over games
    pub overlay: bool,
    /// ... and over every other app too
    pub overlay_always: bool,
    /// ... listing only who is speaking
    pub overlay_speaking_only: bool,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right (a number
    /// of any kind in the file: it is rounded and bounded where used)
    pub overlay_corner: f64,
    /// The key that opens the overlay over a game ("Shift+Backquote": a
    /// `KeyboardEvent.code` with Ctrl/Shift/Alt before it)
    pub overlay_key: String,
    /// New messages (direct and mentions) show over the game
    pub overlay_notifications: bool,
    /// ...but not while Zrzur itself is open on another screen, where the
    /// message is seen already (a streamer's tall screen beside the game)
    pub overlay_quiet_beside: bool,
    /// Large pictures in the voice box
    pub overlay_big_avatars: bool,
    /// Names in the voice box: 0 always, 1 while speaking, 2 never
    pub overlay_names: f64,
    /// The overlay's widgets (voice, notifications, chat, video, streams,
    /// activity): where each was dragged to, pinned over the game, its size
    /// and opacity. Kept as it was written; `overlay::Widgets::of` reads it
    /// (an odd entry falls back to that widget's defaults, never the file).
    pub overlay_widgets: Map<String, Value>,
    #[serde(flatten)]
    pub other: Map<String, Value>,
}

impl Default for Config {
    fn default() -> Self {
        Self {
            first_launch: true,
            custom_frame: true,
            minimise_to_tray: true,
            start_minimised_to_tray: false,
            spellchecker: true,
            hardware_acceleration: true,
            discord_rpc: true,
            language: String::new(),
            window_state: WindowState::default(),
            // off until the person turns it on (owner, 2026-12-06: an
            // overlay nobody asked for over a game is a problem), and then
            // only who is speaking, the moment they speak
            overlay: false,
            overlay_always: false,
            overlay_speaking_only: true,
            overlay_corner: 0.0,
            // Discord's key, which players already know
            overlay_key: "Shift+Backquote".into(),
            overlay_notifications: true,
            overlay_quiet_beside: true,
            overlay_big_avatars: false,
            overlay_names: 0.0,
            overlay_widgets: Map::new(),
            other: Map::new(),
        }
    }
}

/// What the page may read (`window.desktopConfig`): the known keys only
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot<'a> {
    first_launch: bool,
    custom_frame: bool,
    minimise_to_tray: bool,
    start_minimised_to_tray: bool,
    spellchecker: bool,
    hardware_acceleration: bool,
    discord_rpc: bool,
    language: &'a str,
    window_state: &'a WindowState,
}

/// A language tag and nothing else ("fr", "zh-Hans", "es-419")
pub fn valid_language(tag: &str) -> bool {
    let mut parts = tag.split('-');
    let first = parts.next().unwrap_or("");
    (2..=3).contains(&first.len())
        && first.bytes().all(|b| b.is_ascii_alphabetic())
        && parts.all(|p| (2..=8).contains(&p.len()) && p.bytes().all(|b| b.is_ascii_alphanumeric()))
        && tag.len() <= 16
}

pub fn path() -> Option<PathBuf> {
    Some(
        dirs::config_dir()?
            .join(crate::identity::DIR)
            .join("zrzur-desktop.json"),
    )
}

impl Config {
    pub fn load() -> Self {
        path()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| Self::parse(&b))
            .unwrap_or_default()
    }

    /// A file that cannot be read gives the defaults; a key of the wrong
    /// type gives that key's default
    pub fn parse(bytes: &[u8]) -> Self {
        let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(bytes) else {
            return Self::default();
        };
        let mut c = Self::default();
        let defaults = serde_json::to_value(Self::default()).unwrap_or_default();
        for (key, default) in defaults.as_object().into_iter().flatten() {
            if let Some(v) = map.get(key) {
                let same_kind = std::mem::discriminant(v) == std::mem::discriminant(default);
                if !same_kind {
                    map.remove(key);
                }
            }
        }
        if let Ok(parsed) = serde_json::from_value::<Self>(Value::Object(map)) {
            c = parsed;
        }
        if !valid_language(&c.language) {
            c.language.clear();
        }
        c
    }

    pub fn save(&self) {
        let Some(p) = path() else { return };
        if let Some(dir) = p.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let tmp = p.with_extension("json.tmp");
        if let Ok(bytes) = serde_json::to_vec_pretty(self) {
            if std::fs::write(&tmp, bytes).is_ok() {
                let _ = std::fs::rename(&tmp, &p);
            }
        }
    }

    pub fn snapshot(&self) -> Snapshot<'_> {
        Snapshot {
            first_launch: self.first_launch,
            custom_frame: self.custom_frame,
            minimise_to_tray: self.minimise_to_tray,
            start_minimised_to_tray: self.start_minimised_to_tray,
            spellchecker: self.spellchecker,
            hardware_acceleration: self.hardware_acceleration,
            discord_rpc: self.discord_rpc,
            language: &self.language,
            window_state: &self.window_state,
        }
    }

    /// Settings the page sends: only the known ones, each checked. The
    /// window's place is the app's own and is not taken from the page.
    /// Returns whether the language changed (the tray redraws).
    pub fn apply(&mut self, from_page: &Value) -> bool {
        let Some(map) = from_page.as_object() else {
            return false;
        };
        let mut language_changed = false;
        for (key, value) in map {
            let switch = match key.as_str() {
                "overlay" => &mut self.overlay,
                "overlayAlways" => &mut self.overlay_always,
                "overlaySpeakingOnly" => &mut self.overlay_speaking_only,
                "overlayKey" => {
                    if let Some(key) = value
                        .as_str()
                        .filter(|k| crate::overlay::KeyBind::parse(k).is_some())
                    {
                        self.overlay_key = key.to_string();
                    }
                    continue;
                }
                "overlayNotifications" => &mut self.overlay_notifications,
                "overlayQuietBeside" => &mut self.overlay_quiet_beside,
                "overlayBigAvatars" => &mut self.overlay_big_avatars,
                "overlayNames" => {
                    if let Some(n) = value.as_f64().filter(|n| n.is_finite()) {
                        self.overlay_names = n.round().clamp(0.0, 2.0);
                    }
                    continue;
                }
                "overlayWidgets" => {
                    // only what the overlay knows, each value bounded
                    if value.is_object() {
                        self.overlay_widgets = crate::overlay::Widgets::read(value).to_map();
                    }
                    continue;
                }
                "overlayCorner" => {
                    if let Some(n) = value.as_f64().filter(|n| n.is_finite()) {
                        self.overlay_corner = n.round().clamp(0.0, 3.0);
                    }
                    continue;
                }
                "firstLaunch" => &mut self.first_launch,
                "customFrame" => &mut self.custom_frame,
                "minimiseToTray" => &mut self.minimise_to_tray,
                "startMinimisedToTray" => &mut self.start_minimised_to_tray,
                "spellchecker" => &mut self.spellchecker,
                "hardwareAcceleration" => &mut self.hardware_acceleration,
                "discordRpc" => &mut self.discord_rpc,
                "language" => {
                    if let Some(tag) = value.as_str().filter(|t| valid_language(t)) {
                        if tag != self.language {
                            self.language = tag.to_string();
                            language_changed = true;
                        }
                    }
                    continue;
                }
                _ => continue,
            };
            if let Some(b) = value.as_bool() {
                *switch = b;
            }
        }
        language_changed
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn the_page_sets_the_overlay_and_its_corner_stays_in_range() {
        let mut c = Config::default();
        c.apply(&json!({"overlay": false, "overlayAlways": true,
            "overlaySpeakingOnly": true, "overlayCorner": 2}));
        assert!(!c.overlay && c.overlay_always && c.overlay_speaking_only);
        assert_eq!(c.overlay_corner, 2.0);
        c.apply(&json!({"overlayCorner": 17.4}));
        assert_eq!(c.overlay_corner, 3.0);
        c.apply(&json!({"overlayCorner": "x"}));
        assert_eq!(c.overlay_corner, 3.0);
        // the key must be one the overlay can take; places stay on screen
        c.apply(&json!({"overlayKey": "Ctrl+Nope", "overlayNames": 7,
            "overlayWidgets": {"voice": {"x": 4, "y": -9, "pinned": false}, "evil": {}},
            "overlayNotifications": false}));
        assert_eq!(c.overlay_key, "Shift+Backquote");
        assert_eq!(c.overlay_names, 2.0);
        let voice = &c.overlay_widgets["voice"];
        assert_eq!(
            (voice["x"].as_f64(), voice["y"].as_f64()),
            (Some(1.0), Some(-1.0))
        );
        assert_eq!(voice["pinned"], json!(false));
        assert!(!c.overlay_widgets.contains_key("evil"));
        assert!(!c.overlay_notifications);
        c.apply(&json!({"overlayKey": "Ctrl+Shift+KeyO"}));
        assert_eq!(c.overlay_key, "Ctrl+Shift+KeyO");
    }

    #[test]
    fn the_electron_apps_file_is_read_and_its_other_keys_kept() {
        let file = br#"{"firstLaunch":false,"customFrame":false,"minimiseToTray":false,
            "startMinimisedToTray":true,"spellchecker":false,"hardwareAcceleration":false,
            "discordRpc":false,"language":"ar",
            "windowState":{"x":-1500,"y":100,"width":1200,"height":800,"isMaximised":true},
            "__internal__":{"migrations":{"version":"26.3.3"}}}"#;
        let c = Config::parse(file);
        assert!(!c.first_launch && !c.custom_frame && !c.minimise_to_tray);
        assert!(c.start_minimised_to_tray && !c.spellchecker && !c.hardware_acceleration);
        assert_eq!(c.language, "ar");
        assert_eq!(c.window_state.x, -1500.0);
        assert!(c.window_state.is_maximised);
        let back = serde_json::to_value(&c).unwrap();
        assert_eq!(back["__internal__"]["migrations"]["version"], "26.3.3");
    }

    #[test]
    fn a_broken_file_or_wrong_types_give_the_defaults() {
        assert_eq!(Config::parse(b"not json"), Config::default());
        let c =
            Config::parse(br#"{"customFrame":"yes","language":"<script>","minimiseToTray":false}"#);
        assert!(c.custom_frame);
        assert_eq!(c.language, "");
        assert!(!c.minimise_to_tray);
    }

    #[test]
    fn the_page_changes_known_switches_only() {
        let mut c = Config::default();
        let changed = c.apply(&json!({
            "minimiseToTray": false,
            "spellchecker": "no",
            "language": "de",
            "windowState": {"x": 1, "y": 1, "width": 300, "height": 300, "isMaximised": false},
            "somethingElse": true
        }));
        assert!(changed);
        assert!(!c.minimise_to_tray);
        assert!(c.spellchecker);
        assert_eq!(c.language, "de");
        assert_eq!(c.window_state, WindowState::default());
        assert!(c.other.is_empty());
        assert!(!c.apply(&json!({"language": "de"})));
        assert!(!c.apply(&json!({"language": "../../x"})));
        assert_eq!(c.language, "de");
    }

    #[test]
    fn language_tags() {
        for ok in ["en", "ar", "zh-Hans", "es-419", "pt-BR"] {
            assert!(valid_language(ok), "{ok}");
        }
        for bad in [
            "",
            "e",
            "english",
            "de_DE",
            "ar-",
            "x-<b>",
            "en-aVeryLongSubtag",
        ] {
            assert!(!valid_language(bad), "{bad}");
        }
    }
}
