//! Which known program is running: the process list against Zrzur's own
//! list (`detectable.json`) and the programs the person added (was
//! `detection.ts`).
//!
//! Privacy: only the program's name leaves this module. Window titles, tab
//! titles and file names are never read.
//!
//! A renamed program does not count: an entry can ask for a part of the
//! path (`hint`), and a match needs the executable name and that hint.

use std::collections::{BTreeMap, HashSet};

use serde::{Deserialize, Serialize};

#[cfg(test)]
pub const KINDS: [&str; 6] = [
    "Playing",
    "Listening",
    "Watching",
    "Streaming",
    "Competing",
    "Using",
];

/// Executable names per system, compared without case
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Exe {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub win: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub mac: Option<Vec<String>>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub linux: Option<Vec<String>>,
}

/// One entry of the list
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Detectable {
    /// `game.<slug>` or `app.<slug>`, or `user.<n>` for an added one
    pub id: String,
    pub name: String,
    /// "game" (Playing) or "app" (Using, Listening for music players)
    pub category: String,
    pub kind: String,
    #[serde(default)]
    pub exe: Exe,
    /// Parts of the path, any one of which must be there (without case,
    /// `/` and `\` alike). Empty or missing: the name is enough.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub hint: Option<Vec<String>>,
    /// Official page (`https://`), shown to others as a link
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    /// Picture (`https://`), loaded by others only through Zrzur's proxy
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub icon_source: Option<String>,
    /// A web browser: hidden until the person turns it on
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub browser: Option<bool>,
    /// A program the person added: its full path, on this computer only
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
}

impl Detectable {
    pub fn is_user(&self) -> bool {
        self.id.starts_with("user.")
    }
    fn is_browser(&self) -> bool {
        self.browser == Some(true)
    }
}

/// What the person changed about an entry. `off: false` turns on an entry
/// that is off by default (a browser).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Override {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub off: Option<bool>,
}

pub type Overrides = BTreeMap<String, Override>;

/// A program running now
#[derive(Clone, Debug, PartialEq)]
pub struct Process {
    pub pid: u32,
    /// Executable file name, for example `cs2.exe`
    pub name: String,
    /// Full path when the system tells it
    pub path: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Win,
    Mac,
    Linux,
}

impl Platform {
    pub fn this() -> Self {
        if cfg!(windows) {
            Platform::Win
        } else if cfg!(target_os = "macos") {
            Platform::Mac
        } else {
            Platform::Linux
        }
    }
    pub fn key(self) -> &'static str {
        match self {
            Platform::Win => "win",
            Platform::Mac => "mac",
            Platform::Linux => "linux",
        }
    }
}

fn norm(value: &str) -> String {
    value.to_lowercase().replace('\\', "/")
}

/// The executable names an entry answers to on this system
pub fn names_for(entry: &Detectable, platform: Platform) -> Vec<String> {
    let names = match platform {
        Platform::Win => &entry.exe.win,
        Platform::Mac => &entry.exe.mac,
        Platform::Linux => &entry.exe.linux,
    };
    names.iter().flatten().map(|n| n.to_lowercase()).collect()
}

pub fn needs_path(entry: &Detectable) -> bool {
    entry.hint.as_ref().is_some_and(|h| !h.is_empty())
}

/// Whether one running process is this entry
pub fn matches(entry: &Detectable, process: &Process, platform: Platform) -> bool {
    let name = process.name.to_lowercase();
    if !names_for(entry, platform).contains(&name) {
        return false;
    }
    if !needs_path(entry) {
        return true;
    }
    let Some(path) = &process.path else {
        return false;
    };
    let path = norm(path);
    entry
        .hint
        .iter()
        .flatten()
        .any(|hint| path.contains(&norm(hint)))
}

/// Whether an entry is off: the person's choice, else off for browsers
pub fn is_off(entry: &Detectable, o: Option<&Override>) -> bool {
    o.and_then(|o| o.off).unwrap_or(entry.is_browser())
}

#[derive(Clone, Debug, PartialEq)]
pub struct Detected {
    pub entry: Detectable,
    pub pid: u32,
}

