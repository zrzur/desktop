//! The local presence protocol many games already speak (was `frames.ts`
//! and `rpcProtocol.ts`): an 8-byte header (opcode, then payload length,
//! both unsigned 32-bit little endian), then that many bytes of UTF-8 JSON;
//! the handshake, `SET_ACTIVITY`, ping and close. Pure: it takes bytes and
//! gives back frames to send and what changed.
//!
//! Written from the protocol as games use it; no code from any other app.
//! Privacy: an app learns nothing about the person. The `READY` answer
//! carries a placeholder user (some game libraries refuse an answer without
//! one), never the account's id, name or picture.

use serde_json::{json, Map, Value};

use super::detection::{Button, DataActivity, Party};

pub const OP_HANDSHAKE: u32 = 0;
pub const OP_FRAME: u32 = 1;
pub const OP_CLOSE: u32 = 2;
pub const OP_PING: u32 = 3;
pub const OP_PONG: u32 = 4;

/// Largest payload accepted (an activity is well under 2 KiB)
pub const MAX_PAYLOAD: usize = 64 * 1024;
/// Most bytes kept waiting for the rest of a frame
const MAX_BUFFERED: usize = MAX_PAYLOAD + 8;

#[derive(Clone, Debug, PartialEq)]
pub struct Frame {
    pub op: u32,
    pub data: Value,
}

/// Why a connection is closed
#[derive(Debug, PartialEq, Eq)]
pub enum FrameError {
    TooLarge,
    BadOpcode,
    BadJson,
    BadPayload,
}

pub fn encode_frame(op: u32, data: &Value) -> Vec<u8> {
    let body = if data.is_null() {
        b"{}".to_vec()
    } else {
        serde_json::to_vec(data).unwrap_or_else(|_| b"{}".to_vec())
    };
    let mut out = Vec::with_capacity(8 + body.len());
    out.extend_from_slice(&op.to_le_bytes());
    out.extend_from_slice(&(body.len() as u32).to_le_bytes());
    out.extend_from_slice(&body);
    out
}

/// Collects bytes from a socket and hands out whole frames. Anything that
/// is not the protocol (an unknown opcode, a payload over `MAX_PAYLOAD`,
/// text that is not a JSON object) is an error: the caller closes the
/// connection then; nothing is kept.
#[derive(Default)]
pub struct FrameReader {
    buffer: Vec<u8>,
}

impl FrameReader {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Frame>, FrameError> {
        if self.buffer.len() + chunk.len() > MAX_BUFFERED {
            self.buffer.clear();
            return Err(FrameError::TooLarge);
        }
        self.buffer.extend_from_slice(chunk);
        let mut frames = Vec::new();
        while self.buffer.len() >= 8 {
            let op = u32::from_le_bytes(self.buffer[0..4].try_into().unwrap());
            let length = u32::from_le_bytes(self.buffer[4..8].try_into().unwrap()) as usize;
            if op > OP_PONG {
                self.buffer.clear();
                return Err(FrameError::BadOpcode);
            }
            if length > MAX_PAYLOAD {
                self.buffer.clear();
                return Err(FrameError::TooLarge);
            }
            if self.buffer.len() < 8 + length {
                break;
            }
            let body: Vec<u8> = self.buffer.drain(..8 + length).skip(8).collect();
            let data: Value = match serde_json::from_slice(&body) {
                Ok(v) => v,
                Err(_) => {
                    self.buffer.clear();
                    return Err(FrameError::BadJson);
                }
            };
            if !data.is_object() {
                self.buffer.clear();
                return Err(FrameError::BadPayload);
            }
            frames.push(Frame { op, data });
        }
        Ok(frames)
    }

    /// Bytes waiting for the rest of a frame
    #[cfg(test)]
    pub fn pending(&self) -> usize {
        self.buffer.len()
    }
}

/* The server's text rule */

