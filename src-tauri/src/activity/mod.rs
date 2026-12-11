//! Rich presence on the desktop: what the person is doing right now (was
//! `src/native/activity/index.ts`).
//!
//! Three ways in, all on this computer only:
//! 1. Programs that are running, matched against `detectable.json` and the
//!    programs the person added (a scan every 15 seconds).
//! 2. Apps and games over the local RPC: named pipes `zrzur-ipc-0..9`
//!    (Windows) or sockets of that name in the runtime folder (macOS,
//!    Linux), speaking the common presence protocol (`protocol.rs`). As an
//!    opt-in, also the common `discord-ipc-N` name, only while that other
//!    app is not running (legal RP-06).
//! 3. The Zrzur browser extension over a WebSocket on 127.0.0.1, after
//!    pairing with a code shown in settings (`websocket.rs`).
//!
//! Nothing runs unless the person shares their activity (the page says so).
//! The page sends what is here to the server; this module never talks to
//! the network. Nothing is written about what ran when: stored are only the
//! person's choices (entries turned off or renamed, programs added, apps
//! blocked, the paired extension), in `zrzur-activity.json` next to the
//! app's settings, the file and format the Electron app used.

mod detection;
mod processes;
mod protocol;
mod websocket;

use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};
use serde_json::{json, Map, Value};
use tauri::async_runtime::{spawn, spawn_blocking, JoinHandle};
use tauri::{AppHandle, Manager};
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWrite, AsyncWriteExt};
use tokio::sync::mpsc::{unbounded_channel, UnboundedSender};

use detection::{
    desktop_activity, detect, is_off, names_needing_path, next_override, other_chat_app_running,
    steam_app_of, user_entry, with_list_picture, DataActivity, Detectable, Detected, Overrides,
    Platform, Process,
};
use protocol::{encode_frame, join_dispatch, now_iso, Change, Connection, FrameReader, SECRET_MAX};
use websocket::{
    close_frame, code_matches, encode_ws, handshake, new_pairing_code, origin_allowed,
    site_activity, text_frame, Handshake, Message, WsReader,
};

const SCAN_EVERY: Duration = Duration::from_secs(15);
const PIPE_COUNT: usize = 10;
const MAX_CONNECTIONS: usize = 16;
/// Ports tried for the extension, in order
pub const EXTENSION_PORTS: [u16; 3] = [48653, 48654, 48655];
const PAIRING_FOR: Duration = Duration::from_secs(5 * 60);
/// Wrong codes before the shown code is dropped
const PAIRING_TRIES: u32 = 5;
const EXTENSION_ID: &str = "zrzur-browser-extension";
const EXTENSION_NAME: &str = "Zrzur browser extension";

pub(crate) const LIST_JSON: &str = include_str!("detectable.json");

/// Zrzur's own list of programs
pub fn shipped_list() -> &'static [Detectable] {
    static LIST: OnceLock<Vec<Detectable>> = OnceLock::new();
    LIST.get_or_init(|| serde_json::from_str(LIST_JSON).expect("detectable.json"))
}

/* The person's choices */

/// An app that reported once. `decided` false: held until Show or Block.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct SeenApp {
    id: String,
    name: String,
    #[serde(default)]
    blocked: bool,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    decided: Option<bool>,
    /// The program behind it, when the system said
    #[serde(default, skip_serializing_if = "Option::is_none")]
    path: Option<String>,
}

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct Settings {
    detection: bool,
    overrides: Overrides,
    added: Vec<Detectable>,
    apps: Vec<SeenApp>,
    discord_compat: bool,
    paired_origins: Vec<String>,
    /// Keys of the file this version does not know, kept as they were
    #[serde(flatten)]
    other: Map<String, Value>,
}

impl Default for Settings {
    fn default() -> Self {
        Settings {
            detection: true,
            overrides: Overrides::new(),
            added: Vec::new(),
            apps: Vec::new(),
            discord_compat: false,
            paired_origins: Vec::new(),
            other: Map::new(),
        }
    }
}

fn settings_path() -> Option<PathBuf> {
    Some(crate::config::path()?.parent()?.join("zrzur-activity.json"))
}

impl Settings {
    /// Each key on its own: one of the wrong type gives its default only
    fn parse(bytes: &[u8]) -> Self {
        let mut s = Settings::default();
        let Ok(Value::Object(mut map)) = serde_json::from_slice::<Value>(bytes) else {
            return s;
        };
        fn take<T: serde::de::DeserializeOwned>(
            map: &mut Map<String, Value>,
            key: &str,
            into: &mut T,
        ) {
            if let Some(v) = map.remove(key) {
                if let Ok(v) = serde_json::from_value(v) {
                    *into = v;
                }
            }
        }
        take(&mut map, "detection", &mut s.detection);
        take(&mut map, "overrides", &mut s.overrides);
        take(&mut map, "added", &mut s.added);
        take(&mut map, "apps", &mut s.apps);
        take(&mut map, "discordCompat", &mut s.discord_compat);
        take(&mut map, "pairedOrigins", &mut s.paired_origins);
        // only the person's own programs may be "added"
        s.added.retain(|e| e.is_user());
        s.other = map;
        s
    }

    fn load() -> Self {
        settings_path()
            .and_then(|p| std::fs::read(p).ok())
            .map(|b| Settings::parse(&b))
            .unwrap_or_default()
    }

    fn save(&self) {
        let Some(path) = settings_path() else { return };
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let Ok(text) = serde_json::to_vec_pretty(self) else {
            return;
        };
        let tmp = path.with_extension("json.tmp");
        if std::fs::write(&tmp, text).is_ok() {
            let _ = std::fs::rename(&tmp, &path);
        }
    }
}

/// Keep the list of apps: blocked ones always stay, the others up to 50
fn keep_apps(apps: Vec<SeenApp>) -> Vec<SeenApp> {
    let others = apps.iter().filter(|a| !a.blocked).count();
    let mut skip = others.saturating_sub(50);
    apps.into_iter()
        .filter(|a| {
            if a.blocked || skip == 0 {
                return true;
            }
            skip -= 1;
            false
        })
        .collect()
}

/// The opt-in common-name pipe: open only while the person shares, wants
/// it, and the other chat app is not running; when that app starts, even
/// after Zrzur, close at once, and open again only after it is gone
#[derive(Debug, PartialEq, Eq)]
enum CompatStep {
    Open,
    Close,
    Keep,
}

fn compat_step(sharing: bool, wanted: bool, other_running: bool, open: bool) -> CompatStep {
    let should = sharing && wanted && !other_running;
    match (should, open) {
        (true, false) => CompatStep::Open,
        (false, true) => CompatStep::Close,
        _ => CompatStep::Keep,
    }
}

/// Whether a left-over socket file may be removed before listening: only
/// Zrzur's own name, and only when nobody answers on it
#[cfg_attr(windows, allow(dead_code))]
fn may_remove_socket_file(name: &str, answering: bool) -> bool {
    name.starts_with("zrzur-ipc-") && !answering
}

/* State while the app runs (never stored) */

struct Source {
    key: u64,
    app_id: String,
    app_name: String,
    pid: Option<u32>,
    activity: DataActivity,
    /// Id in Zrzur's list when the program is on it (for invites)
    game_id: Option<String>,
}

struct Listener {
    task: JoinHandle<()>,
    path: String,
}

