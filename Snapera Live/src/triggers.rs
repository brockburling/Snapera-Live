//! Stream triggers: something happens on stream (a chat command, a channel
//! point reward, a follow, a sub, a raid, bits) and Snapera does something
//! (loads a scene, takes a scene's pose, shows or hides a prop), for a while
//! or for good.
//!
//! Events come from `twitch` and `youtube` (and from the Test buttons) through
//! `StreamEvents`. This module only knows events and what to do; it doesn't
//! know where they come from.

use std::collections::VecDeque;
use std::sync::{Arc, Mutex};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};

use crate::library;
use crate::persist::AppSettings;
use crate::settings::{AvatarPlacement, PoseSettings, PropSettings, Settings};

/// What a chatter is in the channel.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Roles {
    pub broadcaster: bool,
    pub moderator: bool,
    pub subscriber: bool,
}

/// Something that happened on stream.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent {
    Chat { user: String, text: String, roles: Roles },
    /// A channel point reward was redeemed (by its title).
    Redeem { user: String, reward: String },
    Follow { user: String },
    /// A new or renewed subscription (not each one of a batch of gifts).
    Subscribe { user: String },
    /// Someone gave this many subscriptions.
    GiftSubs { user: String, count: u32 },
    Raid { user: String, viewers: u32 },
    Bits { user: String, bits: u32 },
    /// A message in the YouTube live chat (`subscriber`: a channel member).
    YouTubeChat { user: String, text: String, roles: Roles },
    /// A Super Chat or Super Sticker: the amount in the sender's own money,
    /// and as YouTube shows it ("$5.00").
    SuperChat { user: String, amount: f32, shown: String },
    /// A new channel member (or a member's milestone message).
    Member { user: String },
    /// Someone gave this many memberships.
    GiftMembers { user: String, count: u32 },
    /// A message in a Kick channel's chat.
    KickChat { user: String, text: String, roles: Roles },
    /// Someone followed the Kick channel (Kick doesn't say who).
    KickFollow,
    KickSub { user: String },
    KickGift { user: String, count: u32 },
    /// A trigger's key was pressed (written as `shortcuts::key_name` does).
    Shortcut { key: String },
    /// Another program asked for the triggers of this name (see
    /// `shortcuts`).
    Remote { name: String },
    /// Another program asked for one thing directly, by its name, with no
    /// trigger (see `shortcuts`). `on`: show or hide, on or off; none:
    /// the other way from now (or, for a scene, a pose, an animation or an
    /// avatar, nothing).
    Direct { what: Direct, name: String, on: Option<bool> },
    /// This one trigger, by its id (its Test button).
    Run { id: u64 },
}

/// What another program can ask for directly (see `StreamEvent::Direct`).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Direct {
    Scene,
    Pose,
    Prop,
    Animation,
    Avatar,
    /// One of the avatar's own switches (hat off).
    Switch,
    /// One of the avatar's pieces.
    Piece,
}

impl Direct {
    /// As it's written in the address: `/scene/<name>`.
    pub fn word(self) -> &'static str {
        match self {
            Self::Scene => "scene",
            Self::Pose => "pose",
            Self::Prop => "prop",
            Self::Animation => "animation",
            Self::Avatar => "avatar",
            Self::Switch => "switch",
            Self::Piece => "piece",
        }
    }

    pub const ALL: [Self; 7] = [Self::Scene, Self::Pose, Self::Prop, Self::Animation, Self::Avatar, Self::Switch, Self::Piece];
}

/// What there is to pick from by name, for `resolve`.
pub struct Choices<'a> {
    /// The avatar in use's scenes.
    pub scenes: &'a [crate::ui::panel::LibraryEntry],
    /// (file, name)
    pub animations: &'a [(String, String)],
    pub avatars: &'a [crate::ui::panel::LibraryEntry],
    pub parts: &'a crate::parts::AvatarParts,
}

/// Whether `name` is what someone asking for `own` meant: the same,
/// whatever the case, or (for names in other scripts) its English or the
/// way it's shown in Snapera.
fn same_name(own: &str, name: &str) -> bool {
    let name = name.trim();
    own.trim().eq_ignore_ascii_case(name)
        || crate::translate::english(own).is_some_and(|e| e.eq_ignore_ascii_case(name))
        || crate::translate::shown(own).eq_ignore_ascii_case(name)
}

/// What a direct request does, as a trigger's "then".
pub fn resolve(what: Direct, name: &str, on: Option<bool>, settings: &Settings, choices: &Choices) -> Result<Then, String> {
    let name = name.trim();
    let file_of = |list: &[crate::ui::panel::LibraryEntry], kind: &str| {
        list.iter()
            .find(|e| same_name(&e.name, name) || same_name(library::scene_name(&e.file), name))
            .map(|e| e.file.clone())
            .ok_or_else(|| format!("no {kind} called {name}"))
    };
    match what {
        Direct::Scene => Ok(Then::Scene { file: file_of(choices.scenes, "scene of this avatar")? }),
        Direct::Pose => Ok(Then::Pose { file: file_of(choices.scenes, "scene of this avatar")? }),
        Direct::Animation => {
            let (file, _) = choices
                .animations
                .iter()
                .find(|(_, n)| same_name(n, name))
                .ok_or_else(|| format!("no animation called {name}"))?;
            Ok(Then::Animation { file: file.clone() })
        }
        Direct::Avatar => {
            let file = choices
                .avatars
                .iter()
                .find(|e| same_name(&e.name, name) || same_name(&crate::settings::avatar_key(&e.file), name))
                .map(|e| e.file.clone())
                .ok_or_else(|| format!("no avatar called {name}"))?;
            Ok(Then::Avatar { file, animation: String::new() })
        }
        Direct::Prop => {
            let prop = settings.props.iter().find(|p| same_name(&p.name, name)).ok_or_else(|| format!("no prop called {name} in this scene"))?;
            Ok(Then::Prop { name: prop.name.clone(), show: on.unwrap_or(!prop.visible) })
        }
        Direct::Switch => {
            let toggle = choices.parts.toggles.iter().find(|t| same_name(&t.name, name)).ok_or_else(|| format!("this avatar has no switch called {name}"))?;
            let now = settings.avatar.toggles.get(&toggle.name).copied().unwrap_or(toggle.starts_on);
            Ok(Then::Part { name: toggle.name.clone(), piece: false, on: on.unwrap_or(!now) })
        }
        Direct::Piece => {
            let (piece, shown) = choices.parts.parts.iter().find(|(n, _)| same_name(n, name)).ok_or_else(|| format!("this avatar has no piece called {name}"))?;
            let now = settings.avatar.parts.get(piece).copied().unwrap_or(*shown);
            Ok(Then::Part { name: piece.clone(), piece: true, on: on.unwrap_or(!now) })
        }
    }
}

