//! Browse: finding ready-made avatars and props on Poly Haven, Poly Pizza, Open Source Avatars, Sketchfab
//! and VRoid Hub, and downloading them into the library.
//!
//! Everything that goes over the network runs on its own threads; the
//! panel reads what's come in (`Browse::view`) and asks for more through
//! `Browse`'s methods. Signing in to Sketchfab and VRoid Hub opens the
//! browser at the site's sign-in page and waits for it to come back to
//! `http://127.0.0.1:47631/…` with a code. Their refresh tokens are kept in
//! the settings; access tokens only in memory.
//!
//! VRoid Hub avatars are saved locked (`locked`); props as plain files
//! under `props/<site>/`, with a `.credit.txt` beside each saying who made
//! it, under which license, and where it's from.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use bevy::prelude::*;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::browse_api::{self as api, Item, More, Query, Site};
use crate::persist::AppSettings;

/// Snapera's own sign-in apps on Sketchfab and VRoid Hub (a user's
/// settings can name their own). The IDs are public; the secrets are not.
const SKETCHFAB_CLIENT_ID: &str = "L7rXOOUYTcmxDYZylHfp7DP8BRaiVnztKsF2EVWt";
const SKETCHFAB_CLIENT_SECRET: &str = env!("SNAPERA_SKETCHFAB_CLIENT_SECRET");
const VROID_CLIENT_ID: &str = "rUQhJqwuWsA0_edCBrLg3tHqUqA8syGqxok54UIfYXI";
/// Poly Pizza's key for this app (one key, no sign-in), and the VRoid Hub
/// app's secret: from `secrets.env` when built (see build.rs), not in git.
const POLY_PIZZA_KEY: &str = env!("SNAPERA_POLY_PIZZA_KEY");
const VROID_CLIENT_SECRET: &str = env!("SNAPERA_VROID_CLIENT_SECRET");

/// Where the sites send the browser back to after signing in (registered
/// with each site as the app's redirect address).
const PORT: u16 = 47631;

pub fn redirect(site: Site) -> String {
    let path = match site {
        Site::Sketchfab => "sketchfab",
        _ => "vroidhub",
    };
    format!("http://127.0.0.1:{PORT}/{path}")
}

/// The biggest file a download may be.
const MOST_BYTES: u64 = 600 * 1024 * 1024;

/// A sign-in, kept in the settings.
#[derive(Serialize, Deserialize, Clone, PartialEq, Default)]
#[serde(default)]
pub struct SiteAccount {
    #[serde(skip_serializing_if = "String::is_empty")]
    pub refresh_token: String,
    /// Who's signed in (shown in the panel).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub user: String,
    /// The site's sign-in app, if not Snapera's own.
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_id: String,
    #[serde(skip_serializing_if = "String::is_empty")]
    pub client_secret: String,
}

impl std::fmt::Debug for SiteAccount {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SiteAccount")
            .field("signed_in", &!self.refresh_token.is_empty())
            .field("user", &self.user)
            .field("own_client", &!self.client_id.is_empty())
            .finish()
    }
}

#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Default)]
#[serde(default)]
pub struct BrowseSettings {
    pub sketchfab: SiteAccount,
    pub vroidhub: SiteAccount,
    /// Sites left out of Browse searches.
    pub without: Vec<Site>,
    /// Characters that turned out not to be usable as avatars, by site and
    /// id: Browse doesn't show them again.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub not_avatars: Vec<String>,
    /// And those that were made into avatars, the same way; with "|face"
    /// after those that came with face expressions. Browse marks them.
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub worked: Vec<String>,
    /// Sketchfab avatars: everything tagged "rigged", not only characters
    /// made for avatars.
    pub sketchfab_all: bool,
    /// Sketchfab avatars: also characters without an animation (to start
    /// with only animated ones are shown: a surer sign of a skeleton than
    /// any tag).
    pub sketchfab_unanimated: bool,
    /// Avatars: also ones without face expressions (to start with only
    /// those with them are shown).
    pub any_face: bool,
}

impl BrowseSettings {
    pub fn account(&self, site: Site) -> Option<&SiteAccount> {
        match site {
            Site::Sketchfab => Some(&self.sketchfab),
            Site::VroidHub => Some(&self.vroidhub),
            Site::PolyHaven | Site::PolyPizza | Site::OpenAvatars | Site::Smithsonian => None,
        }
    }

    fn account_mut(&mut self, site: Site) -> Option<&mut SiteAccount> {
        match site {
            Site::Sketchfab => Some(&mut self.sketchfab),
            Site::VroidHub => Some(&mut self.vroidhub),
            Site::PolyHaven | Site::PolyPizza | Site::OpenAvatars | Site::Smithsonian => None,
        }
    }

    /// The sign-in app for a site, if there is one.
    pub fn client(&self, site: Site) -> Option<Client> {
        let account = self.account(site)?;
        let (id, secret) = if account.client_id.is_empty() {
            match site {
                Site::Sketchfab => (SKETCHFAB_CLIENT_ID, SKETCHFAB_CLIENT_SECRET),
                _ => (VROID_CLIENT_ID, VROID_CLIENT_SECRET),
            }
        } else {
            (account.client_id.as_str(), account.client_secret.as_str())
        };
        (!id.is_empty()).then(|| Client { id: id.to_owned(), secret: secret.to_owned() })
    }
}

#[derive(Clone)]
pub struct Client {
    id: String,
    secret: String,
}

/// Where a sign-in stands.
#[derive(Clone, Debug, PartialEq, Default)]
pub enum Account {
    /// The site has no sign-in app yet.
    NotSetUp,
    #[default]
    SignedOut,
    /// Waiting for the browser.
    SigningIn,
    SignedIn(String),
    Failed(String),
}

/// A download's progress.
#[derive(Clone, Debug, PartialEq)]
pub enum Download {
    /// How far (0 to 1).
    Going(f32),
    /// Saved, at this path inside `assets`.
    Done(String),
    Failed(String),
}

/// A thumbnail, decoded.
pub struct Picture {
    pub size: [usize; 2],
    pub rgba: Vec<u8>,
}

/// What the panel shows.
#[derive(Clone, Default)]
pub struct View {
    pub items: Vec<Item>,
    pub searching: bool,
    /// What each site said that isn't a problem ("Nothing found").
    pub notes: Vec<(Site, String)>,
    /// Sites whose search went wrong (couldn't be reached, refused…), each
    /// with what to show; they can be tried again.
    pub problems: Vec<(Site, String)>,
    pub can_more: bool,
    pub accounts: BTreeMap<Site, Account>,
    pub downloads: HashMap<(Site, String), Download>,
    /// Characters that were made into avatars before (see [`item_key`]),
    /// and whether with face expressions.
    pub worked: HashMap<String, bool>,
    /// Whether anything has been searched for yet.
    pub searched: bool,
}

#[derive(Default)]
struct State {
    query: Query,
    /// Bumped with each new search: answers to older ones are dropped.
    search: u64,
    searched: bool,
    found: BTreeMap<Site, Vec<Item>>,
    searching: HashSet<Site>,
    notes: BTreeMap<Site, String>,
    problems: BTreeMap<Site, String>,
    more: More,
    more_left: HashSet<Site>,
    poly_haven: Option<Arc<Value>>,
    /// Open Source Avatars' whole list, read once.
    open_avatars: Option<Arc<Vec<Item>>>,
    accounts: BTreeMap<Site, Account>,
    tokens: HashMap<Site, Tokens>,
    /// Sign-ins (or sign-outs) to keep in the settings.
    to_keep: Vec<(Site, SiteAccount)>,
    downloads: HashMap<(Site, String), Download>,
    /// Finished downloads, for the library to look again.
    saved: Vec<String>,
    thumbs_asked: HashSet<String>,
    /// Those wanted at the preview's size, not a tile's.
    big_pictures: HashSet<String>,
    thumbs_ready: Vec<(String, Picture)>,
    /// Characters that couldn't be made into an avatar ("sketchfab:<id>"):
    /// not shown again. `new_not_avatars`: the ones to add to the settings.
    not_avatars: HashSet<String>,
    new_not_avatars: Vec<String>,
    /// And those that worked (with face expressions or not), the same way.
    worked: HashMap<String, bool>,
    new_worked: Vec<String>,
    /// Characters to make into avatars whatever bones they lack.
    anyway: HashSet<(Site, String)>,
    /// The last character refused for lacking bones, as downloaded.
    kept_character: Option<((Site, String), Vec<u8>)>,
    /// Sign-ins under way can be called off.
    cancel_sign_in: HashMap<Site, Arc<std::sync::atomic::AtomicBool>>,
}

#[derive(Clone)]
struct Tokens {
    access: String,
    refresh: String,
    until: Instant,
}

#[derive(Resource, Clone)]
pub struct Browse {
    state: Arc<Mutex<State>>,
    thumbs: Sender<String>,
    /// Thumbnails from the IPFS gateway, which refuses several at once, so
    /// one thread fetches them one after another.
    gateway_thumbs: Sender<String>,
    /// What the panel was last shown, for when the state is busy: the panel
    /// never waits on Browse.
    last: Arc<Mutex<View>>,
}

