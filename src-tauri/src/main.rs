//! Zrzur Desktop: the Zrzur app (app.zrzur.com) in the system's own web
//! view (WebView2 on Windows, WKWebView on macOS, WebKitGTK on Linux), with
//! a Rust core doing what the Electron app's main process did. The page gets
//! the same `window.native` and `window.desktopConfig` as before (bridge), so
//! the web app needs no change.
//!
//! Map: `window` the main window Â· `webview` per-system web view details Â·
//! `bridge` the page's script Â· `commands` what the page may ask Â· `tray`,
//! `menu` Â· `config` the settings file Â· `deep_link`, `sign_in`, `app_url`,
//! `window_place` the rules ported from the Electron app with their tests Â·
//! `screen`, `loopback`, `toast` Windows' own screen sharing, sound and
//! notifications Â· `keys` game keys Â· `power` lock and sleep Â· `updater`.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod activity;
mod app_url;
mod browser;
// the taskbar number and the tray dot (macOS draws its own Dock badge)
#[cfg(not(target_os = "macos"))]
mod badge;
mod bridge;
mod build_info;
mod commands;
mod config;
mod deep_link;
mod identity;
mod keys;
#[cfg(windows)]
mod loopback;
mod menu;
mod overlay;
mod power;
#[cfg(windows)]
mod screen;
mod side_window;
mod sign_in;
mod strings;
#[cfg(windows)]
mod toast;
mod tray;
mod updater;
mod webview;
mod window;
mod window_place;

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use tauri::ipc::CapabilityBuilder;
use tauri::{AppHandle, Manager, RunEvent, WindowEvent};
use tauri_plugin_autostart::MacosLauncher;
use tauri_plugin_deep_link::DeepLinkExt;
use url::Url;

pub use window::{bring_back, open_outside};

/// The main window's label
pub const MAIN: &str = "main";

/// What the whole app shares
pub struct Shared {
    pub config: Mutex<config::Config>,
    /// The app's address (app_url.rs)
    pub home: Url,
    /// `zrzur` or, for the beta, `zrzur-beta`
    pub scheme: &'static str,
    /// Quitting for real (tray Quit, relaunch, update): closing does not hide
    pub quitting: AtomicBool,
    /// The web view was asked for less memory (off screen for a while)
    pub low_memory: AtomicBool,
    /// The window is off screen (hidden in the tray or minimised)
    pub off_screen: AtomicBool,
    /// The window has been on screen once (maximised then, if it was)
    pub revealed: AtomicBool,
    /// A link that came before the window was there
    pub pending_link: Mutex<Option<Url>>,
}

/// Quit the entire app (tray Quit, menu Quit)
pub fn quit(app: &AppHandle) {
    app.state::<Shared>()
        .quitting
        .store(true, Ordering::Relaxed);
    if let Some(w) = window::main_window(app) {
        window::remember_place(&w);
    }
    app.state::<Shared>().config.lock().unwrap().save();
    app.exit(0);
}

/// Run `f` on the main thread in a turn of its own, never right now.
///
/// `run_on_main_thread` runs at once when it is called on the main thread,
/// and much of this app is: synchronous commands, navigation and page-load
/// handlers all run inside a WebView2 callback. Making a window there waits
/// for WebView2, which answers nothing until that callback returns: the main
/// thread then waits for ever and every command stops answering (turning on
/// the overlay froze the app this way). Going through another thread puts
/// `f` in the event loop's queue instead, after the callback.
pub fn later(app: &AppHandle, f: impl FnOnce() + Send + 'static) {
    let app = app.clone();
    tauri::async_runtime::spawn(async move {
        let _ = app.run_on_main_thread(f);
    });
}

/// Start again (a setting that needs it, an update). Not with the first
/// start's `--hidden` (the system start) or link: the app would come back
/// in the tray, which looks like a crash, or reopen an old link.
pub fn restart(app: &AppHandle) -> ! {
    app.state::<Shared>()
        .quitting
        .store(true, Ordering::Relaxed);
    if let Some(w) = window::main_window(app) {
        window::remember_place(&w);
    }
    app.state::<Shared>().config.lock().unwrap().save();
    app.cleanup_before_exit();
    let mut env = app.env();
    let mut first = true;
    env.args_os.retain(|a| {
        // the program itself stays
        let keep = first || {
            let a = a.to_string_lossy();
            a != "--hidden" && !a.contains("://")
        };
        first = false;
        keep
    });
    tauri::process::restart(&env)
}

/// A `zrzur://` link: the app opens on that page (deep_link.rs decides
/// which links are ours)
fn open_link(app: &AppHandle, link: &str) {
    let shared = app.state::<Shared>();
    let Some(path) = deep_link::app_path(link, shared.scheme) else {
        log::info!("ignored a link that is not one of ours");
        return;
    };
    let Ok(target) = shared.home.join(&path) else {
        return;
    };
    match window::main_window(app) {
        Some(w) => {
            let _ = w.navigate(target);
            bring_back(app);
        }
        None => *shared.pending_link.lock().unwrap() = Some(target),
    }
}