/// Where a trigger's event comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Platform {
    Twitch,
    YouTube,
    Kick,
    /// Any of the stream platforms (a chat command wherever it's typed).
    All,
    /// This computer: a key, or another program (see `shortcuts`).
    Local,
}

impl StreamEvent {
    /// One line for the list of recent events.
    pub fn describe(&self) -> String {
        match self {
            Self::Chat { user, text, .. } => format!("{user}: {text}"),
            Self::Redeem { user, reward } => format!("{user} redeemed {reward}"),
            Self::Follow { user } => format!("{user} followed"),
            Self::Subscribe { user } => format!("{user} subscribed"),
            Self::GiftSubs { user, count } => format!("{user} gave {count} subs"),
            Self::Raid { user, viewers } => format!("{user} raided with {viewers}"),
            Self::Bits { user, bits } => format!("{user} cheered {bits} bits"),
            Self::YouTubeChat { user, text, .. } => format!("{user} (YouTube): {text}"),
            Self::SuperChat { user, shown, .. } => format!("{user} sent a Super Chat ({shown})"),
            Self::Member { user } => format!("{user} became a member"),
            Self::GiftMembers { user, count } => format!("{user} gave {count} memberships"),
            Self::KickChat { user, text, .. } => format!("{user} (Kick): {text}"),
            Self::KickFollow => "Someone followed on Kick".to_owned(),
            Self::KickSub { user } => format!("{user} subscribed on Kick"),
            Self::KickGift { user, count } => format!("{user} gave {count} Kick subs"),
            Self::Shortcut { key } => format!("{key} pressed"),
            Self::Remote { name } => format!("\"{name}\" asked for from outside"),
            Self::Direct { what, name, on } => {
                let how = match on {
                    Some(true) => " on",
                    Some(false) => " off",
                    None => "",
                };
                format!("{} \"{name}\"{how} asked for from outside", what.word())
            }
            Self::Run { .. } => "Test".to_owned(),
        }
    }
}

/// Who may use a chat command.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Who {
    #[default]
    Everyone,
    Subscribers,
    Moderators,
    /// Only the streamer.
    Broadcaster,
}

impl Who {
    fn allows(self, roles: Roles) -> bool {
        match self {
            Self::Everyone => true,
            Self::Subscribers => roles.subscriber || roles.moderator || roles.broadcaster,
            Self::Moderators => roles.moderator || roles.broadcaster,
            Self::Broadcaster => roles.broadcaster,
        }
    }
}

/// What sets a trigger off.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum When {
    /// A chat message that is this command, or starts with it ("!wave").
    ChatCommand { command: String, who: Who },
    /// A channel point reward with this title.
    Redeem { reward: String },
    Follow,
    Subscribe,
    GiftSubs { at_least: u32 },
    Raid { at_least: u32 },
    Bits { at_least: u32 },
    /// A YouTube chat message that is this command, or starts with it.
    /// (`Who::Subscribers` are the channel's members.)
    YouTubeCommand { command: String, who: Who },
    /// A Super Chat or Super Sticker of at least this much, in whatever
    /// money it was sent in.
    SuperChat { at_least: f32 },
    Member,
    GiftMembers { at_least: u32 },
    /// A Kick chat message that is this command, or starts with it.
    KickCommand { command: String, who: Who },
    KickFollow,
    KickSub,
    KickGift { at_least: u32 },
    /// The command in any platform's chat (Twitch, YouTube, Kick).
    AnyCommand { command: String, who: Who },
    /// A new Twitch or Kick sub, or YouTube member.
    AnySub,
    /// Gifted Twitch or Kick subs or YouTube memberships, at least this
    /// many.
    AnyGift { at_least: u32 },
    /// A key pressed on this computer ("Ctrl+Shift+1"), whichever program
    /// has the keyboard. Without a key: only from outside, by its name.
    Shortcut { key: String },
}

impl Default for When {
    fn default() -> Self {
        Self::ChatCommand {
            command: "!wave".into(),
            who: Who::Everyone,
        }
    }
}

impl When {
    /// Where its event comes from.
    pub fn platform(&self) -> Platform {
        match self {
            Self::YouTubeCommand { .. } | Self::SuperChat { .. } | Self::Member | Self::GiftMembers { .. } => {
                Platform::YouTube
            }
            Self::Shortcut { .. } => Platform::Local,
            Self::KickCommand { .. } | Self::KickFollow | Self::KickSub | Self::KickGift { .. } => Platform::Kick,
            Self::AnyCommand { .. } | Self::AnySub | Self::AnyGift { .. } => Platform::All,
            _ => Platform::Twitch,
        }
    }

    /// What a new trigger starts as.
    pub fn new_for(platform: Platform) -> Self {
        match platform {
            Platform::Twitch => Self::default(),
            Platform::YouTube => Self::YouTubeCommand {
                command: "!wave".into(),
                who: Who::Everyone,
            },
            Platform::Local => Self::Shortcut { key: String::new() },
            Platform::Kick => Self::KickCommand { command: "!wave".into(), who: Who::Everyone },
            Platform::All => Self::AnyCommand { command: "!wave".into(), who: Who::Everyone },
        }
    }