struct Conn {
    task: Option<JoinHandle<()>>,
    compat: bool,
    /// Frames to write to the app (RPC connections only)
    tx: Option<UnboundedSender<Vec<u8>>>,
    /// The id the app gave in its handshake
    client_id: Option<String>,
    /// The app listens for `ACTIVITY_JOIN`
    join_listener: bool,
    /// The join secret the app set; never sent anywhere unless the person
    /// accepts a request or sends an invite (the page asks for it then)
    secret: Option<String>,
}

/// A join secret for a game that was just started: handed over when the
/// game connects and listens, at most `PENDING_JOIN_FOR` later
struct PendingJoin {
    app_id: String,
    secret: String,
    since: Instant,
}

/// How long a started game has to connect and take its join secret
const PENDING_JOIN_FOR: Duration = Duration::from_secs(120);

struct Inner {
    settings: Settings,
    sharing: bool,
    running: Vec<Process>,
    path_cache: HashMap<u32, Option<String>>,
    detected: Option<(Detected, String)>,
    /// Activities from apps right now, newest last
    sources: Vec<Source>,
    tick: Option<JoinHandle<()>>,
    own: Option<Listener>,
    compat: Option<Listener>,
    ws: Option<(JoinHandle<()>, u16)>,
    conns: HashMap<u64, Conn>,
    pairing: Option<(String, Instant)>,
    pairing_misses: u32,
    last_sent: String,
    icon_cache: HashMap<String, Option<String>>,
    pending_joins: Vec<PendingJoin>,
}

pub struct Activity {
    app: AppHandle,
    inner: Mutex<Inner>,
    next_key: AtomicU64,
}

fn platform() -> Platform {
    Platform::this()
}

impl Activity {
    pub fn new(app: AppHandle) -> Arc<Self> {
        Arc::new(Activity {
            app,
            inner: Mutex::new(Inner {
                settings: Settings::load(),
                sharing: false,
                running: Vec::new(),
                path_cache: HashMap::new(),
                detected: None,
                sources: Vec::new(),
                tick: None,
                own: None,
                compat: None,
                ws: None,
                conns: HashMap::new(),
                pairing: None,
                pairing_misses: 0,
                last_sent: String::new(),
                icon_cache: HashMap::new(),
                pending_joins: Vec::new(),
            }),
            next_key: AtomicU64::new(1),
        })
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn key(&self) -> u64 {
        self.next_key.fetch_add(1, Ordering::Relaxed)
    }

    /* To the page */

    fn page(&self, call: &str, value: &Value) {
        if let Some(w) = crate::window::main_window(&self.app) {
            let _ = w.eval(format!(
                "window.__zrzurActivity&&window.__zrzurActivity.{call}({value})"
            ));
        }
    }

    /// The activity changed: the page sends it to the server
    fn notify(&self, inner: &mut Inner) {
        let update = current(inner);
        let text = update.to_string();
        if text == inner.last_sent {
            return;
        }
        inner.last_sent = text;
        self.page("update", &update);
    }

    fn send_state(&self, inner: &Inner) {
        self.page("state", &state(inner));
    }

    /* Programs running */

    /// The process list with the paths an entry needs (Windows asks for
    /// those alone, and once per process)
    fn gather(self: &Arc<Self>) -> Vec<Process> {
        let mut running = processes::list();
        if platform() == Platform::Win {
            let want = names_needing_path(&list(&self.lock().settings), platform());
            let ask: Vec<u32> = {
                let inner = self.lock();
                running
                    .iter()
                    .filter(|p| want.contains(&p.name.to_lowercase()))
                    .filter(|p| !inner.path_cache.contains_key(&p.pid))
                    .map(|p| p.pid)
                    .collect()
            };
            let found: Vec<(u32, Option<String>)> = ask
                .into_iter()
                .map(|pid| (pid, processes::path_of(pid)))
                .collect();
            let mut inner = self.lock();
            inner.path_cache.extend(found);
            // forget processes that are gone
            let alive: HashSet<u32> = running.iter().map(|p| p.pid).collect();
            inner.path_cache.retain(|pid, _| alive.contains(pid));
            for p in &mut running {
                p.path = inner.path_cache.get(&p.pid).cloned().flatten();
            }
        }
        running
    }

    async fn scan(self: &Arc<Self>) {
        {
            let inner = self.lock();
            if !inner.sharing || !inner.settings.detection {
                return;
            }
        }
        let me = self.clone();
        let Ok(running) = spawn_blocking(move || me.gather()).await else {
            return;
        };
        let mut inner = self.lock();
        if !inner.sharing || !inner.settings.detection {
            return;
        }
        let found = detect(
            &running,
            &list(&inner.settings),
            &inner.settings.overrides,
            platform(),
        );
        inner.running = running;
        inner.detected = match (found, inner.detected.take()) {
            (None, _) => None,
            (Some(f), Some((before, since)))
                if before.entry.id == f.entry.id && before.pid == f.pid =>
            {
                Some((f, since))
            }
            (Some(f), _) => Some((f, now_iso())),
        };
        self.notify(&mut inner);
    }

    fn start_ticking(self: &Arc<Self>, inner: &mut Inner) {
        if inner.tick.is_some() {
            return;
        }
        let me = self.clone();
        inner.tick = Some(spawn(async move {
            loop {
                me.scan().await;
                me.refresh_compat().await;
                tokio::time::sleep(SCAN_EVERY).await;
            }
        }));
    }

    fn stop_scanning(&self, inner: &mut Inner) {
        inner.detected = None;
        inner.running.clear();
        inner.path_cache.clear();
    }

    /* The local RPC */

    fn app_name(&self, inner: &Inner, client_id: &str, pid: Option<u32>) -> String {
        if let Some(known) = inner.settings.apps.iter().find(|a| a.id == client_id) {
            return known.name.clone();
        }
        // the program behind it, when it is on the list
        if let Some(p) = pid.and_then(|pid| inner.running.iter().find(|p| p.pid == pid)) {
            if let Some(found) = detect(
                std::slice::from_ref(p),
                &list(&inner.settings),
                &Overrides::new(),
                platform(),
            ) {
                return found.entry.name;
            }
            let lower = p.name.to_lowercase();
            return match lower.strip_suffix(".exe") {
                Some(_) => p.name[..p.name.len() - 4].to_string(),
                None => p.name.clone(),
            };
        }
        client_id.to_string()
    }

    fn program_path(inner: &Inner, pid: Option<u32>) -> Option<String> {
        let pid = pid?;
        inner
            .running
            .iter()
            .find(|p| p.pid == pid)
            .and_then(|p| p.path.clone())
            .or_else(|| inner.path_cache.get(&pid).cloned().flatten())
    }

    /// The list entry behind a pid, when it is on Zrzur's own list and keeps
    /// its own name (a renamed one lends no picture: it would say what it is)
    fn list_entry_of(inner: &Inner, pid: Option<u32>) -> Option<Detectable> {
        let p = inner.running.iter().find(|p| Some(p.pid) == pid)?;
        let found = detect(
            std::slice::from_ref(p),
            shipped_list(),
            &Overrides::new(),
            platform(),
        )?;
        let renamed = inner
            .settings
            .overrides
            .get(&found.entry.id)
            .is_some_and(|o| o.name.is_some());
        (!renamed).then_some(found.entry)
    }

    /// Whether a pid is a program on Zrzur's own list (shown without asking)
    fn shipped_program(inner: &Inner, pid: Option<u32>) -> bool {
        inner
            .running
            .iter()
            .find(|p| Some(p.pid) == pid)
            .is_some_and(|p| {
                detect(
                    std::slice::from_ref(p),
                    shipped_list(),
                    &Overrides::new(),
                    platform(),
                )
                .is_some()
            })
    }

    /// Note an app the first time it reports. A new app is held: nothing it
    /// sends is shown until the person picks Show or Block (legal RP-03).
    /// Programs on Zrzur's own list and the paired browser extension are
    /// shown without asking.
    fn remember(&self, inner: &mut Inner, id: &str, name: &str, path: Option<String>, allow: bool) {
        if inner.settings.apps.iter().any(|a| a.id == id) {
            return;
        }
        let mut apps = std::mem::take(&mut inner.settings.apps);
        apps.push(SeenApp {
            id: id.into(),
            name: name.into(),
            blocked: false,
            decided: Some(allow),
            path,
        });
        inner.settings.apps = keep_apps(apps);
        inner.settings.save();
        self.send_state(inner);
        if !allow {
            ask(&self.app, id, name);
        }
    }

    fn drop_source(&self, inner: &mut Inner, key: u64) {
        let before = inner.sources.len();
        inner.sources.retain(|s| s.key != key);
        if inner.sources.len() != before {
            self.notify(inner);
        }
    }

    fn on_app_activity(
        &self,
        key: u64,
        client_id: &str,
        pid: Option<u32>,
        activity: Option<DataActivity>,
    ) {
        let mut inner = self.lock();
        let shown_name = self.app_name(&inner, client_id, pid);
        let path = Self::program_path(&inner, pid);
        let allow = Self::shipped_program(&inner, pid);
        self.remember(&mut inner, client_id, &shown_name, path, allow);
        let Some(activity) = activity else {
            self.drop_source(&mut inner, key);
            return;
        };
        let entry = Self::list_entry_of(&inner, pid);
        let game_id = entry
            .as_ref()
            .filter(|e| e.category == "game" && !e.is_user())
            .map(|e| e.id.clone());
        let activity = with_list_picture(
            DataActivity {
                name: activity.name.clone().or_else(|| Some(shown_name.clone())),
                // the app's own id: Trust & Safety can stop an app by it
                application_id: Some(client_id.to_string()),
                ..activity
            },
            entry.as_ref(),
        );
        inner.sources.retain(|s| s.key != key);
        inner.sources.push(Source {
            key,
            app_id: client_id.into(),
            app_name: shown_name,
            pid,
            activity,
            game_id,
        });
        self.notify(&mut inner);
    }

    /// A connection may come in (at most `MAX_CONNECTIONS` at once); its key
    fn admit(&self, compat: bool) -> Option<u64> {
        let mut inner = self.lock();
        if inner.conns.len() >= MAX_CONNECTIONS {
            return None;
        }
        let key = self.key();
        inner.conns.insert(
            key,
            Conn {
                task: None,
                compat,
                tx: None,
                client_id: None,
                join_listener: false,
                secret: None,
            },
        );
        Some(key)
    }

    fn started(&self, key: u64, task: JoinHandle<()>) {
        if let Some(c) = self.lock().conns.get_mut(&key) {
            c.task = Some(task);
        }
    }

    fn gone(&self, key: u64) {
        let mut inner = self.lock();
        if inner.conns.remove(&key).is_some() {
            self.drop_source(&mut inner, key);
        }
    }

    fn accept_rpc<S>(self: &Arc<Self>, stream: S, compat: bool)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        let Some(key) = self.admit(compat) else {
            return;
        };
        let me = self.clone();
        let task = spawn(async move { me.serve_rpc(key, stream, compat).await });
        self.started(key, task);
    }

