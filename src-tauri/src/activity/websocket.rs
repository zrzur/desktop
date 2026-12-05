//! The smallest WebSocket server the browser extension needs (RFC 6455;
//! was `websocket.ts` and `sites.ts`): the opening handshake, text frames
//! from the client (always masked), text frames back, ping/pong and close.
//! Written here so no library is added. Pure, so the tests check it.
//!
//! Who may connect:
//! - only the loopback address (the server listens on 127.0.0.1 alone);
//! - only a browser extension: the `Origin` header must be
//!   `chrome-extension://<id>` or `moz-extension://<id>`, never a web page,
//!   never a wildcard, never missing;
//! - after pairing, only the origin that was paired (`pairedOrigins`).

use std::collections::HashMap;

use super::detection::DataActivity;
use super::protocol::{clean_text, now_iso};

const GUID: &str = "258EAFA5-E914-47DA-95CA-C5AB0DC85B11";

/// Largest message accepted from the extension
pub const MAX_MESSAGE: usize = 16 * 1024;
/// Largest handshake request
pub const MAX_HANDSHAKE: usize = 8 * 1024;

/// Whether an origin is a browser extension at all
pub fn is_extension_origin(origin: Option<&str>) -> bool {
    let Some(origin) = origin else { return false };
    let Some(id) = origin
        .strip_prefix("chrome-extension://")
        .or_else(|| origin.strip_prefix("moz-extension://"))
    else {
        return false;
    };
    (8..=64).contains(&id.len())
        && id
            .chars()
            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '-')
}

/// Whether this origin may talk: an extension origin, and either one of the
/// paired origins (exact match) or a new one while a pairing code is shown
pub fn origin_allowed(origin: Option<&str>, paired: &[String], pairing: bool) -> bool {
    if !is_extension_origin(origin) {
        return false;
    }
    paired.iter().any(|p| Some(p.as_str()) == origin) || pairing
}

/// A six-digit pairing code, shown in Zrzur's settings. Its randomness is
/// the system's (the keys std draws for each hasher); a code lives five
/// minutes and is dropped after five wrong tries.
pub fn new_pairing_code() -> String {
    use std::hash::{BuildHasher, Hasher};
    let mut h = std::collections::hash_map::RandomState::new().build_hasher();
    h.write_u128(
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_nanos())
            .unwrap_or(0),
    );
    format!("{:06}", h.finish() % 1_000_000)
}

/// Compare a code without telling by the time taken how close it was
pub fn code_matches(expected: Option<&str>, given: Option<&str>) -> bool {
    let (Some(e), Some(g)) = (expected, given) else {
        return false;
    };
    if e.is_empty() || e.len() != g.len() {
        return false;
    }
    e.bytes()
        .zip(g.bytes())
        .fold(0u8, |acc, (a, b)| acc | (a ^ b))
        == 0
}

#[derive(Debug, PartialEq)]
pub enum Handshake {
    Ok { origin: String, response: String },
    Refused { status: u16, response: String },
}

fn refuse(status: u16, reason: &str) -> Handshake {
    Handshake::Refused {
        status,
        response: format!(
            "HTTP/1.1 {status} {reason}\r\nConnection: close\r\nContent-Length: 0\r\n\r\n"
        ),
    }
}

/// Read the opening request (without its closing blank line) and answer it
pub fn handshake(request: &str, allow: impl Fn(Option<&str>) -> bool) -> Handshake {
    if request.len() > MAX_HANDSHAKE {
        return refuse(431, "Request Header Fields Too Large");
    }
    let mut lines = request.split("\r\n");
    if lines.next() != Some("GET / HTTP/1.1") {
        return refuse(400, "Bad Request");
    }
    let mut headers: HashMap<String, String> = HashMap::new();
    for line in lines {
        let Some(at) = line.find(':').filter(|at| *at > 0) else {
            continue;
        };
        let name = line[..at].trim().to_lowercase();
        // no repeated headers
        if headers
            .insert(name, line[at + 1..].trim().to_string())
            .is_some()
        {
            return refuse(400, "Bad Request");
        }
    }
    let h = |k: &str| headers.get(k).map(String::as_str);
    if h("upgrade").map(str::to_lowercase).as_deref() != Some("websocket") {
        return refuse(400, "Bad Request");
    }
    let connection_upgrade = h("connection").is_some_and(|c| {
        c.split(|ch: char| !ch.is_ascii_alphanumeric())
            .any(|w| w.eq_ignore_ascii_case("upgrade"))
    });
    if !connection_upgrade {
        return refuse(400, "Bad Request");
    }
    if h("sec-websocket-version") != Some("13") {
        return refuse(426, "Upgrade Required");
    }
    let key = h("sec-websocket-key").unwrap_or("");
    let key_ok = key.len() == 24
        && key.ends_with("==")
        && key[..22]
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '+' || c == '/');
    if !key_ok {
        return refuse(400, "Bad Request");
    }
    // the browser always sends the extension's origin; nothing else comes in
    let origin = h("origin");
    if !allow(origin) {
        return refuse(403, "Forbidden");
    }
    let host = h("host").unwrap_or("");
    let host_ok = ["127.0.0.1:", "localhost:"].iter().any(|p| {
        host.strip_prefix(p).is_some_and(|port| {
            (2..=5).contains(&port.len()) && port.bytes().all(|b| b.is_ascii_digit())
        })
    });
    if !host_ok {
        return refuse(403, "Forbidden");
    }
    let accept = base64(&sha1(format!("{key}{GUID}").as_bytes()));
    Handshake::Ok {
        origin: origin.unwrap_or_default().to_string(),
        response: format!(
            "HTTP/1.1 101 Switching Protocols\r\nUpgrade: websocket\r\nConnection: Upgrade\r\nSec-WebSocket-Accept: {accept}\r\n\r\n"
        ),
    }
}