    pub fn matches(&self, event: &StreamEvent) -> bool {
        match (self, event) {
            (Self::YouTubeCommand { command, who }, StreamEvent::YouTubeChat { text, roles, .. }) => {
                who.allows(*roles) && is_command(text, command)
            }
            (Self::SuperChat { at_least }, StreamEvent::SuperChat { amount, .. }) => amount >= at_least,
            (Self::Member, StreamEvent::Member { .. }) => true,
            (Self::GiftMembers { at_least }, StreamEvent::GiftMembers { count, .. }) => count >= at_least,
            (Self::ChatCommand { command, who }, StreamEvent::Chat { text, roles, .. }) => {
                who.allows(*roles) && is_command(text, command)
            }
            (Self::Redeem { reward }, StreamEvent::Redeem { reward: got, .. }) => {
                let want = reward.trim();
                !want.is_empty() && want.eq_ignore_ascii_case(got.trim())
            }
            (Self::Follow, StreamEvent::Follow { .. }) | (Self::Subscribe, StreamEvent::Subscribe { .. }) => true,
            (Self::GiftSubs { at_least }, StreamEvent::GiftSubs { count, .. }) => count >= at_least,
            (Self::Raid { at_least }, StreamEvent::Raid { viewers, .. }) => viewers >= at_least,
            (Self::Bits { at_least }, StreamEvent::Bits { bits, .. }) => bits >= at_least,
            (Self::KickCommand { command, who }, StreamEvent::KickChat { text, roles, .. }) => who.allows(*roles) && is_command(text, command),
            (
                Self::AnyCommand { command, who },
                StreamEvent::Chat { text, roles, .. } | StreamEvent::YouTubeChat { text, roles, .. } | StreamEvent::KickChat { text, roles, .. },
            ) => who.allows(*roles) && is_command(text, command),
            (Self::AnySub, StreamEvent::Subscribe { .. } | StreamEvent::Member { .. } | StreamEvent::KickSub { .. }) => true,
            (Self::AnyGift { at_least }, StreamEvent::GiftSubs { count, .. } | StreamEvent::GiftMembers { count, .. } | StreamEvent::KickGift { count, .. }) => {
                count >= at_least
            }
            (Self::KickFollow, StreamEvent::KickFollow) | (Self::KickSub, StreamEvent::KickSub { .. }) => true,
            (Self::KickGift { at_least }, StreamEvent::KickGift { count, .. }) => count >= at_least,
            (Self::Shortcut { key }, StreamEvent::Shortcut { key: pressed }) => {
                crate::shortcuts::key_name(key).is_some_and(|k| k == *pressed)
            }
            _ => false,
        }
    }

    /// An event that would set this off, for the Test button.
    pub fn example(&self) -> StreamEvent {
        let user = "Test".to_owned();
        match self {
            Self::ChatCommand { command, .. } => StreamEvent::Chat {
                user,
                text: command.clone(),
                roles: Roles {
                    broadcaster: true,
                    moderator: true,
                    subscriber: true,
                },
            },
            Self::Redeem { reward } => StreamEvent::Redeem {
                user,
                reward: reward.clone(),
            },
            Self::Follow => StreamEvent::Follow { user },
            Self::Subscribe => StreamEvent::Subscribe { user },
            Self::GiftSubs { at_least } => StreamEvent::GiftSubs { user, count: *at_least },
            Self::Raid { at_least } => StreamEvent::Raid {
                user,
                viewers: *at_least,
            },
            Self::Bits { at_least } => StreamEvent::Bits { user, bits: *at_least },
            Self::YouTubeCommand { command, .. } => StreamEvent::YouTubeChat {
                user,
                text: command.clone(),
                roles: Roles {
                    broadcaster: true,
                    moderator: true,
                    subscriber: true,
                },
            },
            Self::SuperChat { at_least } => StreamEvent::SuperChat {
                user,
                amount: *at_least,
                shown: format!("{at_least:.2}"),
            },
            Self::Member => StreamEvent::Member { user },
            Self::GiftMembers { at_least } => StreamEvent::GiftMembers { user, count: *at_least },
            Self::KickCommand { command, .. } => {
                StreamEvent::KickChat { user, text: command.clone(), roles: Roles { broadcaster: true, moderator: true, subscriber: true } }
            }
            Self::AnyCommand { command, .. } => {
                StreamEvent::Chat { user, text: command.clone(), roles: Roles { broadcaster: true, moderator: true, subscriber: true } }
            }
            Self::KickFollow => StreamEvent::KickFollow,
            Self::KickSub => StreamEvent::KickSub { user },
            Self::KickGift { at_least } => StreamEvent::KickGift { user, count: *at_least },
            Self::AnySub => StreamEvent::Subscribe { user },
            Self::AnyGift { at_least } => StreamEvent::GiftSubs { user, count: *at_least },
            Self::Shortcut { key } => StreamEvent::Shortcut { key: crate::shortcuts::key_name(key).unwrap_or_default() },
        }
    }
}

/// Whether a chat message is the command: the same word (capitals don't
/// matter), alone or followed by more.
fn is_command(text: &str, command: &str) -> bool {
    let command = command.trim();
    if command.is_empty() {
        return false;
    }
    let text = text.trim();
    let Some(start) = text.get(..command.len()) else {
        return false;
    };
    start.eq_ignore_ascii_case(command) && text[command.len()..].chars().next().is_none_or(char::is_whitespace)
}

/// What a trigger does.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
pub enum Then {
    /// Load a saved scene (its file, inside `assets`).
    Scene { file: String },
    /// Take only the pose of a saved scene.
    Pose { file: String },
    /// Show or hide a prop of the scene, by its name.
    Prop { name: String, show: bool },
    /// Play an animation of the library on the avatar, once (see
    /// `animation`).
    Animation { file: String },
    /// Switch to another avatar of the library and, if one is named, play
    /// an animation on it once it's there. With a time, the avatar from
    /// before comes back after it.
    Avatar {
        file: String,
        #[serde(default)]
        animation: String,
    },
    /// Turn one of the avatar's own switches on or off, or show or hide
    /// one of its pieces (see `parts`), by its name. `piece`: a piece,
    /// not a switch.
    Part {
        name: String,
        #[serde(default)]
        piece: bool,
        on: bool,
    },
}