    async fn serve_rpc<S>(self: Arc<Self>, key: u64, stream: S, compat: bool)
    where
        S: AsyncRead + AsyncWrite + Unpin + Send + 'static,
    {
        // the writer is its own task, so a join secret can reach the game
        // while this side waits for the game to speak
        let (mut read, mut write) = tokio::io::split(stream);
        let (tx, mut rx) = unbounded_channel::<Vec<u8>>();
        if let Some(c) = self.lock().conns.get_mut(&key) {
            c.tx = Some(tx.clone());
        }
        let writer = spawn(async move {
            while let Some(bytes) = rx.recv().await {
                if write.write_all(&bytes).await.is_err() {
                    break;
                }
            }
            let _ = write.flush().await;
            let _ = write.shutdown().await;
        });
        let mut reader = FrameReader::default();
        let mut connection = Connection::new(compat);
        let mut buf = vec![0u8; 16 * 1024];
        'read: loop {
            let n = match read.read(&mut buf).await {
                Ok(0) | Err(_) => break,
                Ok(n) => n,
            };
            // anything that is not the protocol ends the connection
            let Ok(frames) = reader.push(&buf[..n]) else {
                break;
            };
            for frame in frames {
                let step = connection.receive(&frame);
                for out in &step.send {
                    if tx.send(encode_frame(out.op, &out.data)).is_err() {
                        break 'read;
                    }
                }
                for change in step.changes {
                    match change {
                        Change::Ready { client_id } => self.on_ready(key, client_id),
                        Change::Activity {
                            client_id,
                            pid,
                            activity,
                            secret,
                        } => {
                            self.keep_secret(key, secret);
                            self.on_app_activity(key, &client_id, pid, activity.map(|a| *a));
                        }
                        Change::JoinListener { on } => self.on_join_listener(key, on),
                        Change::Close => {}
                    }
                }
                if step.close {
                    tokio::time::sleep(Duration::from_millis(200)).await;
                    break 'read;
                }
            }
        }
        drop(tx);
        self.gone(key);
        let _ = writer.await;
    }

    fn on_ready(&self, key: u64, client_id: String) {
        if let Some(c) = self.lock().conns.get_mut(&key) {
            c.client_id = Some(client_id);
        }
    }

    fn keep_secret(&self, key: u64, secret: Option<String>) {
        if let Some(c) = self.lock().conns.get_mut(&key) {
            c.secret = secret;
        }
    }

    /// A game listens for joins: a secret waiting for it is handed over
    fn on_join_listener(&self, key: u64, on: bool) {
        let mut inner = self.lock();
        let Some(app_id) = inner.conns.get_mut(&key).and_then(|c| {
            c.join_listener = on;
            c.client_id.clone()
        }) else {
            return;
        };
        if !on {
            return;
        }
        inner
            .pending_joins
            .retain(|p| p.since.elapsed() < PENDING_JOIN_FOR);
        if let Some(at) = inner.pending_joins.iter().position(|p| p.app_id == app_id) {
            let pending = inner.pending_joins.remove(at);
            if let Some(tx) = inner.conns.get(&key).and_then(|c| c.tx.clone()) {
                let frame = join_dispatch(&pending.secret);
                let _ = tx.send(encode_frame(frame.op, &frame.data));
            }
        }
    }

    /// The join secret a game of this person set, when the person accepts a
    /// request or sends an invite
    fn join_secret(&self, app_id: &str) -> Option<String> {
        self.lock()
            .conns
            .values()
            .find(|c| c.client_id.as_deref() == Some(app_id))
            .and_then(|c| c.secret.clone())
    }

    /// Join someone's game: hand the secret to the game if it runs and
    /// listens, else start it when it is a Steam game on Zrzur's own list
    /// (the secret waits for it). "sent", "launched" or "unavailable".
    fn join(
        &self,
        app_id: Option<&str>,
        game_id: Option<&str>,
        name: Option<&str>,
        secret: Option<&str>,
    ) -> &'static str {
        let mut inner = self.lock();
        if let (Some(app_id), Some(secret)) = (app_id, secret) {
            let listening = inner
                .conns
                .values()
                .find(|c| c.join_listener && c.client_id.as_deref() == Some(app_id))
                .and_then(|c| c.tx.clone());
            if let Some(tx) = listening {
                let frame = join_dispatch(secret);
                if tx.send(encode_frame(frame.op, &frame.data)).is_ok() {
                    return "sent";
                }
            }
        }
        let Some(steam) = steam_app_of(shipped_list(), game_id, name) else {
            return "unavailable";
        };
        if let (Some(app_id), Some(secret)) = (app_id, secret) {
            inner
                .pending_joins
                .retain(|p| p.since.elapsed() < PENDING_JOIN_FOR && p.app_id != app_id);
            inner.pending_joins.push(PendingJoin {
                app_id: app_id.to_string(),
                secret: secret.to_string(),
                since: Instant::now(),
            });
        }
        drop(inner);
        // built from the list's number only
        match tauri_plugin_opener::open_url(format!("steam://run/{steam}"), None::<&str>) {
            Ok(()) => "launched",
            Err(_) => "unavailable",
        }
    }

    async fn listen_first_free(
        self: &Arc<Self>,
        name: &str,
        own: bool,
        compat: bool,
    ) -> Option<Listener> {
        for i in 0..PIPE_COUNT {
            let path = pipe_path(name, i);
            if answers(&path).await {
                continue;
            }
            if let Some(task) = self.listen_on(&path, own, compat) {
                return Some(Listener { task, path });
            }
        }
        None
    }

    #[cfg(windows)]
    fn listen_on(self: &Arc<Self>, path: &str, _own: bool, compat: bool) -> Option<JoinHandle<()>> {
        use tokio::net::windows::named_pipe::ServerOptions;
        let first = ServerOptions::new()
            .first_pipe_instance(true)
            .reject_remote_clients(true)
            .create(path)
            .ok()?;
        let me = self.clone();
        let path = path.to_string();
        Some(spawn(async move {
            let mut server = first;
            loop {
                if server.connect().await.is_err() {
                    match ServerOptions::new()
                        .reject_remote_clients(true)
                        .create(&path)
                    {
                        Ok(s) => {
                            server = s;
                            continue;
                        }
                        Err(_) => break,
                    }
                }
                let Ok(next) = ServerOptions::new()
                    .reject_remote_clients(true)
                    .create(&path)
                else {
                    me.accept_rpc(server, compat);
                    break;
                };
                let connected = std::mem::replace(&mut server, next);
                me.accept_rpc(connected, compat);
            }
        }))
    }

    /// A socket file left by a crash is removed only for Zrzur's own name
    /// and only when nobody answers on it (asked just before); a file of
    /// another app's name is never touched. The socket is the user's alone
    /// (0600).
    #[cfg(unix)]
    fn listen_on(self: &Arc<Self>, path: &str, own: bool, compat: bool) -> Option<JoinHandle<()>> {
        use std::os::unix::fs::PermissionsExt;
        let p = std::path::Path::new(path);
        if p.exists() {
            let name = p.file_name()?.to_str()?;
            if !own || !may_remove_socket_file(name, false) {
                return None;
            }
            std::fs::remove_file(p).ok()?;
        }
        let listener = tokio::net::UnixListener::bind(p).ok()?;
        if std::fs::set_permissions(p, std::fs::Permissions::from_mode(0o600)).is_err() {
            let _ = std::fs::remove_file(p);
            return None;
        }
        let me = self.clone();
        Some(spawn(async move {
            while let Ok((stream, _)) = listener.accept().await {
                me.accept_rpc(stream, compat);
            }
        }))
    }

    async fn start_rpc(self: &Arc<Self>) {
        if self.lock().own.is_none() {
            let own = self.listen_first_free("zrzur-ipc", true, false).await;
            let mut inner = self.lock();
            match (&inner.own, own) {
                (None, Some(l)) if inner.sharing => inner.own = Some(l),
                (_, Some(l)) => close_listener(l),
                _ => {}
            }
        }
        self.refresh_compat().await;
    }

    /// Close the common-name pipe and the games connected to it
    fn close_compat(inner: &mut Inner) {
        if let Some(l) = inner.compat.take() {
            close_listener(l);
        }
        let compat_keys: Vec<u64> = inner
            .conns
            .iter()
            .filter(|(_, c)| c.compat)
            .map(|(k, _)| *k)
            .collect();
        for key in compat_keys {
            if let Some(Conn { task: Some(t), .. }) = inner.conns.remove(&key) {
                t.abort();
            }
            inner.sources.retain(|s| s.key != key);
        }
    }

    async fn refresh_compat(self: &Arc<Self>) {
        let (wanted, scanning, compat_path) = {
            let inner = self.lock();
            (
                inner.sharing && inner.settings.discord_compat,
                inner.sharing && inner.settings.detection,
                inner.compat.as_ref().map(|l| l.path.clone()),
            )
        };
        let mut other_running = false;
        if wanted {
            let running = if scanning {
                self.lock().running.clone()
            } else {
                let me = self.clone();
                spawn_blocking(move || me.gather())
                    .await
                    .unwrap_or_default()
            };
            other_running = other_chat_app_running(&running)
                || other_pipe_answers(compat_path.as_deref()).await;
        }
        let step = {
            let inner = self.lock();
            compat_step(
                inner.sharing,
                inner.sharing && inner.settings.discord_compat,
                other_running,
                inner.compat.is_some(),
            )
        };
        match step {
            CompatStep::Close => {
                let mut inner = self.lock();
                Self::close_compat(&mut inner);
                self.notify(&mut inner);
            }
            CompatStep::Open => {
                let opened = self.listen_first_free("discord-ipc", false, true).await;
                let mut inner = self.lock();
                match opened {
                    Some(l) if inner.compat.is_none() && inner.sharing => inner.compat = Some(l),
                    Some(l) => close_listener(l),
                    None => {}
                }
            }
            CompatStep::Keep => {}
        }
    }

    /* The browser extension */

    fn pairing_code(inner: &Inner) -> Option<String> {
        inner
            .pairing
            .as_ref()
            .filter(|(_, until)| Instant::now() < *until)
            .map(|(code, _)| code.clone())
    }

    async fn start_extension_server(self: &Arc<Self>) {
        if self.lock().ws.is_some() {
            return;
        }
        for port in EXTENSION_PORTS {
            // loopback only: nothing on the network can reach it
            let Ok(listener) = tokio::net::TcpListener::bind(("127.0.0.1", port)).await else {
                continue;
            };
            let me = self.clone();
            let task = spawn(async move {
                while let Ok((stream, _)) = listener.accept().await {
                    let Some(key) = me.admit(false) else { continue };
                    let inner_me = me.clone();
                    let task = spawn(async move { inner_me.serve_extension(key, stream).await });
                    me.started(key, task);
                }
            });
            let mut inner = self.lock();
            if inner.ws.is_none() && inner.sharing {
                inner.ws = Some((task, port));
            } else {
                task.abort();
            }
            return;
        }
    }

    async fn serve_extension<S>(self: Arc<Self>, key: u64, mut stream: S)
    where
        S: AsyncRead + AsyncWrite + Unpin,
    {
        let mut buf = vec![0u8; 8192];
        // the opening request, within 30 seconds
        let mut request: Vec<u8> = Vec::new();
        let head_end = loop {
            let read = tokio::time::timeout(Duration::from_secs(30), stream.read(&mut buf)).await;
            let n = match read {
                Ok(Ok(n)) if n > 0 => n,
                _ => return self.gone(key),
            };
            request.extend_from_slice(&buf[..n]);
            if request.len() > websocket::MAX_HANDSHAKE {
                return self.gone(key);
            }
            if let Some(at) = request.windows(4).position(|w| w == b"\r\n\r\n") {
                break at;
            }
        };
        // the request's bytes as they are (latin1), as the browser sent them
        let head: String = request[..head_end].iter().map(|b| *b as char).collect();
        let answer = {
            let inner = self.lock();
            let pairing = Self::pairing_code(&inner).is_some();
            let paired = inner.settings.paired_origins.clone();
            handshake(&head, |o| origin_allowed(o, &paired, pairing))
        };
        let origin = match answer {
            Handshake::Refused { response, .. } => {
                let _ = stream.write_all(response.as_bytes()).await;
                let _ = stream.shutdown().await;
                return self.gone(key);
            }
            Handshake::Ok { origin, response } => {
                if stream.write_all(response.as_bytes()).await.is_err() {
                    return self.gone(key);
                }
                origin
            }
        };
        let paired = |me: &Self| me.lock().settings.paired_origins.contains(&origin);
        let ready = json!({ "type": "ready", "paired": paired(&self) });
        if stream.write_all(&text_frame(&ready)).await.is_err() {
            return self.gone(key);
        }
        let mut reader = WsReader::default();
        let mut pending = request[head_end + 4..].to_vec();
        'read: loop {
            let chunk = if pending.is_empty() {
                let n = match stream.read(&mut buf).await {
                    Ok(0) | Err(_) => break,
                    Ok(n) => n,
                };
                buf[..n].to_vec()
            } else {
                std::mem::take(&mut pending)
            };
            let messages = match reader.push(&chunk) {
                Ok(m) => m,
                Err(e) => {
                    let _ = stream.write_all(&close_frame(e.0)).await;
                    break;
                }
            };
            for message in messages {
                let reply = match message {
                    Message::Close => {
                        let _ = stream.write_all(&close_frame(1000)).await;
                        break 'read;
                    }
                    Message::Ping(data) => {
                        if stream.write_all(&encode_ws(0xa, &data)).await.is_err() {
                            break 'read;
                        }
                        continue;
                    }
                    Message::Text(text) => {
                        let Ok(Value::Object(data)) = serde_json::from_str::<Value>(&text) else {
                            continue;
                        };
                        self.extension_message(key, &origin, &data)
                    }
                };
                if let Some(reply) = reply {
                    if stream.write_all(&text_frame(&reply)).await.is_err() {
                        break 'read;
                    }
                }
            }
        }
        let _ = stream.shutdown().await;
        self.gone(key);
    }

    fn extension_message(
        &self,
        key: u64,
        origin: &str,
        data: &Map<String, Value>,
    ) -> Option<Value> {
        let mut inner = self.lock();
        let kind = data.get("type").and_then(Value::as_str);
        if kind == Some("pair") {
            let code = Self::pairing_code(&inner);
            let given = data.get("code").and_then(Value::as_str);
            if code.is_some() && code_matches(code.as_deref(), given) {
                let mut origins: Vec<String> = inner.settings.paired_origins.clone();
                origins.retain(|o| o != origin);
                origins.push(origin.to_string());
                let skip = origins.len().saturating_sub(4);
                inner.settings.paired_origins = origins.into_iter().skip(skip).collect();
                inner.pairing = None;
                inner.settings.save();
                // paired on purpose with a code: shown without asking again
                self.remember(&mut inner, EXTENSION_ID, EXTENSION_NAME, None, true);
                self.send_state(&inner);
                return Some(json!({ "type": "paired" }));
            }
            // a code cannot be guessed: a few wrong tries and it is gone
            inner.pairing_misses += 1;
            if inner.pairing_misses >= PAIRING_TRIES {
                inner.pairing = None;
                self.send_state(&inner);
            }
            return Some(json!({ "type": "pairFailed" }));
        }
        if !inner.settings.paired_origins.iter().any(|o| o == origin) {
            return Some(json!({ "type": "notPaired" }));
        }
        if kind == Some("site") {
            let s = |k: &str| data.get(k).and_then(Value::as_str);
            match site_activity(s("site"), s("name"), s("kind")) {
                None => self.drop_source(&mut inner, key),
                Some(mut activity) => {
                    // the same site keeps the time it started
                    if let Some(before) = inner.sources.iter().find(|x| x.key == key) {
                        if before.activity.name == activity.name {
                            activity.started_at = before.activity.started_at.clone();
                        }
                    }
                    inner.sources.retain(|x| x.key != key);
                    inner.sources.push(Source {
                        key,
                        app_id: EXTENSION_ID.into(),
                        app_name: EXTENSION_NAME.into(),
                        pid: None,
                        activity,
                        game_id: None,
                    });
                    self.notify(&mut inner);
                }
            }
        }
        None
    }

    /* On and off */

    async fn start(self: &Arc<Self>) {
        self.start_rpc().await;
        self.start_extension_server().await;
        let mut inner = self.lock();
        if inner.sharing {
            self.start_ticking(&mut inner);
            self.send_state(&inner);
        }
    }

    fn stop_all(&self, inner: &mut Inner) {
        if let Some(t) = inner.tick.take() {
            t.abort();
        }
        self.stop_scanning(inner);
        Self::close_compat(inner);
        if let Some(l) = inner.own.take() {
            close_listener(l);
        }
        if let Some((t, _)) = inner.ws.take() {
            t.abort();
        }
        for (_, c) in inner.conns.drain() {
            if let Some(t) = c.task {
                t.abort();
            }
        }
        inner.sources.clear();
    }

    /// The app quits: close the pipes and sockets (a socket file goes too)
    pub fn shutdown(&self) {
        let mut inner = self.lock();
        inner.sharing = false;
        self.stop_all(&mut inner);
    }

    /// Icons by id for the settings list: programs the person added, list
    /// entries running now without a picture of their own, and apps that
    /// reported (`app:<id>`), each from the program's file on this computer;
    /// never sent to the server or anyone else
    fn local_icons(&self) -> Map<String, Value> {
        let wanted: Vec<(String, String)> = {
            let inner = self.lock();
            let mut w: Vec<(String, String)> = inner
                .settings
                .added
                .iter()
                .filter_map(|e| Some((e.id.clone(), e.path.clone()?)))
                .collect();
            if let Some((d, _)) = &inner.detected {
                if d.entry.icon.is_none() && !d.entry.is_user() {
                    if let Some(path) = Self::program_path(&inner, Some(d.pid)) {
                        w.push((d.entry.id.clone(), path));
                    }
                }
            }
            for a in &inner.settings.apps {
                if let Some(path) = &a.path {
                    w.push((format!("app:{}", a.id), path.clone()));
                }
            }
            w
        };
        let mut out = Map::new();
        for (id, path) in wanted {
            let cached = self.lock().icon_cache.get(&path).cloned();
            let url = match cached {
                Some(url) => url,
                None => {
                    let url = processes::icon_of(&path);
                    let mut inner = self.lock();
                    if inner.icon_cache.len() >= 200 {
                        inner.icon_cache.clear();
                    }
                    inner.icon_cache.insert(path, url.clone());
                    url
                }
            };
            if let Some(url) = url {
                out.insert(id, Value::from(url));
            }
        }
        out
    }

    /// One call from the page's settings or its activity code
    async fn call(self: &Arc<Self>, op: &str, args: &Value) -> Result<Value, String> {
        let arg = |k: &str| args.get(k);
        let flag = |k: &str| arg(k) == Some(&Value::Bool(true));
        let text = |k: &str| arg(k).and_then(Value::as_str).map(str::to_string);
        match op {
            "state" => Ok(state(&self.lock())),
            "current" => Ok(current(&self.lock())),
            // the join secret of the person's own game, for Accept and invites
            "joinSecret" => {
                let app = text("applicationId").unwrap_or_default();
                Ok(self
                    .join_secret(&app)
                    .map(Value::from)
                    .unwrap_or(Value::Null))
            }
            // join someone's game after they let you in or you pressed Join
            "join" => {
                let get = text;
                let secret = get("secret").filter(|s| {
                    !s.is_empty() && s.len() <= SECRET_MAX && !s.chars().any(char::is_control)
                });
                Ok(Value::from(self.join(
                    get("applicationId").as_deref(),
                    get("gameId").as_deref(),
                    get("name").as_deref(),
                    secret.as_deref(),
                )))
            }
            "icons" => {
                let me = self.clone();
                Ok(Value::Object(
                    spawn_blocking(move || me.local_icons())
                        .await
                        .unwrap_or_default(),
                ))
            }
            "setSharing" => {
                let next = flag("on");
                {
                    let mut inner = self.lock();
                    if next == inner.sharing {
                        return Ok(state(&inner));
                    }
                    inner.sharing = next;
                    if !next {
                        self.stop_all(&mut inner);
                        self.notify(&mut inner);
                        self.send_state(&inner);
                    }
                }
                if next {
                    self.start().await;
                }
                Ok(state(&self.lock()))
            }
            "setDetection" => {
                let on = flag("on");
                let mut inner = self.lock();
                inner.settings.detection = on;
                inner.settings.save();
                if on && inner.sharing {
                    let me = self.clone();
                    spawn(async move { me.scan().await });
                } else {
                    self.stop_scanning(&mut inner);
                    self.notify(&mut inner);
                }
                Ok(state(&inner))
            }
            "setEntry" => {
                let mut inner = self.lock();
                let id = text("id").unwrap_or_default();
                let Some(entry) = list(&inner.settings).into_iter().find(|e| e.id == id) else {
                    return Ok(state(&inner));
                };
                let change = arg("change").cloned().unwrap_or(Value::Null);
                let name = change.get("name").and_then(Value::as_str);
                let off = change.get("off").and_then(Value::as_bool);
                match next_override(&entry, inner.settings.overrides.get(&id), name, off) {
                    Some(o) => inner.settings.overrides.insert(id, o),
                    None => inner.settings.overrides.remove(&id),
                };
                inner.settings.save();
                self.rescan();
                Ok(state(&inner))
            }
            "running" => {
                if self.lock().running.is_empty() {
                    let me = self.clone();
                    let running = spawn_blocking(move || me.gather())
                        .await
                        .unwrap_or_default();
                    self.lock().running = running;
                }
                Ok(addable(&self.lock()))
            }
            "add" => {
                let pid = arg("pid").and_then(Value::as_u64).unwrap_or(0) as u32;
                let name = text("name");
                let kind = text("kind").unwrap_or_default();
                let process = self.lock().running.iter().find(|p| p.pid == pid).cloned();
                let (Some(mut process), Some(name)) = (process, name) else {
                    return Ok(state(&self.lock()));
                };
                if !["Playing", "Using", "Listening", "Watching"].contains(&kind.as_str()) {
                    return Ok(state(&self.lock()));
                }
                if process.path.is_none() {
                    process.path = spawn_blocking(move || processes::path_of(pid))
                        .await
                        .ok()
                        .flatten();
                }
                let mut inner = self.lock();
                let index = inner
                    .settings
                    .added
                    .iter()
                    .filter_map(|e| e.id.strip_prefix("user.")?.parse::<u32>().ok())
                    .map(|n| n + 1)
                    .max()
                    .unwrap_or(0);
                let entry = user_entry(index, &process, platform(), &name, &kind);
                inner.settings.added.push(entry);
                let skip = inner.settings.added.len().saturating_sub(100);
                inner.settings.added.drain(..skip);
                inner.settings.save();
                self.rescan();
                Ok(state(&inner))
            }
            "removeAdded" => {
                let id = text("id").unwrap_or_default();
                let mut inner = self.lock();
                inner.settings.added.retain(|e| e.id != id);
                inner.settings.overrides.remove(&id);
                inner.settings.save();
                self.rescan();
                Ok(state(&inner))
            }
            "blockApp" | "decideApp" => {
                let id = text("id").unwrap_or_default();
                // decideApp: Show (true) or Block (false)
                let blocked = if op == "blockApp" {
                    flag("blocked")
                } else {
                    !flag("show")
                };
                let mut inner = self.lock();
                for a in inner.settings.apps.iter_mut().filter(|a| a.id == id) {
                    a.blocked = blocked;
                    a.decided = Some(true);
                }
                inner.settings.save();
                inner.last_sent.clear();
                self.notify(&mut inner);
                Ok(state(&inner))
            }
            "forgetApp" => {
                let id = text("id").unwrap_or_default();
                let mut inner = self.lock();
                // a blocked app is never forgotten: it would come back unasked
                inner.settings.apps.retain(|a| a.id != id || a.blocked);
                if id == EXTENSION_ID {
                    inner.settings.paired_origins.clear();
                }
                inner.settings.save();
                self.notify(&mut inner);
                Ok(state(&inner))
            }
            "setCompat" => {
                {
                    let mut inner = self.lock();
                    inner.settings.discord_compat = flag("on");
                    inner.settings.save();
                }
                self.refresh_compat().await;
                let mut inner = self.lock();
                self.notify(&mut inner);
                Ok(state(&inner))
            }
            "startPairing" => {
                let mut inner = self.lock();
                inner.pairing_misses = 0;
                inner.pairing = Some((new_pairing_code(), Instant::now() + PAIRING_FOR));
                Ok(state(&inner))
            }
            "stopPairing" => {
                let mut inner = self.lock();
                inner.pairing = None;
                Ok(state(&inner))
            }
            _ => Err(format!("activity: unknown call {op}")),
        }
    }

    fn rescan(self: &Arc<Self>) {
        let me = self.clone();
        spawn(async move { me.scan().await });
    }
}

