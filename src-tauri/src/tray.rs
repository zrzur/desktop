//! The tray icon and its menu (was `src/native/tray.ts`): the app's name,
//! its version, About, the source code of this build, show or hide, quit;
//! in the app's language, and the unread count in the tooltip.

use std::sync::atomic::{AtomicI64, Ordering};

use tauri::menu::{
    AboutMetadata, CheckMenuItem, IsMenuItem, Menu, MenuItem, PredefinedMenuItem, Submenu,
};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager, Wry};

use crate::{build_info, strings, window, Shared};

pub const ID: &str = "tray";

/// The unread count the page last said (for the tooltip)
static UNREAD: AtomicI64 = AtomicI64::new(0);

pub fn about_metadata(lang: &str) -> AboutMetadata<'static> {
    AboutMetadata {
        name: Some(crate::identity::title(strings::text(lang, "trayTitle"))),
        version: Some(strings::display_version(build_info::VERSION)),
        short_version: Some(build_info::short_commit().to_string()).filter(|s| !s.is_empty()),
        copyright: Some(format!(
            "AGPL-3.0. Source code: {}",
            build_info::source_url()
        )),
        website: Some(build_info::source_url()),
        website_label: Some(strings::text(lang, "traySource")),
        license: Some("AGPL-3.0-only".into()),
        icon: None,
        ..Default::default()
    }
}

fn language(app: &AppHandle) -> &'static str {
    strings::language(&app.state::<Shared>().config.lock().unwrap().language)
}

fn build_menu(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
    let lang = language(app);
    let t = |k: &str| strings::text(lang, k);
    let shown = window::main_window(app)
        .and_then(|w| w.is_visible().ok())
        .unwrap_or(false);
    let title = MenuItem::with_id(
        app,
        "title",
        crate::identity::title(t("trayTitle")),
        false,
        None::<&str>,
    )?;
    let version_line = MenuItem::with_id(
        app,
        "version-line",
        strings::display_version(build_info::VERSION),
        false,
        None::<&str>,
    )?;
    let version = Submenu::with_items(app, t("trayVersion"), true, &[&version_line])?;
    let about = PredefinedMenuItem::about(app, Some(&t("trayAbout")), Some(about_metadata(lang)))?;
    let source = MenuItem::with_id(app, "source", t("traySource"), true, None::<&str>)?;
    let toggle = MenuItem::with_id(
        app,
        "toggle",
        t(if shown { "trayHide" } else { "trayShow" }),
        true,
        None::<&str>,
    )?;
    let quit = MenuItem::with_id(app, "quit", t("trayQuit"), true, None::<&str>)?;
    let separator = PredefinedMenuItem::separator(app)?;
    let mut items: Vec<&dyn IsMenuItem<Wry>> = vec![&title, &version, &about, &source, &separator];
    let overlay = overlay_menu(app, lang)?;
    if let Some(overlay) = &overlay {
        items.push(overlay);
    }
    items.push(&toggle);
    items.push(&quit);
    Menu::with_items(app, &items)
}

/// Game overlay: on, over other apps, only who speaks, message
/// notifications, the corner, a preview (Windows: the overlay exists there only)
fn overlay_menu(app: &AppHandle, lang: &str) -> tauri::Result<Option<Submenu<Wry>>> {
    if !cfg!(windows) {
        return Ok(None);
    }
    let t = |k: &str| strings::text(lang, k);
    let s = crate::overlay::Settings::of(&app.state::<Shared>().config.lock().unwrap());
    let on = CheckMenuItem::with_id(app, "overlay-on", t("overlayOn"), true, s.on, None::<&str>)?;
    let always = CheckMenuItem::with_id(
        app,
        "overlay-always",
        t("overlayAlways"),
        s.on,
        s.always,
        None::<&str>,
    )?;
    let speaking = CheckMenuItem::with_id(
        app,
        "overlay-speaking",
        t("overlaySpeaking"),
        s.on,
        s.speaking_only,
        None::<&str>,
    )?;
    let notices = CheckMenuItem::with_id(
        app,
        "overlay-notices",
        t("overlayNotices"),
        s.on,
        s.notices,
        None::<&str>,
    )?;
    let corners = [
        "overlayTopLeft",
        "overlayTopRight",
        "overlayBottomLeft",
        "overlayBottomRight",
    ]
    .iter()
    .enumerate()
    .map(|(i, k)| {
        CheckMenuItem::with_id(
            app,
            format!("overlay-corner-{i}"),
            t(k),
            s.on,
            s.corner as usize == i,
            None::<&str>,
        )
    })
    .collect::<tauri::Result<Vec<_>>>()?;
    let preview = MenuItem::with_id(
        app,
        "overlay-preview",
        t("overlayPreview"),
        true,
        None::<&str>,
    )?;
    let sep = PredefinedMenuItem::separator(app)?;
    let sep2 = PredefinedMenuItem::separator(app)?;
    let mut items: Vec<&dyn IsMenuItem<Wry>> = vec![&on, &always, &speaking, &notices, &sep];
    for c in &corners {
        items.push(c);
    }
    items.push(&sep2);
    items.push(&preview);
    Ok(Some(Submenu::with_items(app, t("overlay"), true, &items)?))
}