impl Default for Then {
    fn default() -> Self {
        Self::Prop {
            name: String::new(),
            show: true,
        }
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq)]
#[serde(default)]
pub struct Trigger {
    pub id: u64,
    pub name: String,
    pub enabled: bool,
    pub when: When,
    pub then: Then,
    /// How long it lasts before things go back, in seconds. 0 = it stays.
    pub seconds: f32,
    /// The least time between two goes, in seconds.
    pub cooldown: f32,
}

impl Default for Trigger {
    fn default() -> Self {
        Self {
            id: 0,
            name: "New trigger".into(),
            enabled: true,
            when: When::default(),
            then: Then::default(),
            seconds: 10.0,
            cooldown: 0.0,
        }
    }
}

/// Events waiting to be looked at. Filled from the Twitch thread and by the
/// Test buttons.
#[derive(Resource, Clone, Default)]
pub struct StreamEvents(Arc<Mutex<VecDeque<StreamEvent>>>);

impl StreamEvents {
    pub fn push(&self, event: StreamEvent) {
        let mut queue = self.0.lock().unwrap_or_else(|p| p.into_inner());
        // (A flood of chat mustn't pile up without end.)
        if queue.len() < 500 {
            queue.push_back(event);
        }
    }

    #[cfg(test)]
    pub fn take_for_test(&self) -> Vec<StreamEvent> {
        self.take()
    }

    fn take(&self) -> Vec<StreamEvent> {
        self.0.lock().unwrap_or_else(|p| p.into_inner()).drain(..).collect()
    }
}

/// The last few events and what they set off, newest first, for the
/// interface.
#[derive(Resource, Default)]
pub struct TriggerLog(pub VecDeque<String>);

impl TriggerLog {
    const KEPT: usize = 30;

    fn add(&mut self, line: String) {
        self.0.push_front(line);
        self.0.truncate(Self::KEPT);
    }
}

/// How things were before a scene trigger changed them.
#[derive(Clone, Debug, PartialEq)]
struct SceneBefore {
    props: Vec<PropSettings>,
    hidden_limbs: Vec<String>,
    placement: AvatarPlacement,
    pose: PoseSettings,
    look: crate::settings::SceneLook,
    name: String,
}

/// What triggers have changed for a while, and when it goes back.
#[derive(Resource, Default)]
struct Effects {
    /// The avatar these were done to (its file).
    on: String,
    scene: Option<(SceneBefore, f64)>,
    pose: Option<(PoseSettings, f64)>,
    /// Prop name, whether it showed before, when it goes back.
    props: Vec<(String, bool, f64)>,
    /// When the animation a trigger started is stopped.
    animation: Option<f64>,
    /// The avatar from before a trigger switched it, and when it's back.
    avatar: Option<(String, f64)>,
    /// The avatar's switches and pieces triggers have turned: the name,
    /// whether it's a piece, how the user had it before (none: as it
    /// came), when it goes back.
    parts: Vec<(String, bool, Option<bool>, f64)>,
    /// An animation to play once the avatar switched to is there: its
    /// file, whether on and on, since when it waits, and whether the
    /// avatar from before has been seen gone.
    clip_wait: Option<(String, bool, f64, bool)>,
    /// When each trigger (by id) last went.
    last: Vec<(u64, f64)>,
}

impl Effects {
    /// Whether anything has run its time.
    fn due(&self, now: f64) -> bool {
        let times = [self.scene.as_ref().map(|s| s.1), self.pose.as_ref().map(|p| p.1), self.animation, self.avatar.as_ref().map(|a| a.1)];
        times.into_iter().flatten().chain(self.props.iter().map(|p| p.2)).chain(self.parts.iter().map(|p| p.3)).any(|t| t <= now)
    }

    fn any(&self) -> bool {
        self.scene.is_some() || self.pose.is_some() || !self.props.is_empty() || self.animation.is_some() || self.avatar.is_some() || !self.parts.is_empty()
    }
}

fn scene_before(settings: &Settings) -> SceneBefore {
    SceneBefore {
        props: settings.props.clone(),
        hidden_limbs: settings.scene.hidden_limbs.clone(),
        placement: settings.avatar.placement(),
        pose: settings.pose.clone(),
        look: crate::settings::SceneLook::of_settings(settings),
        name: settings.scene.name.clone(),
    }
}

fn restore_scene(settings: &mut Settings, before: SceneBefore) {
    settings.props = before.props;
    settings.scene.hidden_limbs = before.hidden_limbs;
    settings.avatar.place(before.placement);
    settings.pose = before.pose;
    before.look.apply_to(settings);
    settings.scene.name = before.name;
}

