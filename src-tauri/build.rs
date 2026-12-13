//! Build step: the commands the page may call (and nothing else), the
//! build's version, commit and tag (as `scripts/release-info.mjs` gives them
//! to the Electron build), and the page bridge built from TypeScript.

use std::path::Path;
use std::process::Command;

/// Every command of the app. `capabilities/` and the capability made at
/// start-up (main.rs) say which window and which page may call which.
pub const COMMANDS: &[&str] = &[
    "config_get",
    "config_set",
    "autostart_get",
    "autostart_set",
    "window_minimise",
    "window_maximise",
    "window_zoom",
    "window_drag",
    "window_close",
    "window_focus",
    "window_open",
    "browser_show",
    "browser_hide",
    "browser_close",
    "browser_go",
    "call_attention",
    "set_badge_count",
    "relaunch",
    "notify",
    "notify_close",
    "screen_sources",
    "screen_start",
    "screen_rate",
    "screen_stop",
    "sound_start",
    "sound_stop",
    "keys_status",
    "keys_set",
    "keys_feed",
    "keys_clear",
    "keys_ask_permission",
    "activity",
    "overlay",
    "overlay_action",
    "update_check",
    "update_install",
    "selftest_report",
];

fn git(args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .current_dir("..")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .unwrap_or_default()
}

fn env(name: &str) -> String {
    println!("cargo:rerun-if-env-changed={name}");
    let v = std::env::var(name).unwrap_or_default().trim().to_string();
    // Docker builds pass a placeholder through when nothing was provided
    if v.starts_with("__") {
        String::new()
    } else {
        v
    }
}

fn release_info() {
    println!("cargo:rerun-if-changed=../RELEASE.json");
    println!("cargo:rerun-if-changed=../.git/HEAD");
    let version = std::fs::read_to_string("../RELEASE.json")
        .ok()
        .and_then(|t| {
            let v: serde_json::Value = serde_json::from_str(&t).ok()?;
            v.get("version")?.as_str().map(str::to_string)
        })
        .unwrap_or_else(|| "0.0.0-unknown".into());
    let mut commit = env("ZRZUR_GIT_COMMIT");
    if commit.is_empty() {
        commit = env("GITHUB_SHA");
    }
    if commit.is_empty() {
        commit = git(&["rev-parse", "HEAD"]);
    }
    let mut tag = env("ZRZUR_GIT_TAG");
    if tag.is_empty() && env("GITHUB_REF_TYPE") == "tag" {
        tag = env("GITHUB_REF_NAME");
    }
    if tag.is_empty() {
        tag = git(&[
            "describe",
            "--tags",
            "--exact-match",
            "--match",
            "v[0-9]*",
            "HEAD",
        ]);
    }
    println!("cargo:rustc-env=ZRZUR_BUILD_VERSION={version}");
    println!(
        "cargo:rustc-env=ZRZUR_BUILD_COMMIT={}",
        commit.to_lowercase()
    );
    println!("cargo:rustc-env=ZRZUR_BUILD_TAG={tag}");
    // the app's address and the updater's key, both fixed at build time
    env("ZRZUR_DESKTOP_URL");
    env("ZRZUR_UPDATER_PUBKEY");
    env("ZRZUR_UPDATE_FEED");
}

fn main() {
    release_info();
    // a preview build: its own name, settings and ids (src/identity.rs)
    println!("cargo:rustc-check-cfg=cfg(zrzur_preview)");
    if env("ZRZUR_PREVIEW") == "1" {
        println!("cargo:rustc-cfg=zrzur_preview");
    }
    // the page bridge (src/bridge/*.ts) is built by `pnpm run bridge`;
    // a build without it would give the page no `window.native`
    let bridge = Path::new("gen/bridge.js");
    println!("cargo:rerun-if-changed=gen/bridge.js");
    if !bridge.exists() {
        panic!("src-tauri/gen/bridge.js is missing: run `pnpm run bridge` first");
    }
    tauri_build::try_build(
        tauri_build::Attributes::new()
            .app_manifest(tauri_build::AppManifest::new().commands(COMMANDS)),
    )
    .expect("tauri build");
}