impl Default for Browse {
    fn default() -> Self {
        let (tx, rx) = channel::<String>();
        let (gateway_tx, gateway_rx) = channel::<String>();
        let browse = Self {
            state: Arc::new(Mutex::new(State::default())),
            thumbs: tx,
            gateway_thumbs: gateway_tx,
            last: Arc::new(Mutex::new(View::default())),
        };
        // A few threads fetch thumbnails, one at a time each.
        let rx = Arc::new(Mutex::new(rx));
        for _ in 0..4 {
            let (rx, state) = (rx.clone(), browse.state.clone());
            std::thread::Builder::new()
                .name("browse-thumbs".into())
                .spawn(move || fetch_thumbs(&rx, &state))
                .ok();
        }
        // And a few for the IPFS gateway's, so a slow one there doesn't
        // hold up the other sites' thumbnails.
        let rx = Arc::new(Mutex::new(gateway_rx));
        for _ in 0..4 {
            let (rx, state) = (rx.clone(), browse.state.clone());
            std::thread::Builder::new()
                .name("browse-thumbs-ipfs".into())
                .spawn(move || fetch_thumbs(&rx, &state))
                .ok();
        }
        browse
    }
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .user_agent(&format!("Snapera/{} (VTuber avatar app)", crate::VERSION))
        .timeout_connect(Duration::from_secs(15))
        .timeout_read(Duration::from_secs(60))
        .build()
}

/// Smithsonian objects by their address: each one's small and large picture.
type KnownObjects = std::collections::HashMap<String, Option<(String, String)>>;

/// Each Smithsonian object's description, by its address, as found this
/// session: its pictures, or none if it's been taken away.
fn smithsonian_known() -> std::sync::MutexGuard<'static, KnownObjects> {
    static KNOWN: std::sync::OnceLock<Mutex<KnownObjects>> = std::sync::OnceLock::new();
    KNOWN.get_or_init(Default::default).lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

/// A site's answer that means its own server is having trouble, not that
/// anything was asked wrong: asked again after a moment, it often works.
fn busy(code: u16) -> bool {
    matches!(code, 500 | 502 | 503 | 504)
}

/// A search that failed because the site's server was busy is asked once
/// more, after a moment, before it's shown as a problem.
fn search_again(found: &Result<(Vec<Item>, Option<String>), String>) -> bool {
    found.as_ref().err().is_some_and(|why| why.contains("isn't answering right now"))
}

fn read_json(answer: Result<ureq::Response, ureq::Error>) -> Result<Value, String> {
    match answer {
        Ok(r) => r
            .into_string()
            .map_err(|e| format!("an answer that couldn't be read ({e})"))
            .and_then(|text| serde_json::from_str(&text).map_err(|e| format!("an answer that couldn't be read ({e})"))),
        Err(ureq::Error::Status(code, r)) => {
            let url = r.get_url().to_owned();
            let body = r.into_string().unwrap_or_default();
            warn!("Browse: {url}: refused ({code}) {}", body.chars().take(300).collect::<String>());
            if busy(code) {
                return Err(format!("isn't answering right now ({code}: its own server is busy or down); try again in a little while"));
            }
            Err(format!("refused ({code}){}", if body.len() < 200 && !body.is_empty() { format!(": {body}") } else { String::new() }))
        }
        Err(e) => {
            warn!("Browse: {e}");
            Err("couldn't be reached. Check the internet connection (details in Snapera's log).".into())
        }
    }
}