/// A choice in the Game overlay menu
fn overlay_choice(app: &AppHandle, id: &str) {
    let overlay = app
        .state::<std::sync::Arc<crate::overlay::Overlay>>()
        .inner()
        .clone();
    if id == "overlay-preview" {
        overlay.preview();
        return;
    }
    {
        let shared = app.state::<Shared>();
        let mut c = shared.config.lock().unwrap();
        match id {
            "overlay-on" => c.overlay = !c.overlay,
            "overlay-always" => c.overlay_always = !c.overlay_always,
            "overlay-speaking" => c.overlay_speaking_only = !c.overlay_speaking_only,
            "overlay-notices" => c.overlay_notices = !c.overlay_notices,
            _ => match id
                .strip_prefix("overlay-corner-")
                .and_then(|n| n.parse::<u8>().ok())
            {
                Some(n) if n <= 3 => c.overlay_corner = f64::from(n),
                _ => return,
            },
        }
        c.save();
    }
    overlay.settings_changed();
    // the check marks follow
    refresh(app);
}

fn tooltip(app: &AppHandle) -> String {
    let name = crate::identity::title(strings::text(language(app), "trayTitle"));
    match UNREAD.load(Ordering::Relaxed) {
        n if n > 0 => format!("{name} ({n})"),
        _ => name,
    }
}

pub fn create(app: &AppHandle) -> tauri::Result<()> {
    let menu = build_menu(app)?;
    #[cfg(target_os = "macos")]
    let icon =
        tauri::image::Image::from_bytes(include_bytes!("../../assets/desktop/iconTemplate.png"))?;
    #[cfg(not(target_os = "macos"))]
    let icon = app.default_window_icon().cloned().expect("icon");
    // macOS draws the tray icon as a template (dark or light menu bar)
    #[cfg(target_os = "macos")]
    let builder = TrayIconBuilder::with_id(ID).icon_templated(icon);
    #[cfg(not(target_os = "macos"))]
    let builder = TrayIconBuilder::with_id(ID).icon(icon);
    builder
        .tooltip(tooltip(app))
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            "toggle" => window::toggle(app),
            "source" => {
                if let Ok(u) = url::Url::parse(&build_info::source_url()) {
                    window::open_outside(&u);
                }
            }
            "quit" => crate::quit(app),
            id if id.starts_with("overlay-") => overlay_choice(app, id),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = event
            {
                window::toggle(tray.app_handle());
            }
        })
        .build(app)?;
    Ok(())
}

/// The menu follows the language and whether the window is shown
pub fn refresh(app: &AppHandle) {
    let Some(tray) = app.tray_by_id(ID) else {
        return;
    };
    if let Ok(menu) = build_menu(app) {
        let _ = tray.set_menu(Some(menu));
    }
    let _ = tray.set_tooltip(Some(tooltip(app)));
}

pub fn set_unread(app: &AppHandle, count: i64) {
    let before = UNREAD.swap(count.max(0), Ordering::Relaxed);
    if let Some(tray) = app.tray_by_id(ID) {
        let _ = tray.set_tooltip(Some(tooltip(app)));
        // Windows and Linux: a pink dot on the tray icon while something is
        // unread (macOS draws the tray icon as a template, in one colour)
        #[cfg(not(target_os = "macos"))]
        if (before > 0) != (count > 0) {
            let _ = tray.set_icon(icon(app, count > 0));
        }
        #[cfg(target_os = "macos")]
        let _ = before;
    }
}

/// The app's icon, with the unread dot or without
#[cfg(not(target_os = "macos"))]
fn icon(app: &AppHandle, dot: bool) -> Option<tauri::image::Image<'static>> {
    let base = app.default_window_icon()?.clone().to_owned();
    if !dot || base.width() != base.height() {
        return Some(base);
    }
    let size = base.width();
    Some(tauri::image::Image::new_owned(
        crate::badge::with_dot(base.rgba(), size),
        size,
        size,
    ))
}
