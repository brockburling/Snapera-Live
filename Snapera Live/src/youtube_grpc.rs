//! Google's pushed live chat (`liveChatMessages.streamList`), the way Google
//! means it to be used: one gRPC call that stays open and brings messages
//! as they're said.
//!
//! gRPC is HTTP/2 carrying protocol-buffer messages. Only what this one call
//! needs is here: the request written and the answers read by hand, by the
//! field numbers in Google's `stream_list.proto` (package `youtube.api.v3`),
//! so nothing has to be generated when Snapera is built. Answers come out in
//! the same shape as the web API's JSON, so `youtube` reads both alike.
//!
//! The connection lives on a thread of its own, asleep until something
//! arrives.

use std::io::Read;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, mpsc};
use std::time::Duration;

use serde_json::{Map, Value, json};

/// The call, as HTTP/2 knows it.
pub const PATH: &str = "/youtube.api.v3.V3DataLiveChatMessageService/StreamList";

/// gRPC's status numbers that mean something here.
pub mod status {
    pub const OK: u32 = 0;
    pub const NOT_FOUND: u32 = 5;
    pub const PERMISSION_DENIED: u32 = 7;
    pub const RESOURCE_EXHAUSTED: u32 = 8;
    pub const FAILED_PRECONDITION: u32 = 9;
    pub const UNAUTHENTICATED: u32 = 16;
}

// ---- Protocol buffers: just enough ----

fn put_varint(out: &mut Vec<u8>, mut value: u64) {
    while value >= 0x80 {
        out.push((value as u8 & 0x7f) | 0x80);
        value >>= 7;
    }
    out.push(value as u8);
}

fn put_number(out: &mut Vec<u8>, field: u32, value: u64) {
    put_varint(out, u64::from(field) << 3);
    put_varint(out, value);
}

fn put_text(out: &mut Vec<u8>, field: u32, text: &str) {
    put_varint(out, (u64::from(field) << 3) | 2);
    put_varint(out, text.len() as u64);
    out.extend_from_slice(text.as_bytes());
}

/// `LiveChatMessageListRequest`: this chat, from this place on (none: what
/// was said lately, then what's new).
pub fn request(chat_id: &str, page: Option<&str>) -> Vec<u8> {
    let mut out = Vec::new();
    put_text(&mut out, 1, chat_id);
    put_number(&mut out, 98, 200);
    if let Some(page) = page {
        put_text(&mut out, 99, page);
    }
    for part in ["id", "snippet", "authorDetails"] {
        put_text(&mut out, 100, part);
    }
    out
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) enum Field<'a> {
    Number(u64),
    Bytes(&'a [u8]),
}

fn varint(bytes: &mut &[u8]) -> Option<u64> {
    let mut value = 0u64;
    for shift in (0..64).step_by(7) {
        let (&byte, rest) = bytes.split_first()?;
        *bytes = rest;
        value |= u64::from(byte & 0x7f) << shift;
        if byte & 0x80 == 0 {
            return Some(value);
        }
    }
    None
}

/// A message's fields, in order. (Fixed-size numbers, which nothing here
/// uses, are skipped.)
pub(crate) fn fields(mut bytes: &[u8]) -> Result<Vec<(u32, Field<'_>)>, String> {
    let broken = || "a message from YouTube couldn't be read".to_owned();
    let mut out = Vec::new();
    while !bytes.is_empty() {
        let key = varint(&mut bytes).ok_or_else(broken)?;
        let field = u32::try_from(key >> 3).map_err(|_| broken())?;
        match key & 7 {
            0 => out.push((field, Field::Number(varint(&mut bytes).ok_or_else(broken)?))),
            2 => {
                let length = varint(&mut bytes).ok_or_else(broken)? as usize;
                if length > bytes.len() {
                    return Err(broken());
                }
                let (inside, rest) = bytes.split_at(length);
                out.push((field, Field::Bytes(inside)));
                bytes = rest;
            }
            kind @ (1 | 5) => {
                let length = if kind == 1 { 8 } else { 4 };
                bytes = bytes.get(length..).ok_or_else(broken)?;
            }
            _ => return Err(broken()),
        }
    }
    Ok(out)
}

fn text(bytes: &[u8]) -> Value {
    Value::String(String::from_utf8_lossy(bytes).into_owned())
}

