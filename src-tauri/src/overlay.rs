//! The game overlay (Windows): Zrzur over a game, without leaving it.
//!
//! Closed, it only shows: who is in the call and who speaks (the voice box)
//! and new messages for a few seconds (notifications). Every click goes
//! through to the game and it never takes the keyboard.
//!
//! Open (its key, Shift+` unless the person chose another), it takes the
//! mouse and keyboard over the game's screen: the controls of the call
//! (mute, deafen, leave, each person's volume), a chat with the conversation
//! of a notification or of the call, and the voice box and the chat can be
//! dragged where they should stay. Esc, the key again or a click beside
//! them gives the game back its screen.
//!
//! It is its own window, not drawn inside the game: nothing is injected, so
//! anti-cheat has nothing to object to. Games in "borderless" or "windowed
//! full screen" show it; "exclusive full screen" covers it (as with every
//! overlay that does not inject). The window exists only while there is
//! something to show: no window, no web view, no memory otherwise.
//!
//! The page says what there is (`native.overlay.update`, `.notify`, `.chat`,
//! the web app's own words); what the person does in the overlay goes back
//! to the page as actions (`native.overlay.onAction`), which the page
//! carries out as if they had been done in the app. Settings live in the
//! desktop settings file, the Desktop settings page and the tray menu.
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

/// The overlay window's label (each window adds a number: `overlay-3`)
#[cfg_attr(not(windows), allow(dead_code))]
pub const LABEL: &str = "overlay";
/// Names and pictures are cut to this many people
const MAX_PEOPLE: usize = 25;
/// Notifications on screen at once (the oldest goes first)
const MAX_TOASTS: usize = 3;
/// How long a notification stays while the overlay is closed
const TOAST_TIME: Duration = Duration::from_secs(6);
/// Messages the chat shows
const MAX_MESSAGES: usize = 40;
/// Cameras and screens shown at once
const MAX_TILES: usize = 12;
/// The largest still of a camera or a screen (a small JPEG)
const MAX_FRAME: usize = 64_000;
/// The overlay's widgets, as the page and the settings file name them
pub const WIDGETS: [&str; 6] = [
    "voice",
    "notifications",
    "chat",
    "video",
    "streams",
    "activity",
];

/// Text from the page, made safe to show: no control characters, bounded
fn cut(s: &str, n: usize) -> String {
    s.chars().filter(|c| !c.is_control()).take(n).collect()
}

/// Message text keeps its line breaks
fn cut_text(s: &str, n: usize) -> String {
    s.chars()
        .filter(|c| *c == '\n' || !c.is_control())
        .take(n)
        .collect()
}

/// A picture's address: https only
fn picture(s: &mut String) {
    // a debug build also takes the local test server's pictures (the local
    // stack serves them over http); a release build, https only
    let local = cfg!(debug_assertions)
        && (s.starts_with("http://127.0.0.1:") || s.starts_with("http://localhost:"));
    if !(s.starts_with("https://") || local) || s.len() > 2048 {
        s.clear();
    }
}

/// A still the overlay may show: a small JPEG, as data, nothing else
fn still_ok(s: &str) -> bool {
    const HEAD: &str = "data:image/jpeg;base64,";
    s.len() <= MAX_FRAME
        && s.starts_with(HEAD)
        && s[HEAD.len()..]
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'+' || b == b'/' || b == b'=')
}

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
    /// How loud you hear them (1 as they are, up to 3)
    pub volume: f64,
}

/// A camera or a shared screen in the call
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Tile {
    /// The page's name for it (its frames come under this name)
    pub id: String,
    /// Whose it is
    pub person: String,
    pub name: String,
    /// "camera" or "screen"
    pub kind: String,
    /// Its picture comes in (someone else's screen waits for "Watch")
    pub watching: bool,
    pub me: bool,
}

/// What the person is playing (the activity widget)
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Playing {
    pub name: String,
    /// Since when, in milliseconds since 1970 (0: unknown)
    pub since: f64,
    /// Its picture (https only)
    pub picture: String,
}

/// The call the page is in
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Call {
    pub channel: String,
    /// The server's name ("" for a direct call)
    pub server: String,
    /// Connected (false while it connects again)
    pub connected: bool,
    /// The person's own camera and screen share are on
    pub camera: bool,
    pub sharing: bool,
    pub people: Vec<Person>,
    pub tiles: Vec<Tile>,
    pub playing: Option<Playing>,
}

impl Call {
    /// What the page sent, made safe to show: short texts, https pictures
    /// only, a bounded list
    pub fn cleaned(mut self) -> Self {
        self.channel = cut(&self.channel, 64);
        self.server = cut(&self.server, 64);
        self.tiles
            .retain(|t| t.kind == "camera" || t.kind == "screen");
        self.tiles.truncate(MAX_TILES);
        for t in &mut self.tiles {
            t.id = cut(&t.id, 128);
            t.person = cut(&t.person, 64);
            t.name = cut(&t.name, 48);
        }
        if let Some(p) = &mut self.playing {
            p.name = cut(&p.name, 64);
            picture(&mut p.picture);
            if !p.since.is_finite() || p.since < 0.0 {
                p.since = 0.0;
            }
        }
        if self.playing.as_ref().is_some_and(|p| p.name.is_empty()) {
            self.playing = None;
        }
        self.people.truncate(MAX_PEOPLE);
        for p in &mut self.people {
            p.id = cut(&p.id, 64);
            p.name = cut(&p.name, 48);
            picture(&mut p.avatar);
            p.volume = if p.volume.is_finite() {
                p.volume.clamp(0.0, 3.0)
            } else {
                1.0
            };
        }
        self
    }
}

/// A new message to show over the game
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Toast {
    /// Who wrote, or the conversation's name
    pub title: String,
    pub body: String,
    pub avatar: String,
    /// The conversation it belongs to (opens in the overlay's chat)
    pub channel: String,
    /// Given by the app: tells toasts apart
    pub id: u64,
}

impl Toast {
    fn cleaned(mut self) -> Self {
        self.title = cut(&self.title, 64);
        self.body = cut(&self.body, 160);
        self.channel = cut(&self.channel, 64);
        picture(&mut self.avatar);
        self
    }
}

/// One message in the overlay's chat
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct ChatMessage {
    pub id: String,
    pub author: String,
    pub avatar: String,
    pub text: String,
    /// The time to show next to it ("21:04"), as the page writes it
    pub time: String,
    /// Written by the person using the app
    pub me: bool,
}

/// The conversation in the overlay's chat
#[derive(Clone, Debug, Default, PartialEq, Deserialize, Serialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Chat {
    pub channel: String,
    /// Its name ("# general", a person's name)
    pub title: String,
    pub messages: Vec<ChatMessage>,
    /// The person may write there
    pub can_send: bool,
}

