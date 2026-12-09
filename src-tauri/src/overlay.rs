//! The game overlay: who is in the call and who is speaking, small, in a
//! corner over a game (Windows). It must never get in the game's way:
//!
//! - clicks go through it to the game, and it never takes the keyboard;
//! - it is not in the taskbar or Alt-Tab, and stays above the game;
//! - it exists only while there is something to show (in a call with
//!   someone else): no window, no web view, no memory otherwise.
//!
//! It is its own window, not drawn inside the game: nothing is injected, so
//! anti-cheat has nothing to object to. Games in "borderless" or "windowed
//! full screen" show it; "exclusive full screen" covers it (as with every
//! overlay that does not inject).
//!
//! The page says who is in the call (`native.overlay.update`, the web app's
//! own words: names, pictures, speaking, muted). Settings live in the
//! desktop settings file and in the tray menu (Game overlay).
//!
//! macOS and Linux: like Discord, no overlay there yet; the page is told
//! it is not available.

use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use tauri::{AppHandle, Manager};
#[cfg(windows)]
use tauri::{WebviewUrl, WebviewWindow, WebviewWindowBuilder};

/// The overlay window's label
// the window exists on Windows only (macOS and Linux have no overlay yet)
#[cfg_attr(not(windows), allow(dead_code))]
pub const LABEL: &str = "overlay";
/// Names and pictures are cut to this many people
const MAX_PEOPLE: usize = 25;

/// One person in the call, as the page says
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Person {
    pub id: String,
    pub name: String,
    /// The picture's address (https only; anything else is dropped)
    pub avatar: String,
    pub speaking: bool,
    pub muted: bool,
    pub deafened: bool,
    /// This is the person using the app
    pub me: bool,
    /// Shares their screen
    pub sharing: bool,
}

/// The call the page is in
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Call {
    pub channel: String,
    pub people: Vec<Person>,
}

impl Call {
    /// What the page sent, made safe to show: short texts, https pictures
    /// only, a bounded list
    pub fn cleaned(mut self) -> Self {
        let cut = |s: &str, n: usize| -> String {
            s.chars()
                .filter(|c| !c.is_control())
                .take(n)
                .collect::<String>()
        };
        self.channel = cut(&self.channel, 64);
        self.people.truncate(MAX_PEOPLE);
        for p in &mut self.people {
            p.id = cut(&p.id, 64);
            p.name = cut(&p.name, 48);
            if !p.avatar.starts_with("https://") || p.avatar.len() > 2048 {
                p.avatar.clear();
            }
        }
        self
    }
}

/// The overlay's settings (in the desktop settings file)
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Settings {
    /// Shown over games at all
    pub on: bool,
    /// Also when no game is in front (any other app)
    pub always: bool,
    /// Only who is speaking right now
    pub speaking_only: bool,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right
    pub corner: u8,
}

impl Settings {
    pub fn of(c: &crate::config::Config) -> Self {
        Self {
            on: c.overlay,
            always: c.overlay_always,
            speaking_only: c.overlay_speaking_only,
            corner: (c.overlay_corner.round().clamp(0.0, 3.0)) as u8,
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Who to list, or nothing to show: only while someone else is in the call
/// (alone there is nobody to show)
pub fn shown_people(call: Option<&Call>, settings: &Settings) -> Option<Vec<Person>> {
    let call = call?;
    if !settings.on || !call.people.iter().any(|p| !p.me) {
        return None;
    }
    let list: Vec<Person> = call
        .people
        .iter()
        .filter(|p| !settings.speaking_only || p.speaking)
        .cloned()
        .collect();
    // with "only who speaks", the window stays (empty) between words:
    // making it again each time would cost more than it saves
    if list.is_empty() && !settings.speaking_only {
        return None;
    }
    Some(list)
}

#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Inner {
    call: Option<Call>,
    /// A preview from the tray: sample people until then
    demo_until: Option<Instant>,
    #[cfg(windows)]
    window: Option<WebviewWindow>,
    /// The window whose page has loaded and can take what to draw (by label:
    /// a window destroyed a moment ago may still report its own load)
    loaded: Option<String>,
    shown: bool,
    /// The last thing sent to the page (nothing is sent twice)
    sent: String,
    /// The once-a-second look at what is in front runs
    ticking: bool,
    /// The window is being made: making a web view runs the message loop,
    /// and a refresh queued meanwhile would make a second window (hidden,
    /// never set up, never destroyed)
    making: bool,
    /// Windows that failed to be made in a row (tried again a little later)
    failures: u32,
    /// Windows made so far: each gets its own label (`overlay-3`)
    made: u32,
}

pub struct Overlay {
    app: AppHandle,
    inner: Mutex<Inner>,
}

impl Overlay {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Self {
            app,
            inner: Mutex::new(Inner::default()),
        })
    }

