//! The main window (was `src/native/window.ts`): the Zrzur page from its
//! own address, behind the app's own first page (`pages/index.html`: the
//! logo, then the app; a page that keeps trying when the address does not
//! answer, never a browser error).

use std::path::{Path, PathBuf};
use std::sync::atomic::Ordering;

use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::window::Color;
use tauri::{
    AppHandle, LogicalPosition, LogicalSize, Manager, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};
use url::Url;

use crate::window_place::{self, Area, Saved};
use crate::{keys, sign_in, strings, tray, webview, Shared, MAIN};

pub fn main_window(app: &AppHandle) -> Option<WebviewWindow> {
    app.get_webview_window(MAIN)
}

/// Back on screen and in front (tray, notification click, second start, link)
pub fn bring_back(app: &AppHandle) {
    if let Some(w) = main_window(app) {
        // after a hidden start: maximised again if it was
        reveal(&w);
        let _ = w.unminimize();
        let _ = w.show();
        let _ = w.set_focus();
        sync_memory(&w);
        crate::browser::stow(app, false);
    }
    tray::refresh(app);
}

pub fn hide_to_tray(w: &WebviewWindow) {
    let _ = w.hide();
    crate::browser::stow(w.app_handle(), true);
    sync_memory(w);
    tray::refresh(w.app_handle());
}

/// The tray icon's click: away when it is in front, else back to the front
/// (minimised or behind other windows it comes back, not into the tray)
pub fn toggle(app: &AppHandle) {
    match main_window(app) {
        Some(w)
            if w.is_visible().unwrap_or(false)
                && !w.is_minimized().unwrap_or(false)
                && w.is_focused().unwrap_or(false) =>
        {
            hide_to_tray(&w)
        }
        _ => bring_back(app),
    }
}

/// How long the window stays off screen before the web view gives memory
/// back: dropping it at once made every quick trip to the tray cost a
/// rebuild of the page's pictures on the way back (felt as lag)
const LOW_MEMORY_AFTER: std::time::Duration = std::time::Duration::from_secs(120);

/// Off screen (hidden in the tray or minimised): the page is told at once,
/// and after two minutes the web view gives memory back; on screen always
/// visible and normal, whichever way it came back
pub fn sync_memory(w: &WebviewWindow) {
    let off = !w.is_visible().unwrap_or(true) || w.is_minimized().unwrap_or(false);
    let shared = w.state::<Shared>();
    if shared.off_screen.swap(off, Ordering::Relaxed) != off {
        webview::set_shown(w, !off);
    }
    if !off {
        if shared.low_memory.swap(false, Ordering::Relaxed) {
            webview::memory_level(w, false);
        }
        return;
    }
    let w = w.clone();
    tauri::async_runtime::spawn(async move {
        tokio::time::sleep(LOW_MEMORY_AFTER).await;
        let shared = w.state::<Shared>();
        let still_off = shared.off_screen.load(Ordering::Relaxed);
        if still_off && !shared.low_memory.swap(true, Ordering::Relaxed) {
            webview::memory_level(&w, true);
        }
    });
}

/// Who draws the frame on the first page: "system", "own" or "mac"
fn frame(custom: bool) -> &'static str {
    if cfg!(target_os = "macos") {
        "mac"
    } else if custom {
        "own"
    } else {
        "system"
    }
}

/// The app's first page, in the app's language, going to `to` (an app page)
/// or the app's start; `failed`: the address did not load a moment ago
pub fn local_page(app: &AppHandle, to: Option<&Url>, failed: bool) -> Url {
    let shared = app.state::<Shared>();
    let config = shared.config.lock().unwrap().clone();
    #[cfg(windows)]
    let base = "http://tauri.localhost/index.html";
    #[cfg(not(windows))]
    let base = "tauri://localhost/index.html";
    let mut u = Url::parse(base).expect("local page");
    {
        let mut q = u.query_pairs_mut();
        q.append_pair("lang", strings::language(&config.language));
        q.append_pair("app", shared.home.as_str());
        q.append_pair("frame", frame(config.custom_frame));
        if let Some(to) = to {
            q.append_pair("to", to.as_str());
        }
        if failed {
            q.append_pair("failed", "1");
        }
    }
    u
}

pub fn is_local(u: &Url) -> bool {
    u.scheme() == "tauri" || u.host_str() == Some("tauri.localhost")
}

