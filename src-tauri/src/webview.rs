//! What each system's web view needs beyond Tauri's own options: memory
//! while hidden, the page's device permissions (was `frameGuard.ts`), calls
//! on Linux, and coming back from a failed load or a crashed page.

#[cfg(windows)]
use tauri::Manager;
use tauri::WebviewWindow;

/// Developer tools (F12, Inspect, a debugging port): only in a debug build
/// or a test build made with `--features inspect`. A build people get has
/// none (Maher, 2026-12-06).
pub const INSPECT: bool = cfg!(debug_assertions) || cfg!(feature = "inspect");

/// The switches that open the page to a debugger or take the engine's
/// walls down, taken out of what WebView2 reads from the environment
#[cfg_attr(not(windows), allow(dead_code))]
fn is_inspect_switch(arg: &str) -> bool {
    let name = arg.split('=').next().unwrap_or(arg);
    matches!(
        name,
        "--remote-debugging-port"
            | "--remote-debugging-pipe"
            | "--remote-debugging-address"
            | "--remote-allow-origins"
            | "--auto-open-devtools-for-tabs"
            | "--devtools-flags"
            | "--enable-logging"
            | "--js-flags"
            | "--disable-web-security"
            | "--no-sandbox"
            | "--disable-site-isolation-trials"
            | "--allow-running-insecure-content"
            | "--load-extension"
            | "--disable-extensions-except"
    )
}

/// The browser switches without those that open a debugger; `None` when
/// nothing was taken out
#[cfg_attr(not(windows), allow(dead_code))]
pub fn without_inspect_switches(args: &str) -> Option<String> {
    let kept: Vec<&str> = args
        .split_whitespace()
        .filter(|a| !is_inspect_switch(a))
        .collect();
    (kept.len() != args.split_whitespace().count()).then(|| kept.join(" "))
}

/// Windows: someone could start the app with WebView2's switches in the
/// environment (`WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS`) and reach the page
/// with a debugger. Before any web view exists, those switches are taken
/// out; others (a proxy, a host mapping) stay.
#[cfg_attr(not(windows), allow(dead_code))]
pub fn lock_inspection() {
    if INSPECT {
        return;
    }
    const VAR: &str = "WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS";
    if let Some(args) = std::env::var_os(VAR) {
        let args = args.to_string_lossy().into_owned();
        if let Some(clean) = without_inspect_switches(&args) {
            // called first in main, before any other thread exists
            if clean.is_empty() {
                std::env::remove_var(VAR);
            } else {
                std::env::set_var(VAR, clean);
            }
        }
    }
}

/// Off screen (tray, minimised) the page must know it, as in a browser or
/// the Electron app: hidden in the tray, WebView2 kept the page "visible"
/// and "focused", so the web app took messages in the open channel as read
/// and showed no notification for them (owner, 2026-12-05). Timers keep
/// running (see the browser switches in window.rs).
#[cfg(windows)]
pub fn set_shown(w: &WebviewWindow, shown: bool) {
    let _ = w.with_webview(move |wv| unsafe {
        let _ = wv.controller().SetIsVisible(shown);
    });
}

#[cfg(not(windows))]
pub fn set_shown(_w: &WebviewWindow, _shown: bool) {}

/// Hidden for a while, the web view keeps running (messages, notifications,
/// calls) but is asked to drop what it can rebuild: caches, decoded
/// pictures, the GPU's copies. Shown again, it goes back to normal.
#[cfg(windows)]
pub fn memory_level(w: &WebviewWindow, low: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::{
        ICoreWebView2_19, COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW,
        COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL,
    };
    use windows_core::Interface;
    let _ = w.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        let Ok(core19) = core.cast::<ICoreWebView2_19>() else {
            return;
        };
        let level = if low {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_LOW
        } else {
            COREWEBVIEW2_MEMORY_USAGE_TARGET_LEVEL_NORMAL
        };
        let _ = core19.SetMemoryUsageTargetLevel(level);
    });
}

