//! The screen locks or the computer goes to sleep (was Electron's
//! `powerMonitor` "lock-screen" and "suspend"): a game key held at that
//! moment is let go of, since its key-up happens where the app cannot see it.
//!
//! Windows: a hidden window of its own receives the session's lock and the
//! system's suspend messages. macOS and Linux: to do (their key listeners
//! see every key-up while the session is unlocked).

#[cfg(windows)]
pub fn watch(on_lock: impl Fn() + Send + 'static) {
    use std::sync::OnceLock;
    use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::RemoteDesktop::{
        WTSRegisterSessionNotification, NOTIFY_FOR_THIS_SESSION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CreateWindowExW, DefWindowProcW, DispatchMessageW, GetMessageW, RegisterClassW,
        TranslateMessage, MSG, PBT_APMSUSPEND, WM_POWERBROADCAST, WM_WTSSESSION_CHANGE, WNDCLASSW,
        WS_POPUP, WTS_SESSION_LOCK,
    };

    static CALLBACK: OnceLock<Box<dyn Fn() + Send + Sync>> = OnceLock::new();
    let on_lock = std::sync::Mutex::new(on_lock);
    let _ = CALLBACK.set(Box::new(move || (on_lock.lock().unwrap())()));

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        let locked = msg == WM_WTSSESSION_CHANGE && w as u32 == WTS_SESSION_LOCK;
        let sleeping = msg == WM_POWERBROADCAST && w as u32 == PBT_APMSUSPEND;
        if locked || sleeping {
            if let Some(cb) = CALLBACK.get() {
                cb();
            }
        }
        DefWindowProcW(hwnd, msg, w, l)
    }

    let _ = std::thread::Builder::new()
        .name("zrzur-power".into())
        .spawn(|| unsafe {
            let class: Vec<u16> = "ZrzurPowerWatch\0".encode_utf16().collect();
            let module = GetModuleHandleW(std::ptr::null());
            let wc = WNDCLASSW {
                lpfnWndProc: Some(proc),
                hInstance: module,
                lpszClassName: class.as_ptr(),
                ..std::mem::zeroed()
            };
            RegisterClassW(&wc);
            // a top-level window that is never shown: message-only windows
            // get no power broadcasts
            let hwnd = CreateWindowExW(
                0,
                class.as_ptr(),
                class.as_ptr(),
                WS_POPUP,
                0,
                0,
                0,
                0,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                module,
                std::ptr::null(),
            );
            if hwnd.is_null() {
                log::warn!("power watch: no window");
                return;
            }
            WTSRegisterSessionNotification(hwnd, NOTIFY_FOR_THIS_SESSION);
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        });
}

#[cfg(not(windows))]
pub fn watch(_on_lock: impl Fn() + Send + 'static) {}