impl Browse {
    fn lock(&self) -> std::sync::MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }

    /// Forgets which characters couldn't be made into avatars: they show
    /// in results again.
    pub fn show_hidden(&self) {
        let mut s = self.lock();
        s.not_avatars.clear();
        s.new_not_avatars.clear();
    }

    /// Only who's signed in where: for Settings, which shows the
    /// sign-ins without any results.
    pub fn accounts_view(&self) -> View {
        View { accounts: self.lock().accounts.clone(), ..Default::default() }
    }

    pub fn view(&self) -> View {
        let s = match self.state.try_lock() {
            Ok(s) => s,
            Err(std::sync::TryLockError::Poisoned(p)) => p.into_inner(),
            Err(std::sync::TryLockError::WouldBlock) => {
                return self.last.lock().map(|v| v.clone()).unwrap_or_default();
            }
        };
        // The sites' finds, taken in turn, so one site doesn't fill the top.
        let mut items = Vec::new();
        let faces_only = s.query.face_only && !s.query.show_faceless && s.query.kind == Some(api::Kind::Avatar);
        let lists: Vec<&Vec<Item>> = s.found.values().collect();
        let longest = lists.iter().map(|l| l.len()).max().unwrap_or(0);
        for i in 0..longest {
            for list in &lists {
                // (Not ones that already failed to become an avatar, unless
                // that just happened and its message is still showing.)
                if let Some(item) = list.get(i)
                    && (!s.not_avatars.contains(&not_avatar_key(item)) || s.downloads.contains_key(&(item.site, item.id.clone())))
                    // (Nor, when faces are asked for, ones known to have none.)
                    && !(faces_only && s.worked.get(&not_avatar_key(item)) == Some(&false) && !s.downloads.contains_key(&(item.site, item.id.clone())))
                {
                    items.push(item.clone());
                }
            }
        }
        let view = View {
            items,
            searching: !s.searching.is_empty(),
            notes: s.notes.iter().map(|(k, v)| (*k, v.clone())).collect(),
            problems: s.problems.iter().map(|(k, v)| (*k, v.clone())).collect(),
            can_more: !s.more_left.is_empty() && s.searching.is_empty(),
            accounts: s.accounts.clone(),
            downloads: s.downloads.clone(),
            worked: s.worked.clone(),
            searched: s.searched,
        };
        drop(s);
        if let Ok(mut last) = self.last.lock() {
            last.clone_from(&view);
        }
        view
    }

    /// Thumbnails that have arrived since last asked (none while busy).
    pub fn take_pictures(&self) -> Vec<(String, Picture)> {
        self.state.try_lock().map(|mut s| std::mem::take(&mut s.thumbs_ready)).unwrap_or_default()
    }

    /// Asks for a picture at the preview's size (up to 1024 across).
    pub fn want_big_picture(&self, url: &str) {
        if !url.is_empty() {
            self.lock().big_pictures.insert(url.to_owned());
            self.want_picture(url);
        }
    }

    /// Fetches a thumbnail (once).
    pub fn want_picture(&self, url: &str) {
        if url.is_empty() {
            return;
        }
        if self.lock().thumbs_asked.insert(url.to_owned()) {
            let line = if url.starts_with(api::IPFS_GATEWAY) { &self.gateway_thumbs } else { &self.thumbs };
            let _ = line.send(url.to_owned());
        }
    }

    /// Forgets the pictures that aren't kept: asked for again, they come
    /// again.
    pub fn keep_pictures(&self, keep: impl Fn(&str) -> bool) {
        let mut s = self.lock();
        s.thumbs_asked.retain(|url| keep(url));
        s.big_pictures.retain(|url| keep(url));
    }

    /// The state side of [`Browse::search`]: which search it is, the sites
    /// to ask, and where each one left off.
    fn begin_search(&self, query: &Query, more: bool) -> (u64, Vec<Site>, More) {
        let mut s = self.lock();
        if !more {
            s.search += 1;
            s.query = query.clone();
            s.found.clear();
            s.notes.clear();
            s.problems.clear();
            s.more = More::default();
            s.more_left.clear();
            // (What the search before still waits for doesn't count any more.)
            s.searching.clear();
        }
        let sites: Vec<Site> = if more { s.more_left.iter().copied().collect() } else { query.sites() };
        s.searched = true;
        s.searching.extend(sites.iter().copied());
        (s.search, sites, s.more.clone())
    }

    /// Starts a new search, or (`more`) asks for more of the last one.
    pub fn search(&self, query: Query, more: bool, settings: &BrowseSettings) {
        let (search, sites, cursors) = self.begin_search(&query, more);
        let query = if more { self.lock().query.clone() } else { query };
        for site in sites {
            let browse = self.clone();
            let (query, cursors) = (query.clone(), cursors.clone());
            let client = settings.client(site);
            let refresh = settings.account(site).map(|a| a.refresh_token.clone()).unwrap_or_default();
            std::thread::Builder::new()
                .name("browse-search".into())
                .spawn(move || {
                    let mut found = browse.search_site(site, &query, &cursors, client.clone(), &refresh);
                    if search_again(&found) {
                        std::thread::sleep(std::time::Duration::from_secs(2));
                        info!("Browse: {} was busy; asking once more", site.name());
                        found = browse.search_site(site, &query, &cursors, client, &refresh);
                    }
                    browse.finish_search(search, site, found);
                })
                .ok();
        }
    }

    /// Searches one site again (after a problem), keeping the others' results.
    pub fn retry(&self, site: Site, settings: &BrowseSettings) {
        let (search, query) = self.start_retry(site);
        let browse = self.clone();
        let client = settings.client(site);
        let refresh = settings.account(site).map(|a| a.refresh_token.clone()).unwrap_or_default();
        std::thread::Builder::new()
            .name("browse-search".into())
            .spawn(move || {
                let found = browse.search_site(site, &query, &More::default(), client, &refresh);
                browse.finish_search(search, site, found);
            })
            .ok();
    }

    /// The state side of [`Browse::retry`]: that site's problem and results
    /// go, and it's searching again.
    fn start_retry(&self, site: Site) -> (u64, Query) {
        let mut s = self.lock();
        s.problems.remove(&site);
        s.notes.remove(&site);
        s.found.remove(&site);
        s.more_left.remove(&site);
        match site {
            Site::Sketchfab => s.more.sketchfab = None,
            Site::VroidHub => s.more.vroid = None,
            Site::PolyHaven => s.more.poly_haven = 0,
            Site::PolyPizza => s.more.poly_pizza = 0,
            Site::OpenAvatars => s.more.open_avatars = 0,
            Site::Smithsonian => s.more.smithsonian = 0,
        }
        s.searching.insert(site);
        (s.search, s.query.clone())
    }

    fn finish_search(&self, search: u64, site: Site, found: Result<(Vec<Item>, Option<String>), String>) {
        let mut s = self.lock();
        if s.search != search {
            return;
        }
        s.searching.remove(&site);
        match found {
            Ok((items, next)) => {
                let more = next.is_some();
                match site {
                    Site::Sketchfab => s.more.sketchfab = next,
                    Site::VroidHub => s.more.vroid = next,
                    Site::PolyHaven => s.more.poly_haven += items.len(),
                    Site::PolyPizza => s.more.poly_pizza = next.map_or(0, |n| n.parse().unwrap_or(0)),
                    Site::OpenAvatars => s.more.open_avatars += items.len(),
                    Site::Smithsonian => s.more.smithsonian = next.as_deref().map_or(0, |n| n.parse().unwrap_or(0)),
                }
                if more {
                    s.more_left.insert(site);
                } else {
                    s.more_left.remove(&site);
                }
                let list = s.found.entry(site).or_default();
                for item in items {
                    if !list.iter().any(|i| i.id == item.id && i.paid == item.paid) {
                        list.push(item);
                    }
                }
                if s.found.get(&site).is_some_and(Vec::is_empty) {
                    s.notes.insert(site, "Nothing found".into());
                }
            }
            Err(why) => {
                s.more_left.remove(&site);
                // (Needing a sign-in isn't a problem to try again.)
                if why.starts_with("Sign in") {
                    s.notes.insert(site, why);
                } else {
                    s.problems.insert(site, why);
                }
            }
        }
    }

    fn search_site(
        &self,
        site: Site,
        query: &Query,
        more: &More,
        client: Option<Client>,
        refresh: &str,
    ) -> Result<(Vec<Item>, Option<String>), String> {
        let agent = agent();
        match site {
            Site::PolyHaven => {
                // (Read and let go before asking: holding the lock through the
                // match below would wait on itself forever.)
                let kept = self.lock().poly_haven.clone();
                let all = match kept {
                    Some(all) => all,
                    None => {
                        let all = Arc::new(read_json(agent.get(&poly_haven_list()).call()).map_err(|e| format!("Poly Haven {e}"))?);
                        self.lock().poly_haven = Some(all.clone());
                        all
                    }
                };
                let found = api::poly_haven_items(&all, query);
                let from = more.poly_haven.min(found.len());
                let page: Vec<Item> = found.iter().skip(from).take(api::PAGE).cloned().collect();
                let next = (from + page.len() < found.len()).then(|| "more".to_owned());
                Ok((page, next))
            }
            Site::OpenAvatars => {
                let kept = self.lock().open_avatars.clone();
                let all = match kept {
                    Some(all) => all,
                    None => {
                        let all = Arc::new(open_avatars_list(&agent)?);
                        self.lock().open_avatars = Some(all.clone());
                        all
                    }
                };
                let found = api::open_avatars_found(&all, query);
                let from = more.open_avatars.min(found.len());
                let page: Vec<Item> = found.iter().skip(from).take(api::PAGE).map(|i| (*i).clone()).collect();
                let next = (from + page.len() < found.len()).then(|| "more".to_owned());
                Ok((page, next))
            }
            Site::Smithsonian => {
                // Its search still lists objects it has since taken away
                // (their files answer "not found"; about a hundred, all
                // together at the start of the whole list): an object is
                // kept only if its own description can be read, which
                // also names its pictures. A page with none left: the
                // next is asked for. To get past a run of them quickly,
                // a page whose first and last objects are both gone is
                // passed over without asking about the ones between.
                // What each was found to be is kept for the rest of the
                // session, so a search asks once per object, and the taken
                // away ones aren't asked for (or logged) again and again.
                let newly_gone = std::cell::Cell::new(0usize);
                let live = |item: &api::Item| {
                    let at = api::smithsonian_document(item)?;
                    if let Some(known) = smithsonian_known().get(&at) {
                        return known.clone();
                    }
                    let found = match agent.get(&at).call() {
                        Err(ureq::Error::Status(404, _)) => Some(None),
                        answer => match read_json(answer) {
                            Ok(document) => Some(
                                (document["models"].is_array() || document["metas"].is_array()).then(|| api::smithsonian_pictures(&document, &at)),
                            ),
                            // (Not reached, or another trouble: asked again next time.)
                            Err(_) => None,
                        },
                    };
                    let found = found?;
                    if found.is_none() {
                        newly_gone.set(newly_gone.get() + 1);
                    }
                    smithsonian_known().insert(at, found.clone());
                    found
                };
                let (mut from, mut kept) = (more.smithsonian, Vec::new());
                for _ in 0..16 {
                    let answer = read_json(agent.get(&api::smithsonian_search(query, from)).call()).map_err(|e| format!("The Smithsonian {e}"))?;
                    let (mut items, total) = api::smithsonian_items(&answer);
                    let ends_gone = items.len() > 2 && live(&items[0]).is_none() && live(&items[items.len() - 1]).is_none();
                    if !ends_gone {
                        for mut item in items.drain(..) {
                            if let Some(pictures) = live(&item) {
                                (item.thumb, item.big) = pictures;
                                kept.push(item);
                            }
                        }
                    }
                    let asked = answer["rows"].as_array().map_or(0, Vec::len);
                    from += asked;
                    if asked == 0 || from >= total {
                        if newly_gone.get() > 0 {
                            info!("Browse: {} of the Smithsonian's listed scans are no longer there (left out)", newly_gone.get());
                        }
                        return Ok((kept, None));
                    }
                    if !kept.is_empty() {
                        break;
                    }
                }
                if newly_gone.get() > 0 {
                    info!("Browse: {} of the Smithsonian's listed scans are no longer there (left out)", newly_gone.get());
                }
                Ok((kept, Some(from.to_string())))
            }
            Site::PolyPizza => {
                let url = api::poly_pizza_search(query, more.poly_pizza);
                let answer = read_json(agent.get(&url).set("X-Auth-Token", POLY_PIZZA_KEY).call()).map_err(|e| format!("Poly Pizza {e}"))?;
                let kind = if query.kind == Some(api::Kind::Avatar) { api::Kind::Avatar } else { api::Kind::Prop };
                let (items, next) = api::poly_pizza_items(&answer, more.poly_pizza, kind);
                Ok((items, next.map(|n| n.to_string())))
            }
            Site::Sketchfab => {
                let mut items = Vec::new();
                let mut next = None;
                for url in api::sketchfab_searches(query, more.sketchfab.as_deref()) {
                    let paid = url.contains("purchasable=true");
                    let answer = read_json(agent.get(&url).call()).map_err(|e| format!("Sketchfab {e}"))?;
                    // (Asked for rigged characters: avatars, made into VRM.)
                    let avatars = query.kind == Some(api::Kind::Avatar);
                    let (found, cursor) = api::sketchfab_items(&answer, paid, avatars);
                    for mut i in found {
                        if avatars {
                            i.kind = api::Kind::Avatar;
                        }
                        // (A character with two of the tags is found twice.)
                        if !items.iter().any(|have: &Item| have.id == i.id) {
                            items.push(i);
                        }
                    }
                    // (Both searches page together; the free one's cursor leads.)
                    next = next.or(cursor);
                }
                Ok((items, next))
            }
            Site::VroidHub => {
                let Some(client) = client else {
                    return Err("Not set up yet in this copy of Snapera".into());
                };
                let access = self.access(site, &client, refresh).ok_or("Sign in to VRoid Hub to search it")?;
                let url = api::vroid_search(query, more.vroid.as_deref());
                let answer = read_json(vroid_get(&agent, &url, &access).call()).map_err(|e| format!("VRoid Hub {e}"))?;
                Ok(api::vroid_items(&answer, query))
            }
        }
    }

    /// A working access token for a site: the one in memory, or a new one
    /// from the refresh token kept in the settings.
    fn access(&self, site: Site, client: &Client, refresh: &str) -> Option<String> {
        let kept = self.lock().tokens.get(&site).cloned();
        if let Some(t) = kept
            && t.until > Instant::now()
        {
            return Some(t.access);
        }
        let refresh = self.lock().tokens.get(&site).map_or_else(|| refresh.to_owned(), |t| t.refresh.clone());
        if refresh.is_empty() {
            return None;
        }
        let got = token_request(site, client, &[("grant_type", "refresh_token"), ("refresh_token", &refresh)]);
        match got {
            Ok(tokens) => {
                let access = tokens.access.clone();
                let mut s = self.lock();
                if tokens.refresh != refresh {
                    let user = match s.accounts.get(&site) {
                        Some(Account::SignedIn(user)) => user.clone(),
                        _ => String::new(),
                    };
                    s.to_keep.push((site, SiteAccount { refresh_token: tokens.refresh.clone(), user, ..SiteAccount::default() }));
                }
                s.tokens.insert(site, tokens);
                Some(access)
            }
            Err(why) => {
                warn!("{}: the sign-in couldn't be renewed: {why}", site.name());
                let mut s = self.lock();
                s.accounts.insert(site, Account::Failed("Signed out by the site: sign in again".into()));
                s.to_keep.push((site, SiteAccount::default()));
                None
            }
        }
    }

    /// Shows the sign-ins as the settings have them (at start).
    pub fn know_accounts(&self, settings: &BrowseSettings) {
        let mut s = self.lock();
        s.not_avatars = settings.not_avatars.iter().cloned().collect();
        s.worked = settings.worked.iter().map(|w| worked_entry(w)).collect();
        for site in [Site::Sketchfab, Site::VroidHub] {
            let account = settings.account(site).cloned().unwrap_or_default();
            let shown = if settings.client(site).is_none() {
                Account::NotSetUp
            } else if account.refresh_token.is_empty() {
                Account::SignedOut
            } else {
                Account::SignedIn(account.user)
            };
            if !matches!(s.accounts.get(&site), Some(Account::SigningIn)) {
                s.accounts.insert(site, shown);
            }
        }
    }

    pub fn sign_in(&self, site: Site, settings: &BrowseSettings) {
        let Some(client) = settings.client(site) else {
            return;
        };
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        {
            let mut s = self.lock();
            // (One at a time: they share the address the browser comes back to.)
            for flag in s.cancel_sign_in.values() {
                flag.store(true, std::sync::atomic::Ordering::Relaxed);
            }
            s.cancel_sign_in.insert(site, cancel.clone());
            s.accounts.insert(site, Account::SigningIn);
        }
        let browse = self.clone();
        std::thread::Builder::new()
            .name("browse-sign-in".into())
            .spawn(move || {
                // (Give a sign-in just called off a moment to let go of the address.)
                std::thread::sleep(Duration::from_millis(300));
                let result = sign_in(site, &client, &cancel);
                let mut s = browse.lock();
                s.cancel_sign_in.remove(&site);
                match result {
                    Ok((tokens, user)) => {
                        s.to_keep.push((site, SiteAccount { refresh_token: tokens.refresh.clone(), user: user.clone(), ..SiteAccount::default() }));
                        s.tokens.insert(site, tokens);
                        s.accounts.insert(site, Account::SignedIn(user));
                    }
                    Err(None) => {
                        s.accounts.insert(site, Account::SignedOut);
                    }
                    Err(Some(why)) => {
                        s.accounts.insert(site, Account::Failed(why));
                    }
                }
            })
            .ok();
    }

    pub fn sign_out(&self, site: Site) {
        let mut s = self.lock();
        if let Some(flag) = s.cancel_sign_in.remove(&site) {
            flag.store(true, std::sync::atomic::Ordering::Relaxed);
        }
        s.tokens.remove(&site);
        s.accounts.insert(site, Account::SignedOut);
        s.to_keep.push((site, SiteAccount::default()));
    }

    /// Makes a downloaded character into an avatar. One that only lacks
    /// some bones is refused the first time, and kept, so that
    /// [`Browse::download_anyway`] needn't fetch it again.
    fn convert(&self, item: &Item, glb: Vec<u8>, credit: &str) -> Result<String, String> {
        let key = (item.site, item.id.clone());
        let anyway = self.lock().anyway.contains(&key);
        let made = save_converted(item, &glb, credit, anyway);
        let mut s = self.lock();
        s.kept_character = match &made {
            Err(why) if why.contains(crate::glb_avatar::MISSING_BONES) => Some((key, glb)),
            _ => None,
        };
        made
    }

    /// Makes a character into an avatar although some of its bones weren't
    /// found (asked for after it was refused for that).
    pub fn download_anyway(&self, item: Item, settings: &BrowseSettings) {
        let key = (item.site, item.id.clone());
        let kept = {
            let mut s = self.lock();
            s.anyway.insert(key.clone());
            s.downloads.remove(&key);
            match s.kept_character.take() {
                Some((k, glb)) if k == key => Some(glb),
                _ => None,
            }
        };
        let Some(glb) = kept else {
            // (Not kept any more: fetched again.)
            return self.download(item, settings);
        };
        self.lock().downloads.insert(key.clone(), Download::Going(1.0));
        let browse = self.clone();
        std::thread::Builder::new()
            .name("browse-convert".into())
            .spawn(move || {
                let result = browse.convert(&item, glb, &credit_text(&item));
                let mut s = browse.lock();
                match result {
                    Ok(file) => {
                        s.saved.push(file.clone());
                        let name = not_avatar_key(&item);
                        if s.worked.insert(name.clone(), has_expressions(&file)).is_none() {
                            s.new_worked.push(name);
                        }
                        s.downloads.insert(key, Download::Done(file));
                    }
                    Err(why) => {
                        s.downloads.insert(key, Download::Failed(why));
                    }
                }
            })
            .ok();
    }

    /// A library file was removed: what was downloaded as it can be
    /// downloaded again.
    pub fn forget(&self, file: &str) {
        self.lock().downloads.retain(|_, d| !matches!(d, Download::Done(f) if f == file));
    }

    /// Downloads an item into the library.
    pub fn download(&self, item: Item, settings: &BrowseSettings) {
        let key = (item.site, item.id.clone());
        {
            let mut s = self.lock();
            if matches!(s.downloads.get(&key), Some(Download::Going(_) | Download::Done(_))) {
                return;
            }
            s.downloads.insert(key.clone(), Download::Going(0.0));
        }
        let browse = self.clone();
        let client = settings.client(item.site);
        let refresh = settings.account(item.site).map(|a| a.refresh_token.clone()).unwrap_or_default();
        std::thread::Builder::new()
            .name("browse-download".into())
            .spawn(move || {
                let result = browse.fetch_item(&item, client, &refresh);
                let mut s = browse.lock();
                match result {
                    Ok(file) => {
                        info!("Downloaded \"{}\" from {} to {file}", item.name, item.site.name());
                        s.saved.push(file.clone());
                        // A character made into an avatar: remembered as one that works.
                        if item.site.converts() && item.kind == api::Kind::Avatar {
                            let face = has_expressions(&file);
                            let name = not_avatar_key(&item);
                            if s.worked.insert(name.clone(), face) != Some(face) {
                                s.new_worked.push(if face { format!("{name}|face") } else { name });
                            }
                        }
                        s.downloads.insert(key, Download::Done(file));
                    }
                    Err(why) => {
                        warn!("Couldn't download \"{}\" from {}: {why}", item.name, item.site.name());
                        // Not a character Snapera can use: not offered again.
                        // (Unless it only lacks some bones: that one can be used anyway.)
                        if why.starts_with(NOT_AN_AVATAR) && !why.contains(crate::glb_avatar::MISSING_BONES) {
                            let name = not_avatar_key(&item);
                            if s.not_avatars.insert(name.clone()) {
                                s.new_not_avatars.push(name);
                            }
                        }
                        s.downloads.insert(key, Download::Failed(why));
                    }
                }
            })
            .ok();
    }

    fn progress(&self, item: &Item, done: f32) {
        self.lock().downloads.insert((item.site, item.id.clone()), Download::Going(done.clamp(0.0, 1.0)));
    }

    fn fetch_item(&self, item: &Item, client: Option<Client>, refresh: &str) -> Result<String, String> {
        let agent = agent();
        let assets = snapera_shared::paths::library_dir();
        let stem = crate::edits::file_stem(&item.name);
        let credit = credit_text(item);
        match item.site {
            Site::PolyHaven => {
                let files = read_json(agent.get(&api::poly_haven_files(&item.id)).call()).map_err(|e| format!("Poly Haven {e}"))?;
                let parts = api::poly_haven_download(&files).ok_or("Poly Haven has no glTF version of it")?;
                let total: u64 = parts.iter().map(|p| p.2).sum::<u64>().max(1);
                let base = assets.join("props").join("Poly Haven");
                std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
                let folder = crate::library::free_name(&base, &stem);
                let dir = base.join(&folder);
                let mut got = 0u64;
                for (path, url, size) in &parts {
                    let bytes = fetch(&agent, url, None, &mut |n| self.progress(item, (got + n) as f32 / total as f32))?;
                    got += (*size).max(bytes.len() as u64);
                    write_file(&dir.join(path), &bytes)?;
                }
                let main = &parts[0].0;
                write_file(&dir.join(format!("{main}.credit.txt")), credit.as_bytes())?;
                Ok(format!("props/Poly Haven/{folder}/{main}"))
            }
            Site::Smithsonian => {
                if !item.id.starts_with(api::SMITHSONIAN_API) {
                    return Err("that isn't one of the Smithsonian's files".into());
                }
                let bytes = fetch(&agent, &item.id, None, &mut |n| self.progress(item, n as f32 / 60_000_000.0))?;
                let base = assets.join("props").join("Smithsonian");
                std::fs::create_dir_all(&base).map_err(|e| e.to_string())?;
                let (folder, main) = smithsonian_unzip(&bytes, &base, &stem)?;
                write_file(&base.join(&folder).join(format!("{main}.credit.txt")), credit.as_bytes())?;
                Ok(format!("props/Smithsonian/{folder}/{main}"))
            }
            Site::PolyPizza => {
                let answer = read_json(agent.get(&format!("{}/model/{}", api::POLY_PIZZA_API, api::url_part(&item.id))).set("X-Auth-Token", POLY_PIZZA_KEY).call())
                    .map_err(|e| format!("Poly Pizza {e}"))?;
                let (found, _) = api::poly_pizza_items(&serde_json::json!({ "results": [answer] }), 0, api::Kind::Prop);
                let glb = found.first().map(|_| answer["Download"].as_str().unwrap_or_default().to_owned()).ok_or("Poly Pizza has no .glb of it")?;
                let bytes = fetch(&agent, &glb, None, &mut |n| self.progress(item, n as f32 / 5_000_000.0))?;
                if !bytes.starts_with(b"glTF") {
                    return Err("Poly Pizza sent something that isn't a .glb file".into());
                }
                if item.kind == api::Kind::Avatar {
                    return self.convert(item, bytes, &credit);
                }
                let dir = assets.join("props").join("Poly Pizza");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let name = crate::library::free_name(&dir, &format!("{stem}.glb"));
                write_file(&dir.join(&name), &bytes)?;
                write_file(&dir.join(format!("{name}.credit.txt")), credit.as_bytes())?;
                Ok(format!("props/Poly Pizza/{name}"))
            }
            Site::Sketchfab => {
                let client = client.ok_or("Sketchfab isn't set up yet in this copy of Snapera")?;
                let access = self.access(Site::Sketchfab, &client, refresh).ok_or("Sign in to Sketchfab to download")?;
                let url = format!("{}/models/{}/download", api::SKETCHFAB_API, item.id);
                let answer = read_json(agent.get(&url).set("Authorization", &format!("Bearer {access}")).call())
                    .map_err(|e| format!("Sketchfab {e}"))?;
                let (glb, _) = api::sketchfab_glb(&answer).ok_or("Sketchfab only has it as a zip, not one .glb file")?;
                let bytes = fetch(&agent, &glb, None, &mut |n| self.progress(item, n as f32 / item.size.unwrap_or(n.max(1)) as f32))?;
                if item.kind == api::Kind::Avatar {
                    return self.convert(item, bytes, &credit);
                }
                let dir = assets.join("props").join("Sketchfab");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let name = crate::library::free_name(&dir, &format!("{stem}.glb"));
                write_file(&dir.join(&name), &bytes)?;
                write_file(&dir.join(format!("{name}.credit.txt")), credit.as_bytes())?;
                Ok(format!("props/Sketchfab/{name}"))
            }
            Site::OpenAvatars => {
                // Through the working IPFS gateway, then as listed.
                let gateway = api::through_gateway(&item.id);
                let mut progress = |n: u64| self.progress(item, n as f32 / 20_000_000.0);
                let bytes = match fetch(&agent, &gateway, None, &mut progress) {
                    Ok(bytes) => bytes,
                    Err(_) if gateway != item.id => fetch(&agent, &item.id, None, &mut progress)?,
                    Err(e) => return Err(e),
                };
                if !bytes.starts_with(b"glTF") {
                    return Err("Open Source Avatars sent something that isn't a VRM file".into());
                }
                let dir = assets.join("avatars");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let name = crate::library::free_name(&dir, &format!("{stem}.vrm"));
                write_file(&dir.join(&name), &bytes)?;
                write_file(&dir.join(format!("{name}.credit.txt")), credit.as_bytes())?;
                Ok(format!("avatars/{name}"))
            }
            Site::VroidHub => {
                let client = client.ok_or("VRoid Hub isn't set up yet in this copy of Snapera")?;
                let access = self.access(Site::VroidHub, &client, refresh).ok_or("Sign in to VRoid Hub to download")?;
                let license = read_json(
                    vroid_post(&agent, &format!("{}/api/download_licenses", api::VROID), &access)
                        .set("Content-Type", "application/json")
                        .send_string(&serde_json::json!({ "character_model_id": item.id }).to_string()),
                )
                .map_err(|e| format!("VRoid Hub {e}"))?;
                let license_id = license["data"]["id"].as_str().ok_or("VRoid Hub gave no download license")?.to_owned();
                let url = format!("{}/api/download_licenses/{license_id}/download", api::VROID);
                let bytes = fetch(&agent, &url, Some(&access), &mut |n| self.progress(item, n as f32 / 30_000_000.0))?;
                // (Done with the license: it's only for this download.)
                let _ = vroid_delete(&agent, &format!("{}/api/download_licenses/{license_id}", api::VROID), &access).call();
                if !bytes.starts_with(b"glTF") {
                    return Err("VRoid Hub sent something that isn't a VRM file".into());
                }
                let locked = crate::locked::lock(&bytes)?;
                let dir = assets.join("avatars");
                std::fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
                let name = crate::library::free_name(&dir, &format!("{stem}.{}", crate::locked::EXT));
                write_file(&dir.join(&name), &locked)?;
                write_file(&dir.join(format!("{name}.credit.txt")), credit.as_bytes())?;
                Ok(format!("avatars/{name}"))
            }
        }
    }
}

