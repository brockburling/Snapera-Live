//! Twitch: signing in from Snapera and hearing what happens on the channel.
//!
//! Sign-in is Twitch's "device code" way: Snapera asks Twitch for a short
//! code, the streamer types it at twitch.tv/activate in their browser, and
//! Twitch hands Snapera a token. No password passes through Snapera and no
//! secret is built into it; it needs only a Client ID (the public name of an
//! app registered at dev.twitch.tv, of the "Public" kind).
//!
//! Events come over Twitch's EventSub WebSocket: one connection, on which
//! Snapera asks for chat messages, channel point redemptions, follows, subs,
//! gifted subs, raids and bits for the signed-in streamer's own channel.
//! Everything here runs on a thread of its own and costs nothing while
//! nothing happens. What it hears goes to `triggers` as `StreamEvent`s.
//!
//! Only reading: Snapera asks for no permission to post, moderate or change
//! anything on the channel.

use std::collections::VecDeque;
use std::io::ErrorKind;
use std::net::TcpStream;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};
use tungstenite::stream::MaybeTlsStream;
use tungstenite::{Message, WebSocket};

use crate::persist::AppSettings;
use crate::triggers::{Roles, StreamEvent, StreamEvents};

/// Snapera Live's own Client ID at Twitch: the public name of the app
/// registered for it (client type Public, so there is no secret to keep).
/// It says which app is asking, not whose channel: that is whoever types
/// the sign-in code.
const CLIENT_ID: &str = "a3xpa26m9f7cs2znkcdrz2vqv6i8ls";

/// What Snapera asks to read: chat, channel point redemptions, followers,
/// subscriptions, and bits.
const SCOPES: &str = "user:read:chat channel:read:redemptions moderator:read:followers channel:read:subscriptions bits:read";

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct TwitchSettings {
    /// Another Client ID to sign in with, in place of Snapera's own (for a
    /// copy of Snapera registered separately at dev.twitch.tv). Usually
    /// empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    /// Lets Snapera sign in again without a new code. Twitch gives a new one
    /// at each sign-in; it is only good with this Client ID.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refresh_token: String,
    /// The channel signed in to, for showing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub login: String,
    /// Connect when Snapera starts (once it has been signed in).
    pub connect_at_start: bool,
}

// (Written by hand so the token never ends up in a log.)
impl std::fmt::Debug for TwitchSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("TwitchSettings")
            .field("client_id", &self.client_id)
            .field("signed_in", &!self.refresh_token.is_empty())
            .field("login", &self.login)
            .field("connect_at_start", &self.connect_at_start)
            .finish()
    }
}

/// Where the connection stands, for the interface.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Status {
    #[default]
    Off,
    Starting,
    /// Waiting for the streamer to type this code at this address.
    Code { code: String, url: String },
    /// Listening. `missing` names what Twitch wouldn't let Snapera hear.
    Connected { login: String, missing: Vec<String> },
    /// Lost the connection; trying again.
    Reconnecting,
    Failed(String),
}

/// Twitch's addresses (other ones in tests).
#[derive(Clone, Debug)]
struct Endpoints {
    id: String,
    api: String,
    ws: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            id: "https://id.twitch.tv".into(),
            api: "https://api.twitch.tv/helix".into(),
            ws: "wss://eventsub.wss.twitch.tv/ws?keepalive_timeout_seconds=30".into(),
        }
    }
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    /// A new sign-in to keep: (refresh token, the channel once known).
    signed_in: Mutex<Option<(String, Option<String>)>>,
    /// Which connection is the wanted one; older ones stop.
    wanted: AtomicU64,
}

/// The Twitch connection.
#[derive(Resource, Clone, Default)]
pub struct Twitch(Arc<Shared>);

impl TwitchSettings {
    /// The Client ID to sign in with.
    fn client(&self) -> &str {
        let own = self.client_id.trim();
        if own.is_empty() { CLIENT_ID } else { own }
    }
}