/// The entry to show from what is running. Games come before apps, then
/// the list's order; entries turned off are skipped; a renamed entry shows
/// the person's name for it.
pub fn detect(
    processes: &[Process],
    list: &[Detectable],
    overrides: &Overrides,
    platform: Platform,
) -> Option<Detected> {
    let usable: Vec<Detectable> = list
        .iter()
        .filter(|e| !is_off(e, overrides.get(&e.id)))
        .map(
            |e| match overrides.get(&e.id).and_then(|o| o.name.clone()) {
                Some(name) => Detectable { name, ..e.clone() },
                None => e.clone(),
            },
        )
        .collect();
    let games = usable.iter().filter(|e| e.category == "game");
    let others = usable.iter().filter(|e| e.category != "game");
    for entry in games.chain(others) {
        if let Some(p) = processes.iter().find(|p| matches(entry, p, platform)) {
            return Some(Detected {
                entry: entry.clone(),
                pid: p.pid,
            });
        }
    }
    None
}

/// The stored override after a change from the settings page, or `None`
/// when nothing differs from the list (a default is never stored)
pub fn next_override(
    entry: &Detectable,
    before: Option<&Override>,
    name: Option<&str>,
    off: Option<bool>,
) -> Option<Override> {
    let mut next = before.cloned().unwrap_or_default();
    if let Some(name) = name {
        let name: String = name.trim().chars().take(128).collect();
        next.name = (!name.is_empty()).then_some(name);
    }
    if let Some(off) = off {
        next.off = (off != entry.is_browser()).then_some(off);
    }
    (next.name.is_some() || next.off.is_some()).then_some(next)
}

/// The longest button label the server takes
const LABEL_MAX: usize = 32;

/// A link's label others read in any language: the site's name, `www.` left out
pub fn link_label(url: &str) -> Option<String> {
    let host = url::Url::parse(url).ok()?.host_str()?.to_string();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_string();
    (!host.is_empty() && host.chars().count() <= LABEL_MAX).then_some(host)
}

/// An activity in the API's shape (`DataActivity`)
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct DataActivity {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub details: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub state: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub started_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ends_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub application_id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub large_text: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_image: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub small_text: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub buttons: Vec<Button>,
    /// The group the person plays in, when the game said
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub party: Option<Party>,
    /// The game gave a join secret. The secret itself stays in this app
    /// (`Activity::join_secret`); the server only learns that there is one.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub joinable: bool,
}

/// A group in a game: people in it and room for
#[derive(Clone, Copy, Debug, Serialize, Deserialize, PartialEq)]
pub struct Party {
    pub size: u32,
    pub max: u32,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq)]
pub struct Button {
    pub label: String,
    pub url: String,
}

/// What others see for a program that runs: its name and since when, and,
/// for a program on Zrzur's own list, its picture and official page. A
/// renamed entry carries neither (they would say what it really is), and a
/// program the person added has none.
pub fn desktop_activity(entry: &Detectable, renamed: bool, since: &str) -> DataActivity {
    let mut shown = DataActivity {
        kind: entry.kind.clone(),
        name: Some(entry.name.clone()),
        started_at: Some(since.to_string()),
        ..Default::default()
    };
    if renamed || entry.is_user() {
        return shown;
    }
    shown.large_image = entry.icon.clone().filter(|i| i.starts_with("https://"));
    if let Some(url) = entry.url.clone().filter(|u| u.starts_with("https://")) {
        if let Some(label) = link_label(&url) {
            shown.buttons = vec![Button { label, url }];
        }
    }
    shown
}

/// The Steam app id of a game on Zrzur's own list, from its Steam store
/// link: by the list id an invite names, else by the exact name. Nothing
/// that came over the network is ever opened; the address to start the
/// game is built from this number only.
pub fn steam_app_of(list: &[Detectable], game_id: Option<&str>, name: Option<&str>) -> Option<u64> {
    let entry = list
        .iter()
        .filter(|e| e.category == "game")
        .find(|e| game_id.is_some_and(|id| id == e.id))
        .or_else(|| {
            let name = name?.trim().to_lowercase();
            list.iter()
                .filter(|e| e.category == "game")
                .find(|e| !name.is_empty() && e.name.to_lowercase() == name)
        })?;
    let rest = entry
        .url
        .as_deref()?
        .strip_prefix("https://store.steampowered.com/app/")?;
    let digits: String = rest.chars().take_while(char::is_ascii_digit).collect();
    if digits.is_empty() || digits.len() > 10 {
        return None;
    }
    digits.parse().ok()
}