/// The page's commands, given to the app's own address only
fn page_capability(home: &Url) -> CapabilityBuilder {
    let origin = home.origin().ascii_serialization();
    let mut cap = CapabilityBuilder::new("zrzur-app")
        .remote(format!("{origin}/*"))
        // the view named main, not the window: a browser view inside the
        // main window (browser.rs) must never match (proposal 0041 §3)
        .webview(MAIN);
    for cmd in [
        "config-get",
        "config-set",
        "autostart-get",
        "autostart-set",
        "window-minimise",
        "window-maximise",
        "window-zoom",
        "window-drag",
        "window-close",
        "window-focus",
        "window-open",
        "browser-show",
        "browser-hide",
        "browser-close",
        "browser-go",
        "call-attention",
        "set-badge-count",
        "relaunch",
        "notify",
        "notify-close",
        "screen-sources",
        "screen-start",
        "screen-rate",
        "screen-stop",
        "sound-start",
        "sound-stop",
        "keys-status",
        "keys-set",
        "keys-feed",
        "keys-clear",
        "keys-ask-permission",
        "selftest-report",
        "activity",
        "overlay",
    ] {
        cap = cap.permission(format!("allow-{cmd}"));
    }
    cap
}

fn main() {
    // no debugger reaches the page in a build people get
    #[cfg(windows)]
    webview::lock_inspection();

    // Linux with NVIDIA's own driver: WebKitGTK's DMA-BUF renderer often
    // shows a blank window there; the older path draws reliably
    #[cfg(target_os = "linux")]
    if std::env::var_os("WEBKIT_DISABLE_DMABUF_RENDERER").is_none()
        && std::path::Path::new("/proc/driver/nvidia").exists()
    {
        std::env::set_var("WEBKIT_DISABLE_DMABUF_RENDERER", "1");
    }

    let home = app_url::current();
    let scheme = app_url::link_scheme(&home);

    let mut builder = tauri::Builder::default()
        // a second start brings the first one back (and passes its link on:
        // the deep-link plugin hands it to on_open_url)
        .plugin(tauri_plugin_single_instance::init(|app, _args, _cwd| {
            bring_back(app)
        }))
        .plugin(tauri_plugin_deep_link::init())
        .plugin(
            tauri_plugin_log::Builder::new()
                .level(if cfg!(debug_assertions) {
                    log::LevelFilter::Debug
                } else {
                    log::LevelFilter::Info
                })
                .max_file_size(2_000_000)
                .rotation_strategy(tauri_plugin_log::RotationStrategy::KeepOne)
                .timezone_strategy(tauri_plugin_log::TimezoneStrategy::UseLocal)
                .build(),
        )
        .plugin(tauri_plugin_autostart::init(
            MacosLauncher::LaunchAgent,
            Some(vec!["--hidden"]),
        ))
        .plugin(tauri_plugin_opener::init())
        .plugin(tauri_plugin_notification::init());
    if let Some(updates) = updater::plugin() {
        builder = builder.plugin(updates);
    }

    let app = builder
        .manage(Shared {
            config: Mutex::new(config::Config::load()),
            home,
            scheme,
            quitting: AtomicBool::new(false),
            low_memory: AtomicBool::new(false),
            off_screen: AtomicBool::new(false),
            revealed: AtomicBool::new(false),
            pending_link: Mutex::new(None),
        })
        .manage(updater::Pending::default())
        .manage(browser::Browser::default())
        .invoke_handler(tauri::generate_handler![
            commands::config_get,
            commands::config_set,
            commands::autostart_get,
            commands::autostart_set,
            commands::window_minimise,
            commands::window_maximise,
            commands::window_zoom,
            commands::window_drag,
            commands::window_close,
            commands::window_focus,
            commands::window_open,
            commands::browser_show,
            commands::browser_hide,
            commands::browser_close,
            commands::browser_go,
            commands::call_attention,
            commands::set_badge_count,
            commands::relaunch,
            commands::notify,
            commands::notify_close,
            commands::screen_sources,
            commands::screen_start,
            commands::screen_rate,
            commands::screen_stop,
            commands::sound_start,
            commands::sound_stop,
            commands::keys_status,
            commands::keys_set,
            commands::keys_feed,
            commands::keys_clear,
            commands::keys_ask_permission,
            commands::selftest_report,
            activity::activity,
            overlay::overlay,
            overlay::overlay_action,
            updater::update_check,
            updater::update_install,
        ])
        .setup(|app| {
            let handle = app.handle().clone();
            let shared = app.state::<Shared>();
            log::info!(
                "Zrzur {} ({}) on {} {}, Tauri {}, web view {}",
                build_info::VERSION,
                build_info::short_commit(),
                std::env::consts::OS,
                std::env::consts::ARCH,
                tauri::VERSION,
                tauri::webview_version().unwrap_or_default()
            );
            app.add_capability(page_capability(&shared.home))?;
            // the overlay's own page (its windows are `overlay-<n>`): its
            // actions, and nothing else
            app.add_capability(
                CapabilityBuilder::new("zrzur-overlay")
                    .local(true)
                    .window(format!("{}-*", overlay::LABEL))
                    .permission("allow-overlay-action"),
            )?;
            // rich presence: nothing runs until the page says the person shares
            app.manage(activity::Activity::new(handle.clone()));
            // the game overlay: no window until there is a call to show
            app.manage(overlay::Overlay::new(handle.clone()));

            #[cfg(windows)]
            toast::register(include_bytes!("../../assets/desktop/icon.png"));

            // the first start after the move from Electron: settings kept
            {
                let mut c = shared.config.lock().unwrap();
                if c.first_launch {
                    c.first_launch = false;
                    c.save();
                }
            }

            let keys_app = handle.clone();
            app.manage(keys::Keys::new(move |event| match event {
                keys::Event::Action(action, down) => {
                    commands::send_keys_action(&keys_app, action, down)
                }
                keys::Event::Status(status) => commands::send_keys_status(&keys_app, status),
            }));
            let power_app = handle.clone();
            power::watch(move || {
                if let Some(k) = power_app.try_state::<keys::Keys>() {
                    k.release();
                }
            });

            // links: the one this start came with, and later ones
            // make sure the system sends this scheme to this copy; a
            // development build only when asked (ZRZUR_REGISTER_LINKS=1), so
            // running it does not take the links from the installed app
            #[cfg(any(windows, target_os = "linux"))]
            if !cfg!(debug_assertions)
                || std::env::var("ZRZUR_REGISTER_LINKS").is_ok_and(|v| v == "1")
            {
                if let Err(e) = app.deep_link().register_all() {
                    log::warn!("link scheme not registered: {e}");
                }
            }
            if let Ok(Some(urls)) = app.deep_link().get_current() {
                if let Some(link) = urls.first() {
                    if let Some(path) = deep_link::app_path(link.as_str(), shared.scheme) {
                        *shared.pending_link.lock().unwrap() = shared.home.join(&path).ok();
                    }
                }
            }
            let link_app = handle.clone();
            app.deep_link().on_open_url(move |event| {
                if let Some(link) = event.urls().first() {
                    open_link(&link_app, link.as_str());
                }
            });

            menu::install(&handle)?;
            let start = shared.pending_link.lock().unwrap().take();
            let window = window::create(&handle, start)?;
            tray::create(&handle)?;

            let w = window.clone();
            window.on_window_event(move |event| {
                let app = w.app_handle();
                let shared = app.state::<Shared>();
                match event {
                    WindowEvent::CloseRequested { api, .. } => {
                        window::remember_place(&w);
                        shared.config.lock().unwrap().save();
                        let to_tray = shared.config.lock().unwrap().minimise_to_tray;
                        if to_tray && !shared.quitting.load(Ordering::Relaxed) {
                            api.prevent_close();
                            window::hide_to_tray(&w);
                        } else {
                            // the whole app: the overlay's window (made
                            // during a call) would keep it running without
                            // a page behind it
                            api.prevent_close();
                            quit(app);
                        }
                    }
                    WindowEvent::Moved(_) => {
                        window::remember_place(&w);
                        browser::follow(app);
                    }
                    WindowEvent::Resized(_) => {
                        window::remember_place(&w);
                        browser::follow(app);
                        // minimised: as little memory as when hidden in the
                        // tray; back on screen: normal again
                        window::sync_memory(&w);
                    }
                    WindowEvent::Focused(true) => {
                        window::sync_memory(&w);
                        // back from System Settings (macOS): the answer may have changed
                        #[cfg(target_os = "macos")]
                        if let Some(k) = app.try_state::<keys::Keys>() {
                            commands::send_keys_status(app, k.status());
                        }
                    }
                    _ => {}
                }
            });
            Ok(())
        })
        .build(tauri::generate_context!())
        .expect("Zrzur could not start");

    app.run(|app, event| match event {
        RunEvent::Exit => {
            app.state::<Shared>().config.lock().unwrap().save();
            app.state::<std::sync::Arc<activity::Activity>>().shutdown();
            app.state::<std::sync::Arc<overlay::Overlay>>().shutdown();
        }
        // macOS: a click on the Dock icon brings the hidden window back
        #[cfg(target_os = "macos")]
        RunEvent::Reopen { .. } => bring_back(app),
        _ => {}
    });
}

#[cfg(test)]
mod tests {
    /// Every task for the main thread goes through `later`: called inline
    /// from a command or a page handler, one that makes a window hangs the app
    #[test]
    fn main_thread_tasks_wait_their_turn() {
        for (name, src) in [
            ("overlay.rs", include_str!("overlay.rs")),
            ("window.rs", include_str!("window.rs")),
            ("sign_in.rs", include_str!("sign_in.rs")),
            ("toast.rs", include_str!("toast.rs")),
            ("tray.rs", include_str!("tray.rs")),
            ("commands.rs", include_str!("commands.rs")),
        ] {
            assert!(
                !src.contains(".run_on_main_thread("),
                "{name}: use crate::later instead of run_on_main_thread"
            );
        }
    }
}