impl Chat {
    fn cleaned(mut self) -> Self {
        self.channel = cut(&self.channel, 64);
        self.title = cut(&self.title, 64);
        let skip = self.messages.len().saturating_sub(MAX_MESSAGES);
        self.messages.drain(..skip);
        for m in &mut self.messages {
            m.id = cut(&m.id, 64);
            m.author = cut(&m.author, 48);
            m.text = cut_text(&m.text, 2000);
            m.time = cut(&m.time, 16);
            picture(&mut m.avatar);
        }
        self
    }
}

/// The key that opens the overlay: a `KeyboardEvent.code` and the
/// modifiers it needs ("Ctrl+Shift+KeyO")
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyBind {
    pub code: &'static str,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
}

impl KeyBind {
    pub fn parse(text: &str) -> Option<Self> {
        let mut bind = KeyBind {
            code: "",
            ctrl: false,
            shift: false,
            alt: false,
        };
        let parts: Vec<&str> = text.split('+').map(str::trim).collect();
        let (last, mods) = parts.split_last()?;
        for m in mods {
            match *m {
                "Ctrl" => bind.ctrl = true,
                "Shift" => bind.shift = true,
                "Alt" => bind.alt = true,
                _ => return None,
            }
        }
        // a key Windows can name, and not a modifier by itself
        crate::keys::scan_of_code(last)?;
        if last.starts_with("Control")
            || last.starts_with("Shift")
            || last.starts_with("Alt")
            || last.starts_with("Meta")
        {
            return None;
        }
        bind.code = crate::keys::known_code(last)?;
        Some(bind)
    }

    /// As people read it: "Shift+`", "Ctrl+Shift+O"
    pub fn label(&self) -> String {
        let key = match self.code {
            "Backquote" => "`".to_string(),
            "Backslash" => "\\".to_string(),
            "Tab" => "Tab".to_string(),
            c if c.starts_with("Key") => c[3..].to_string(),
            c if c.starts_with("Digit") => c[5..].to_string(),
            c => c.to_string(),
        };
        let mut out = String::new();
        if self.ctrl {
            out.push_str("Ctrl+");
        }
        if self.shift {
            out.push_str("Shift+");
        }
        if self.alt {
            out.push_str("Alt+");
        }
        out.push_str(&key);
        out
    }
}

/// The overlay's settings (in the desktop settings file)
#[derive(Clone, Debug, PartialEq)]
pub struct Settings {
    /// Shown over games at all
    pub on: bool,
    /// Also when no game is in front (any other app)
    pub always: bool,
    /// Only who is speaking right now
    pub speaking_only: bool,
    /// 0 top left, 1 top right, 2 bottom left, 3 bottom right
    pub corner: u8,
    /// The key that opens it
    pub key: KeyBind,
    /// New messages over the game
    pub notifications: bool,
    /// None of them while Zrzur is open on another screen
    pub quiet_beside: bool,
    pub big_avatars: bool,
    /// 0 always, 1 while speaking, 2 never
    pub names: u8,
    /// Each widget's place, pin, size and opacity
    pub widgets: Widgets,
}

/// One widget of the overlay
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct Widget {
    /// Where it was dragged to: the share of the screen (-1: its own place)
    pub x: f64,
    pub y: f64,
    /// Shown over the game while the overlay is closed too
    pub pinned: bool,
    /// 0 small, 1 large
    pub size: u8,
    /// 0.2 to 1
    pub opacity: f64,
}

impl Widget {
    fn default_of(name: &str) -> Self {
        Widget {
            x: -1.0,
            y: -1.0,
            // who speaks and new messages stay over the game, like Discord's
            pinned: matches!(name, "voice" | "notifications"),
            size: 0,
            opacity: 1.0,
        }
    }
}