/// An app's own report keeps its own picture; without one, a program on
/// Zrzur's list lends its picture
pub fn with_list_picture(mut activity: DataActivity, entry: Option<&Detectable>) -> DataActivity {
    if activity.large_image.is_some() {
        return activity;
    }
    if let Some(e) = entry.filter(|e| !e.is_user()) {
        activity.large_image = e.icon.clone().filter(|i| i.starts_with("https://"));
    }
    activity
}

/// Program names of the chat app whose presence pipe name the opt-in
/// compatibility uses (its stable, test and canary builds, every system).
/// Never shown to the person.
const OTHER_CHAT_APP: [&str; 10] = [
    "discord",
    "discord.exe",
    "discordptb",
    "discordptb.exe",
    "discordcanary",
    "discordcanary.exe",
    "discord-ptb",
    "discord-canary",
    "discorddevelopment",
    "discorddevelopment.exe",
];

/// Whether that app runs now: then Zrzur steps aside (legal RP-06)
pub fn other_chat_app_running(processes: &[Process]) -> bool {
    processes
        .iter()
        .any(|p| OTHER_CHAT_APP.contains(&p.name.to_lowercase().as_str()))
}

/// Executable names worth a path lookup: named by an entry with a hint
pub fn names_needing_path(list: &[Detectable], platform: Platform) -> HashSet<String> {
    list.iter()
        .filter(|e| needs_path(e))
        .flat_map(|e| names_for(e, platform))
        .collect()
}

#[cfg(test)]
fn https_address(value: &str) -> bool {
    if value.len() > 512 {
        return false;
    }
    url::Url::parse(value).is_ok_and(|u| {
        u.scheme() == "https"
            && u.host_str().is_some_and(|h| !h.is_empty())
            && u.username().is_empty()
    })
}

/// Check a list file: every entry well formed, ids unique
#[cfg(test)]
pub fn validate_list(list: &serde_json::Value) -> Vec<String> {
    let Some(items) = list.as_array() else {
        return vec!["the list is not an array".into()];
    };
    let mut problems = Vec::new();
    let mut ids = HashSet::new();
    for (index, raw) in items.iter().enumerate() {
        let where_ = format!(
            "entry {index} ({})",
            raw.get("id")
                .and_then(|v| v.as_str())
                .unwrap_or("undefined")
        );
        let entry: Detectable = match serde_json::from_value(raw.clone()) {
            Ok(e) => e,
            Err(e) => {
                problems.push(format!("{where_}: {e}"));
                continue;
            }
        };
        let slug_ok = entry.id.split_once('.').is_some_and(|(cat, slug)| {
            (cat == "game" || cat == "app")
                && !slug.is_empty()
                && slug
                    .chars()
                    .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
        });
        if !slug_ok {
            problems.push(format!("{where_}: id must be game.<slug> or app.<slug>"));
        }
        if !ids.insert(entry.id.clone()) {
            problems.push(format!("{where_}: id used twice"));
        }
        if entry.name.is_empty() || entry.name.chars().count() > 128 {
            problems.push(format!("{where_}: name"));
        }
        if entry.category != "game" && entry.category != "app" {
            problems.push(format!("{where_}: category"));
        }
        if !entry.id.starts_with(&format!("{}.", entry.category)) {
            problems.push(format!("{where_}: id does not match category"));
        }
        if !KINDS.contains(&entry.kind.as_str()) {
            problems.push(format!("{where_}: kind"));
        }
        if entry.category == "game" && entry.kind != "Playing" {
            problems.push(format!("{where_}: a game is Playing"));
        }
        let all: Vec<&String> = [&entry.exe.win, &entry.exe.mac, &entry.exe.linux]
            .into_iter()
            .flatten()
            .flatten()
            .collect();
        if all.is_empty() {
            problems.push(format!("{where_}: no executable"));
        }
        for name in &all {
            if name.is_empty() || name.contains(['/', '\\']) {
                problems.push(format!("{where_}: executable {name}"));
            }
        }
        for name in entry.exe.win.iter().flatten() {
            if !name.to_lowercase().ends_with(".exe") {
                problems.push(format!("{where_}: {name} is not an .exe"));
            }
        }
        if entry.url.as_deref().is_some_and(|u| !https_address(u)) {
            problems.push(format!("{where_}: url"));
        }
        if entry.icon.as_deref().is_some_and(|u| !https_address(u)) {
            problems.push(format!("{where_}: icon"));
        }
        if entry.icon.is_some() && entry.icon_source.as_deref().unwrap_or("").is_empty() {
            problems.push(format!("{where_}: icon without its source"));
        }
        if entry.browser.is_some() && (entry.browser != Some(true) || entry.category != "app") {
            problems.push(format!("{where_}: only an app can be a browser"));
        }
        if entry.path.is_some() {
            problems.push(format!("{where_}: path is for added programs only"));
        }
    }
    problems
}