    /// The page's call changed (`None`: no call)
    pub fn set_call(self: &Arc<Self>, call: Option<Call>) {
        let call = call.map(Call::cleaned);
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.call == call {
                return;
            }
            inner.call = call;
        }
        self.refresh_soon();
    }

    /// Sample people for ten seconds, wherever the person is
    pub fn preview(self: &Arc<Self>) {
        self.inner.lock().unwrap().demo_until = Some(Instant::now() + Duration::from_secs(10));
        self.refresh_soon();
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(Duration::from_millis(10_100)).await;
            me.refresh_soon();
        });
    }

    /// The settings changed (tray, page)
    pub fn settings_changed(self: &Arc<Self>) {
        self.inner.lock().unwrap().sent.clear();
        self.refresh_soon();
    }

    /// What the page may read about the overlay
    pub fn state(&self) -> Value {
        let s = self.settings();
        json!({
            "available": cfg!(windows),
            "on": s.on,
            "always": s.always,
            "speakingOnly": s.speaking_only,
            "corner": s.corner,
        })
    }

    fn settings(&self) -> Settings {
        Settings::of(&self.app.state::<crate::Shared>().config.lock().unwrap())
    }

    /// Window work runs on the main thread
    fn refresh_soon(self: &Arc<Self>) {
        let me = self.clone();
        let _ = self.app.run_on_main_thread(move || me.refresh());
    }

    /// The sample call of the preview
    #[cfg_attr(not(windows), allow(dead_code))]
    fn demo(&self) -> Call {
        let lang = crate::strings::language(
            &self
                .app
                .state::<crate::Shared>()
                .config
                .lock()
                .unwrap()
                .language,
        );
        let t = |k: &str| crate::strings::text(lang, k);
        Call {
            channel: String::new(),
            people: vec![
                Person {
                    id: "1".into(),
                    name: t("overlayDemo1"),
                    speaking: true,
                    ..Default::default()
                },
                Person {
                    id: "2".into(),
                    name: t("overlayDemo2"),
                    muted: true,
                    ..Default::default()
                },
                Person {
                    id: "3".into(),
                    name: t("overlayDemo3"),
                    me: true,
                    ..Default::default()
                },
            ],
        }
    }

    /// The app's language is written right to left
    #[cfg_attr(not(windows), allow(dead_code))]
    fn right_to_left(&self) -> bool {
        let shared = self.app.state::<crate::Shared>();
        let lang = crate::strings::language(&shared.config.lock().unwrap().language);
        lang == "ar"
    }

    #[cfg(not(windows))]
    fn refresh(self: &Arc<Self>) {}

    #[cfg(windows)]
    fn refresh(self: &Arc<Self>) {
        let settings = self.settings();
        let mut inner = self.inner.lock().unwrap();
        let demo = inner.demo_until.is_some_and(|t| Instant::now() < t);
        if !demo {
            inner.demo_until = None;
        }
        let demo_call = demo.then(|| self.demo());
        let people = if demo {
            demo_call.as_ref().map(|c| c.people.clone())
        } else {
            shown_people(inner.call.as_ref(), &settings)
        };
        let Some(people) = people else {
            // nothing to show: the window goes, and its memory with it
            if let Some(w) = inner.window.take() {
                let _ = w.destroy();
            }
            if !inner.making {
                self.drop_strays(None);
            }
            inner.loaded = None;
            inner.shown = false;
            inner.sent.clear();
            inner.ticking = false;
            return;
        };

        if inner.window.is_none() {
            // one window at a time: the refresh after making it draws
            if inner.making {
                return;
            }
            inner.making = true;
            // each window its own label: the one just destroyed may still
            // hold the last one for a moment
            inner.made += 1;
            let label = format!("{LABEL}-{}", inner.made);
            // made without the lock held: the web view's first events may
            // come while it is being made
            drop(inner);
            let made = self.make_window(&label);
            let mut inner = self.inner.lock().unwrap();
            inner.making = false;
            match made {
                Ok(w) => {
                    inner.window = Some(w);
                    inner.failures = 0;
                    drop(inner);
                    // any other overlay window (an older build made two) goes
                    self.drop_strays(Some(&label));
                    // what to show may have changed while it was made
                    self.refresh_soon();
                }
                Err(e) => {
                    log::warn!("overlay: {e}");
                    inner.failures += 1;
                    // try again shortly, a few times
                    if inner.failures <= 5 {
                        let me = self.clone();
                        tauri::async_runtime::spawn(async move {
                            tokio::time::sleep(Duration::from_millis(400)).await;
                            me.refresh_soon();
                        });
                    }
                }
            }
            return;
        }
        if !inner.ticking {
            inner.ticking = true;
            let me = self.clone();
            tauri::async_runtime::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(1)).await;
                    if !me.inner.lock().unwrap().ticking {
                        break;
                    }
                    me.refresh_soon();
                }
            });
        }

        let front = native::front();
        let show = !front.ours && (demo || front.full_screen || settings.always);
        let Some(w) = inner.window.clone() else {
            return;
        };
        if !show {
            if inner.shown {
                native::show(&w, false);
                inner.shown = false;
            }
            return;
        }
        let loaded = inner.loaded.as_deref() == Some(w.label());
        if loaded {
            let draw = json!({
                "people": people,
                "corner": settings.corner,
                "rtl": self.right_to_left(),
            })
            .to_string();
            if draw != inner.sent {
                let _ = w.eval(format!(
                    "window.__zrzurOverlay&&window.__zrzurOverlay.draw({draw})"
                ));
                inner.sent = draw;
            }
        }
        native::place(&w, front.area, settings.corner);
        if !inner.shown && loaded {
            native::show(&w, true);
            inner.shown = true;
        }
    }

    #[cfg(windows)]
    fn make_window(self: &Arc<Self>, label: &str) -> tauri::Result<WebviewWindow> {
        let me = self.clone();
        let args =
            crate::window::browser_args(&self.app.state::<crate::Shared>().config.lock().unwrap());
        let w = WebviewWindowBuilder::new(&self.app, label, WebviewUrl::App("overlay.html".into()))
            .title(format!("{} overlay", crate::identity::NAME))
            .devtools(crate::webview::INSPECT)
            .inner_size(native::WIDTH, native::HEIGHT)
            .decorations(false)
            .transparent(true)
            .shadow(false)
            .resizable(false)
            .always_on_top(true)
            .skip_taskbar(true)
            .focused(false)
            .visible(false)
            .additional_browser_args(&args)
            .on_page_load(move |w, payload| {
                if matches!(payload.event(), tauri::webview::PageLoadEvent::Finished) {
                    {
                        // by label: drawing goes only to the window that
                        // loaded (refresh compares it with the one in use)
                        let mut inner = me.inner.lock().unwrap();
                        inner.loaded = Some(w.label().to_string());
                        inner.sent.clear();
                    }
                    me.refresh_soon();
                }
            })
            .build()?;
        let _ = w.set_ignore_cursor_events(true);
        native::setup(&w);
        Ok(w)
    }

    /// Every overlay window but `keep` goes: one left over would keep the
    /// names it last drew, over every app, until the app quits
    #[cfg(windows)]
    fn drop_strays(&self, keep: Option<&str>) {
        for (label, w) in self.app.webview_windows() {
            if label.starts_with(LABEL) && Some(label.as_str()) != keep {
                let _ = w.destroy();
            }
        }
    }

    /// The app quits
    pub fn shutdown(&self) {
        self.inner.lock().unwrap().ticking = false;
    }
}

