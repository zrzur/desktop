//! The browser inside the app (proposal 0041): a web page of any site in a
//! view of the app's own engine, laid exactly over the page's browser tab.
//!
//! The seven locks (0041 §3), here:
//! 1. the engine's own sandbox and site isolation: nothing switched off;
//! 2. no door into the app: the page's commands are granted to the view
//!    named `main` only (main.rs `page_capability`), never to a window, and
//!    only for the app's own address; no page bridge is put in here;
//! 3. a private profile (InPrivate): kept apart from the app's view, never
//!    written to disk, forgotten when the app closes;
//! 4. no devices: camera, microphone, location, notifications, clipboard
//!    reading and the rest are refused without asking;
//! 5. watch sites only (`WATCH`: video, live and music sites, Maher
//!    2026-12-13); a link of another site is handed to the page, which
//!    offers to open it in the person's browser; the app's own address
//!    opens in the app; a pop-up of a watch site opens in the same view;
//!    SmartScreen is on;
//! 6. the address bar is the app's, outside the view;
//! 7. downloads go to the Downloads folder under a free name, and say so.
//!
//! Memory (0041 §4): only what is seen is shown; one view at a time
//! (`KEEP`), a second closes the first (its tab keeps the address).
//!
//! Each view is a borderless window owned by the main one, laid over the
//! tab's stage and moved with it. Not a child view inside the main window:
//! a second view there makes Tauri stop seeing `main` as a webview window
//! (`get_webview_window` gives nothing), and the whole app leans on that.

use std::sync::Mutex;
use std::time::Instant;

use serde::Serialize;
use tauri::webview::{NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::window;
use crate::Shared;

/// Views kept at once (shown and hidden together): one link at a time
pub const KEEP: usize = 1;

/// The sites the view opens, and their subdomains. The page holds the same
/// list (web `browsePlace.ts` WATCH_HOSTS).
pub const WATCH: &[&str] = &[
    "youtube.com",
    "youtu.be",
    "youtube-nocookie.com",
    "kick.com",
    "twitch.tv",
    "tiktok.com",
    "instagram.com",
    "facebook.com",
    "fb.watch",
    "x.com",
    "twitter.com",
    "snapchat.com",
    "douyin.com",
    "vimeo.com",
    "dailymotion.com",
    "dai.ly",
    "streamable.com",
    "bilibili.com",
    "b23.tv",
    "youku.com",
    "v.qq.com",
    "nicovideo.jp",
    "tv.naver.com",
    "chzzk.naver.com",
    "sooplive.co.kr",
    "ted.com",
    "loom.com",
    "spotify.com",
    "soundcloud.com",
    "deezer.com",
];

/// Sign-in pages the watch sites send people to: they open in the view
/// when a site goes there, never from a link of the chat
fn sign_in_page(u: &Url) -> bool {
    let Some(host) = u.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    match host.as_str() {
        "accounts.google.com"
        | "accounts.youtube.com"
        | "consent.google.com"
        | "consent.youtube.com"
        | "accounts.spotify.com"
        | "appleid.apple.com" => true,
        // Google's own check that a person signs in, not a robot
        "www.google.com" => ["/sorry", "/recaptcha", "/accounts", "/signin"]
            .iter()
            .any(|p| u.path().starts_with(p)),
        _ => false,
    }
}

/// The view is at this page already (the part after `#` aside)
fn same_page(at: Option<&Url>, url: &Url) -> bool {
    at.is_some_and(|at| {
        let (mut a, mut b) = (at.clone(), url.clone());
        a.set_fragment(None);
        b.set_fragment(None);
        a == b
    })
}

/// Watch sites all speak https: a plain http address goes there instead
pub fn secure(mut u: Url) -> Url {
    if u.scheme() == "http" {
        let _ = u.set_scheme("https");
    }
    u
}

/// A page of one of the watch sites
pub fn watch_site(u: &Url) -> bool {
    let Some(host) = u.host_str() else {
        return false;
    };
    let host = host.trim_end_matches('.').to_ascii_lowercase();
    WATCH
        .iter()
        .any(|site| host == *site || host.strip_suffix(site).is_some_and(|h| h.ends_with('.')))
}

/// One view: the page's id for it, and when it was last hidden
struct View {
    id: u32,
    label: String,
    hidden: Option<Instant>,
    /// where it was last laid (the page's pixels)
    rect: Rect,
    /// hidden by the app with its window (the tray), not by the page
    stowed: bool,
    /// its window is being made: a second ask waits for it, never makes
    /// another (a page asking twice in a row would open two)
    building: bool,
}

#[derive(Default)]
pub struct Browser {
    views: Mutex<Vec<View>>,
    next: Mutex<u32>,
}

/// A rectangle of the page, in its own pixels (CSS), and the page's pixel
/// ratio (screen scale times the page's zoom)
#[derive(serde::Deserialize, Clone, Copy, Debug)]
pub struct Rect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
    pub ratio: f64,
}