impl Twitch {
    pub fn status(&self) -> Status {
        self.0.status.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    fn set(&self, mine: u64, status: Status) {
        // (A connection that was told to stop no longer speaks.)
        if self.0.wanted.load(Ordering::Relaxed) == mine {
            *self.0.status.lock().unwrap_or_else(|p| p.into_inner()) = status;
        }
    }

    /// Signs in (with the kept token, or a new code) and listens.
    pub fn connect(&self, settings: &TwitchSettings, events: StreamEvents) {
        self.start(settings, events, Endpoints::default());
    }

    fn start(&self, settings: &TwitchSettings, events: StreamEvents, endpoints: Endpoints) {
        let client_id = settings.client().to_owned();
        let mine = self.0.wanted.fetch_add(1, Ordering::Relaxed) + 1;
        self.set(mine, Status::Starting);
        let session = Session {
            twitch: self.clone(),
            mine,
            client_id,
            endpoints,
            events,
        };
        let refresh = settings.refresh_token.clone();
        let spawned = std::thread::Builder::new().name("twitch".into()).spawn(move || {
            if let Err(why) = session.run(refresh) {
                session.twitch.set(session.mine, Status::Failed(why));
            }
        });
        if let Err(e) = spawned {
            self.set(mine, Status::Failed(format!("Couldn't start: {e}")));
        }
    }

    pub fn disconnect(&self) {
        let mine = self.0.wanted.fetch_add(1, Ordering::Relaxed) + 1;
        self.set(mine, Status::Off);
    }
}

struct Tokens {
    access: String,
    refresh: String,
    /// When they were given. (An access token lasts about four hours.)
    given: Instant,
}

/// After this long an access token is swapped for a fresh one before it's
/// used to connect again.
const TOKEN_OLD: Duration = Duration::from_secs(3 * 3600);

/// Why a kept sign-in couldn't be renewed.
enum RefreshError {
    /// Twitch says it's no longer good: only a new sign-in helps.
    Refused(String),
    /// Twitch couldn't be reached or didn't answer properly: worth trying
    /// again with the same sign-in.
    Unreachable(String),
}

/// A stop was asked for.
struct Stopped;

/// How long to wait before connecting again: soon after a connection that
/// had held for a while, longer each time after ones that don't.
pub(crate) fn again_in(failures: &mut u64, held: Duration) -> Duration {
    if held > Duration::from_secs(60) {
        *failures = 0;
    }
    *failures += 1;
    Duration::from_secs(if *failures == 1 { 2 } else { (*failures).min(6) * 5 })
}

struct Session {
    twitch: Twitch,
    mine: u64,
    client_id: String,
    endpoints: Endpoints,
    events: StreamEvents,
}

type Socket = WebSocket<MaybeTlsStream<TcpStream>>;

impl Session {
    fn stopped(&self) -> bool {
        self.twitch.0.wanted.load(Ordering::Relaxed) != self.mine
    }

    /// Sleeps, unless told to stop meanwhile.
    fn wait(&self, time: Duration) -> Result<(), Stopped> {
        let until = Instant::now() + time;
        while Instant::now() < until {
            if self.stopped() {
                return Err(Stopped);
            }
            std::thread::sleep(Duration::from_millis(100).min(until - Instant::now()));
        }
        if self.stopped() { Err(Stopped) } else { Ok(()) }
    }

    /// Keeps a sign-in Twitch just gave, at once: the one before it stops
    /// working the moment this one is given, so losing it means signing in
    /// again with a code.
    fn keep(&self, tokens: &Tokens, channel: Option<&str>) {
        *self.twitch.0.signed_in.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((tokens.refresh.clone(), channel.map(str::to_owned)));
    }

    /// Renews the kept sign-in, trying for as long as Twitch can't be
    /// reached. `Ok(None)`: Twitch says it's no longer good. `Err`: stopped.
    fn renew(&self, refresh: &str) -> Result<Option<Tokens>, Stopped> {
        let mut tries = 0u64;
        loop {
            match self.refresh(refresh) {
                Ok(tokens) => {
                    self.keep(&tokens, None);
                    return Ok(Some(tokens));
                }
                Err(RefreshError::Refused(why)) => {
                    warn!("Twitch: the kept sign-in is no longer good ({why})");
                    return Ok(None);
                }
                Err(RefreshError::Unreachable(why)) => {
                    tries += 1;
                    if tries == 1 {
                        warn!("Twitch: couldn't be reached ({why}); trying again");
                    }
                    self.twitch.set(self.mine, Status::Reconnecting);
                    self.wait(Duration::from_secs((tries * 5).min(30)))?;
                }
            }
        }
    }

