//! Who this build is. A normal build is "Zrzur" (`cc.zrzur.ZrzurDesktop`).
//! A preview build (`ZRZUR_PREVIEW=1` at build time, with
//! `tauri.preview.conf.json`) is also called "Zrzur" (owner, 2026-12-06:
//! no "Preview" in what people see), but keeps its own settings folder,
//! notification id, single-instance lock and link scheme, so it installs
//! and runs beside the released (Electron) app without touching it.

#[cfg(not(zrzur_preview))]
mod values {
    pub const NAME: &str = "Zrzur";
    pub const APP_ID: &str = "cc.zrzur.ZrzurDesktop";
    pub const DIR: &str = "Zrzur";
}

#[cfg(zrzur_preview)]
mod values {
    pub const NAME: &str = "Zrzur";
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

/// The app's name in the tray, translated
pub fn title(translated: String) -> String {
    translated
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