/* Process lists. Each needs no special permission. */

/// `ps -axo pid=,comm=` (macOS): the command is the full path
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn parse_ps(output: &str) -> Vec<Process> {
    output
        .lines()
        .filter_map(|line| {
            let line = line.trim();
            let (pid, path) = line.split_once(char::is_whitespace)?;
            let pid: u32 = pid.parse().ok()?;
            let path = path.trim();
            if path.is_empty() {
                return None;
            }
            let name = path.rsplit('/').next().unwrap_or(path).to_string();
            Some(Process {
                pid,
                name,
                path: Some(path.to_string()),
            })
        })
        .collect()
}

/// Linux: one process from `/proc/<pid>`: the `exe` link when readable
/// (own processes), else `comm`
#[cfg_attr(not(target_os = "linux"), allow(dead_code))]
pub fn proc_entry(pid: u32, exe: Option<&str>, comm: Option<&str>) -> Option<Process> {
    if let Some(exe) = exe {
        let path = exe.strip_suffix(" (deleted)").unwrap_or(exe);
        return Some(Process {
            pid,
            name: path.rsplit('/').next().unwrap_or(path).to_string(),
            path: Some(path.to_string()),
        });
    }
    let name = comm?.trim();
    (!name.is_empty()).then(|| Process {
        pid,
        name: name.to_string(),
        path: None,
    })
}

