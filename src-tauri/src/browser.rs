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
//! 5. web addresses only; the app's own address opens in the app; pop-ups
//!    become a new browser tab of the page's; SmartScreen is on;
//! 6. the address bar is the app's, outside the view;
//! 7. downloads go to the Downloads folder under a free name, and say so.
//!
//! Memory (0041 §4): only what is seen is shown; at most `KEEP` views are
//! kept, the oldest hidden one is closed (its tab keeps the address).
//!
//! Each view is a borderless window owned by the main one, laid over the
//! tab's stage and moved with it. Not a child view inside the main window:
//! a second view there makes Tauri stop seeing `main` as a webview window
//! (`get_webview_window` gives nothing), and the whole app leans on that.

use std::sync::Mutex;
use std::time::Instant;

use serde::Serialize;
use tauri::webview::{DownloadEvent, NewWindowResponse, PageLoadEvent};
use tauri::{
    AppHandle, Manager, PhysicalPosition, PhysicalSize, Url, WebviewUrl, WebviewWindow,
    WebviewWindowBuilder,
};

use crate::window::{self, download_place};
use crate::Shared;

/// Views kept at once (shown and hidden together)
pub const KEEP: usize = 3;

/// One view: the page's id for it, and when it was last hidden
struct View {
    id: u32,
    label: String,
    hidden: Option<Instant>,
    /// where it was last laid (the page's pixels)
    rect: Rect,
    /// hidden by the app with its window (the tray), not by the page
    stowed: bool,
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
    /// a link that wanted a new window: the page opens a new tab for it
    #[serde(skip_serializing_if = "Option::is_none")]
    popup: Option<String>,
    /// a file went to the Downloads folder
    #[serde(skip_serializing_if = "Option::is_none")]
    downloaded: Option<String>,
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
    let url = Url::parse(url).map_err(|_| "not a web address")?;
    if !web_address(&url, &home) {
        return Err("not a web address".into());
    }
    let main = window::main_window(app).ok_or("no window")?;

    if let Some(view) = view_of(app, id) {
        lay(&main, &view, rect);
        let _ = view.show();
        let browser = app.state::<Browser>();
        let mut views = browser.views.lock().unwrap();
        if let Some(v) = views.iter_mut().find(|v| v.id == id) {
            v.hidden = None;
            v.stowed = false;
            v.rect = rect;
        }
        return Ok(());
    }

    let label = {
        let browser = app.state::<Browser>();
        let mut next = browser.next.lock().unwrap();
        *next += 1;
        format!("browser-{}", *next)
    };
    let config = app.state::<Shared>().config.lock().unwrap().clone();
    let nav_app = app.clone();
    let nav_home = home.clone();
    let pop_app = app.clone();
    let load_app = app.clone();
    let title_app = app.clone();
    let down_app = app.clone();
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
        // 5: web addresses only; the app's own address opens in the app
        .on_navigation(move |u| {
            if web_address(u, &nav_home) {
                return true;
            }
            if u.origin() == nav_home.origin() {
                if let Some(w) = window::main_window(&nav_app) {
                    let _ = w.navigate(u.clone());
                }
            }
            false
        })
        // 5: a pop-up becomes a new tab of the page's
        .on_new_window(move |u, _features| {
            if web_address(&u, &app_home(&pop_app)) {
                send(
                    &pop_app,
                    &State {
                        id,
                        popup: Some(u.to_string()),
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
        // 7: to the Downloads folder, under a free name
        .on_download(move |_view, event| match event {
            DownloadEvent::Requested { url, destination } => match dirs::download_dir() {
                Some(dir) => {
                    *destination = download_place(&dir, destination, &url);
                    true
                }
                None => false,
            },
            DownloadEvent::Finished {
                path,
                success: true,
                ..
            } => {
                if let Some(name) = path.as_ref().and_then(|p| p.file_name()) {
                    send(
                        &down_app,
                        &State {
                            id,
                            downloaded: Some(name.to_string_lossy().to_string()),
                            ..State::default()
                        },
                    );
                }
                true
            }
            _ => true,
        });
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

    let view = builder.build().map_err(|e| e.to_string())?;
    // 4 and 5: no devices, SmartScreen on, nothing saved by the engine
    crate::webview::lock_browser_view(view.as_ref());
    lay(&main, &view, rect);
    let _ = view.show();

    let browser = app.state::<Browser>();
    let mut views = browser.views.lock().unwrap();
    views.push(View {
        id,
        label,
        hidden: None,
        rect,
        stowed: false,
    });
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

/// The bar's buttons and the address typed in it
pub fn go(app: &AppHandle, id: u32, action: &str, url: Option<&str>) -> Result<(), String> {
    let view = view_of(app, id).ok_or("no such view")?;
    match action {
        "back" => view.eval("history.back()").map_err(|e| e.to_string()),
        "forward" => view.eval("history.forward()").map_err(|e| e.to_string()),
        "reload" => view.reload().map_err(|e| e.to_string()),
        "stop" => view.eval("window.stop()").map_err(|e| e.to_string()),
        "open" => {
            let url = Url::parse(url.unwrap_or_default()).map_err(|_| "not a web address")?;
            if !web_address(&url, &app_home(app)) {
                return Err("not a web address".into());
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
    }
}