/// Where the main window may go by itself: the app, its first page, and
/// the page's own in-memory addresses
pub fn may_show(u: &Url, home: &Url) -> bool {
    u.origin() == home.origin() || is_local(u) || matches!(u.scheme(), "about" | "data" | "blob")
}

/// A file the app downloads goes to the Downloads folder, under a name that
/// is not taken yet ("photo.png", then "photo (1).png" …)
pub fn download_place(dir: &Path, suggested: &Path, url: &Url) -> PathBuf {
    let name = suggested
        .file_name()
        .map(|n| n.to_string_lossy().to_string())
        .filter(|n| !n.is_empty())
        .or_else(|| url.path_segments()?.next_back().map(|s| s.to_string()))
        .filter(|n| !n.is_empty() && n != "." && n != "..")
        .unwrap_or_else(|| "download".into());
    // only the name: never a folder from the server
    let name: String = name
        .chars()
        .map(|c| {
            if matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') || c.is_control() {
                '_'
            } else {
                c
            }
        })
        .collect();
    let path = Path::new(&name);
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().to_string())
        .unwrap_or(name.clone());
    let ext = path
        .extension()
        .map(|e| format!(".{}", e.to_string_lossy()))
        .unwrap_or_default();
    let mut candidate = dir.join(&name);
    let mut n = 1;
    while candidate.exists() && n < 1000 {
        candidate = dir.join(format!("{stem} ({n}){ext}"));
        n += 1;
    }
    // past the numbered names: a time-stamped name, never an existing file
    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let mut k = 0u32;
    while candidate.exists() {
        candidate = dir.join(format!("{stem} ({stamp}-{k}){ext}"));
        k += 1;
    }
    candidate
}

/// Links away from the app open in the browser, never inside the window;
/// nothing with a name and password in it
pub fn open_outside(u: &Url) {
    if matches!(u.scheme(), "http" | "https" | "mailto")
        && u.username().is_empty()
        && u.password().is_none()
    {
        let _ = tauri_plugin_opener::open_url(u.as_str(), None::<&str>);
    }
}

/// Screens' work areas in logical pixels (as Electron measured them)
pub(crate) fn areas(app: &AppHandle) -> (Vec<Area>, Option<Area>) {
    let logical = |m: &tauri::Monitor| {
        let s = m.scale_factor();
        let r = m.work_area();
        Area {
            x: r.position.x as f64 / s,
            y: r.position.y as f64 / s,
            width: r.size.width as f64 / s,
            height: r.size.height as f64 / s,
        }
    };
    let all = app
        .available_monitors()
        .unwrap_or_default()
        .iter()
        .map(logical)
        .collect();
    let primary = app.primary_monitor().ok().flatten().map(|m| logical(&m));
    (all, primary)
}

/// The web view's switches, fixed for the run: every web view of the app
/// shares one browser (WebView2 refuses a second one with other switches),
/// so the overlay's window takes the same.
///
/// The same switches wry uses by default, except SmartScreen: it stays on
/// for the browser's views (proposal 0041), and the app's own views turn
/// its address check off (`webview::no_address_check`). And, like the Electron app's
/// `backgroundThrottling: false`, a hidden window keeps its timers: the
/// gateway pings every 20 s, and Chromium slows hidden pages' timers to
/// once a minute after 5 minutes (the connection would drop in the tray).
/// No GPU when the person switched hardware acceleration off (it changes
/// with a restart only).
pub fn browser_args(config: &crate::config::Config) -> String {
    static ARGS: std::sync::OnceLock<String> = std::sync::OnceLock::new();
    ARGS.get_or_init(|| {
        let mut args = [
            "--disable-features=msWebOOUI,msPdfOOUI,IntensiveWakeUpThrottling",
            "--disable-background-timer-throttling",
            "--disable-renderer-backgrounding",
            "--disable-backgrounding-occluded-windows",
        ]
        .join(" ");
        if !config.hardware_acceleration {
            args.push_str(" --disable-gpu");
        }
        args
    })
    .clone()
}