/// All the widgets, each with its settings (defaults for any not saved)
#[derive(Clone, Debug, PartialEq)]
pub struct Widgets(pub Vec<(&'static str, Widget)>);

impl Default for Widgets {
    fn default() -> Self {
        Widgets(
            WIDGETS
                .iter()
                .map(|n| (*n, Widget::default_of(n)))
                .collect(),
        )
    }
}

impl Widgets {
    /// Read from the settings file or the page: unknown names are left out,
    /// every value is bounded, anything odd is that widget's default
    pub fn read(v: &Value) -> Self {
        let place = |n: Option<f64>| match n.filter(|n| n.is_finite()) {
            Some(n) if n >= 0.0 => n.min(1.0),
            _ => -1.0,
        };
        Widgets(
            WIDGETS
                .iter()
                .map(|name| {
                    let d = Widget::default_of(name);
                    let Some(w) = v.get(*name).filter(|w| w.is_object()) else {
                        return (*name, d);
                    };
                    let num = |k: &str| w.get(k).and_then(Value::as_f64);
                    (
                        *name,
                        Widget {
                            x: if w.get("x").is_some() {
                                place(num("x"))
                            } else {
                                d.x
                            },
                            y: if w.get("y").is_some() {
                                place(num("y"))
                            } else {
                                d.y
                            },
                            pinned: w.get("pinned").and_then(Value::as_bool).unwrap_or(d.pinned),
                            size: num("size")
                                .filter(|n| n.is_finite())
                                .map(|n| n.round().clamp(0.0, 1.0) as u8)
                                .unwrap_or(d.size),
                            opacity: num("opacity")
                                .filter(|n| n.is_finite())
                                .map(|n| n.clamp(0.2, 1.0))
                                .unwrap_or(d.opacity),
                        },
                    )
                })
                .collect(),
        )
    }

    pub fn get(&self, name: &str) -> &Widget {
        &self
            .0
            .iter()
            .find(|(n, _)| *n == name)
            .expect("every widget is listed")
            .1
    }

    pub fn to_map(&self) -> serde_json::Map<String, Value> {
        self.0
            .iter()
            .map(|(n, w)| (n.to_string(), json!(w)))
            .collect()
    }

    /// This one changed (dragged, pinned, resized): the rest stay
    fn with(&self, name: &str, change: &serde_json::Map<String, Value>) -> Self {
        let mut all = Value::Object(self.to_map());
        if let Some(Value::Object(w)) = all.get_mut(name) {
            for (k, v) in change {
                w.insert(k.clone(), v.clone());
            }
        }
        Widgets::read(&all)
    }
}

impl Settings {
    pub fn of(c: &crate::config::Config) -> Self {
        Self {
            on: c.overlay,
            always: c.overlay_always,
            speaking_only: c.overlay_speaking_only,
            corner: (c.overlay_corner.round().clamp(0.0, 3.0)) as u8,
            key: KeyBind::parse(&c.overlay_key)
                .or_else(|| KeyBind::parse("Shift+Backquote"))
                .expect("the default key is known"),
            notifications: c.overlay_notifications,
            quiet_beside: c.overlay_quiet_beside,
            big_avatars: c.overlay_big_avatars,
            names: (c.overlay_names.round().clamp(0.0, 2.0)) as u8,
            widgets: Widgets::read(&Value::Object(c.overlay_widgets.clone())),
        }
    }
}

#[cfg_attr(not(windows), allow(dead_code))]
/// Who to list, or nothing to show: only while someone else is in the call
/// (alone there is nobody to show). Open, everyone is listed: the person is
/// looking, and the controls are there.
pub fn shown_people(call: Option<&Call>, settings: &Settings, open: bool) -> Option<Vec<Person>> {
    let call = call?;
    if !settings.on {
        return None;
    }
    if open {
        return Some(call.people.clone());
    }
    if !settings.widgets.get("voice").pinned || !call.people.iter().any(|p| !p.me) {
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

/// An action from the overlay, checked before it goes anywhere. The overlay
/// page is the app's own, but what it carries came from the page and from
/// other people (names, messages): nothing is taken unchecked.
#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    /// Back to the game
    Close,
    /// A widget was dragged, pinned, resized or made see-through
    Widget {
        what: &'static str,
        change: serde_json::Map<String, Value>,
    },
    /// Every widget back to its own place and settings
    ResetLayout,
    /// One of the overlay's own settings (from a widget's settings)
    Setting(serde_json::Map<String, Value>),
    /// For the page: the call's controls and the chat
    ToPage(Value),
}

impl Action {
    pub fn parse(v: &Value) -> Option<Self> {
        let kind = v.get("type")?.as_str()?;
        let text = |key: &str, n: usize| {
            v.get(key)
                .and_then(Value::as_str)
                .map(|s| cut_text(s, n))
                .filter(|s| !s.trim().is_empty())
        };
        let id = |key: &str| text(key, 64).filter(|s| !s.contains('\n'));
        let share = |key: &str| {
            v.get(key)
                .and_then(Value::as_f64)
                .filter(|n| n.is_finite())
                .map(|n| n.clamp(0.0, 1.0))
        };
        Some(match kind {
            "close" => Action::Close,
            "moved" | "widget" => {
                let name = v.get("what")?.as_str()?;
                let what = *WIDGETS.iter().find(|w| **w == name)?;
                let mut change = serde_json::Map::new();
                if kind == "moved" {
                    change.insert("x".into(), json!(share("x")?));
                    change.insert("y".into(), json!(share("y")?));
                } else {
                    if let Some(b) = v.get("pinned").and_then(Value::as_bool) {
                        change.insert("pinned".into(), json!(b));
                    }
                    if let Some(n) = v
                        .get("size")
                        .and_then(Value::as_f64)
                        .filter(|n| n.is_finite())
                    {
                        change.insert("size".into(), json!(n.round().clamp(0.0, 1.0)));
                    }
                    if let Some(n) = v
                        .get("opacity")
                        .and_then(Value::as_f64)
                        .filter(|n| n.is_finite())
                    {
                        change.insert("opacity".into(), json!(n.clamp(0.2, 1.0)));
                    }
                    if change.is_empty() {
                        return None;
                    }
                }
                Action::Widget { what, change }
            }
            "resetLayout" => Action::ResetLayout,
            "setting" => {
                let key = v.get("key")?.as_str()?;
                let value = v.get("value")?;
                let ok = match key {
                    "overlaySpeakingOnly" | "overlayBigAvatars" | "overlayNotifications" => {
                        value.is_boolean()
                    }
                    "overlayNames" => value.as_f64().is_some_and(|n| n.is_finite()),
                    _ => false,
                };
                if !ok {
                    return None;
                }
                let mut m = serde_json::Map::new();
                m.insert(key.into(), value.clone());
                Action::Setting(m)
            }
            "toggleMute" | "toggleDeafen" | "leave" | "toggleCamera" | "toggleShare" => {
                Action::ToPage(json!({ "type": kind }))
            }
            "watch" => Action::ToPage(json!({ "type": kind, "id": text("id", 128)? })),
            "volume" => {
                let value = v
                    .get("value")
                    .and_then(Value::as_f64)
                    .filter(|n| n.is_finite())?
                    .clamp(0.0, 3.0);
                Action::ToPage(json!({ "type": kind, "id": id("id")?, "value": value }))
            }
            "openChat" | "openInApp" => {
                Action::ToPage(json!({ "type": kind, "channel": id("channel") }))
            }
            "send" => Action::ToPage(json!({
                "type": kind,
                "channel": id("channel")?,
                "text": text("text", 2000)?,
            })),
            _ => return None,
        })
    }
}

#[derive(Default)]
#[cfg_attr(not(windows), allow(dead_code))]
struct Inner {
    call: Option<Call>,
    toasts: Vec<(Toast, Instant)>,
    toast_ids: u64,
    chat: Option<Chat>,
    /// The overlay is open: it has the mouse and keyboard
    open: bool,
    /// The window that was in front when it opened (given back on close)
    game: Option<isize>,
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
    /// The key that opens the overlay, while the overlay is on
    #[cfg(windows)]
    hotkey: Option<(KeyBind, native::HotKey)>,
    /// Which stills the page sends now (cameras, screens): only while a
    /// widget that shows them is on screen
    want: (bool, bool),
}

pub struct Overlay {
    app: AppHandle,
    inner: Mutex<Inner>,
}

impl Overlay {
    pub fn new(app: AppHandle) -> Arc<Self> {
        let me = Arc::new(Self {
            app,
            inner: Mutex::new(Inner::default()),
        });
        me.refresh_soon();
        me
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

    /// A new message: shown over a game, if the person wants them
    pub fn notify(self: &Arc<Self>, toast: Toast) {
        let s = self.settings();
        if !s.on || !s.notifications {
            return;
        }
        // only over a game: elsewhere the system's own notification is seen
        #[cfg(windows)]
        {
            let front = native::front();
            if front.ours || !(front.full_screen || s.always) {
                return;
            }
            // Zrzur is open on another screen (a tall one beside the game):
            // the message shows there, not twice
            if s.quiet_beside
                && crate::window::main_window(&self.app)
                    .is_some_and(|w| beside(native::shown_on(&w), front.area))
            {
                return;
            }
        }
        {
            let mut inner = self.inner.lock().unwrap();
            inner.toast_ids += 1;
            let mut toast = toast.cleaned();
            toast.id = inner.toast_ids;
            if toast.title.is_empty() && toast.body.is_empty() {
                return;
            }
            inner.toasts.push((toast, Instant::now() + TOAST_TIME));
            let over = inner.toasts.len().saturating_sub(MAX_TOASTS);
            inner.toasts.drain(..over);
        }
        self.refresh_soon();
        let me = self.clone();
        tauri::async_runtime::spawn(async move {
            tokio::time::sleep(TOAST_TIME + Duration::from_millis(100)).await;
            me.refresh_soon();
        });
    }

    /// The conversation in the overlay's chat (`None`: none)
    pub fn set_chat(self: &Arc<Self>, chat: Option<Chat>) {
        let chat = chat.map(Chat::cleaned);
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.chat == chat {
                return;
            }
            inner.chat = chat;
        }
        self.refresh_soon();
    }

    /// Stills of cameras and screens (a small JPEG each, a few a second):
    /// straight to the overlay's page, kept nowhere. Only the call's own
    /// tiles, only while a widget shows them, only JPEG data.
    // the last step only exists on Windows
    #[cfg_attr(not(windows), allow(clippy::needless_return))]
    pub fn frames(&self, frames: serde_json::Map<String, Value>) {
        let inner = self.inner.lock().unwrap();
        let (camera, screen) = inner.want;
        let Some(call) = inner.call.as_ref() else {
            return;
        };
        let ok: serde_json::Map<String, Value> = frames
            .into_iter()
            .filter(|(id, data)| {
                let kind_wanted = call.tiles.iter().any(|t| {
                    &t.id == id
                        && ((t.kind == "camera" && camera) || (t.kind == "screen" && screen))
                });
                kind_wanted && data.as_str().is_some_and(still_ok)
            })
            .collect();
        if ok.is_empty() {
            return;
        }
        #[cfg(windows)]
        if let Some(w) = inner.window.as_ref().filter(|_| inner.shown) {
            let _ = w.eval(format!(
                "window.__zrzurOverlay&&window.__zrzurOverlay.frames({})",
                Value::Object(ok)
            ));
        }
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

    /// The key was pressed: open, or back to the game (the key is Windows only)
    #[cfg_attr(not(windows), allow(dead_code))]
    pub fn toggle(self: &Arc<Self>) {
        let open = !self.inner.lock().unwrap().open;
        self.set_open(open);
    }

    pub fn set_open(self: &Arc<Self>, open: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.open == open {
                return;
            }
            inner.open = open;
            #[cfg(windows)]
            if open {
                inner.game = native::foreground_other();
            }
        }
        // the page shows what the chat needs only while open
        self.tell_page(json!({ "type": "open", "open": open }));
        self.refresh_soon();
    }

    /// What the person did in the overlay
    pub fn act(self: &Arc<Self>, action: Action) {
        match action {
            Action::Close => self.set_open(false),
            Action::Widget { what, change } => {
                {
                    let shared = self.app.state::<crate::Shared>();
                    let mut c = shared.config.lock().unwrap();
                    let now = Widgets::read(&Value::Object(c.overlay_widgets.clone()));
                    c.overlay_widgets = now.with(what, &change).to_map();
                    c.save();
                }
                self.settings_changed();
            }
            Action::ResetLayout => {
                {
                    let shared = self.app.state::<crate::Shared>();
                    let mut c = shared.config.lock().unwrap();
                    c.overlay_widgets = serde_json::Map::new();
                    c.save();
                }
                self.settings_changed();
            }
            Action::Setting(m) => {
                {
                    let shared = self.app.state::<crate::Shared>();
                    let mut c = shared.config.lock().unwrap();
                    c.apply(&Value::Object(m));
                    c.save();
                }
                self.settings_changed();
            }
            Action::ToPage(v) => {
                // these need the app's window (a screen to pick, the whole
                // conversation): the overlay goes, the app comes forward
                let kind = v.get("type").and_then(Value::as_str).unwrap_or("");
                let sharing = self
                    .inner
                    .lock()
                    .unwrap()
                    .call
                    .as_ref()
                    .is_some_and(|c| c.sharing);
                if kind == "openInApp" || (kind == "toggleShare" && !sharing) {
                    self.set_open(false);
                    crate::window::bring_back(&self.app);
                }
                self.tell_page(v);
            }
        }
    }

    /// An action for the page (only the app's own page has the receiver)
    fn tell_page(&self, v: Value) {
        if let Some(w) = crate::window::main_window(&self.app) {
            let _ = w.eval(format!(
                "window.__zrzurOverlay&&window.__zrzurOverlay.action({v})"
            ));
        }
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
            "key": format!(
                "{}{}{}{}",
                if s.key.ctrl { "Ctrl+" } else { "" },
                if s.key.shift { "Shift+" } else { "" },
                if s.key.alt { "Alt+" } else { "" },
                s.key.code
            ),
            "keyLabel": s.key.label(),
            "notifications": s.notifications,
            "quietBeside": s.quiet_beside,
            "bigAvatars": s.big_avatars,
            "names": s.names,
            "widgets": s.widgets.to_map(),
            "open": self.inner.lock().unwrap().open,
        })
    }

    fn settings(&self) -> Settings {
        Settings::of(&self.app.state::<crate::Shared>().config.lock().unwrap())
    }

    /// Window work runs on the main thread
    fn refresh_soon(self: &Arc<Self>) {
        // never inline: this is called from synchronous commands and page
        // handlers, where making the window would hang (see `crate::later`)
        let me = self.clone();
        crate::later(&self.app, move || me.refresh());
    }

    /// The sample call of the preview
    #[cfg_attr(not(windows), allow(dead_code))]
    fn demo(&self) -> Call {
        let lang = self.language();
        let t = |k: &str| crate::strings::text(lang, k);
        Call {
            channel: String::new(),
            people: vec![
                Person {
                    id: "1".into(),
                    name: t("overlayDemo1"),
                    speaking: true,
                    volume: 1.0,
                    ..Default::default()
                },
                Person {
                    id: "2".into(),
                    name: t("overlayDemo2"),
                    muted: true,
                    volume: 1.0,
                    ..Default::default()
                },
                Person {
                    id: "3".into(),
                    name: t("overlayDemo3"),
                    me: true,
                    volume: 1.0,
                    ..Default::default()
                },
            ],
            connected: true,
            ..Default::default()
        }
    }

    #[cfg_attr(not(windows), allow(dead_code))]
    fn language(&self) -> &'static str {
        let shared = self.app.state::<crate::Shared>();
        let lang = crate::strings::language(&shared.config.lock().unwrap().language);
        lang
    }

    /// The words the overlay page shows, in the app's language
    #[cfg_attr(not(windows), allow(dead_code))]
    fn words(&self, key_label: &str) -> Value {
        let lang = self.language();
        let mut words = serde_json::Map::new();
        for k in [
            "overlayMute",
            "overlayUnmute",
            "overlayDeafen",
            "overlayUndeafen",
            "overlayLeave",
            "overlayOpenApp",
            "overlayNoCall",
            "overlayVolume",
            "overlayNoChat",
            "overlayMessage",
            "overlayDrag",
            "overlayClose",
            "overlayChat",
            "overlayVoice",
            "overlayCantSend",
            "overlayCamera",
            "overlayCameraOff",
            "overlayShare",
            "overlayStopShare",
            "overlayConnected",
            "overlayConnecting",
            "overlayNotifications",
            "overlayVideo",
            "overlayStreams",
            "overlayActivity",
            "overlayPlaying",
            "overlayWatch",
            "overlayWatchStream",
            "overlayPin",
            "overlayUnpin",
            "overlaySettings",
            "overlayOpacity",
            "overlaySize",
            "overlaySmall",
            "overlayLarge",
            "overlayNames",
            "overlayNamesAlways",
            "overlayNamesSpeaking",
            "overlayNamesNever",
            "overlaySpeakingOnly",
            "overlayBigAvatars",
            "overlayShowMessages",
            "overlayResetLayout",
            "overlayLive",
            "overlayNoVideo",
            "overlayNoStreams",
            "overlayNotPlaying",
            "overlayNoMessages",
            "overlayDirect",
        ] {
            words.insert(k.into(), Value::String(crate::strings::text(lang, k)));
        }
        words.insert(
            "overlayHint".into(),
            Value::String(crate::strings::text(lang, "overlayHint").replace("{key}", key_label)),
        );
        words.insert(
            "overlayReply".into(),
            Value::String(crate::strings::text(lang, "overlayReply").replace("{key}", key_label)),
        );
        Value::Object(words)
    }

    #[cfg(not(windows))]
    fn refresh(self: &Arc<Self>) {}

    #[cfg(windows)]
    fn refresh(self: &Arc<Self>) {
        let settings = self.settings();
        let mut inner = self.inner.lock().unwrap();

        // the key works while the overlay is on (and is let go when it is
        // off, so the game gets it back)
        let want_key = settings.on.then(|| settings.key.clone());
        if inner.hotkey.as_ref().map(|(k, _)| k) != want_key.as_ref() {
            inner.hotkey = None;
            if let Some(key) = want_key {
                let me = Arc::downgrade(self);
                match native::HotKey::start(&key, move || {
                    if let Some(me) = me.upgrade() {
                        let m = me.clone();
                        crate::later(&me.app, move || m.toggle());
                    }
                }) {
                    Some(h) => inner.hotkey = Some((key, h)),
                    None => log::warn!("overlay: the key {} is taken", key.label()),
                }
            }
        }
        if !settings.on && inner.open {
            inner.open = false;
        }

        let now = Instant::now();
        let demo = inner.demo_until.is_some_and(|t| now < t);
        if !demo {
            inner.demo_until = None;
        }
        // toasts wait while it is open (the chat is there); closed, each
        // goes after its time
        let open = inner.open;
        if !open {
            inner.toasts.retain(|(_, until)| now < *until);
            if !settings.widgets.get("notifications").pinned {
                inner.toasts.clear();
            }
        }
        let demo_call = demo.then(|| self.demo());
        let people = if demo {
            demo_call.as_ref().map(|c| c.people.clone())
        } else {
            shown_people(inner.call.as_ref(), &settings, open)
        };
        // pinned widgets with something in them keep the window too
        let w = &settings.widgets;
        let call_on = settings.on && inner.call.is_some();
        let tiles_of = |kind: &str| {
            inner
                .call
                .as_ref()
                .is_some_and(|c| c.tiles.iter().any(|t| t.kind == kind))
        };
        let pinned_extra = call_on
            && ((w.get("video").pinned && tiles_of("camera"))
                || (w.get("streams").pinned && tiles_of("screen"))
                || (w.get("activity").pinned
                    && inner.call.as_ref().is_some_and(|c| c.playing.is_some())));
        let toasts_shown = w.get("notifications").pinned && !inner.toasts.is_empty();
        let anything = open || people.is_some() || toasts_shown || pinned_extra;
        if !anything {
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
            drop(inner);
            self.want_frames(false, false);
            return;
        }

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
        let game = front.full_screen || settings.always;
        // open: always (it is in front itself). Closed: over a game, never
        // over Zrzur's own window (which shows the call and the messages)
        let show = open || (!front.ours && (demo || game));
        let Some(w) = inner.window.clone() else {
            return;
        };
        if !show {
            if inner.shown {
                native::show(&w, false);
                inner.shown = false;
            }
            // the messages were for the game: they are old news by now
            inner.toasts.clear();
            drop(inner);
            self.want_frames(false, false);
            return;
        }
        let loaded = inner.loaded.as_deref() == Some(w.label());
        if loaded {
            let label = settings.key.label();
            let call = inner.call.as_ref();
            let draw = json!({
                "open": open,
                "people": people.unwrap_or_default(),
                "inCall": call.is_some(),
                "channel": call.map(|c| c.channel.clone()).unwrap_or_default(),
                "server": call.map(|c| c.server.clone()).unwrap_or_default(),
                "connected": call.is_some_and(|c| c.connected),
                "camera": call.is_some_and(|c| c.camera),
                "sharing": call.is_some_and(|c| c.sharing),
                "tiles": call.map(|c| c.tiles.clone()).unwrap_or_default(),
                "playing": call.and_then(|c| c.playing.clone()),
                "widgets": settings.widgets.to_map(),
                "speakingOnly": settings.speaking_only,
                "notifications": settings.notifications,
                "keyLabel": label.clone(),
                "toasts": inner.toasts.iter().map(|(t, _)| t).collect::<Vec<_>>(),
                "chat": if open { json!(inner.chat) } else { Value::Null },
                "corner": settings.corner,
                "rtl": self.language() == "ar",
                "bigAvatars": settings.big_avatars,
                "names": settings.names,
                "words": self.words(&label),
            })
            .to_string();
            if draw != inner.sent {
                let _ = w.eval(format!(
                    "window.__zrzurOverlay&&window.__zrzurOverlay.draw({draw})"
                ));
                inner.sent = draw;
            }
        }
        // the game's screen when it opened; else the one in front
        let area = if open {
            inner.game.and_then(native::area_of).or(front.area)
        } else {
            front.area
        };
        native::place(&w, area);
        native::interactive(&w, open);
        if open {
            if !inner.shown && loaded {
                native::show(&w, true);
                inner.shown = true;
            }
            if inner.shown {
                native::take_focus(&w);
            }
        } else {
            if let Some(game) = inner.game.take() {
                native::give_back(game);
            }
            if !inner.shown && loaded {
                native::show(&w, true);
                inner.shown = true;
            }
        }
        // stills only for widgets on screen now
        let shown = inner.shown;
        let w = &settings.widgets;
        let camera = shown && (open || w.get("video").pinned);
        let screen = shown && (open || w.get("streams").pinned);
        drop(inner);
        self.want_frames(camera, screen);
    }

    /// Tell the page which stills to send (only when that changes)
    #[cfg_attr(not(windows), allow(dead_code))]
    fn want_frames(&self, camera: bool, screen: bool) {
        {
            let mut inner = self.inner.lock().unwrap();
            if inner.want == (camera, screen) {
                return;
            }
            inner.want = (camera, screen);
        }
        self.tell_page(json!({ "type": "frames", "camera": camera, "screen": screen }));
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
        let mut inner = self.inner.lock().unwrap();
        inner.ticking = false;
        #[cfg(windows)]
        {
            inner.hotkey = None;
        }
    }
}

