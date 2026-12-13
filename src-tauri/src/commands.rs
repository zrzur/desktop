//! What the page may ask of the app (was the Electron app's `ipcMain`
//! handlers). The page side is `src/bridge/`. Which page may call which is
//! decided by the capabilities (main.rs, `capabilities/`): the Zrzur page
//! all of these, the app's own first page its window buttons and the
//! update step, any other page nothing.

use std::path::PathBuf;

use tauri::{AppHandle, Manager, State, UserAttentionType, WebviewWindow};
use tauri_plugin_autostart::ManagerExt;

use crate::{keys, tray, window, Shared};

/// The settings now: the start data the bridge was given is the window's
/// first one, old after a change and a reload
#[tauri::command]
pub fn config_get(shared: State<Shared>) -> serde_json::Value {
    serde_json::to_value(shared.config.lock().unwrap().snapshot()).unwrap_or_default()
}

/// The page's zoom: Ctrl and plus / minus / 0, Ctrl and the wheel (the
/// bridge reads the keys; WebView2's own are off with the browser keys).
/// One step is 10 %, from 50 % to 300 %; 0 is back to 100 %.
#[tauri::command]
pub fn window_zoom(window: WebviewWindow, step: i32) {
    static ZOOM: std::sync::Mutex<f64> = std::sync::Mutex::new(1.0);
    let mut z = ZOOM.lock().unwrap();
    *z = if step == 0 {
        1.0
    } else {
        ((*z + 0.1 * f64::from(step.signum())) * 10.0).round() / 10.0
    }
    .clamp(0.5, 3.0);
    let _ = window.set_zoom(*z);
}

/// A setting changed in the page (Desktop settings)
#[tauri::command]
pub fn config_set(config: serde_json::Value, shared: State<Shared>, app: AppHandle) {
    // the Desktop settings page may change the overlay as the tray does
    let overlay_changed = config
        .as_object()
        .is_some_and(|m| m.keys().any(|k| k.starts_with("overlay")));
    let language_changed = {
        let mut c = shared.config.lock().unwrap();
        let changed = c.apply(&config);
        c.save();
        changed
    };
    if overlay_changed {
        app.state::<std::sync::Arc<crate::overlay::Overlay>>()
            .settings_changed();
        tray::refresh(&app);
    }
    // the app said its language: the tray and the macOS menu bar speak it too
    if language_changed {
        tray::refresh(&app);
        crate::menu::refresh(&app);
    }
}

#[tauri::command]
pub fn autostart_get(app: AppHandle) -> bool {
    app.autolaunch().is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn autostart_set(on: bool, app: AppHandle) -> bool {
    let a = app.autolaunch();
    let _ = if on { a.enable() } else { a.disable() };
    a.is_enabled().unwrap_or(false)
}

#[tauri::command]
pub fn window_minimise(window: WebviewWindow) {
    let _ = window.minimize();
}

#[tauri::command]
pub fn window_maximise(window: WebviewWindow) {
    if window.is_maximized().unwrap_or(false) {
        let _ = window.unmaximize();
    } else {
        let _ = window.maximize();
    }
}

/// The page's title bar was pressed: the window moves with the mouse (and
/// snaps to the screen's edges, as a system title bar does)
#[tauri::command]
pub fn window_drag(window: WebviewWindow) {
    let _ = window.start_dragging();
}

#[tauri::command]
pub fn window_close(window: WebviewWindow) {
    let _ = window.close();
}

/// A place of the app in a window of its own (proposal 0040). Async: a
/// window is never built inside a call the main thread waits on (see
/// `crate::later`)
#[tauri::command]
pub async fn window_open(app: AppHandle, path: String) -> Result<(), String> {
    crate::side_window::open(&app, &path)
}

/// The browser inside the app (proposal 0041). Async like `window_open`:
/// a view is built on the main thread, which must not be waiting on us.
#[tauri::command]
pub async fn browser_show(
    app: AppHandle,
    id: u32,
    url: String,
    rect: crate::browser::Rect,
) -> Result<(), String> {
    crate::browser::show(&app, id, &url, rect)
}

#[tauri::command]
pub async fn browser_hide(app: AppHandle, id: u32) {
    crate::browser::hide(&app, id);
}

#[tauri::command]
pub async fn browser_close(app: AppHandle, id: u32) {
    crate::browser::close(&app, id);
}

#[tauri::command]
pub async fn browser_go(
    app: AppHandle,
    id: u32,
    action: String,
    url: Option<String>,
) -> Result<(), String> {
    crate::browser::go(&app, id, &action, url.as_deref())
}

#[tauri::command]
pub fn window_focus(app: AppHandle) {
    window::bring_back(&app);
}

/// A call rings: the taskbar button flashes until the window is used (or
/// the ringing stops); a focused window does not flash
#[tauri::command]
pub fn call_attention(on: bool, window: WebviewWindow) {
    let focused = window.is_focused().unwrap_or(false);
    let _ = window.request_user_attention((on && !focused).then_some(UserAttentionType::Critical));
}

/// Unread count: the number in a pink circle on the Windows taskbar button, the number
/// on the macOS Dock icon (and Linux launchers that show one), the tray tip
#[tauri::command]
pub fn set_badge_count(count: i64, window: WebviewWindow, app: AppHandle) {
    let count = count.clamp(0, 99_999);
    // the number in a pink circle, drawn at the size the taskbar shows it
    // (the small icon size: drawn larger, Windows shrank the digits away)
    #[cfg(windows)]
    let _ = window.set_overlay_icon((count > 0).then(|| {
        use windows_sys::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};
        let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.clamp(16, 64) as u32;
        tauri::image::Image::new_owned(crate::badge::count_picture(count, size), size, size)
    }));
    #[cfg(not(windows))]
    let _ = window.set_badge_count((count > 0).then_some(count));
    tray::set_unread(&app, count);
}

