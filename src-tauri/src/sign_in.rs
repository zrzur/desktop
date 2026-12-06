//! Linking an account on another service (Settings › Connections) moves the
//! page to that service's own sign-in (was `src/native/signIn.ts` and
//! `signInRules.ts`). The main window never leaves Zrzur, so the sign-in
//! opens in a window of its own: private (nothing of the Zrzur session,
//! nothing kept afterwards), no bridge, no permissions. When the service
//! sends the person back to Zrzur's return page, that address is loaded in
//! the main window, which finishes the link, and the sign-in window closes.

use tauri::{AppHandle, Manager, WebviewUrl, WebviewWindowBuilder};
use url::Url;

pub const LABEL: &str = "sign-in";

/// Where each service's sign-in starts (host and path)
const STARTS: [(&str, &str); 4] = [
    ("steamcommunity.com", "/openid/login"),
    ("id.twitch.tv", "/oauth2/authorize"),
    ("github.com", "/login/oauth/authorize"),
    ("oauth.battle.net", "/authorize"),
];

/// Hosts a sign-in may pass through (login, two-step and consent pages)
const HOSTS: [&str; 9] = [
    "steamcommunity.com",
    "login.steampowered.com",
    "store.steampowered.com",
    "help.steampowered.com",
    "id.twitch.tv",
    "www.twitch.tv",
    "passport.twitch.tv",
    "github.com",
    "battle.net",
];

fn plain_https(u: &Url) -> bool {
    u.scheme() == "https" && u.username().is_empty() && u.password().is_none() && u.port().is_none()
}

/// Whether the sign-in window may show this page: https on a listed host
pub fn is_page(address: &str) -> bool {
    let Ok(u) = Url::parse(address) else {
        return false;
    };
    if !plain_https(&u) {
        return false;
    }
    let host = u.host_str().unwrap_or("");
    HOSTS
        .iter()
        .any(|h| host == *h || (*h == "battle.net" && host.ends_with(".battle.net")))
}

/// Whether the main window is trying to open a service's sign-in page
pub fn is_start(address: &str) -> bool {
    let Ok(u) = Url::parse(address) else {
        return false;
    };
    plain_https(&u)
        && STARTS
            .iter()
            .any(|(h, p)| u.host_str() == Some(h) && u.path() == *p)
}

/// The address to load in the main window when the sign-in reaches Zrzur
/// again: only Zrzur's own `/connections/<service>/return` page
pub fn return_page(address: &str, app: &Url) -> Option<Url> {
    let u = Url::parse(address).ok()?;
    if u.origin() != app.origin() {
        return None;
    }
    let path = u.path().trim_end_matches('/');
    let mut parts = path.split('/');
    let ok = parts.next() == Some("")
        && parts.next() == Some("connections")
        && parts
            .next()
            .map(|s| !s.is_empty() && s.bytes().all(|b| b.is_ascii_lowercase()))
            .unwrap_or(false)
        && parts.next() == Some("return")
        && parts.next().is_none();
    ok.then_some(u)
}