/// Windows' own title bar (the person turned Zrzur's off): dark like the
/// app's ground, not white over it with Windows in light mode (Maher,
/// 2026-12-13). Only the bar: the page keeps its own light or dark.
#[cfg(windows)]
fn dark_caption(w: &WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    let Ok(hwnd) = w.hwnd() else { return };
    const DWMWA_USE_IMMERSIVE_DARK_MODE: u32 = 20;
    const DWMWA_CAPTION_COLOR: u32 = 35;
    // COLORREF is 0x00BBGGRR: the app's ground, #0D0E16
    let caption: u32 = 0x0016_0E0D;
    let dark: u32 = 1;
    for (attr, value) in [
        (DWMWA_USE_IMMERSIVE_DARK_MODE, dark),
        (DWMWA_CAPTION_COLOR, caption),
    ] {
        // SAFETY: our own window, a 4-byte value as the attribute wants
        unsafe {
            DwmSetWindowAttribute(
                hwnd.0 as _,
                attr,
                &value as *const u32 as *const core::ffi::c_void,
                4,
            );
        }
    }
}

/// Windows: the small and the large icon, each drawn from the icon file in
/// the program at its own size. Only the small one was set (from one large
/// picture): Task Manager and Alt-Tab, which ask for the large one, showed
/// a broken picture (owner, 2026-12-05).
#[cfg(windows)]
fn set_window_icons(w: &WebviewWindow) {
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetSystemMetrics, LoadImageW, SendMessageW, ICON_BIG, ICON_SMALL, IMAGE_ICON,
        LR_DEFAULTCOLOR, SM_CXICON, SM_CXSMICON, WM_SETICON,
    };
    let Ok(hwnd) = w.hwnd() else { return };
    let hwnd = hwnd.0 as windows_sys::Win32::Foundation::HWND;
    unsafe {
        let module = GetModuleHandleW(std::ptr::null());
        // the icon resource Tauri's build puts in the program (id 32512)
        let id = 32512usize as *const u16;
        for (which, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
            let size = GetSystemMetrics(metric);
            let icon = LoadImageW(module, id, IMAGE_ICON, size, size, LR_DEFAULTCOLOR);
            if !icon.is_null() {
                SendMessageW(hwnd, WM_SETICON, which as usize, icon as isize);
            }
        }
    }
}