#[derive(Debug, PartialEq)]
pub enum Message {
    Text(String),
    Ping(Vec<u8>),
    Close,
}

/// A close code and why
#[derive(Debug, PartialEq)]
pub struct WsError(pub u16);

/// Reads client frames; refuses unmasked, oversized and binary input
#[derive(Default)]
pub struct WsReader {
    buffer: Vec<u8>,
    parts: Vec<u8>,
    in_message: bool,
}

impl WsReader {
    pub fn push(&mut self, chunk: &[u8]) -> Result<Vec<Message>, WsError> {
        if self.buffer.len() + chunk.len() > MAX_MESSAGE + 14 {
            return Err(WsError(1009));
        }
        self.buffer.extend_from_slice(chunk);
        let mut out = Vec::new();
        loop {
            if self.buffer.len() < 2 {
                break;
            }
            let (b0, b1) = (self.buffer[0], self.buffer[1]);
            let fin = b0 & 0x80 != 0;
            if b0 & 0x70 != 0 {
                return Err(WsError(1002));
            }
            let opcode = b0 & 0x0f;
            if b1 & 0x80 == 0 {
                return Err(WsError(1002));
            }
            let mut length = (b1 & 0x7f) as usize;
            let mut offset = 2;
            if length == 126 {
                if self.buffer.len() < 4 {
                    break;
                }
                length = u16::from_be_bytes([self.buffer[2], self.buffer[3]]) as usize;
                offset = 4;
            } else if length == 127 {
                return Err(WsError(1009));
            }
            if length > MAX_MESSAGE {
                return Err(WsError(1009));
            }
            if self.buffer.len() < offset + 4 + length {
                break;
            }
            let mask = [
                self.buffer[offset],
                self.buffer[offset + 1],
                self.buffer[offset + 2],
                self.buffer[offset + 3],
            ];
            let payload: Vec<u8> = self.buffer[offset + 4..offset + 4 + length]
                .iter()
                .enumerate()
                .map(|(i, b)| b ^ mask[i % 4])
                .collect();
            self.buffer.drain(..offset + 4 + length);
            match opcode {
                0x0 | 0x1 => {
                    if opcode == 0x1 && self.in_message {
                        return Err(WsError(1002));
                    }
                    if opcode == 0x0 && !self.in_message {
                        return Err(WsError(1002));
                    }
                    self.in_message = true;
                    self.parts.extend(payload);
                    if self.parts.len() > MAX_MESSAGE {
                        return Err(WsError(1009));
                    }
                    if fin {
                        let text = String::from_utf8_lossy(&self.parts).into_owned();
                        self.parts.clear();
                        self.in_message = false;
                        out.push(Message::Text(text));
                    }
                }
                0x8 => {
                    out.push(Message::Close);
                    return Ok(out);
                }
                0x9 => {
                    if !fin || length > 125 {
                        return Err(WsError(1002));
                    }
                    out.push(Message::Ping(payload));
                }
                0xa => {}
                _ => return Err(WsError(1003)),
            }
        }
        Ok(out)
    }
}

/// A frame from the server (never masked)
pub fn encode_ws(opcode: u8, payload: &[u8]) -> Vec<u8> {
    let len = payload.len();
    let mut out = if len < 126 {
        vec![0x80 | opcode, len as u8]
    } else {
        vec![0x80 | opcode, 126, (len >> 8) as u8, len as u8]
    };
    out.extend_from_slice(payload);
    out
}

