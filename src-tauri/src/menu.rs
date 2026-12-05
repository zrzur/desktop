//! The macOS menu bar (was `src/native/appMenu.ts`): the app's own menus as
//! other desktop chat apps have them. Edit carries the system's copy, paste
//! and undo (a Mac app has no shortcuts for them without it); View has no
//! developer tools in an installed app. Windows and Linux have no menu bar:
//! the page draws its own title bar there.

#[cfg(target_os = "macos")]
pub fn install(app: &tauri::AppHandle) -> tauri::Result<()> {
    use std::sync::Mutex;
    use tauri::menu::{Menu, MenuItem, PredefinedMenuItem, Submenu};
    use tauri::Manager;

    const HELP_URL: &str = "https://zrzur.com/guide";
    const LEGAL_URL: &str = "https://zrzur.com/legal";
    static ZOOM: Mutex<f64> = Mutex::new(1.0);

    let name = crate::identity::NAME;
    let lang =
        crate::strings::language(&app.state::<crate::Shared>().config.lock().unwrap().language);
    let sep = || PredefinedMenuItem::separator(app);
    let app_menu = Submenu::with_items(
        app,
        name,
        true,
        &[
            &PredefinedMenuItem::about(
                app,
                Some(&format!("About {name}")),
                Some(crate::tray::about_metadata(lang)),
            )?,
            &sep()?,
            &PredefinedMenuItem::services(app, None)?,
            &sep()?,
            &PredefinedMenuItem::hide(app, Some(&format!("Hide {name}")))?,
            &PredefinedMenuItem::hide_others(app, None)?,
            &PredefinedMenuItem::show_all(app, None)?,
            &sep()?,
            &MenuItem::with_id(
                app,
                "quit",
                format!("Quit {name}"),
                true,
                Some("CmdOrCtrl+Q"),
            )?,
        ],
    )?;
    let edit = Submenu::with_items(
        app,
        "Edit",
        true,
        &[
            &PredefinedMenuItem::undo(app, None)?,
            &PredefinedMenuItem::redo(app, None)?,
            &sep()?,
            &PredefinedMenuItem::cut(app, None)?,
            &PredefinedMenuItem::copy(app, None)?,
            &PredefinedMenuItem::paste(app, None)?,
            &PredefinedMenuItem::select_all(app, None)?,
        ],
    )?;
    let reload = MenuItem::with_id(app, "reload", "Reload", true, Some("CmdOrCtrl+R"))?;
    let reset = MenuItem::with_id(app, "zoom-reset", "Actual Size", true, Some("CmdOrCtrl+0"))?;
    let zoom_in = MenuItem::with_id(app, "zoom-in", "Zoom In", true, Some("CmdOrCtrl+="))?;
    let zoom_out = MenuItem::with_id(app, "zoom-out", "Zoom Out", true, Some("CmdOrCtrl+-"))?;
    let view = Submenu::with_items(
        app,
        "View",
        true,
        &[
            &reload,
            &sep()?,
            &reset,
            &zoom_in,
            &zoom_out,
            &sep()?,
            &PredefinedMenuItem::fullscreen(app, None)?,
        ],
    )?;
    let window_menu = Submenu::with_items(
        app,
        "Window",
        true,
        &[
            &PredefinedMenuItem::minimize(app, None)?,
            &PredefinedMenuItem::maximize(app, Some("Zoom"))?,
            &sep()?,
            &PredefinedMenuItem::close_window(app, None)?,
        ],
    )?;
    let help = Submenu::with_items(
        app,
        "Help",
        true,
        &[
            &MenuItem::with_id(app, "help", format!("{name} Help"), true, None::<&str>)?,
            &MenuItem::with_id(app, "legal", "Terms and Privacy", true, None::<&str>)?,
        ],
    )?;
    let menu = Menu::with_items(app, &[&app_menu, &edit, &view, &window_menu, &help])?;
    app.set_menu(menu)?;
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

/// Windows and Linux: no menu bar
#[cfg(not(target_os = "macos"))]
pub fn install(_app: &tauri::AppHandle) -> tauri::Result<()> {
    Ok(())
}