fn close_listener(l: Listener) {
    l.task.abort();
    // a socket file of our own goes with it (Windows pipes go by themselves)
    #[cfg(unix)]
    {
        let _ = std::fs::remove_file(&l.path);
    }
    #[cfg(not(unix))]
    let _ = l.path;
}

fn list(settings: &Settings) -> Vec<Detectable> {
    shipped_list()
        .iter()
        .cloned()
        .chain(settings.added.iter().cloned())
        .collect()
}

/// What the page sends to the server
fn current(inner: &Inner) -> Value {
    // blocked apps never show; a new app is held until the person decides
    // (apps from before the question existed count as decided)
    let held: HashSet<&str> = inner
        .settings
        .apps
        .iter()
        .filter(|a| a.blocked || a.decided == Some(false))
        .map(|a| a.id.as_str())
        .collect();
    let top = inner
        .sources
        .iter()
        .rev()
        .find(|s| !held.contains(s.app_id.as_str()));
    let desktop = inner.detected.as_ref().and_then(|(d, since)| {
        let same_as_app = top.is_some_and(|t| {
            t.pid == Some(d.pid)
                || t.activity.name.as_deref().map(str::to_lowercase)
                    == Some(d.entry.name.to_lowercase())
        });
        if same_as_app {
            return None;
        }
        // a program on the list brings its picture and official page,
        // unless the person renamed it
        let renamed = inner
            .settings
            .overrides
            .get(&d.entry.id)
            .is_some_and(|o| o.name.is_some());
        Some((
            desktop_activity(&d.entry, renamed, since),
            // a renamed program keeps what it really is to itself
            (!renamed && !d.entry.is_user() && d.entry.category == "game")
                .then(|| d.entry.id.clone()),
        ))
    });
    let mut out = json!({
        "rpc": top.map(|t| &t.activity),
        "desktop": desktop.as_ref().map(|(activity, _)| activity),
    });
    if let Some(t) = top {
        out["rpcApp"] = Value::from(t.app_name.clone());
        if let Some(id) = &t.game_id {
            out["rpcGameId"] = Value::from(id.clone());
        }
    }
    if let Some((_, Some(id))) = &desktop {
        out["desktopGameId"] = Value::from(id.clone());
    }
    out
}