/// What the page is told about its view
#[derive(Serialize, Default)]
#[serde(rename_all = "camelCase")]
struct State {
    id: u32,
    #[serde(skip_serializing_if = "Option::is_none")]
    url: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    title: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    loading: Option<bool>,
    /// a link of another site: the page offers it, never opens it itself
    #[serde(skip_serializing_if = "Option::is_none")]
    outside: Option<String>,
    /// the site plays sound (the bar shows its mute button)
    #[serde(skip_serializing_if = "Option::is_none")]
    audio: Option<bool>,
    #[serde(skip_serializing_if = "Option::is_none")]
    muted: Option<bool>,
}

/// Only a web address a browser may show: http or https, no name and
/// password in it, and not the app's own address (that opens in the app)
pub fn web_address(u: &Url, home: &Url) -> bool {
    matches!(u.scheme(), "http" | "https")
        && u.username().is_empty()
        && u.password().is_none()
        && u.host_str().is_some()
        && u.origin() != home.origin()
}

/// The view's place on the screen, in the screen's pixels: the page's own
/// pixels times its ratio (screen scale times page zoom), from the corner
/// of the window's inside
pub fn on_screen(rect: Rect, origin: (i32, i32), scale: f64) -> (i32, i32, u32, u32) {
    let ratio = if rect.ratio > 0.0 {
        rect.ratio
    } else if scale > 0.0 {
        scale
    } else {
        1.0
    };
    (
        origin.0 + (rect.x.max(0.0) * ratio).round() as i32,
        origin.1 + (rect.y.max(0.0) * ratio).round() as i32,
        ((rect.width * ratio).round() as u32).max(1),
        ((rect.height * ratio).round() as u32).max(1),
    )
}

fn lay(main: &WebviewWindow, view: &WebviewWindow, rect: Rect) {
    let (Ok(inside), Ok(scale)) = (main.inner_position(), main.scale_factor()) else {
        return;
    };
    let (x, y, w, h) = on_screen(rect, (inside.x, inside.y), scale);
    let _ = view.set_position(PhysicalPosition::new(x, y));
    let _ = view.set_size(PhysicalSize::new(w, h));
}

/// The views to close so that `KEEP` stay: hidden ones, oldest first
fn to_close(views: &[(u32, Option<Instant>)], keep: usize) -> Vec<u32> {
    let mut hidden: Vec<_> = views
        .iter()
        .filter_map(|(id, h)| h.map(|t| (*id, t)))
        .collect();
    hidden.sort_by_key(|(_, t)| *t);
    let extra = views.len().saturating_sub(keep);
    hidden.into_iter().take(extra).map(|(id, _)| id).collect()
}

fn send(app: &AppHandle, state: &State) {
    if let (Some(w), Ok(json)) = (window::main_window(app), serde_json::to_string(state)) {
        let _ = w.eval(format!(
            "window.__zrzurBrowser&&window.__zrzurBrowser.state({json})"
        ));
    }
}

fn app_home(app: &AppHandle) -> Url {
    app.state::<Shared>().home.clone()
}

fn view_of(app: &AppHandle, id: u32) -> Option<WebviewWindow> {
    let browser = app.state::<Browser>();
    let views = browser.views.lock().unwrap();
    let label = views.iter().find(|v| v.id == id)?.label.clone();
    drop(views);
    app.get_webview_window(&label)
}