/// Settings that need a restart offer one (Desktop settings page)
#[tauri::command]
pub fn relaunch(app: AppHandle) {
    crate::restart(&app);
}

// --- self-test: started with ZRZUR_DESKTOP_SELFTEST=<file>, the page reports
// what the web view gives it (WebRTC, microphone, notifications, the
// bridge), the app writes that to the file and quits ---

pub fn selftest_file() -> Option<PathBuf> {
    std::env::var_os("ZRZUR_DESKTOP_SELFTEST")
        .filter(|v| !v.is_empty())
        .map(PathBuf::from)
}

#[tauri::command]
pub fn selftest_report(report: serde_json::Value, app: AppHandle) {
    let Some(file) = selftest_file() else { return };
    let mut report = report;
    report["shell"] = serde_json::json!({
        "os": std::env::consts::OS,
        "arch": std::env::consts::ARCH,
        "tauri": tauri::VERSION,
        "webview": tauri::webview_version().unwrap_or_default(),
        "desktop": crate::build_info::VERSION,
    });
    let _ = std::fs::write(
        &file,
        serde_json::to_vec_pretty(&report).unwrap_or_default(),
    );
    // stay open when asked, to measure memory afterwards
    if std::env::var_os("ZRZUR_DESKTOP_SELFTEST_STAY").is_none() {
        crate::quit(&app);
    }
}

// --- keys that work in games (see keys.rs) ---

#[tauri::command]
pub fn keys_status(keys: State<keys::Keys>) -> keys::Status {
    keys.status()
}

#[tauri::command]
pub fn keys_set(binds: serde_json::Value, keys: State<keys::Keys>) -> keys::Status {
    keys.set(&binds)
}

#[tauri::command]
pub fn keys_feed(code: String, down: bool, keys: State<keys::Keys>) {
    keys.feed(&code, down);
}

#[tauri::command]
pub fn keys_clear(keys: State<keys::Keys>, app: AppHandle) {
    keys.stop();
    send_keys_status(&app, keys.status());
}

#[tauri::command]
pub fn keys_ask_permission(keys: State<keys::Keys>) -> keys::Status {
    keys.ask_permission()
}

/// Tells the page (only the app's own page has the receiver)
pub fn send_keys_status(app: &AppHandle, status: keys::Status) {
    if let (Some(w), Ok(json)) = (window::main_window(app), serde_json::to_string(&status)) {
        let _ = w.eval(format!(
            "window.__zrzurKeys&&window.__zrzurKeys.status({json})"
        ));
    }
}