/// Where Browse's preview downloads go (in the library, where Bevy reads
/// them from; cleared at start and when the preview closes).
pub fn preview_dir() -> PathBuf {
    snapera_shared::paths::library_dir().join(".preview")
}

impl Browse {
    /// Downloads an item for the preview, into `assets/.preview/<count>/`,
    /// and gives its asset path. Only sites that need no sign-in.
    pub fn fetch_preview(&self, item: &Item, count: u64, progress: &mut dyn FnMut(f32)) -> Result<String, String> {
        let agent = agent();
        let _ = std::fs::remove_dir_all(preview_dir());
        let dir = preview_dir().join(count.to_string());
        let asset = |file: &str| format!(".preview/{count}/{file}");
        match item.site {
            Site::OpenAvatars => {
                let gateway = api::through_gateway(&item.id);
                let mut p = |n: u64| progress(n as f32 / 20_000_000.0);
                let bytes = match fetch(&agent, &gateway, None, &mut p) {
                    Ok(b) => b,
                    Err(_) if gateway != item.id => fetch(&agent, &item.id, None, &mut p)?,
                    Err(e) => return Err(e),
                };
                // (A VRM is binary glTF: shown as a plain model.)
                write_file(&dir.join("model.glb"), &bytes)?;
                Ok(asset("model.glb"))
            }
            Site::PolyPizza => {
                let answer = read_json(agent.get(&format!("{}/model/{}", api::POLY_PIZZA_API, api::url_part(&item.id))).set("X-Auth-Token", POLY_PIZZA_KEY).call())
                    .map_err(|e| format!("Poly Pizza {e}"))?;
                let glb = answer["Download"].as_str().unwrap_or_default().to_owned();
                let bytes = fetch(&agent, &glb, None, &mut |n| progress(n as f32 / 5_000_000.0))?;
                write_file(&dir.join("model.glb"), &bytes)?;
                Ok(asset("model.glb"))
            }
            Site::PolyHaven => {
                let files = read_json(agent.get(&api::poly_haven_files(&item.id)).call()).map_err(|e| format!("Poly Haven {e}"))?;
                let parts = api::poly_haven_download(&files).ok_or("Poly Haven has no glTF version of it")?;
                let total: u64 = parts.iter().map(|p| p.2).sum::<u64>().max(1);
                let mut got = 0u64;
                for (path, url, size) in &parts {
                    let bytes = fetch(&agent, url, None, &mut |n| progress((got + n) as f32 / total as f32))?;
                    got += (*size).max(bytes.len() as u64);
                    write_file(&dir.join(path), &bytes)?;
                }
                Ok(asset(&parts[0].0))
            }
            Site::Smithsonian => {
                if !item.id.starts_with(api::SMITHSONIAN_API) {
                    return Err("that isn't one of the Smithsonian's files".into());
                }
                let bytes = fetch(&agent, &item.id, None, &mut |n| progress(n as f32 / 20_000_000.0))?;
                let (folder, main) = smithsonian_unzip(&bytes, &preview_dir(), &count.to_string())?;
                Ok(format!(".preview/{folder}/{main}"))
            }
            _ => Err(format!("No 3D preview for {}", item.site.name())),
        }
    }
}