/// A screen area in physical pixels
#[cfg(windows)]
#[derive(Clone, Copy, Debug, PartialEq)]
struct Area {
    x: i32,
    y: i32,
    w: i32,
    h: i32,
}

/// What is in front right now
#[cfg(windows)]
#[derive(Default)]
struct Front {
    /// A window of another app covers its whole screen (a game)
    full_screen: bool,
    /// Zrzur itself is in front: its own window shows the call
    ours: bool,
    /// The screen of the window in front, when known
    area: Option<Area>,
}

#[cfg(windows)]
mod native {
    use super::{Area, Front};
    use tauri::WebviewWindow;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetDesktopWindow, GetForegroundWindow, GetShellWindow, GetWindowLongPtrW,
        GetWindowRect, GetWindowThreadProcessId, IsWindowVisible, IsZoomed, SetWindowLongPtrW,
        SetWindowPos, ShowWindow, GWL_EXSTYLE, GWL_STYLE, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE,
        SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
        WS_EX_TRANSPARENT,
    };

    /// The window's size in logical pixels: room for about 12 people; the
    /// rest of it is see-through and lets clicks through
    pub const WIDTH: f64 = 300.0;
    pub const HEIGHT: f64 = 560.0;

    fn hwnd(w: &WebviewWindow) -> Option<HWND> {
        w.hwnd().ok().map(|h| h.0 as HWND)
    }

    pub fn setup(w: &WebviewWindow) {
        let Some(hwnd) = hwnd(w) else { return };
        unsafe {
            // Windows 11 draws a 1 px border, round corners and a shadow
            // around top-level windows: none of them here, only the people
            const DWMWA_WINDOW_CORNER_PREFERENCE: u32 = 33;
            const DWMWA_BORDER_COLOR: u32 = 34;
            const DWMWCP_DONOTROUND: u32 = 1;
            const DWMWA_COLOR_NONE: u32 = 0xFFFF_FFFE;
            for (attr, value) in [
                (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND),
                (DWMWA_BORDER_COLOR, DWMWA_COLOR_NONE),
            ] {
                DwmSetWindowAttribute(
                    hwnd,
                    attr,
                    &value as *const u32 as *const core::ffi::c_void,
                    4,
                );
            }
            // never focused, not in Alt-Tab, clicks go through
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let want = (WS_EX_NOACTIVATE | WS_EX_TOOLWINDOW | WS_EX_TRANSPARENT) as isize;
            SetWindowLongPtrW(hwnd, GWL_EXSTYLE, ex | want);
            SetWindowPos(
                hwnd,
                HWND_TOPMOST,
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
            );
        }
    }

    pub fn show(w: &WebviewWindow, on: bool) {
        let Some(hwnd) = hwnd(w) else { return };
        unsafe {
            if on {
                // the window's own show would take the focus from the game
                ShowWindow(hwnd, SW_SHOWNOACTIVATE);
                SetWindowPos(
                    hwnd,
                    HWND_TOPMOST,
                    0,
                    0,
                    0,
                    0,
                    SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
                );
            } else {
                ShowWindow(hwnd, SW_HIDE);
            }
        }
    }

    /// Into the chosen corner of the screen the game is on
    pub fn place(w: &WebviewWindow, area: Option<Area>, corner: u8) {
        let area = area.or_else(|| {
            let m = w.primary_monitor().ok().flatten()?;
            Some(Area {
                x: m.position().x,
                y: m.position().y,
                w: m.size().width as i32,
                h: m.size().height as i32,
            })
        });
        let Some(area) = area else { return };
        let Ok(size) = w.outer_size() else { return };
        let scale = w.scale_factor().unwrap_or(1.0);
        let margin = (16.0 * scale) as i32;
        let right = corner == 1 || corner == 3;
        let bottom = corner >= 2;
        let x = if right {
            area.x + area.w - size.width as i32 - margin
        } else {
            area.x + margin
        };
        // below the top edge, where games put little; above the taskbar
        let y = if bottom {
            area.y + area.h - size.height as i32 - margin * 4
        } else {
            area.y + margin * 2
        };
        let pos = tauri::PhysicalPosition::new(x, y);
        if w.outer_position().ok() != Some(pos) {
            let _ = w.set_position(pos);
        }
    }

    pub(super) fn front() -> Front {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() || fg == GetShellWindow() || fg == GetDesktopWindow() {
                return Front::default();
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            // Zrzur's own window in front; not the tray's hidden window,
            // which takes the front while its menu is open (the overlay's
            // preview from that menu would never show)
            if pid == GetCurrentProcessId() {
                return Front {
                    ours: IsWindowVisible(fg) != 0,
                    ..Default::default()
                };
            }
            // the desktop behind the icons, the taskbar
            let mut class = [0u16; 32];
            let n = GetClassNameW(fg, class.as_mut_ptr(), class.len() as i32);
            let class = String::from_utf16_lossy(&class[..n.max(0) as usize]);
            if class == "WorkerW" || class == "Progman" || class == "Shell_TrayWnd" {
                return Front::default();
            }
            let monitor = MonitorFromWindow(fg, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return Front::default();
            }
            let m = info.rcMonitor;
            let area = Area {
                x: m.left,
                y: m.top,
                w: m.right - m.left,
                h: m.bottom - m.top,
            };
            let mut r: RECT = std::mem::zeroed();
            // a maximised app with a title bar (a browser) also covers the
            // screen when the taskbar hides itself: it is not a game
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            let app_window = IsZoomed(fg) != 0 && style & WS_CAPTION == WS_CAPTION;
            let full_screen = !app_window
                && GetWindowRect(fg, &mut r) != 0
                && r.left <= m.left
                && r.top <= m.top
                && r.right >= m.right
                && r.bottom >= m.bottom;
            Front {
                full_screen,
                ours: false,
                area: Some(area),
            }
        }
    }
}