pub fn text_frame(value: &serde_json::Value) -> Vec<u8> {
    encode_ws(0x1, value.to_string().as_bytes())
}

pub fn close_frame(code: u16) -> Vec<u8> {
    encode_ws(0x8, &code.to_be_bytes())
}

/* What the extension may report: one site (a domain, never an address or
a title), the name to show and the kind */

const SITE_KINDS: [&str; 5] = ["Watching", "Listening", "Using", "Playing", "Streaming"];

/// A plain domain: letters, digits, dots and dashes, no path, no port
pub fn clean_domain(value: Option<&str>) -> Option<String> {
    let lower = value?.trim().to_lowercase();
    let domain = lower.strip_prefix("www.").unwrap_or(&lower);
    let parts: Vec<&str> = domain.split('.').collect();
    let ok = domain.len() <= 253
        && parts.len() >= 2
        && parts.iter().all(|p| {
            !p.is_empty()
                && !p.starts_with('-')
                && !p.ends_with('-')
                && p.bytes()
                    .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
        });
    ok.then(|| domain.to_string())
}

/// The activity for a site, or `None` to clear
pub fn site_activity(
    site: Option<&str>,
    name: Option<&str>,
    kind: Option<&str>,
) -> Option<DataActivity> {
    let domain = clean_domain(site)?;
    let clean = name.map(clean_text).unwrap_or_default();
    let shown = if clean.is_empty() {
        domain
    } else {
        clean
            .chars()
            .take(64)
            .collect::<String>()
            .trim()
            .to_string()
    };
    let kind = kind.filter(|k| SITE_KINDS.contains(k)).unwrap_or("Using");
    Some(DataActivity {
        kind: kind.into(),
        name: Some(shown),
        started_at: Some(now_iso()),
        ..Default::default()
    })
}

/* SHA-1 and base64 for the accept key alone (RFC 3174, RFC 4648) */

pub fn sha1(data: &[u8]) -> [u8; 20] {
    let mut h: [u32; 5] = [0x67452301, 0xEFCDAB89, 0x98BADCFE, 0x10325476, 0xC3D2E1F0];
    let mut msg = data.to_vec();
    let bits = (data.len() as u64).wrapping_mul(8);
    msg.push(0x80);
    while msg.len() % 64 != 56 {
        msg.push(0);
    }
    msg.extend_from_slice(&bits.to_be_bytes());
    for block in msg.chunks(64) {
        let mut w = [0u32; 80];
        for (i, word) in block.chunks(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..80 {
            w[i] = (w[i - 3] ^ w[i - 8] ^ w[i - 14] ^ w[i - 16]).rotate_left(1);
        }
        let [mut a, mut b, mut c, mut d, mut e] = h;
        for (i, wi) in w.iter().enumerate() {
            let (f, k) = match i {
                0..=19 => ((b & c) | (!b & d), 0x5A827999),
                20..=39 => (b ^ c ^ d, 0x6ED9EBA1),
                40..=59 => ((b & c) | (b & d) | (c & d), 0x8F1BBCDC),
                _ => (b ^ c ^ d, 0xCA62C1D6),
            };
            let t = a
                .rotate_left(5)
                .wrapping_add(f)
                .wrapping_add(e)
                .wrapping_add(k)
                .wrapping_add(*wi);
            e = d;
            d = c;
            c = b.rotate_left(30);
            b = a;
            a = t;
        }
        for (x, y) in h.iter_mut().zip([a, b, c, d, e]) {
            *x = x.wrapping_add(y);
        }
    }
    let mut out = [0u8; 20];
    for (i, v) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&v.to_be_bytes());
    }
    out
}