pub fn create(app: &AppHandle, start: Option<Url>) -> tauri::Result<WebviewWindow> {
    let shared = app.state::<Shared>();
    let config = shared.config.lock().unwrap().clone();
    let home = shared.home.clone();
    let origin = home.origin().ascii_serialization();
    let hidden = starts_hidden(&config);

    let args = browser_args(&config);

    let first = local_page(app, start.as_ref(), false);
    let nav_home = home.clone();
    let nav_app = app.clone();
    let popup_home = home.clone();
    let popup_app = app.clone();
    let download_app = app.clone();

    // where and how big: the place it had, when that still fits on a
    // screen; else 1280×720 in the middle of the main screen
    let (all, primary) = areas(app);
    let primary = primary.or_else(|| all.first().copied()).unwrap_or(Area {
        x: 0.0,
        y: 0.0,
        width: 1920.0,
        height: 1080.0,
    });
    let ws = &config.window_state;
    let saved = (ws.width > 0.0 && ws.height > 0.0).then_some(Saved {
        x: ws.x,
        y: ws.y,
        width: ws.width,
        height: ws.height,
        maximised: ws.is_maximised,
    });
    let place = window_place::place(saved, &all, &primary);

    let mut builder = WebviewWindowBuilder::new(app, MAIN, WebviewUrl::CustomProtocol(first))
        .title(crate::identity::NAME)
        .devtools(crate::webview::INSPECT)
        // files dragged in belong to the page (a picture dropped into a
        // chat), not to Tauri's own drop events
        .disable_drag_drop_handler()
        // Ctrl/Cmd + and −, as in the Electron app
        .zoom_hotkeys_enabled(true)
        .on_download(move |_wv, event| match event {
            DownloadEvent::Requested { url, destination } => match dirs::download_dir() {
                Some(dir) => {
                    *destination = download_place(&dir, destination, &url);
                    true
                }
                None => false,
            },
            DownloadEvent::Finished { path, success, .. } => {
                if success {
                    if let Some(name) = path.as_ref().and_then(|p| p.file_name()) {
                        use tauri_plugin_notification::NotificationExt;
                        let shared = download_app.state::<Shared>();
                        let lang = strings::language(&shared.config.lock().unwrap().language);
                        let _ = download_app
                            .notification()
                            .builder()
                            .title(strings::text(lang, "downloaded"))
                            .body(name.to_string_lossy())
                            .show();
                    }
                }
                true
            }
            _ => true,
        })
        .inner_size(place.width, place.height)
        .position(place.x, place.y)
        .min_inner_size(place.min_width, place.min_height)
        // the app's own ground (--surface-frame), so no other colour flashes
        .background_color(Color(0x0D, 0x0E, 0x16, 0xFF))
        // light or dark as the system is
        .theme(None)
        .visible(false)
        .additional_browser_args(&args)
        // macOS 14+: WKWebView would suspend a hidden page after a few minutes
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        .initialization_script(crate::bridge::script(&config, &origin))
        .on_navigation(move |u| {
            if may_show(u, &nav_home) {
                return true;
            }
            // Settings › Connections: a service's sign-in opens in its own
            // window; any other site in the browser
            if sign_in::is_start(u.as_str()) {
                let app = nav_app.clone();
                let (to, home) = (u.clone(), nav_home.clone());
                crate::later(&nav_app, move || sign_in::open(&app, to, home));
            } else {
                open_outside(u);
            }
            false
        })
        .on_new_window(move |u, _features| {
            // a page of the app opens in the window, as in the Electron
            // app; anything else in the browser, never a second window
            if !u.username().is_empty() || u.password().is_some() {
                return NewWindowResponse::Deny;
            }
            if u.origin() == popup_home.origin() {
                let h = popup_app.clone();
                crate::later(&popup_app, move || {
                    if let Some(w) = main_window(&h) {
                        let _ = w.navigate(u);
                    }
                });
            } else {
                open_outside(&u);
            }
            NewWindowResponse::Deny
        })
        .on_page_load(move |w, payload| {
            // a new page (reload, the app after the first page) holds no binds
            if payload.event() == PageLoadEvent::Started {
                if let Some(k) = w.app_handle().try_state::<keys::Keys>() {
                    k.stop();
                }
                // nor a call: the old page's call ended with it, and the new
                // page only reports a call it joins (the overlay would keep
                // showing the old one until the app quits)
                if let Some(o) = w
                    .app_handle()
                    .try_state::<std::sync::Arc<crate::overlay::Overlay>>()
                {
                    o.set_call(None);
                }
                // nor a video: the views belonged to the old page (they
                // would play on, out of sight, with nothing to close them)
                if w.label() == crate::MAIN {
                    crate::browser::close_all(w.app_handle());
                }
            }
            // the first page only: a later load (a reload after a crash,
            // the offline page trying again) must not pull the window out
            // of the tray in front of a game
            if payload.event() == PageLoadEvent::Finished
                && !hidden
                && !w.state::<Shared>().revealed.load(Ordering::Relaxed)
            {
                reveal(&w);
            }
        });

    #[cfg(not(windows))]
    {
        let perm_origin = origin.clone();
        builder = builder.on_permission_request(move |wv, kind| {
            webview::permission_answer(wv.url().ok(), &perm_origin, kind)
        });
    }

    // the frame: the page's own title bar (Windows, Linux), or macOS' own
    // buttons over the page where macOS puts them. No custom position: tao
    // moves them by resizing the title bar container, and on current macOS
    // that left them on the window's top edge, half outside it (owner,
    // 2026-12-10). The page keeps 72 px free for them in its 32 px bar.
    #[cfg(target_os = "macos")]
    {
        builder = builder
            .title_bar_style(tauri::TitleBarStyle::Overlay)
            .hidden_title(true);
    }
    #[cfg(not(target_os = "macos"))]
    {
        builder = builder.decorations(!config.custom_frame).shadow(true);
    }
    let window = builder.build()?;
    if hidden {
        sync_memory(&window);
    }
    #[cfg(windows)]
    set_window_icons(&window);
    #[cfg(windows)]
    if !config.custom_frame {
        dark_caption(&window);
    }
    webview::app_not_browser(&window);
    webview::answer_permissions(&window, origin);
    webview::no_address_check(&window);
    webview::enable_calls(&window);
    webview::recover_on_failure(&window);
    webview::follow_page_fullscreen(&window);
    Ok(window)
}

/// The first time on screen (the page has painted, or the first trip out of
/// the tray after a hidden start): maximised if it was
fn reveal(w: &WebviewWindow) {
    if w.state::<Shared>().revealed.swap(true, Ordering::Relaxed) {
        return;
    }
    let maximised = w
        .state::<Shared>()
        .config
        .lock()
        .unwrap()
        .window_state
        .is_maximised;
    if maximised {
        let _ = w.maximize();
    }
    let _ = w.show();
    let _ = w.set_focus();
    tray::refresh(w.app_handle());
}