    fn run(&self, refresh: String) -> Result<(), String> {
        // The kept sign-in if Twitch still takes it, else a new code. (Not
        // reaching Twitch is no reason to ask for a code: it's tried again.)
        let kept = if refresh.is_empty() {
            None
        } else {
            match self.renew(&refresh) {
                Ok(kept) => kept,
                Err(Stopped) => return Ok(()),
            }
        };
        let mut tokens = match kept {
            Some(tokens) => tokens,
            None => match self.sign_in() {
                Ok(tokens) => {
                    self.keep(&tokens, None);
                    tokens
                }
                Err(None) => return Ok(()),
                Err(Some(why)) => return Err(why),
            },
        };
        let me = self.user(&tokens.access)?;
        self.keep(&tokens, Some(&me.1));

        let mut failures = 0u64;
        loop {
            if self.stopped() {
                return Ok(());
            }
            let started = Instant::now();
            match self.listen(&tokens, &me) {
                Err(ListenEnd::Stopped) => return Ok(()),
                Err(ListenEnd::Lost { why, refused }) => {
                    warn!("Twitch: {why}; connecting again");
                    self.twitch.set(self.mine, Status::Reconnecting);
                    if self.wait(again_in(&mut failures, started.elapsed())).is_err() {
                        return Ok(());
                    }
                    // A fresh token only when this one is old or Twitch
                    // turned it down: each renewal ends the sign-in before.
                    if refused || tokens.given.elapsed() > TOKEN_OLD {
                        match self.renew(&tokens.refresh) {
                            Ok(Some(new)) => tokens = new,
                            Ok(None) => return Err("Twitch wants a new sign-in. Connect again.".into()),
                            Err(Stopped) => return Ok(()),
                        }
                    }
                }
            }
        }
    }

    fn form(&self, path: &str, fields: &[(&str, &str)]) -> Result<Value, (u16, String)> {
        let url = format!("{}{path}", self.endpoints.id);
        read_json(ureq::post(&url).timeout(Duration::from_secs(20)).send_form(fields))
    }

    fn refresh(&self, refresh: &str) -> Result<Tokens, RefreshError> {
        let got = self
            .form(
                "/oauth2/token",
                &[
                    ("client_id", &self.client_id),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh),
                ],
            )
            .map_err(|(status, why)| match status {
                400 | 401 => RefreshError::Refused(why),
                _ => RefreshError::Unreachable(why),
            })?;
        tokens_of(&got).ok_or_else(|| RefreshError::Unreachable("Twitch's answer had no token".into()))
    }

