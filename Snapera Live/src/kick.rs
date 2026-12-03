//! Kick: hearing a channel's live chat.
//!
//! Kick's chat is the same public feed its own web page listens to (a
//! "Pusher" WebSocket): no sign-in, only the channel's name. Snapera asks
//! Kick once for the channel's chat room number
//! (`kick.com/api/v2/channels/<name>`), then subscribes to that room and
//! hears every message. Messages go to `triggers` as `StreamEvent`s.
//!
//! Neither the feed nor that address is something Kick documents or
//! promises: it's what the site itself uses, and it may change. Kick's
//! official way for apps (webhooks) needs a server on the internet to
//! receive them, which a program on someone's computer isn't. Follows,
//! subs and gifts aren't heard yet: only chat.
//!
//! Runs on a thread of its own, like `twitch` and `youtube`.

use std::io::ErrorKind;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tungstenite::stream::MaybeTlsStream;
use tungstenite::Message;

use crate::persist::AppSettings;
use crate::triggers::{Roles, StreamEvent, StreamEvents};

/// Kick's chat feed. Kick changed its key in October 2026 (the old one,
/// 32cbd69e…, is refused with "not in this cluster") and moved its own
/// page to another kind of feed; this is the key it still hands out for
/// this kind. If chat stops arriving with that refusal in the log, the key
/// has changed again.
const FEED: &str = "wss://ws-us2.pusher.com/app/34bf7a0ff419a2a775b9?protocol=7&client=js&version=8.4.0&flash=false";
const AGENT: &str = concat!("SnaperaLive/", env!("CARGO_PKG_VERSION"), " (+https://github.com/brockburling/Snapera-Live)");

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct KickSettings {
    /// The channel's name, as in its address (kick.com/<name>).
    pub channel: String,
    /// Its chat room's number, once known (asked of Kick, or typed in).
    pub chatroom: u64,
    /// The channel's own number (follows are told on its feed, not the
    /// chat room's), once known.
    pub channel_id: u64,
    pub connect_at_start: bool,
}

#[derive(Clone, Debug, PartialEq, Default)]
pub enum Status {
    #[default]
    Off,
    Starting,
    Connected {
        channel: String,
    },
    Reconnecting,
    Failed(String),
}

#[derive(Default)]
struct Shared {
    status: Mutex<Status>,
    /// Bumped by every connect and disconnect: a thread that isn't the
    /// newest stops.
    run: AtomicU64,
    /// A chat room number found for the settings to keep.
    found: Mutex<Option<(String, u64, u64)>>,
}

#[derive(Resource, Clone, Default)]
pub struct Kick(Arc<Shared>);


impl Kick {
    pub fn status(&self) -> Status {
        self.0.status.lock().map(|s| s.clone()).unwrap_or_default()
    }

    fn set(&self, mine: u64, status: Status) {
        if self.0.run.load(Ordering::Relaxed) == mine
            && let Ok(mut s) = self.0.status.lock()
        {
            *s = status;
        }
    }

    pub fn connect(&self, settings: &KickSettings, events: StreamEvents) {
        let channel = channel_name(&settings.channel);
        let mine = self.0.run.fetch_add(1, Ordering::Relaxed) + 1;
        if channel.is_empty() {
            self.set(mine, Status::Failed("Type your Kick channel's name first".into()));
            return;
        }
        self.set(mine, Status::Starting);
        let (kick, chatroom, channel_id) = (self.clone(), settings.chatroom, settings.channel_id);
        std::thread::Builder::new()
            .name("kick".into())
            .spawn(move || kick.run(mine, &channel, (chatroom, channel_id), &events))
            .ok();
    }

    pub fn disconnect(&self) {
        let mine = self.0.run.fetch_add(1, Ordering::Relaxed) + 1;
        self.set(mine, Status::Off);
    }

    fn stopped(&self, mine: u64) -> bool {
        self.0.run.load(Ordering::Relaxed) != mine
    }