/// How a download's failure starts when the file was fetched but isn't a
/// character Snapera can make into an avatar (no skeleton, or not a
/// person's).
const NOT_AN_AVATAR: &str = "Couldn't make it into an avatar";
/// The most such characters remembered (the oldest are forgotten first).
const MOST_NOT_AVATARS: usize = 3000;

fn not_avatar_key(item: &Item) -> String {
    format!("{}:{}", item.site.name().to_lowercase().replace(' ', ""), item.id)
}

/// The name a character is remembered by ("sketchfab:<id>").
pub fn item_key(item: &Item) -> String {
    not_avatar_key(item)
}

/// A remembered character that worked: its name, and whether it came with
/// face expressions ("sketchfab:abc|face").
fn worked_entry(entry: &str) -> (String, bool) {
    match entry.strip_suffix("|face") {
        Some(name) => (name.to_owned(), true),
        None => (entry.to_owned(), false),
    }
}

/// Whether an avatar in the library says which of its face shapes are its
/// blink or its mouth.
fn has_expressions(file: &str) -> bool {
    let path = snapera_shared::paths::library_dir().join(file);
    crate::avatar::read_glb_json(&path)
        .and_then(|json| serde_json::from_slice::<serde_json::Value>(&json).ok())
        .is_some_and(|json| json["extensions"]["VRMC_vrm"]["expressions"]["preset"].as_object().is_some_and(|p| !p.is_empty()))
}

/// A rigged character made into a VRM avatar (see `glb_avatar`), with its
/// credit beside it.
fn save_converted(item: &Item, glb: &[u8], credit: &str, anyway: bool) -> Result<String, String> {
    let (file, made) = crate::library::save_character(glb, &item.name, &item.author, anyway)
        .map_err(|why| format!("{NOT_AN_AVATAR}: {why}"))?;
    info!("Browse: {file}: {}", crate::library::made_note(&made));
    let path = snapera_shared::paths::library_dir().join(&file);
    write_file(&path.with_file_name(format!("{}.credit.txt", path.file_name().and_then(|n| n.to_str()).unwrap_or("avatar"))), credit.as_bytes())?;
    Ok(file)
}