/// Does what a trigger says. `until` is when it goes back (none: it stays).
/// Returns what was done, in words, or why nothing was.
fn apply(then: &Then, settings: &mut Settings, effects: &mut Effects, until: Option<f64>) -> Result<String, String> {
    match then {
        Then::Scene { file } | Then::Pose { file } if file.is_empty() => Err("no scene is picked for it".into()),
        Then::Prop { name, .. } if name.trim().is_empty() => Err("no prop is picked for it".into()),
        Then::Animation { file } if file.is_empty() => Err("no animation is picked for it".into()),
        Then::Avatar { file, .. } if file.is_empty() => Err("no avatar is picked for it".into()),
        Then::Part { name, .. } if name.is_empty() => Err("no switch or piece is picked for it".into()),
        Then::Part { name, piece, on } => {
            let has = crate::parts::current();
            let known = has.file == settings.avatar.file && if *piece { has.parts.iter().any(|(n, _)| n == name) } else { has.toggles.iter().any(|t| t.name == *name) };
            if !known {
                return Err(format!("this avatar has no {} called {name}", if *piece { "piece" } else { "switch" }));
            }
            let map = if *piece { &mut settings.avatar.parts } else { &mut settings.avatar.toggles };
            // (Going back means back to before the first of these.)
            let held = effects.parts.iter().position(|(n, p, ..)| n == name && p == piece);
            let before = held.map_or_else(|| map.get(name).copied(), |i| effects.parts.remove(i).2);
            map.insert(name.clone(), *on);
            if let Some(t) = until {
                effects.parts.push((name.clone(), *piece, before, t));
            }
            let shown = crate::translate::shown(name);
            Ok(match (*piece, *on) {
                (true, true) => format!("showed {shown}"),
                (true, false) => format!("hid {shown}"),
                (false, true) => format!("turned on {shown}"),
                (false, false) => format!("turned off {shown}"),
            })
        }
        Then::Avatar { file, animation } => {
            if !snapera_shared::paths::library_dir().join(file).is_file() {
                return Err(format!("{} isn't in the library any more", file.rsplit('/').next().unwrap_or(file)));
            }
            // What other triggers hold belongs to the avatar being left:
            // it goes back first.
            let now = until.unwrap_or(0.0);
            let kept = (effects.avatar.take(), std::mem::take(&mut effects.last));
            end_due(settings, effects, now, true);
            effects.last = kept.1;
            // Going back means to before the first of these.
            let before = kept.0.map_or_else(|| settings.avatar.file.clone(), |(b, _)| b);
            let switched = settings.avatar.file != *file;
            // (For a while: a visit. The triggers stay this avatar's.)
            settings.visiting = switched && until.is_some() && before != *file;
            settings.avatar.file.clone_from(file);
            effects.on.clone_from(file);
            effects.avatar = until.filter(|_| before != *file).map(|t| (before, t));
            if !animation.is_empty() {
                if switched {
                    effects.clip_wait = Some((animation.clone(), until.is_some(), -1.0, false));
                } else {
                    crate::animation::play(animation, until.is_some());
                }
                effects.animation = until;
            }
            Ok(format!("switched to {}", crate::settings::avatar_key(file)))
        }
        Then::Animation { file } => {
            // For a while: it plays on and on until then (a short one
            // again and again, a long one cut off). For good: once through.
            crate::animation::play(file, until.is_some());
            effects.animation = until;
            Ok(format!("played {}", file.rsplit('/').next().unwrap_or(file)))
        }
        Then::Scene { file } => {
            let scene = library::load_scene(file)?;
            let name = library::scene_name(file);
            // Going back means back to before the first of these, not to
            // another trigger's scene.
            let before = effects.scene.take().map_or_else(|| scene_before(settings), |(b, _)| b);
            // (A whole scene replaces what smaller triggers were holding.)
            effects.pose = None;
            effects.props.clear();
            crate::ui::apply_scene(settings, scene, name);
            effects.scene = until.map(|t| (before, t));
            Ok(format!("scene {name}"))
        }
        Then::Pose { file } => {
            let scene = library::load_scene(file)?;
            let pose = scene.pose.ok_or("that scene has no pose saved")?;
            let before = effects.pose.take().map_or_else(|| settings.pose.clone(), |(b, _)| b);
            settings.pose = pose;
            effects.pose = until.map(|t| (before, t));
            Ok(format!("pose of {}", library::scene_name(file)))
        }
        Then::Prop { name, show } => {
            let prop = settings
                .props
                .iter_mut()
                .find(|p| p.name.eq_ignore_ascii_case(name.trim()))
                .ok_or_else(|| format!("no prop called {name} in this scene"))?;
            let held = effects.props.iter().position(|(n, ..)| n.eq_ignore_ascii_case(&prop.name));
            let before = held.map_or(prop.visible, |i| effects.props.remove(i).1);
            prop.visible = *show;
            if let Some(t) = until {
                effects.props.push((prop.name.clone(), before, t));
            }
            Ok(format!("{} {}", if *show { "showed" } else { "hid" }, prop.name))
        }
    }
}

/// Puts back what has run its time (everything, with `all`).
fn end_due(settings: &mut Settings, effects: &mut Effects, now: f64, all: bool) -> bool {
    // (Leaving an avatar a trigger visited: what others did to it ends too.)
    let all = all || effects.avatar.as_ref().is_some_and(|(_, t)| *t <= now);
    let mut changed = false;
    if effects.scene.as_ref().is_some_and(|(_, t)| all || *t <= now)
        && let Some((before, _)) = effects.scene.take()
    {
        restore_scene(settings, before);
        changed = true;
    }
    if effects.pose.as_ref().is_some_and(|(_, t)| all || *t <= now)
        && let Some((before, _)) = effects.pose.take()
    {
        settings.pose = before;
        changed = true;
    }
    let mut i = 0;
    while i < effects.parts.len() {
        if all || effects.parts[i].3 <= now {
            let (name, piece, before, _) = effects.parts.remove(i);
            let map = if piece { &mut settings.avatar.parts } else { &mut settings.avatar.toggles };
            match before {
                Some(was) => map.insert(name, was),
                None => map.remove(&name),
            };
            changed = true;
        } else {
            i += 1;
        }
    }
    if effects.animation.is_some_and(|t| all || t <= now) {
        effects.animation = None;
        effects.clip_wait = None;
        crate::animation::stop();
    }
    if effects.avatar.as_ref().is_some_and(|(_, t)| all || *t <= now)
        && let Some((before, _)) = effects.avatar.take()
        && settings.avatar.file != before
    {
        effects.on.clone_from(&before);
        settings.avatar.file = before;
        changed = true;
    }
    let (due, kept): (Vec<_>, Vec<_>) = std::mem::take(&mut effects.props)
        .into_iter()
        .partition(|(.., t)| all || *t <= now);
    effects.props = kept;
    for (name, before, _) in due {
        if let Some(prop) = settings.props.iter_mut().find(|p| p.name == name) {
            prop.visible = before;
            changed = true;
        }
    }
    changed
}

/// Another avatar was chosen by hand: what triggers hold for a while belongs
/// to the one being left, and goes back before its scene is put away. (Left
/// to run its time, it would put that scene on the new avatar.)
fn let_go_of_avatar(settings: &mut Settings, effects: &mut Effects) {
    if effects.on == settings.avatar.file {
        return;
    }
    if !effects.on.is_empty() && effects.any() {
        // (One a trigger is visiting from isn't gone back to.)
        effects.avatar = None;
        end_due(settings, effects, 0.0, true);
    }
    effects.on.clone_from(&settings.avatar.file);
}

fn watch_avatar(mut settings: ResMut<AppSettings>, mut effects: ResMut<Effects>) {
    // (Settings only marked as changed when there's something to change.)
    if effects.on != settings.avatar.file {
        let_go_of_avatar(&mut settings, &mut effects);
    }
}

