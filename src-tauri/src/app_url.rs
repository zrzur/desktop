//! The address of the Zrzur web app this build shows (was
//! `src/native/applicationUrl.ts`). Release builds carry it from build time
//! (`ZRZUR_DESKTOP_URL`, default `https://app.zrzur.com`); only a
//! development build may be pointed elsewhere (`--force-server <url>` or
//! `ZRZUR_DESKTOP_URL` at run time), so an installed app never hands its
//! bridge to a page someone else chose.

use url::Url;

/// The address built into this build
pub const BUILT_IN: &str = match option_env!("ZRZUR_DESKTOP_URL") {
    Some(u) => u,
    None => "https://app.zrzur.com/",
};

const UPSTREAM: [&str; 4] = [
    "stoat.chat",
    "stoatusercontent.com",
    "revolt.chat",
    "revoltusercontent.com",
];

/// Where an address comes from, strongest first
#[derive(Default)]
pub struct Sources<'a> {
    pub packaged: bool,
    pub command_line: Option<&'a str>,
    pub environment: Option<&'a str>,
    pub bundled: Option<&'a str>,
}

/// The app's address, or why there is none
pub fn resolve(s: &Sources) -> Result<Url, String> {
    let configured = s
        .command_line
        .filter(|v| !v.is_empty())
        .or(s.environment.filter(|v| !v.is_empty()))
        .or(s.bundled.filter(|v| !v.is_empty()));
    if configured.is_none() && s.packaged {
        return Err(
            "This Zrzur installer has no application URL. Install a configured release.".into(),
        );
    }
    let url = Url::parse(configured.unwrap_or("http://127.0.0.1:5173")).map_err(|_| {
        "Zrzur requires an HTTP(S) application URL without credentials.".to_string()
    })?;
    if !matches!(url.scheme(), "http" | "https")
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("Zrzur requires an HTTP(S) application URL without credentials.".into());
    }
    let host = url
        .host_str()
        .unwrap_or("")
        .trim_end_matches('.')
        .to_ascii_lowercase();
    if UPSTREAM
        .iter()
        .any(|d| host == *d || host.ends_with(&format!(".{d}")))
    {
        return Err("Upstream application servers are not a Zrzur deployment.".into());
    }
    let loopback = matches!(host.as_str(), "localhost" | "127.0.0.1" | "[::1]");
    if s.packaged && url.scheme() != "https" && !(loopback && s.command_line.is_some()) {
        return Err("Packaged Zrzur requires HTTPS; loopback is allowed only through an explicit development override.".into());
    }
    Ok(url)
}

/// This run's address: the built-in one, or in a development build an
/// override from the command line or the environment
pub fn current() -> Url {
    let args: Vec<String> = std::env::args().collect();
    let forced = args
        .iter()
        .position(|a| a == "--force-server")
        .and_then(|i| args.get(i + 1).cloned());
    let env = std::env::var("ZRZUR_DESKTOP_URL").ok();
    let dev = cfg!(debug_assertions);
    let sources = Sources {
        packaged: !dev,
        command_line: if dev { forced.as_deref() } else { None },
        environment: if dev { env.as_deref() } else { None },
        bundled: Some(BUILT_IN),
    };
    resolve(&sources).unwrap_or_else(|e| panic!("{e}"))
}

/// The link scheme this build answers: `zrzur-beta` for the beta site
pub fn link_scheme(app: &Url) -> &'static str {
    crate::identity::link_scheme(app.host_str().unwrap_or("").starts_with("beta."))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn development_alone_defaults_to_loopback() {
        assert_eq!(
            resolve(&Sources::default()).unwrap().as_str(),
            "http://127.0.0.1:5173/"
        );
        let err = resolve(&Sources {
            packaged: true,
            ..Default::default()
        })
        .unwrap_err();
        assert!(err.contains("no application URL"));
    }

    #[test]
    fn the_configured_public_url_is_used_by_packaged_apps() {
        let s = Sources {
            packaged: true,
            bundled: Some("https://app.example.test"),
            ..Default::default()
        };
        assert_eq!(resolve(&s).unwrap().as_str(), "https://app.example.test/");
    }

    #[test]
    fn an_explicit_loopback_override_remains_available() {
        let s = Sources {
            packaged: true,
            command_line: Some("http://127.0.0.1:14707"),
            ..Default::default()
        };
        assert_eq!(resolve(&s).unwrap().as_str(), "http://127.0.0.1:14707/");
        let s = Sources {
            packaged: true,
            bundled: Some("http://127.0.0.1:14707"),
            ..Default::default()
        };
        assert!(resolve(&s).unwrap_err().contains("requires HTTPS"));
    }

    #[test]
    fn production_rejects_insecure_credentials_and_upstream() {
        for bundled in [
            "http://app.example.test",
            "file:///local",
            "https://user:pass@app.example.test",
            "https://app.stoat.chat",
            "https://revolt.chat",
            "https://app.stoat.chat./",
        ] {
            let s = Sources {
                packaged: true,
                bundled: Some(bundled),
                ..Default::default()
            };
            assert!(resolve(&s).is_err(), "{bundled}");
        }
    }

    #[test]
    fn explicit_overrides_win_over_the_built_in_address() {
        let s = Sources {
            packaged: true,
            command_line: Some("https://override.example.test"),
            environment: Some("https://env.example.test"),
            bundled: Some("https://app.example.test"),
        };
        assert_eq!(
            resolve(&s).unwrap().as_str(),
            "https://override.example.test/"
        );
        let s = Sources {
            packaged: true,
            environment: Some("https://env.example.test"),
            bundled: Some("https://app.example.test"),
            ..Default::default()
        };
        assert_eq!(resolve(&s).unwrap().as_str(), "https://env.example.test/");
    }

    // a preview build answers its own scheme only (identity.rs)
    #[test]
    #[cfg(not(zrzur_preview))]
    fn beta_builds_answer_their_own_scheme() {
        assert_eq!(
            link_scheme(&Url::parse("https://beta.zrzur.com").unwrap()),
            "zrzur-beta"
        );
        assert_eq!(
            link_scheme(&Url::parse("https://app.zrzur.com").unwrap()),
            "zrzur"
        );
    }

    #[test]
    fn the_built_in_address_is_valid_for_a_release() {
        let s = Sources {
            packaged: true,
            bundled: Some(BUILT_IN),
            ..Default::default()
        };
        assert!(resolve(&s).is_ok());
    }
}