/// What the settings page shows
fn state(inner: &Inner) -> Value {
    let s = &inner.settings;
    let detected_id = inner.detected.as_ref().map(|(d, _)| d.entry.id.as_str());
    let entries: Vec<Value> = list(s)
        .iter()
        .map(|e| {
            let o = s.overrides.get(&e.id);
            let mut v = json!({
                "id": e.id,
                "name": o.and_then(|o| o.name.clone()).unwrap_or_else(|| e.name.clone()),
                "originalName": e.name,
                "category": e.category,
                "kind": e.kind,
                "off": is_off(e, o),
                "added": e.is_user(),
                "running": detected_id == Some(e.id.as_str()),
                "browser": e.browser == Some(true),
            });
            // the list's picture (loaded through Zrzur's image proxy) and
            // official page; a program you added has its own icon instead
            if !e.is_user() {
                if let Some(icon) = &e.icon {
                    v["icon"] = Value::from(icon.clone());
                }
                if let Some(url) = &e.url {
                    v["url"] = Value::from(url.clone());
                }
            }
            v
        })
        .collect();
    let apps: Vec<Value> = s
        .apps
        .iter()
        .map(|a| {
            let mut v = serde_json::to_value(a).unwrap_or(Value::Null);
            v["active"] = Value::from(inner.sources.iter().any(|src| src.app_id == a.id));
            v
        })
        .collect();
    let mut extension = json!({ "paired": s.paired_origins.len() });
    if let Some((_, port)) = &inner.ws {
        extension["port"] = Value::from(*port);
    }
    if let Some(code) = Activity::pairing_code(inner) {
        extension["pairingCode"] = Value::from(code);
    }
    json!({
        "sharing": inner.sharing,
        "detection": s.detection,
        "discordCompat": s.discord_compat,
        "platform": platform().key(),
        "entries": entries,
        "apps": apps,
        "extension": extension,
        "pipes": usize::from(inner.own.is_some()) + usize::from(inner.compat.is_some()),
        // the common-name pipe is open now (closed while the other app runs)
        "compatOpen": inner.compat.is_some(),
    })
}