/// A program the person added from the running list
pub fn user_entry(
    index: u32,
    process: &Process,
    platform: Platform,
    name: &str,
    kind: &str,
) -> Detectable {
    let folder = process.path.as_ref().map(|p| {
        let p = norm(p);
        match p.rfind('/') {
            Some(at) => p[..at].to_string(),
            None => String::new(),
        }
    });
    let mut exe = Exe::default();
    let names = Some(vec![process.name.clone()]);
    match platform {
        Platform::Win => exe.win = names,
        Platform::Mac => exe.mac = names,
        Platform::Linux => exe.linux = names,
    }
    let name: String = name.trim().chars().take(128).collect();
    Detectable {
        id: format!("user.{index}"),
        name: if name.is_empty() {
            process.name.clone()
        } else {
            name
        },
        category: if kind == "Playing" { "game" } else { "app" }.into(),
        kind: kind.into(),
        exe,
        // the folder it ran from, so a different program with the same
        // name does not count
        hint: folder.map(|f| vec![f]),
        url: None,
        icon: None,
        icon_source: None,
        browser: None,
        // for its own icon in the settings list; never sent anywhere
        path: process.path.clone(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn list() -> Vec<Detectable> {
        super::super::shipped_list().to_vec()
    }
    fn find(id: &str) -> Detectable {
        list().into_iter().find(|e| e.id == id).unwrap()
    }
    fn p(pid: u32, name: &str, path: Option<&str>) -> Process {
        Process {
            pid,
            name: name.into(),
            path: path.map(Into::into),
        }
    }

    #[test]
    fn steam_games_on_the_list_can_be_started_and_nothing_else() {
        let list = list();
        assert_eq!(
            steam_app_of(&list, Some("game.counter-strike-2"), None),
            Some(730)
        );
        assert_eq!(steam_app_of(&list, None, Some("dota 2")), Some(570));
        assert_eq!(steam_app_of(&list, Some("steam://run/1"), None), None);
        assert_eq!(steam_app_of(&list, None, Some("A game nobody lists")), None);
        assert_eq!(steam_app_of(&list, None, None), None);
    }

    #[test]
    fn the_shipped_list_is_well_formed_and_no_id_repeats() {
        let raw: serde_json::Value = serde_json::from_str(super::super::LIST_JSON).unwrap();
        assert_eq!(validate_list(&raw), Vec::<String>::new());
        let l = list();
        assert!(l.len() >= 80);
        assert!(l.iter().any(|e| e.category == "game"));
        assert!(l.iter().any(|e| e.category == "app"));
        assert_eq!(find("app.spotify").kind, "Listening");
        assert_eq!(find("app.visual-studio-code").kind, "Using");
    }

    #[test]
    fn the_list_checker_catches_mistakes() {
        assert!(!validate_list(&serde_json::json!({})).is_empty());
        let bad = serde_json::json!([
            { "id": "game.x", "name": "X", "category": "game", "kind": "Using", "exe": { "win": ["x.exe"] } },
            { "id": "game.x", "name": "X", "category": "game", "kind": "Playing", "exe": { "win": ["x"] } },
            { "id": "nope", "name": "", "category": "other", "kind": "Playing", "exe": {} },
        ]);
        let problems = validate_list(&bad);
        for want in [
            "a game is Playing",
            "id used twice",
            "is not an .exe",
            "no executable",
        ] {
            assert!(problems.iter().any(|p| p.contains(want)), "{want}");
        }
        let base = |id: &str| serde_json::json!({ "id": id, "name": "X", "category": "app", "kind": "Using", "exe": { "win": ["x.exe"] } });
        let mut x = base("app.x");
        x["icon"] = "http://example.com/x.png".into();
        x["iconSource"] = "somewhere".into();
        let mut y = base("app.y");
        y["icon"] = "https://example.com/y.png".into();
        let mut z = base("app.z");
        z["url"] = "javascript:alert(1)".into();
        let w = serde_json::json!({ "id": "game.w", "name": "W", "category": "game", "kind": "Playing", "exe": { "win": ["w.exe"] }, "browser": true });
        let problems = validate_list(&serde_json::json!([x, y, z, w]));
        assert!(problems
            .iter()
            .any(|p| p.contains("app.x") && p.contains("icon")));
        assert!(problems
            .iter()
            .any(|p| p.contains("app.y") && p.contains("source")));
        assert!(problems
            .iter()
            .any(|p| p.contains("app.z") && p.contains("url")));
        assert!(problems
            .iter()
            .any(|p| p.contains("game.w") && p.contains("browser")));
    }

    #[test]
    fn a_match_needs_the_name_and_the_path_hint() {
        let cs2 = find("game.counter-strike-2");
        let real = p(
            1,
            "cs2.exe",
            Some(
                r"D:\Steam\steamapps\common\Counter-Strike Global Offensive\game\bin\win64\cs2.exe",
            ),
        );
        assert!(matches(&cs2, &real, Platform::Win));
        assert!(matches(
            &cs2,
            &Process {
                name: "CS2.EXE".into(),
                ..real.clone()
            },
            Platform::Win
        ));
        assert!(!matches(
            &cs2,
            &p(2, "cs2.exe", Some(r"C:\Users\me\Downloads\cs2.exe")),
            Platform::Win
        ));
        assert!(!matches(&cs2, &p(3, "cs2.exe", None), Platform::Win));
        assert!(!matches(&cs2, &real, Platform::Mac), "names are per system");
    }

    #[test]
    fn games_come_before_apps_entries_can_be_turned_off_or_renamed() {
        let l = list();
        let running = [
            p(
                10,
                "Code.exe",
                Some(r"C:\Users\me\AppData\Local\Programs\Microsoft VS Code\Code.exe"),
            ),
            p(
                11,
                "cs2.exe",
                Some("E:/SteamLibrary/steamapps/common/cs2/cs2.exe"),
            ),
        ];
        let none = Overrides::new();
        assert_eq!(
            detect(&running, &l, &none, Platform::Win).unwrap().entry.id,
            "game.counter-strike-2"
        );
        let mut off = Overrides::new();
        off.insert(
            "game.counter-strike-2".into(),
            Override {
                off: Some(true),
                name: None,
            },
        );
        assert_eq!(
            detect(&running, &l, &off, Platform::Win).unwrap().entry.id,
            "app.visual-studio-code"
        );
        let mut renamed = Overrides::new();
        renamed.insert(
            "game.counter-strike-2".into(),
            Override {
                name: Some("CS".into()),
                off: None,
            },
        );
        let r = detect(&running, &l, &renamed, Platform::Win).unwrap();
        assert_eq!((r.entry.name.as_str(), r.pid), ("CS", 11));
        assert!(detect(&[], &l, &none, Platform::Win).is_none());
    }

    #[test]
    fn macos_and_linux_paths_match_their_hints() {
        let l = list();
        let none = Overrides::new();
        let mac = parse_ps("  501 /Applications/Visual Studio Code.app/Contents/MacOS/Electron\n  77 /usr/sbin/cfprefsd\n");
        assert_eq!(mac.len(), 2);
        assert_eq!(
            detect(&mac, &l, &none, Platform::Mac).unwrap().entry.id,
            "app.visual-studio-code"
        );
        let linux: Vec<Process> = [
            proc_entry(900, Some("/usr/share/code/code"), None),
            proc_entry(901, None, Some("bash\n")),
        ]
        .into_iter()
        .flatten()
        .collect();
        assert_eq!(
            detect(&linux, &l, &none, Platform::Linux).unwrap().entry.id,
            "app.visual-studio-code"
        );
        assert_eq!(
            proc_entry(901, None, Some("bash\n")),
            Some(p(901, "bash", None))
        );
        assert_eq!(
            proc_entry(902, Some("/opt/x/y (deleted)"), None)
                .unwrap()
                .path
                .as_deref(),
            Some("/opt/x/y")
        );
        assert_eq!(proc_entry(903, None, None), None);
        let names = names_needing_path(&l, Platform::Win);
        assert!(names.contains("cs2.exe"));
        assert!(!names.contains("explorer.exe"));
    }

    #[test]
    fn a_program_the_person_adds_keeps_its_folder_and_path() {
        let e = user_entry(
            3,
            &p(5, "MyGame.exe", Some(r"C:\Games\My Game\MyGame.exe")),
            Platform::Win,
            "  My Game  ",
            "Playing",
        );
        assert_eq!(
            (e.id.as_str(), e.name.as_str(), e.category.as_str()),
            ("user.3", "My Game", "game")
        );
        assert_eq!(e.hint, Some(vec!["c:/games/my game".to_string()]));
        assert!(matches(
            &e,
            &p(6, "mygame.exe", Some(r"C:\Games\My Game\MyGame.exe")),
            Platform::Win
        ));
        assert!(!matches(
            &e,
            &p(7, "MyGame.exe", Some(r"C:\Temp\MyGame.exe")),
            Platform::Win
        ));
        assert_eq!(
            user_entry(0, &p(1, "tool", None), Platform::Linux, "", "Using").name,
            "tool"
        );
        let mine = user_entry(
            1,
            &p(5, "Mine.exe", Some("C:/Games/Mine.exe")),
            Platform::Win,
            "Mine",
            "Using",
        );
        assert_eq!(mine.path.as_deref(), Some("C:/Games/Mine.exe"));
        assert_eq!(desktop_activity(&mine, false, "t").large_image, None);
    }

    #[test]
    fn every_entry_links_its_page_and_pictures_are_bare_logos() {
        let l = list();
        for e in &l {
            assert!(
                e.url.as_deref().is_some_and(|u| u.starts_with("https://")),
                "{}",
                e.id
            );
            if let Some(icon) = &e.icon {
                assert!(icon.starts_with("https://"), "{}", e.id);
                assert!(e.icon_source.as_deref().unwrap_or("").len() > 5, "{}", e.id);
                assert!(
                    !icon.contains("mzstatic.com"),
                    "{}: an App Store tile",
                    e.id
                );
                if icon.contains("steamstatic.com") {
                    assert!(
                        icon.ends_with("library_600x900.jpg"),
                        "{} keeps its Steam cover",
                        e.id
                    );
                }
            }
        }
        assert!(l.iter().filter(|e| e.icon.is_some()).count() >= 80);
        let mut browsers: Vec<&str> = l
            .iter()
            .filter(|e| e.browser == Some(true))
            .map(|e| e.id.as_str())
            .collect();
        browsers.sort();
        assert_eq!(
            browsers,
            [
                "app.brave",
                "app.firefox",
                "app.google-chrome",
                "app.microsoft-edge",
                "app.opera"
            ]
        );
    }

    #[test]
    fn browsers_stay_hidden_and_defaults_are_not_stored() {
        let l = list();
        let chrome = find("app.google-chrome");
        let cs2 = find("game.counter-strike-2");
        let on = Override {
            off: Some(false),
            name: None,
        };
        assert!(is_off(&chrome, None));
        assert!(!is_off(&chrome, Some(&on)));
        assert!(!is_off(&cs2, None));
        let running = [p(
            30,
            "chrome.exe",
            Some("C:/Program Files/Google/Chrome/Application/chrome.exe"),
        )];
        assert!(detect(&running, &l, &Overrides::new(), Platform::Win).is_none());
        let mut o = Overrides::new();
        o.insert("app.google-chrome".into(), on.clone());
        assert_eq!(
            detect(&running, &l, &o, Platform::Win).unwrap().entry.id,
            "app.google-chrome"
        );

        assert_eq!(
            next_override(&chrome, None, None, Some(false)),
            Some(on.clone())
        );
        assert_eq!(next_override(&chrome, Some(&on), None, Some(true)), None);
        assert_eq!(
            next_override(&cs2, None, None, Some(true)),
            Some(Override {
                off: Some(true),
                name: None
            })
        );
        assert_eq!(
            next_override(
                &cs2,
                Some(&Override {
                    off: Some(true),
                    name: None
                }),
                None,
                Some(false)
            ),
            None
        );
        assert_eq!(
            next_override(&cs2, None, Some("  CS  "), None),
            Some(Override {
                name: Some("CS".into()),
                off: None
            })
        );
        assert_eq!(
            next_override(
                &cs2,
                Some(&Override {
                    name: Some("CS".into()),
                    off: None
                }),
                Some(""),
                None
            ),
            None
        );
        assert_eq!(
            next_override(&chrome, Some(&on), Some("Web"), None),
            Some(Override {
                off: Some(false),
                name: Some("Web".into())
            })
        );
    }

    #[test]
    fn others_see_the_lists_picture_and_page_never_for_renamed_or_added() {
        let cs2 = find("game.counter-strike-2");
        let since = "2026-11-25T10:00:00.000Z";
        let shown = desktop_activity(&cs2, false, since);
        assert_eq!(shown.kind, "Playing");
        assert_eq!(shown.name.as_deref(), Some("Counter-Strike 2"));
        assert_eq!(shown.large_image, cs2.icon);
        assert_eq!(
            shown.buttons,
            vec![Button {
                label: "store.steampowered.com".into(),
                url: cs2.url.clone().unwrap()
            }]
        );
        let renamed = desktop_activity(
            &Detectable {
                name: "Something".into(),
                ..cs2.clone()
            },
            true,
            since,
        );
        assert_eq!((renamed.large_image, renamed.buttons.len()), (None, 0));
        assert_eq!(
            link_label("https://www.blackmagicdesign.com/products/davinciresolve").as_deref(),
            Some("blackmagicdesign.com")
        );
        assert_eq!(
            link_label("https://a-very-long-subdomain-name.example-company-website.com/"),
            None
        );
        assert_eq!(link_label("not a url"), None);

        let own = DataActivity {
            kind: "Playing".into(),
            large_image: Some("https://cdn.example/own.png".into()),
            ..Default::default()
        };
        assert_eq!(
            with_list_picture(own, Some(&cs2)).large_image.as_deref(),
            Some("https://cdn.example/own.png")
        );
        let bare = DataActivity {
            kind: "Playing".into(),
            ..Default::default()
        };
        assert_eq!(
            with_list_picture(bare.clone(), Some(&cs2)).large_image,
            cs2.icon
        );
        assert_eq!(with_list_picture(bare.clone(), None).large_image, None);
        let user = Detectable {
            id: "user.1".into(),
            ..find("app.google-chrome")
        };
        assert_eq!(with_list_picture(bare, Some(&user)).large_image, None);
    }

    #[test]
    fn the_other_chat_app_is_seen_by_its_builds_names() {
        for name in [
            "Discord.exe",
            "DiscordPTB.exe",
            "DiscordCanary.exe",
            "Discord",
            "discord",
            "discord-canary",
        ] {
            assert!(other_chat_app_running(&[p(1, name, None)]), "{name}");
        }
        assert!(!other_chat_app_running(&[
            p(1, "Code.exe", None),
            p(2, "discordbot.exe", None)
        ]));
        assert!(!other_chat_app_running(&[]));
    }
}
