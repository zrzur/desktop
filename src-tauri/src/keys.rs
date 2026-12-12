//! Keys that work in games: push to talk, push to mute, mute, deafen. The
//! same contract as the Electron app (`window.native.globalKeys`, desktop:
//! src/native/globalKeys): the page sends its binds while it is in a call
//! (or testing keys in voice settings), hears only its own binds going down
//! and up, and the listener runs exactly that long.
//!
//! The listener only listens: every key still reaches the game. No key is
//! stored, counted or sent anywhere; only the page's own binds leave this
//! file, as "this action went down / up".
//!
//! - Windows: low-level keyboard and mouse hooks, by physical key (scan code)
//! - macOS: a listen-only event tap (needs Input Monitoring in System Settings)
//! - Linux (X11, and games through XWayland): the keyboard's state, read 60
//!   times a second while listening

use std::collections::HashSet;
use std::sync::mpsc::{channel, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde::Serialize;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Action {
    Talk,
    Mute,
    ToggleMute,
    ToggleDeafen,
}

impl Action {
    const ALL: [Action; 4] = [
        Action::Talk,
        Action::Mute,
        Action::ToggleMute,
        Action::ToggleDeafen,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Action::Talk => "talk",
            Action::Mute => "mute",
            Action::ToggleMute => "toggleMute",
            Action::ToggleDeafen => "toggleDeafen",
        }
    }

    /// Held actions follow the key down and up; the others fire once per press
    fn held(self) -> bool {
        matches!(self, Action::Talk | Action::Mute)
    }
}

/// A key (`KeyboardEvent.code`) or a mouse button ("Mouse3" middle,
/// "Mouse4"/"Mouse5" the side buttons), with the modifiers it needs
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Bind {
    pub code: &'static str,
    pub ctrl: bool,
    pub shift: bool,
    pub alt: bool,
    pub meta: bool,
}

/// Every key that can be a bind: `KeyboardEvent.code`, scan code set 1
/// (what Windows reports) and whether it has the E0 prefix
const KEYS: &[(&str, u16, bool)] = &[
    ("Space", 0x39, false),
    ("CapsLock", 0x3A, false),
    ("PageUp", 0x49, true),
    ("PageDown", 0x51, true),
    ("End", 0x4F, true),
    ("Home", 0x47, true),
    ("ArrowLeft", 0x4B, true),
    ("ArrowUp", 0x48, true),
    ("ArrowRight", 0x4D, true),
    ("ArrowDown", 0x50, true),
    ("Insert", 0x52, true),
    ("Delete", 0x53, true),
    ("Digit1", 0x02, false),
    ("Digit2", 0x03, false),
    ("Digit3", 0x04, false),
    ("Digit4", 0x05, false),
    ("Digit5", 0x06, false),
    ("Digit6", 0x07, false),
    ("Digit7", 0x08, false),
    ("Digit8", 0x09, false),
    ("Digit9", 0x0A, false),
    ("Digit0", 0x0B, false),
    ("KeyQ", 0x10, false),
    ("KeyW", 0x11, false),
    ("KeyE", 0x12, false),
    ("KeyR", 0x13, false),
    ("KeyT", 0x14, false),
    ("KeyY", 0x15, false),
    ("KeyU", 0x16, false),
    ("KeyI", 0x17, false),
    ("KeyO", 0x18, false),
    ("KeyP", 0x19, false),
    ("KeyA", 0x1E, false),
    ("KeyS", 0x1F, false),
    ("KeyD", 0x20, false),
    ("KeyF", 0x21, false),
    ("KeyG", 0x22, false),
    ("KeyH", 0x23, false),
    ("KeyJ", 0x24, false),
    ("KeyK", 0x25, false),
    ("KeyL", 0x26, false),
    ("KeyZ", 0x2C, false),
    ("KeyX", 0x2D, false),
    ("KeyC", 0x2E, false),
    ("KeyV", 0x2F, false),
    ("KeyB", 0x30, false),
    ("KeyN", 0x31, false),
    ("KeyM", 0x32, false),
    ("Numpad0", 0x52, false),
    ("Numpad1", 0x4F, false),
    ("Numpad2", 0x50, false),
    ("Numpad3", 0x51, false),
    ("Numpad4", 0x4B, false),
    ("Numpad5", 0x4C, false),
    ("Numpad6", 0x4D, false),
    ("Numpad7", 0x47, false),
    ("Numpad8", 0x48, false),
    ("Numpad9", 0x49, false),
    ("NumpadMultiply", 0x37, false),
    ("NumpadAdd", 0x4E, false),
    ("NumpadSubtract", 0x4A, false),
    ("NumpadDecimal", 0x53, false),
    ("NumpadDivide", 0x35, true),
    ("F1", 0x3B, false),
    ("F2", 0x3C, false),
    ("F3", 0x3D, false),
    ("F4", 0x3E, false),
    ("F5", 0x3F, false),
    ("F6", 0x40, false),
    ("F7", 0x41, false),
    ("F8", 0x42, false),
    ("F9", 0x43, false),
    ("F10", 0x44, false),
    ("F11", 0x57, false),
    ("F12", 0x58, false),
    ("F13", 0x64, false),
    ("F14", 0x65, false),
    ("F15", 0x66, false),
    ("F16", 0x67, false),
    ("F17", 0x68, false),
    ("F18", 0x69, false),
    ("F19", 0x6A, false),
    ("F20", 0x6B, false),
    ("F21", 0x6C, false),
    ("F22", 0x6D, false),
    ("F23", 0x6E, false),
    ("F24", 0x76, false),
    ("Semicolon", 0x27, false),
    ("Equal", 0x0D, false),
    ("Comma", 0x33, false),
    ("Minus", 0x0C, false),
    ("Period", 0x34, false),
    ("Slash", 0x35, false),
    ("Backquote", 0x29, false),
    ("BracketLeft", 0x1A, false),
    ("Backslash", 0x2B, false),
    ("BracketRight", 0x1B, false),
    ("Quote", 0x28, false),
    ("ScrollLock", 0x46, false),
    ("ControlLeft", 0x1D, false),
    ("ControlRight", 0x1D, true),
    ("AltLeft", 0x38, false),
    ("AltRight", 0x38, true),
    ("ShiftLeft", 0x2A, false),
    ("ShiftRight", 0x36, false),
    ("MetaLeft", 0x5B, true),
    ("MetaRight", 0x5C, true),
];