/// `LiveChatMessageSnippet.TypeWrapper.Type`, by the web API's names.
fn kind_name(number: u64) -> &'static str {
    match number {
        1 => "textMessageEvent",
        2 => "tombstone",
        3 => "fanFundingEvent",
        4 => "chatEndedEvent",
        5 => "sponsorOnlyModeStartedEvent",
        6 => "sponsorOnlyModeEndedEvent",
        7 => "newSponsorEvent",
        10 => "userBannedEvent",
        15 => "superChatEvent",
        16 => "superStickerEvent",
        17 => "memberMilestoneChatEvent",
        18 => "membershipGiftingEvent",
        19 => "giftMembershipReceivedEvent",
        20 => "pollEvent",
        21 => "giftEvent",
        _ => "",
    }
}

/// Super Chat and Super Sticker details (the same first three fields).
fn paid(bytes: &[u8]) -> Result<Value, String> {
    let mut out = Map::new();
    for (field, value) in fields(bytes)? {
        match (field, value) {
            // (As text, as the web API has it: it can be a big number.)
            (1, Field::Number(micros)) => drop(out.insert("amountMicros".into(), Value::String(micros.to_string()))),
            (2, Field::Bytes(b)) => drop(out.insert("currency".into(), text(b))),
            (3, Field::Bytes(b)) => drop(out.insert("amountDisplayString".into(), text(b))),
            _ => {}
        }
    }
    Ok(Value::Object(out))
}

fn snippet(bytes: &[u8]) -> Result<Value, String> {
    let mut out = Map::new();
    for (field, value) in fields(bytes)? {
        let (name, value) = match (field, value) {
            (1, Field::Number(kind)) => ("type", Value::String(kind_name(kind).to_owned())),
            (16, Field::Bytes(b)) => ("displayMessage", text(b)),
            (19, Field::Bytes(b)) => {
                let said = fields(b)?.into_iter().find_map(|f| match f {
                    (1, Field::Bytes(b)) => Some(text(b)),
                    _ => None,
                });
                ("textMessageDetails", json!({ "messageText": said }))
            }
            (27, Field::Bytes(b)) => ("superChatDetails", paid(b)?),
            (28, Field::Bytes(b)) => ("superStickerDetails", paid(b)?),
            (31, Field::Bytes(b)) => {
                let count = fields(b)?.into_iter().find_map(|f| match f {
                    (1, Field::Number(n)) => Some(n),
                    _ => None,
                });
                ("membershipGiftingDetails", json!({ "giftMembershipsCount": count }))
            }
            _ => continue,
        };
        out.insert(name.to_owned(), value);
    }
    Ok(Value::Object(out))
}

fn author(bytes: &[u8]) -> Result<Value, String> {
    let mut out = Map::new();
    for (field, value) in fields(bytes)? {
        let (name, value) = match (field, value) {
            (103, Field::Bytes(b)) => ("displayName", text(b)),
            (5, Field::Number(n)) => ("isChatOwner", Value::Bool(n != 0)),
            (6, Field::Number(n)) => ("isChatSponsor", Value::Bool(n != 0)),
            (7, Field::Number(n)) => ("isChatModerator", Value::Bool(n != 0)),
            _ => continue,
        };
        out.insert(name.to_owned(), value);
    }
    Ok(Value::Object(out))
}

fn message(bytes: &[u8]) -> Result<Value, String> {
    let mut out = Map::new();
    for (field, value) in fields(bytes)? {
        let (name, value) = match (field, value) {
            (101, Field::Bytes(b)) => ("id", text(b)),
            (2, Field::Bytes(b)) => ("snippet", snippet(b)?),
            (3, Field::Bytes(b)) => ("authorDetails", author(b)?),
            _ => continue,
        };
        out.insert(name.to_owned(), value);
    }
    Ok(Value::Object(out))
}

/// `LiveChatMessageListResponse`, in the web API's JSON shape.
pub fn answer(bytes: &[u8]) -> Result<Value, String> {
    let mut out = Map::new();
    let mut items = Vec::new();
    for (field, value) in fields(bytes)? {
        match (field, value) {
            (2, Field::Bytes(b)) => drop(out.insert("offlineAt".into(), text(b))),
            (100_602, Field::Bytes(b)) => drop(out.insert("nextPageToken".into(), text(b))),
            (1007, Field::Bytes(b)) => items.push(message(b)?),
            _ => {}
        }
    }
    out.insert("items".into(), Value::Array(items));
    Ok(Value::Object(out))
}

// ---- gRPC's framing: [packed?][length, 4 bytes][message] ----

/// One message, framed to send.
pub(crate) fn framed(message: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(message.len() + 5);
    out.push(0);
    out.extend_from_slice(&(message.len() as u32).to_be_bytes());
    out.extend_from_slice(message);
    out
}