#[cfg(not(windows))]
pub fn memory_level(_w: &WebviewWindow, _low: bool) {}

/// Windows: an app, not a browser (owner, 2026-12-05: Edge's saved-account
/// list popped up under the e-mail field). Off: Edge's autofill and
/// password saving, the link address at the bottom, browser keys (find,
/// print, history, dev tools…), swipe back, Edge's own error page. The
/// right-click menu keeps only what an app has (cut, copy, paste, select
/// all, emoji, spelling, copy a link) and shows nothing where there is
/// nothing to edit, select or copy, a picture included; the web app draws
/// its own menus on messages, files and people.
#[cfg(windows)]
pub fn app_not_browser(w: &WebviewWindow) {
    use webview2_com::ContextMenuRequestedEventHandler;
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;
    let _ = w.with_webview(|wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        if let Ok(s) = core.Settings() {
            // no F12, no Inspect (see INSPECT)
            let _ = s.SetAreDevToolsEnabled(INSPECT);
            let _ = s.SetIsStatusBarEnabled(false);
            let _ = s.SetIsBuiltInErrorPageEnabled(false);
            if let Ok(s3) = s.cast::<ICoreWebView2Settings3>() {
                let _ = s3.SetAreBrowserAcceleratorKeysEnabled(false);
            }
            // zoom and reload keys are the bridge's (frame.ts), one way on
            // every system
            let _ = s.SetIsZoomControlEnabled(false);
            if let Ok(s4) = s.cast::<ICoreWebView2Settings4>() {
                let _ = s4.SetIsGeneralAutofillEnabled(false);
                let _ = s4.SetIsPasswordAutosaveEnabled(false);
            }
            if let Ok(s6) = s.cast::<ICoreWebView2Settings6>() {
                let _ = s6.SetIsSwipeNavigationEnabled(false);
            }
        }
        let Ok(core11) = core.cast::<ICoreWebView2_11>() else {
            return;
        };
        let handler = ContextMenuRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let target = args.ContextMenuTarget()?;
            let (mut editable, mut selection, mut link) = (
                windows_core::BOOL(0),
                windows_core::BOOL(0),
                windows_core::BOOL(0),
            );
            target.IsEditable(&mut editable)?;
            target.HasSelection(&mut selection)?;
            target.HasLinkUri(&mut link)?;
            // a picture alone gets no menu either (owner, 2026-12-06: "Copy
            // image… More tools" is a browser's); the web app has its own
            // menus on messages, files and people
            if !editable.as_bool() && !selection.as_bool() && !link.as_bool() {
                return args.SetHandled(true);
            }
            let items = args.MenuItems()?;
            let mut count = 0u32;
            items.Count(&mut count)?;
            // what a browser has and an app does not
            const BROWSER: &[&str] = &[
                "back",
                "forward",
                "reload",
                "saveAs",
                "print",
                "createQrCode",
                "inspectElement",
                "share",
                "webCapture",
                "saveImageAs",
                "saveLinkAs",
                "openLinkInNewWindow",
                "openLinkInNewTab",
                "readAloud",
                "translate",
                "searchWeb",
                "addToCollections",
                "magnifyImage",
                "visualSearch",
                "copyLinkToHighlight",
                "other",
            ];
            let mut i = count;
            while i > 0 {
                i -= 1;
                let item = items.GetValueAtIndex(i)?;
                let mut name = windows_core::PWSTR::null();
                item.Name(&mut name)?;
                let name = webview2_com::take_pwstr(name);
                // a submenu is a browser's ("More tools", writing direction)
                let mut kind = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND;
                item.Kind(&mut kind)?;
                if BROWSER.contains(&name.as_str())
                    || kind == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SUBMENU
                {
                    items.RemoveValueAtIndex(i)?;
                }
            }
            // no separator at either end or two in a row
            let separator = |i: u32| -> bool {
                let mut k = COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_COMMAND;
                items
                    .GetValueAtIndex(i)
                    .and_then(|it| it.Kind(&mut k))
                    .is_ok()
                    && k == COREWEBVIEW2_CONTEXT_MENU_ITEM_KIND_SEPARATOR
            };
            items.Count(&mut count)?;
            let mut i = count;
            let mut after_separator = true; // the end counts as one
            while i > 0 {
                i -= 1;
                let sep = separator(i);
                if sep && after_separator {
                    items.RemoveValueAtIndex(i)?;
                    continue;
                }
                after_separator = sep;
            }
            items.Count(&mut count)?;
            if count > 0 && separator(0) {
                items.RemoveValueAtIndex(0)?;
                count -= 1;
            }
            if count == 0 {
                args.SetHandled(true)?;
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core11.add_ContextMenuRequested(&handler, &mut token);
    });
}