/// Opens the sign-in in its own window; one at a time
pub fn open(app: &AppHandle, address: Url, home: Url) {
    if let Some(old) = app.get_webview_window(LABEL) {
        let _ = old.destroy();
    }
    let back_app = app.clone();
    let mut builder = WebviewWindowBuilder::new(app, LABEL, WebviewUrl::External(address))
        .devtools(crate::webview::INSPECT);
    // over the main window, and closed with it
    if let Some(main) = app.get_webview_window(crate::MAIN) {
        builder = match builder.parent(&main) {
            Ok(b) => b,
            Err(_) => return,
        };
    }
    // the main window's switches: WebView2 refuses a second web view with
    // other ones, and the window would never open
    let args = {
        let shared = app.state::<crate::Shared>();
        let config = shared.config.lock().unwrap();
        crate::window::browser_args(&config)
    };
    let built = builder
        .additional_browser_args(&args)
        .title(crate::identity::NAME)
        .inner_size(520.0, 760.0)
        .min_inner_size(360.0, 480.0)
        // nothing of the person's Zrzur session, and nothing kept afterwards
        .incognito(true)
        .on_navigation(move |target| {
            if target.origin() != home.origin() {
                // the services' own sign-in pages only; anything else (help,
                // sign-up) opens in the person's browser
                if is_page(target.as_str()) {
                    return true;
                }
                if target.scheme() == "https" {
                    crate::open_outside(target);
                }
                return false;
            }
            // back at Zrzur: finish in the main window
            let page = return_page(target.as_str(), &home);
            let app = back_app.clone();
            let _ = back_app.run_on_main_thread(move || {
                if let (Some(page), Some(main)) = (page, app.get_webview_window(crate::MAIN)) {
                    let _ = main.navigate(page);
                    crate::bring_back(&app);
                }
                if let Some(w) = app.get_webview_window(LABEL) {
                    let _ = w.close();
                }
            });
            false
        })
        // links in the sign-in page that open new windows go nowhere
        .on_new_window(|_, _| tauri::webview::NewWindowResponse::Deny)
        .build();
    match built {
        Ok(w) => {
            let _ = w.set_focus();
        }
        Err(e) => eprintln!("sign-in window: {e}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const APP: &str = "https://app.zrzur.com";

    #[test]
    fn each_services_sign_in_opens_the_window() {
        for a in [
            "https://steamcommunity.com/openid/login?openid.mode=checkid_setup",
            "https://id.twitch.tv/oauth2/authorize?client_id=x&state=y",
            "https://github.com/login/oauth/authorize?client_id=x",
            "https://oauth.battle.net/authorize?client_id=x",
        ] {
            assert!(is_start(a), "{a}");
        }
    }

    #[test]
    fn any_other_address_stays_blocked() {
        for a in [
            "https://github.com/zrzur",
            "http://github.com/login/oauth/authorize",
            "https://github.com.evil.example/login/oauth/authorize",
            "https://user:pass@github.com/login/oauth/authorize",
            "https://github.com:8443/login/oauth/authorize",
            "https://evil.example/openid/login",
            "javascript:alert(1)",
            "not a url",
        ] {
            assert!(!is_start(a), "{a}");
        }
    }

    #[test]
    fn only_zrzurs_return_page_goes_back_to_the_main_window() {
        let app = Url::parse(APP).unwrap();
        let ok = format!("{APP}/connections/steam/return?state=abc&openid.mode=id_res");
        assert_eq!(
            return_page(&ok, &app).map(|u| u.to_string()),
            Some(ok.clone())
        );
        let ok = format!("{APP}/connections/battlenet/return?code=1&state=2");
        assert_eq!(
            return_page(&ok, &app).map(|u| u.to_string()),
            Some(ok.clone())
        );
        for a in [
            format!("{APP}/settings"),
            format!("{APP}/connections/steam/return/../../logout"),
            "https://evil.example/connections/steam/return".into(),
            "https://beta.zrzur.com/connections/steam/return".into(),
        ] {
            // "/../.." is resolved by the URL parser to /logout: not a return page
            assert_eq!(return_page(&a, &app), None, "{a}");
        }
    }

    #[test]
    fn the_sign_in_window_stays_on_the_services_hosts() {
        for a in [
            "https://steamcommunity.com/login/home",
            "https://login.steampowered.com/jwt/finalizelogin",
            "https://www.twitch.tv/login",
            "https://github.com/sessions/two-factor",
            "https://account.battle.net/login",
            "https://eu.battle.net/login/en/",
        ] {
            assert!(is_page(a), "{a}");
        }
        for a in [
            "https://evil.example/",
            "https://battle.net.evil.example/",
            "https://evilbattle.net/",
            "http://github.com/login",
            "https://github.com:444/login",
            "https://app.zrzur.com/settings",
        ] {
            assert!(!is_page(a), "{a}");
        }
    }
}