    fn run(&self, mine: u64, channel: &str, known: (u64, u64), events: &StreamEvents) {
        let (chatroom, channel_id) = if known.0 != 0 && known.1 != 0 {
            known
        } else {
            match find_chatroom(channel) {
                Ok((room, id)) => {
                    // (A chat room number typed in by hand is kept.)
                    let room = if known.0 != 0 { known.0 } else { room };
                    if let Ok(mut found) = self.0.found.lock() {
                        *found = Some((channel.to_owned(), room, id));
                    }
                    (room, id)
                }
                // Chat alone, with a chat room number that's known.
                Err(why) if known.0 != 0 => {
                    warn!("Kick: {why}; follows won't be heard");
                    known
                }
                Err(why) => {
                    warn!("Kick: {why}");
                    self.set(mine, Status::Failed(why));
                    return;
                }
            }
        };
        let mut failures = 0u32;
        while !self.stopped(mine) {
            match self.listen(mine, channel, (chatroom, channel_id), events) {
                Ok(()) => return,
                Err(why) => {
                    failures += 1;
                    warn!("Kick: {why}; connecting again");
                    self.set(mine, Status::Reconnecting);
                    let until = Instant::now() + Duration::from_secs(u64::from(failures.min(6)) * 5);
                    while Instant::now() < until {
                        if self.stopped(mine) {
                            return;
                        }
                        std::thread::sleep(Duration::from_millis(200));
                    }
                }
            }
        }
    }

