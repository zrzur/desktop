//! A place of the app in a window of its own (proposal 0040): a channel on
//! the side screen beside a game. At most two such windows.
//!
//! The window shows the web app as a browser would: no page bridge, and no
//! command of the app's (the page's capability names the main window only),
//! so nothing in it can drive the overlay, the keys or the tray. It shares
//! the main window's browser (same switches, same sign-in). Links to other
//! sites open in the system browser, as in the main window.

use tauri::webview::NewWindowResponse;
use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};

use crate::window::{self, open_outside};
use crate::window_place::Area;
use crate::{Shared, MAIN};

/// Labels `side-1`, `side-2`
pub const LABEL: &str = "side";
pub const MAX: usize = 2;

/// Counting the windows and building one is one step: requests that come
/// together (a double click) would otherwise all see a free place
static OPENING: std::sync::Mutex<()> = std::sync::Mutex::new(());

/// Only an address of the app's own places: one path, nothing else
pub fn clean_path(path: &str) -> Option<&str> {
    let ok = path.len() < 300
        && path.starts_with('/')
        && !path.starts_with("//")
        && !path.contains("..")
        && path
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || "-_/.~%:@".contains(c));
    ok.then_some(path)
}

/// The first free label, or none when all are open
pub fn free_label(open: &[String]) -> Option<String> {
    (1..=MAX)
        .map(|n| format!("{LABEL}-{n}"))
        .find(|label| !open.contains(label))
}

/// Where the window goes: on another screen than the main window's (the
/// side screen), as tall as it is and no wider than 640; else none (the
/// system's place)
pub fn place_on_side(all: &[Area], main: Option<(f64, f64)>) -> Option<Area> {
    let inside = |a: &Area, (x, y): (f64, f64)| {
        x >= a.x && x < a.x + a.width && y >= a.y && y < a.y + a.height
    };
    let point = main?;
    let others: Vec<&Area> = all.iter().filter(|a| !inside(a, point)).collect();
    // a screen turned on its side first
    let side = others
        .iter()
        .find(|a| a.height > a.width)
        .or_else(|| others.first())?;
    let width = side.width.min(640.0);
    Some(Area {
        x: side.x + (side.width - width) / 2.0,
        y: side.y,
        width,
        height: side.height,
    })
}

/// Open the place in a new window, or in the oldest one when both are open
pub fn open(app: &AppHandle, path: &str) -> Result<(), String> {
    let path = clean_path(path).ok_or("not a place of the app")?;
    let shared = app.state::<Shared>();
    let home = shared.home.clone();
    let config = shared.config.lock().unwrap().clone();
    let mut url = home.join(path).map_err(|e| e.to_string())?;
    if url.origin() != home.origin() {
        return Err("not a place of the app".into());
    }
    // the page knows it is a side window (no second set of pop-ups)
    url.set_query(Some("window=side"));

    let _one_at_a_time = OPENING.lock().unwrap_or_else(|e| e.into_inner());
    let open: Vec<String> = app
        .webview_windows()
        .keys()
        .filter(|label| label.starts_with(LABEL))
        .cloned()
        .collect();
    let Some(label) = free_label(&open) else {
        let mut labels = open;
        labels.sort();
        if let Some(w) = labels.first().and_then(|l| app.get_webview_window(l)) {
            let _ = w.navigate(url);
            let _ = w.unminimize();
            let _ = w.set_focus();
        }
        return Ok(());
    };

    let (all, _) = window::areas(app);
    let main_centre = app.get_webview_window(MAIN).and_then(|w| {
        let s = w.scale_factor().ok()?;
        let p = w.outer_position().ok()?;
        let size = w.outer_size().ok()?;
        Some((
            (p.x as f64 + size.width as f64 / 2.0) / s,
            (p.y as f64 + size.height as f64 / 2.0) / s,
        ))
    });
    let place = place_on_side(&all, main_centre);

    let nav_home = home.clone();
    let mut builder = WebviewWindowBuilder::new(app, &label, WebviewUrl::External(url))
        .title(crate::identity::NAME)
        .devtools(crate::webview::INSPECT)
        .disable_drag_drop_handler()
        .zoom_hotkeys_enabled(true)
        .min_inner_size(360.0, 480.0)
        .background_color(tauri::window::Color(0x0D, 0x0E, 0x16, 0xFF))
        .theme(None)
        .additional_browser_args(&window::browser_args(&config))
        .background_throttling(tauri::utils::config::BackgroundThrottlingPolicy::Disabled)
        .on_navigation(move |u| {
            if window::may_show(u, &nav_home) {
                return true;
            }
            open_outside(u);
            false
        })
        .on_new_window(|u, _features| {
            if u.username().is_empty() && u.password().is_none() {
                open_outside(&u);
            }
            NewWindowResponse::Deny
        });
    builder = match place {
        Some(a) => builder.position(a.x, a.y).inner_size(a.width, a.height),
        None => builder.inner_size(520.0, 900.0).center(),
    };
    let side = builder.build().map_err(|e| e.to_string())?;
    crate::webview::no_address_check(&side);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_places_of_the_app() {
        assert!(clean_path("/server/01ABC/channel/01DEF").is_some());
        assert!(clean_path("/video/youtube/dQw4w9WgXcQ").is_some());
        assert!(clean_path("//evil.example/x").is_none());
        assert!(clean_path("https://evil.example").is_none());
        assert!(clean_path("/a/../../b").is_none());
        assert!(clean_path("/a?b=c").is_none());
        assert!(clean_path("/a#b").is_none());
        assert!(clean_path("relative").is_none());
        assert!(clean_path(&format!("/{}", "a".repeat(400))).is_none());
    }

    #[test]
    fn two_windows_at_most() {
        assert_eq!(free_label(&[]), Some("side-1".into()));
        assert_eq!(free_label(&["side-1".into()]), Some("side-2".into()));
        assert_eq!(free_label(&["side-2".into()]), Some("side-1".into()));
        assert_eq!(free_label(&["side-1".into(), "side-2".into()]), None);
    }

    #[test]
    fn goes_to_the_other_screen_a_tall_one_first() {
        let wide = Area {
            x: 0.0,
            y: 0.0,
            width: 2560.0,
            height: 1400.0,
        };
        let tall = Area {
            x: 2560.0,
            y: -300.0,
            width: 1080.0,
            height: 1880.0,
        };
        let third = Area {
            x: -1920.0,
            y: 0.0,
            width: 1920.0,
            height: 1040.0,
        };
        let all = [third, wide, tall];
        let p = place_on_side(&all, Some((1200.0, 700.0))).unwrap();
        assert_eq!((p.x, p.y, p.height), (2560.0 + 220.0, -300.0, 1880.0));
        assert_eq!(p.width, 640.0);
        // one screen only: the system's place
        assert!(place_on_side(&[wide], Some((10.0, 10.0))).is_none());
        assert!(place_on_side(&all, None).is_none());
        // no tall screen: the other one
        let p = place_on_side(&[wide, third], Some((10.0, 10.0))).unwrap();
        assert_eq!(p.y, 0.0);
        assert!(p.x < 0.0);
    }
}
