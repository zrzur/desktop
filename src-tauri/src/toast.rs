//! Windows: the page's notifications as the system's own toasts, under
//! "Zrzur" with its icon. A click brings the window back and runs the
//! page's own click handler (it opens the conversation), as in the Electron
//! app. WebView2 alone showed nothing.

use std::collections::VecDeque;
use std::path::PathBuf;
use std::sync::Mutex;

use tauri::{AppHandle, Manager};
use windows::core::{h, HSTRING};
use windows::Data::Xml::Dom::XmlDocument;
use windows::Foundation::TypedEventHandler;
use windows::UI::Notifications::{ToastNotification, ToastNotificationManager};

/// The same name the installer gives its shortcuts (the bundle identifier)
/// The bundle identifier: the installer gives the Start menu shortcut the
/// same id, so Windows shows these under the app's name and icon
pub const APP_ID: &str = crate::identity::APP_ID;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Toasts need the app's id known to the system: under
/// HKCU\Software\Classes\AppUserModelId with a name and an icon (what an
/// installed app's shortcut also gives). Also the window's own id, so the
/// taskbar groups it with the installed shortcut.
pub fn register(icon_png: &[u8]) {
    use windows_sys::Win32::System::Registry::{
        RegCloseKey, RegCreateKeyExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE,
        REG_OPTION_NON_VOLATILE, REG_SZ,
    };
    use windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID;

    // named by its content: Windows keeps the picture of a path it has
    // seen (the fork's first, green logo stayed after the red one replaced
    // it, owner 2026-12-11), so a new logo gets a new path
    let mut hash: u32 = 0x811c9dc5;
    for b in icon_png {
        hash = (hash ^ *b as u32).wrapping_mul(0x01000193);
    }
    let icon = dirs::data_local_dir()
        .map(|d| d.join(APP_ID).join(format!("toast-icon-{hash:08x}.png")));
    if let Some(icon) = &icon {
        if std::fs::read(icon).ok().as_deref() != Some(icon_png) {
            if let Some(dir) = icon.parent() {
                let _ = std::fs::create_dir_all(dir);
            }
            let _ = std::fs::write(icon, icon_png);
        }
    }

    unsafe {
        let _ = SetCurrentProcessExplicitAppUserModelID(wide(APP_ID).as_ptr());
        let mut key: HKEY = std::ptr::null_mut();
        let path = wide(&format!("Software\\Classes\\AppUserModelId\\{APP_ID}"));
        if RegCreateKeyExW(
            HKEY_CURRENT_USER,
            path.as_ptr(),
            0,
            std::ptr::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_SET_VALUE,
            std::ptr::null(),
            &mut key,
            std::ptr::null_mut(),
        ) != 0
        {
            return;
        }
        let set = |name: &str, value: &str| {
            let v = wide(value);
            RegSetValueExW(
                key,
                wide(name).as_ptr(),
                0,
                REG_SZ,
                v.as_ptr() as *const u8,
                (v.len() * 2) as u32,
            );
        };
        set("DisplayName", crate::identity::NAME);
        if let Some(icon) = &icon {
            set("IconUri", &icon.to_string_lossy());
        }
        set("IconBackgroundColor", "FF0D0E16");
        RegCloseKey(key);
    }
}

/// A picture the page sent (a person's avatar), kept as a file for the toast
fn icon_file(png: &[u8]) -> Option<PathBuf> {
    if png.is_empty() || png.len() > 512 * 1024 || !png.starts_with(b"\x89PNG") {
        return None;
    }
    let dir = std::env::temp_dir().join("zrzur-desktop-toasts");
    std::fs::create_dir_all(&dir).ok()?;
    // the same picture keeps the same name; a few hundred at most
    let mut h: u64 = 0xcbf29ce484222325;
    for b in png {
        h = (h ^ *b as u64).wrapping_mul(0x100000001b3);
    }
    let file = dir.join(format!("{h:016x}.png"));
    if !file.exists() {
        std::fs::write(&file, png).ok()?;
    }
    Some(file)
}

pub struct Notice {
    pub id: u32,
    pub title: String,
    pub body: String,
    pub icon: Vec<u8>,
    pub silent: bool,
    /// Stays until answered (a ringing call)
    pub sticky: bool,
    /// The page's tag: a new notice with the same tag replaces the old one
    pub tag: String,
    /// What runs in the page on a click; none: the page notification's own
    /// click handler
    pub click: Option<String>,
}