/// Unicode format characters (category Cf), as the server removes them
fn is_format(c: char) -> bool {
    matches!(c as u32,
        0x00AD | 0x0600..=0x0605 | 0x061C | 0x06DD | 0x070F | 0x0890..=0x0891 | 0x08E2
        | 0x180E | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x2064 | 0x2066..=0x206F
        | 0xFEFF | 0xFFF9..=0xFFFB | 0x110BD | 0x110CD | 0x13430..=0x1343F
        | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0001 | 0xE0020..=0xE007F)
}

/// The server's rule for shown text (backend `util::activity::hidden_char`):
/// control characters and line or paragraph separators become spaces,
/// format characters (bidi overrides and isolates, zero-width spaces, the
/// byte order mark, tags) go; the zero-width joiner and non-joiner stay.
pub fn clean_text(value: &str) -> String {
    value
        .chars()
        .filter_map(|c| {
            if c.is_control() || c == '\u{2028}' || c == '\u{2029}' {
                Some(' ')
            } else if is_format(c) && c != '\u{200C}' && c != '\u{200D}' {
                None
            } else {
                Some(c)
            }
        })
        .collect::<String>()
        .trim()
        .to_string()
}

const TEXT_MAX: usize = 128;
const LABEL_MAX: usize = 32;
const URL_MAX: usize = 512;

pub fn text(value: Option<&Value>, max: usize) -> Option<String> {
    let clean = clean_text(value?.as_str()?);
    if clean.is_empty() {
        return None;
    }
    Some(
        clean
            .chars()
            .take(max)
            .collect::<String>()
            .trim()
            .to_string(),
    )
}

fn https_url(value: Option<&Value>) -> Option<String> {
    let url = value?.as_str()?.trim();
    if url.len() > URL_MAX || !url.starts_with("https://") {
        return None;
    }
    let parsed = url::Url::parse(url).ok()?;
    (parsed.scheme() == "https"
        && parsed.host_str().is_some_and(|h| !h.is_empty())
        && parsed.username().is_empty())
    .then(|| url.to_string())
}

/// Milliseconds since 1970 as an ISO time, as JavaScript writes it
/// (`2026-11-25T10:00:00.000Z`)
pub fn iso_time(ms: i64) -> Option<String> {
    // JavaScript dates end at ±8.64e15 ms
    if !(0..=8_640_000_000_000_000).contains(&ms) {
        return None;
    }
    let days = ms.div_euclid(86_400_000);
    let rest = ms.rem_euclid(86_400_000);
    // days to a civil date (H. Hinnant's algorithm)
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    if y > 9999 {
        return None;
    }
    Some(format!(
        "{y:04}-{m:02}-{d:02}T{:02}:{:02}:{:02}.{:03}Z",
        rest / 3_600_000,
        rest / 60_000 % 60,
        rest / 1000 % 60,
        rest % 1000
    ))
}

pub fn now_iso() -> String {
    let ms = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0);
    iso_time(ms).unwrap_or_default()
}

/// Seconds or milliseconds since 1970 (games send both) to an ISO time
pub fn time_of(value: Option<&Value>) -> Option<String> {
    let v = value?.as_f64()?;
    if !v.is_finite() || v <= 0.0 {
        return None;
    }
    let ms = if v < 1e12 { v * 1000.0 } else { v };
    iso_time(ms.floor() as i64)
}

/// The numbers games send for the kind of activity
fn type_of(number: i64) -> Option<&'static str> {
    Some(match number {
        0 => "Playing",
        1 => "Streaming",
        2 => "Listening",
        3 => "Watching",
        5 => "Competing",
        _ => return None,
    })
}

