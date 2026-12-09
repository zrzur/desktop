//! `zrzur://` links (was `src/native/deepLink.ts`): a public Zrzur site
//! (discover.zrzur.com, designs.zrzur.com) opens the app on the server or
//! design the person chose, e.g. `zrzur://discover/rabea?join=1` opens
//! `/discover/rabea?join=1`. Zrzur Voice opens
//! `zrzur://voice-sign-in?code=…` to be signed in with this app's account.
//!
//! Only these sections can be opened; anything else is ignored, so a link
//! can never point the window at another site. The deep-link plugin hands
//! the links over (start arguments, a second start, macOS' open-url).

use url::Url;

const SECTIONS: [&str; 7] = [
    "discover",
    "designs",
    "invite",
    "server",
    "channel",
    "bot",
    "voice-sign-in",
];
const SAFE_QUERY: [&str; 3] = ["join", "use", "hl"];

fn safe_segment(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

fn handoff_code(s: &str) -> bool {
    s.len() == 24
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-')
}

/// The app path a link stands for, or None if it is not one of ours
pub fn app_path(link: &str, scheme: &str) -> Option<String> {
    // "..", "%2F" and the like never belong in one of these links
    if link.contains("..") || link.contains('%') {
        return None;
    }
    let url = Url::parse(link).ok()?;
    if url.scheme() != scheme || !url.username().is_empty() || url.password().is_some() {
        return None;
    }
    // zrzur://discover/rabea: host "discover", path "/rabea"
    let mut segments: Vec<&str> = Vec::new();
    if let Some(h) = url.host_str() {
        if !h.is_empty() {
            segments.push(h);
        }
    }
    segments.extend(url.path().split('/').filter(|s| !s.is_empty()));
    if segments.is_empty() || !SECTIONS.contains(&segments[0]) || segments.len() > 4 {
        return None;
    }
    if !segments.iter().all(|s| safe_segment(s)) {
        return None;
    }
    let mut query: Vec<(String, String)> = Vec::new();
    if segments[0] == "voice-sign-in" {
        let code = url
            .query_pairs()
            .find(|(k, _)| k == "code")
            .map(|(_, v)| v.to_string())
            .unwrap_or_default();
        if segments.len() != 1 || !handoff_code(&code) {
            return None;
        }
        query.push(("code".into(), code));
    } else {
        for (k, v) in url.query_pairs() {
            if SAFE_QUERY.contains(&k.as_ref()) && safe_segment(&v) {
                query.retain(|(qk, _)| qk != k.as_ref());
                query.push((k.to_string(), v.to_string()));
            }
        }
    }
    let search = query
        .iter()
        .map(|(k, v)| format!("{k}={v}"))
        .collect::<Vec<_>>()
        .join("&");
    Some(format!(
        "/{}{}",
        segments.join("/"),
        if search.is_empty() {
            String::new()
        } else {
            format!("?{search}")
        }
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    const Z: &str = "zrzur";

    #[test]
    fn a_discover_link_opens_that_server_ready_to_join() {
        assert_eq!(
            app_path("zrzur://discover/rabea?join=1", Z).as_deref(),
            Some("/discover/rabea?join=1")
        );
    }

    #[test]
    fn a_designs_link_opens_that_design() {
        assert_eq!(
            app_path("zrzur://designs/look-night-glow", Z).as_deref(),
            Some("/designs/look-night-glow")
        );
    }

    #[test]
    fn other_sections_sites_and_odd_characters_are_ignored() {
        for link in [
            "zrzur://settings/account",
            "https://discover.zrzur.com/rabea",
            "zrzur://discover/../../etc",
            "zrzur://discover/a%2Fb",
            "zrzur://user:pass@discover/rabea",
            "zrzur:javascript:alert(1)",
            "not a link",
        ] {
            assert_eq!(app_path(link, Z), None, "{link}");
        }
    }

    #[test]
    fn unknown_query_parameters_are_dropped() {
        assert_eq!(
            app_path("zrzur://discover/rabea?join=1&next=https://x.test", Z).as_deref(),
            Some("/discover/rabea?join=1")
        );
    }

    #[test]
    fn beta_builds_use_their_own_scheme_only() {
        assert_eq!(
            app_path("zrzur-beta://discover/rabea", "zrzur-beta").as_deref(),
            Some("/discover/rabea")
        );
        assert_eq!(app_path("zrzur://discover/rabea", "zrzur-beta"), None);
        assert_eq!(app_path("zrzur-beta://discover/rabea", Z), None);
    }

    #[test]
    fn voice_sign_in_opens_the_allow_page_with_its_code() {
        assert_eq!(
            app_path("zrzur://voice-sign-in?code=AbCdEfGhIjKlMnOpQrSt_-12", Z).as_deref(),
            Some("/voice-sign-in?code=AbCdEfGhIjKlMnOpQrSt_-12")
        );
    }

    #[test]
    fn a_sign_in_without_a_proper_code_or_with_more_is_ignored() {
        for link in [
            "zrzur://voice-sign-in",
            "zrzur://voice-sign-in?code=short",
            "zrzur://voice-sign-in/extra?code=AbCdEfGhIjKlMnOpQrSt_-12",
            "zrzur://voice-sign-in?code=AbCdEfGhIjKlMnOpQrSt_-12x",
        ] {
            assert_eq!(app_path(link, Z), None, "{link}");
        }
        assert_eq!(
            app_path("zrzur://discover/rabea?code=AbCdEfGhIjKlMnOpQrSt_-12", Z).as_deref(),
            Some("/discover/rabea")
        );
    }
}