/// Started with --hidden (the system start) or "start minimised to tray"
pub fn starts_hidden(config: &crate::config::Config) -> bool {
    config.start_minimised_to_tray || std::env::args().any(|a| a == "--hidden")
}

/// The window's place, in Electron's units (logical pixels); not while
/// maximised or minimised, so it comes back to its normal size
pub fn remember_place(w: &WebviewWindow) {
    let shared = w.state::<Shared>();
    let mut c = shared.config.lock().unwrap();
    // minimised or in the tray says nothing of maximised (Windows counts a
    // minimised window as not maximised): keep what was known
    if w.is_minimized().unwrap_or(false) || !w.is_visible().unwrap_or(false) {
        return;
    }
    let maximised = w.is_maximized().unwrap_or(false);
    c.window_state.is_maximised = maximised;
    if maximised {
        return;
    }
    let scale = w.scale_factor().unwrap_or(1.0);
    if let (Ok(p), Ok(s)) = (w.outer_position(), w.inner_size()) {
        let p: LogicalPosition<f64> = p.to_logical(scale);
        let s: LogicalSize<f64> = s.to_logical(scale);
        // on its way to maximised, Windows moves and sizes the window before
        // it counts as maximised: that size is not its normal one
        if let Ok(Some(m)) = w.current_monitor() {
            let r = m.work_area();
            let ms = m.scale_factor();
            let area = Area {
                x: r.position.x as f64 / ms,
                y: r.position.y as f64 / ms,
                width: r.size.width as f64 / ms,
                height: r.size.height as f64 / ms,
            };
            if window_place::fills(s.width, s.height, &area) {
                return;
            }
        }
        c.window_state.x = p.x.round();
        c.window_state.y = p.y.round();
        c.window_state.width = s.width.round();
        c.window_state.height = s.height.round();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_shows_the_app_and_its_own_pages_only() {
        let home = Url::parse("https://app.zrzur.com/").unwrap();
        for ok in [
            "https://app.zrzur.com/channels/1",
            "http://tauri.localhost/index.html?x=1",
            "tauri://localhost/index.html",
            "about:blank",
            "blob:https://app.zrzur.com/1",
        ] {
            assert!(may_show(&Url::parse(ok).unwrap(), &home), "{ok}");
        }
        for no in [
            "https://zrzur.com/",
            "http://app.zrzur.com/",
            "https://app.zrzur.com.evil.example/",
            "https://github.com/login/oauth/authorize",
            "file:///C:/Windows",
        ] {
            assert!(!may_show(&Url::parse(no).unwrap(), &home), "{no}");
        }
    }

    #[test]
    fn downloads_never_return_an_existing_name_at_the_cap() {
        let dir = std::env::temp_dir().join(format!("zrzur-dl-cap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = Url::parse("https://cdn.zrzur.com/a/photo.png").unwrap();
        std::fs::write(dir.join("photo.png"), b"x").unwrap();
        for i in 1..1000 {
            std::fs::write(dir.join(format!("photo ({i}).png")), b"x").unwrap();
        }
        let got = download_place(&dir, Path::new("photo.png"), &url);
        let free = !got.exists();
        let inside = got.parent() == Some(dir.as_path());
        let _ = std::fs::remove_dir_all(&dir);
        assert!(free, "returned an existing file: {got:?}");
        assert!(inside);
    }

    #[test]
    fn downloads_get_a_free_name_and_never_a_folder() {
        let dir = std::env::temp_dir().join(format!("zrzur-dl-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let url = Url::parse("https://cdn.zrzur.com/a/photo.png").unwrap();
        let first = download_place(&dir, Path::new("photo.png"), &url);
        assert_eq!(first, dir.join("photo.png"));
        std::fs::write(&first, b"x").unwrap();
        assert_eq!(
            download_place(&dir, Path::new("photo.png"), &url),
            dir.join("photo (1).png")
        );
        let odd = download_place(
            &dir,
            Path::new(""),
            &Url::parse("https://x.test/a/..%5C..%5Cevil.exe").unwrap(),
        );
        assert_eq!(odd.parent(), Some(dir.as_path()));
        let named = download_place(&dir, Path::new("C:\\Windows\\a:b.txt"), &url);
        assert_eq!(named.parent(), Some(dir.as_path()));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