/// Turn an activity as games send it into Zrzur's shape. Picture keys that
/// are not `https://` addresses mean pictures uploaded to another service:
/// they are left out. The name comes from the app or, when missing, from
/// what the desktop knows about the program (the caller fills it).
pub fn to_data_activity(raw: &Value) -> Option<DataActivity> {
    let a = raw.as_object()?;
    let empty = Map::new();
    let timestamps = a
        .get("timestamps")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    let assets = a.get("assets").and_then(Value::as_object).unwrap_or(&empty);
    let buttons: Vec<Button> = a
        .get("buttons")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .filter_map(|b| {
                    let b = b.as_object()?;
                    Some(Button {
                        label: text(b.get("label"), LABEL_MAX)?,
                        url: https_url(b.get("url"))?,
                    })
                })
                .take(2)
                .collect()
        })
        .unwrap_or_default();
    // a number as games send it, or Zrzur's own name (our extensions say
    // "Using" for an editor or a browser)
    let kind = match a.get("type") {
        Some(Value::Number(n)) => n
            .as_f64()
            .filter(|f| f.fract() == 0.0)
            .and_then(|f| type_of(f as i64)),
        Some(Value::String(s)) => [
            "Playing",
            "Streaming",
            "Listening",
            "Watching",
            "Competing",
            "Using",
        ]
        .into_iter()
        .find(|k| k == s),
        _ => None,
    }
    .unwrap_or("Playing");
    let start = time_of(timestamps.get("start"));
    let end =
        time_of(timestamps.get("end")).filter(|end| start.as_ref().is_none_or(|start| end > start));
    Some(DataActivity {
        kind: kind.into(),
        name: text(a.get("name"), TEXT_MAX),
        details: text(a.get("details"), TEXT_MAX),
        state: text(a.get("state"), TEXT_MAX),
        started_at: start,
        ends_at: end,
        application_id: None,
        large_image: https_url(assets.get("large_image")),
        large_text: text(assets.get("large_text"), TEXT_MAX),
        small_image: https_url(assets.get("small_image")),
        small_text: text(assets.get("small_text"), TEXT_MAX),
        buttons,
        party: party_of(a.get("party")),
        joinable: join_secret_of(raw).is_some(),
    })
}

/// Biggest party taken from a game
const PARTY_MAX: u64 = 100;
/// Longest join secret taken from a game
pub const SECRET_MAX: usize = 256;

/// `party.size` as games send it: `[in it, room for]`
fn party_of(value: Option<&Value>) -> Option<Party> {
    let size = value?.get("size")?.as_array()?;
    let (Some(now), Some(max)) = (
        size.first().and_then(Value::as_u64),
        size.get(1).and_then(Value::as_u64),
    ) else {
        return None;
    };
    (now >= 1 && now <= max && max <= PARTY_MAX).then_some(Party {
        size: now as u32,
        max: max as u32,
    })
}

/// The join secret a game set (`secrets.join`): one line, at most 256
/// bytes. It stays in this app; only "there is one" goes to the server.
pub fn join_secret_of(raw: &Value) -> Option<String> {
    let secret = raw.get("secrets")?.get("join")?.as_str()?;
    (!secret.is_empty() && secret.len() <= SECRET_MAX && !secret.chars().any(char::is_control))
        .then(|| secret.to_string())
}

/// Events a game may subscribe to; only `ACTIVITY_JOIN` is ever sent
const EVENTS: [&str; 3] = [
    "ACTIVITY_JOIN",
    "ACTIVITY_JOIN_REQUEST",
    "ACTIVITY_SPECTATE",
];

/// The frame that hands a join secret to a game
pub fn join_dispatch(secret: &str) -> Frame {
    Frame {
        op: OP_FRAME,
        data: json!({ "cmd": "DISPATCH", "evt": "ACTIVITY_JOIN", "nonce": null,
            "data": { "secret": secret } }),
    }
}

/// Ids only Zrzur's own parts may use
pub const RESERVED_CLIENT_IDS: [&str; 2] = ["zrzur", "zrzur-browser-extension"];

/// A client id: what the app calls itself; short and plain
fn client_id_of(value: Option<&Value>) -> Option<String> {
    let id = match value? {
        Value::String(s) => s.trim().to_string(),
        Value::Number(n) => n.to_string(),
        _ => return None,
    };
    let plain = !id.is_empty()
        && id.len() <= 64
        && id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'));
    (plain && !RESERVED_CLIENT_IDS.contains(&id.to_lowercase().as_str())).then_some(id)
}