/// Toasts shown and not yet gone: Windows runs a toast's click handler only
/// while its object still lives in this process (else it starts the app
/// again from its shortcut, and the page never hears of the click)
static LIVE: Mutex<VecDeque<(u32, ToastNotification)>> = Mutex::new(VecDeque::new());

fn build(n: &Notice) -> windows::core::Result<ToastNotification> {
    let doc = XmlDocument::new()?;
    let toast = doc.CreateElement(h!("toast"))?;
    if n.sticky {
        toast.SetAttribute(h!("scenario"), h!("reminder"))?;
    }
    let visual = doc.CreateElement(h!("visual"))?;
    let binding = doc.CreateElement(h!("binding"))?;
    binding.SetAttribute(h!("template"), h!("ToastGeneric"))?;
    if let Some(icon) = icon_file(&n.icon) {
        let img = doc.CreateElement(h!("image"))?;
        img.SetAttribute(h!("placement"), h!("appLogoOverride"))?;
        img.SetAttribute(h!("hint-crop"), h!("circle"))?;
        img.SetAttribute(
            h!("src"),
            &HSTRING::from(format!("file:///{}", icon.display())),
        )?;
        binding.AppendChild(&img)?;
    }
    for text in [&n.title, &n.body] {
        if !text.is_empty() {
            let el = doc.CreateElement(h!("text"))?;
            el.SetInnerText(&HSTRING::from(text.as_str()))?;
            binding.AppendChild(&el)?;
        }
    }
    visual.AppendChild(&binding)?;
    toast.AppendChild(&visual)?;
    if n.silent {
        // the page plays its own sound for messages
        let audio = doc.CreateElement(h!("audio"))?;
        audio.SetAttribute(h!("silent"), h!("true"))?;
        toast.AppendChild(&audio)?;
    }
    doc.AppendChild(&toast)?;
    let t = ToastNotification::CreateToastNotification(&doc)?;
    let tag = if n.tag.is_empty() {
        format!("n{}", n.id)
    } else {
        // Windows takes at most 64 characters
        n.tag.chars().take(64).collect()
    };
    t.SetTag(&HSTRING::from(tag))?;
    Ok(t)
}

pub fn show(app: &AppHandle, n: Notice) {
    let Ok(toast) = build(&n) else { return };
    let app = app.clone();
    let id = n.id;
    let script = n
        .click
        .clone()
        .unwrap_or_else(|| format!("window.__zrzurNotify&&window.__zrzurNotify.click({id})"));
    let _ = toast.Activated(&TypedEventHandler::new(move |_, _| {
        let h = app.clone();
        let script = script.clone();
        let _ = app.run_on_main_thread(move || {
            crate::bring_back(&h);
            if let Some(w) = h.get_webview_window(crate::MAIN) {
                let _ = w.eval(script);
            }
        });
        Ok(())
    }));
    let Ok(notifier) = ToastNotificationManager::CreateToastNotifierWithId(&HSTRING::from(APP_ID))
    else {
        return;
    };
    if notifier.Show(&toast).is_ok() {
        let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        live.push_back((id, toast));
        while live.len() > 40 {
            live.pop_front();
        }
    }
}

/// The page closed its notice: take it off the screen and out of the
/// notification centre
pub fn close(id: u32) {
    let mut live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    let Some(at) = live.iter().position(|(i, _)| *i == id) else {
        return;
    };
    let (_, toast) = live.remove(at).unwrap();
    if let (Ok(history), Ok(tag)) = (ToastNotificationManager::History(), toast.Tag()) {
        let _ = history.RemoveGroupedTagWithId(&tag, &HSTRING::new(), &HSTRING::from(APP_ID));
    }
}

#[cfg(test)]
mod tests {
    /// By hand: cargo test -- --ignored toast_banner (a toast should pop up)
    #[test]
    #[ignore]
    fn toast_banner() {
        let n = super::Notice {
            id: 1,
            title: "Banner test".into(),
            body: crate::identity::NAME.into(),
            icon: vec![],
            silent: false,
            sticky: false,
            tag: String::new(),
            click: None,
        };
        let t = super::build(&n).unwrap();
        windows::UI::Notifications::ToastNotificationManager::CreateToastNotifierWithId(
            &windows::core::HSTRING::from(super::APP_ID),
        )
        .unwrap()
        .Show(&t)
        .unwrap();
        std::thread::sleep(std::time::Duration::from_secs(4));
    }
}