    /// The device code way. `Err(None)`: stopped.
    fn sign_in(&self) -> Result<Tokens, Option<String>> {
        let start = self
            .form("/oauth2/device", &[("client_id", &self.client_id), ("scopes", SCOPES)])
            .map_err(|(status, why)| {
                Some(if status == 400 {
                    format!("Twitch didn't accept Snapera's sign-in request ({why}).")
                } else {
                    format!("Couldn't reach Twitch: {why}")
                })
            })?;
        let text = |key: &str| start[key].as_str().unwrap_or_default().to_owned();
        let (device_code, code, url) = (text("device_code"), text("user_code"), text("verification_uri"));
        if device_code.is_empty() || code.is_empty() {
            return Err(Some("Twitch's answer had no code".into()));
        }
        let every = Duration::from_secs(start["interval"].as_u64().unwrap_or(5).clamp(1, 30));
        let until = Instant::now() + Duration::from_secs(start["expires_in"].as_u64().unwrap_or(1800));
        self.twitch.set(self.mine, Status::Code { code, url });
        while Instant::now() < until {
            self.wait(every).map_err(|_| None)?;
            let asked = self.form(
                "/oauth2/token",
                &[
                    ("client_id", &self.client_id),
                    ("scopes", SCOPES),
                    ("device_code", &device_code),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
            );
            match asked {
                Ok(got) => {
                    self.twitch.set(self.mine, Status::Starting);
                    return tokens_of(&got).ok_or_else(|| Some("Twitch's answer had no token".into()));
                }
                // Not typed in yet.
                Err((400, why)) if why.contains("authorization_pending") => {}
                // (Not reached this time: the code is still good.)
                Err((0, _)) => {}
                Err((400, why)) if why.contains("slow_down") => self.wait(every).map_err(|_| None)?,
                Err((_, why)) => return Err(Some(format!("Twitch refused the sign-in: {why}"))),
            }
        }
        Err(Some("The code ran out before it was typed in. Connect again for a new one.".into()))
    }

    fn api(&self, access: &str, request: ureq::Request) -> ureq::Request {
        request
            .timeout(Duration::from_secs(20))
            .set("Authorization", &format!("Bearer {access}"))
            .set("Client-Id", &self.client_id)
    }

    /// The signed-in streamer: (id, name).
    fn user(&self, access: &str) -> Result<(String, String), String> {
        let url = format!("{}/users", self.endpoints.api);
        let got = read_json(self.api(access, ureq::get(&url)).call())
            .map_err(|(_, why)| format!("Couldn't ask Twitch who signed in: {why}"))?;
        let user = &got["data"][0];
        match (user["id"].as_str(), user["display_name"].as_str().or(user["login"].as_str())) {
            (Some(id), Some(name)) => Ok((id.to_owned(), name.to_owned())),
            _ => Err("Twitch didn't say who signed in".into()),
        }
    }

    /// Asks for one kind of event on this connection.
    fn subscribe(&self, access: &str, session: &str, kind: &str, version: &str, condition: Value) -> Result<(), String> {
        let url = format!("{}/eventsub/subscriptions", self.endpoints.api);
        let body = json!({
            "type": kind,
            "version": version,
            "condition": condition,
            "transport": { "method": "websocket", "session_id": session },
        });
        let sent = self
            .api(access, ureq::post(&url))
            .set("Content-Type", "application/json")
            .send_string(&body.to_string());
        match read_json(sent) {
            // (409: this connection already has it.)
            Ok(_) | Err((409, _)) => Ok(()),
            Err((_, why)) => Err(why),
        }
    }

    fn open(&self, url: &str) -> Result<(Socket, String, u64), ListenEnd> {
        let (mut socket, _) = tungstenite::connect(url).map_err(|e| lost(format!("couldn't connect ({e})")))?;
        // Short waits, so a stop is noticed.
        let wait = Some(Duration::from_millis(500));
        let set = match socket.get_mut() {
            MaybeTlsStream::Plain(s) => s.set_read_timeout(wait),
            MaybeTlsStream::Rustls(s) => s.get_mut().set_read_timeout(wait),
            _ => Ok(()),
        };
        set.map_err(|e| lost(e.to_string()))?;
        // Twitch says hello first, with the connection's id.
        let started = Instant::now();
        loop {
            if self.stopped() {
                return Err(ListenEnd::Stopped);
            }
            if started.elapsed() > Duration::from_secs(15) {
                return Err(lost("Twitch didn't say hello"));
            }
            let Some(message) = read(&mut socket)? else {
                continue;
            };
            if message["metadata"]["message_type"] == "session_welcome" {
                let session = &message["payload"]["session"];
                let id = session["id"].as_str().unwrap_or_default().to_owned();
                let keepalive = session["keepalive_timeout_seconds"].as_u64().unwrap_or(30);
                return Ok((socket, id, keepalive));
            }
        }
    }

    /// Connects, asks for the events, and passes them on until the
    /// connection is lost or a stop is asked for.
    fn listen(&self, tokens: &Tokens, (id, name): &(String, String)) -> Result<std::convert::Infallible, ListenEnd> {
        let (mut socket, session, mut keepalive) = self.open(&self.endpoints.ws)?;
        let channel = json!({ "broadcaster_user_id": id });
        let wanted = [
            ("chat", "channel.chat.message", "1", json!({ "broadcaster_user_id": id, "user_id": id })),
            ("channel points", "channel.channel_points_custom_reward_redemption.add", "1", channel.clone()),
            ("follows", "channel.follow", "2", json!({ "broadcaster_user_id": id, "moderator_user_id": id })),
            ("subs", "channel.subscribe", "1", channel.clone()),
            ("subs", "channel.subscription.message", "1", channel.clone()),
            ("gifted subs", "channel.subscription.gift", "1", channel.clone()),
            ("raids", "channel.raid", "1", json!({ "to_broadcaster_user_id": id })),
            ("bits", "channel.cheer", "1", channel),
        ];
        let mut missing: Vec<String> = Vec::new();
        for (what, kind, version, condition) in wanted {
            // (Channel points, subs and bits only exist for affiliates and
            // partners: Twitch refuses those for other channels.)
            if let Err(why) = self.subscribe(&tokens.access, &session, kind, version, condition) {
                info!("Twitch: not listening for {kind}: {why}");
                if !missing.iter().any(|m| m == what) {
                    missing.push(what.to_owned());
                }
            }
        }
        if missing.len() >= 6 {
            return Err(ListenEnd::Lost {
                why: "Twitch refused everything Snapera asked to hear".into(),
                refused: true,
            });
        }
        self.twitch.set(
            self.mine,
            Status::Connected {
                login: name.clone(),
                missing,
            },
        );

        let mut seen: VecDeque<String> = VecDeque::new();
        let mut heard = Instant::now();
        loop {
            if self.stopped() {
                let _ = socket.close(None);
                return Err(ListenEnd::Stopped);
            }
            // Twitch sends something at least every `keepalive` seconds.
            if heard.elapsed() > Duration::from_secs(keepalive + 15) {
                return Err(lost("Twitch went quiet"));
            }
            let message = match read(&mut socket) {
                Ok(Some(message)) => message,
                Ok(None) => continue,
                Err(end) => return Err(end),
            };
            heard = Instant::now();
            let meta = &message["metadata"];
            match meta["message_type"].as_str().unwrap_or_default() {
                "notification" => {
                    // (Twitch may send one twice.)
                    let id = meta["message_id"].as_str().unwrap_or_default().to_owned();
                    if !id.is_empty() && seen.contains(&id) {
                        continue;
                    }
                    seen.push_back(id);
                    if seen.len() > 200 {
                        seen.pop_front();
                    }
                    let kind = meta["subscription_type"].as_str().unwrap_or_default();
                    if let Some(event) = event_of(kind, &message["payload"]["event"]) {
                        self.events.push(event);
                    }
                }
                // Twitch is moving the connection: open the new one, then
                // let go of this one. What was asked for carries over.
                "session_reconnect" => {
                    let url = message["payload"]["session"]["reconnect_url"].as_str().unwrap_or_default().to_owned();
                    let (new, _, new_keepalive) = self.open(&url)?;
                    let _ = socket.close(None);
                    socket = new;
                    keepalive = new_keepalive;
                    heard = Instant::now();
                }
                "revocation" => {
                    return Err(ListenEnd::Lost {
                        why: "Twitch took back a permission".into(),
                        refused: true,
                    });
                }
                _ => {}
            }
        }
    }
}

/// Why listening ended.
enum ListenEnd {
    Stopped,
    /// Couldn't get going, or the connection was lost. `refused`: Twitch
    /// turned the sign-in down, so a fresh token is worth getting before
    /// the next try.
    Lost { why: String, refused: bool },
}

fn lost(why: impl Into<String>) -> ListenEnd {
    ListenEnd::Lost {
        why: why.into(),
        refused: false,
    }
}

/// The next message on the socket, if one came within the short wait.
fn read(socket: &mut Socket) -> Result<Option<Value>, ListenEnd> {
    match socket.read() {
        Ok(Message::Text(text)) => Ok(serde_json::from_str(text.as_str()).ok()),
        Ok(Message::Close(frame)) => Err(lost(format!("Twitch closed the connection ({frame:?})"))),
        // (Pings are answered by the library.)
        Ok(_) => Ok(None),
        Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => Ok(None),
        Err(e) => Err(lost(format!("the connection broke ({e})"))),
    }
}

/// An answer's JSON, or its status and what went wrong in words.
fn read_json(answer: Result<ureq::Response, ureq::Error>) -> Result<Value, (u16, String)> {
    match answer {
        Ok(response) => {
            let text = response.into_string().unwrap_or_default();
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        }
        Err(ureq::Error::Status(status, response)) => {
            let text = response.into_string().unwrap_or_default();
            let message = serde_json::from_str::<Value>(&text)
                .ok()
                .and_then(|v| v["message"].as_str().map(str::to_owned))
                .unwrap_or(text);
            Err((status, message))
        }
        Err(other) => Err((0, other.to_string())),
    }
}

fn tokens_of(answer: &Value) -> Option<Tokens> {
    Some(Tokens {
        access: answer["access_token"].as_str()?.to_owned(),
        refresh: answer["refresh_token"].as_str()?.to_owned(),
        given: Instant::now(),
    })
}

/// What a Twitch notification means for the triggers. (None: nothing they
/// use, such as each single sub of a batch of gifts.)
fn event_of(kind: &str, event: &Value) -> Option<StreamEvent> {
    let text = |value: &Value| value.as_str().map(str::to_owned);
    // (Anonymous cheers and gifts come without a name.)
    let user = text(&event["user_name"]).unwrap_or_else(|| "Someone".to_owned());
    let count = |value: &Value| value.as_u64().unwrap_or(0).min(u64::from(u32::MAX)) as u32;
    Some(match kind {
        "channel.chat.message" => {
            let has = |badge: &str| {
                event["badges"]
                    .as_array()
                    .is_some_and(|badges| badges.iter().any(|b| b["set_id"] == badge))
            };
            StreamEvent::Chat {
                user: text(&event["chatter_user_name"])?,
                text: text(&event["message"]["text"])?,
                roles: Roles {
                    broadcaster: has("broadcaster"),
                    moderator: has("moderator"),
                    subscriber: has("subscriber") || has("founder"),
                },
            }
        }
        "channel.channel_points_custom_reward_redemption.add" => StreamEvent::Redeem {
            user,
            reward: text(&event["reward"]["title"])?,
        },
        "channel.follow" => StreamEvent::Follow { user },
        // Gifted ones come as one "gave N subs" instead.
        "channel.subscribe" if event["is_gift"] == true => return None,
        "channel.subscribe" | "channel.subscription.message" => StreamEvent::Subscribe { user },
        "channel.subscription.gift" => StreamEvent::GiftSubs {
            user,
            count: count(&event["total"]),
        },
        "channel.raid" => StreamEvent::Raid {
            user: text(&event["from_broadcaster_user_name"])?,
            viewers: count(&event["viewers"]),
        },
        "channel.cheer" => StreamEvent::Bits {
            user,
            bits: count(&event["bits"]),
        },
        _ => return None,
    })
}

/// Keeps a new sign-in in the settings.
fn keep_sign_in(twitch: Res<Twitch>, mut settings: ResMut<AppSettings>) {
    let new = twitch.0.signed_in.lock().unwrap_or_else(|p| p.into_inner()).take();
    let Some((refresh, login)) = new else { return };
    let login = login.unwrap_or_else(|| settings.twitch.login.clone());
    if settings.twitch.refresh_token != refresh || settings.twitch.login != login {
        settings.twitch.refresh_token = refresh;
        settings.twitch.login = login;
        // Written now, not after the usual short wait: the sign-in before
        // this one has just stopped working, so if Snapera were closed or
        // killed first, the next start would need a code.
        if let Err(err) = crate::settings::save(&settings) {
            warn!("Could not save settings: {err}");
        }
    }
}

/// A Client ID kept in the settings that Twitch no longer knows (one from
/// an older build, say) is dropped, with the sign-in that went with it:
/// the next try uses Snapera's own.
fn drop_refused_client(twitch: Res<Twitch>, mut settings: ResMut<AppSettings>) {
    if settings.twitch.client_id.trim().is_empty() {
        return;
    }
    let refused = matches!(twitch.status(), Status::Failed(why) if is_refused_client(&why));
    if refused {
        settings.twitch.client_id.clear();
        settings.twitch.refresh_token.clear();
        settings.twitch.login.clear();
        let mine = twitch.0.wanted.load(Ordering::Relaxed);
        twitch.set(mine, Status::Failed("A Twitch setting kept from an older Snapera was out of date and has been cleared. Sign in again.".into()));
    }
}

/// Whether Twitch's answer says it doesn't know the Client ID.
fn is_refused_client(why: &str) -> bool {
    let why = why.to_lowercase();
    why.contains("invalid client") || why.contains("invalid_client")
}

fn connect_at_start(twitch: Res<Twitch>, settings: Res<AppSettings>, events: Res<StreamEvents>) {
    let t = &settings.twitch;
    if settings.online.twitch && t.connect_at_start && !t.refresh_token.is_empty() {
        twitch.connect(t, events.clone());
    }
}

pub struct TwitchPlugin;

impl Plugin for TwitchPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Twitch>()
            .add_systems(Startup, connect_at_start)
            .add_systems(Update, (keep_sign_in, drop_refused_client));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    #[test]
    fn reads_twitchs_notifications() {
        let chat = json!({
            "chatter_user_name": "Viewer",
            "message": { "text": "!wave hi" },
            "badges": [{ "set_id": "subscriber", "id": "6" }, { "set_id": "moderator", "id": "1" }],
        });
        assert_eq!(
            event_of("channel.chat.message", &chat),
            Some(StreamEvent::Chat {
                user: "Viewer".into(),
                text: "!wave hi".into(),
                roles: Roles {
                    broadcaster: false,
                    moderator: true,
                    subscriber: true,
                },
            })
        );
        let redeem = json!({ "user_name": "V", "reward": { "title": "Hydrate" } });
        assert_eq!(
            event_of("channel.channel_points_custom_reward_redemption.add", &redeem),
            Some(StreamEvent::Redeem {
                user: "V".into(),
                reward: "Hydrate".into(),
            })
        );
        assert_eq!(
            event_of("channel.follow", &json!({ "user_name": "V" })),
            Some(StreamEvent::Follow { user: "V".into() })
        );
        // One of a batch of gifts isn't an event of its own.
        assert_eq!(event_of("channel.subscribe", &json!({ "user_name": "V", "is_gift": true })), None);
        assert_eq!(
            event_of("channel.subscribe", &json!({ "user_name": "V", "is_gift": false })),
            Some(StreamEvent::Subscribe { user: "V".into() })
        );
        assert_eq!(
            event_of("channel.subscription.gift", &json!({ "user_name": null, "is_anonymous": true, "total": 5 })),
            Some(StreamEvent::GiftSubs {
                user: "Someone".into(),
                count: 5,
            })
        );
        assert_eq!(
            event_of("channel.raid", &json!({ "from_broadcaster_user_name": "R", "viewers": 42 })),
            Some(StreamEvent::Raid {
                user: "R".into(),
                viewers: 42,
            })
        );
        assert_eq!(
            event_of("channel.cheer", &json!({ "user_name": "V", "bits": 100, "message": "pog" })),
            Some(StreamEvent::Bits {
                user: "V".into(),
                bits: 100,
            })
        );
        assert_eq!(event_of("channel.update", &json!({})), None);
    }