/// Cuts what arrives (in pieces of any size) into messages.
#[derive(Default)]
pub(crate) struct Frames {
    held: Vec<u8>,
}

impl Frames {
    /// `gzip`: packed messages are gzip's (what the answer's headers said).
    pub(crate) fn feed(&mut self, bytes: &[u8], gzip: bool) -> Result<Vec<Vec<u8>>, String> {
        self.held.extend_from_slice(bytes);
        let mut out = Vec::new();
        loop {
            let Some(&[packed, a, b, c, d]) = self.held.first_chunk::<5>() else {
                return Ok(out);
            };
            let length = u32::from_be_bytes([a, b, c, d]) as usize;
            // (Nothing Google sends is this big.)
            if length > 16_000_000 {
                return Err("YouTube sent something far too big".into());
            }
            if self.held.len() < 5 + length {
                return Ok(out);
            }
            let message = &self.held[5..5 + length];
            out.push(match (packed, gzip) {
                (0, _) => message.to_vec(),
                (1, true) => {
                    let mut plain = Vec::new();
                    flate2::read::GzDecoder::new(message)
                        .take(64_000_000)
                        .read_to_end(&mut plain)
                        .map_err(|_| "a packed message from YouTube couldn't be unpacked".to_owned())?;
                    plain
                }
                _ => return Err("YouTube packed a message in a way Snapera doesn't know".into()),
            });
            self.held.drain(..5 + length);
        }
    }
}

// ---- The connection ----

/// What the connection brings.
#[derive(Debug)]
pub enum Pushed {
    /// An answer: messages, and the place to carry on from.
    Answer(Value),
    /// The call ended, with gRPC's status and what the server said.
    End { status: u32, message: String },
    /// The connection broke, or couldn't be made.
    Lost(String),
}

/// An open call. Dropping it closes the connection.
pub struct Push {
    pub receive: mpsc::Receiver<Pushed>,
    stop: Arc<AtomicBool>,
}

impl Drop for Push {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

/// Opens the call at `address` (`https://host` or, for tests, `http://`),
/// as whoever `token` stands for.
pub fn open(address: &str, token: &str, request: Vec<u8>) -> Push {
    let (send, receive) = mpsc::channel();
    let stop = Arc::new(AtomicBool::new(false));
    let (address, token, stopped) = (address.to_owned(), token.to_owned(), stop.clone());
    let failed = send.clone();
    let started = std::thread::Builder::new().name("youtube chat".into()).spawn(move || {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build();
        let end = match runtime {
            Ok(runtime) => runtime.block_on(run(&address, &token, request, &send, &stopped)),
            Err(e) => Err(format!("couldn't start ({e})")),
        };
        if let Err(why) = end {
            let _ = send.send(Pushed::Lost(why));
        }
    });
    if started.is_err() {
        let _ = failed.send(Pushed::Lost("couldn't start reading".into()));
    }
    Push { receive, stop }
}

const CONNECT_WITHIN: Duration = Duration::from_secs(20);

async fn run(
    address: &str,
    token: &str,
    request: Vec<u8>,
    send: &mpsc::Sender<Pushed>,
    stop: &AtomicBool,
) -> Result<(), String> {
    use tokio::time::timeout;
    let uri: http::Uri = address.parse().map_err(|_| "a bad address".to_owned())?;
    let host = uri.host().ok_or("a bad address")?.to_owned();
    let secure = uri.scheme_str() != Some("http");
    let port = uri.port_u16().unwrap_or(if secure { 443 } else { 80 });
    let tcp = timeout(CONNECT_WITHIN, tokio::net::TcpStream::connect((host.as_str(), port)))
        .await
        .map_err(|_| "YouTube didn't answer".to_owned())?
        .map_err(|e| format!("couldn't reach YouTube ({e})"))?;
    let _ = tcp.set_nodelay(true);
    // A connection that died without a word (the network went away) is
    // noticed by the system's own keep-alive, which costs nothing to hear.
    let alive = socket2::TcpKeepalive::new()
        .with_time(Duration::from_secs(45))
        .with_interval(Duration::from_secs(15));
    let _ = socket2::SockRef::from(&tcp).set_tcp_keepalive(&alive);
    let authority = if uri.port_u16().is_some() { format!("{host}:{port}") } else { host.clone() };
    if !secure {
        return converse(tcp, "http", &authority, token, request, send, stop).await;
    }
    let roots = rustls::RootCertStore::from_iter(webpki_roots::TLS_SERVER_ROOTS.iter().cloned());
    let mut config = rustls::ClientConfig::builder_with_provider(Arc::new(rustls::crypto::ring::default_provider()))
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("couldn't set up a secure connection ({e})"))?
        .with_root_certificates(roots)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"h2".to_vec()];
    let name = rustls::pki_types::ServerName::try_from(host).map_err(|_| "a bad address".to_owned())?;
    let secured = timeout(CONNECT_WITHIN, tokio_rustls::TlsConnector::from(Arc::new(config)).connect(name, tcp))
        .await
        .map_err(|_| "YouTube didn't answer".to_owned())?
        .map_err(|e| format!("couldn't make a secure connection to YouTube ({e})"))?;
    converse(secured, "https", &authority, token, request, send, stop).await
}