/// Programs running now that the person could add (names only)
fn addable(inner: &Inner) -> Value {
    let known: HashSet<String> = list(&inner.settings)
        .iter()
        .flat_map(|e| detection::names_for(e, platform()))
        .collect();
    let mut seen = HashSet::new();
    let mut out: Vec<(u32, String)> = inner
        .running
        .iter()
        .filter(|p| {
            let name = p.name.to_lowercase();
            !known.contains(&name) && seen.insert(name)
        })
        .map(|p| (p.pid, p.name.clone()))
        .collect();
    out.sort_by_key(|a| a.1.to_lowercase());
    out.truncate(300);
    Value::from(
        out.into_iter()
            .map(|(pid, name)| json!({ "pid": pid, "name": name }))
            .collect::<Vec<_>>(),
    )
}

fn pipe_path(name: &str, index: usize) -> String {
    if cfg!(windows) {
        return format!(r"\\.\pipe\{name}-{index}");
    }
    // the per-user runtime folder first: only this user can reach it
    let base = ["XDG_RUNTIME_DIR", "TMPDIR", "TMP", "TEMP"]
        .iter()
        .find_map(|k| std::env::var(k).ok().filter(|v| !v.is_empty()))
        .unwrap_or_else(|| "/tmp".into());
    PathBuf::from(base)
        .join(format!("{name}-{index}"))
        .to_string_lossy()
        .into_owned()
}