    #[test]
    fn the_token_stays_out_of_logs() {
        let settings = TwitchSettings {
            client_id: "abc".into(),
            refresh_token: "very-secret".into(),
            ..Default::default()
        };
        assert!(!format!("{settings:?}").contains("very-secret"));
    }

    /// A stand-in for Twitch on this PC: answers the sign-in and the
    /// requests, then says hello on the WebSocket and sends one chat message.
    /// Returns what it was asked, for checking.
    fn stand_in_twitch() -> (Endpoints, Arc<Mutex<Vec<String>>>) {
        let http = TcpListener::bind("127.0.0.1:0").unwrap();
        let ws = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoints = Endpoints {
            id: format!("http://{}", http.local_addr().unwrap()),
            api: format!("http://{}/helix", http.local_addr().unwrap()),
            ws: format!("ws://{}", ws.local_addr().unwrap()),
        };
        let asked = Arc::new(Mutex::new(Vec::new()));
        let log = asked.clone();
        std::thread::spawn(move || {
            let mut polls = 0;
            for stream in http.incoming() {
                let Ok(mut stream) = stream else { break };
                let mut reader = BufReader::new(stream.try_clone().unwrap());
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                let path = line.split_whitespace().nth(1).unwrap_or_default().to_owned();
                let mut length = 0;
                loop {
                    let mut header = String::new();
                    reader.read_line(&mut header).unwrap();
                    if header.trim().is_empty() {
                        break;
                    }
                    if let Some(v) = header.to_lowercase().strip_prefix("content-length:") {
                        length = v.trim().parse().unwrap();
                    }
                }
                let mut body = vec![0; length];
                reader.read_exact(&mut body).unwrap();
                let body = String::from_utf8_lossy(&body).into_owned();
                log.lock().unwrap().push(format!("{path} {body}"));
                let (status, answer) = if path == "/oauth2/device" {
                    (
                        "200 OK",
                        json!({ "device_code": "dev", "user_code": "ABCD-EFGH", "verification_uri": "https://twitch.example/activate", "interval": 1, "expires_in": 60 }),
                    )
                } else if path == "/oauth2/token" && body.contains("device_code") {
                    polls += 1;
                    // Not typed in at first.
                    if polls < 2 {
                        ("400 Bad Request", json!({ "status": 400, "message": "authorization_pending" }))
                    } else {
                        ("200 OK", json!({ "access_token": "access", "refresh_token": "refresh-1" }))
                    }
                } else if path == "/oauth2/token" {
                    ("400 Bad Request", json!({ "status": 400, "message": "Invalid refresh token" }))
                } else if path == "/helix/users" {
                    ("200 OK", json!({ "data": [{ "id": "42", "login": "streamer", "display_name": "Streamer" }] }))
                } else if body.contains("channel_points") {
                    // As for a channel that isn't an affiliate.
                    ("403 Forbidden", json!({ "status": 403, "message": "subscription missing proper authorization" }))
                } else {
                    ("202 Accepted", json!({ "data": [] }))
                };
                let answer = answer.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        std::thread::spawn(move || {
            let Ok((stream, _)) = ws.accept() else { return };
            let mut socket = tungstenite::accept(stream).unwrap();
            let hello = json!({
                "metadata": { "message_type": "session_welcome" },
                "payload": { "session": { "id": "session-1", "keepalive_timeout_seconds": 30 } },
            });
            socket.send(Message::text(hello.to_string())).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            let chat = json!({
                "metadata": { "message_type": "notification", "message_id": "m1", "subscription_type": "channel.chat.message" },
                "payload": { "event": { "chatter_user_name": "Viewer", "message": { "text": "!wave" }, "badges": [] } },
            });
            // Twice, as Twitch sometimes does: it should count once.
            socket.send(Message::text(chat.to_string())).unwrap();
            socket.send(Message::text(chat.to_string())).unwrap();
            std::thread::sleep(Duration::from_millis(1500));
            // The connection drops; the next one is let in too.
            drop(socket);
            let Ok((stream, _)) = ws.accept() else { return };
            let mut socket = tungstenite::accept(stream).unwrap();
            socket.send(Message::text(hello.to_string().replace("session-1", "session-2"))).unwrap();
            std::thread::sleep(Duration::from_secs(20));
        });
        (endpoints, asked)
    }

    #[test]
    fn signs_in_with_a_code_and_hears_chat() {
        let (endpoints, asked) = stand_in_twitch();
        let twitch = Twitch::default();
        let events = StreamEvents::default();
        let settings = TwitchSettings {
            client_id: "client".into(),
            // (One that no longer works: a new code is asked for.)
            refresh_token: "old".into(),
            ..Default::default()
        };
        twitch.start(&settings, events.clone(), endpoints);

        let wait_for = |what: &dyn Fn() -> bool| {
            let started = Instant::now();
            while !what() {
                assert!(started.elapsed() < Duration::from_secs(20), "status: {:?}", twitch.status());
                std::thread::sleep(Duration::from_millis(50));
            }
        };
        // The code is shown while Twitch waits for it.
        wait_for(&|| matches!(twitch.status(), Status::Code { .. }));
        assert_eq!(
            twitch.status(),
            Status::Code {
                code: "ABCD-EFGH".into(),
                url: "https://twitch.example/activate".into(),
            }
        );
        // Then it listens, and says what it wasn't allowed to hear.
        wait_for(&|| matches!(twitch.status(), Status::Connected { .. }));
        assert_eq!(
            twitch.status(),
            Status::Connected {
                login: "Streamer".into(),
                missing: vec!["channel points".into()],
            }
        );
        // The new sign-in is there to keep.
        assert_eq!(
            twitch.0.signed_in.lock().unwrap().clone(),
            Some(("refresh-1".to_owned(), Some("Streamer".to_owned())))
        );
        // The chat message arrives, once.
        let queue = events.clone();
        let mut heard = Vec::new();
        let started = Instant::now();
        while heard.is_empty() && started.elapsed() < Duration::from_secs(10) {
            heard = queue.take_for_test();
            std::thread::sleep(Duration::from_millis(50));
        }
        std::thread::sleep(Duration::from_millis(300));
        heard.extend(queue.take_for_test());
        assert_eq!(
            heard,
            [StreamEvent::Chat {
                user: "Viewer".into(),
                text: "!wave".into(),
                roles: Roles::default(),
            }]
        );
        // It asked for its events on that connection, as the streamer.
        let asked = asked.lock().unwrap().join("\n");
        assert!(asked.contains("/oauth2/device client_id=client"), "{asked}");
        assert!(asked.contains("\"session_id\":\"session-1\""), "{asked}");
        assert!(asked.contains("channel.chat.message") && asked.contains("channel.cheer"), "{asked}");
        assert!(asked.contains("\"moderator_user_id\":\"42\""), "{asked}");

        // The connection drops: it says so, and connects again.
        wait_for(&|| twitch.status() == Status::Reconnecting);
        wait_for(&|| matches!(twitch.status(), Status::Connected { .. }));

        twitch.disconnect();
        assert_eq!(twitch.status(), Status::Off);
    }

    #[test]
    fn waits_longer_only_for_connections_that_dont_hold() {
        let (short, long) = (Duration::from_secs(1), Duration::from_secs(3600));
        let mut failures = 0;
        let waits: Vec<u64> = [short, short, short, long, short, long].map(|held| again_in(&mut failures, held).as_secs()).into();
        assert_eq!(waits, [2, 10, 15, 2, 10, 2]);
        failures = 50;
        assert_eq!(again_in(&mut failures, short).as_secs(), 30);
    }

    #[test]
    fn not_reaching_twitch_keeps_the_sign_in() {
        // (An address nothing listens at.)
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let nowhere = format!("http://{}", taken.local_addr().unwrap());
        drop(taken);
        let endpoints = Endpoints {
            id: nowhere.clone(),
            api: nowhere.clone(),
            ws: nowhere,
        };
        let twitch = Twitch::default();
        let settings = TwitchSettings {
            client_id: "client".into(),
            refresh_token: "kept".into(),
            ..Default::default()
        };
        twitch.start(&settings, StreamEvents::default(), endpoints);
        let started = Instant::now();
        while twitch.status() != Status::Reconnecting {
            assert!(started.elapsed() < Duration::from_secs(10), "status: {:?}", twitch.status());
            std::thread::sleep(Duration::from_millis(50));
        }
        // It keeps trying with the sign-in it has: no code, no failure,
        // nothing new to keep.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(twitch.status(), Status::Reconnecting);
        assert_eq!(twitch.0.signed_in.lock().unwrap().clone(), None);
        twitch.disconnect();
    }

    #[test]
    fn signs_in_as_snapera_unless_told_otherwise() {
        assert_eq!(TwitchSettings::default().client(), CLIENT_ID);
        let own = TwitchSettings {
            client_id: "  mine  ".into(),
            ..Default::default()
        };
        assert_eq!(own.client(), "mine");
        // Nothing of the sign-in is saved until there is one.
        assert_eq!(serde_json::to_string(&TwitchSettings::default()).unwrap(), r#"{"connect_at_start":false}"#);
    }

    #[test]
    fn a_client_twitch_does_not_know_is_told_apart() {
        assert!(is_refused_client("Twitch didn't accept Snapera's sign-in request (invalid client)."));
        assert!(is_refused_client("Twitch refused the sign-in: Invalid_Client"));
        assert!(!is_refused_client("Couldn't reach Twitch: timed out"));
        assert!(!is_refused_client("Twitch refused the sign-in: invalid device code"));
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((keep_sign_in, drop_refused_client, connect_at_start));
    }
}
