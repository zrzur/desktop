//! The page bridge (`src/bridge/*.ts`, built into `gen/bridge.js`): run
//! before the page's own scripts, it gives the Zrzur page `window.native`
//! and `window.desktopConfig` as the Electron app's preload did. Its start
//! data is passed as the parameter of the function it runs in, so nothing
//! reaches a page of another origin.

use crate::config::Config;

const BUNDLE: &str = include_str!("../gen/bridge.js");

/// The system as Node names it, which the web app expects
pub fn platform() -> &'static str {
    match std::env::consts::OS {
        "windows" => "win32",
        "macos" => "darwin",
        other => other,
    }
}

pub fn script(config: &Config, origin: &str) -> String {
    let boot = serde_json::json!({
        "origin": origin,
        "config": config.snapshot(),
        "versions": {
            "webview": tauri::webview_version().unwrap_or_default(),
            "shell": format!("Tauri {}", tauri::VERSION),
            "desktop": crate::build_info::VERSION,
            "platform": platform(),
            "wayland": crate::keys::platform_name() == "linux"
                && (std::env::var("XDG_SESSION_TYPE").map(|v| v == "wayland").unwrap_or(false)
                    || std::env::var_os("WAYLAND_DISPLAY").is_some()),
        },
        "selftest": crate::commands::selftest_file().is_some(),
    });
    // `</script>` and line separators cannot end or break the script
    let boot = boot
        .to_string()
        .replace('<', "\\u003c")
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!("(function (__zrzurBoot) {{\n{BUNDLE}\n}})({boot});")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_script_carries_its_start_data_as_a_parameter() {
        let c = Config {
            language: "ar".into(),
            ..Config::default()
        };
        let s = script(&c, "https://app.zrzur.com");
        assert!(s.starts_with("(function (__zrzurBoot) {"));
        assert!(s.contains(r#""origin":"https://app.zrzur.com""#));
        assert!(s.contains(r#""language":"ar""#));
        assert!(!s.contains("__internal__"));
        // the bundle checks the origin before it adds anything
        assert!(BUNDLE.contains("location.origin"));
    }

    #[test]
    fn data_cannot_close_the_script() {
        let c = Config {
            language: "</script><script>alert(1)</script>".into(),
            ..Config::default()
        };
        let s = script(&c, "https://app.zrzur.com");
        assert!(!s.contains("</script>"));
        assert!(s.contains(r"\u003c/script>"));
    }
}