/// Open Source Avatars' every collection, read and mixed. A collection
/// that can't be read is left out (said in the log); none at all is an
/// error.
fn open_avatars_list(agent: &ureq::Agent) -> Result<Vec<Item>, String> {
    let projects = read_json(agent.get(&format!("{}/projects.json", api::OPEN_AVATARS_DATA)).call())
        .map_err(|e| format!("Open Source Avatars {e}"))?;
    let mut lists = Vec::new();
    for collection in api::open_avatar_collections(&projects) {
        match read_json(agent.get(&format!("{}/{}", api::OPEN_AVATARS_DATA, collection.file)).call()) {
            Ok(list) => lists.push(api::open_avatar_items(&list, &collection)),
            Err(e) => warn!("Browse: Open Source Avatars' {}: {e}", collection.name),
        }
    }
    if lists.is_empty() {
        return Err("Open Source Avatars couldn't be read".into());
    }
    Ok(api::mix(lists))
}

/// Where Poly Haven's list is asked for (a stand-in in tests).
fn poly_haven_list() -> String {
    #[cfg(test)]
    if let Some(url) = tests::POLY_HAVEN_STAND_IN.get() {
        return url.clone();
    }
    api::POLY_HAVEN_LIST.to_owned()
}

/// Unpacks one of the Smithsonian's glTF zips into a new folder under
/// `base` named for `stem`: the `.gltf` and the files beside it (its mesh
/// data and pictures). Returns the folder's and the `.gltf`'s names.
fn smithsonian_unzip(zip: &[u8], base: &Path, stem: &str) -> Result<(String, String), String> {
    let mut archive = zip::ZipArchive::new(std::io::Cursor::new(zip)).map_err(|e| format!("the Smithsonian sent something that isn't a zip ({e})"))?;
    let folder = crate::library::free_name(base, stem);
    let dir = base.join(&folder);
    let mut main = None;
    let mut left: u64 = 2 << 30;
    for i in 0..archive.len().min(500) {
        let mut entry = archive.by_index(i).map_err(|e| e.to_string())?;
        // (Only names that stay inside the folder.)
        let Some(name) = entry.enclosed_name().map(|n| n.to_string_lossy().replace('\\', "/")) else { continue };
        if entry.is_dir() {
            continue;
        }
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut std::io::Read::take(&mut entry, left + 1), &mut bytes).map_err(|e| e.to_string())?;
        if bytes.len() as u64 > left {
            let _ = std::fs::remove_dir_all(&dir);
            return Err("it unpacks to more than 2 GB".into());
        }
        left -= bytes.len() as u64;
        if name.to_lowercase().ends_with(".gltf") && main.is_none() {
            if String::from_utf8_lossy(&bytes).contains("KHR_draco_mesh_compression") {
                let _ = std::fs::remove_dir_all(&dir);
                return Err("this one is packed in a way Snapera can't read (Draco)".into());
            }
            main = Some(name.clone());
        }
        write_file(&dir.join(&name), &bytes)?;
    }
    match main {
        Some(main) => Ok((folder, main)),
        None => {
            let _ = std::fs::remove_dir_all(&dir);
            Err("the Smithsonian's zip has no .gltf file in it".into())
        }
    }
}

fn credit_text(item: &Item) -> String {
    format!(
        "{}\r\nBy: {}\r\nFrom: {} ({})\r\nLicense: {}\r\n\r\nDownloaded with Snapera. Follow the license: credit the maker if it asks you to.\r\n",
        item.name,
        item.author,
        item.site.name(),
        item.page,
        item.license
    )
}

fn write_file(path: &Path, bytes: &[u8]) -> Result<(), String> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| format!("couldn't make {}: {e}", dir.display()))?;
    }
    std::fs::write(path, bytes).map_err(|e| format!("couldn't save {}: {e}", path.display()))
}

/// Downloads a file, saying how many bytes have come so far.
fn fetch(agent: &ureq::Agent, url: &str, bearer: Option<&str>, progress: &mut dyn FnMut(u64)) -> Result<Vec<u8>, String> {
    let mut request = agent.get(url);
    if let Some(token) = bearer {
        request = request.set("Authorization", &format!("Bearer {token}")).set("X-Api-Version", api::VROID_API_VERSION);
    }
    // An IPFS gateway may refuse (429) when asked too often: wait and try
    // again, a little longer each time.
    #[allow(clippy::result_large_err)]
    let patient = |request: &ureq::Request, waits: &[u64]| {
        let mut answer = request.clone().call();
        for wait in waits {
            if !matches!(answer, Err(ureq::Error::Status(429, _))) {
                break;
            }
            std::thread::sleep(Duration::from_secs(*wait));
            answer = request.clone().call();
        }
        answer
    };
    let mut answer = if url.starts_with(api::IPFS_GATEWAY) { patient(&request, &[1, 2]) } else { request.clone().call() };
    // The IPFS gateway failing: the backup one instead.
    if answer.is_err()
        && let Some(path) = url.strip_prefix(api::IPFS_GATEWAY)
    {
        let backup = agent.get(&format!("{}{path}", api::IPFS_BACKUP));
        answer = patient(&backup, &[2, 4, 8, 16]);
    }
    let response = answer.map_err(|e| match e {
        ureq::Error::Status(code, _) => format!("the download was refused ({code})"),
        e => {
            warn!("Browse download: {e}");
            "the download failed: check the internet connection".to_owned()
        }
    })?;
    let mut reader = response.into_reader().take(MOST_BYTES + 1);
    let mut bytes = Vec::new();
    let mut chunk = vec![0u8; 256 * 1024];
    let mut last = Instant::now();
    loop {
        let n = reader.read(&mut chunk).map_err(|e| format!("the download broke off ({e})"))?;
        if n == 0 {
            break;
        }
        bytes.extend_from_slice(&chunk[..n]);
        if last.elapsed() > Duration::from_millis(100) {
            progress(bytes.len() as u64);
            last = Instant::now();
        }
    }
    if bytes.len() as u64 > MOST_BYTES {
        return Err("it's too big (over 600 MB)".into());
    }
    Ok(bytes)
}

fn vroid_get(agent: &ureq::Agent, url: &str, access: &str) -> ureq::Request {
    agent.get(url).set("Authorization", &format!("Bearer {access}")).set("X-Api-Version", api::VROID_API_VERSION)
}

fn vroid_post(agent: &ureq::Agent, url: &str, access: &str) -> ureq::Request {
    agent.post(url).set("Authorization", &format!("Bearer {access}")).set("X-Api-Version", api::VROID_API_VERSION)
}

fn vroid_delete(agent: &ureq::Agent, url: &str, access: &str) -> ureq::Request {
    agent.delete(url).set("Authorization", &format!("Bearer {access}")).set("X-Api-Version", api::VROID_API_VERSION)
}

fn token_request(site: Site, client: &Client, fields: &[(&str, &str)]) -> Result<Tokens, String> {
    let url = match site {
        Site::Sketchfab => api::SKETCHFAB_TOKEN.to_owned(),
        _ => format!("{}/oauth/token", api::VROID),
    };
    let mut form: Vec<(&str, &str)> = vec![("client_id", &client.id), ("client_secret", &client.secret)];
    form.extend_from_slice(fields);
    let answer = read_json(agent().post(&url).set("X-Api-Version", api::VROID_API_VERSION).send_form(&form))?;
    let access = answer["access_token"].as_str().ok_or("no access token in the answer")?.to_owned();
    let refresh = answer["refresh_token"].as_str().unwrap_or_default().to_owned();
    let lasts = answer["expires_in"].as_u64().unwrap_or(3600).saturating_sub(60);
    Ok(Tokens { access, refresh, until: Instant::now() + Duration::from_secs(lasts) })
}

/// Opens a web page in the browser.
pub fn open_link(url: &str) {
    if !(url.starts_with("https://") || url.starts_with("http://127.0.0.1")) {
        return;
    }
    // (Not through cmd: it would cut the address at its first "&".)
    let opened = if cfg!(windows) {
        std::process::Command::new("rundll32").args(["url.dll,FileProtocolHandler", url]).spawn()
    } else {
        std::process::Command::new("xdg-open").arg(url).spawn()
    };
    if let Err(e) = opened {
        warn!("Couldn't open {url}: {e}");
    }
}