fn header<'a>(headers: &'a http::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|v| v.to_str().ok())
}

/// gRPC's status in headers or trailers, if it's there.
fn ended(headers: &http::HeaderMap) -> Option<Pushed> {
    let status = header(headers, "grpc-status")?.parse().ok()?;
    let message = header(headers, "grpc-message").unwrap_or_default().to_owned();
    Some(Pushed::End { status, message })
}

async fn converse<S>(
    io: S,
    scheme: &str,
    authority: &str,
    token: &str,
    request: Vec<u8>,
    send: &mpsc::Sender<Pushed>,
    stop: &AtomicBool,
) -> Result<(), String>
where
    S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin + Send + 'static,
{
    use tokio::time::timeout;
    let broke = |e: h2::Error| format!("the connection to YouTube broke ({e})");
    let (mut client, connection) = timeout(CONNECT_WITHIN, h2::client::handshake(io))
        .await
        .map_err(|_| "YouTube didn't answer".to_owned())?
        .map_err(broke)?;
    // (The connection's own upkeep; it ends with it.)
    let upkeep = tokio::spawn(async move {
        let _ = connection.await;
    });
    let call = http::Request::post(format!("{scheme}://{authority}{PATH}"))
        .header("content-type", "application/grpc")
        .header("te", "trailers")
        .header("grpc-accept-encoding", "identity,gzip")
        .header("authorization", format!("Bearer {token}"))
        .body(())
        .map_err(|e| format!("couldn't put the request together ({e})"))?;
    let (reply, mut body) = client.send_request(call, false).map_err(broke)?;
    body.send_data(framed(&request).into(), true).map_err(broke)?;
    let reply = timeout(Duration::from_secs(30), reply)
        .await
        .map_err(|_| "YouTube didn't answer".to_owned())?
        .map_err(broke)?;
    let (head, mut body) = reply.into_parts();
    let result = async {
        // (Refused outright: the status comes with the headers.)
        if let Some(end) = ended(&head.headers) {
            let _ = send.send(end);
            return Ok(());
        }
        if head.status != http::StatusCode::OK {
            return Err(format!("YouTube's chat push said {}", head.status.as_u16()));
        }
        let gzip = header(&head.headers, "grpc-encoding") == Some("gzip");
        let mut frames = Frames::default();
        loop {
            if stop.load(Ordering::Relaxed) {
                return Ok(());
            }
            // (Waking twice a second while nothing arrives, to notice a stop.)
            let Ok(next) = timeout(Duration::from_millis(500), body.data()).await else {
                continue;
            };
            match next {
                Some(Ok(bytes)) => {
                    let _ = body.flow_control().release_capacity(bytes.len());
                    for message in frames.feed(&bytes, gzip)? {
                        if send.send(Pushed::Answer(answer(&message)?)).is_err() {
                            return Ok(());
                        }
                    }
                }
                Some(Err(e)) => return Err(broke(e)),
                None => {
                    let trailers = body.trailers().await.map_err(broke)?;
                    let end = trailers.as_ref().and_then(ended).unwrap_or(Pushed::End {
                        status: status::OK,
                        message: String::new(),
                    });
                    let _ = send.send(end);
                    return Ok(());
                }
            }
        }
    }
    .await;
    upkeep.abort();
    result
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A chat message as YouTube's protocol buffers have it.
    pub(crate) fn said(id: &str, user: &str, words: &str) -> Vec<u8> {
        let mut details = Vec::new();
        put_text(&mut details, 1, words);
        let mut snippet = Vec::new();
        put_number(&mut snippet, 1, 1);
        put_text(&mut snippet, 16, words);
        put_bytes(&mut snippet, 19, &details);
        let mut author = Vec::new();
        put_text(&mut author, 103, user);
        put_number(&mut author, 7, 1);
        let mut message = Vec::new();
        put_text(&mut message, 101, id);
        put_bytes(&mut message, 2, &snippet);
        put_bytes(&mut message, 3, &author);
        message
    }

    pub(crate) fn put_bytes(out: &mut Vec<u8>, field: u32, bytes: &[u8]) {
        put_varint(out, (u64::from(field) << 3) | 2);
        put_varint(out, bytes.len() as u64);
        out.extend_from_slice(bytes);
    }

    /// An answer holding these messages and this place to carry on from.
    pub(crate) fn batch(messages: &[Vec<u8>], page: &str) -> Vec<u8> {
        let mut out = Vec::new();
        for message in messages {
            put_bytes(&mut out, 1007, message);
        }
        put_text(&mut out, 100_602, page);
        out
    }

    #[test]
    fn writes_the_request_googles_way() {
        let request_bytes = request("chat 1", Some("p9"));
        let got = fields(&request_bytes).unwrap();
        assert_eq!(
            got,
            vec![
                (1, Field::Bytes(b"chat 1")),
                (98, Field::Number(200)),
                (99, Field::Bytes(b"p9")),
                (100, Field::Bytes(b"id")),
                (100, Field::Bytes(b"snippet")),
                (100, Field::Bytes(b"authorDetails")),
            ]
        );
        // Byte for byte, the start: field 1, 6 long, "chat 1"; field 98 = 200.
        assert_eq!(&request("chat 1", None)[..12], [0x0a, 6, b'c', b'h', b'a', b't', b' ', b'1', 0x90, 0x06, 0xc8, 0x01]);
    }

    #[test]
    fn reads_answers_into_the_web_apis_shape() {
        // A Super Chat of 5.00, by hand.
        let mut paid = Vec::new();
        put_number(&mut paid, 1, 5_000_000);
        put_text(&mut paid, 2, "USD");
        put_text(&mut paid, 3, "$5.00");
        let mut snippet = Vec::new();
        put_number(&mut snippet, 1, 15);
        put_bytes(&mut snippet, 27, &paid);
        let mut author = Vec::new();
        put_text(&mut author, 103, "Fan");
        let mut message = Vec::new();
        put_text(&mut message, 101, "m2");
        put_bytes(&mut message, 2, &snippet);
        put_bytes(&mut message, 3, &author);
        // (With fields Snapera doesn't use, of every kind, in between.)
        let mut bytes = Vec::new();
        put_text(&mut bytes, 200, "youtube#liveChatMessageListResponse");
        put_varint(&mut bytes, (9000 << 3) | 1);
        bytes.extend_from_slice(&[0; 8]);
        put_varint(&mut bytes, (9001 << 3) | 5);
        bytes.extend_from_slice(&[0; 4]);
        bytes.extend_from_slice(&batch(&[said("m1", "Mod", "!wave"), message], "p2"));

        let got = answer(&bytes).unwrap();
        assert_eq!(got["nextPageToken"], "p2");
        assert_eq!(
            got["items"][0],
            json!({
                "id": "m1",
                "snippet": { "type": "textMessageEvent", "displayMessage": "!wave", "textMessageDetails": { "messageText": "!wave" } },
                "authorDetails": { "displayName": "Mod", "isChatModerator": true },
            })
        );
        assert_eq!(got["items"][1]["snippet"]["type"], "superChatEvent");
        assert_eq!(
            got["items"][1]["snippet"]["superChatDetails"],
            json!({ "amountMicros": "5000000", "currency": "USD", "amountDisplayString": "$5.00" })
        );
        // Cut short, it's refused, not half-read.
        assert!(answer(&bytes[..bytes.len() - 1]).is_err());
        assert!(answer(&[0x0a, 0xff]).is_err());
    }

    #[test]
    fn cuts_what_arrives_into_messages() {
        let mut all = framed(b"one");
        all.extend_from_slice(&framed(b""));
        all.extend_from_slice(&framed(&[7; 300]));
        for size in [1, 4, 5, 7, 1000] {
            let mut frames = Frames::default();
            let got: Vec<Vec<u8>> = all.chunks(size).flat_map(|c| frames.feed(c, false).unwrap()).collect();
            assert_eq!(got, vec![b"one".to_vec(), Vec::new(), vec![7; 300]]);
        }
        // Packed messages, when the server said they're gzip's.
        use std::io::Write;
        let mut packer = flate2::write::GzEncoder::new(Vec::new(), flate2::Compression::default());
        packer.write_all(b"packed words").unwrap();
        let mut packed = framed(&packer.finish().unwrap());
        packed[0] = 1;
        assert_eq!(Frames::default().feed(&packed, true).unwrap(), vec![b"packed words".to_vec()]);
        assert!(Frames::default().feed(&packed, false).is_err());
    }
}