/// Looks at what happened on stream and sets off the triggers it matches.
fn run_triggers(
    events: Res<StreamEvents>,
    time: Res<Time<Real>>,
    library: Res<library::Library>,
    mut settings: ResMut<AppSettings>,
    mut effects: ResMut<Effects>,
    mut log: ResMut<TriggerLog>,
) {
    let now = time.elapsed_secs_f64();
    for event in events.take() {
        // Asked for directly: done at once, for good, as if from the panel.
        if let StreamEvent::Direct { what, name, on } = &event {
            let animations = crate::animation::list();
            let parts = crate::parts::current();
            let parts = if parts.file == settings.avatar.file { (*parts).clone() } else { crate::parts::AvatarParts::default() };
            let choices = Choices {
                scenes: library.scenes_of(&settings.avatar.file),
                animations: &animations,
                avatars: &library.avatars,
                parts: &parts,
            };
            let done = resolve(*what, name, *on, &settings, &choices).and_then(|then| apply(&then, &mut settings, &mut effects, None));
            log.add(match done {
                Ok(what) => format!("{}: {what}", event.describe()),
                Err(why) => format!("{} couldn't be done: {why}", event.describe()),
            });
            continue;
        }
        let triggers: Vec<Trigger> = settings
            .triggers
            .iter()
            .filter(|t| {
                t.enabled
                    && match &event {
                        // (By name or by id, whatever its "when" is.)
                        StreamEvent::Remote { name } => t.name.trim().eq_ignore_ascii_case(name.trim()),
                        StreamEvent::Run { id } => t.id == *id,
                        _ => t.when.matches(&event),
                    }
            })
            .cloned()
            .collect();
        // Chat that sets nothing off isn't listed: it would bury the rest.
        if triggers.is_empty() {
            if let StreamEvent::Remote { name } = &event {
                log.add(format!("\"{name}\" asked for from outside: no trigger has that name"));
            } else if !matches!(event, StreamEvent::Chat { .. } | StreamEvent::YouTubeChat { .. } | StreamEvent::KickChat { .. } | StreamEvent::Run { .. }) {
                log.add(event.describe());
            }
            continue;
        }
        for trigger in triggers {
            let waited = effects
                .last
                .iter()
                .find(|(id, _)| *id == trigger.id)
                .is_none_or(|(_, at)| now - at >= f64::from(trigger.cooldown.max(0.0)));
            if !waited {
                log.add(format!("{} → {} is resting", event.describe(), trigger.name));
                continue;
            }
            let until = (trigger.seconds > 0.0).then(|| now + f64::from(trigger.seconds));
            let done = apply(&trigger.then, &mut settings, &mut effects, until);
            effects.last.retain(|(id, _)| *id != trigger.id);
            effects.last.push((trigger.id, now));
            log.add(match done {
                Ok(what) => format!("{} → {}: {what}", event.describe(), trigger.name),
                Err(why) => format!("{} → {} couldn't run: {why}", event.describe(), trigger.name),
            });
        }
    }
}

/// Puts things back when a trigger's time is up, and all of them when
/// Snapera closes, so what a trigger held for a moment isn't saved as the
/// scene.
fn end_effects(
    time: Res<Time<Real>>,
    mut settings: ResMut<AppSettings>,
    mut effects: ResMut<Effects>,
    mut exits: MessageReader<AppExit>,
) {
    if !effects.any() {
        return;
    }
    let closing = exits.read().next().is_some();
    if !closing && !effects.due(time.elapsed_secs_f64()) {
        return;
    }
    let mut copy = (**settings).clone();
    if end_due(&mut copy, &mut effects, time.elapsed_secs_f64(), closing) {
        **settings = copy;
    }
}

/// Plays the animation of a trigger that switched avatars, once the new
/// avatar's bones are there (the one from before is gone first).
fn play_on_new_avatar(time: Res<Time<Real>>, mut effects: ResMut<Effects>, bones: Query<(), With<crate::rig::HumanBone>>) {
    let Some((file, looped, since, gone)) = effects.clip_wait.as_mut() else { return };
    let now = time.elapsed_secs_f64();
    if *since < 0.0 {
        *since = now;
    }
    if bones.is_empty() {
        *gone = true;
        return;
    }
    // (Or after a while anyway, should the switch never have shown.)
    if *gone || now - *since > 20.0 {
        crate::animation::play(file, *looped);
        effects.clip_wait = None;
    }
}

pub struct TriggersPlugin;

