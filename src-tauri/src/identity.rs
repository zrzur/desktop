//! Who this build is. A normal build is "Zrzur" (`cc.zrzur.ZrzurDesktop`).
//! A preview build (`ZRZUR_PREVIEW=1` at build time, with
//! `tauri.preview.conf.json`) is "Zrzur Preview": its own name, settings
//! folder, notification id, single-instance lock and link scheme, so it
//! installs and runs beside the released app without touching it.

#[cfg(not(zrzur_preview))]
mod values {
    pub const NAME: &str = "Zrzur";
    pub const APP_ID: &str = "cc.zrzur.ZrzurDesktop";
    pub const DIR: &str = "Zrzur";
}

#[cfg(zrzur_preview)]
mod values {
    pub const NAME: &str = "Zrzur Preview";
    pub const APP_ID: &str = "cc.zrzur.ZrzurPreview";
    pub const DIR: &str = "Zrzur Preview";
}

/// The name people see (window title, notifications, menus)
pub const NAME: &str = values::NAME;
/// The bundle identifier, also the Windows notification id (AUMID)
#[cfg_attr(not(windows), allow(dead_code))]
pub const APP_ID: &str = values::APP_ID;
/// The folder under the system's config folder that holds the settings
pub const DIR: &str = values::DIR;

/// The app's name in the tray: the translated one, or the preview's own
pub fn title(translated: String) -> String {
    if cfg!(zrzur_preview) {
        NAME.into()
    } else {
        translated
    }
}

/// The link scheme this build answers to
pub fn link_scheme(beta: bool) -> &'static str {
    if cfg!(zrzur_preview) {
        "zrzur-preview"
    } else if beta {
        "zrzur-beta"
    } else {
        "zrzur"
    }
}