#[cfg(not(windows))]
pub fn app_not_browser(_w: &WebviewWindow) {}

/// Microphone, camera, notifications, clipboard and sound are answered yes
/// for the Zrzur page itself (as the Electron app does), so no question pops
/// up in every call; anything else, or any other page or frame, is refused.
#[cfg(windows)]
pub fn answer_permissions(w: &WebviewWindow, origin: String) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::PermissionRequestedEventHandler;
    let _ = w.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        let handler = PermissionRequestedEventHandler::create(Box::new(move |_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut uri = windows_core::PWSTR::null();
            args.Uri(&mut uri)?;
            let uri = webview2_com::take_pwstr(uri);
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            args.PermissionKind(&mut kind)?;
            let ours = url::Url::parse(&uri)
                .map(|u| u.origin().ascii_serialization() == origin)
                .unwrap_or(false);
            let wanted = kind == COREWEBVIEW2_PERMISSION_KIND_MICROPHONE
                || kind == COREWEBVIEW2_PERMISSION_KIND_CAMERA
                || kind == COREWEBVIEW2_PERMISSION_KIND_NOTIFICATIONS
                || kind == COREWEBVIEW2_PERMISSION_KIND_CLIPBOARD_READ
                || kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY;
            let state = if ours && wanted {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            };
            args.SetState(state)?;
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_PermissionRequested(&handler, &mut token);
    });
}

#[cfg(not(windows))]
pub fn answer_permissions(_w: &WebviewWindow, _origin: String) {}

/// The app's own views load the app's own address only: Microsoft's check of
/// each address (SmartScreen) is for the browser's views, not for these
#[cfg(windows)]
pub fn no_address_check(w: &WebviewWindow) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use windows_core::Interface;
    let _ = w.with_webview(|wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        if let Ok(settings) = core
            .Settings()
            .and_then(|s| s.cast::<ICoreWebView2Settings8>())
        {
            let _ = settings.SetIsReputationCheckingRequired(false);
        }
    });
}

#[cfg(not(windows))]
pub fn no_address_check(_w: &WebviewWindow) {}