/// Zrzur's window is on screen (`main`: its screen) and that is not the
/// game's screen
#[cfg(windows)]
fn beside(main: Option<Area>, game: Option<Area>) -> bool {
    matches!((main, game), (Some(m), Some(g)) if m != g)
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
    use super::{Area, Front, KeyBind};
    use tauri::WebviewWindow;
    use windows_sys::Win32::Foundation::{HWND, RECT};
    use windows_sys::Win32::Graphics::Dwm::{DwmGetWindowAttribute, DwmSetWindowAttribute};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTONEAREST,
    };
    use windows_sys::Win32::System::Threading::{GetCurrentProcessId, GetCurrentThreadId};
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        MapVirtualKeyW, RegisterHotKey, UnregisterHotKey, MAPVK_VSC_TO_VK_EX, MOD_ALT, MOD_CONTROL,
        MOD_NOREPEAT, MOD_SHIFT,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, GetClassNameW, GetDesktopWindow, GetForegroundWindow,
        GetMessageW, GetShellWindow, GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId,
        IsIconic, IsWindow, IsWindowVisible, IsZoomed, PostThreadMessageW, SetForegroundWindow,
        SetWindowLongPtrW, SetWindowPos, ShowWindow, ASFW_ANY, GWL_EXSTYLE, GWL_STYLE,
        HWND_TOPMOST, MSG, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SW_HIDE, SW_SHOWNOACTIVATE,
        WM_HOTKEY, WM_QUIT, WS_CAPTION, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    /// The window's first size; it is then laid over the game's screen
    pub const WIDTH: f64 = 300.0;
    pub const HEIGHT: f64 = 560.0;

    fn hwnd(w: &WebviewWindow) -> Option<HWND> {
        w.hwnd().ok().map(|h| h.0 as HWND)
    }

    pub fn setup(w: &WebviewWindow) {
        let Some(hwnd) = hwnd(w) else { return };
        unsafe {
            // Windows 11 draws a 1 px border, round corners and a shadow
            // around top-level windows: none of them here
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
        }
        interactive(w, false);
    }

    /// Open: the window takes clicks and keys. Closed: never focused, not in
    /// Alt-Tab, clicks go through. (Not in Alt-Tab either way.)
    pub fn interactive(w: &WebviewWindow, on: bool) {
        let Some(hwnd) = hwnd(w) else { return };
        let _ = w.set_ignore_cursor_events(!on);
        unsafe {
            let ex = GetWindowLongPtrW(hwnd, GWL_EXSTYLE);
            let through = (WS_EX_NOACTIVATE | WS_EX_TRANSPARENT) as isize;
            let want = if on {
                (ex & !through) | WS_EX_TOOLWINDOW as isize
            } else {
                ex | through | WS_EX_TOOLWINDOW as isize
            };
            if want != ex {
                SetWindowLongPtrW(hwnd, GWL_EXSTYLE, want);
            }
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

    /// The screen a window is seen on: none when it is hidden, minimised
    /// or on another virtual desktop (cloaked)
    pub fn shown_on(w: &WebviewWindow) -> Option<Area> {
        let hwnd = hwnd(w)?;
        unsafe {
            if IsWindowVisible(hwnd) == 0 || IsIconic(hwnd) != 0 {
                return None;
            }
            const DWMWA_CLOAKED: u32 = 14;
            let mut cloaked = 0u32;
            let read = DwmGetWindowAttribute(
                hwnd,
                DWMWA_CLOAKED,
                &mut cloaked as *mut u32 as *mut core::ffi::c_void,
                4,
            );
            if read == 0 && cloaked != 0 {
                return None;
            }
        }
        monitor_area(hwnd)
    }

    /// Open: the keyboard comes here (the key's thread allowed it)
    pub fn take_focus(w: &WebviewWindow) {
        let Some(hwnd) = hwnd(w) else { return };
        unsafe {
            if GetForegroundWindow() != hwnd {
                SetForegroundWindow(hwnd);
                let _ = w.set_focus();
            }
        }
    }

    /// Closed again: the game gets its keyboard back
    pub fn give_back(game: isize) {
        let hwnd = game as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                SetForegroundWindow(hwnd);
            }
        }
    }

    /// The window in front, unless it is Zrzur's own
    pub fn foreground_other() -> Option<isize> {
        unsafe {
            let fg = GetForegroundWindow();
            if fg.is_null() {
                return None;
            }
            let mut pid = 0u32;
            GetWindowThreadProcessId(fg, &mut pid);
            (pid != GetCurrentProcessId()).then_some(fg as isize)
        }
    }

    fn monitor_area(hwnd: HWND) -> Option<Area> {
        unsafe {
            let monitor = MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST);
            let mut info: MONITORINFO = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(monitor, &mut info) == 0 {
                return None;
            }
            let m = info.rcMonitor;
            Some(Area {
                x: m.left,
                y: m.top,
                w: m.right - m.left,
                h: m.bottom - m.top,
            })
        }
    }

    /// The screen a window is on
    pub fn area_of(hwnd: isize) -> Option<Area> {
        let hwnd = hwnd as HWND;
        unsafe {
            if IsWindow(hwnd) == 0 {
                return None;
            }
        }
        monitor_area(hwnd)
    }

    /// Over the whole screen the game is on: the page places its boxes,
    /// and the rest is see-through
    pub fn place(w: &WebviewWindow, area: Option<Area>) {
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
        let pos = tauri::PhysicalPosition::new(area.x, area.y);
        let size = tauri::PhysicalSize::new(area.w.max(1) as u32, area.h.max(1) as u32);
        if w.outer_position().ok() != Some(pos) {
            let _ = w.set_position(pos);
        }
        if w.outer_size().ok() != Some(size) {
            let _ = w.set_size(size);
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
            let Some(area) = monitor_area(fg) else {
                return Front::default();
            };
            let mut r: RECT = std::mem::zeroed();
            // a maximised app with a title bar (a browser) also covers the
            // screen when the taskbar hides itself: it is not a game
            let style = GetWindowLongPtrW(fg, GWL_STYLE) as u32;
            let app_window = IsZoomed(fg) != 0 && style & WS_CAPTION == WS_CAPTION;
            let full_screen = !app_window
                && GetWindowRect(fg, &mut r) != 0
                && r.left <= area.x
                && r.top <= area.y
                && r.right >= area.x + area.w
                && r.bottom >= area.y + area.h;
            Front {
                full_screen,
                ours: false,
                area: Some(area),
            }
        }
    }

    /// The overlay's key, held for the whole system while the overlay is
    /// on. Windows hands it over even while a game is in front, and lets
    /// the thread that got it bring a window forward: the overlay then
    /// takes the keyboard without the game's say.
    pub struct HotKey {
        thread: u32,
    }

    impl HotKey {
        pub fn start(key: &KeyBind, on_press: impl Fn() + Send + 'static) -> Option<HotKey> {
            let (scan, extended) = crate::keys::scan_of_code(key.code)?;
            let vk = unsafe {
                MapVirtualKeyW(
                    scan as u32 | if extended { 0xE000 } else { 0 },
                    MAPVK_VSC_TO_VK_EX,
                )
            };
            if vk == 0 {
                return None;
            }
            let mut mods = MOD_NOREPEAT;
            if key.ctrl {
                mods |= MOD_CONTROL;
            }
            if key.shift {
                mods |= MOD_SHIFT;
            }
            if key.alt {
                mods |= MOD_ALT;
            }
            let (tx, rx) = std::sync::mpsc::channel::<Option<u32>>();
            std::thread::Builder::new()
                .name("overlay-key".into())
                .spawn(move || unsafe {
                    // the key belongs to this thread's message queue
                    if RegisterHotKey(std::ptr::null_mut(), 1, mods, vk) == 0 {
                        let _ = tx.send(None);
                        return;
                    }
                    let _ = tx.send(Some(GetCurrentThreadId()));
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        if msg.message == WM_HOTKEY {
                            // this thread got the key: it may let the
                            // overlay come forward over the game
                            AllowSetForegroundWindow(ASFW_ANY);
                            on_press();
                        }
                    }
                    UnregisterHotKey(std::ptr::null_mut(), 1);
                })
                .ok()?;
            let thread = rx.recv().ok().flatten()?;
            Some(HotKey { thread })
        }
    }

    impl Drop for HotKey {
        fn drop(&mut self) {
            unsafe {
                PostThreadMessageW(self.thread, WM_QUIT, 0, 0);
            }
        }
    }
}