/// Middle and the two side buttons; left and right belong to the game
const MOUSE: &[&str] = &["Mouse3", "Mouse4", "Mouse5"];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Modifier {
    Ctrl,
    Shift,
    Alt,
    Meta,
}

/// The modifier a modifier key is itself (it never has to be "also held")
fn own_modifier(code: &str) -> Option<Modifier> {
    match code {
        "ControlLeft" | "ControlRight" => Some(Modifier::Ctrl),
        "ShiftLeft" | "ShiftRight" => Some(Modifier::Shift),
        "AltLeft" | "AltRight" => Some(Modifier::Alt),
        "MetaLeft" | "MetaRight" => Some(Modifier::Meta),
        _ => None,
    }
}

pub(crate) fn known_code(code: &str) -> Option<&'static str> {
    KEYS.iter()
        .map(|k| k.0)
        .chain(MOUSE.iter().copied())
        .find(|k| *k == code)
}

/// The binds the page sent, checked: unknown actions and keys are dropped,
/// nothing but the five known fields is kept
pub fn clean_binds(input: &serde_json::Value) -> Vec<(Action, Bind)> {
    let mut out = Vec::new();
    let Some(map) = input.as_object() else {
        return out;
    };
    for action in Action::ALL {
        let Some(b) = map.get(action.name()).and_then(|b| b.as_object()) else {
            continue;
        };
        let Some(code) = b.get("code").and_then(|c| c.as_str()).and_then(known_code) else {
            continue;
        };
        let flag = |k: &str| b.get(k).and_then(|v| v.as_bool()) == Some(true);
        let own = own_modifier(code);
        out.push((
            action,
            Bind {
                code,
                ctrl: flag("ctrl") && own != Some(Modifier::Ctrl),
                shift: flag("shift") && own != Some(Modifier::Shift),
                alt: flag("alt") && own != Some(Modifier::Alt),
                meta: flag("meta") && own != Some(Modifier::Meta),
            },
        ));
    }
    out
}

/// What the listener saw: a physical key or a mouse button going down or up
#[derive(Clone, Copy, Debug)]
pub struct Input {
    pub code: &'static str,
    pub down: bool,
}

/// Turns raw key events into "this action went down / up". Repeats of a
/// held key are ignored; a toggle fires once per press.
pub struct Matcher {
    binds: Vec<(Action, Bind)>,
    down: HashSet<Action>,
    /// Modifier keys held right now
    mods: HashSet<&'static str>,
}

impl Matcher {
    pub fn new(binds: Vec<(Action, Bind)>) -> Self {
        Self {
            binds,
            down: HashSet::new(),
            mods: HashSet::new(),
        }
    }

    pub fn uses_mouse(&self) -> bool {
        self.binds.iter().any(|(_, b)| MOUSE.contains(&b.code))
    }

    fn held(&self, m: Modifier) -> bool {
        self.mods.iter().any(|c| own_modifier(c) == Some(m))
    }

    fn fits(&self, action: Action, bind: &Bind) -> bool {
        let own = own_modifier(bind.code);
        for (m, needed) in [
            (Modifier::Ctrl, bind.ctrl),
            (Modifier::Shift, bind.shift),
            (Modifier::Alt, bind.alt),
            (Modifier::Meta, bind.meta),
        ] {
            if Some(m) == own {
                continue;
            }
            let held = self.held(m);
            if needed && !held {
                return false;
            }
            // A held key works with anything else held too (Shift to run
            // while talking). A press that switches something must be
            // exactly the bind, so Ctrl+F9 never fires a bind on F9.
            if !needed && held && !action.held() {
                return false;
            }
        }
        true
    }