/// What the connection did
#[derive(Clone, Debug, PartialEq)]
pub enum Change {
    Ready {
        client_id: String,
    },
    /// `activity: None`: the app cleared its activity. `secret`: the join
    /// secret it set, kept by this app only.
    Activity {
        client_id: String,
        pid: Option<u32>,
        activity: Option<Box<DataActivity>>,
        secret: Option<String>,
    },
    /// The game listens (or stopped listening) for `ACTIVITY_JOIN`
    JoinListener {
        on: bool,
    },
    Close,
}

#[derive(Debug, Default)]
pub struct Step {
    pub send: Vec<Frame>,
    pub changes: Vec<Change>,
    pub close: bool,
}

fn closing(code: u32, message: &str) -> Step {
    Step {
        send: vec![Frame {
            op: OP_CLOSE,
            data: json!({ "code": code, "message": message }),
        }],
        changes: vec![Change::Close],
        close: true,
    }
}

/// A placeholder: apps never learn who is signed in
fn placeholder_user() -> Value {
    json!({
        "id": "0", "username": "zrzur", "discriminator": "0", "global_name": null,
        "avatar": null, "bot": false, "flags": 0, "premium_type": 0
    })
}

/// The state of one connection
#[derive(Default)]
pub struct Connection {
    pub client_id: Option<String>,
    /// On the common-name pipe, games expect a fuller `READY` answer (a
    /// placeholder user and empty hosts), kept only there for interop;
    /// Zrzur's own pipe answers with the version alone.
    compat: bool,
}

impl Connection {
    pub fn new(compat: bool) -> Self {
        Connection {
            client_id: None,
            compat,
        }
    }