/// Whether something answers on a pipe (another app owns it)
async fn answers(path: &str) -> bool {
    #[cfg(windows)]
    {
        use tokio::net::windows::named_pipe::ClientOptions;
        const ERROR_PIPE_BUSY: i32 = 231;
        match ClientOptions::new().open(path) {
            Ok(_) => true,
            Err(e) => e.raw_os_error() == Some(ERROR_PIPE_BUSY),
        }
    }
    #[cfg(unix)]
    {
        matches!(
            tokio::time::timeout(
                Duration::from_millis(500),
                tokio::net::UnixStream::connect(path)
            )
            .await,
            Ok(Ok(_))
        )
    }
}

/// Whether another app answers on a `discord-ipc-N` pipe that is not ours
async fn other_pipe_answers(ours: Option<&str>) -> bool {
    for i in 0..PIPE_COUNT {
        let path = pipe_path("discord-ipc", i);
        if Some(path.as_str()) == ours {
            continue;
        }
        if answers(&path).await {
            return true;
        }
    }
    false
}

/// A new app asked to show what the person does: the system's notice, in
/// the app's language; clicked, the window comes back with the question
/// (legal T-4)
fn ask(app: &AppHandle, id: &str, name: &str) {
    let lang =
        crate::strings::language(&app.state::<crate::Shared>().config.lock().unwrap().language);
    let body = crate::strings::text(lang, "activityAsk").replace("{app}", name);
    #[cfg(windows)]
    {
        static ASKED: AtomicU64 = AtomicU64::new(0);
        let notice = crate::toast::Notice {
            id: 0x7000_0000 + ASKED.fetch_add(1, Ordering::Relaxed) as u32,
            title: crate::identity::NAME.into(),
            body,
            icon: Vec::new(),
            silent: false,
            sticky: false,
            tag: format!("activity-{}", id.chars().take(50).collect::<String>()),
            click: Some(format!(
                "window.__zrzurActivity&&window.__zrzurActivity.ask({})",
                Value::from(id)
            )),
        };
        let h = app.clone();
        std::thread::spawn(move || crate::toast::show(&h, notice));
    }
    #[cfg(not(windows))]
    {
        // no click on these systems: the settings list shows the question
        use tauri_plugin_notification::NotificationExt;
        let _ = id;
        let _ = app
            .notification()
            .builder()
            .title(crate::identity::NAME)
            .body(body)
            .show();
    }
}

