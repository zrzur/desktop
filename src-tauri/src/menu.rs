//! The macOS menu bar (was `src/native/appMenu.ts`): the app's own menus as
//! other desktop chat apps have them, in the app's language (seven, from
//! `pages/strings.json`). Edit carries the system's copy, paste and undo (a
//! Mac app has no shortcuts for them without it); View has no developer
//! tools in an installed app. Windows and Linux have no menu bar: the page
//! draws its own title bar there.

#[cfg(target_os = "macos")]
mod mac {
    use std::sync::Mutex;

    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    use tauri::{AppHandle, Manager, Wry};

    const HELP_URL: &str = "https://zrzur.com/guide";
    const LEGAL_URL: &str = "https://zrzur.com/legal";
    static ZOOM: Mutex<f64> = Mutex::new(1.0);

    /// The menus in the app's language
    fn build(app: &AppHandle) -> tauri::Result<Menu<Wry>> {
        let name = crate::identity::NAME;
        let lang =
            crate::strings::language(&app.state::<crate::Shared>().config.lock().unwrap().language);
        let t = |key: &str| crate::strings::text(lang, key).replace("{name}", name);
        let sep = || PredefinedMenuItem::separator(app);
        let app_menu = Submenu::with_items(
            app,
            name,
            true,
            &[
                &PredefinedMenuItem::about(
                    app,
                    Some(&t("menuAbout")),
                    Some(crate::tray::about_metadata(lang)),
                )?,
                &sep()?,
                &PredefinedMenuItem::services(app, Some(&t("menuServices")))?,
                &sep()?,
                &PredefinedMenuItem::hide(app, Some(&t("menuHide")))?,
                &PredefinedMenuItem::hide_others(app, Some(&t("menuHideOthers")))?,
                &PredefinedMenuItem::show_all(app, Some(&t("menuShowAll")))?,
                &sep()?,
                &MenuItem::with_id(app, "quit", t("menuQuit"), true, Some("CmdOrCtrl+Q"))?,
            ],
        )?;
        let edit = Submenu::with_items(
            app,
            t("menuEdit"),
            true,
            &[
                &PredefinedMenuItem::undo(app, Some(&t("menuUndo")))?,
                &PredefinedMenuItem::redo(app, Some(&t("menuRedo")))?,
                &sep()?,
                &PredefinedMenuItem::cut(app, Some(&t("menuCut")))?,
                &PredefinedMenuItem::copy(app, Some(&t("menuCopy")))?,
                &PredefinedMenuItem::paste(app, Some(&t("menuPaste")))?,
                &PredefinedMenuItem::select_all(app, Some(&t("menuSelectAll")))?,
            ],
        )?;
        let view = Submenu::with_items(
            app,
            t("menuView"),
            true,
            &[
                &MenuItem::with_id(app, "reload", t("menuReload"), true, Some("CmdOrCtrl+R"))?,
                &sep()?,
                &MenuItem::with_id(
                    app,
                    "zoom-reset",
                    t("menuActualSize"),
                    true,
                    Some("CmdOrCtrl+0"),
                )?,
                &MenuItem::with_id(app, "zoom-in", t("menuZoomIn"), true, Some("CmdOrCtrl+="))?,
                &MenuItem::with_id(app, "zoom-out", t("menuZoomOut"), true, Some("CmdOrCtrl+-"))?,
                &sep()?,
                &PredefinedMenuItem::fullscreen(app, Some(&t("menuFullScreen")))?,
            ],
        )?;
        let window_menu = Submenu::with_items(
            app,
            t("menuWindow"),
            true,
            &[
                &PredefinedMenuItem::minimize(app, Some(&t("menuMinimise")))?,
                &PredefinedMenuItem::maximize(app, Some(&t("menuZoom")))?,
                &sep()?,
                &PredefinedMenuItem::close_window(app, Some(&t("menuCloseWindow")))?,
            ],
        )?;
        let help = Submenu::with_items(
            app,
            t("menuHelp"),
            true,
            &[
                &MenuItem::with_id(app, "help", t("menuGuide"), true, None::<&str>)?,
                &MenuItem::with_id(app, "legal", t("menuLegal"), true, None::<&str>)?,
            ],
        )?;
        Menu::with_items(app, &[&app_menu, &edit, &view, &window_menu, &help])
    }

    pub fn install(app: &AppHandle) -> tauri::Result<()> {
        app.set_menu(build(app)?)?;
        // once: the menu is rebuilt on a language change, its items keep their ids
        app.on_menu_event(|app, event| {
            let main = crate::window::main_window(app);
            let zoom = |f: &dyn Fn(f64) -> f64| {
                let mut z = ZOOM.lock().unwrap();
                *z = f(*z).clamp(0.5, 3.0);
                if let Some(w) = &main {
                    let _ = w.set_zoom(*z);
                }
            };
            match event.id().as_ref() {
                "quit" => crate::quit(app),
                "reload" => {
                    if let Some(w) = &main {
                        let _ = w.reload();
                    }
                }
                "zoom-reset" => zoom(&|_| 1.0),
                "zoom-in" => zoom(&|z| z + 0.1),
                "zoom-out" => zoom(&|z| z - 0.1),
                "help" => crate::window::open_outside(&url::Url::parse(HELP_URL).unwrap()),
                "legal" => crate::window::open_outside(&url::Url::parse(LEGAL_URL).unwrap()),
                _ => {}
            }
        });
        Ok(())
    }

    /// The app's language changed: the same menus in the new one
    pub fn refresh(app: &AppHandle) {
        if let Ok(menu) = build(app) {
            let _ = app.set_menu(menu);
        }
    }
}

#[cfg(target_os = "macos")]
pub use mac::{install, refresh};

/// Windows and Linux: no menu bar
#[cfg(not(target_os = "macos"))]
pub fn install(_app: &tauri::AppHandle) -> tauri::Result<()> {
    Ok(())
}

#[cfg(not(target_os = "macos"))]
pub fn refresh(_app: &tauri::AppHandle) {}
