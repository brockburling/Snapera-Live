//! YouTube: signing in from Snapera and hearing the live chat.
//!
//! Sign-in is Google's "TV and limited-input device" way: Snapera asks
//! Google for a short code, the streamer types it at google.com/device in
//! their browser, and Google hands Snapera a token. No password passes
//! through Snapera. It asks for one permission, read-only.
//!
//! What it hears is the live chat of the signed-in channel's broadcast:
//! messages, Super Chats and Super Stickers, new members and gifted
//! memberships. Google pushes them over one long-lived call
//! (`liveChatMessages.streamList`, see `youtube_grpc`), so nothing is asked
//! over and over; if that can't be had, Snapera falls back to asking every
//! so often.
//!
//! Google gives each app a daily allowance of "units", shared by everyone
//! who uses Snapera's built-in sign-in, so this module spends as few as it
//! can: 1 to learn the channel, 1 to look for a live broadcast (every minute
//! and a half while there is none, less often the longer there's none: see
//! `look_wait`), 5 per chat connection. The chat is only
//! listened to while the channel is live.
//!
//! Everything here runs on a thread of its own and costs nothing while
//! nothing happens. What it hears goes to `triggers` as `StreamEvent`s.

use std::collections::VecDeque;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::RecvTimeoutError;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::persist::AppSettings;
use crate::triggers::{Roles, StreamEvent, StreamEvents};
use crate::youtube_grpc::{self as grpc, Pushed};

/// Snapera Live's own client at Google (of the "TVs and Limited Input
/// devices" kind). It says which app is asking, not whose channel: that is
/// whoever types the sign-in code. Google's sign-in for installed apps wants
/// the "secret" sent along; an app on people's computers can't keep one, and
/// Google doesn't treat it as one.
const CLIENT_ID: &str = "706277828309-lo024m4pj78r8ot3hmkfj9i05bk7ac56.apps.googleusercontent.com";
/// (From `secrets.env` when built, see build.rs: not in git, as Google
/// switches off any it finds posted.)
const CLIENT_SECRET: &str = env!("SNAPERA_YOUTUBE_CLIENT_SECRET");

/// Read-only.
const SCOPE: &str = "https://www.googleapis.com/auth/youtube.readonly";

/// How often to look for a broadcast while there is none, to begin with.
const LOOK_EVERY: Duration = Duration::from_secs(90);

/// How long to wait before looking for a broadcast again, after so many
/// looks in a row found none. Each look costs a unit of the allowance
/// everyone shares, and a Snapera left open all day with no stream would
/// spend a tenth of it by itself at one look every minute and a half. So:
/// that often for the first ten minutes or so (someone about to go live),
/// then every six minutes for an hour, then every ten. Connecting again
/// starts over.
fn look_wait(base: Duration, empty_looks: u32) -> Duration {
    match empty_looks {
        0..=6 => base,
        7..=16 => base * 4,
        _ => base.mul_f32(6.67),
    }
}
/// The least time between two chat connections.
const CONNECT_GAP: Duration = Duration::from_secs(5);
/// How often to ask for chat when Google's push doesn't hold (5 units a go).
const ASK_EVERY: Duration = Duration::from_secs(15);

#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct YouTubeSettings {
    /// Another client to sign in with, in place of Snapera's own (from a
    /// Google Cloud project of your own, with its own daily allowance).
    /// Usually empty.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_secret: String,
    /// Lets Snapera sign in again without a new code. Only good with the
    /// client it was given to.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refresh_token: String,
    /// The channel signed in to, for showing.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub channel: String,
    /// Connect when Snapera starts (once it has been signed in).
    pub connect_at_start: bool,
}

// (Written by hand so the token never ends up in a log.)
impl std::fmt::Debug for YouTubeSettings {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YouTubeSettings")
            .field("own_client", &!self.client_id.is_empty())
            .field("signed_in", &!self.refresh_token.is_empty())
            .field("channel", &self.channel)
            .field("connect_at_start", &self.connect_at_start)
            .finish()
    }
}