/// The page's overlay calls: `update` (the call, or null), `state`,
/// `preview` (a short look in the chosen corner, as from the tray)
#[tauri::command]
pub async fn overlay(app: AppHandle, op: String, args: Option<Value>) -> Result<Value, String> {
    let o = app.state::<Arc<Overlay>>().inner().clone();
    match op.as_str() {
        "update" => {
            let call = match args.unwrap_or(Value::Null) {
                Value::Null => None,
                v => Some(serde_json::from_value::<Call>(v).map_err(|e| e.to_string())?),
            };
            o.set_call(call);
            Ok(Value::Null)
        }
        "state" => Ok(o.state()),
        "preview" => {
            o.preview();
            Ok(Value::Null)
        }
        _ => Err(format!("unknown overlay call: {op}")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn person(id: &str, me: bool, speaking: bool) -> Person {
        Person {
            id: id.into(),
            name: id.into(),
            me,
            speaking,
            ..Default::default()
        }
    }

    const ON: Settings = Settings {
        on: true,
        always: false,
        speaking_only: false,
        corner: 0,
    };

    #[test]
    fn alone_or_off_shows_nothing() {
        let alone = Call {
            channel: "c".into(),
            people: vec![person("me", true, true)],
        };
        assert_eq!(shown_people(Some(&alone), &ON), None);
        assert_eq!(shown_people(None, &ON), None);
        let two = Call {
            channel: "c".into(),
            people: vec![person("me", true, false), person("a", false, false)],
        };
        let off = Settings { on: false, ..ON };
        assert_eq!(shown_people(Some(&two), &off), None);
        assert_eq!(shown_people(Some(&two), &ON).map(|l| l.len()), Some(2));
    }

    #[test]
    fn speaking_only_keeps_the_window_between_words() {
        let only = Settings {
            speaking_only: true,
            ..ON
        };
        let call = Call {
            channel: "c".into(),
            people: vec![person("me", true, false), person("a", false, true)],
        };
        assert_eq!(shown_people(Some(&call), &only).unwrap().len(), 1);
        let quiet = Call {
            channel: "c".into(),
            people: vec![person("me", true, false), person("a", false, false)],
        };
        assert_eq!(shown_people(Some(&quiet), &only), Some(vec![]));
    }

    #[test]
    fn what_the_page_sends_is_cleaned() {
        let mut people: Vec<Person> = (0..40)
            .map(|i| person(&i.to_string(), false, false))
            .collect();
        people[0].name = format!("a\u{0}b{}", "x".repeat(100));
        people[0].avatar = "javascript:alert(1)".into();
        people[1].avatar = "https://cdn.zrzur.com/avatars/x".into();
        let c = Call {
            channel: "voice".into(),
            people,
        }
        .cleaned();
        assert_eq!(c.people.len(), MAX_PEOPLE);
        assert_eq!(c.people[0].name.chars().count(), 48);
        assert!(!c.people[0].name.contains('\u{0}'));
        assert_eq!(c.people[0].avatar, "");
        assert_eq!(c.people[1].avatar, "https://cdn.zrzur.com/avatars/x");
    }

    #[test]
    fn settings_from_the_file_are_bounded() {
        let mut c = crate::config::Config::default();
        // off until the person turns it on, then only who speaks
        assert!(!Settings::of(&c).on);
        assert!(Settings::of(&c).speaking_only);
        c.overlay_corner = 9.0;
        assert_eq!(Settings::of(&c).corner, 3);
        c.overlay_corner = -2.0;
        assert_eq!(Settings::of(&c).corner, 0);
    }
}