    /// Listens until stopped (`Ok`) or the connection is lost (`Err`).
    fn listen(&self, mine: u64, channel: &str, (chatroom, channel_id): (u64, u64), events: &StreamEvents) -> Result<(), String> {
        let (mut socket, _) = tungstenite::connect(FEED).map_err(|e| format!("couldn't connect ({e})"))?;
        // Short waits, so a stop is noticed.
        let wait = Some(Duration::from_millis(500));
        let set = match socket.get_mut() {
            MaybeTlsStream::Plain(s) => s.set_read_timeout(wait),
            MaybeTlsStream::Rustls(s) => s.get_mut().set_read_timeout(wait),
            _ => Ok(()),
        };
        set.map_err(|e| e.to_string())?;
        for feed in feeds(chatroom, channel_id) {
            socket.send(Message::text(subscribe(&feed))).map_err(|e| format!("couldn't subscribe ({e})"))?;
        }
        let mut last_heard = Instant::now();
        loop {
            if self.stopped(mine) {
                let _ = socket.close(None);
                return Ok(());
            }
            let text = match socket.read() {
                Ok(Message::Text(text)) => text.as_str().to_owned(),
                Ok(Message::Close(frame)) => return Err(format!("Kick closed the connection ({frame:?})")),
                Ok(_) => continue,
                Err(tungstenite::Error::Io(e)) if matches!(e.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                    // (The feed pings every two minutes or so: silence for
                    // much longer means it's gone.)
                    if last_heard.elapsed() > Duration::from_secs(300) {
                        return Err("nothing heard for five minutes".into());
                    }
                    continue;
                }
                Err(e) => return Err(format!("the connection broke ({e})")),
            };
            last_heard = Instant::now();
            match heard(&text) {
                Heard::Ping => {
                    socket.send(Message::text(r#"{"event":"pusher:pong","data":{}}"#)).map_err(|e| e.to_string())?;
                }
                Heard::Subscribed(false) => {}
                Heard::Subscribed(true) => {
                    info!("Kick: listening to {channel}'s chat");
                    self.set(mine, Status::Connected { channel: channel.to_owned() });
                }
                Heard::Refused(why) => {
                    // (Not one to try again every few seconds.)
                    self.set(mine, Status::Failed(format!("{why}. Kick may have changed its chat feed: look for a newer Snapera")));
                    return Ok(());
                }
                Heard::Chat(event) => events.push(event),
                Heard::Other => {}
            }
        }
    }
}

/// The channel's name out of what was typed: "kick.com/Name/" is "name".
pub fn channel_name(typed: &str) -> String {
    let typed = typed.trim().trim_end_matches('/');
    let name = typed.rsplit('/').next().unwrap_or(typed);
    name.trim_start_matches('@').to_lowercase()
}

/// The feeds listened to: the chat room's (chat, subs, gifted subs) and,
/// when the channel's number is known, the channel's (follows).
fn feeds(chatroom: u64, channel_id: u64) -> Vec<String> {
    let mut feeds = vec![format!("chatrooms.{chatroom}.v2")];
    if channel_id != 0 {
        feeds.push(format!("channel.{channel_id}"));
    }
    feeds
}

fn subscribe(feed: &str) -> String {
    serde_json::json!({ "event": "pusher:subscribe", "data": { "auth": "", "channel": feed } }).to_string()
}

/// What a message on the feed is.
#[derive(Debug, PartialEq)]
enum Heard {
    Ping,
    /// Listening to a feed (`true`: the chat room's).
    Subscribed(bool),
    Refused(String),
    Chat(StreamEvent),
    Other,
}

fn heard(text: &str) -> Heard {
    let Ok(message) = serde_json::from_str::<Value>(text) else { return Heard::Other };
    // (What an event carries is itself JSON, as text.)
    let data = || match &message["data"] {
        Value::String(inner) => serde_json::from_str::<Value>(inner).unwrap_or(Value::Null),
        other => other.clone(),
    };
    match message["event"].as_str().unwrap_or("") {
        "pusher:ping" => Heard::Ping,
        "pusher_internal:subscription_succeeded" => Heard::Subscribed(message["channel"].as_str().is_none_or(|c| c.starts_with("chatrooms."))),
        "pusher:error" | "pusher:subscription_error" => {
            let data = data();
            Heard::Refused(format!("Kick refused ({})", data["message"].as_str().unwrap_or("no reason given")))
        }
        "App\\Events\\ChatMessageEvent" => {
            let data = data();
            let (Some(user), Some(text)) = (data["sender"]["username"].as_str(), data["content"].as_str()) else { return Heard::Other };
            let has = |kind: &str| {
                data["sender"]["identity"]["badges"].as_array().into_iter().flatten().any(|b| b["type"].as_str() == Some(kind))
            };
            let roles = Roles {
                broadcaster: has("broadcaster"),
                moderator: has("moderator") || has("broadcaster"),
                subscriber: has("subscriber") || has("founder") || has("og") || has("vip"),
            };
            Heard::Chat(StreamEvent::KickChat { user: user.to_owned(), text: text.to_owned(), roles })
        }
        // (These three are as Kick's own page is seen to get them; Kick
        // doesn't write them down anywhere.)
        "App\\Events\\SubscriptionEvent" => {
            let data = data();
            Heard::Chat(StreamEvent::KickSub { user: data["username"].as_str().unwrap_or("Someone").to_owned() })
        }
        "App\\Events\\GiftedSubscriptionsEvent" => {
            let data = data();
            let count = data["gifted_usernames"].as_array().map_or(1, Vec::len).max(1) as u32;
            Heard::Chat(StreamEvent::KickGift { user: data["gifter_username"].as_str().unwrap_or("Someone").to_owned(), count })
        }
        "App\\Events\\FollowersUpdated" => {
            // (Told for unfollows too, and without a name.)
            if data()["followed"].as_bool() == Some(false) { Heard::Other } else { Heard::Chat(StreamEvent::KickFollow) }
        }
        _ => Heard::Other,
    }
}

/// The chat room number in Kick's answer about a channel.
fn chatroom_in(answer: &Value) -> Option<(u64, u64)> {
    let room = answer["chatroom"]["id"].as_u64().filter(|id| *id != 0)?;
    let channel = answer["chatroom"]["channel_id"].as_u64().or_else(|| answer["id"].as_u64()).unwrap_or(0);
    Some((room, channel))
}

/// Asks Kick for a channel's chat room number. Kick's front door turns
/// some programs away by how they connect, so if the first way is refused
/// the same question is asked with Windows' own `curl`.
fn find_chatroom(channel: &str) -> Result<(u64, u64), String> {
    let url = format!("https://kick.com/api/v2/channels/{channel}");
    let direct = ureq::AgentBuilder::new()
        .timeout(Duration::from_secs(15))
        .build()
        .get(&url)
        .set("Accept", "application/json")
        .set("User-Agent", AGENT)
        .call();
    match direct {
        Ok(answer) => {
            if let Some(id) = answer.into_string().ok().and_then(|text| serde_json::from_str::<Value>(&text).ok()).as_ref().and_then(chatroom_in) {
                return Ok(id);
            }
        }
        Err(ureq::Error::Status(404, _)) => return Err(format!("Kick has no channel called \"{channel}\"")),
        Err(_) => {}
    }
    let mut curl = std::process::Command::new("curl");
    curl.args(["-s", "-m", "15", "-H", "Accept: application/json", "-A", AGENT, &url]);
    #[cfg(windows)]
    {
        // (No console window flashing up.)
        use std::os::windows::process::CommandExt;
        curl.creation_flags(0x0800_0000);
    }
    let out = curl.output().map_err(|e| format!("Couldn't ask Kick about the channel ({e})"))?;
    serde_json::from_slice::<Value>(&out.stdout)
        .ok()
        .as_ref()
        .and_then(chatroom_in)
        .ok_or_else(|| format!("Couldn't find \"{channel}\" on Kick. Check the name, or type the chat room's number below"))
}

/// Keeps a chat room number that was found, so it isn't asked for again.
fn keep_chatroom(kick: Res<Kick>, mut settings: ResMut<AppSettings>) {
    let Some((channel, room, id)) = kick.0.found.lock().ok().and_then(|mut f| f.take()) else { return };
    if channel_name(&settings.kick.channel) == channel && (settings.kick.chatroom != room || settings.kick.channel_id != id) {
        settings.kick.chatroom = room;
        settings.kick.channel_id = id;
    }
}

fn connect_at_start(kick: Res<Kick>, settings: Res<AppSettings>, events: Res<StreamEvents>) {
    let k = &settings.kick;
    if settings.online.kick && k.connect_at_start && !channel_name(&k.channel).is_empty() {
        kick.connect(k, events.clone());
    }
}

pub struct KickPlugin;

impl Plugin for KickPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Kick>().add_systems(Startup, connect_at_start).add_systems(Update, keep_chatroom);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn reads_the_channel_name_however_its_typed() {
        assert_eq!(channel_name(" https://kick.com/SomeOne/ "), "someone");
        assert_eq!(channel_name("@Name"), "name");
        assert_eq!(channel_name("plain"), "plain");
        assert_eq!(channel_name(""), "");
    }

    #[test]
    fn hears_chat_and_the_feeds_own_messages() {
        assert_eq!(heard(r#"{"event":"pusher:ping","data":{}}"#), Heard::Ping);
        assert_eq!(heard(r#"{"event":"pusher_internal:subscription_succeeded","data":"{}","channel":"chatrooms.5.v2"}"#), Heard::Subscribed(true));
        assert_eq!(heard(r#"{"event":"pusher_internal:subscription_succeeded","data":"{}","channel":"channel.9"}"#), Heard::Subscribed(false));
        let sub = json!({ "event": "App\\Events\\SubscriptionEvent", "data": json!({ "chatroom_id": 5, "username": "ann", "months": 2 }).to_string() });
        assert_eq!(heard(&sub.to_string()), Heard::Chat(StreamEvent::KickSub { user: "ann".into() }));
        let gift = json!({ "event": "App\\Events\\GiftedSubscriptionsEvent", "data": json!({ "gifted_usernames": ["a", "b", "c"], "gifter_username": "bo" }).to_string() });
        assert_eq!(heard(&gift.to_string()), Heard::Chat(StreamEvent::KickGift { user: "bo".into(), count: 3 }));
        let follow = |followed: bool| json!({ "event": "App\\Events\\FollowersUpdated", "data": json!({ "followersCount": 7, "followed": followed }).to_string() }).to_string();
        assert_eq!(heard(&follow(true)), Heard::Chat(StreamEvent::KickFollow));
        assert_eq!(heard(&follow(false)), Heard::Other);
        assert_eq!(heard(r#"{"event":"pusher:connection_established","data":"{\"socket_id\":\"1.2\"}"}"#), Heard::Other);
        assert_eq!(heard("not json"), Heard::Other);
        // A chat message: its data is JSON inside a string.
        let inner = json!({
            "id": "x", "chatroom_id": 5, "content": "!wave hi", "type": "message",
            "sender": { "id": 1, "username": "Viewer", "identity": { "badges": [{ "type": "moderator", "text": "Moderator" }] } },
        });
        let outer = json!({ "event": "App\\Events\\ChatMessageEvent", "data": inner.to_string(), "channel": "chatrooms.5.v2" });
        let roles = Roles { broadcaster: false, moderator: true, subscriber: false };
        assert_eq!(heard(&outer.to_string()), Heard::Chat(StreamEvent::KickChat { user: "Viewer".into(), text: "!wave hi".into(), roles }));
        // A refusal says why.
        let refused = json!({ "event": "pusher:error", "data": { "message": "No such app" } });
        assert_eq!(heard(&refused.to_string()), Heard::Refused("Kick refused (No such app)".into()));
    }

    #[test]
    fn finds_the_chat_room_in_kicks_answer() {
        assert_eq!(chatroom_in(&json!({ "id": 670, "slug": "x", "chatroom": { "id": 668 } })), Some((668, 670)));
        assert_eq!(chatroom_in(&json!({ "id": 1, "chatroom": { "id": 668, "channel_id": 671 } })), Some((668, 671)));
        assert_eq!(chatroom_in(&json!({ "message": "Not found" })), None);
        assert!(subscribe(&feeds(668, 0)[0]).contains("chatrooms.668.v2"));
        assert_eq!(feeds(668, 9), ["chatrooms.668.v2", "channel.9"]);
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((keep_chatroom, connect_at_start));
    }
}