impl YouTubeSettings {
    /// The client to sign in with: (id, secret).
    fn client(&self) -> (String, String) {
        let own = self.client_id.trim();
        if own.is_empty() {
            (CLIENT_ID.to_owned(), CLIENT_SECRET.to_owned())
        } else {
            (own.to_owned(), self.client_secret.trim().to_owned())
        }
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
    /// Signed in, but the channel has no broadcast with a chat right now;
    /// looking again every so often.
    Waiting { channel: String },
    /// Listening to the broadcast's chat.
    Connected { channel: String },
    /// Lost the connection; trying again.
    Reconnecting,
    Failed(String),
}

/// Google's addresses (other ones in tests).
#[derive(Clone, Debug)]
struct Endpoints {
    oauth: String,
    api: String,
    /// Where the pushed chat is (`youtube_grpc`).
    push: String,
}

impl Default for Endpoints {
    fn default() -> Self {
        Self {
            oauth: "https://oauth2.googleapis.com".into(),
            api: "https://youtube.googleapis.com/youtube/v3".into(),
            push: "https://youtube.googleapis.com".into(),
        }
    }
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    /// A new sign-in to keep: (refresh token, channel).
    signed_in: Mutex<Option<(String, String)>>,
    /// Which connection is the wanted one; older ones stop.
    wanted: AtomicU64,
    /// Units of Google's daily allowance spent since Snapera started.
    units: AtomicU64,
}

/// The YouTube connection.
#[derive(Resource, Clone, Default)]
pub struct YouTube(Arc<Shared>);

impl YouTube {
    pub fn status(&self) -> Status {
        self.0.status.lock().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// Units of Google's daily allowance spent since Snapera started.
    pub fn units(&self) -> u64 {
        self.0.units.load(Ordering::Relaxed)
    }

    fn set(&self, mine: u64, status: Status) {
        // (A connection that was told to stop no longer speaks.)
        if self.0.wanted.load(Ordering::Relaxed) == mine {
            *self.0.status.lock().unwrap_or_else(|p| p.into_inner()) = status;
        }
    }

    /// Signs in (with the kept token, or a new code) and listens.
    pub fn connect(&self, settings: &YouTubeSettings, events: StreamEvents) {
        self.start(settings, events, Endpoints::default(), Pace::default());
    }

    fn start(&self, settings: &YouTubeSettings, events: StreamEvents, endpoints: Endpoints, pace: Pace) {
        let (client_id, client_secret) = settings.client();
        let mine = self.0.wanted.fetch_add(1, Ordering::Relaxed) + 1;
        self.set(mine, Status::Starting);
        let session = Session {
            youtube: self.clone(),
            mine,
            client_id,
            client_secret,
            endpoints,
            events,
            pace,
        };
        let refresh = settings.refresh_token.clone();
        let spawned = std::thread::Builder::new().name("youtube".into()).spawn(move || {
            if let Err(why) = session.run(refresh) {
                session.youtube.set(session.mine, Status::Failed(why));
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

/// The waits (short ones in tests).
#[derive(Clone, Copy, Debug)]
struct Pace {
    look: Duration,
    gap: Duration,
    ask: Duration,
}

impl Default for Pace {
    fn default() -> Self {
        Self {
            look: LOOK_EVERY,
            gap: CONNECT_GAP,
            ask: ASK_EVERY,
        }
    }
}

struct Tokens {
    access: String,
    refresh: String,
    /// When the access token stops working.
    until: Instant,
}

/// A stop was asked for.
struct Stopped;

/// Why listening to a chat ended.
#[derive(Debug)]
enum ChatEnd {
    Stopped,
    /// The broadcast (or its chat) is over.
    Over,
    /// The access token ran out.
    Token,
    /// Google closed the pushed chat in the ordinary way: it's carried on
    /// from the same place on a new connection.
    Ended,
    /// Something to try again after.
    Lost(String),
    /// Something trying again won't fix.
    Failed(String),
}

struct Session {
    youtube: YouTube,
    mine: u64,
    client_id: String,
    client_secret: String,
    endpoints: Endpoints,
    events: StreamEvents,
    pace: Pace,
}

/// A chat being listened to.
struct Chat {
    id: String,
    /// Where to carry on from (none: only what's said from now on).
    page: Option<String>,
    /// Messages already passed on (Google can repeat some on reconnecting).
    seen: VecDeque<String>,
    /// Google's push ended too soon too often: ask every so often instead.
    asking: bool,
    short_connections: u32,
    told_how_long: bool,
}

impl Session {
    fn stopped(&self) -> bool {
        self.youtube.0.wanted.load(Ordering::Relaxed) != self.mine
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

    fn spend(&self, units: u64) {
        self.youtube.0.units.fetch_add(units, Ordering::Relaxed);
    }

    fn keep(&self, tokens: &Tokens, channel: &str) {
        *self.youtube.0.signed_in.lock().unwrap_or_else(|p| p.into_inner()) =
            Some((tokens.refresh.clone(), channel.to_owned()));
    }

    fn run(&self, refresh: String) -> Result<(), String> {
        // The kept sign-in if Google still takes it, else a new code. (Not
        // reaching Google is no reason to ask for a code: it's tried again.)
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
                Ok(tokens) => tokens,
                Err(None) => return Ok(()),
                Err(Some(why)) => return Err(why),
            },
        };
        let channel = self.channel(&tokens.access)?;
        self.keep(&tokens, &channel);

        let mut failures = 0u32;
        // Looks in a row that found no broadcast.
        let mut empty_looks = 0u32;
        loop {
            if self.stopped() {
                return Ok(());
            }
            // An access token lasts about an hour.
            if tokens.until.saturating_duration_since(Instant::now()) < Duration::from_secs(120) {
                match self.renew(&tokens.refresh) {
                    Ok(Some(new)) => {
                        tokens = new;
                        self.keep(&tokens, &channel);
                    }
                    Ok(None) => {
                        return Err(
                            "Google wants a new sign-in. Sign in again. While Snapera's YouTube sign-in is still in \
                             Google's testing stage, that's every 7 days."
                                .into(),
                        );
                    }
                    Err(Stopped) => return Ok(()),
                }
            }
            let found = match self.live_chat(&tokens.access) {
                Ok(found) => found,
                Err(ChatEnd::Failed(why)) => return Err(why),
                // (One turned down again and again is waited with, below:
                // every look costs units.)
                Err(ChatEnd::Token) if failures == 0 => {
                    failures = 1;
                    tokens.until = Instant::now();
                    continue;
                }
                Err(end) => {
                    if matches!(end, ChatEnd::Token) {
                        tokens.until = Instant::now();
                    }
                    failures += 1;
                    warn!("YouTube: {end:?}; trying again");
                    self.youtube.set(self.mine, Status::Reconnecting);
                    if self.wait(Duration::from_secs(u64::from(failures.min(6)) * 5)).is_err() {
                        return Ok(());
                    }
                    continue;
                }
            };
            failures = 0;
            let Some(id) = found else {
                empty_looks += 1;
                self.youtube.set(self.mine, Status::Waiting { channel: channel.clone() });
                if self.wait(look_wait(self.pace.look, empty_looks)).is_err() {
                    return Ok(());
                }
                continue;
            };
            empty_looks = 0;
            let mut chat = Chat {
                id,
                page: None,
                seen: VecDeque::new(),
                asking: false,
                short_connections: 0,
                told_how_long: false,
            };
            self.youtube.set(self.mine, Status::Connected { channel: channel.clone() });
            info!("YouTube: listening to the chat of {channel}");
            // Listen until this chat is over.
            loop {
                let started = Instant::now();
                let end = if chat.asking {
                    self.ask(&tokens, &mut chat)
                } else {
                    self.listen(&tokens, &mut chat)
                };
                match end {
                    ChatEnd::Stopped => return Ok(()),
                    ChatEnd::Failed(why) => return Err(why),
                    ChatEnd::Over => {
                        info!("YouTube: that chat is over ({} units spent so far)", self.youtube.units());
                        break;
                    }
                    ChatEnd::Token => {
                        tokens.until = Instant::now();
                        break;
                    }
                    ChatEnd::Ended => {
                        let held = started.elapsed();
                        if !chat.told_how_long {
                            chat.told_how_long = true;
                            info!("YouTube: Google closed the chat connection after {:.0} s; carrying on from the same place", held.as_secs_f32());
                        }
                        chat.short_connections = 0;
                        // Each connection costs units: never more of them
                        // than asking every so often would make.
                        if self.wait(self.pace.ask.saturating_sub(held)).is_err() {
                            return Ok(());
                        }
                        if tokens.until.saturating_duration_since(Instant::now()) < Duration::from_secs(120) {
                            break;
                        }
                    }
                    ChatEnd::Lost(why) => {
                        let short = started.elapsed() < Duration::from_secs(20);
                        chat.short_connections = if short { chat.short_connections + 1 } else { 0 };
                        if chat.short_connections >= 3 && !chat.asking {
                            warn!("YouTube: the chat connection doesn't hold ({why}); asking every so often instead");
                            chat.asking = true;
                        }
                        if !why.is_empty() {
                            info!("YouTube: {why}; connecting again");
                        }
                        // Never faster than this, whatever happens: each
                        // connection costs units.
                        let gap = self.pace.gap * (chat.short_connections + 1).min(12);
                        if self.wait(gap).is_err() {
                            return Ok(());
                        }
                        if tokens.until.saturating_duration_since(Instant::now()) < Duration::from_secs(120) {
                            break;
                        }
                    }
                }
            }
        }
    }

    fn form(&self, path: &str, fields: &[(&str, &str)]) -> Result<Value, (u16, String)> {
        let url = format!("{}{path}", self.endpoints.oauth);
        read_json(ureq::post(&url).timeout(Duration::from_secs(20)).send_form(fields))
    }

    /// A fresh access token. The error says whether the sign-in is gone for
    /// good (true), and why.
    fn refresh(&self, refresh: &str) -> Result<Tokens, (bool, String)> {
        let got = self
            .form(
                "/token",
                &[
                    ("client_id", &self.client_id),
                    ("client_secret", &self.client_secret),
                    ("grant_type", "refresh_token"),
                    ("refresh_token", refresh),
                ],
            )
            .map_err(|(status, why)| (status == 400 || status == 401, why))?;
        // (Google keeps the same refresh token.)
        tokens_of(&got, Some(refresh)).ok_or_else(|| (false, "Google's answer had no token".to_owned()))
    }

    /// Renews the kept sign-in, trying for as long as Google can't be
    /// reached. `Ok(None)`: Google says it's no longer good.
    fn renew(&self, refresh: &str) -> Result<Option<Tokens>, Stopped> {
        let mut tries = 0u64;
        loop {
            match self.refresh(refresh) {
                Ok(tokens) => return Ok(Some(tokens)),
                Err((true, why)) => {
                    warn!("YouTube: the kept sign-in is no longer good ({why})");
                    return Ok(None);
                }
                Err((false, why)) => {
                    tries += 1;
                    if tries == 1 {
                        warn!("YouTube: Google couldn't be reached ({why}); trying again");
                    }
                    self.youtube.set(self.mine, Status::Reconnecting);
                    self.wait(Duration::from_secs((tries * 5).min(30)))?;
                }
            }
        }
    }

    /// The device code way. `Err(None)`: stopped.
    fn sign_in(&self) -> Result<Tokens, Option<String>> {
        let start = self
            .form("/device/code", &[("client_id", &self.client_id), ("scope", SCOPE)])
            .map_err(|(status, why)| {
                Some(if status == 0 {
                    format!("Couldn't reach Google: {why}")
                } else {
                    format!("Google didn't accept Snapera's sign-in request ({why}).")
                })
            })?;
        let text = |key: &str| start[key].as_str().unwrap_or_default().to_owned();
        let (device_code, code, url) = (text("device_code"), text("user_code"), text("verification_url"));
        if device_code.is_empty() || code.is_empty() {
            return Err(Some("Google's answer had no code".into()));
        }
        let url = if url.is_empty() { "https://www.google.com/device".to_owned() } else { url };
        let mut every = Duration::from_secs(start["interval"].as_u64().unwrap_or(5).clamp(1, 30));
        let until = Instant::now() + Duration::from_secs(start["expires_in"].as_u64().unwrap_or(1800));
        self.youtube.set(self.mine, Status::Code { code, url });
        while Instant::now() < until {
            self.wait(every).map_err(|_| None)?;
            let asked = self.form(
                "/token",
                &[
                    ("client_id", &self.client_id),
                    ("client_secret", &self.client_secret),
                    ("device_code", &device_code),
                    ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
                ],
            );
            match asked {
                Ok(got) => {
                    self.youtube.set(self.mine, Status::Starting);
                    return tokens_of(&got, None).ok_or_else(|| Some("Google's answer had no token".into()));
                }
                // Not typed in yet.
                Err((_, why)) if why.contains("authorization_pending") => {}
                // (Not reached this time: the code is still good.)
                Err((0, _)) => {}
                Err((_, why)) if why.contains("slow_down") => every += Duration::from_secs(2),
                Err((_, why)) if why.contains("access_denied") => {
                    return Err(Some(
                        "Google said no. If the page said Snapera \"has not completed the Google verification \
                         process\", the Google account isn't on Snapera's list of testers yet."
                            .into(),
                    ));
                }
                Err((_, why)) => return Err(Some(format!("Google refused the sign-in: {why}"))),
            }
        }
        Err(Some("The code ran out before it was typed in. Connect again for a new one.".into()))
    }

    fn get(&self, access: &str, path_and_query: &str) -> Result<Value, (u16, String)> {
        let url = format!("{}{path_and_query}", self.endpoints.api);
        read_json(
            ureq::get(&url)
                .timeout(Duration::from_secs(20))
                .set("Authorization", &format!("Bearer {access}"))
                .call(),
        )
    }

    /// The signed-in channel's name.
    fn channel(&self, access: &str) -> Result<String, String> {
        self.spend(1);
        let got = self.get(access, "/channels?part=snippet&mine=true").map_err(|(status, why)| {
            if why.contains("accessNotConfigured") {
                "The YouTube Data API isn't turned on for Snapera's Google project.".to_owned()
            } else if status == 403 && why.contains("quotaExceeded") {
                out_of_units()
            } else {
                format!("Couldn't ask YouTube who signed in: {why}")
            }
        })?;
        match got["items"][0]["snippet"]["title"].as_str() {
            Some(name) => Ok(name.to_owned()),
            None => Err("That Google account has no YouTube channel.".into()),
        }
    }

    /// The chat of the channel's live broadcast. None: not live.
    ///
    /// (A scheduled broadcast has a chat too, open before it starts, and
    /// many channels always have one scheduled. Listening to that would
    /// spend Google's allowance all day with nobody there.)
    fn live_chat(&self, access: &str) -> Result<Option<String>, ChatEnd> {
        self.spend(1);
        let path = "/liveBroadcasts?part=snippet&broadcastStatus=active&broadcastType=all&maxResults=5";
        let got = self.get(access, path).map_err(|(status, why)| end_of(status, &why))?;
        let chat = got["items"]
            .as_array()
            .into_iter()
            .flatten()
            .find_map(|b| b["snippet"]["liveChatId"].as_str().filter(|id| !id.is_empty()));
        Ok(chat.map(str::to_owned))
    }

    fn chat_query(&self, chat: &Chat) -> String {
        let mut query = format!(
            "liveChatId={}&part=id,snippet,authorDetails&maxResults=200",
            url_part(&chat.id)
        );
        if let Some(page) = &chat.page {
            query.push_str("&pageToken=");
            query.push_str(&url_part(page));
        }
        query
    }

    /// Passes on what one answer holds. `old` are messages from before
    /// Snapera connected: they're remembered but set nothing off.
    fn take(&self, chat: &mut Chat, answer: &Value, old: bool) -> Result<(), ChatEnd> {
        if let Some(error) = answer.get("error") {
            let (status, why) = error_of(error);
            return Err(end_of(status, &why));
        }
        for item in answer["items"].as_array().into_iter().flatten() {
            let id = item["id"].as_str().unwrap_or_default();
            if !id.is_empty() {
                if chat.seen.iter().any(|s| s == id) {
                    continue;
                }
                chat.seen.push_back(id.to_owned());
                if chat.seen.len() > 400 {
                    chat.seen.pop_front();
                }
            }
            if !old && let Some(event) = event_of(item) {
                self.events.push(event);
            }
        }
        if let Some(page) = answer["nextPageToken"].as_str().filter(|p| !p.is_empty()) {
            chat.page = Some(page.to_owned());
        }
        if answer["offlineAt"].as_str().is_some_and(|at| !at.is_empty()) {
            return Err(ChatEnd::Over);
        }
        Ok(())
    }

    /// Google's push: one call that stays open and brings messages as
    /// they're said. Returns when it ends.
    fn listen(&self, tokens: &Tokens, chat: &mut Chat) -> ChatEnd {
        self.spend(5);
        let push = grpc::open(&self.endpoints.push, &tokens.access, grpc::request(&chat.id, chat.page.as_deref()));
        // Without a place to carry on from, Google first sends what was
        // said lately.
        let mut old = chat.page.is_none();
        loop {
            if self.stopped() {
                return ChatEnd::Stopped;
            }
            // (Reconnect before the token runs out, with the place kept.)
            if tokens.until.saturating_duration_since(Instant::now()) < Duration::from_secs(60) {
                return ChatEnd::Token;
            }
            match push.receive.recv_timeout(Duration::from_millis(250)) {
                Ok(Pushed::Answer(answer)) => {
                    if let Err(end) = self.take(chat, &answer, old) {
                        return end;
                    }
                    old = false;
                }
                Ok(Pushed::End { status, message }) => return end_of_push(status, &message),
                Ok(Pushed::Lost(why)) => return ChatEnd::Lost(why),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => return ChatEnd::Lost(String::new()),
            }
        }
    }

    /// The fallback: asks for what's new, waits, and so on.
    fn ask(&self, tokens: &Tokens, chat: &mut Chat) -> ChatEnd {
        loop {
            if tokens.until.saturating_duration_since(Instant::now()) < Duration::from_secs(60) {
                return ChatEnd::Token;
            }
            self.spend(5);
            let old = chat.page.is_none();
            let path = format!("/liveChat/messages?{}", self.chat_query(chat));
            let answer = match self.get(&tokens.access, &path) {
                Ok(answer) => answer,
                Err((status, why)) => return end_of(status, &why),
            };
            if let Err(end) = self.take(chat, &answer, old) {
                return end;
            }
            let asked = Duration::from_millis(answer["pollingIntervalMillis"].as_u64().unwrap_or(0));
            if self.wait(asked.max(self.pace.ask)).is_err() {
                return ChatEnd::Stopped;
            }
        }
    }
}

fn out_of_units() -> String {
    "Snapera's YouTube allowance from Google is used up for today (everyone using Snapera shares it). It comes back \
     at midnight Pacific time."
        .to_owned()
}

/// What a refused request means for listening.
fn end_of(status: u16, why: &str) -> ChatEnd {
    if why.contains("liveChatEnded") || why.contains("liveChatDisabled") || why.contains("liveChatNotFound") {
        ChatEnd::Over
    } else if why.contains("quotaExceeded") || why.contains("dailyLimitExceeded") {
        ChatEnd::Failed(out_of_units())
    } else if why.contains("accessNotConfigured") {
        ChatEnd::Failed("The YouTube Data API isn't turned on for Snapera's Google project.".into())
    } else if why.contains("liveStreamingNotEnabled") {
        ChatEnd::Failed("Live streaming isn't turned on for this YouTube channel yet (YouTube Studio > Go live).".into())
    } else if status == 401 {
        ChatEnd::Token
    } else if status == 404 {
        ChatEnd::Over
    } else {
        ChatEnd::Lost(format!("YouTube said {status}: {why}"))
    }
}

/// What the pushed chat's ending (gRPC's status, and what Google said with
/// it) means for listening.
fn end_of_push(status: u32, message: &str) -> ChatEnd {
    let quota = message.to_lowercase().contains("quota");
    match status {
        grpc::status::OK => ChatEnd::Ended,
        grpc::status::UNAUTHENTICATED => ChatEnd::Token,
        // (Google can't say here whether the chat ended or is switched off.)
        grpc::status::FAILED_PRECONDITION | grpc::status::NOT_FOUND => ChatEnd::Over,
        grpc::status::RESOURCE_EXHAUSTED | grpc::status::PERMISSION_DENIED if quota => ChatEnd::Failed(out_of_units()),
        grpc::status::PERMISSION_DENIED => match end_of(403, message) {
            ChatEnd::Lost(_) => ChatEnd::Lost(format!("YouTube wouldn't give the chat ({message})")),
            other => other,
        },
        _ => ChatEnd::Lost(format!("YouTube's chat push ended with {status}: {message}")),
    }
}

/// The status and reason in one of Google's error objects.
fn error_of(error: &Value) -> (u16, String) {
    // Sign-in errors are a word; the API's are an object with reasons.
    if let Some(word) = error.as_str() {
        return (0, word.to_owned());
    }
    let status = error["code"].as_u64().unwrap_or(0) as u16;
    let reason = error["errors"][0]["reason"].as_str().unwrap_or_default();
    let message = error["message"].as_str().unwrap_or_default();
    (status, format!("{reason} {message}").trim().to_owned())
}

fn failure_of(error: ureq::Error) -> (u16, String) {
    match error {
        ureq::Error::Status(status, response) => {
            let text = response.into_string().unwrap_or_default();
            let parsed = serde_json::from_str::<Value>(&text).ok();
            // (The push answers with a list, even for an error.)
            let error = parsed.as_ref().map(|v| if v.is_array() { &v[0]["error"] } else { &v["error"] });
            match error {
                Some(error) if !error.is_null() => (status, error_of(error).1),
                _ => (status, text.chars().take(200).collect()),
            }
        }
        other => (0, other.to_string()),
    }
}

/// An answer's JSON, or its status and what went wrong in words.
fn read_json(answer: Result<ureq::Response, ureq::Error>) -> Result<Value, (u16, String)> {
    match answer {
        Ok(response) => {
            let text = response.into_string().unwrap_or_default();
            Ok(serde_json::from_str(&text).unwrap_or(Value::Null))
        }
        Err(error) => Err(failure_of(error)),
    }
}

fn tokens_of(answer: &Value, kept_refresh: Option<&str>) -> Option<Tokens> {
    Some(Tokens {
        access: answer["access_token"].as_str()?.to_owned(),
        refresh: answer["refresh_token"].as_str().or(kept_refresh)?.to_owned(),
        until: Instant::now() + Duration::from_secs(answer["expires_in"].as_u64().unwrap_or(3600)),
    })
}

/// Makes text safe inside an address.
fn url_part(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'_' | b'.' | b'~') {
            out.push(byte as char);
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// What a chat message means for the triggers. (None: nothing they use.)
fn event_of(item: &Value) -> Option<StreamEvent> {
    let snippet = &item["snippet"];
    let author = &item["authorDetails"];
    let user = author["displayName"].as_str().unwrap_or("Someone").to_owned();
    let micros = |details: &Value| {
        let m = &details["amountMicros"];
        m.as_str().and_then(|s| s.parse::<f64>().ok()).or(m.as_f64()).unwrap_or(0.0)
    };
    let paid = |details: &Value| StreamEvent::SuperChat {
        user: user.clone(),
        amount: (micros(details) / 1_000_000.0) as f32,
        shown: details["amountDisplayString"].as_str().unwrap_or_default().to_owned(),
    };
    match snippet["type"].as_str()? {
        "textMessageEvent" => {
            let text = snippet["textMessageDetails"]["messageText"]
                .as_str()
                .or(snippet["displayMessage"].as_str())?
                .to_owned();
            Some(StreamEvent::YouTubeChat {
                user,
                text,
                roles: Roles {
                    broadcaster: author["isChatOwner"].as_bool().unwrap_or(false),
                    moderator: author["isChatModerator"].as_bool().unwrap_or(false),
                    subscriber: author["isChatSponsor"].as_bool().unwrap_or(false),
                },
            })
        }
        "superChatEvent" => Some(paid(&snippet["superChatDetails"])),
        "superStickerEvent" => Some(paid(&snippet["superStickerDetails"])),
        // A new member, or one saying so again on a later month.
        "newSponsorEvent" | "memberMilestoneChatEvent" => Some(StreamEvent::Member { user }),
        "membershipGiftingEvent" => Some(StreamEvent::GiftMembers {
            user,
            count: snippet["membershipGiftingDetails"]["giftMembershipsCount"].as_u64().unwrap_or(1) as u32,
        }),
        _ => None,
    }
}

/// Keeps a new sign-in in the settings.
fn keep_sign_in(youtube: Res<YouTube>, mut settings: ResMut<AppSettings>) {
    let new = youtube.0.signed_in.lock().unwrap_or_else(|p| p.into_inner()).take();
    if let Some((refresh, channel)) = new
        && (settings.youtube.refresh_token != refresh || settings.youtube.channel != channel)
    {
        settings.youtube.refresh_token = refresh;
        settings.youtube.channel = channel;
    }
}

fn connect_at_start(youtube: Res<YouTube>, settings: Res<AppSettings>, events: Res<StreamEvents>) {
    let y = &settings.youtube;
    if settings.online.youtube && y.connect_at_start && !y.refresh_token.is_empty() {
        youtube.connect(y, events.clone());
    }
}

pub struct YouTubePlugin;

impl Plugin for YouTubePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<YouTube>()
            .add_systems(Startup, connect_at_start)
            .add_systems(Update, keep_sign_in);
    }
}

#[cfg(test)]
mod tests {
    use std::io::{BufRead, BufReader, Read, Write};
    use std::net::TcpListener;

    use serde_json::json;

    use super::*;

    fn message(id: &str, kind: &str, extra: Value) -> Value {
        let mut snippet = json!({ "type": kind, "displayMessage": "shown" });
        for (k, v) in extra.as_object().unwrap() {
            snippet[k] = v.clone();
        }
        json!({
            "id": id,
            "snippet": snippet,
            "authorDetails": { "displayName": "Viewer", "isChatOwner": false, "isChatModerator": true, "isChatSponsor": false },
        })
    }

    #[test]
    fn reads_youtubes_chat_messages() {
        let chat = message("a", "textMessageEvent", json!({ "textMessageDetails": { "messageText": "!wave hi" } }));
        assert_eq!(
            event_of(&chat),
            Some(StreamEvent::YouTubeChat {
                user: "Viewer".into(),
                text: "!wave hi".into(),
                roles: Roles { broadcaster: false, moderator: true, subscriber: false },
            })
        );
        let paid = message(
            "b",
            "superChatEvent",
            json!({ "superChatDetails": { "amountMicros": "5000000", "currency": "USD", "amountDisplayString": "$5.00" } }),
        );
        assert_eq!(
            event_of(&paid),
            Some(StreamEvent::SuperChat { user: "Viewer".into(), amount: 5.0, shown: "$5.00".into() })
        );
        let sticker = message(
            "c",
            "superStickerEvent",
            json!({ "superStickerDetails": { "amountMicros": 2_500_000, "amountDisplayString": "€2.50" } }),
        );
        assert_eq!(
            event_of(&sticker),
            Some(StreamEvent::SuperChat { user: "Viewer".into(), amount: 2.5, shown: "€2.50".into() })
        );
        assert_eq!(event_of(&message("d", "newSponsorEvent", json!({}))), Some(StreamEvent::Member { user: "Viewer".into() }));
        let gift = message("e", "membershipGiftingEvent", json!({ "membershipGiftingDetails": { "giftMembershipsCount": 5 } }));
        assert_eq!(event_of(&gift), Some(StreamEvent::GiftMembers { user: "Viewer".into(), count: 5 }));
        // Things triggers don't use.
        assert_eq!(event_of(&message("f", "giftMembershipReceivedEvent", json!({}))), None);
        assert_eq!(event_of(&message("g", "messageDeletedEvent", json!({}))), None);
    }

    #[test]
    fn says_why_a_request_was_refused() {
        let error = json!({ "code": 403, "message": "The live chat is no longer live.", "errors": [{ "reason": "liveChatEnded" }] });
        let (status, why) = error_of(&error);
        assert!(matches!(end_of(status, &why), ChatEnd::Over));
        assert!(matches!(end_of(403, "quotaExceeded …"), ChatEnd::Failed(_)));
        assert!(matches!(end_of(401, "authError"), ChatEnd::Token));
        assert!(matches!(end_of(500, "backendError"), ChatEnd::Lost(_)));
        assert_eq!(error_of(&json!("authorization_pending")).1, "authorization_pending");
        assert_eq!(url_part("a b/c=d"), "a%20b%2Fc%3Dd");
    }

    #[test]
    fn knows_what_the_pushs_ending_means() {
        assert!(matches!(end_of_push(0, ""), ChatEnd::Ended));
        assert!(matches!(end_of_push(16, "expired"), ChatEnd::Token));
        assert!(matches!(end_of_push(9, "The live chat is no longer live."), ChatEnd::Over));
        assert!(matches!(end_of_push(5, "not found"), ChatEnd::Over));
        assert!(matches!(end_of_push(8, "Quota exceeded for quota metric"), ChatEnd::Failed(_)));
        assert!(matches!(end_of_push(8, "too fast"), ChatEnd::Lost(_)));
        assert!(matches!(end_of_push(7, "forbidden"), ChatEnd::Lost(_)));
        assert!(matches!(end_of_push(14, "unavailable"), ChatEnd::Lost(_)));
    }

    #[test]
    fn looks_less_often_the_longer_theres_no_stream() {
        let base = Duration::from_secs(90);
        assert_eq!(look_wait(base, 1), base);
        assert_eq!(look_wait(base, 6), base);
        assert_eq!(look_wait(base, 7), Duration::from_secs(360));
        assert!((look_wait(base, 40).as_secs_f32() - 600.0).abs() < 1.0);
        // A whole day with no stream: about a seventh of what looking every
        // minute and a half would spend.
        let (mut spent, mut time, mut looks) = (0u32, 0.0f32, 0u32);
        while time < 24.0 * 3600.0 {
            looks += 1;
            spent += 1;
            time += look_wait(base, looks).as_secs_f32();
        }
        assert!(spent < 170, "{spent}");
    }

    #[test]
    fn the_token_stays_out_of_logs() {
        let settings = YouTubeSettings {
            refresh_token: "very-secret".into(),
            client_secret: "also-secret".into(),
            client_id: "mine".into(),
            ..Default::default()
        };
        let shown = format!("{settings:?}");
        assert!(!shown.contains("secret"), "{shown}");
        assert_eq!(YouTubeSettings::default().client(), (CLIENT_ID.to_owned(), CLIENT_SECRET.to_owned()));
        assert_eq!(settings.client(), ("mine".to_owned(), "also-secret".to_owned()));
    }

    /// An address nothing listens at.
    fn nowhere() -> String {
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        format!("http://{}", taken.local_addr().unwrap())
    }

    /// Google's pushed chat, stood in for: an HTTP/2 server that speaks
    /// gRPC. The first call gets what was said before, then new messages,
    /// and is closed the ordinary way; the next carries on and stays open.
    fn stand_in_push(log: Arc<Mutex<Vec<String>>>) -> String {
        use crate::youtube_grpc::tests::{batch, said};
        use crate::youtube_grpc::{Field, fields, framed};
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", listener.local_addr().unwrap());
        listener.set_nonblocking(true).unwrap();
        std::thread::spawn(move || {
            let runtime = tokio::runtime::Builder::new_current_thread().enable_io().enable_time().build().unwrap();
            runtime.block_on(async move {
                let listener = tokio::net::TcpListener::from_std(listener).unwrap();
                loop {
                    let Ok((tcp, _)) = listener.accept().await else { break };
                    let log = log.clone();
                    tokio::spawn(async move {
                        let mut connection = h2::server::handshake(tcp).await.unwrap();
                        while let Some(Ok((request, mut respond))) = connection.accept().await {
                            let (head, mut body) = request.into_parts();
                            let mut sent = Vec::new();
                            while let Some(Ok(bytes)) = body.data().await {
                                sent.extend_from_slice(&bytes);
                            }
                            // (Framed: 5 bytes, then the request.)
                            let asked = fields(&sent[5..]).unwrap();
                            let text = |n: u32| {
                                asked
                                    .iter()
                                    .find_map(|f| match f {
                                        (field, Field::Bytes(b)) if *field == n => Some(String::from_utf8_lossy(b).into_owned()),
                                        _ => None,
                                    })
                                    .unwrap_or_default()
                            };
                            let page = text(99);
                            log.lock().unwrap().push(format!(
                                "push {} chat={} page={page} as={}",
                                head.uri.path(),
                                text(1),
                                head.headers["authorization"].to_str().unwrap()
                            ));
                            let answer = http::Response::builder()
                                .header("content-type", "application/grpc")
                                .body(())
                                .unwrap();
                            let mut out = respond.send_response(answer, false).unwrap();
                            if page.is_empty() {
                                let old = batch(&[said("m0", "Viewer", "!wave from before")], "p1");
                                out.send_data(framed(&old).into(), false).unwrap();
                                // (One of them twice: it should count once.)
                                let new = batch(
                                    &[said("m1", "Viewer", "!wave"), said("m1", "Viewer", "!wave"), said("m2", "Viewer", "hello")],
                                    "p2",
                                );
                                let stream = async move {
                                    tokio::time::sleep(Duration::from_millis(600)).await;
                                    out.send_data(framed(&new).into(), false).unwrap();
                                    tokio::time::sleep(Duration::from_millis(200)).await;
                                    let mut trailers = http::HeaderMap::new();
                                    trailers.insert("grpc-status", "0".parse().unwrap());
                                    out.send_trailers(trailers).unwrap();
                                };
                                tokio::spawn(stream);
                            } else {
                                let more = batch(&[said("m3", "Viewer", "again")], "p3");
                                out.send_data(framed(&more).into(), false).unwrap();
                                tokio::spawn(async move {
                                    tokio::time::sleep(Duration::from_secs(20)).await;
                                    drop(out);
                                });
                            }
                        }
                    });
                }
            });
        });
        at
    }

    /// Google and YouTube, on this computer. Returns what was asked of it.
    fn stand_in_youtube(push: bool) -> (Endpoints, Arc<Mutex<Vec<String>>>) {
        let http = TcpListener::bind("127.0.0.1:0").unwrap();
        let at = format!("http://{}", http.local_addr().unwrap());
        let asked = Arc::new(Mutex::new(Vec::new()));
        let endpoints = Endpoints {
            oauth: at.clone(),
            api: format!("{at}/youtube/v3"),
            push: if push { stand_in_push(asked.clone()) } else { nowhere() },
        };
        let log = asked.clone();
        std::thread::spawn(move || {
            let (mut polls, mut looks, mut asks) = (0, 0, 0);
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
                let said = |id: &str, text: &str| {
                    json!({
                        "id": id,
                        "snippet": { "type": "textMessageEvent", "textMessageDetails": { "messageText": text } },
                        "authorDetails": { "displayName": "Viewer" },
                    })
                };
                let (status, answer) = if path == "/device/code" {
                    (
                        "200 OK",
                        json!({ "device_code": "dev", "user_code": "ABC-DEF", "verification_url": "https://google.example/device", "interval": 1, "expires_in": 60 }),
                    )
                } else if path == "/token" && body.contains("device_code") {
                    polls += 1;
                    if polls < 2 {
                        ("428 Precondition Required", json!({ "error": "authorization_pending", "error_description": "Precondition Required" }))
                    } else {
                        ("200 OK", json!({ "access_token": "access", "refresh_token": "refresh-1", "expires_in": 3600 }))
                    }
                } else if path == "/token" {
                    ("400 Bad Request", json!({ "error": "invalid_grant", "error_description": "Token has been expired or revoked." }))
                } else if path.starts_with("/youtube/v3/channels") {
                    ("200 OK", json!({ "items": [{ "snippet": { "title": "My Channel" } }] }))
                } else if path.starts_with("/youtube/v3/liveBroadcasts") {
                    looks += 1;
                    // Not live at first; then live.
                    if looks >= 3 && path.contains("active") {
                        ("200 OK", json!({ "items": [{ "snippet": { "liveChatId": "chat 1" } }] }))
                    } else {
                        ("200 OK", json!({ "items": [] }))
                    }
                } else if path.starts_with("/youtube/v3/liveChat/messages") {
                    asks += 1;
                    match asks {
                        1 => ("200 OK", json!({ "items": [said("m0", "!wave from before")], "nextPageToken": "p1", "pollingIntervalMillis": 10 })),
                        2 => ("200 OK", json!({ "items": [said("m1", "!wave")], "nextPageToken": "p2", "pollingIntervalMillis": 10 })),
                        _ => (
                            "403 Forbidden",
                            json!({ "error": { "code": 403, "message": "ended", "errors": [{ "reason": "liveChatEnded" }] } }),
                        ),
                    }
                } else {
                    ("404 Not Found", json!({}))
                };
                let answer = answer.to_string();
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{answer}",
                    answer.len()
                );
            }
        });
        (endpoints, asked)
    }

    fn quick() -> Pace {
        Pace {
            look: Duration::from_millis(100),
            gap: Duration::from_millis(50),
            ask: Duration::from_millis(50),
        }
    }

    fn wait_for(mut what: impl FnMut() -> bool) -> bool {
        let until = Instant::now() + Duration::from_secs(15);
        while Instant::now() < until {
            if what() {
                return true;
            }
            std::thread::sleep(Duration::from_millis(50));
        }
        false
    }

    #[test]
    fn signs_in_with_a_code_waits_for_a_broadcast_and_hears_chat() {
        let (endpoints, asked) = stand_in_youtube(true);
        let youtube = YouTube::default();
        let events = StreamEvents::default();
        youtube.start(&YouTubeSettings::default(), events.clone(), endpoints, quick());
        assert!(wait_for(|| matches!(youtube.status(), Status::Code { .. })), "{:?}", youtube.status());
        assert_eq!(
            youtube.status(),
            Status::Code { code: "ABC-DEF".into(), url: "https://google.example/device".into() }
        );
        // No broadcast at first, then one.
        assert!(wait_for(|| matches!(youtube.status(), Status::Waiting { .. })), "{:?}", youtube.status());
        assert!(wait_for(|| matches!(youtube.status(), Status::Connected { .. })), "{:?}", youtube.status());
        assert_eq!(youtube.status(), Status::Connected { channel: "My Channel".into() });
        let mut heard = Vec::new();
        assert!(wait_for(|| {
            heard.extend(events.take_for_test());
            heard.len() >= 3
        }));
        // What was said before connecting sets nothing off, and a repeat
        // counts once.
        let texts: Vec<String> = heard
            .iter()
            .map(|e| match e {
                StreamEvent::YouTubeChat { text, .. } => text.clone(),
                other => format!("{other:?}"),
            })
            .collect();
        // (The last came on a second connection, after Google closed the
        // first: it carried on from the same place.)
        assert_eq!(texts, ["!wave", "hello", "again"]);
        // The sign-in is kept, with the secret sent to Google only.
        let kept = youtube.0.signed_in.lock().unwrap().clone();
        assert_eq!(kept, Some(("refresh-1".to_owned(), "My Channel".to_owned())));
        let asked = asked.lock().unwrap().clone();
        assert!(asked[0].starts_with("/device/code ") && asked[0].contains("youtube.readonly"), "{asked:?}");
        assert!(asked.iter().any(|a| a.starts_with("/token ") && a.contains("client_secret=")));
        let pushes: Vec<&String> = asked.iter().filter(|a| a.starts_with("push ")).collect();
        assert_eq!(
            pushes,
            [
                "push /youtube.api.v3.V3DataLiveChatMessageService/StreamList chat=chat 1 page= as=Bearer access",
                "push /youtube.api.v3.V3DataLiveChatMessageService/StreamList chat=chat 1 page=p2 as=Bearer access",
            ]
        );
        assert!(!asked.iter().any(|a| a.contains("upcoming")), "only a live broadcast's chat is listened to");
        assert!(youtube.units() >= 1 + 3 + 5 + 5);
        youtube.disconnect();
        assert_eq!(youtube.status(), Status::Off);
    }

    #[test]
    fn asks_every_so_often_when_the_push_isnt_there() {
        let (endpoints, asked) = stand_in_youtube(false);
        let youtube = YouTube::default();
        let events = StreamEvents::default();
        youtube.start(&YouTubeSettings::default(), events.clone(), endpoints, quick());
        let mut heard = Vec::new();
        assert!(
            wait_for(|| {
                heard.extend(events.take_for_test());
                !heard.is_empty()
            }),
            "{:?}",
            youtube.status()
        );
        assert!(matches!(&heard[0], StreamEvent::YouTubeChat { text, .. } if text == "!wave"), "{heard:?}");
        // It carries on from where it was, and when the chat ends it goes
        // back to looking for a broadcast.
        assert!(wait_for(|| asked.lock().unwrap().iter().any(|a| a.contains("pageToken=p2"))));
        let looks = |asked: &Arc<Mutex<Vec<String>>>| asked.lock().unwrap().iter().filter(|a| a.contains("liveBroadcasts")).count();
        let before = looks(&asked);
        assert!(wait_for(|| looks(&asked) > before));
        youtube.disconnect();
    }

    #[test]
    fn not_reaching_google_keeps_the_sign_in() {
        // (An address nothing listens at.)
        let taken = TcpListener::bind("127.0.0.1:0").unwrap();
        let nowhere = format!("http://{}", taken.local_addr().unwrap());
        drop(taken);
        let endpoints = Endpoints { oauth: nowhere.clone(), api: nowhere.clone(), push: nowhere };
        let youtube = YouTube::default();
        let settings = YouTubeSettings { refresh_token: "kept".into(), ..Default::default() };
        youtube.start(&settings, StreamEvents::default(), endpoints, quick());
        assert!(wait_for(|| youtube.status() == Status::Reconnecting), "{:?}", youtube.status());
        // It keeps trying with the sign-in it has: no code, no failure.
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!(youtube.status(), Status::Reconnecting);
        assert_eq!(youtube.0.signed_in.lock().unwrap().clone(), None);
        youtube.disconnect();
    }

    #[test]
    fn a_sign_in_that_ran_out_asks_for_a_new_code() {
        let (endpoints, _) = stand_in_youtube(true);
        let youtube = YouTube::default();
        let settings = YouTubeSettings {
            refresh_token: "old".into(),
            ..Default::default()
        };
        youtube.start(&settings, StreamEvents::default(), endpoints, quick());
        assert!(wait_for(|| matches!(youtube.status(), Status::Code { .. })), "{:?}", youtube.status());
        youtube.disconnect();
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((keep_sign_in, connect_at_start));
    }
}