/// Windows 11: round corners as the app's own cards (8 px), no border
#[cfg(windows)]
fn round_corners(view: &WebviewWindow) {
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    let Ok(hwnd) = view.hwnd() else { return };
    const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
    const DWMWA_BORDER_COLOR: u32 = 34;
    const DWMWCP_ROUND: u32 = 2;
    const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
    for (attr, value) in [
        (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND),
        (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
    ] {
        // SAFETY: a window of ours, a 4-byte value as the attribute wants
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

#[cfg(not(windows))]
fn round_corners(_view: &WebviewWindow) {}

/// The main window moved or changed size: the shown views go with it
pub fn follow(app: &AppHandle) {
    let Some(main) = window::main_window(app) else {
        return;
    };
    let browser = app.state::<Browser>();
    let shown: Vec<(String, Rect)> = browser
        .views
        .lock()
        .unwrap()
        .iter()
        .filter(|v| v.hidden.is_none() && !v.stowed)
        .map(|v| (v.label.clone(), v.rect))
        .collect();
    for (label, rect) in shown {
        if let Some(view) = app.get_webview_window(&label) {
            lay(&main, &view, rect);
        }
    }
}

/// The main window went to the tray: its views too (owned windows are not
/// hidden with it), and back with it
pub fn stow(app: &AppHandle, away: bool) {
    let browser = app.state::<Browser>();
    let mut views = browser.views.lock().unwrap();
    let mut labels = vec![];
    for v in views.iter_mut().filter(|v| v.hidden.is_none()) {
        if v.stowed != away {
            v.stowed = away;
            labels.push(v.label.clone());
        }
    }
    drop(views);
    for label in labels {
        if let Some(view) = app.get_webview_window(&label) {
            let _ = if away { view.hide() } else { view.show() };
        }
    }
    if !away {
        follow(app);
    }
}

/// Show the page's view over `rect`; made the first time, at `url`
pub fn show(app: &AppHandle, id: u32, url: &str, rect: Rect) -> Result<(), String> {
    let home = app_home(app);
    let url = secure(Url::parse(url).map_err(|_| "not a web address")?);
    let view = view_of(app, id);
    // a watch site, or the page the view is on already (a sign-in page the
    // site sent it to: shown again after a menu, never opened from here)
    let here = view
        .as_ref()
        .is_some_and(|v| same_page(v.url().ok().as_ref(), &url));
    if !here && (!web_address(&url, &home) || !watch_site(&url)) {
        return Err("not a watch site".into());
    }
    let main = window::main_window(app).ok_or("no window")?;

    if let Some(view) = view {
        // the page asks for this address: the view goes there if it is not
        // (another part took the one view over, or the page was reloaded)
        if !same_page(view.url().ok().as_ref(), &url) {
            let _ = view.navigate(url);
        }
        lay(&main, &view, rect);
        let _ = view.show();
        crate::webview::memory_level(&view, false);
        let browser = app.state::<Browser>();
        let mut views = browser.views.lock().unwrap();
        if let Some(v) = views.iter_mut().find(|v| v.id == id) {
            v.hidden = None;
            v.stowed = false;
            v.rect = rect;
        }
        return Ok(());
    }

    // the place in the list is taken before the window is made: an ask
    // that comes meanwhile only moves where it will be laid
    let label = {
        let browser = app.state::<Browser>();
        let mut views = browser.views.lock().unwrap();
        if let Some(v) = views.iter_mut().find(|v| v.id == id) {
            if v.building {
                v.rect = rect;
                v.hidden = None;
                return Ok(());
            }
        }
        // a view whose window is gone (closed with the app's window)
        views.retain(|v| v.id != id);
        let mut next = browser.next.lock().unwrap();
        *next += 1;
        let label = format!("browser-{}", *next);
        views.push(View {
            id,
            label: label.clone(),
            hidden: None,
            rect,
            stowed: false,
            building: true,
        });
        label
    };
    let config = app.state::<Shared>().config.lock().unwrap().clone();
    let nav_app = app.clone();
    let nav_home = home.clone();
    let nav_label = label.clone();
    let pop_app = app.clone();
    let pop_label = label.clone();
    let load_app = app.clone();
    let title_app = app.clone();
    let builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .parent(&main)
        .map_err(|e| e.to_string())?
        .title("Zrzur")
        .decorations(false)
        .shadow(false)
        .resizable(false)
        .skip_taskbar(true)
        .visible(false)
        // 3: a private profile
        .incognito(true)
        // one engine for the whole app: the same switches (window.rs)
        .additional_browser_args(&window::browser_args(&config))
        .devtools(crate::webview::INSPECT)
        .disable_drag_drop_handler()
        .zoom_hotkeys_enabled(true)
        .background_color(tauri::window::Color(0xFF, 0xFF, 0xFF, 0xFF))
        // 5: watch sites only, over https. Anything else, the app's own
        // address included, is only offered to the person: a page in the
        // view never moves the app itself (a call or a draft would be lost)
        .on_navigation(move |u| {
            if web_address(u, &nav_home) && (watch_site(u) || sign_in_page(u)) {
                if u.scheme() == "https" {
                    return true;
                }
                if let Some(view) = nav_app.get_webview_window(&nav_label) {
                    let _ = view.navigate(secure(u.clone()));
                }
                return false;
            }
            if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() {
                send(
                    &nav_app,
                    &State {
                        id,
                        outside: Some(u.to_string()),
                        ..State::default()
                    },
                );
            }
            false
        })
        // 5: one link at a time: a pop-up of a watch site opens here
        .on_new_window(move |u, _features| {
            let home = app_home(&pop_app);
            if web_address(&u, &home) && watch_site(&u) {
                if let Some(view) = pop_app.get_webview_window(&pop_label) {
                    let _ = view.navigate(secure(u));
                }
            } else if matches!(u.scheme(), "http" | "https") && u.host_str().is_some() {
                send(
                    &pop_app,
                    &State {
                        id,
                        outside: Some(u.to_string()),
                        ..State::default()
                    },
                );
            }
            NewWindowResponse::Deny
        })
        .on_page_load(move |_view, payload| {
            send(
                &load_app,
                &State {
                    id,
                    url: Some(payload.url().to_string()),
                    loading: Some(matches!(payload.event(), PageLoadEvent::Started)),
                    ..State::default()
                },
            );
        })
        .on_document_title_changed(move |_view, title| {
            send(
                &title_app,
                &State {
                    id,
                    title: Some(title),
                    ..State::default()
                },
            );
        })
        // 7: nothing is saved from the view: a site to watch has nothing
        // to download, and a file that lands unasked is how harm starts
        .on_download(|_view, _event| false);
    // 4 on macOS and Linux (Windows: webview::lock_browser_view)
    #[cfg(not(windows))]
    let builder = builder.on_permission_request(|_, kind| {
        use tauri::webview::{PermissionKind as K, PermissionResponse as R};
        if matches!(kind, K::Autoplay) {
            R::Allow
        } else {
            R::Deny
        }
    });

    let view = match builder.build() {
        Ok(view) => view,
        Err(e) => {
            let browser = app.state::<Browser>();
            browser.views.lock().unwrap().retain(|v| v.label != label);
            return Err(e.to_string());
        }
    };
    // 4 and 5: no devices, SmartScreen on, nothing saved by the engine
    let url_app = app.clone();
    let audio_app = app.clone();
    crate::webview::lock_browser_view(
        view.as_ref(),
        // the site moved without loading a page (Kick, YouTube): the bar
        // follows
        move |url| {
            send(
                &url_app,
                &State {
                    id,
                    url: Some(url),
                    ..State::default()
                },
            )
        },
        move |audio, muted| {
            send(
                &audio_app,
                &State {
                    id,
                    audio: Some(audio),
                    muted: Some(muted),
                    ..State::default()
                },
            )
        },
    );
    round_corners(&view);
    // a video's full screen fills its part, never the whole screen: Tauri
    // makes the window full screen when a page asks; its size and place go
    // back over the part at once. The window keeps Tauri's full-screen mark
    // (taking it off would end the page's full screen too), and Tauri takes
    // it off itself when the page leaves full screen.
    let full_app = app.clone();
    let full_view = view.clone();
    let full_label = label.clone();
    view.on_window_event(move |event| {
        let tauri::WindowEvent::Resized(size) = event else {
            return;
        };
        if !full_view.is_fullscreen().unwrap_or(false) {
            return;
        }
        let Some(main) = window::main_window(&full_app) else {
            return;
        };
        let rect = full_app
            .state::<Browser>()
            .views
            .lock()
            .unwrap()
            .iter()
            .find(|v| v.label == full_label)
            .map(|v| v.rect);
        let (Some(rect), Ok(inside), Ok(scale)) =
            (rect, main.inner_position(), main.scale_factor())
        else {
            return;
        };
        let (x, y, w, h) = on_screen(rect, (inside.x, inside.y), scale);
        // laid already (this very event may be ours)
        if size.width == w && size.height == h {
            return;
        }
        let _ = full_view.set_position(PhysicalPosition::new(x, y));
        let _ = full_view.set_size(PhysicalSize::new(w, h));
    });

    let browser = app.state::<Browser>();
    let mut views = browser.views.lock().unwrap();
    // where and whether the page wants it now (it may have asked again
    // while the window was made)
    let (rect, hidden) = match views.iter_mut().find(|v| v.label == label) {
        Some(v) => {
            v.building = false;
            (v.rect, v.hidden.is_some())
        }
        // closed by the page while it was made
        None => {
            drop(views);
            let _ = view.close();
            return Ok(());
        }
    };
    lay(&main, &view, rect);
    if !hidden {
        let _ = view.show();
    }
    let ids: Vec<_> = views.iter().map(|v| (v.id, v.hidden)).collect();
    let close = to_close(&ids, KEEP);
    let labels: Vec<String> = views
        .iter()
        .filter(|v| close.contains(&v.id))
        .map(|v| v.label.clone())
        .collect();
    views.retain(|v| !close.contains(&v.id));
    drop(views);
    for label in labels {
        if let Some(old) = app.get_webview_window(&label) {
            let _ = old.close();
        }
    }
    Ok(())
}

/// Out of sight (another tab, a menu over it): hidden, kept
pub fn hide(app: &AppHandle, id: u32) {
    if let Some(view) = view_of(app, id) {
        let _ = view.hide();
        // out of sight: the engine drops what it can rebuild
        crate::webview::memory_level(&view, true);
    }
    let browser = app.state::<Browser>();
    let mut views = browser.views.lock().unwrap();
    if let Some(v) = views.iter_mut().find(|v| v.id == id) {
        v.hidden.get_or_insert_with(Instant::now);
    }
}

/// The tab closed: the view goes
pub fn close(app: &AppHandle, id: u32) {
    if let Some(view) = view_of(app, id) {
        let _ = view.close();
    }
    let browser = app.state::<Browser>();
    browser.views.lock().unwrap().retain(|v| v.id != id);
}

/// Close every view: the page that showed them is gone (the main window
/// reloads or goes to another page), so none of them is laid or heard
pub fn close_all(app: &AppHandle) {
    let labels: Vec<String> = {
        let Some(browser) = app.try_state::<Browser>() else {
            return;
        };
        let mut views = browser.views.lock().unwrap();
        views.drain(..).map(|v| v.label).collect()
    };
    for label in labels {
        if let Some(view) = app.get_webview_window(&label) {
            let _ = view.close();
        }
    }
}

/// The bar's buttons and the address typed in it
pub fn go(app: &AppHandle, id: u32, action: &str, url: Option<&str>) -> Result<(), String> {
    let view = view_of(app, id).ok_or("no such view")?;
    match action {
        "back" => view.eval("history.back()").map_err(|e| e.to_string()),
        "forward" => view.eval("history.forward()").map_err(|e| e.to_string()),
        "reload" => view.reload().map_err(|e| e.to_string()),
        "stop" => view.eval("window.stop()").map_err(|e| e.to_string()),
        "mute" | "unmute" => {
            crate::webview::set_muted(view.as_ref(), action == "mute");
            Ok(())
        }
        "open" => {
            let url = secure(Url::parse(url.unwrap_or_default()).map_err(|_| "not a web address")?);
            if !web_address(&url, &app_home(app)) || !watch_site(&url) {
                return Err("not a watch site".into());
            }
            view.navigate(url).map_err(|e| e.to_string())
        }
        _ => Err("unknown action".into()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_web_addresses() {
        let home = Url::parse("https://app.zrzur.com/").unwrap();
        let ok = |s: &str| web_address(&Url::parse(s).unwrap(), &home);
        assert!(ok("https://www.youtube.com/watch?v=x"));
        assert!(ok("http://example.com/"));
        // the app itself opens in the app, never in the view
        assert!(!ok("https://app.zrzur.com/server/x"));
        assert!(!ok("file:///C:/Windows/win.ini"));
        assert!(!ok("javascript:alert(1)"));
        assert!(!ok("data:text/html,hi"));
        assert!(!ok("tauri://localhost/"));
        assert!(!ok("ms-settings:privacy"));
        assert!(!ok("https://user:pass@example.com/"));
    }

    #[test]
    fn same_page_ignores_the_fragment() {
        let u = |s: &str| Url::parse(s).unwrap();
        let at = u("https://www.youtube.com/watch?v=x#t=3");
        assert!(same_page(
            Some(&at),
            &u("https://www.youtube.com/watch?v=x")
        ));
        assert!(!same_page(Some(&at), &u("https://kick.com/x")));
        assert!(!same_page(None, &u("https://kick.com/x")));
    }

    #[test]
    fn sign_in_pages_only() {
        let s = |x: &str| sign_in_page(&Url::parse(x).unwrap());
        assert!(s("https://accounts.google.com/ServiceLogin?x"));
        assert!(s("https://www.google.com/sorry/index"));
        assert!(!s("https://www.google.com/search?q=x"));
        assert!(!s("https://google.com.evil.example/"));
        assert!(!s("https://example.com/"));
    }

    #[test]
    fn http_goes_to_https() {
        let u = |s: &str| secure(Url::parse(s).unwrap()).to_string();
        assert_eq!(u("http://kick.com/x"), "https://kick.com/x");
        assert_eq!(u("https://kick.com/x"), "https://kick.com/x");
    }

    #[test]
    fn watch_sites_only() {
        let w = |s: &str| watch_site(&Url::parse(s).unwrap());
        assert!(w("https://www.youtube.com/watch?v=x"));
        assert!(w("https://m.youtube.com/"));
        assert!(w("https://kick.com/x"));
        assert!(w("https://clips.twitch.tv/x"));
        assert!(w("https://YOUTUBE.COM./"));
        assert!(!w("https://youtube.com.evil.example/"));
        assert!(!w("https://notyoutube.com/"));
        assert!(!w("https://qq.com/"));
        assert!(!w("https://example.com/"));
    }

    #[test]
    fn page_pixels_to_screen_pixels() {
        let r = Rect {
            x: 100.0,
            y: 50.0,
            width: 800.0,
            height: 600.0,
            ratio: 1.5,
        };
        // screen at 150 %, the window's inside at (10, 20)
        assert_eq!(on_screen(r, (10, 20), 1.5), (160, 95, 1200, 900));
        // the page zoomed to 125 % on a 100 % screen
        let z = Rect { ratio: 1.25, ..r };
        assert_eq!(on_screen(z, (0, 0), 1.0), (125, 63, 1000, 750));
        // no ratio: the screen's; nothing negative or empty
        let bad = Rect {
            x: -5.0,
            y: -5.0,
            width: 0.0,
            height: 0.0,
            ratio: 0.0,
        };
        assert_eq!(on_screen(bad, (-8, -8), 2.0), (-8, -8, 1, 1));
    }

    #[test]
    fn closes_the_oldest_hidden_views_beyond_the_limit() {
        let now = Instant::now();
        let old = now - std::time::Duration::from_secs(60);
        let older = now - std::time::Duration::from_secs(120);
        // four views, one shown: the oldest hidden goes
        let views = [(1, Some(older)), (2, Some(old)), (3, None), (4, Some(now))];
        assert_eq!(to_close(&views, 3), vec![1]);
        // within the limit: none
        assert!(to_close(&views[..3], 3).is_empty());
        // all shown (split view, parts): none is closed
        let shown = [(1, None), (2, None), (3, None), (4, None)];
        assert!(to_close(&shown, 3).is_empty());
        // one link at a time: the hidden one goes as a new one opens
        let old = [(1, Some(now)), (2, None)];
        assert_eq!(to_close(&old, KEEP), vec![1]);
    }
}
