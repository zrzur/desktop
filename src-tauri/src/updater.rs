//! Updates (was the Electron app's start-up window, `startup/*`): Tauri's
//! updater with signed update files. The public key and the feed are fixed
//! when the release is built (`ZRZUR_UPDATER_PUBKEY`, `ZRZUR_UPDATE_FEED`:
//! one feed per channel, stable or beta); a build without them never looks
//! for updates (as the Electron app, whose updater stayed off).
//!
//! As in the Electron app, the app's first page asks once at start (not
//! when started hidden): with an update it shows the download, installs it
//! and the app restarts on the new version; with none, or when the check
//! fails, the app opens as it is.

use std::sync::Mutex;
use std::time::Duration;

use serde::Serialize;
use tauri::ipc::Channel;
use tauri::{AppHandle, Manager, Runtime, State};
use tauri_plugin_updater::{Update, UpdaterExt};

const PUBKEY: Option<&str> = option_env!("ZRZUR_UPDATER_PUBKEY");
const FEED: Option<&str> = option_env!("ZRZUR_UPDATE_FEED");

#[derive(Default)]
pub struct Pending(Mutex<Option<Update>>);

fn settings() -> Option<(&'static str, url::Url)> {
    let key = PUBKEY.filter(|k| !k.trim().is_empty())?;
    let feed = url::Url::parse(FEED?)
        .ok()
        .filter(|u| u.scheme() == "https")?;
    Some((key, feed))
}

/// The updater, when this build has a key and a feed
pub fn plugin<R: Runtime>() -> Option<tauri::plugin::TauriPlugin<R, tauri_plugin_updater::Config>> {
    let (key, _) = settings()?;
    Some(tauri_plugin_updater::Builder::new().pubkey(key).build())
}

#[derive(Serialize)]
pub struct Found {
    version: String,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", rename_all = "camelCase")]
pub enum Progress {
    Downloading { received: u64, total: Option<u64> },
    Installing,
}

/// Is there a newer version? `None`: no, or no updates in this build, or the
/// check failed (the app opens as it is)
#[tauri::command]
pub async fn update_check(
    app: AppHandle,
    pending: State<'_, Pending>,
) -> Result<Option<Found>, String> {
    let Some((_, feed)) = settings() else {
        return Ok(None);
    };
    if crate::window::starts_hidden(&app.state::<crate::Shared>().config.lock().unwrap()) {
        return Ok(None);
    }
    let updater = app
        .updater_builder()
        .endpoints(vec![feed])
        .map_err(|e| e.to_string())?
        .timeout(Duration::from_secs(10))
        .build()
        .map_err(|e| e.to_string())?;
    match updater.check().await {
        Ok(Some(update)) => {
            let found = Found {
                version: update.version.clone(),
            };
            log::info!("update {} found", update.version);
            *pending.0.lock().unwrap() = Some(update);
            Ok(Some(found))
        }
        Ok(None) => Ok(None),
        Err(e) => {
            log::warn!("update check failed: {e}");
            Ok(None)
        }
    }
}

/// Downloads and installs the update found, then restarts into it
#[tauri::command]
pub async fn update_install(
    app: AppHandle,
    pending: State<'_, Pending>,
    progress: Channel<Progress>,
) -> Result<(), String> {
    let Some(update) = pending.0.lock().unwrap().take() else {
        return Err("no update".into());
    };
    let mut received = 0u64;
    let on_chunk = progress.clone();
    update
        .download_and_install(
            |chunk, total| {
                received += chunk as u64;
                let _ = on_chunk.send(Progress::Downloading { received, total });
            },
            || {
                let _ = progress.send(Progress::Installing);
            },
        )
        .await
        .map_err(|e| {
            log::error!("update failed: {e}");
            e.to_string()
        })?;
    app.state::<crate::Shared>()
        .quitting
        .store(true, std::sync::atomic::Ordering::Relaxed);
    app.restart();
}