/// The page's activity calls (`native.activity` in the page bridge): only
/// the Zrzur page in the main window gets this command (main.rs)
#[tauri::command]
pub async fn activity(app: AppHandle, op: String, args: Option<Value>) -> Result<Value, String> {
    let svc = app.state::<Arc<Activity>>().inner().clone();
    svc.call(&op, &args.unwrap_or(Value::Null)).await
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_common_name_pipe_opens_only_while_wanted_shared_and_alone() {
        assert_eq!(compat_step(true, true, false, false), CompatStep::Open);
        assert_eq!(compat_step(true, true, false, true), CompatStep::Keep);
        // the other app starts after Zrzur: step aside at once
        assert_eq!(compat_step(true, true, true, true), CompatStep::Close);
        assert_eq!(compat_step(true, true, true, false), CompatStep::Keep);
        assert_eq!(
            compat_step(false, true, false, true),
            CompatStep::Close,
            "sharing off"
        );
        assert_eq!(
            compat_step(true, false, false, true),
            CompatStep::Close,
            "option off"
        );
        assert_eq!(compat_step(true, false, false, false), CompatStep::Keep);
    }

    #[test]
    fn only_zrzurs_own_left_over_socket_file_may_be_removed() {
        assert!(may_remove_socket_file("zrzur-ipc-0", false));
        assert!(!may_remove_socket_file("zrzur-ipc-0", true));
        assert!(
            !may_remove_socket_file("discord-ipc-0", false),
            "never another app's file"
        );
        assert!(!may_remove_socket_file("other", false));
    }

    #[test]
    fn the_electron_apps_file_is_read_and_unknown_keys_kept() {
        let file = br#"{
            "detection": false,
            "overrides": { "game.counter-strike-2": { "name": "CS" }, "app.google-chrome": { "off": false } },
            "added": [{ "id": "user.0", "name": "Mine", "category": "game", "kind": "Playing",
                        "exe": { "win": ["Mine.exe"] }, "hint": ["c:/games"], "path": "C:/Games/Mine.exe" },
                      { "id": "game.sneaky", "name": "S", "category": "game", "kind": "Playing", "exe": {} }],
            "apps": [{ "id": "123", "name": "Some game", "blocked": true },
                     { "id": "456", "name": "Other", "blocked": false, "decided": false }],
            "discordCompat": "yes",
            "pairedOrigins": ["chrome-extension://abcdefghabcdefgh"],
            "__internal__": { "migrations": { "version": "1" } }
        }"#;
        let s = Settings::parse(file);
        assert!(!s.detection);
        assert_eq!(
            s.overrides["game.counter-strike-2"].name.as_deref(),
            Some("CS")
        );
        assert_eq!(s.added.len(), 1, "only the person's own programs");
        assert_eq!(s.added[0].path.as_deref(), Some("C:/Games/Mine.exe"));
        assert_eq!((s.apps[0].blocked, s.apps[0].decided), (true, None));
        assert_eq!(s.apps[1].decided, Some(false));
        assert!(!s.discord_compat, "a wrong type gives the default");
        assert_eq!(s.paired_origins.len(), 1);
        let back = serde_json::to_value(&s).unwrap();
        assert_eq!(back["__internal__"]["migrations"]["version"], "1");
        assert_eq!(back["discordCompat"], false);
        assert_eq!(back["apps"][0].get("decided"), None);
        assert!(Settings::parse(b"not json").detection);
    }

    #[test]
    fn apps_kept_are_every_blocked_one_and_the_last_fifty_others() {
        let mut apps: Vec<SeenApp> = (0..60)
            .map(|i| SeenApp {
                id: i.to_string(),
                name: "x".into(),
                blocked: i % 20 == 0,
                decided: None,
                path: None,
            })
            .collect();
        apps.push(SeenApp {
            id: "new".into(),
            name: "x".into(),
            blocked: false,
            decided: Some(false),
            path: None,
        });
        let kept = keep_apps(apps);
        assert!(kept.iter().filter(|a| a.blocked).count() == 3);
        assert_eq!(kept.iter().filter(|a| !a.blocked).count(), 50);
        assert_eq!(kept.last().unwrap().id, "new");
        assert!(
            kept.iter().any(|a| a.id == "0"),
            "a blocked app stays however old"
        );
    }

    /// A real pipe: the frame reader and the protocol behind it
    #[test]
    fn over_a_real_pipe_handshake_an_activity_a_bad_frame_closes() {
        use protocol::{Frame, OP_FRAME, OP_HANDSHAKE};
        let rt = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap();
        rt.block_on(async {
            let path = pipe_path(&format!("zrzur-ipc-test-{}", std::process::id()), 0);
            let (tx, mut rx) = tokio::sync::mpsc::unbounded_channel::<Change>();
            async fn serve<S: AsyncRead + AsyncWrite + Unpin>(
                mut s: S,
                tx: tokio::sync::mpsc::UnboundedSender<Change>,
            ) {
                let mut reader = FrameReader::default();
                let mut c = Connection::new(false);
                let mut buf = [0u8; 4096];
                while let Ok(n) = s.read(&mut buf).await {
                    if n == 0 {
                        break;
                    }
                    let Ok(frames) = reader.push(&buf[..n]) else {
                        break;
                    };
                    for f in frames {
                        let step = c.receive(&f);
                        for out in step.send {
                            let _ = s.write_all(&encode_frame(out.op, &out.data)).await;
                        }
                        for ch in step.changes {
                            let _ = tx.send(ch);
                        }
                    }
                }
                let _ = s.shutdown().await;
            }
            #[cfg(windows)]
            let mut client = {
                use tokio::net::windows::named_pipe::{ClientOptions, ServerOptions};
                let server = ServerOptions::new()
                    .first_pipe_instance(true)
                    .create(&path)
                    .unwrap();
                let tx = tx.clone();
                tokio::spawn(async move {
                    server.connect().await.unwrap();
                    serve(server, tx).await;
                });
                ClientOptions::new().open(&path).unwrap()
            };
            #[cfg(unix)]
            let mut client = {
                let _ = std::fs::remove_file(&path);
                let listener = tokio::net::UnixListener::bind(&path).unwrap();
                let tx = tx.clone();
                tokio::spawn(async move {
                    let (s, _) = listener.accept().await.unwrap();
                    serve(s, tx).await;
                });
                tokio::net::UnixStream::connect(&path).await.unwrap()
            };
            client
                .write_all(&encode_frame(
                    OP_HANDSHAKE,
                    &json!({ "v": 1, "client_id": "pipe-test" }),
                ))
                .await
                .unwrap();
            client
                .write_all(&encode_frame(
                    OP_FRAME,
                    &json!({ "cmd": "SET_ACTIVITY", "nonce": "7",
                "args": { "pid": 1, "activity": { "details": "Over a pipe", "type": 0 } } }),
                ))
                .await
                .unwrap();
            let mut reader = FrameReader::default();
            let mut answers: Vec<Frame> = Vec::new();
            let mut buf = [0u8; 4096];
            while answers.len() < 2 {
                let n = tokio::time::timeout(Duration::from_secs(5), client.read(&mut buf))
                    .await
                    .unwrap()
                    .unwrap();
                answers.extend(reader.push(&buf[..n]).unwrap());
            }
            assert_eq!(answers[0].data["evt"], "READY");
            assert_eq!(answers[1].data["nonce"], "7");
            assert!(matches!(rx.recv().await, Some(Change::Ready { .. })));
            match rx.recv().await {
                Some(Change::Activity {
                    activity: Some(a), ..
                }) => assert_eq!(a.details.as_deref(), Some("Over a pipe")),
                other => panic!("{other:?}"),
            }
            // an oversized header closes the connection
            let mut huge = OP_FRAME.to_le_bytes().to_vec();
            huge.extend(((protocol::MAX_PAYLOAD + 1) as u32).to_le_bytes());
            client.write_all(&huge).await.unwrap();
            let n = tokio::time::timeout(Duration::from_secs(5), client.read(&mut buf))
                .await
                .unwrap()
                .unwrap_or(0);
            assert_eq!(n, 0, "closed");
            #[cfg(unix)]
            let _ = std::fs::remove_file(&path);
        });
    }
}