/// A view of the browser (browser.rs, proposal 0041): every device asked
/// for is refused without a question (only sound and video play), links to
/// other programs (`ms-settings:`, `steam:`, `mailto:` …) are refused,
/// SmartScreen checks its addresses and downloads, and nothing typed is
/// kept (passwords, forms)
#[cfg(windows)]
pub fn lock_browser_view(
    view: &tauri::Webview,
    on_url: impl Fn(String) + Send + 'static,
    on_audio: impl Fn(bool, bool) + Send + 'static,
) {
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{
        IsDocumentPlayingAudioChangedEventHandler, IsMutedChangedEventHandler,
        LaunchingExternalUriSchemeEventHandler, PermissionRequestedEventHandler,
        SourceChangedEventHandler,
    };
    use windows_core::Interface;
    let _ = view.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        // a private profile or nothing: an old engine that cannot keep the
        // view apart from the app's own store gets no page at all
        let private = core
            .cast::<ICoreWebView2_13>()
            .and_then(|c| c.Profile())
            .and_then(|p| {
                let mut on = Default::default();
                p.IsInPrivateModeEnabled(&mut on).map(|_| on)
            })
            .map(|on: windows_core::BOOL| on.as_bool())
            .unwrap_or(false);
        if !private {
            log::error!("browser view: no private profile, closed");
            let _ = wv.controller().Close();
            return;
        }
        if let Ok(settings) = core.Settings() {
            if let Ok(s8) = settings.cast::<ICoreWebView2Settings8>() {
                let _ = s8.SetIsReputationCheckingRequired(true);
            }
            if let Ok(s4) = settings.cast::<ICoreWebView2Settings4>() {
                let _ = s4.SetIsPasswordAutosaveEnabled(false);
                let _ = s4.SetIsGeneralAutofillEnabled(false);
            }
        }
        let asked = PermissionRequestedEventHandler::create(Box::new(|_, args| {
            let Some(args) = args else { return Ok(()) };
            let mut kind = COREWEBVIEW2_PERMISSION_KIND_UNKNOWN_PERMISSION;
            args.PermissionKind(&mut kind)?;
            args.SetState(if kind == COREWEBVIEW2_PERMISSION_KIND_AUTOPLAY {
                COREWEBVIEW2_PERMISSION_STATE_ALLOW
            } else {
                COREWEBVIEW2_PERMISSION_STATE_DENY
            })?;
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_PermissionRequested(&asked, &mut token);
        if let Ok(core18) = core.cast::<ICoreWebView2_18>() {
            let other = LaunchingExternalUriSchemeEventHandler::create(Box::new(|_, args| {
                if let Some(args) = args {
                    args.SetCancel(true)?;
                }
                Ok(())
            }));
            let mut token = 0i64;
            let _ = core18.add_LaunchingExternalUriScheme(&other, &mut token);
        }
        // the address changes without a new page too (history.pushState)
        let moved = SourceChangedEventHandler::create(Box::new(move |sender, _| {
            if let Some(core) = sender {
                let mut uri = windows_core::PWSTR::null();
                core.Source(&mut uri)?;
                on_url(webview2_com::take_pwstr(uri));
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_SourceChanged(&moved, &mut token);
        // sound: playing or not, muted or not
        if let Ok(core8) = core.cast::<ICoreWebView2_8>() {
            let on_audio = std::sync::Arc::new(on_audio);
            let tell = move |core: &ICoreWebView2_8, on_audio: &dyn Fn(bool, bool)| {
                let (mut playing, mut muted) = (Default::default(), Default::default());
                let _ = core.IsDocumentPlayingAudio(&mut playing);
                let _ = core.IsMuted(&mut muted);
                let (playing, muted): (windows_core::BOOL, windows_core::BOOL) = (playing, muted);
                on_audio(playing.as_bool(), muted.as_bool());
            };
            let (a, b) = (on_audio.clone(), on_audio);
            let (c1, c2) = (core8.clone(), core8.clone());
            let playing =
                IsDocumentPlayingAudioChangedEventHandler::create(Box::new(move |_, _| {
                    tell(&c1, &*a);
                    Ok(())
                }));
            let muted = IsMutedChangedEventHandler::create(Box::new(move |_, _| {
                tell(&c2, &*b);
                Ok(())
            }));
            let mut token = 0i64;
            let _ = core8.add_IsDocumentPlayingAudioChanged(&playing, &mut token);
            let _ = core8.add_IsMutedChanged(&muted, &mut token);
        }
    });
}

/// Windows: the view's sound off or on again
#[cfg(windows)]
pub fn set_muted(view: &tauri::Webview, muted: bool) {
    use webview2_com::Microsoft::Web::WebView2::Win32::ICoreWebView2_8;
    use windows_core::Interface;
    let _ = view.with_webview(move |wv| unsafe {
        if let Ok(core) = wv
            .controller()
            .CoreWebView2()
            .and_then(|c| c.cast::<ICoreWebView2_8>())
        {
            let _ = core.SetIsMuted(muted);
        }
    });
}

/// macOS and Linux: every video and sound of the page, muted
#[cfg(not(windows))]
pub fn set_muted(view: &tauri::Webview, muted: bool) {
    let _ = view.eval(&format!(
        "document.querySelectorAll('video,audio').forEach(m=>m.muted={muted})"
    ));
}

/// macOS and Linux: devices are refused in the view's own handler
/// (browser.rs); the engines there have no other switches to set here
#[cfg(not(windows))]
pub fn lock_browser_view(
    _view: &tauri::Webview,
    _on_url: impl Fn(String) + Send + 'static,
    _on_audio: impl Fn(bool, bool) + Send + 'static,
) {
}

/// macOS and Linux: the same answers through Tauri's own handler. It sees
/// the page's address, not the frame's; a frame of another site cannot ask
/// for the microphone or camera anyway unless the page's `allow` lets it.
/// On Linux an unanswered question is a no, so these must be answered.
#[cfg(not(windows))]
pub fn permission_answer(
    page: Option<url::Url>,
    origin: &str,
    kind: tauri::webview::PermissionKind,
) -> tauri::webview::PermissionResponse {
    use tauri::webview::{PermissionKind as K, PermissionResponse as R};
    let ours = page
        .map(|u| u.origin().ascii_serialization() == origin)
        .unwrap_or(false);
    if !ours {
        return R::Deny;
    }
    match kind {
        K::Microphone
        | K::Camera
        | K::DisplayCapture
        | K::Notifications
        | K::ClipboardRead
        | K::Autoplay => R::Allow,
        _ => R::Deny,
    }
}

/// Linux (WebKitGTK): calls need WebRTC and the microphone/camera API,
/// which WebKitGTK leaves off unless asked (and only has when built with it)
#[cfg(target_os = "linux")]
pub fn enable_calls(w: &WebviewWindow) {
    use webkit2gtk::{SettingsExt, WebViewExt};
    let _ = w.with_webview(|wv| {
        let view = wv.inner();
        if let Some(settings) = WebViewExt::settings(&view) {
            settings.set_enable_webrtc(true);
            settings.set_enable_media_stream(true);
            settings.set_enable_mediasource(true);
            settings.set_enable_media_capabilities(true);
            settings.set_enable_encrypted_media(false);
            log::info!(
                "WebKitGTK: webrtc={} media_stream={}",
                settings.enables_webrtc(),
                settings.enables_media_stream()
            );
        }
    });
}

#[cfg(not(target_os = "linux"))]
pub fn enable_calls(_w: &WebviewWindow) {}

/// Windows: the app's address failed to load later on (reload without
/// network, the site down: a server fault counts too): the first page takes
/// over and keeps trying, never WebView2's error page. A crashed page comes
/// back by itself, once a minute at most (as in the Electron app).
#[cfg(windows)]
pub fn recover_on_failure(w: &WebviewWindow) {
    use std::sync::atomic::{AtomicU64, Ordering};
    use webview2_com::Microsoft::Web::WebView2::Win32::*;
    use webview2_com::{NavigationCompletedEventHandler, ProcessFailedEventHandler};
    use windows_core::Interface;

    let app = w.app_handle().clone();
    let home = app.state::<crate::Shared>().home.clone();
    let _ = w.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        let nav_app = app.clone();
        let navigated = NavigationCompletedEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let mut ok = windows_core::BOOL(1);
            args.IsSuccess(&mut ok)?;
            let mut status = COREWEBVIEW2_WEB_ERROR_STATUS_UNKNOWN;
            args.WebErrorStatus(&mut status)?;
            let mut http = 200;
            if let Ok(a2) = args.cast::<ICoreWebView2NavigationCompletedEventArgs2>() {
                let _ = a2.HttpStatusCode(&mut http);
            }
            let mut source = windows_core::PWSTR::null();
            sender.Source(&mut source)?;
            let Ok(at) = url::Url::parse(&webview2_com::take_pwstr(source)) else {
                return Ok(());
            };
            if at.origin() != home.origin() {
                return Ok(());
            }
            // replaced by another navigation: not a failure
            let failed = (!ok.as_bool()
                && status != COREWEBVIEW2_WEB_ERROR_STATUS_OPERATION_CANCELED)
                || http >= 500;
            if failed {
                log::warn!(
                    "the app's page failed to load (status {}, http {http})",
                    status.0
                );
                let page = crate::window::local_page(&nav_app, Some(&at), true);
                let _ = sender.Navigate(&windows_core::HSTRING::from(page.as_str()));
            }
            Ok(())
        }));
        let mut token = 0i64;
        let _ = core.add_NavigationCompleted(&navigated, &mut token);

        static LAST_CRASH: AtomicU64 = AtomicU64::new(0);
        let crashed = ProcessFailedEventHandler::create(Box::new(move |sender, args| {
            let (Some(sender), Some(args)) = (sender, args) else {
                return Ok(());
            };
            let mut kind = COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED;
            args.ProcessFailedKind(&mut kind)?;
            log::error!("the page stopped (kind {})", kind.0);
            if kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_EXITED
                || kind == COREWEBVIEW2_PROCESS_FAILED_KIND_RENDER_PROCESS_UNRESPONSIVE
            {
                let now = std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map(|d| d.as_secs())
                    .unwrap_or(0);
                if now.saturating_sub(LAST_CRASH.swap(now, Ordering::Relaxed)) >= 60 {
                    let _ = sender.Reload();
                }
            }
            Ok(())
        }));
        let _ = core.add_ProcessFailed(&crashed, &mut token);
    });
}