fn random_state() -> String {
    use ring::rand::SecureRandom;
    let mut bytes = [0u8; 16];
    let _ = ring::rand::SystemRandom::new().fill(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// PKCE (RFC 7636): a random secret kept here, and its SHA-256 sent with
/// the sign-in page. VRoid Hub refuses sign-ins without it.
fn pkce() -> (String, String) {
    use ring::rand::SecureRandom;
    use sha2::Digest;
    let mut bytes = [0u8; 32];
    let _ = ring::rand::SystemRandom::new().fill(&mut bytes);
    let verifier = base64_url(&bytes);
    let challenge = base64_url(&sha2::Sha256::digest(verifier.as_bytes()));
    (verifier, challenge)
}

/// Base64url without padding, as PKCE wants it.
fn base64_url(data: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-_";
    let mut out = String::with_capacity(data.len() * 4 / 3 + 2);
    for chunk in data.chunks(3) {
        let n = (u32::from(chunk[0]) << 16) | (u32::from(*chunk.get(1).unwrap_or(&0)) << 8) | u32::from(*chunk.get(2).unwrap_or(&0));
        for i in 0..=chunk.len() {
            out.push(ABC[((n >> (18 - 6 * i)) & 63) as usize] as char);
        }
    }
    out
}

/// The sign-in: the site's page in the browser, then its code back at
/// `redirect(site)`, swapped for tokens. `Err(None)`: called off.
fn sign_in(site: Site, client: &Client, cancel: &std::sync::atomic::AtomicBool) -> Result<(Tokens, String), Option<String>> {
    let listener = std::net::TcpListener::bind(("127.0.0.1", PORT)).map_err(|e| {
        Some(format!("Snapera couldn't listen for the browser coming back (port {PORT} is busy: {e}). Close what's using it and try again."))
    })?;
    listener.set_nonblocking(true).map_err(|e| Some(e.to_string()))?;
    let state = random_state();
    let (verifier, challenge) = pkce();
    let redirect = redirect(site);
    let page = match site {
        Site::Sketchfab => format!(
            "{}?response_type=code&client_id={}&redirect_uri={}&state={state}&code_challenge={challenge}&code_challenge_method=S256",
            api::SKETCHFAB_AUTHORIZE,
            api::url_part(&client.id),
            api::url_part(&redirect)
        ),
        _ => format!(
            "{}/oauth/authorize?response_type=code&client_id={}&redirect_uri={}&scope=default&state={state}&code_challenge={challenge}&code_challenge_method=S256",
            api::VROID,
            api::url_part(&client.id),
            api::url_part(&redirect)
        ),
    };
    open_link(&page);
    let until = Instant::now() + Duration::from_secs(300);
    let code = loop {
        if cancel.load(std::sync::atomic::Ordering::Relaxed) {
            return Err(None);
        }
        if Instant::now() > until {
            return Err(Some("The sign-in wasn't finished in the browser within 5 minutes.".into()));
        }
        match listener.accept() {
            Ok((mut stream, _)) => {
                let _ = stream.set_nonblocking(false);
                let _ = stream.set_read_timeout(Some(Duration::from_secs(5)));
                let mut buf = [0u8; 4096];
                let n = stream.read(&mut buf).unwrap_or(0);
                let request = String::from_utf8_lossy(&buf[..n]);
                let target = request.split_whitespace().nth(1).unwrap_or_default().to_owned();
                let answer = callback(&target, &redirect, &state);
                let (title, text) = match &answer {
                    Some(Ok(_)) => ("Signed in", "You're signed in. You can close this tab and go back to Snapera."),
                    Some(Err(_)) => ("Not signed in", "The sign-in didn't go through. Go back to Snapera to see why."),
                    None => ("Snapera", "Waiting for the sign-in."),
                };
                let body = format!(
                    "<!doctype html><meta charset=utf-8><title>{title}</title><body style=\"font:16px system-ui;background:#111;color:#eee;display:grid;place-items:center;height:90vh\"><p>{text}</p>"
                );
                let _ = write!(
                    stream,
                    "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
                match answer {
                    Some(Ok(code)) => break code,
                    Some(Err(why)) => return Err(Some(why)),
                    None => {}
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(150)),
            Err(e) => return Err(Some(format!("The browser's answer couldn't be read: {e}"))),
        }
    };
    let tokens = token_request(site, client, &[("grant_type", "authorization_code"), ("code", &code), ("redirect_uri", &redirect), ("code_verifier", &verifier)])
        .map_err(|why| Some(format!("{} didn't finish the sign-in: {why}", site.name())))?;
    let agent = agent();
    let user = match site {
        Site::Sketchfab => read_json(agent.get(&format!("{}/me", api::SKETCHFAB_API)).set("Authorization", &format!("Bearer {}", tokens.access)).call())
            .map(|me| me["displayName"].as_str().or(me["username"].as_str()).unwrap_or_default().to_owned()),
        _ => read_json(vroid_get(&agent, &format!("{}/api/account", api::VROID), &tokens.access).call())
            .map(|me| me["data"]["user_detail"]["user"]["name"].as_str().unwrap_or_default().to_owned()),
    }
    .unwrap_or_default();
    Ok((tokens, user))
}

/// What the browser brought back to `target` (path and query): the code,
/// a refusal, or `None` for something else (a favicon, say).
fn callback(target: &str, redirect: &str, state: &str) -> Option<Result<String, String>> {
    let path = redirect.trim_start_matches("http://").split_once('/').map(|(_, p)| format!("/{p}"))?;
    let (at, query) = target.split_once('?').unwrap_or((target, ""));
    if at != path {
        return None;
    }
    let field = |name: &str| {
        query.split('&').find_map(|pair| pair.strip_prefix(name).and_then(|v| v.strip_prefix('='))).map(url_decode)
    };
    if let Some(error) = field("error") {
        let why = field("error_description").unwrap_or(error);
        return Some(Err(format!("The site said no: {why}")));
    }
    if field("state").as_deref() != Some(state) {
        return Some(Err("The sign-in came back without Snapera's check (try again)".into()));
    }
    field("code").filter(|c| !c.is_empty()).map(Ok)
}

fn url_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        match bytes[i] {
            b'+' => out.push(b' '),
            b'%' if i + 2 < bytes.len() => {
                match u8::from_str_radix(std::str::from_utf8(&bytes[i + 1..i + 3]).unwrap_or("zz"), 16) {
                    Ok(b) => {
                        out.push(b);
                        i += 2;
                    }
                    Err(_) => out.push(b'%'),
                }
            }
            b => out.push(b),
        }
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

/// The thumbnail threads: fetch, decode, shrink.
fn fetch_thumbs(rx: &Mutex<Receiver<String>>, state: &Mutex<State>) {
    let agent = agent();
    loop {
        let url = match rx.lock().map(|r| r.recv()) {
            Ok(Ok(url)) => url,
            _ => return,
        };
        let got = fetch(&agent, &url, None, &mut |_| {});
        if let Err(e) = &got {
            crate::log_line!("[browse] thumbnail {url}: {e}");
        }
        let most = if state.lock().is_ok_and(|s| s.big_pictures.contains(&url)) { 1024 } else { 256 };
        let picture = got.ok().and_then(|bytes| picture_within(&bytes, most));
        if let Some(picture) = picture
            && let Ok(mut s) = state.lock()
        {
            s.thumbs_ready.push((url, picture));
        }
    }
}

/// A picture made small enough for a tile (at most 256 across).
#[cfg(test)]
pub fn decode_picture(bytes: &[u8]) -> Option<Picture> {
    picture_within(bytes, 256)
}

/// A picture, shrunk to at most `most` across.
fn picture_within(bytes: &[u8], most: u32) -> Option<Picture> {
    let image = image::load_from_memory(bytes).ok()?;
    let image = if image.width() > most || image.height() > most {
        image.resize(most, most, image::imageops::FilterType::Triangle)
    } else {
        image
    };
    let rgba = image.to_rgba8();
    Some(Picture { size: [rgba.width() as usize, rgba.height() as usize], rgba: rgba.into_raw() })
}

/// Keeps sign-ins in the settings, and tells the library about downloads.
fn keep_and_tell(
    browse: Res<Browse>,
    mut settings: ResMut<AppSettings>,
    mut library: ResMut<crate::library::Library>,
    mut started: Local<bool>,
) {
    if !*started {
        *started = true;
        browse.know_accounts(&settings.browse);
    }
    let (to_keep, saved, not_avatars, worked) = {
        let mut s = browse.lock();
        if s.to_keep.is_empty() && s.saved.is_empty() && s.new_not_avatars.is_empty() && s.new_worked.is_empty() {
            return;
        }
        (std::mem::take(&mut s.to_keep), std::mem::take(&mut s.saved), std::mem::take(&mut s.new_not_avatars), std::mem::take(&mut s.new_worked))
    };
    for entry in worked {
        let kept = &mut settings.browse.worked;
        let name = worked_entry(&entry).0;
        kept.retain(|w| worked_entry(w).0 != name);
        kept.push(entry);
        if kept.len() > MOST_NOT_AVATARS {
            kept.remove(0);
        }
    }
    if !not_avatars.is_empty() {
        let kept = &mut settings.browse.not_avatars;
        kept.extend(not_avatars);
        if kept.len() > MOST_NOT_AVATARS {
            let extra = kept.len() - MOST_NOT_AVATARS;
            kept.drain(..extra);
        }
    }
    for (site, kept) in to_keep {
        if let Some(account) = settings.browse.account_mut(site) {
            account.refresh_token = kept.refresh_token;
            if !kept.user.is_empty() || account.refresh_token.is_empty() {
                account.user = kept.user;
            }
        }
    }
    if !saved.is_empty() {
        *library = crate::library::scan();
    }
}

pub struct BrowsePlugin;

impl Plugin for BrowsePlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<Browse>().add_systems(Update, keep_and_tell);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_search_doesnt_wait_for_the_last_one() {
        let browse = Browse::default();
        let one = |site: Site| Query { without: Query::default().sites().into_iter().filter(|s| *s != site).collect(), ..Default::default() };
        let (first, ..) = browse.begin_search(&one(Site::PolyPizza), false);
        // Another is asked for before that one is back.
        let (second, sites, _) = browse.begin_search(&one(Site::PolyHaven), false);
        assert_eq!(sites, [Site::PolyHaven]);
        browse.finish_search(first, Site::PolyPizza, Ok((Vec::new(), None)));
        assert!(browse.view().searching);
        browse.finish_search(second, Site::PolyHaven, Ok((Vec::new(), None)));
        assert!(!browse.view().searching);
    }

    #[test]
    fn pictures_no_longer_shown_are_let_go_and_can_come_again() {
        let browse = Browse::default();
        for url in ["a", "b"] {
            browse.want_picture(url);
        }
        browse.want_big_picture("a-big");
        browse.keep_pictures(|url| url == "b");
        let s = browse.lock();
        assert!(s.thumbs_asked.contains("b") && s.thumbs_asked.len() == 1 && s.big_pictures.is_empty());
    }

    /// With `SNAPERA_SI_TEST=<words>` and `SNAPERA_SI_OUT=<folder>` set:
    /// searches the Smithsonian for real and downloads the first found.
    #[test]
    fn fetches_from_the_smithsonian_when_asked() {
        let (Ok(words), Ok(out)) = (std::env::var("SNAPERA_SI_TEST"), std::env::var("SNAPERA_SI_OUT")) else { return };
        let agent = agent();
        let query = Query { text: words, ..Query::default() };
        let url = api::smithsonian_search(&query, 0);
        println!("asking {url}");
        let answer = read_json(agent.get(&url).call()).unwrap();
        let (items, total) = api::smithsonian_items(&answer);
        println!("{} of {total} found", items.len());
        for item in &items {
            let at = api::smithsonian_document(item).unwrap();
            let pictures = read_json(agent.get(&at).call()).map(|d| api::smithsonian_pictures(&d, &at));
            println!("  {} | {} | {:?}", item.name, item.id, pictures);
        }
        let first = items.first().expect("something found");
        let bytes = fetch(&agent, &first.id, None, &mut |_| {}).unwrap();
        println!("zip: {} bytes", bytes.len());
        let (folder, main) = smithsonian_unzip(&bytes, Path::new(&out), "si_test").unwrap();
        let gltf: Value = serde_json::from_slice(&std::fs::read(Path::new(&out).join(&folder).join(&main)).unwrap()).unwrap();
        let size = crate::library::model_size(&Path::new(&out).join(&folder).join(&main));
        println!("size as made: {size:?}, shown at {:?}", size.and_then(crate::library::sensible_scale));
        println!("unpacked {folder}/{main}: meshes {}, images {:?}, buffers {:?}, required {:?}", gltf["meshes"].as_array().map_or(0, Vec::len), gltf["images"], gltf["buffers"], gltf["extensionsRequired"]);
    }

    #[test]
    fn reads_what_the_browser_brings_back() {
        let r = redirect(Site::Sketchfab);
        assert_eq!(callback("/sketchfab?code=ab%2Fc&state=s1", &r, "s1"), Some(Ok("ab/c".into())));
        // RFC 7636 appendix B example.
        assert_eq!(base64_url(&[3, 236, 255, 224, 193]), "A-z_4ME");
        use sha2::Digest;
        let v = "dBjftJeZ4CVP-mB92K27uhbUJU1p1r_wW1gFWFOEjXk";
        assert_eq!(base64_url(&sha2::Sha256::digest(v.as_bytes())), "E9Melhoa2OwvFrEMTJguCHaoeK1t8URWbuGJSstw-cM");
        let (ver, ch) = pkce();
        assert_eq!((ver.len(), ch.len()), (43, 43));
        assert_eq!(callback("/favicon.ico", &r, "s1"), None);
        assert!(matches!(callback("/sketchfab?code=x&state=other", &r, "s1"), Some(Err(_))));
        assert_eq!(
            callback("/sketchfab?error=access_denied&error_description=User+said+no", &r, "s1"),
            Some(Err("The site said no: User said no".into()))
        );
        assert_eq!(callback("/vroidhub?code=x&state=s1", &r, "s1"), None);
        assert_eq!(url_decode("a%20b+c%zz"), "a b c%zz");
    }

    #[test]
    fn a_site_without_its_app_isnt_set_up() {
        let mut b = BrowseSettings::default();
        assert!(b.client(Site::PolyHaven).is_none());
        assert_eq!(b.client(Site::VroidHub).is_some(), !VROID_CLIENT_ID.is_empty());
        b.vroidhub.client_id = "mine".into();
        b.vroidhub.client_secret = "s".into();
        assert_eq!(b.client(Site::VroidHub).unwrap().id, "mine");
        // The tokens and secrets stay out of logs.
        b.vroidhub.refresh_token = "secret-token".into();
        let shown = format!("{b:?}");
        assert!(!shown.contains("secret-token") && !shown.contains("\"s\""), "{shown}");
    }

    pub(super) static POLY_HAVEN_STAND_IN: std::sync::OnceLock<String> = std::sync::OnceLock::new();

    /// A first Poly Haven search (its list not read yet) finishes, and the
    /// panel can look while it runs. (This froze 0.35.0.)
    #[test]
    fn a_first_poly_haven_search_finishes() {
        let server = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/assets?t=models", server.local_addr().unwrap());
        POLY_HAVEN_STAND_IN.set(url).unwrap();
        std::thread::spawn(move || {
            for stream in server.incoming().flatten().take(3) {
                let mut stream = stream;
                let mut buf = [0u8; 2048];
                let _ = stream.read(&mut buf);
                let body = r#"{"desk": {"name": "Desk", "categories": ["furniture"], "tags": [], "authors": {"A": "All"}, "download_count": 5}}"#;
                let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}", body.len());
            }
        });
        let browse = Browse::default();
        let query = Query { without: Site::ALL.into_iter().filter(|s| *s != Site::PolyHaven).collect(), ..Query::default() };
        browse.search(query, false, &BrowseSettings::default());
        let until = Instant::now() + Duration::from_secs(10);
        loop {
            let view = browse.view();
            if !view.searching && !view.items.is_empty() {
                assert_eq!(view.items[0].name, "Desk");
                break;
            }
            assert!(Instant::now() < until, "the search never finished: {:?}", view.notes);
            std::thread::sleep(Duration::from_millis(20));
        }
    }

    #[test]
    fn the_panel_never_waits_on_browse() {
        let browse = Browse::default();
        browse.lock().searched = true;
        assert!(browse.view().searched);
        // Busy (a thread holding the state): the last view, at once.
        let held = browse.state.lock().unwrap();
        let started = Instant::now();
        assert!(browse.view().searched);
        assert!(browse.take_pictures().is_empty());
        assert!(started.elapsed() < Duration::from_millis(100));
        drop(held);
    }

    #[test]
    fn problems_stay_apart_and_a_retry_clears_only_that_site() {
        let browse = Browse::default();
        let search = browse.lock().search;
        browse.lock().searching.extend([Site::PolyHaven, Site::PolyPizza]);
        browse.finish_search(search, Site::PolyHaven, Err("Poly Haven couldn't be reached.".into()));
        browse.finish_search(search, Site::PolyPizza, Ok((Vec::new(), None)));
        let view = browse.view();
        assert_eq!(view.problems, vec![(Site::PolyHaven, "Poly Haven couldn't be reached.".to_owned())]);
        assert_eq!(view.notes, vec![(Site::PolyPizza, "Nothing found".to_owned())]);
        // Trying again: the problem goes and that site is searching; the
        // other site is untouched, and the answer still counts.
        assert_eq!(browse.start_retry(Site::PolyHaven).0, search);
        let view = browse.view();
        assert!(view.problems.is_empty() && view.searching);
        assert_eq!(view.notes, vec![(Site::PolyPizza, "Nothing found".to_owned())]);
        browse.finish_search(search, Site::PolyHaven, Ok((Vec::new(), None)));
        assert!(!browse.view().searching);
    }

    #[test]
    fn remembers_what_worked_and_whether_with_a_face() {
        assert_eq!(worked_entry("sketchfab:abc|face"), ("sketchfab:abc".into(), true));
        assert_eq!(worked_entry("polypizza:x"), ("polypizza:x".into(), false));
        let browse = Browse::default();
        let settings = BrowseSettings { worked: vec!["sketchfab:abc|face".into()], ..Default::default() };
        browse.know_accounts(&settings);
        assert_eq!(browse.lock().worked.get("sketchfab:abc"), Some(&true));
    }

    #[test]
    fn makes_pictures_tile_sized() {
        let mut png = Vec::new();
        image::RgbaImage::new(600, 300)
            .write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)
            .unwrap();
        let p = decode_picture(&png).unwrap();
        assert_eq!(p.size, [256, 128]);
        assert_eq!(p.rgba.len(), 256 * 128 * 4);
        assert!(decode_picture(b"nope").is_none());
    }

    #[test]
    fn systems_have_no_conflicts() {
        crate::system_check::assert_valid(keep_and_tell);
    }
    #[test]
    fn a_busy_site_is_asked_again_and_said_plainly() {
        assert!(busy(504) && busy(503) && busy(502) && busy(500));
        assert!(!busy(404) && !busy(401) && !busy(429));
        let busy_answer: Result<(Vec<Item>, Option<String>), String> =
            Err("Sketchfab isn't answering right now (504: its own server is busy or down); try again in a little while".into());
        assert!(search_again(&busy_answer));
        assert!(!search_again(&Err("Sketchfab refused (404)".into())));
        assert!(!search_again(&Ok((Vec::new(), None))));
    }

}