    pub fn handle(&mut self, input: Input, emit: &mut dyn FnMut(Action, bool)) {
        if own_modifier(input.code).is_some() {
            if input.down {
                self.mods.insert(input.code);
            } else {
                self.mods.remove(input.code);
            }
        }
        for i in 0..self.binds.len() {
            let (action, ref bind) = self.binds[i];
            if bind.code != input.code {
                continue;
            }
            if input.down {
                if self.down.contains(&action) || !self.fits(action, &self.binds[i].1) {
                    continue;
                }
                self.down.insert(action);
                emit(action, true);
            } else if self.down.remove(&action) {
                emit(action, false);
            }
        }
    }

    /// Everything held goes up (the listener stops, a key-up was missed)
    pub fn release_all(&mut self, emit: &mut dyn FnMut(Action, bool)) {
        self.mods.clear();
        for action in Action::ALL {
            if self.down.remove(&action) {
                emit(action, false);
            }
        }
    }

    /// Codes that are held right now (to check for missed key-ups)
    pub fn held_codes(&self) -> Vec<&'static str> {
        let mut codes: Vec<&'static str> = self
            .binds
            .iter()
            .filter(|(a, _)| self.down.contains(a))
            .map(|(_, b)| b.code)
            .collect();
        codes.extend(self.mods.iter().copied());
        codes
    }
}

// --- status, as the page reads it ---

#[derive(Clone, Debug, Serialize)]
pub struct Status {
    /// "ready" (starts with the next call), "on", "permission" (macOS:
    /// not allowed yet), "error" (could not start here)
    pub state: &'static str,
    pub platform: &'static str,
    /// Linux on Wayland: only games that run through XWayland are heard
    pub wayland: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub detail: Option<String>,
}

pub fn platform_name() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

fn wayland() -> bool {
    cfg!(target_os = "linux")
        && (std::env::var("XDG_SESSION_TYPE")
            .map(|v| v == "wayland")
            .unwrap_or(false)
            || std::env::var_os("WAYLAND_DISPLAY").is_some())
}

/// Messages to the listener thread
enum Msg {
    Binds(Vec<(Action, Bind)>),
    Input(Input),
    /// Everything held goes up (the screen locked, the computer sleeps)
    Release,
    Stop,
}

/// The running listener: its own thread, gone when stopped
pub struct Keys {
    tx: Mutex<Option<Sender<Msg>>>,
    failure: Arc<Mutex<Option<String>>>,
    emit: Arc<dyn Fn(Event) + Send + Sync>,
}

/// What the app passes on to the page
pub enum Event {
    Action(Action, bool),
    Status(Status),
}

impl Keys {
    pub fn new(emit: impl Fn(Event) + Send + Sync + 'static) -> Self {
        Self {
            tx: Mutex::new(None),
            failure: Arc::new(Mutex::new(None)),
            emit: Arc::new(emit),
        }
    }

    pub fn status(&self) -> Status {
        let base = |state, detail| Status {
            state,
            platform: platform_name(),
            wayland: wayland(),
            detail,
        };
        if !trusted() {
            return base("permission", None);
        }
        if let Some(f) = self.failure.lock().unwrap().clone() {
            return base("error", Some(f));
        }
        base(
            if self.tx.lock().unwrap().is_some() {
                "on"
            } else {
                "ready"
            },
            None,
        )
    }

    /// Listen for these binds; none stops the listener
    pub fn set(&self, input: &serde_json::Value) -> Status {
        let binds = clean_binds(input);
        if binds.is_empty() || !trusted() {
            self.stop();
            return self.status();
        }
        *self.failure.lock().unwrap() = None;
        let mut tx = self.tx.lock().unwrap();
        if let Some(sender) = tx.as_ref() {
            if sender.send(Msg::Binds(binds.clone())).is_ok() {
                drop(tx);
                return self.status();
            }
        }
        let (sender, receiver) = channel();
        let _ = sender.send(Msg::Binds(binds));
        let emit = self.emit.clone();
        let failure = self.failure.clone();
        let running = std::thread::Builder::new()
            .name("zrzur-keys".into())
            .spawn(move || {
                if let Err(e) = listen(receiver, &*emit) {
                    *failure.lock().unwrap() = Some(e);
                    emit(Event::Status(Status {
                        state: "error",
                        platform: platform_name(),
                        wayland: wayland(),
                        detail: failure.lock().unwrap().clone(),
                    }));
                }
            });
        match running {
            Ok(_) => *tx = Some(sender),
            Err(e) => *self.failure.lock().unwrap() = Some(e.to_string()),
        }
        drop(tx);
        self.status()
    }

    /// A key the page saw itself (Windows: the hook misses the app's own window)
    pub fn feed(&self, code: &str, down: bool) {
        let Some(code) = known_code(code) else { return };
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(Msg::Input(Input { code, down }));
        }
    }

    /// A key let go of behind the lock screen is never seen: let go of all
    pub fn release(&self) {
        if let Some(tx) = self.tx.lock().unwrap().as_ref() {
            let _ = tx.send(Msg::Release);
        }
    }

    /// Give the binds back (the call ended, the test closed, the page left)
    pub fn stop(&self) {
        if let Some(tx) = self.tx.lock().unwrap().take() {
            let _ = tx.send(Msg::Stop);
        }
    }

    /// macOS: ask the system (System Settings opens its own question)
    pub fn ask_permission(&self) -> Status {
        request_trust();
        self.status()
    }
}