    pub fn receive(&mut self, frame: &Frame) -> Step {
        let data = &frame.data;
        let Some(client_id) = self.client_id.clone() else {
            if frame.op != OP_HANDSHAKE {
                return closing(1003, "handshake first");
            }
            let id = client_id_of(data.get("client_id"));
            let version = match data.get("v") {
                None | Some(Value::Null) => Some(1.0),
                Some(Value::Number(n)) => n.as_f64(),
                Some(Value::String(s)) => s.trim().parse::<f64>().ok(),
                _ => None,
            };
            let (Some(id), Some(1.0)) = (id, version) else {
                return closing(4000, "invalid client id or version");
            };
            self.client_id = Some(id.clone());
            let ready = if self.compat {
                json!({
                    "v": 1,
                    "config": { "cdn_host": "", "api_endpoint": "", "environment": "production" },
                    "user": placeholder_user(),
                })
            } else {
                json!({ "v": 1 })
            };
            return Step {
                send: vec![Frame {
                    op: OP_FRAME,
                    data: json!({ "cmd": "DISPATCH", "evt": "READY", "nonce": null, "data": ready }),
                }],
                changes: vec![Change::Ready { client_id: id }],
                close: false,
            };
        };
        match frame.op {
            OP_PING => Step {
                send: vec![Frame {
                    op: OP_PONG,
                    data: data.clone(),
                }],
                ..Default::default()
            },
            OP_CLOSE => Step {
                changes: vec![Change::Close],
                close: true,
                ..Default::default()
            },
            OP_HANDSHAKE => closing(1003, "already shook hands"),
            OP_FRAME => {
                let nonce = data.get("nonce").cloned().unwrap_or(Value::Null);
                let cmd = data.get("cmd").and_then(Value::as_str);
                if matches!(cmd, Some("SUBSCRIBE" | "UNSUBSCRIBE")) {
                    let cmd = cmd.unwrap_or_default();
                    let evt = data.get("evt").and_then(Value::as_str).unwrap_or_default();
                    if !EVENTS.contains(&evt) {
                        return Step {
                            send: vec![Frame {
                                op: OP_FRAME,
                                data: json!({ "cmd": cmd, "evt": "ERROR", "nonce": nonce,
                                    "data": { "code": 4000, "message": "unknown event" } }),
                            }],
                            ..Default::default()
                        };
                    }
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": cmd, "evt": null, "nonce": nonce,
                                "data": { "evt": evt } }),
                        }],
                        changes: if evt == "ACTIVITY_JOIN" {
                            vec![Change::JoinListener {
                                on: cmd == "SUBSCRIBE",
                            }]
                        } else {
                            vec![]
                        },
                        close: false,
                    };
                }
                if cmd != Some("SET_ACTIVITY") {
                    let cmd = data
                        .get("cmd")
                        .and_then(Value::as_str)
                        .map(|c| Value::from(c.chars().take(32).collect::<String>()))
                        .unwrap_or(Value::Null);
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": cmd, "evt": "ERROR", "nonce": nonce,
                                "data": { "code": 4000, "message": "only SET_ACTIVITY is supported" } }),
                        }],
                        ..Default::default()
                    };
                }
                let args = data.get("args").cloned().unwrap_or(json!({}));
                let pid = args
                    .get("pid")
                    .and_then(Value::as_f64)
                    .filter(|p| p.fract() == 0.0 && *p > 0.0 && *p <= u32::MAX as f64)
                    .map(|p| p as u32);
                let raw = args.get("activity").cloned().unwrap_or(Value::Null);
                if raw.is_null() {
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce, "data": null }),
                        }],
                        changes: vec![Change::Activity {
                            client_id,
                            pid,
                            activity: None,
                            secret: None,
                        }],
                        close: false,
                    };
                }
                let Some(activity) = to_data_activity(&raw) else {
                    return Step {
                        send: vec![Frame {
                            op: OP_FRAME,
                            data: json!({ "cmd": "SET_ACTIVITY", "evt": "ERROR", "nonce": nonce,
                                "data": { "code": 4000, "message": "activity is not an object" } }),
                        }],
                        ..Default::default()
                    };
                };
                Step {
                    send: vec![Frame {
                        op: OP_FRAME,
                        data: json!({ "cmd": "SET_ACTIVITY", "evt": null, "nonce": nonce, "data": raw }),
                    }],
                    changes: vec![Change::Activity {
                        client_id,
                        pid,
                        activity: Some(Box::new(activity)),
                        secret: join_secret_of(&raw),
                    }],
                    close: false,
                }
            }
            _ => Step {
                changes: vec![Change::Close],
                close: true,
                ..Default::default()
            },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(c: &mut Connection, id: &str) -> Step {
        c.receive(&Frame {
            op: OP_HANDSHAKE,
            data: json!({ "v": 1, "client_id": id }),
        })
    }

    #[test]
    fn a_frame_survives_the_trip_in_any_number_of_pieces() {
        let bytes = encode_frame(OP_FRAME, &json!({ "cmd": "SET_ACTIVITY", "nonce": "1" }));
        assert_eq!(
            u32::from_le_bytes(bytes[0..4].try_into().unwrap()),
            OP_FRAME
        );
        assert_eq!(
            u32::from_le_bytes(bytes[4..8].try_into().unwrap()) as usize,
            bytes.len() - 8
        );
        let whole = FrameReader::default().push(&bytes).unwrap();
        assert_eq!(
            whole,
            vec![Frame {
                op: OP_FRAME,
                data: json!({ "cmd": "SET_ACTIVITY", "nonce": "1" })
            }]
        );
        let mut reader = FrameReader::default();
        let mut out = Vec::new();
        for b in &bytes {
            out.extend(reader.push(&[*b]).unwrap());
        }
        assert_eq!((out.len(), reader.pending()), (1, 0));
        let mut two = encode_frame(OP_PING, &json!({ "a": 1 }));
        two.extend(encode_frame(OP_CLOSE, &json!({})));
        let ops: Vec<u32> = FrameReader::default()
            .push(&two)
            .unwrap()
            .iter()
            .map(|f| f.op)
            .collect();
        assert_eq!(ops, [OP_PING, OP_CLOSE]);
    }

    #[test]
    fn oversized_and_bad_frames_end_the_connection() {
        let mut header = OP_FRAME.to_le_bytes().to_vec();
        header.extend(((MAX_PAYLOAD + 1) as u32).to_le_bytes());
        assert_eq!(
            FrameReader::default().push(&header),
            Err(FrameError::TooLarge)
        );
        assert_eq!(
            FrameReader::default().push(&vec![0; MAX_PAYLOAD + 64]),
            Err(FrameError::TooLarge)
        );
        let mut unknown = 9u32.to_le_bytes().to_vec();
        unknown.extend(0u32.to_le_bytes());
        assert_eq!(
            FrameReader::default().push(&unknown),
            Err(FrameError::BadOpcode)
        );
        let mut not_json = vec![1, 0, 0, 0, 3, 0, 0, 0];
        not_json.extend(b"{{{");
        assert_eq!(
            FrameReader::default().push(&not_json),
            Err(FrameError::BadJson)
        );
        for body in ["[1,2]", "42", "null", "\"text\""] {
            let mut f = OP_FRAME.to_le_bytes().to_vec();
            f.extend((body.len() as u32).to_le_bytes());
            f.extend(body.as_bytes());
            assert_eq!(
                FrameReader::default().push(&f),
                Err(FrameError::BadPayload),
                "{body}"
            );
        }
        let bytes = encode_frame(OP_FRAME, &json!({ "x": "y".repeat(100) }));
        let mut reader = FrameReader::default();
        assert!(reader.push(&bytes[..20]).unwrap().is_empty());
        assert_eq!(reader.pending(), 20);
        assert_eq!(reader.push(&bytes[20..]).unwrap().len(), 1);
    }

    #[test]
    fn ready_carries_the_version_alone_or_a_placeholder_never_the_account() {
        let own = hello(&mut Connection::new(false), "1234567890");
        assert!(!own.close);
        assert_eq!(own.send[0].data["evt"], "READY");
        assert_eq!(own.send[0].data["data"], json!({ "v": 1 }));
        assert_eq!(
            own.changes,
            vec![Change::Ready {
                client_id: "1234567890".into()
            }]
        );
        let compat = hello(&mut Connection::new(true), "1234567890");
        assert_eq!(compat.send[0].data["data"]["user"]["id"], "0");
        assert_eq!(compat.send[0].data["data"]["config"]["api_endpoint"], "");
    }

    #[test]
    fn reserved_ids_bad_ids_and_order() {
        for id in RESERVED_CLIENT_IDS {
            assert!(hello(&mut Connection::default(), id).close, "{id}");
            assert!(
                hello(&mut Connection::default(), &id.to_uppercase()).close,
                "{id}"
            );
        }
        assert!(!hello(&mut Connection::default(), "zrzur-vscode").close);
        let first = Connection::default().receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "SET_ACTIVITY", "args": { "activity": { "details": "x" } } }),
        });
        assert!(first.close);
        for bad in [
            json!(""),
            json!("a b"),
            json!("x".repeat(65)),
            json!("../pipe"),
            json!(null),
            json!({ "id": 1 }),
        ] {
            let step = Connection::default().receive(&Frame {
                op: OP_HANDSHAKE,
                data: json!({ "v": 1, "client_id": bad }),
            });
            assert!(step.close, "{bad}");
        }
        let v2 = Connection::default().receive(&Frame {
            op: OP_HANDSHAKE,
            data: json!({ "v": 2, "client_id": "1" }),
        });
        assert!(v2.close);
        let mut c = Connection::default();
        hello(&mut c, "1");
        assert!(hello(&mut c, "1").close);
    }

    #[test]
    fn texts_follow_the_servers_rule() {
        assert_eq!(clean_text("Game\u{202E}gnp.exe"), "Gamegnp.exe");
        assert_eq!(clean_text("Ga\u{200B}me"), "Game");
        assert_eq!(clean_text("Ga\u{FEFF}me\u{2066}"), "Game");
        assert_eq!(clean_text("Line\u{2028}break"), "Line break");
        assert_eq!(clean_text("Para\u{2029}graph"), "Para graph");
        assert_eq!(clean_text("Tab\there"), "Tab here");
        assert_eq!(clean_text("می\u{200C}خواهم"), "می\u{200C}خواهم");
        assert_eq!(clean_text("👩\u{200D}💻"), "👩\u{200D}💻");
        let a = to_data_activity(&json!({ "details": "Lev\u{202E}el 3", "state": "\u{200B}" }))
            .unwrap();
        assert_eq!(a.details.as_deref(), Some("Level 3"));
        assert_eq!(a.state, None);
    }

    #[test]
    fn a_join_secret_stays_here_and_only_says_joinable() {
        let mut c = Connection::new(false);
        hello(&mut c, "moon-cats");
        let step = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "SET_ACTIVITY", "nonce": "1", "args": { "pid": 7, "activity": {
                "details": "In a lobby", "party": { "id": "p1", "size": [2, 4] },
                "secrets": { "join": "lobby:4f2a", "spectate": "watch:1" } } } }),
        });
        let Change::Activity {
            activity, secret, ..
        } = &step.changes[0]
        else {
            panic!("an activity")
        };
        let activity = activity.as_ref().unwrap();
        assert_eq!(secret.as_deref(), Some("lobby:4f2a"));
        assert!(activity.joinable);
        assert_eq!(activity.party, Some(Party { size: 2, max: 4 }));
        let sent = serde_json::to_string(activity.as_ref()).unwrap();
        assert!(
            !sent.contains("lobby:4f2a"),
            "the server never gets the secret"
        );
        assert!(sent.contains("\"joinable\":true"));

        // nonsense parties and secrets are dropped
        for (party, secret) in [
            (json!({ "size": [5, 4] }), json!("a\nb")),
            (json!({ "size": [0, 4] }), json!("x".repeat(257))),
            (json!({ "size": [1, 101] }), json!(42)),
        ] {
            let raw = json!({ "party": party, "secrets": { "join": secret } });
            let a = to_data_activity(&raw).unwrap();
            assert_eq!(a.party, None);
            assert!(!a.joinable);
            assert_eq!(join_secret_of(&raw), None);
        }
    }

    #[test]
    fn games_subscribe_to_joins_and_get_the_secret_as_the_protocol_says() {
        let mut c = Connection::new(true);
        hello(&mut c, "moon-cats");
        let step = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "SUBSCRIBE", "evt": "ACTIVITY_JOIN", "nonce": "s1", "args": {} }),
        });
        assert_eq!(step.send[0].data["data"]["evt"], "ACTIVITY_JOIN");
        assert_eq!(step.send[0].data["nonce"], "s1");
        assert!(matches!(
            step.changes[..],
            [Change::JoinListener { on: true }]
        ));
        // asking for requests or spectating is answered, nothing more
        let step = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "SUBSCRIBE", "evt": "ACTIVITY_SPECTATE", "nonce": "s2" }),
        });
        assert!(step.send[0].data["evt"].is_null());
        assert!(step.changes.is_empty());
        let step = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "SUBSCRIBE", "evt": "MESSAGE_CREATE", "nonce": "s3" }),
        });
        assert_eq!(step.send[0].data["evt"], "ERROR");
        let step = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "UNSUBSCRIBE", "evt": "ACTIVITY_JOIN", "nonce": "s4" }),
        });
        assert!(matches!(
            step.changes[..],
            [Change::JoinListener { on: false }]
        ));

        let frame = join_dispatch("lobby:4f2a");
        assert_eq!(frame.data["cmd"], "DISPATCH");
        assert_eq!(frame.data["evt"], "ACTIVITY_JOIN");
        assert_eq!(frame.data["data"]["secret"], "lobby:4f2a");
    }

    #[test]
    fn set_activity_becomes_an_activity_null_clears_it_ping_gets_a_pong() {
        let mut c = Connection::default();
        hello(&mut c, "1234567890");
        let start = 1_700_000_000i64;
        let step = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "SET_ACTIVITY", "nonce": "n1", "args": { "pid": 4242, "activity": {
                "details": "Ranked match", "state": "In a party (2 of 5)", "timestamps": { "start": start },
                "assets": { "large_image": "map_dust", "large_text": "Dust", "small_image": "https://img.example/rank.png" },
                "buttons": [{ "label": "Watch", "url": "https://example.com/watch" }, { "label": "Bad", "url": "http://x.example" }]
            } } }),
        });
        assert_eq!(step.send[0].data["nonce"], "n1");
        let Change::Activity {
            pid,
            activity: Some(a),
            ..
        } = &step.changes[0]
        else {
            panic!()
        };
        assert_eq!(*pid, Some(4242));
        assert_eq!(
            (a.kind.as_str(), a.details.as_deref()),
            ("Playing", Some("Ranked match"))
        );
        assert_eq!(a.started_at.as_deref(), Some("2023-11-14T22:13:20.000Z"));
        assert_eq!(
            a.large_image, None,
            "a picture key of another service is dropped"
        );
        assert_eq!(
            a.small_image.as_deref(),
            Some("https://img.example/rank.png")
        );
        assert_eq!(
            a.buttons,
            vec![Button {
                label: "Watch".into(),
                url: "https://example.com/watch".into()
            }]
        );
        let cleared = c.receive(&Frame { op: OP_FRAME, data: json!({ "cmd": "SET_ACTIVITY", "nonce": "n2", "args": { "pid": 4242, "activity": null } }) });
        assert!(matches!(
            &cleared.changes[0],
            Change::Activity { activity: None, .. }
        ));
        let pong = c.receive(&Frame {
            op: OP_PING,
            data: json!({ "t": 1 }),
        });
        assert_eq!(
            (pong.send[0].op, &pong.send[0].data),
            (OP_PONG, &json!({ "t": 1 }))
        );
        let other = c.receive(&Frame {
            op: OP_FRAME,
            data: json!({ "cmd": "AUTHORIZE", "nonce": "n3" }),
        });
        assert_eq!(other.send[0].data["evt"], "ERROR");
        assert!(other.changes.is_empty());
    }

    #[test]
    fn texts_are_one_line_cut_to_length_and_times_take_seconds_or_ms() {
        let a = to_data_activity(
            &json!({ "type": 2, "name": " Song\nname ", "details": "d".repeat(400),
            "timestamps": { "start": 1_700_000_000_000i64, "end": 1_699_000_000_000i64 } }),
        )
        .unwrap();
        assert_eq!(a.kind, "Listening");
        assert_eq!(a.name.as_deref(), Some("Song name"));
        assert_eq!(a.details.unwrap().chars().count(), 128);
        assert_eq!(a.ends_at, None, "an end before the start is dropped");
        assert_eq!(
            time_of(Some(&json!(1_700_000_000))),
            time_of(Some(&json!(1_700_000_000_000i64)))
        );
        assert_eq!(time_of(Some(&json!(-5))), None);
        assert_eq!(time_of(Some(&json!("1700000000"))), None);
        assert_eq!(to_data_activity(&Value::Null), None);
        assert_eq!(
            to_data_activity(&json!({ "type": 99 })).unwrap().kind,
            "Playing"
        );
        assert_eq!(
            to_data_activity(&json!({ "type": "Using" })).unwrap().kind,
            "Using"
        );
        assert_eq!(
            to_data_activity(&json!({ "type": "Dancing" }))
                .unwrap()
                .kind,
            "Playing"
        );
    }

    #[test]
    fn iso_times_read_as_javascript_writes_them() {
        assert_eq!(iso_time(0).as_deref(), Some("1970-01-01T00:00:00.000Z"));
        assert_eq!(
            iso_time(1_764_064_800_123).as_deref(),
            Some("2025-11-25T10:00:00.123Z")
        );
        assert_eq!(
            iso_time(951_782_400_000).as_deref(),
            Some("2000-02-29T00:00:00.000Z")
        );
        assert_eq!(iso_time(-1), None);
        assert!(now_iso().ends_with('Z'));
    }
}