/// The page's overlay calls: `update` (the call, or null), `notify` (a new
/// message), `chat` (the conversation in the overlay's chat, or null),
/// `open` (open or close it), `state`, `preview` (a short look, as from the
/// tray)
#[tauri::command]
pub async fn overlay(app: AppHandle, op: String, args: Option<Value>) -> Result<Value, String> {
    let o = app.state::<Arc<Overlay>>().inner().clone();
    let args = args.unwrap_or(Value::Null);
    match op.as_str() {
        "update" => {
            let call = match args {
                Value::Null => None,
                v => Some(serde_json::from_value::<Call>(v).map_err(|e| e.to_string())?),
            };
            o.set_call(call);
            Ok(Value::Null)
        }
        "notify" => {
            o.notify(serde_json::from_value::<Toast>(args).map_err(|e| e.to_string())?);
            Ok(Value::Null)
        }
        "chat" => {
            let chat = match args {
                Value::Null => None,
                v => Some(serde_json::from_value::<Chat>(v).map_err(|e| e.to_string())?),
            };
            o.set_chat(chat);
            Ok(Value::Null)
        }
        "open" => {
            o.set_open(args.as_bool().unwrap_or(false));
            Ok(Value::Null)
        }
        "state" => Ok(o.state()),
        "frames" => {
            if let Value::Object(m) = args {
                o.frames(m);
            }
            Ok(Value::Null)
        }
        "preview" => {
            o.preview();
            Ok(Value::Null)
        }
        _ => Err(format!("unknown overlay call: {op}")),
    }
}