impl Plugin for TriggersPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<StreamEvents>()
            .init_resource::<TriggerLog>()
            .init_resource::<Effects>()
            .add_systems(Update, (watch_avatar, run_triggers, end_effects, play_on_new_avatar).chain());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chat(text: &str, roles: Roles) -> StreamEvent {
        StreamEvent::Chat {
            user: "viewer".into(),
            text: text.into(),
            roles,
        }
    }

    #[test]
    fn choosing_an_avatar_by_hand_leaves_a_triggers_scene_behind() {
        let mut settings = Settings::default();
        settings.avatar.file = "avatars/a.vrm".into();
        settings.props = vec![PropSettings { name: "Mug".into(), visible: false, ..Default::default() }];
        settings.pose.lean = 3.0;
        let mut effects = Effects::default();
        let_go_of_avatar(&mut settings, &mut effects);
        // A trigger shows the mug and holds a pose for a while.
        let show = Then::Prop { name: "Mug".into(), show: true };
        apply(&show, &mut settings, &mut effects, Some(10.0)).unwrap();
        effects.pose = Some((settings.pose.clone(), 10.0));
        settings.pose.lean = 40.0;
        // Meanwhile nothing is due, so nothing needs copying.
        assert!(effects.any() && !effects.due(5.0) && effects.due(10.0));
        // Another avatar is chosen: this one's scene goes back first.
        settings.avatar.file = "avatars/b.vrm".into();
        let_go_of_avatar(&mut settings, &mut effects);
        assert!(!settings.props[0].visible && settings.pose.lean == 3.0 && !effects.any());
        assert_eq!(settings.avatar.file, "avatars/b.vrm");
        // On a visit (a trigger's), choosing one ends the visit there.
        effects.avatar = Some(("avatars/a.vrm".into(), 10.0));
        settings.avatar.file = "avatars/c.vrm".into();
        let_go_of_avatar(&mut settings, &mut effects);
        end_due(&mut settings, &mut effects, 99.0, false);
        assert_eq!(settings.avatar.file, "avatars/c.vrm");
        // A visit that runs its time comes back, and isn't taken for a
        // choice made by hand.
        effects.avatar = Some(("avatars/a.vrm".into(), 10.0));
        effects.pose = Some((settings.pose.clone(), 30.0));
        settings.pose.lean = 40.0;
        assert!(end_due(&mut settings, &mut effects, 10.0, false));
        assert!(settings.pose.lean == 3.0 && effects.pose.is_none());
        effects.pose = Some((PoseSettings::default(), 20.0));
        let_go_of_avatar(&mut settings, &mut effects);
        assert!(settings.avatar.file == "avatars/a.vrm" && effects.pose.is_some());
    }

    #[test]
    fn one_trigger_for_every_platform() {
        let roles = Roles::default();
        let any = When::AnyCommand { command: "!wave".into(), who: Who::Everyone };
        for event in [
            StreamEvent::Chat { user: "a".into(), text: "!wave".into(), roles },
            StreamEvent::YouTubeChat { user: "a".into(), text: "!WAVE now".into(), roles },
            StreamEvent::KickChat { user: "a".into(), text: "!wave".into(), roles },
        ] {
            assert!(any.matches(&event), "{event:?}");
        }
        assert!(!any.matches(&StreamEvent::KickChat { user: "a".into(), text: "hello".into(), roles }));
        // Only Kick's.
        let kick = When::KickCommand { command: "!wave".into(), who: Who::Everyone };
        assert!(kick.matches(&StreamEvent::KickChat { user: "a".into(), text: "!wave".into(), roles }));
        assert!(!kick.matches(&StreamEvent::Chat { user: "a".into(), text: "!wave".into(), roles }));
        // Subs and members, and gifts of either.
        assert!(When::AnySub.matches(&StreamEvent::Subscribe { user: "a".into() }) && When::AnySub.matches(&StreamEvent::Member { user: "a".into() }));
        assert!(When::AnySub.matches(&StreamEvent::KickSub { user: "a".into() }) && When::KickFollow.matches(&StreamEvent::KickFollow));
        assert!(When::AnyGift { at_least: 2 }.matches(&StreamEvent::KickGift { user: "a".into(), count: 2 }));
        assert!(!When::KickGift { at_least: 3 }.matches(&StreamEvent::KickGift { user: "a".into(), count: 2 }));
        let gift = When::AnyGift { at_least: 5 };
        assert!(gift.matches(&StreamEvent::GiftMembers { user: "a".into(), count: 5 }) && !gift.matches(&StreamEvent::GiftSubs { user: "a".into(), count: 4 }));
        assert_eq!((any.platform(), kick.platform(), When::new_for(Platform::All)), (Platform::All, Platform::Kick, any.clone()));
        // Each one's example sets it off (the Test button).
        for when in [any, kick, When::AnySub, gift] {
            assert!(when.matches(&when.example()), "{when:?}");
        }
    }

    #[test]
    fn chat_commands_match_the_word_not_what_contains_it() {
        let when = When::ChatCommand {
            command: "!wave".into(),
            who: Who::Everyone,
        };
        let anyone = Roles::default();
        assert!(when.matches(&chat("!wave", anyone)));
        assert!(when.matches(&chat("  !WAVE at me  ", anyone)));
        assert!(!when.matches(&chat("!waves", anyone)));
        assert!(!when.matches(&chat("do !wave", anyone)));
        assert!(!when.matches(&chat("!wa", anyone)));
        // Letters that take more than one byte don't trip it up.
        assert!(!when.matches(&chat("¡¡¡", anyone)));
        // An empty command matches nothing, not everything.
        let empty = When::ChatCommand {
            command: "  ".into(),
            who: Who::Everyone,
        };
        assert!(!empty.matches(&chat("hello", anyone)));
    }

    #[test]
    fn chat_commands_can_be_kept_to_some_people() {
        let sub = Roles {
            subscriber: true,
            ..Default::default()
        };
        let moderator = Roles {
            moderator: true,
            ..Default::default()
        };
        let streamer = Roles {
            broadcaster: true,
            ..Default::default()
        };
        let allowed = |who: Who, roles: Roles| {
            When::ChatCommand {
                command: "!x".into(),
                who,
            }
            .matches(&chat("!x", roles))
        };
        assert!(allowed(Who::Subscribers, sub) && !allowed(Who::Subscribers, Roles::default()));
        assert!(allowed(Who::Subscribers, moderator) && allowed(Who::Subscribers, streamer));
        assert!(allowed(Who::Moderators, moderator) && !allowed(Who::Moderators, sub));
        assert!(allowed(Who::Broadcaster, streamer) && !allowed(Who::Broadcaster, moderator));
    }

    #[test]
    fn amounts_have_a_least() {
        let bits = |n| StreamEvent::Bits {
            user: "v".into(),
            bits: n,
        };
        assert!(When::Bits { at_least: 100 }.matches(&bits(100)));
        assert!(!When::Bits { at_least: 100 }.matches(&bits(99)));
        let raid = StreamEvent::Raid {
            user: "v".into(),
            viewers: 12,
        };
        assert!(When::Raid { at_least: 10 }.matches(&raid) && !When::Raid { at_least: 20 }.matches(&raid));
        let redeem = StreamEvent::Redeem {
            user: "v".into(),
            reward: "Hydrate!".into(),
        };
        assert!(When::Redeem { reward: " hydrate! ".into() }.matches(&redeem));
        assert!(!When::Redeem { reward: String::new() }.matches(&redeem));
        // Each kind only answers to its own event.
        assert!(!When::Follow.matches(&redeem));
    }

    #[test]
    fn every_trigger_kind_is_set_off_by_its_own_example() {
        for when in [
            When::default(),
            When::Redeem { reward: "Hat".into() },
            When::Follow,
            When::Subscribe,
            When::GiftSubs { at_least: 5 },
            When::Raid { at_least: 3 },
            When::Bits { at_least: 50 },
        ] {
            assert!(when.matches(&when.example()), "{when:?}");
        }
    }

    fn with_props() -> Settings {
        let prop = |name: &str, visible| PropSettings {
            name: name.into(),
            visible,
            ..Default::default()
        };
        Settings {
            props: vec![prop("Hat", false), prop("Sign", true)],
            ..Default::default()
        }
    }

    #[test]
    fn a_prop_shows_for_a_while_then_goes_back() {
        let mut s = with_props();
        let mut e = Effects::default();
        let show = Then::Prop {
            name: "hat".into(),
            show: true,
        };
        assert!(apply(&show, &mut s, &mut e, Some(10.0)).is_ok());
        assert!(s.props[0].visible);
        // Not yet.
        assert!(!end_due(&mut s, &mut e, 9.0, false));
        assert!(s.props[0].visible);
        // Set off again meanwhile: the time starts over, and "before" is
        // still hidden, not what the first go made it.
        assert!(apply(&show, &mut s, &mut e, Some(15.0)).is_ok());
        assert!(!end_due(&mut s, &mut e, 12.0, false));
        assert!(end_due(&mut s, &mut e, 15.0, false));
        assert!(!s.props[0].visible);
        assert!(!e.any());
        // A prop that isn't in the scene: said, not a crash.
        let missing = Then::Prop {
            name: "Cape".into(),
            show: true,
        };
        assert!(apply(&missing, &mut s, &mut e, None).is_err());
    }

    #[test]
    fn a_trigger_that_stays_holds_nothing() {
        let mut s = with_props();
        let mut e = Effects::default();
        let hide = Then::Prop {
            name: "Sign".into(),
            show: false,
        };
        assert!(apply(&hide, &mut s, &mut e, None).is_ok());
        assert!(!s.props[1].visible && !e.any());
    }

    #[test]
    fn closing_puts_everything_back() {
        let mut s = with_props();
        let mut e = Effects::default();
        let show = Then::Prop {
            name: "Hat".into(),
            show: true,
        };
        apply(&show, &mut s, &mut e, Some(100.0)).unwrap();
        e.pose = Some((PoseSettings::default(), 100.0));
        s.pose.lean = 20.0;
        assert!(end_due(&mut s, &mut e, 1.0, true));
        assert!(!s.props[0].visible);
        assert_eq!(s.pose, PoseSettings::default());
    }

    #[test]
    fn triggers_survive_saving() {
        let trigger = Trigger {
            id: 3,
            when: When::Bits { at_least: 100 },
            then: Then::Scene {
                file: "scenes/Kaiju/Party.json".into(),
            },
            ..Default::default()
        };
        let text = serde_json::to_string(&trigger).unwrap();
        assert_eq!(serde_json::from_str::<Trigger>(&text).unwrap(), trigger);
        // A trigger saved with only some of its parts still loads.
        let partial: Trigger = serde_json::from_str(r#"{"name":"Hi","when":"Follow"}"#).unwrap();
        assert_eq!((partial.when, partial.enabled), (When::Follow, true));
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid((run_triggers, end_effects));
    }
    #[test]
    fn things_asked_for_directly_by_name() {
        use crate::ui::panel::LibraryEntry;
        let entry = |file: &str, name: &str| LibraryEntry { file: file.into(), name: name.into(), size_kb: 1 };
        let scenes = [entry("scenes/Potato/Desk.json", "Desk"), entry("scenes/Potato/Couch time.json", "Couch time")];
        let avatars = [entry("avatars/Potato.vrm", "Potato"), entry("avatars/Lesser_Mokuri.vrm", "Lesser_Mokuri")];
        let animations = [("animations/Wave.vrma".to_owned(), "Wave".to_owned())];
        let parts = crate::parts::AvatarParts {
            file: "avatars/Potato.vrm".into(),
            parts: vec![("Hat".into(), true)],
            toggles: vec![crate::parts::Toggle { name: "帽子オフ".into(), group: String::new(), starts_on: false, on: Default::default(), off: Default::default() }],
        };
        let choices = Choices { scenes: &scenes, animations: &animations, avatars: &avatars, parts: &parts };
        let mut settings = Settings::default();
        settings.avatar.file = "avatars/Potato.vrm".into();
        settings.props.push(PropSettings { name: "Mug".into(), visible: true, ..Default::default() });
        let got = |what, name: &str, on| resolve(what, name, on, &settings, &choices);
        assert_eq!(got(Direct::Scene, "couch TIME", None), Ok(Then::Scene { file: "scenes/Potato/Couch time.json".into() }));
        assert_eq!(got(Direct::Pose, "Desk", None), Ok(Then::Pose { file: "scenes/Potato/Desk.json".into() }));
        assert_eq!(got(Direct::Animation, "wave", None), Ok(Then::Animation { file: "animations/Wave.vrma".into() }));
        assert_eq!(got(Direct::Avatar, "lesser_mokuri", None), Ok(Then::Avatar { file: "avatars/Lesser_Mokuri.vrm".into(), animation: String::new() }));
        // Props, switches and pieces: as asked, or the other way from now.
        assert_eq!(got(Direct::Prop, "mug", None), Ok(Then::Prop { name: "Mug".into(), show: false }));
        assert_eq!(got(Direct::Prop, "Mug", Some(true)), Ok(Then::Prop { name: "Mug".into(), show: true }));
        assert_eq!(got(Direct::Piece, "hat", None), Ok(Then::Part { name: "Hat".into(), piece: true, on: false }));
        // A switch by its own name, or by its name in English.
        let on = Ok(Then::Part { name: "帽子オフ".into(), piece: false, on: true });
        assert_eq!(got(Direct::Switch, "帽子オフ", None), on);
        let english = crate::translate::english("帽子オフ").expect("translated");
        assert_eq!(got(Direct::Switch, &english, None), on);
        // What isn't there says so.
        for what in Direct::ALL {
            assert!(got(what, "Nothing like it", None).is_err(), "{what:?}");
        }
    }

}