pub fn base64(data: &[u8]) -> String {
    const T: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for c in data.chunks(3) {
        let n = (c[0] as u32) << 16
            | (*c.get(1).unwrap_or(&0) as u32) << 8
            | *c.get(2).unwrap_or(&0) as u32;
        out.push(T[(n >> 18) as usize & 63] as char);
        out.push(T[(n >> 12) as usize & 63] as char);
        out.push(if c.len() > 1 {
            T[(n >> 6) as usize & 63] as char
        } else {
            '='
        });
        out.push(if c.len() > 2 {
            T[n as usize & 63] as char
        } else {
            '='
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    const KEY: &str = "dGhlIHNhbXBsZSBub25jZQ=="; // RFC 6455 sample nonce, not a secret. gitleaks:allow
    const EXT: &str = "chrome-extension://abcdefghijklmnopabcdefghijklmnop";

    fn request(headers: &[(&str, &str)]) -> String {
        std::iter::once("GET / HTTP/1.1".to_string())
            .chain(headers.iter().map(|(k, v)| format!("{k}: {v}")))
            .collect::<Vec<_>>()
            .join("\r\n")
    }
    fn good() -> Vec<(&'static str, &'static str)> {
        vec![
            ("Host", "127.0.0.1:48653"),
            ("Upgrade", "websocket"),
            ("Connection", "Upgrade"),
            ("Sec-WebSocket-Key", KEY),
            ("Sec-WebSocket-Version", "13"),
            ("Origin", EXT),
        ]
    }
    fn with(k: &'static str, v: &'static str) -> String {
        request(
            &good()
                .into_iter()
                .map(|(a, b)| if a == k { (a, v) } else { (a, b) })
                .collect::<Vec<_>>(),
        )
    }
    fn status(h: Handshake) -> u16 {
        match h {
            Handshake::Ok { .. } => 101,
            Handshake::Refused { status, .. } => status,
        }
    }
    fn client_frame(opcode: u8, text: &[u8], fin: bool, mask: bool) -> Vec<u8> {
        let key = [1u8, 2, 3, 4];
        let len = text.len();
        let mut out = if len < 126 {
            vec![
                (if fin { 0x80 } else { 0 }) | opcode,
                (if mask { 0x80 } else { 0 }) | len as u8,
            ]
        } else {
            vec![
                (if fin { 0x80 } else { 0 }) | opcode,
                (if mask { 0x80 } else { 0 }) | 126,
                (len >> 8) as u8,
                len as u8,
            ]
        };
        if mask {
            out.extend(key);
            out.extend(text.iter().enumerate().map(|(i, b)| b ^ key[i % 4]));
        } else {
            out.extend(text);
        }
        out
    }

    #[test]
    fn sha1_and_base64_match_the_rfc_vectors() {
        assert_eq!(base64(&sha1(b"abc")), "qZk+NkcGgWq6PiVxeFDCbJzQ2J0=");
        assert_eq!(base64(&sha1(b"")), "2jmj7l5rSw0yVb/vlWAYkK/YBwk=");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        let long = b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq";
        let hex: String = sha1(long).iter().map(|b| format!("{b:02x}")).collect();
        assert_eq!(hex, "84983e441c3bd26ebaae4aa1f95129e5e54670f1");
    }

    #[test]
    fn only_a_browser_extension_origin_may_open_the_socket() {
        assert!(is_extension_origin(Some(EXT)));
        assert!(is_extension_origin(Some(
            "moz-extension://0d5a3e7c-6b64-4d1e-9f1d-6a2b9d2e1f00"
        )));
        for bad in [
            None,
            Some(""),
            Some("null"),
            Some("*"),
            Some("https://evil.example"),
            Some("http://127.0.0.1"),
            Some("chrome-extension://"),
            Some("chrome-extension://abc/../x"),
            Some("file://"),
        ] {
            assert!(!is_extension_origin(bad), "{bad:?}");
        }
        let paired = vec![EXT.to_string()];
        let other = "chrome-extension://bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb";
        assert!(origin_allowed(Some(EXT), &paired, false));
        assert!(!origin_allowed(Some(other), &paired, false));
        assert!(
            origin_allowed(Some(other), &paired, true),
            "only while pairing"
        );
        assert!(!origin_allowed(Some("https://evil.example"), &paired, true));
    }

    #[test]
    fn the_handshake_answers_with_the_right_key_and_refuses_the_rest() {
        match handshake(&request(&good()), |_| true) {
            Handshake::Ok { origin, response } => {
                assert_eq!(origin, EXT);
                assert!(response.contains("Sec-WebSocket-Accept: s3pPLMBiTxaQ9kYGzzhZRbK+xOo="));
            }
            other => panic!("{other:?}"),
        }
        let ext_only = |o: Option<&str>| is_extension_origin(o);
        assert_eq!(
            status(handshake(&with("Origin", "https://evil.example"), ext_only)),
            403
        );
        let no_origin: Vec<_> = good().into_iter().filter(|(k, _)| *k != "Origin").collect();
        assert_eq!(status(handshake(&request(&no_origin), ext_only)), 403);
        assert_eq!(
            status(handshake(&with("Host", "evil.example:48653"), |_| true)),
            403,
            "DNS rebinding"
        );
        assert_eq!(
            status(handshake(&with("Sec-WebSocket-Version", "8"), |_| true)),
            426
        );
        assert_eq!(status(handshake(&with("Upgrade", "h2c"), |_| true)), 400);
        assert_eq!(status(handshake("POST / HTTP/1.1\r\n", |_| true)), 400);
        assert_eq!(
            status(handshake(
                &format!("GET / HTTP/1.1\r\n{}", "X: y\r\n".repeat(2000)),
                |_| true
            )),
            431
        );
        let repeated = format!("{}\r\nOrigin: https://evil.example", request(&good()));
        assert_eq!(
            status(handshake(&repeated, |_| true)),
            400,
            "repeated header"
        );
    }

    #[test]
    fn masked_text_frames_are_read_in_pieces_and_in_parts() {
        let text = br#"{"type":"site","site":"youtube.com"}"#;
        let frame = client_frame(0x1, text, true, true);
        let mut reader = WsReader::default();
        let mut out = Vec::new();
        for piece in frame.chunks(3) {
            out.extend(reader.push(piece).unwrap());
        }
        assert_eq!(
            out,
            vec![Message::Text(String::from_utf8(text.to_vec()).unwrap())]
        );
        let mut parts = client_frame(0x1, b"hel", false, true);
        parts.extend(client_frame(0x0, b"lo", true, true));
        assert_eq!(
            WsReader::default().push(&parts).unwrap(),
            vec![Message::Text("hello".into())]
        );
        assert!(matches!(
            WsReader::default()
                .push(&client_frame(0x9, b"p", true, true))
                .unwrap()[0],
            Message::Ping(_)
        ));
        assert_eq!(
            WsReader::default()
                .push(&client_frame(0x8, b"", true, true))
                .unwrap(),
            vec![Message::Close]
        );
    }

    #[test]
    fn unmasked_binary_and_oversized_frames_are_refused() {
        assert_eq!(
            WsReader::default().push(&client_frame(0x1, b"x", true, false)),
            Err(WsError(1002))
        );
        assert_eq!(
            WsReader::default().push(&client_frame(0x2, b"x", true, true)),
            Err(WsError(1003))
        );
        assert_eq!(
            WsReader::default().push(&client_frame(0x1, &vec![b'x'; MAX_MESSAGE + 1], true, true)),
            Err(WsError(1009))
        );
        assert_eq!(
            WsReader::default().push(&[0x81, 0xff, 0, 0, 0, 0, 0, 0, 0, 1]),
            Err(WsError(1009))
        );
        assert_eq!(
            WsReader::default().push(&client_frame(0x0, b"orphan", true, true)),
            Err(WsError(1002))
        );
        assert_eq!(
            encode_ws(0x1, b"ok")[1] & 0x80,
            0,
            "server frames are not masked"
        );
    }

    #[test]
    fn pairing_codes_are_six_digits_and_compared_exactly() {
        let codes: std::collections::HashSet<String> =
            (0..20).map(|_| new_pairing_code()).collect();
        assert!(codes
            .iter()
            .all(|c| c.len() == 6 && c.bytes().all(|b| b.is_ascii_digit())));
        assert!(codes.len() > 10, "codes differ");
        assert!(code_matches(Some("123456"), Some("123456")));
        assert!(!code_matches(Some("123456"), Some("123457")));
        assert!(!code_matches(None, Some("123456")));
        assert!(!code_matches(Some("123456"), Some("12345")));
        assert!(!code_matches(Some("123456"), None));
    }

    #[test]
    fn the_extension_reports_a_domain_only() {
        assert_eq!(
            clean_domain(Some("www.YouTube.com")).as_deref(),
            Some("youtube.com")
        );
        for bad in [
            "https://youtube.com/watch?v=1",
            "youtube.com/path",
            "localhost",
            "a..b",
            "-a.com",
            "",
            "exa mple.com",
        ] {
            assert_eq!(clean_domain(Some(bad)), None, "{bad}");
        }
        let a = site_activity(Some("youtube.com"), Some("YouTube"), Some("Watching")).unwrap();
        assert_eq!(
            (a.kind.as_str(), a.name.as_deref()),
            ("Watching", Some("YouTube"))
        );
        let d = site_activity(Some("youtube.com"), Some(""), Some("Dancing")).unwrap();
        assert_eq!(
            (d.kind.as_str(), d.name.as_deref()),
            ("Using", Some("youtube.com"))
        );
        assert_eq!(
            site_activity(Some("https://youtube.com/x"), Some("Y"), Some("Watching")),
            None
        );
        assert_eq!(
            site_activity(
                Some("youtube.com"),
                Some("You\u{202E}Tube"),
                Some("Watching")
            )
            .unwrap()
            .name
            .as_deref(),
            Some("YouTube")
        );
        assert_eq!(
            site_activity(Some("youtube.com"), Some("\u{200B}"), Some("Watching"))
                .unwrap()
                .name
                .as_deref(),
            Some("youtube.com")
        );
    }
}