/// What the person does in the overlay (the overlay's own page only)
#[tauri::command]
pub async fn overlay_action(app: AppHandle, action: Value) -> Result<(), String> {
    let action = Action::parse(&action).ok_or("unknown overlay action")?;
    app.state::<Arc<Overlay>>().inner().act(action);
    Ok(())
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

    fn on() -> Settings {
        Settings {
            on: true,
            always: false,
            speaking_only: false,
            corner: 0,
            key: KeyBind::parse("Shift+Backquote").unwrap(),
            notifications: true,
            quiet_beside: true,
            big_avatars: false,
            names: 0,
            widgets: Widgets::default(),
        }
    }

    #[test]
    fn alone_or_off_shows_nothing() {
        let alone = Call {
            channel: "c".into(),
            people: vec![person("me", true, true)],
            ..Default::default()
        };
        assert_eq!(shown_people(Some(&alone), &on(), false), None);
        assert_eq!(shown_people(None, &on(), false), None);
        let two = Call {
            channel: "c".into(),
            people: vec![person("me", true, false), person("a", false, false)],
            ..Default::default()
        };
        let off = Settings { on: false, ..on() };
        assert_eq!(shown_people(Some(&two), &off, false), None);
        assert_eq!(
            shown_people(Some(&two), &on(), false).map(|l| l.len()),
            Some(2)
        );
    }

    #[test]
    fn open_lists_everyone_even_alone() {
        let only = Settings {
            speaking_only: true,
            ..on()
        };
        let alone = Call {
            channel: "c".into(),
            people: vec![person("me", true, false)],
            ..Default::default()
        };
        assert_eq!(shown_people(Some(&alone), &only, true).unwrap().len(), 1);
    }

    #[test]
    fn speaking_only_keeps_the_window_between_words() {
        let only = Settings {
            speaking_only: true,
            ..on()
        };
        let call = Call {
            channel: "c".into(),
            people: vec![person("me", true, false), person("a", false, true)],
            ..Default::default()
        };
        assert_eq!(shown_people(Some(&call), &only, false).unwrap().len(), 1);
        let quiet = Call {
            channel: "c".into(),
            people: vec![person("me", true, false), person("a", false, false)],
            ..Default::default()
        };
        assert_eq!(shown_people(Some(&quiet), &only, false), Some(vec![]));
    }

    #[test]
    fn what_the_page_sends_is_cleaned() {
        let mut people: Vec<Person> = (0..40)
            .map(|i| person(&i.to_string(), false, false))
            .collect();
        people[0].name = format!("a\u{0}b{}", "x".repeat(100));
        people[0].avatar = "javascript:alert(1)".into();
        people[0].volume = f64::NAN;
        people[1].avatar = "https://cdn.zrzur.com/avatars/x".into();
        people[1].volume = 9.0;
        let c = Call {
            channel: "voice".into(),
            people,
            ..Default::default()
        }
        .cleaned();
        assert_eq!(c.people.len(), MAX_PEOPLE);
        assert_eq!(c.people[0].name.chars().count(), 48);
        assert!(!c.people[0].name.contains('\u{0}'));
        assert_eq!(c.people[0].avatar, "");
        assert_eq!(c.people[0].volume, 1.0);
        assert_eq!(c.people[1].avatar, "https://cdn.zrzur.com/avatars/x");
        // the local test server's pictures: debug builds only
        let mut local = "http://127.0.0.1:5267/avatars/a.svg".to_string();
        picture(&mut local);
        assert_eq!(local.is_empty(), !cfg!(debug_assertions));
        let mut other = "http://example.com/a.png".to_string();
        picture(&mut other);
        assert!(other.is_empty());
        assert_eq!(c.people[1].volume, 3.0);
    }

    #[test]
    fn the_chat_keeps_the_last_messages_and_their_lines() {
        let chat = Chat {
            channel: "c".into(),
            title: "t".into(),
            messages: (0..60)
                .map(|i| ChatMessage {
                    id: i.to_string(),
                    text: "one\ntwo\u{7}".into(),
                    avatar: "http://x".into(),
                    ..Default::default()
                })
                .collect(),
            can_send: true,
        }
        .cleaned();
        assert_eq!(chat.messages.len(), MAX_MESSAGES);
        assert_eq!(chat.messages[0].id, "20");
        assert_eq!(chat.messages[0].text, "one\ntwo");
        assert_eq!(chat.messages[0].avatar, "");
    }

    #[test]
    fn keys_are_read_and_named() {
        let k = KeyBind::parse("Shift+Backquote").unwrap();
        assert!(k.shift && !k.ctrl && !k.alt);
        assert_eq!(k.label(), "Shift+`");
        assert_eq!(
            KeyBind::parse("Ctrl+Shift+KeyO").unwrap().label(),
            "Ctrl+Shift+O"
        );
        assert_eq!(KeyBind::parse("Win+KeyO"), None);
        assert_eq!(KeyBind::parse("Shift+ShiftLeft"), None);
        assert_eq!(KeyBind::parse("Shift+Nope"), None);
        assert_eq!(KeyBind::parse(""), None);
    }

    #[test]
    fn actions_are_checked() {
        assert_eq!(
            Action::parse(&json!({"type": "close"})),
            Some(Action::Close)
        );
        assert_eq!(
            Action::parse(&json!({"type": "moved", "what": "voice", "x": 2, "y": 0.5})),
            Some(Action::Widget {
                what: "voice",
                change: json!({"x": 1.0, "y": 0.5}).as_object().unwrap().clone(),
            })
        );
        assert_eq!(
            Action::parse(&json!({"type": "widget", "what": "video", "pinned": true,
                "opacity": 0.01, "size": 5})),
            Some(Action::Widget {
                what: "video",
                change: json!({"pinned": true, "opacity": 0.2, "size": 1.0})
                    .as_object()
                    .unwrap()
                    .clone(),
            })
        );
        assert_eq!(
            Action::parse(&json!({"type": "widget", "what": "video"})),
            None
        );
        // only the overlay's own settings, each of its kind
        assert!(
            Action::parse(&json!({"type": "setting", "key": "overlayNames", "value": 1})).is_some()
        );
        assert_eq!(
            Action::parse(&json!({"type": "setting", "key": "overlay", "value": false})),
            None
        );
        assert_eq!(
            Action::parse(&json!({"type": "setting", "key": "overlayBigAvatars", "value": 1})),
            None
        );
        assert_eq!(
            Action::parse(&json!({"type": "moved", "what": "x", "x": 0, "y": 0})),
            None
        );
        assert_eq!(
            Action::parse(&json!({"type": "volume", "id": "a", "value": 7})),
            Some(Action::ToPage(
                json!({"type": "volume", "id": "a", "value": 3.0})
            ))
        );
        // nothing empty goes out, and no unknown action
        assert_eq!(
            Action::parse(&json!({"type": "send", "channel": "c", "text": "  "})),
            None
        );
        assert_eq!(Action::parse(&json!({"type": "eval", "code": "x"})), None);
        assert_eq!(
            Action::parse(&json!({"type": "send", "channel": "c", "text": "hi\nthere"})),
            Some(Action::ToPage(
                json!({"type": "send", "channel": "c", "text": "hi\nthere"})
            ))
        );
    }

    #[cfg(windows)]
    #[test]
    fn quiet_only_beside_the_game() {
        let a = Area {
            x: 0,
            y: 0,
            w: 1920,
            h: 1080,
        };
        let b = Area {
            x: 1920,
            y: 0,
            w: 1080,
            h: 1920,
        };
        // Zrzur on the tall screen, the game on the main one
        assert!(beside(Some(b), Some(a)));
        // Zrzur behind the game on the same screen: the overlay shows it
        assert!(!beside(Some(a), Some(a)));
        // Zrzur hidden or minimised, or the game's screen unknown
        assert!(!beside(None, Some(a)));
        assert!(!beside(Some(b), None));
    }

    #[test]
    fn settings_from_the_file_are_bounded() {
        let mut c = crate::config::Config::default();
        // off until the person turns it on, then only who speaks
        assert!(!Settings::of(&c).on);
        assert!(Settings::of(&c).speaking_only);
        assert_eq!(Settings::of(&c).key.label(), "Shift+`");
        c.overlay_corner = 9.0;
        assert_eq!(Settings::of(&c).corner, 3);
        c.overlay_corner = -2.0;
        assert_eq!(Settings::of(&c).corner, 0);
        // a key nobody can press gives the default one
        c.overlay_key = "Hyper+Q".into();
        assert_eq!(Settings::of(&c).key.label(), "Shift+`");
        // voice and notifications pinned at first; odd entries are defaults
        let w = &Settings::of(&c).widgets;
        assert!(w.get("voice").pinned && w.get("notifications").pinned);
        assert!(!w.get("video").pinned && !w.get("chat").pinned);
        c.overlay_widgets = json!({"video": {"pinned": "yes", "opacity": 9, "x": 0.3}})
            .as_object()
            .unwrap()
            .clone();
        let v = Settings::of(&c).widgets.get("video").clone();
        assert_eq!((v.pinned, v.opacity, v.x, v.y), (false, 1.0, 0.3, -1.0));
    }

    #[test]
    fn stills_are_small_jpeg_data_only() {
        assert!(still_ok("data:image/jpeg;base64,/9j/4AAQSkZJRg=="));
        assert!(!still_ok("data:image/png;base64,iVBOR"));
        assert!(!still_ok("data:image/jpeg;base64,\"><script>"));
        assert!(!still_ok("https://example.com/a.jpg"));
        let big = format!("data:image/jpeg;base64,{}", "A".repeat(MAX_FRAME));
        assert!(!still_ok(&big));
    }

    #[test]
    fn a_call_from_the_page_is_cleaned_of_odd_tiles() {
        let call = Call {
            tiles: vec![
                Tile {
                    id: "a".into(),
                    kind: "camera".into(),
                    ..Default::default()
                },
                Tile {
                    id: "b".into(),
                    kind: "evil".into(),
                    ..Default::default()
                },
            ],
            playing: Some(Playing {
                name: "".into(),
                since: f64::NAN,
                picture: "javascript:x".into(),
            }),
            ..Default::default()
        }
        .cleaned();
        assert_eq!(call.tiles.len(), 1);
        assert!(call.playing.is_none());
    }
}