#[cfg(not(windows))]
pub fn recover_on_failure(_w: &WebviewWindow) {}

/// Windows: a page element on the whole screen (a shared screen's full
/// screen button, a video) takes the window with it, and gives it back.
/// WebView2 leaves this to the app, and wry does not do it: the page was
/// laid out at the monitor's size inside a window that kept its own, so
/// the picture stayed small in a corner, the rest went black and unpainted,
/// names showed twice and the call looked frozen (owner, 2026-12-06).
#[cfg(windows)]
pub fn follow_page_fullscreen(w: &WebviewWindow) {
    use webview2_com::ContainsFullScreenElementChangedEventHandler;
    let window = w.clone();
    let _ = w.with_webview(move |wv| unsafe {
        let Ok(core) = wv.controller().CoreWebView2() else {
            return;
        };
        let handler =
            ContainsFullScreenElementChangedEventHandler::create(Box::new(move |sender, _| {
                let Some(sender) = sender else { return Ok(()) };
                let mut full = windows_core::BOOL(0);
                sender.ContainsFullScreenElement(&mut full)?;
                let full = full.as_bool();
                // asked from inside WebView2's own callback: posted to the
                // event loop instead of resizing the window under it
                let window = window.clone();
                std::thread::spawn(move || {
                    if let Err(e) = window.set_fullscreen(full) {
                        log::warn!("page full screen ({full}): {e}");
                    }
                });
                Ok(())
            }));
        let mut token = 0i64;
        let _ = core.add_ContainsFullScreenElementChanged(&handler, &mut token);
    });
}

/// macOS and Linux: not checked yet (to test there)
#[cfg(not(windows))]
pub fn follow_page_fullscreen(_w: &WebviewWindow) {}

#[cfg(test)]
mod inspect_tests {
    use super::without_inspect_switches;

    #[test]
    fn debugger_switches_go_and_the_rest_stay() {
        let args = "--host-resolver-rules=\"MAP a b\" --remote-debugging-port=9334 --auto-open-devtools-for-tabs --disable-gpu";
        assert_eq!(
            without_inspect_switches(args).as_deref(),
            Some("--host-resolver-rules=\"MAP a b\" --disable-gpu")
        );
        assert_eq!(without_inspect_switches("--disable-gpu"), None);
        assert_eq!(
            without_inspect_switches("--remote-debugging-pipe").as_deref(),
            Some("")
        );
    }
}