impl Drop for Keys {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Runs the platform's listener until Stop (or the sender is gone). Raw
/// inputs arrive on `raw`; they are matched here, off the hook's own thread.
fn listen(rx: Receiver<Msg>, emit: &(dyn Fn(Event) + Send + Sync)) -> Result<(), String> {
    let Ok(Msg::Binds(first)) = rx.recv() else {
        return Ok(());
    };
    let mut matcher = Matcher::new(first);
    let (raw_tx, raw_rx) = channel::<Input>();
    let mut hook = platform::Hook::start(raw_tx, matcher.uses_mouse())?;
    let mut send = |a: Action, d: bool| emit(Event::Action(a, d));
    loop {
        match rx.try_recv() {
            Ok(Msg::Binds(b)) => {
                matcher.release_all(&mut send);
                let mouse = b.iter().any(|(_, b)| MOUSE.contains(&b.code));
                matcher = Matcher::new(b);
                if mouse != hook.mouse() {
                    hook.stop();
                    hook = platform::Hook::start(raw_rx_sender(&hook), mouse)?;
                }
            }
            Ok(Msg::Input(input)) => {
                matcher.handle(input, &mut send);
                continue;
            }
            Ok(Msg::Release) => matcher.release_all(&mut send),
            Ok(Msg::Stop) | Err(std::sync::mpsc::TryRecvError::Disconnected) => break,
            Err(std::sync::mpsc::TryRecvError::Empty) => {}
        }
        match raw_rx.recv_timeout(Duration::from_millis(100)) {
            Ok(input) => matcher.handle(input, &mut send),
            Err(RecvTimeoutError::Timeout) => {
                // a key let go of where the hook did not see it (lock
                // screen, an elevated window, a game that ate it)
                for code in matcher.held_codes() {
                    if !platform::is_down(code) {
                        matcher.handle(Input { code, down: false }, &mut send);
                    }
                }
            }
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    matcher.release_all(&mut send);
    hook.stop();
    Ok(())
}

fn raw_rx_sender(hook: &platform::Hook) -> Sender<Input> {
    hook.sender()
}

fn trusted() -> bool {
    platform::trusted()
}

fn request_trust() {
    platform::request_trust()
}

#[cfg(any(windows, test))]
fn code_of_scan(scan: u16, extended: bool) -> Option<&'static str> {
    KEYS.iter()
        .find(|k| k.1 == scan && k.2 == extended)
        .map(|k| k.0)
}

#[allow(dead_code)]
pub(crate) fn scan_of_code(code: &str) -> Option<(u16, bool)> {
    KEYS.iter().find(|k| k.0 == code).map(|k| (k.1, k.2))
}

// --- Windows: low-level hooks ---

#[cfg(windows)]
mod platform {
    use super::*;
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetAsyncKeyState, MapVirtualKeyW, MAPVK_VSC_TO_VK_EX,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    static SINK: OnceLock<Mutex<Option<Sender<Input>>>> = OnceLock::new();

    fn sink() -> &'static Mutex<Option<Sender<Input>>> {
        SINK.get_or_init(|| Mutex::new(None))
    }

    fn send(input: Input) {
        if let Some(tx) = sink().lock().unwrap().as_ref() {
            let _ = tx.send(input);
        }
    }

    unsafe extern "system" fn keyboard(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let k = &*(lparam as *const KBDLLHOOKSTRUCT);
            let down = matches!(wparam as u32, WM_KEYDOWN | WM_SYSKEYDOWN);
            let extended = k.flags & LLKHF_EXTENDED != 0;
            // Right Shift comes marked extended on some keyboards
            let scan = k.scanCode as u16;
            let found = code_of_scan(scan, extended)
                .or_else(|| code_of_scan(scan, !extended).filter(|c| *c == "ShiftRight"));
            if let Some(found) = found {
                send(Input { code: found, down });
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    unsafe extern "system" fn mouse(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code == HC_ACTION as i32 {
            let m = &*(lparam as *const MSLLHOOKSTRUCT);
            let msg = wparam as u32;
            let x = (m.mouseData >> 16) & 0xFFFF;
            let which = match msg {
                WM_MBUTTONDOWN | WM_MBUTTONUP => Some("Mouse3"),
                WM_XBUTTONDOWN | WM_XBUTTONUP if x == 1 => Some("Mouse4"),
                WM_XBUTTONDOWN | WM_XBUTTONUP if x == 2 => Some("Mouse5"),
                _ => None,
            };
            if let Some(code) = which {
                let down = matches!(msg, WM_MBUTTONDOWN | WM_XBUTTONDOWN);
                send(Input { code, down });
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    pub struct Hook {
        thread: u32,
        join: Option<std::thread::JoinHandle<()>>,
        mouse: bool,
        tx: Sender<Input>,
    }

    impl Hook {
        pub fn start(tx: Sender<Input>, mouse: bool) -> Result<Self, String> {
            *sink().lock().unwrap() = Some(tx.clone());
            let (ready_tx, ready_rx) = channel::<Result<u32, String>>();
            let join = std::thread::Builder::new()
                .name("zrzur-keys-hook".into())
                .spawn(move || unsafe {
                    let module = GetModuleHandleW(std::ptr::null());
                    let kb = SetWindowsHookExW(WH_KEYBOARD_LL, Some(keyboard), module, 0);
                    if kb.is_null() {
                        let _ = ready_tx.send(Err("the keyboard hook could not start".into()));
                        return;
                    }
                    let ms = if mouse {
                        SetWindowsHookExW(WH_MOUSE_LL, Some(self::mouse), module, 0)
                    } else {
                        std::ptr::null_mut()
                    };
                    let _ = ready_tx.send(Ok(GetCurrentThreadId()));
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                    UnhookWindowsHookEx(kb);
                    if !ms.is_null() {
                        UnhookWindowsHookEx(ms);
                    }
                })
                .map_err(|e| e.to_string())?;
            let thread = ready_rx.recv().map_err(|e| e.to_string())??;
            Ok(Self {
                thread,
                join: Some(join),
                mouse,
                tx,
            })
        }

        pub fn mouse(&self) -> bool {
            self.mouse
        }

        pub fn sender(&self) -> Sender<Input> {
            self.tx.clone()
        }

        pub fn stop(&mut self) {
            unsafe {
                PostThreadMessageW(self.thread, WM_QUIT, 0, 0);
            }
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
            *sink().lock().unwrap() = None;
        }
    }

    /// Whether a key or button is down right now, for missed key-ups
    pub fn is_down(code: &str) -> bool {
        let vk = match code {
            "Mouse3" => 0x04,
            "Mouse4" => 0x05,
            "Mouse5" => 0x06,
            _ => match scan_of_code(code) {
                Some((scan, ext)) => unsafe {
                    MapVirtualKeyW(
                        scan as u32 | if ext { 0xE000 } else { 0 },
                        MAPVK_VSC_TO_VK_EX,
                    ) as i32
                },
                None => return false,
            },
        };
        // unknown: assume still held rather than cut someone off
        vk == 0 || unsafe { GetAsyncKeyState(vk) as u16 & 0x8000 != 0 }
    }

    pub fn trusted() -> bool {
        true
    }

    pub fn request_trust() {}
}

// --- macOS: a listen-only event tap ---

#[cfg(target_os = "macos")]
mod platform {
    use super::*;
    use core_foundation::runloop::CFRunLoop;
    use core_graphics::event::{
        CGEventFlags, CGEventTap, CGEventTapLocation, CGEventTapOptions, CGEventTapPlacement,
        CGEventType, CallbackResult, EventField,
    };

    #[link(name = "CoreGraphics", kind = "framework")]
    extern "C" {
        fn CGPreflightListenEventAccess() -> bool;
        fn CGRequestListenEventAccess() -> bool;
    }

    /// macOS virtual key codes (kVK_*) by `KeyboardEvent.code`
    const MAC: &[(&str, i64)] = &[
        ("KeyA", 0x00),
        ("KeyS", 0x01),
        ("KeyD", 0x02),
        ("KeyF", 0x03),
        ("KeyH", 0x04),
        ("KeyG", 0x05),
        ("KeyZ", 0x06),
        ("KeyX", 0x07),
        ("KeyC", 0x08),
        ("KeyV", 0x09),
        ("KeyB", 0x0B),
        ("KeyQ", 0x0C),
        ("KeyW", 0x0D),
        ("KeyE", 0x0E),
        ("KeyR", 0x0F),
        ("KeyY", 0x10),
        ("KeyT", 0x11),
        ("Digit1", 0x12),
        ("Digit2", 0x13),
        ("Digit3", 0x14),
        ("Digit4", 0x15),
        ("Digit6", 0x16),
        ("Digit5", 0x17),
        ("Equal", 0x18),
        ("Digit9", 0x19),
        ("Digit7", 0x1A),
        ("Minus", 0x1B),
        ("Digit8", 0x1C),
        ("Digit0", 0x1D),
        ("BracketRight", 0x1E),
        ("KeyO", 0x1F),
        ("KeyU", 0x20),
        ("BracketLeft", 0x21),
        ("KeyI", 0x22),
        ("KeyP", 0x23),
        ("KeyL", 0x25),
        ("KeyJ", 0x26),
        ("Quote", 0x27),
        ("KeyK", 0x28),
        ("Semicolon", 0x29),
        ("Backslash", 0x2A),
        ("Comma", 0x2B),
        ("Slash", 0x2C),
        ("KeyN", 0x2D),
        ("KeyM", 0x2E),
        ("Period", 0x2F),
        ("Space", 0x31),
        ("Backquote", 0x32),
        ("MetaRight", 0x36),
        ("MetaLeft", 0x37),
        ("ShiftLeft", 0x38),
        ("CapsLock", 0x39),
        ("AltLeft", 0x3A),
        ("ControlLeft", 0x3B),
        ("ShiftRight", 0x3C),
        ("AltRight", 0x3D),
        ("ControlRight", 0x3E),
        ("F17", 0x40),
        ("NumpadDecimal", 0x41),
        ("NumpadMultiply", 0x43),
        ("NumpadAdd", 0x45),
        ("NumpadDivide", 0x4B),
        ("NumpadSubtract", 0x4E),
        ("F18", 0x4F),
        ("F19", 0x50),
        ("Numpad0", 0x52),
        ("Numpad1", 0x53),
        ("Numpad2", 0x54),
        ("Numpad3", 0x55),
        ("Numpad4", 0x56),
        ("Numpad5", 0x57),
        ("Numpad6", 0x58),
        ("Numpad7", 0x59),
        ("F20", 0x5A),
        ("Numpad8", 0x5B),
        ("Numpad9", 0x5C),
        ("F5", 0x60),
        ("F6", 0x61),
        ("F7", 0x62),
        ("F3", 0x63),
        ("F8", 0x64),
        ("F9", 0x65),
        ("F11", 0x67),
        ("F13", 0x69),
        ("F16", 0x6A),
        ("F14", 0x6B),
        ("F10", 0x6D),
        ("F12", 0x6F),
        ("F15", 0x71),
        ("Insert", 0x72),
        ("Home", 0x73),
        ("PageUp", 0x74),
        ("Delete", 0x75),
        ("F4", 0x76),
        ("End", 0x77),
        ("F2", 0x78),
        ("PageDown", 0x79),
        ("F1", 0x7A),
        ("ArrowLeft", 0x7B),
        ("ArrowRight", 0x7C),
        ("ArrowDown", 0x7D),
        ("ArrowUp", 0x7E),
    ];

    fn code_of(keycode: i64) -> Option<&'static str> {
        MAC.iter()
            .find(|k| k.1 == keycode)
            .and_then(|k| known_code(k.0))
    }

    /// The flag a modifier key sets while held
    fn modifier_flag(code: &str) -> Option<CGEventFlags> {
        Some(match code {
            "ShiftLeft" | "ShiftRight" => CGEventFlags::CGEventFlagShift,
            "ControlLeft" | "ControlRight" => CGEventFlags::CGEventFlagControl,
            "AltLeft" | "AltRight" => CGEventFlags::CGEventFlagAlternate,
            "MetaLeft" | "MetaRight" => CGEventFlags::CGEventFlagCommand,
            "CapsLock" => CGEventFlags::CGEventFlagAlphaShift,
            _ => return None,
        })
    }

    struct RunLoop(CFRunLoop);
    // the run loop is only asked to stop from another thread, which
    // CFRunLoopStop allows
    unsafe impl Send for RunLoop {}

    pub struct Hook {
        run_loop: Arc<Mutex<Option<RunLoop>>>,
        join: Option<std::thread::JoinHandle<()>>,
        mouse: bool,
        tx: Sender<Input>,
    }

    impl Hook {
        pub fn start(tx: Sender<Input>, mouse: bool) -> Result<Self, String> {
            let run_loop: Arc<Mutex<Option<RunLoop>>> = Arc::new(Mutex::new(None));
            let (ready_tx, ready_rx) = channel::<Result<(), String>>();
            let rl = run_loop.clone();
            let sink = tx.clone();
            let join = std::thread::Builder::new()
                .name("zrzur-keys-tap".into())
                .spawn(move || {
                    let mut events = vec![
                        CGEventType::KeyDown,
                        CGEventType::KeyUp,
                        CGEventType::FlagsChanged,
                    ];
                    if mouse {
                        events.push(CGEventType::OtherMouseDown);
                        events.push(CGEventType::OtherMouseUp);
                    }
                    let result = CGEventTap::with_enabled(
                        CGEventTapLocation::HID,
                        CGEventTapPlacement::HeadInsertEventTap,
                        CGEventTapOptions::ListenOnly,
                        events,
                        |_proxy, kind, event| {
                            match kind {
                                CGEventType::KeyDown | CGEventType::KeyUp => {
                                    if event.get_integer_value_field(
                                        EventField::KEYBOARD_EVENT_AUTOREPEAT,
                                    ) == 0
                                    {
                                        let k = event.get_integer_value_field(
                                            EventField::KEYBOARD_EVENT_KEYCODE,
                                        );
                                        if let Some(code) = code_of(k) {
                                            let _ = sink.send(Input {
                                                code,
                                                down: matches!(kind, CGEventType::KeyDown),
                                            });
                                        }
                                    }
                                }
                                CGEventType::FlagsChanged => {
                                    let k = event.get_integer_value_field(
                                        EventField::KEYBOARD_EVENT_KEYCODE,
                                    );
                                    if let Some(code) = code_of(k) {
                                        if let Some(flag) = modifier_flag(code) {
                                            let down = event.get_flags().contains(flag);
                                            let _ = sink.send(Input { code, down });
                                        }
                                    }
                                }
                                CGEventType::OtherMouseDown | CGEventType::OtherMouseUp => {
                                    // 2 middle, 3 and 4 the side buttons
                                    let n = event.get_integer_value_field(
                                        EventField::MOUSE_EVENT_BUTTON_NUMBER,
                                    );
                                    let code = match n {
                                        2 => Some("Mouse3"),
                                        3 => Some("Mouse4"),
                                        4 => Some("Mouse5"),
                                        _ => None,
                                    };
                                    if let Some(code) = code {
                                        let _ = sink.send(Input {
                                            code,
                                            down: matches!(kind, CGEventType::OtherMouseDown),
                                        });
                                    }
                                }
                                _ => {}
                            }
                            CallbackResult::Keep
                        },
                        || {
                            *rl.lock().unwrap() = Some(RunLoop(CFRunLoop::get_current()));
                            let _ = ready_tx.send(Ok(()));
                            CFRunLoop::run_current();
                        },
                    );
                    if result.is_err() {
                        let _ = ready_tx.send(Err(
                            "macOS did not let Zrzur listen to keys (Input Monitoring)".into(),
                        ));
                    }
                })
                .map_err(|e| e.to_string())?;
            ready_rx.recv().map_err(|e| e.to_string())??;
            Ok(Self {
                run_loop,
                join: Some(join),
                mouse,
                tx,
            })
        }

        pub fn mouse(&self) -> bool {
            self.mouse
        }

        pub fn sender(&self) -> Sender<Input> {
            self.tx.clone()
        }

        pub fn stop(&mut self) {
            if let Some(rl) = self.run_loop.lock().unwrap().take() {
                rl.0.stop();
            }
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    /// The tap sees every key-up; nothing to check
    pub fn is_down(_code: &str) -> bool {
        true
    }

    pub fn trusted() -> bool {
        unsafe { CGPreflightListenEventAccess() }
    }

    pub fn request_trust() {
        unsafe {
            CGRequestListenEventAccess();
        }
    }
}

// --- Linux (X11): the keyboard's state, read while listening ---

#[cfg(target_os = "linux")]
mod platform {
    use super::*;
    use std::sync::atomic::{AtomicBool, Ordering};
    use x11_dl::xlib;

    /// evdev code of a key (X keycode − 8)
    fn evdev(scan: u16, ext: bool) -> Option<u16> {
        if !ext {
            return Some(match scan {
                0x64..=0x6E => 183 + (scan - 0x64),
                0x76 => 194,
                s => s,
            });
        }
        Some(match scan {
            0x1D => 97,  // ControlRight
            0x35 => 98,  // NumpadDivide
            0x38 => 100, // AltRight
            0x47 => 102, // Home
            0x48 => 103, // ArrowUp
            0x49 => 104, // PageUp
            0x4B => 105, // ArrowLeft
            0x4D => 106, // ArrowRight
            0x4F => 107, // End
            0x50 => 108, // ArrowDown
            0x51 => 109, // PageDown
            0x52 => 110, // Insert
            0x53 => 111, // Delete
            0x5B => 125, // MetaLeft
            0x5C => 126, // MetaRight
            _ => return None,
        })
    }

    fn x_keycode(code: &str) -> Option<u8> {
        let (scan, ext) = scan_of_code(code)?;
        evdev(scan, ext).map(|e| (e + 8) as u8)
    }

    pub struct Hook {
        stop: Arc<AtomicBool>,
        join: Option<std::thread::JoinHandle<()>>,
        mouse: bool,
        tx: Sender<Input>,
    }

    impl Hook {
        pub fn start(tx: Sender<Input>, mouse: bool) -> Result<Self, String> {
            let x = xlib::Xlib::open().map_err(|e| format!("X11 is not available: {e}"))?;
            let display = unsafe { (x.XOpenDisplay)(std::ptr::null()) };
            if display.is_null() {
                return Err(
                    "no X11 display (Wayland only): keys are heard only in X11 and XWayland".into(),
                );
            }
            struct Display(*mut xlib::Display);
            unsafe impl Send for Display {}
            let display = Display(display);
            let stop = Arc::new(AtomicBool::new(false));
            let stopping = stop.clone();
            let sink = tx.clone();
            // every key that can be a bind, with its X keycode
            let watched: Vec<(&'static str, u8)> = KEYS
                .iter()
                .filter_map(|k| x_keycode(k.0).map(|c| (k.0, c)))
                .collect();
            let join = std::thread::Builder::new()
                .name("zrzur-keys-x11".into())
                .spawn(move || {
                    let display = display;
                    let mut was = [0i8; 32];
                    let mut mouse_was = false;
                    while !stopping.load(Ordering::Relaxed) {
                        let mut now = [0i8; 32];
                        unsafe { (x.XQueryKeymap)(display.0, now.as_mut_ptr()) };
                        for (code, k) in &watched {
                            let bit =
                                |m: &[i8; 32]| m[(*k / 8) as usize] as u8 & (1 << (*k % 8)) != 0;
                            let (a, b) = (bit(&was), bit(&now));
                            if a != b {
                                let _ = sink.send(Input { code, down: b });
                            }
                        }
                        was = now;
                        if mouse {
                            // the middle button; X's pointer state has no side buttons
                            let mut mask = 0u32;
                            let (mut r, mut c) = (0, 0);
                            let (mut a, mut b, mut cx, mut cy) = (0, 0, 0, 0);
                            unsafe {
                                let root = (x.XDefaultRootWindow)(display.0);
                                (x.XQueryPointer)(
                                    display.0, root, &mut r, &mut c, &mut a, &mut b, &mut cx,
                                    &mut cy, &mut mask,
                                );
                            }
                            let down = mask & xlib::Button2Mask != 0;
                            if down != mouse_was {
                                mouse_was = down;
                                let _ = sink.send(Input {
                                    code: "Mouse3",
                                    down,
                                });
                            }
                        }
                        std::thread::sleep(Duration::from_millis(16));
                    }
                    unsafe { (x.XCloseDisplay)(display.0) };
                })
                .map_err(|e| e.to_string())?;
            Ok(Self {
                stop,
                join: Some(join),
                mouse,
                tx,
            })
        }

        pub fn mouse(&self) -> bool {
            self.mouse
        }

        pub fn sender(&self) -> Sender<Input> {
            self.tx.clone()
        }

        pub fn stop(&mut self) {
            self.stop.store(true, Ordering::Relaxed);
            if let Some(j) = self.join.take() {
                let _ = j.join();
            }
        }
    }

    /// The state is read all the time; nothing is missed
    pub fn is_down(_code: &str) -> bool {
        true
    }

    pub fn trusted() -> bool {
        true
    }

    pub fn request_trust() {}
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Presses F13 for real through the hook; run by hand: cargo test -- --ignored hook_sees
    #[cfg(windows)]
    #[test]
    #[ignore]
    fn hook_sees_injected_keys() {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{keybd_event, KEYEVENTF_KEYUP};
        let (tx, rx) = channel();
        let mut hook = platform::Hook::start(tx, false).unwrap();
        std::thread::sleep(Duration::from_millis(200));
        if std::env::var("HOOK_OUTSIDE").is_err() {
            unsafe {
                keybd_event(0x7C, 0x64, 0, 0);
                keybd_event(0x7C, 0x64, KEYEVENTF_KEYUP, 0);
            }
        }
        let got: Vec<_> = (0..2)
            .filter_map(|_| rx.recv_timeout(Duration::from_secs(6)).ok())
            .map(|i| (i.code, i.down))
            .collect();
        hook.stop();
        assert_eq!(got, vec![("F13", true), ("F13", false)]);
    }

    fn run(binds: serde_json::Value, inputs: &[(&'static str, bool)]) -> Vec<(&'static str, bool)> {
        let mut m = Matcher::new(clean_binds(&binds));
        let mut out = Vec::new();
        for (code, down) in inputs {
            m.handle(Input { code, down: *down }, &mut |a, d| {
                out.push((a.name(), d))
            });
        }
        out
    }

    #[test]
    fn held_key_follows_down_and_up_and_ignores_repeats() {
        let out = run(
            serde_json::json!({"talk": {"code": "KeyV"}}),
            &[("KeyV", true), ("KeyV", true), ("KeyV", false)],
        );
        assert_eq!(out, vec![("talk", true), ("talk", false)]);
    }

    #[test]
    fn held_key_works_with_shift_held_but_a_toggle_needs_exactly_its_keys() {
        let binds = serde_json::json!({"talk": {"code": "KeyV"}, "toggleMute": {"code": "F9"}});
        let out = run(
            binds,
            &[
                ("ShiftLeft", true),
                ("KeyV", true),
                ("F9", true),
                ("F9", false),
                ("KeyV", false),
            ],
        );
        assert_eq!(out, vec![("talk", true), ("talk", false)]);
    }

    #[test]
    fn modifiers_are_needed_when_asked() {
        let binds = serde_json::json!({"toggleDeafen": {"code": "KeyD", "ctrl": true}});
        let out = run(binds.clone(), &[("KeyD", true), ("KeyD", false)]);
        assert!(out.is_empty());
        let out = run(
            binds,
            &[("ControlRight", true), ("KeyD", true), ("KeyD", false)],
        );
        assert_eq!(out, vec![("toggleDeafen", true), ("toggleDeafen", false)]);
    }

    #[test]
    fn unknown_keys_and_actions_are_dropped() {
        let b = clean_binds(
            &serde_json::json!({"talk": {"code": "Nope"}, "fly": {"code": "KeyA"}, "mute": {"code": "Mouse4", "shift": true}}),
        );
        assert_eq!(b.len(), 1);
        assert_eq!(b[0].0, Action::Mute);
        assert!(b[0].1.shift);
    }

    #[test]
    fn a_modifier_key_never_needs_itself() {
        let b = clean_binds(&serde_json::json!({"talk": {"code": "ControlLeft", "ctrl": true}}));
        assert!(!b[0].1.ctrl);
    }

    #[test]
    fn every_key_has_a_scan_code_and_back() {
        for (code, scan, ext) in KEYS {
            // numpad and navigation share scan codes; the E0 prefix tells them apart
            assert_eq!(code_of_scan(*scan, *ext), Some(*code), "{code}");
        }
    }

    #[test]
    fn release_all_lets_go_of_held_actions() {
        let mut m = Matcher::new(clean_binds(&serde_json::json!({"talk": {"code": "KeyV"}})));
        let mut out = Vec::new();
        m.handle(
            Input {
                code: "KeyV",
                down: true,
            },
            &mut |a, d| out.push((a.name(), d)),
        );
        m.release_all(&mut |a, d| out.push((a.name(), d)));
        assert_eq!(out, vec![("talk", true), ("talk", false)]);
    }
}