pub fn send_keys_action(app: &AppHandle, action: keys::Action, down: bool) {
    if let Some(w) = window::main_window(app) {
        // the page cannot always tell whether it is in front; the system can
        let focused = w.is_focused().unwrap_or(false);
        let _ = w.eval(format!(
            "window.__zrzurKeys&&window.__zrzurKeys.event({:?},{down},{focused})",
            action.name()
        ));
    }
}

// --- notifications ---

/// A system notification from the page's stand-in (bridge): Windows' own
/// toasts with the person's picture and a click that opens the chat
/// (WebView2 shows none), the system's notifications elsewhere
#[tauri::command]
#[allow(clippy::too_many_arguments, unused_variables)]
pub fn notify(
    id: u32,
    title: String,
    body: String,
    icon: Option<String>,
    silent: bool,
    sticky: bool,
    tag: Option<String>,
    app: AppHandle,
) {
    let title: String = title.chars().take(200).collect();
    let body: String = body.chars().take(1000).collect();
    #[cfg(windows)]
    {
        use base64::Engine;
        let icon = icon
            .filter(|i| i.len() < 700_000)
            .and_then(|i| base64::engine::general_purpose::STANDARD.decode(i).ok())
            .unwrap_or_default();
        let tag: String = tag.unwrap_or_default().chars().take(64).collect();
        let notice = crate::toast::Notice {
            id,
            title,
            body,
            icon,
            silent,
            sticky,
            tag,
            click: None,
        };
        // shown from a thread of its own: from the window's thread Windows
        // put them in the notification centre without the pop-up
        let h = app.clone();
        std::thread::spawn(move || crate::toast::show(&h, notice));
    }
    #[cfg(not(windows))]
    {
        use tauri_plugin_notification::NotificationExt;
        let mut n = app.notification().builder().title(title).body(body);
        if silent {
            n = n.silent();
        }
        let _ = n.show();
    }
}

/// The page closed a notification it showed
#[tauri::command]
#[allow(unused_variables)]
pub fn notify_close(id: u32) {
    #[cfg(windows)]
    std::thread::spawn(move || crate::toast::close(id));
}

// --- screen sharing (Windows: screen.rs, loopback.rs) ---

/// What can be shared, with a picture of each; elsewhere the web view's own
/// picker asks
#[tauri::command]
pub async fn screen_sources() -> Vec<serde_json::Value> {
    #[cfg(windows)]
    {
        let list = tauri::async_runtime::spawn_blocking(crate::screen::sources)
            .await
            .unwrap_or_default();
        list.into_iter()
            .filter_map(|s| serde_json::to_value(s).ok())
            .collect()
    }
    #[cfg(not(windows))]
    Vec::new()
}

#[tauri::command]
#[allow(unused_variables)]
pub async fn screen_start(
    id: String,
    fps: u32,
    app: AppHandle,
) -> Result<serde_json::Value, String> {
    #[cfg(windows)]
    {
        let started = crate::screen::start(&app, &id, fps.clamp(1, crate::screen::MAX_FPS))?;
        serde_json::to_value(started).map_err(|e| e.to_string())
    }
    #[cfg(not(windows))]
    Err("not available on this system".into())
}

#[tauri::command]
#[allow(unused_variables)]
pub async fn screen_rate(session: u32, fps: u32) {
    #[cfg(windows)]
    crate::screen::set_rate(session, fps.clamp(1, crate::screen::MAX_FPS));
}

#[tauri::command]
#[allow(unused_variables)]
pub async fn screen_stop(session: u32, app: AppHandle) {
    // 0: whatever is running (a page that went away left it)
    #[cfg(windows)]
    crate::screen::stop(&app, (session != 0).then_some(session), false);
}

/// The computer's sound for a screen share, without this app's own
#[tauri::command]
#[allow(unused_variables)]
pub async fn sound_start(app: AppHandle) -> Result<u32, String> {
    #[cfg(windows)]
    {
        tauri::async_runtime::spawn_blocking(move || crate::loopback::start(&app))
            .await
            .map_err(|e| e.to_string())?
    }
    #[cfg(not(windows))]
    Err("not available on this system".into())
}

#[tauri::command]
#[allow(unused_variables)]
pub async fn sound_stop(session: u32) {
    #[cfg(windows)]
    crate::loopback::stop((session != 0).then_some(session));
}
