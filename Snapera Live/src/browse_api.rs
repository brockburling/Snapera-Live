//! What Browse asks each site and how it reads the answers: Poly Haven
//! (free props, no account), Sketchfab (props; downloads need a Sketchfab
//! sign-in) and VRoid Hub (avatars; everything needs a VRoid Hub sign-in).
//! Only building addresses and reading JSON here; the asking is in
//! `browse`.

use serde_json::Value;

/// Where something comes from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, PartialOrd, Ord, serde::Serialize, serde::Deserialize)]
pub enum Site {
    PolyHaven,
    PolyPizza,
    OpenAvatars,
    Sketchfab,
    VroidHub,
    Smithsonian,
}

impl Site {
    /// The kind of file a download from it is.
    pub fn file_kind(self) -> &'static str {
        match self {
            Self::PolyHaven | Self::Sketchfab | Self::Smithsonian => "glTF",
            Self::PolyPizza => "GLB",
            Self::OpenAvatars | Self::VroidHub => "VRM",
        }
    }

    pub const ALL: [Site; 6] = [Site::PolyHaven, Site::PolyPizza, Site::OpenAvatars, Site::Sketchfab, Site::VroidHub, Site::Smithsonian];

    pub fn name(self) -> &'static str {
        match self {
            Site::PolyHaven => "Poly Haven",
            Site::PolyPizza => "Poly Pizza",
            Site::OpenAvatars => "Open Source Avatars",
            Site::Sketchfab => "Sketchfab",
            Site::VroidHub => "VRoid Hub",
            Site::Smithsonian => "Smithsonian",
        }
    }

    /// Whether the site has the kind of thing asked for.
    /// Sites with nothing to sell, and no account to sign in to.
    pub fn free_only(self) -> bool {
        matches!(self, Site::PolyHaven | Site::PolyPizza | Site::OpenAvatars | Site::Smithsonian)
    }

    pub fn has(self, kind: Option<Kind>) -> bool {
        match (self, kind) {
            (_, None) => true,
            (Site::VroidHub | Site::OpenAvatars, Some(k)) => k == Kind::Avatar,
            // Rigged characters, made into VRM when downloaded.
            (Site::PolyPizza | Site::Sketchfab, Some(_)) => true,
            (Site::PolyHaven | Site::Smithsonian, Some(k)) => k == Kind::Prop,
        }
    }

    /// Its avatars are rigged characters, made into VRM on download (and
    /// they may have no face expressions).
    pub fn converts(self) -> bool {
        matches!(self, Site::PolyPizza | Site::Sketchfab)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    Avatar,
    Prop,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum Price {
    Any,
    /// To start with: everything shown can be downloaded here.
    #[default]
    Free,
    Paid,
}

/// Kinds of prop, as each site files them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
pub enum PropKind {
    #[default]
    Any,
    Furniture,
    Tech,
    Plants,
    Food,
    Decor,
    Music,
    Clothes,
    Animals,
}

impl PropKind {
    pub const ALL: [PropKind; 9] = [
        PropKind::Any,
        PropKind::Furniture,
        PropKind::Tech,
        PropKind::Plants,
        PropKind::Food,
        PropKind::Decor,
        PropKind::Music,
        PropKind::Clothes,
        PropKind::Animals,
    ];

    pub fn name(self) -> &'static str {
        match self {
            PropKind::Any => "Any kind",
            PropKind::Furniture => "Furniture",
            PropKind::Tech => "Tech & gadgets",
            PropKind::Plants => "Plants",
            PropKind::Food => "Food & drink",
            PropKind::Decor => "Decor & lights",
            PropKind::Music => "Music",
            PropKind::Clothes => "Clothes & accessories",
            PropKind::Animals => "Animals & pets",
        }
    }

    /// Sketchfab's category.
    fn sketchfab(self) -> Option<&'static str> {
        Some(match self {
            PropKind::Any => return None,
            PropKind::Furniture => "furniture-home",
            PropKind::Tech => "electronics-gadgets",
            PropKind::Plants => "nature-plants",
            PropKind::Food => "food-drink",
            PropKind::Decor => "art-abstract",
            PropKind::Music => "music",
            PropKind::Clothes => "fashion-style",
            PropKind::Animals => "animals-pets",
        })
    }

    /// What to search Poly Pizza for when nothing is typed (it has no
    /// categories to ask for).
    fn poly_pizza(self) -> Option<&'static str> {
        Some(match self {
            PropKind::Any => return None,
            PropKind::Furniture => "furniture",
            PropKind::Tech => "computer",
            PropKind::Plants => "plant",
            PropKind::Food => "food",
            PropKind::Decor => "lamp",
            PropKind::Music => "guitar",
            PropKind::Clothes => "hat",
            PropKind::Animals => "animal",
        })
    }

    /// Poly Haven's categories (any of them).
    fn poly_haven(self) -> &'static [&'static str] {
        match self {
            PropKind::Any => &[],
            PropKind::Furniture => &["furniture", "seating", "table", "shelves", "bed"],
            PropKind::Tech => &["electronics", "appliances", "office"],
            PropKind::Plants => &["plants", "potted plants", "flowers", "succulent"],
            PropKind::Food => &["food", "dishes"],
            PropKind::Decor => &["decorative", "vases", "wall decoration", "lighting"],
            PropKind::Music => &["instrument"],
            PropKind::Clothes => &[],
            PropKind::Animals => &["creature"],
        }
    }
}

/// A search.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct Query {
    pub text: String,
    /// Sites left out of the search (none: all of them are asked).
    pub without: Vec<Site>,
    pub kind: Option<Kind>,
    pub price: Price,
    pub prop_kind: PropKind,
    /// Avatars: only those with face expressions (VRM avatars), not rigged
    /// characters that may have none.
    pub face_only: bool,
    /// Sketchfab avatars: every character tagged "rigged", not only those
    /// tagged as made for avatars (see `SKETCHFAB_AVATAR_TAGS`).
    pub sketchfab_all: bool,
    /// Sketchfab avatars: only those with an animation.
    pub sketchfab_animated: bool,
    /// With `face_only`: show the ones known to have no face all the same.
    pub show_faceless: bool,
}

impl Query {
    /// The sites this search asks.
    pub fn sites(&self) -> Vec<Site> {
        Site::ALL
            .into_iter()
            .filter(|s| !self.without.contains(s) && s.has(self.kind))
            // (With faces only: Sketchfab is asked for its characters tagged
            // as having them; Poly Pizza's have none.)
            .filter(|s| !(self.face_only && self.kind == Some(Kind::Avatar) && s.converts() && *s != Site::Sketchfab))
            // (These are free only.)
            .filter(|s| !(s.free_only() && self.price == Price::Paid))
            .collect()
    }
}

/// One thing found.
#[derive(Clone, Debug, PartialEq)]
pub struct Item {
    pub site: Site,
    pub id: String,
    pub name: String,
    pub author: String,
    pub kind: Kind,
    /// Can be downloaded here (free); otherwise it's bought or got on its
    /// page.
    pub free: bool,
    /// Sold (on the site, or on BOOTH for VRoid Hub models).
    pub paid: bool,
    pub license: String,
    pub thumb: String,
    /// A bigger picture for the preview, where the site has one.
    pub big: String,
    pub page: String,
    /// Where to buy it, if somewhere else than its page.
    pub shop: Option<String>,
    /// Download size in bytes, if known.
    pub size: Option<u64>,
}

/// More of the same search, from where the last page ended.
#[derive(Clone, Debug, PartialEq, Default)]
pub struct More {
    pub sketchfab: Option<String>,
    pub vroid: Option<String>,
    /// The next Poly Pizza page (0 before the first search).
    pub poly_pizza: usize,
    /// How many of the Smithsonian's were taken.
    pub smithsonian: usize,

    /// How many of Poly Haven's (all read at once) have been shown.
    pub poly_haven: usize,
    /// The same for Open Source Avatars.
    pub open_avatars: usize,
}

pub const PAGE: usize = 24;

fn text(v: &Value) -> String {
    v.as_str().unwrap_or_default().to_owned()
}

/// Whether `text` (what was typed) matches, word by word.
fn matches(words: &str, haystack: &[&str]) -> bool {
    let hay = haystack.join(" ").to_lowercase();
    words.split_whitespace().all(|w| hay.contains(&w.to_lowercase()))
}

// -- Poly Haven -------------------------------------------------------------

pub const POLY_HAVEN_LIST: &str = "https://api.polyhaven.com/assets?t=models";

pub fn poly_haven_files(id: &str) -> String {
    format!("https://api.polyhaven.com/files/{id}")
}

/// Poly Haven's models (all of them, in one answer) that fit the search,
/// most downloaded first.
pub fn poly_haven_items(all: &Value, query: &Query) -> Vec<Item> {
    let Some(map) = all.as_object() else {
        return Vec::new();
    };
    let wanted = query.prop_kind.poly_haven();
    let mut found: Vec<(u64, Item)> = map
        .iter()
        .filter_map(|(id, a)| {
            let name = text(&a["name"]);
            let categories: Vec<&str> = a["categories"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            let tags: Vec<&str> = a["tags"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
            if query.prop_kind != PropKind::Any && !categories.iter().any(|c| wanted.contains(c)) {
                return None;
            }
            let mut hay = vec![name.as_str(), id.as_str()];
            hay.extend(&categories);
            hay.extend(&tags);
            if !matches(&query.text, &hay) {
                return None;
            }
            let author = a["authors"].as_object().map(|m| m.keys().cloned().collect::<Vec<_>>().join(", ")).unwrap_or_default();
            Some((
                a["download_count"].as_u64().unwrap_or(0),
                Item {
                    site: Site::PolyHaven,
                    id: id.clone(),
                    name,
                    author,
                    kind: Kind::Prop,
                    free: true,
                    paid: false,
                    license: "CC0 (free for any use)".into(),
                    thumb: format!("https://cdn.polyhaven.com/asset_img/thumbs/{id}.png?width=256&height=256"),
                    big: format!("https://cdn.polyhaven.com/asset_img/thumbs/{id}.png?width=1024&height=1024"),
                    page: format!("https://polyhaven.com/a/{id}"),
                    shop: None,
                    size: None,
                },
            ))
        })
        .collect();
    found.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| a.1.name.cmp(&b.1.name)));
    found.into_iter().map(|(_, item)| item).collect()
}

/// The files of a Poly Haven model at the lightest size: the `.gltf` file
/// and those it needs, each as (path beside the `.gltf`, address, size).
pub fn poly_haven_download(files: &Value) -> Option<Vec<(String, String, u64)>> {
    let sizes = files["gltf"].as_object()?;
    // Lightest first: a prop on a stream doesn't need 8k textures.
    let size = ["1k", "2k", "4k"].into_iter().find(|s| sizes.contains_key(*s))?;
    let main = &sizes[size]["gltf"];
    let url = text(&main["url"]);
    let name = url.rsplit('/').next()?.to_owned();
    let mut out = vec![(name, url, main["size"].as_u64().unwrap_or(0))];
    for (path, part) in main["include"].as_object().into_iter().flatten() {
        // (Only plain paths below the model's folder.)
        if path.contains("..") || path.starts_with('/') || path.contains('\\') {
            return None;
        }
        out.push((path.clone(), text(&part["url"]), part["size"].as_u64().unwrap_or(0)));
    }
    Some(out)
}

// -- Sketchfab --------------------------------------------------------------

pub const SKETCHFAB_API: &str = "https://api.sketchfab.com/v3";
pub const SKETCHFAB_AUTHORIZE: &str = "https://sketchfab.com/oauth2/authorize/";
pub const SKETCHFAB_TOKEN: &str = "https://sketchfab.com/oauth2/token/";

/// The tags that mean a Sketchfab character was made to be worn as an
/// avatar or rigged the standard way: a whole human skeleton, nearly
/// always. (Seen in its results, December 2026: "rigged" alone brings
/// statues with one bone, creatures and props; "humanoid" brings heads and
/// trees.)
pub const SKETCHFAB_AVATAR_TAGS: [&str; 5] = ["mixamo", "vrchat", "vrm", "vroid", "mmd"];

/// The tags that say a Sketchfab character's face can move: tagged for
/// its face shapes by name. ("vrchat", "vrm" and "vroid" were among
/// them and brought too many without: December 2026.) A promise by its maker, not a
/// check: what a character has is only known once it's downloaded.
pub const SKETCHFAB_FACE_TAGS: [&str; 5] = ["blendshapes", "shapekeys", "arkit", "visemes", "facial-rig"];

/// Sketchfab searches for the query: free (downloadable) and/or for sale.
/// For avatars one search per tag (the search takes one tag at a time);
/// their answers are put together, and they page together.
pub fn sketchfab_searches(query: &Query, cursor: Option<&str>) -> Vec<String> {
    let start = format!("{SKETCHFAB_API}/search?type=models&count={PAGE}&q={}", url_part(&query.text));
    let mut bases = Vec::new();
    if query.kind == Some(Kind::Avatar) {
        // Only models their makers tagged: the search has no filter of
        // its own for a skeleton (a `rigged` parameter is ignored), and
        // without one most characters are statues.
        let tags: &[&str] = if query.face_only {
            &SKETCHFAB_FACE_TAGS
        } else if query.sketchfab_all {
            &["rigged"]
        } else {
            &SKETCHFAB_AVATAR_TAGS
        };
        for tag in tags {
            let animated = if query.sketchfab_animated { "&animated=true" } else { "" };
            bases.push(format!("{start}&tags={tag}&categories=characters-creatures{animated}"));
        }
    } else if let Some(category) = query.prop_kind.sketchfab() {
        bases.push(format!("{start}&categories={category}"));
    } else {
        bases.push(start);
    }
    let mut out = Vec::new();
    for mut base in bases {
        if let Some(cursor) = cursor {
            base.push_str(&format!("&cursor={}", url_part(cursor)));
        }
        if query.price != Price::Paid {
            out.push(format!("{base}&downloadable=true&archives_flavours=false"));
        }
        if query.price != Price::Free {
            out.push(format!("{base}&purchasable=true"));
        }
    }
    out
}

/// Sketchfab's search answer: the models, and the cursor for more.
/// Whether a Sketchfab model tagged "rigged" looks like a person, going by
/// the words of its name and tags. "Rigged" covers fish, wolves and
/// dragons too, and those can't be avatars: a model with an animal's or
/// creature's word and no person's word is left out. Anything unclear is
/// kept (it's only known for sure once it's downloaded).
pub fn sketchfab_person(model: &Value) -> bool {
    const PERSON: [&str; 44] = [
        "human", "humanoid", "man", "woman", "girl", "boy", "guy", "person", "people", "male", "female", "lady", "kid", "child",
        "anime", "mixamo", "vrchat", "vrm", "vroid", "avatar", "biped", "character", "soldier", "knight", "warrior", "hero", "npc",
        "ninja", "samurai", "wizard", "witch", "pirate", "astronaut", "elf", "zombie", "player", "skin", "fortnite", "roblox",
        "minecraft", "chibi", "waifu", "vtuber", "metahuman",
    ];
    const CREATURE: [&str; 52] = [
        "fish", "wolf", "dog", "cat", "horse", "dragon", "creature", "monster", "dinosaur", "dino", "spider", "bird", "animal",
        "quadruped", "snake", "insect", "shark", "bear", "lion", "tiger", "deer", "rabbit", "cow", "pig", "crab", "bug", "beast",
        "pokemon", "pet", "whale", "frog", "lizard", "turtle", "bat", "rat", "mouse", "ant", "bee", "worm", "octopus", "squid",
        "pony", "fox", "goat", "sheep", "chicken", "duck", "eagle", "owl", "vehicle", "car", "weapon",
    ];
    let mut words: Vec<String> = Vec::new();
    let mut add = |text: &str| {
        words.extend(text.to_lowercase().split(|c: char| !c.is_ascii_alphanumeric()).filter(|w| !w.is_empty()).map(str::to_owned));
    };
    add(model["name"].as_str().unwrap_or(""));
    for tag in model["tags"].as_array().into_iter().flatten() {
        add(tag["slug"].as_str().or(tag["name"].as_str()).unwrap_or(""));
    }
    let any = |list: &[&str]| words.iter().any(|w| list.contains(&w.as_str()));
    any(&PERSON) || !any(&CREATURE)
}

/// `avatars`: only what looks like a person (see `sketchfab_person`).
pub fn sketchfab_items(answer: &Value, paid: bool, avatars: bool) -> (Vec<Item>, Option<String>) {
    let items = answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = text(&m["uid"]);
            if id.is_empty() || (avatars && !sketchfab_person(m)) {
                return None;
            }
            // The smallest picture at least 200 wide.
            let mut pictures: Vec<(u64, String)> = m["thumbnails"]["images"]
                .as_array()
                .into_iter()
                .flatten()
                .map(|i| (i["width"].as_u64().unwrap_or(0), text(&i["url"])))
                .collect();
            pictures.sort();
            let thumb = pictures.iter().find(|(w, _)| *w >= 200).or(pictures.last()).map(|(_, u)| u.clone()).unwrap_or_default();
            // And for the preview, the smallest at least 700 wide (else the
            // biggest there is), if that's another one.
            let big = pictures.iter().find(|(w, _)| *w >= 700).or(pictures.last()).map(|(_, u)| u.clone()).filter(|u| *u != thumb).unwrap_or_default();
            let downloadable = m["isDownloadable"].as_bool().unwrap_or(false);
            // Asked for what's sold: Sketchfab's search no longer tells
            // (it answers with everything), so each is told by its
            // license. Only a store license is for sale; one that can be
            // downloaded is free, and the rest can only be looked at.
            let sold = matches!(m["license"]["label"].as_str(), Some("Standard" | "Editorial"));
            if paid && (downloadable || !sold) {
                return None;
            }
            Some(Item {
                site: Site::Sketchfab,
                name: text(&m["name"]),
                author: text(&m["user"]["displayName"]),
                kind: Kind::Prop,
                free: downloadable && !paid,
                paid,
                license: text(&m["license"]["label"]),
                thumb,
                big,
                page: text(&m["viewerUrl"]),
                // What Sketchfab sold is sold on Fab now (its store moved
                // there): found there by its name.
                shop: paid.then(|| format!("https://www.fab.com/search?q={}", url_part(&text(&m["name"])))),
                size: m["archives"]["glb"]["size"].as_u64(),
                id,
            })
        })
        .collect();
    let next = answer["cursors"]["next"].as_str().map(str::to_owned);
    (items, next)
}

/// Where Sketchfab's download answer has the model as one `.glb` file.
pub fn sketchfab_glb(answer: &Value) -> Option<(String, u64)> {
    let glb = &answer["glb"];
    let url = glb["url"].as_str()?;
    Some((url.to_owned(), glb["size"].as_u64().unwrap_or(0)))
}

// -- Poly Pizza -------------------------------------------------------------

pub const POLY_PIZZA_API: &str = "https://api.poly.pizza/v1";

/// A Poly Pizza search, `page` counted from 0. It has no "popular" list,
/// so with nothing typed it searches the kind of prop, or furniture. Every
/// answer is a `.glb`.
pub fn poly_pizza_search(query: &Query, page: usize) -> String {
    let words = query.text.trim();
    let words = if !words.is_empty() {
        words
    } else if query.kind == Some(Kind::Avatar) {
        "character"
    } else {
        query.prop_kind.poly_pizza().unwrap_or("furniture")
    };
    format!("{POLY_PIZZA_API}/search/{}?Limit={PAGE}&Page={page}", url_part(words))
}

/// Poly Pizza's answer to page `page`: the models with a `.glb` download,
/// and the next page if there is one.
pub fn poly_pizza_items(answer: &Value, page: usize, kind: Kind) -> (Vec<Item>, Option<usize>) {
    let items = answer["results"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = text(&m["ID"]);
            let download = text(&m["Download"]);
            if kind == Kind::Avatar && m["Animated"].as_bool() != Some(true) {
                return None;
            }
            if id.is_empty() || !download.to_lowercase().split('?').next().unwrap_or_default().ends_with(".glb") {
                return None;
            }
            let license = [&m["Licence"], &m["License"]].into_iter().map(text).find(|l| !l.is_empty()).unwrap_or_else(|| "See its page".into());
            Some(Item {
                site: Site::PolyPizza,
                name: text(&m["Title"]),
                author: text(&m["Creator"]["Username"]),
                kind,
                free: true,
                paid: false,
                license,
                thumb: text(&m["Thumbnail"]),
                big: String::new(),
                page: format!("https://poly.pizza/m/{id}"),
                shop: None,
                size: None,
                id,
            })
        })
        .collect();
    let total = answer["total"].as_u64().unwrap_or(0) as usize;
    let next = ((page + 1) * PAGE < total).then_some(page + 1);
    (items, next)
}

// -- Smithsonian -------------------------------------------------------------

/// The Smithsonian's 3D scans (3d.si.edu): museum objects, free for any
/// use (its Open Access, CC0), no account. Its files' search gives each
/// object in several makes; the one taken is the plain glTF in a zip (the
/// `.glb` ones are packed in a way Snapera can't read).
pub const SMITHSONIAN_API: &str = "https://3d-api.si.edu";

/// How many it's asked for at a time (each one's picture is another ask).
pub const SMITHSONIAN_PAGE: usize = 12;

/// A search of it from the `from`th found. It has no "popular" list, so
/// with nothing typed it searches the kind of prop, or sculptures.
pub fn smithsonian_search(query: &Query, from: usize) -> String {
    let words = query.text.trim();
    let words = if !words.is_empty() {
        words
    } else {
        match query.prop_kind {
            // (Everything it has.)
            PropKind::Any => "*",
            PropKind::Decor => "sculpture",
            PropKind::Furniture => "chair",
            PropKind::Tech => "machine",
            PropKind::Plants => "orchid",
            PropKind::Food => "bowl",
            PropKind::Music => "instrument",
            PropKind::Clothes => "hat",
            PropKind::Animals => "skull",
        }
    };
    format!("{SMITHSONIAN_API}/api/v1.0/content/file/search?q={}&file_type=zip&model_type=gltf&start={from}&rows={SMITHSONIAN_PAGE}", url_part(words))
}

/// Its answer: the objects with a glTF zip (the item's `id` is the zip's
/// address; its picture is found after, see `smithsonian_picture`), and
/// how many there are in all.
pub fn smithsonian_items(answer: &Value) -> (Vec<Item>, usize) {
    let mut items: Vec<Item> = Vec::new();
    for row in answer["rows"].as_array().into_iter().flatten() {
        let content = &row["content"];
        let (zip, package) = (text(&content["uri"]), text(&content["model_url"]));
        if !zip.starts_with("https://") || !zip.to_lowercase().ends_with(".zip") || package.is_empty() {
            continue;
        }
        let page = format!("{SMITHSONIAN_API}/voyager/{package}");
        // (One object can have more than one zip: the first is taken.)
        if items.iter().any(|i| i.page == page) {
            continue;
        }
        items.push(Item {
            site: Site::Smithsonian,
            name: text(&row["title"]),
            author: "Smithsonian Institution".into(),
            kind: Kind::Prop,
            free: true,
            paid: false,
            license: "CC0 (Smithsonian Open Access)".into(),
            thumb: String::new(),
            big: String::new(),
            page,
            shop: None,
            size: None,
            id: zip,
        });
    }
    (items, answer["rowCount"].as_u64().unwrap_or(0) as usize)
}

/// Where an object's own description is (it names its pictures).
pub fn smithsonian_document(item: &Item) -> Option<String> {
    let package = item.page.rsplit('/').next().filter(|p| p.starts_with("3d_package"))?;
    Some(format!("{SMITHSONIAN_API}/content/document/{package}/document.json"))
}

/// The object's pictures in its description: a small one for its tile
/// and a bigger one for the preview. Most descriptions list them under
/// `metas` (with a width); a few as `Image2D` versions of the model.
pub fn smithsonian_pictures(document: &Value, at: &str) -> (String, String) {
    let folder = at.rsplit_once('/').map_or(at, |(f, _)| f);
    let named = |a: &Value, size: &str| {
        let uri = a["uri"].as_str().filter(|u| !u.contains("..") && !u.contains("://"))?;
        Some((a[size].as_u64().unwrap_or(0), format!("{folder}/{uri}")))
    };
    let mut found: Vec<(u64, String)> = document["models"]
        .as_array()
        .into_iter()
        .flatten()
        .flat_map(|m| m["derivatives"].as_array().into_iter().flatten())
        .filter(|d| d["usage"].as_str() == Some("Image2D"))
        .flat_map(|d| d["assets"].as_array().into_iter().flatten())
        .filter_map(|a| named(a, "imageSize"))
        .collect();
    found.extend(
        document["metas"].as_array().into_iter().flatten().flat_map(|m| m["images"].as_array().into_iter().flatten()).filter_map(|a| named(a, "width")),
    );
    found.sort();
    let pick = |least: u64| found.iter().find(|(size, _)| *size >= least).or(found.last()).map(|(_, u)| u.clone()).unwrap_or_default();
    let (thumb, big) = (pick(300), pick(1000));
    (thumb.clone(), if big == thumb { String::new() } else { big })
}

// -- Open Source Avatars -----------------------------------------------------

/// Open Source Avatars (opensourceavatars.com, by ToxSam): free VRM avatars,
/// listed on GitHub: its collections, then each collection's avatars.
pub const OPEN_AVATARS_DATA: &str = "https://raw.githubusercontent.com/ToxSam/open-source-avatars/main/data";
pub const OPEN_AVATARS_PAGE: &str = "https://www.opensourceavatars.com/en/gallery";

/// A collection: its list's file (under the data folder), name, maker and
/// license.
#[derive(Clone, Debug, PartialEq)]
pub struct Collection {
    pub file: String,
    pub name: String,
    pub maker: String,
    pub license: String,
}

/// The public collections in `projects.json`.
pub fn open_avatar_collections(projects: &Value) -> Vec<Collection> {
    projects
        .as_array()
        .into_iter()
        .flatten()
        .filter(|p| p["is_public"].as_bool() != Some(false))
        .filter_map(|p| {
            let file = text(&p["avatar_data_file"]);
            (!file.is_empty() && !file.contains("..")).then(|| Collection {
                file,
                name: text(&p["name"]),
                maker: text(&p["creator_id"]).replace(['-', '_'], " "),
                license: text(&p["license"]),
            })
        })
        .collect()
}

/// The IPFS gateway Open Source Avatars' files are fetched through. The
/// ones its collections name (dweb.link, w3s.link, ipfs.io, nftstorage.link)
/// answer "too many requests" (429) to everyone since 2026. Filebase serves
/// many at once and fast (40 thumbnails, 8 at a time, in 7 s; checked
/// 2026-11-28); Pinata (`IPFS_BACKUP`) works but only one at a time, about
/// 5 s each, and is tried when Filebase fails.
pub const IPFS_GATEWAY: &str = "https://ipfs.filebase.io/ipfs/";
pub const IPFS_BACKUP: &str = "https://gateway.pinata.cloud/ipfs/";

/// An IPFS address (`…/ipfs/<cid>/<path>` or `https://<cid>.ipfs.<host>/…`)
/// through [`IPFS_GATEWAY`]; anything else unchanged.
pub fn through_gateway(url: &str) -> String {
    if url.starts_with(IPFS_GATEWAY) {
        return url.to_owned();
    }
    if let Some((_, path)) = url.split_once("/ipfs/") {
        // (A subdomain gateway may repeat the CID after /ipfs/.)
        if let Some(host) = url.strip_prefix("https://").and_then(|r| r.split('/').next())
            && let Some((cid, _)) = host.split_once(".ipfs.")
        {
            let rest = path.strip_prefix(cid).map_or(path, |r| r.trim_start_matches('/'));
            return format!("{IPFS_GATEWAY}{cid}/{rest}");
        }
        return format!("{IPFS_GATEWAY}{path}");
    }
    if let Some(rest) = url.strip_prefix("https://")
        && let Some((host, path)) = rest.split_once('/')
        && let Some((cid, _)) = host.split_once(".ipfs.")
    {
        return format!("{IPFS_GATEWAY}{cid}/{path}");
    }
    url.to_owned()
}

/// A collection's avatars: public, finished, VRM, with a file. The item's
/// `id` is the file's address (it's what's downloaded).
pub fn open_avatar_items(list: &Value, collection: &Collection) -> Vec<Item> {
    list.as_array()
        .into_iter()
        .flatten()
        .filter(|a| a["is_public"].as_bool() != Some(false) && a["is_draft"].as_bool() != Some(true))
        .filter(|a| text(&a["format"]).eq_ignore_ascii_case("vrm"))
        .filter_map(|a| {
            let file = text(&a["model_file_url"]);
            file.starts_with("https://").then(|| Item {
                site: Site::OpenAvatars,
                name: text(&a["name"]),
                author: format!("{} ({})", collection.maker, collection.name),
                kind: Kind::Avatar,
                free: true,
                paid: false,
                license: if collection.license.is_empty() { "See its page".into() } else { collection.license.clone() },
                thumb: through_gateway(&text(&a["thumbnail_url"])),
                big: String::new(),
                page: OPEN_AVATARS_PAGE.into(),
                shop: None,
                size: None,
                id: file,
            })
        })
        .collect()
}

/// All collections' avatars, taken in turn (a collection of thousands
/// doesn't bury the rest).
pub fn mix(lists: Vec<Vec<Item>>) -> Vec<Item> {
    let longest = lists.iter().map(Vec::len).max().unwrap_or(0);
    let mut out = Vec::with_capacity(lists.iter().map(Vec::len).sum());
    for i in 0..longest {
        for list in &lists {
            if let Some(item) = list.get(i) {
                out.push(item.clone());
            }
        }
    }
    out
}

/// The avatars matching what's typed (name, maker or collection).
pub fn open_avatars_found<'a>(all: &'a [Item], query: &Query) -> Vec<&'a Item> {
    let words: Vec<String> = query.text.split_whitespace().map(str::to_lowercase).collect();
    all.iter()
        .filter(|item| {
            let hay = format!("{} {}", item.name, item.author).to_lowercase();
            words.iter().all(|w| hay.contains(w.as_str()))
        })
        .collect()
}

// -- VRoid Hub --------------------------------------------------------------

pub const VROID: &str = "https://hub.vroid.com";
pub const VROID_API_VERSION: &str = "11";

/// A VRoid Hub search (or, with nothing typed, its staff picks).
pub fn vroid_search(query: &Query, max_id: Option<&str>) -> String {
    let mut url = if query.text.trim().is_empty() {
        format!("{VROID}/api/staff_picks?count={PAGE}")
    } else {
        format!("{VROID}/api/search/character_models?count={PAGE}&keyword={}", url_part(&query.text))
    };
    if let Some(max_id) = max_id {
        url.push_str(&format!("&max_id={}", url_part(max_id)));
    }
    url
}

/// The license of a VRoid Hub model, shortly.
fn vroid_license(l: &Value) -> String {
    let yes = |v: &Value| matches!(v.as_str(), Some("allow" | "allowModification" | "allowModificationRedistribution" | "default"));
    if l.is_null() {
        return "See its page".into();
    }
    let commercial = yes(&l["personal_commercial_use"]) || l["personal_commercial_use"].as_str() == Some("nonprofit");
    let credit = !matches!(l["credit"].as_str(), Some("unnecessary"));
    format!(
        "Streaming for money: {} · Credit: {}",
        if commercial { "allowed" } else { "check page" },
        if credit { "needed" } else { "not needed" }
    )
}

/// VRoid Hub's answer: the avatars, and the id to ask for more from.
pub fn vroid_items(answer: &Value, query: &Query) -> (Vec<Item>, Option<String>) {
    let items: Vec<Item> = answer["data"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|m| {
            let id = text(&m["id"]);
            if id.is_empty() || m["is_private"].as_bool() == Some(true) {
                return None;
            }
            let character = &m["character"];
            let name = m["name"].as_str().filter(|n| !n.is_empty()).map_or_else(|| text(&character["name"]), str::to_owned);
            let booth = m["character_model_booth_items"].as_array().and_then(|a| a.first()).and_then(|b| b["booth_item_id"].as_u64());
            let free = m["is_downloadable"].as_bool().unwrap_or(false);
            let item = Item {
                site: Site::VroidHub,
                name,
                author: text(&character["user"]["name"]),
                kind: Kind::Avatar,
                free,
                paid: booth.is_some(),
                license: vroid_license(&m["license"]),
                thumb: text(&m["portrait_image"]["sq300"]["url"]),
                big: String::new(),
                page: format!("{VROID}/en/characters/{}/models/{id}", text(&character["id"])),
                shop: booth.map(|b| format!("https://booth.pm/en/items/{b}")),
                size: None,
                id,
            };
            let keep = match query.price {
                Price::Any => item.free || item.paid,
                Price::Free => item.free,
                Price::Paid => item.paid,
            };
            keep.then_some(item)
        })
        .collect();
    let next = answer["_links"]["next"]["href"]
        .as_str()
        .and_then(|href| href.split(['?', '&']).find_map(|p| p.strip_prefix("max_id=")))
        .map(str::to_owned);
    (items, next)
}

pub fn url_part(text: &str) -> String {
    let mut out = String::new();
    for b in text.bytes() {
        match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => out.push(b as char),
            _ => out.push_str(&format!("%{b:02X}")),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn query(text: &str) -> Query {
        Query { text: text.into(), price: Price::Any, ..Query::default() }
    }

    #[test]
    fn rigged_creatures_arent_offered_as_avatars() {
        let model = |name: &str, tags: &[&str]| json!({ "name": name, "tags": tags.iter().map(|t| json!({ "slug": t })).collect::<Vec<_>>() });
        // (Names and tags as Sketchfab's search gave them.)
        assert!(!sketchfab_person(&model("Creature | Toxic Water | Fizzar (Rigged)", &["fish", "pokemon", "rig", "creature", "rigged"])));
        assert!(!sketchfab_person(&model("WolfGoat:Vischal", &["3d", "wolf", "rigged"])));
        assert!(sketchfab_person(&model("Low Poly Human Riged", &["fbx", "blender", "lowpoly", "human", "rigged"])));
        assert!(sketchfab_person(&model("Rigged Human Raphtalia", &["human", "anime", "rigged"])));
        // Nothing either way: kept. A person's word wins over a creature's.
        assert!(sketchfab_person(&model("Guy With A Tophat No Pants", &["pants", "rigged"])));
        assert!(sketchfab_person(&model("Quillbot Rigged for Animation", &["robot", "rigged"])));
        assert!(sketchfab_person(&model("Cat Woman", &["cat", "woman", "rigged"])));
        let answer = json!({ "results": [
            { "uid": "a", "name": "Wolf", "tags": [{ "slug": "wolf" }] },
            { "uid": "b", "name": "Knight", "tags": [{ "slug": "rigged" }] },
        ] });
        assert_eq!(sketchfab_items(&answer, false, true).0.len(), 1);
        assert_eq!(sketchfab_items(&answer, false, false).0.len(), 2);
    }

    #[test]
    fn asks_only_the_sites_that_have_it() {
        assert_eq!(query("").sites(), Site::ALL.to_vec());
        let avatars = Query { kind: Some(Kind::Avatar), ..query("") };
        assert_eq!(avatars.sites(), vec![Site::PolyPizza, Site::OpenAvatars, Site::Sketchfab, Site::VroidHub]);
        // The Smithsonian: its glTF zips, one of each object, and the
        // pictures its description names.
        let answer = serde_json::json!({ "rowCount": 40, "rows": [
            { "title": "Side Chair", "content": { "uri": "https://3d-api.si.edu/content/document/3d_package:aa/resources/chair-gltf.zip", "model_url": "3d_package:aa" } },
            { "title": "Side Chair", "content": { "uri": "https://3d-api.si.edu/content/document/3d_package:aa/resources/chair-hd-gltf.zip", "model_url": "3d_package:aa" } },
            { "title": "No zip", "content": { "uri": "https://3d-api.si.edu/x.glb", "model_url": "3d_package:bb" } },
        ] });
        let (found, total) = smithsonian_items(&answer);
        assert_eq!((found.len(), total), (1, 40));
        assert_eq!(found[0].id, "https://3d-api.si.edu/content/document/3d_package:aa/resources/chair-gltf.zip");
        let at = smithsonian_document(&found[0]).unwrap();
        assert_eq!(at, "https://3d-api.si.edu/content/document/3d_package:aa/document.json");
        let document = serde_json::json!({ "models": [{ "derivatives": [
            { "usage": "Web3D", "assets": [{ "uri": "a.glb" }] },
            { "usage": "Image2D", "assets": [{ "uri": "scene-image-thumb.jpg", "imageSize": 320 }] },
            { "usage": "Image2D", "assets": [{ "uri": "scene-image-medium.jpg", "imageSize": 1280 }] },
        ] }] });
        let (thumb, big) = smithsonian_pictures(&document, &at);
        assert_eq!(thumb, "https://3d-api.si.edu/content/document/3d_package:aa/scene-image-thumb.jpg");
        assert_eq!(big, "https://3d-api.si.edu/content/document/3d_package:aa/scene-image-medium.jpg");
        // (Most name them under "metas", by width.)
        let document = serde_json::json!({ "models": [{ "derivatives": [{ "usage": "Web3D", "assets": [{ "uri": "a.glb", "imageSize": 512 }] }] }], "metas": [
            { "collection": {} },
            { "images": [{ "uri": "x-image-low.jpg", "width": 640 }, { "uri": "x-image-thumb.jpg", "width": 320 }, { "uri": "x-image-medium.jpg", "width": 1280 }, { "uri": "../up.jpg", "width": 2000 }] },
        ] });
        let (thumb, big) = smithsonian_pictures(&document, &at);
        assert_eq!(thumb, "https://3d-api.si.edu/content/document/3d_package:aa/x-image-thumb.jpg");
        assert_eq!(big, "https://3d-api.si.edu/content/document/3d_package:aa/x-image-medium.jpg");
        assert!(smithsonian_search(&query("woolly mammoth"), 12).ends_with("q=woolly%20mammoth&file_type=zip&model_type=gltf&start=12&rows=12"));
        let with_faces = Query { face_only: true, ..avatars.clone() };
        assert_eq!(with_faces.sites(), vec![Site::OpenAvatars, Site::Sketchfab, Site::VroidHub]);
        assert!(sketchfab_searches(&with_faces, None).iter().any(|u| u.contains("&tags=blendshapes")));
        assert!(!sketchfab_searches(&with_faces, None).iter().any(|u| u.contains("&tags=mixamo")));
        let paid_props = Query { kind: Some(Kind::Prop), price: Price::Paid, ..query("") };
        assert_eq!(paid_props.sites(), vec![Site::Sketchfab]);
        let only = Query { without: Site::ALL.into_iter().filter(|s| *s != Site::PolyHaven).collect(), kind: Some(Kind::Avatar), ..query("") };
        assert!(only.sites().is_empty());
        let no_sketchfab = Query { without: vec![Site::Sketchfab], ..avatars.clone() };
        assert_eq!(no_sketchfab.sites(), vec![Site::PolyPizza, Site::OpenAvatars, Site::VroidHub]);
    }

    #[test]
    fn reads_poly_haven() {
        let all = json!({
            "office_chair": {"name": "Office Chair", "categories": ["furniture", "seating"], "tags": ["chair"], "authors": {"Jane": "All"}, "download_count": 50},
            "potted_plant_01": {"name": "Potted Plant 01", "categories": ["plants"], "tags": [], "authors": {"Rob": "All"}, "download_count": 90},
            "lamp": {"name": "Desk Lamp", "categories": ["lighting"], "tags": ["light"], "authors": {}, "download_count": 10}
        });
        let found = poly_haven_items(&all, &query(""));
        assert_eq!(found.iter().map(|i| i.id.as_str()).collect::<Vec<_>>(), ["potted_plant_01", "office_chair", "lamp"]);
        assert_eq!(found[1].author, "Jane");
        assert!(found[0].free && found[0].thumb.contains("potted_plant_01"));
        assert_eq!(poly_haven_items(&all, &query("CHAIR")).len(), 1);
        let decor = Query { prop_kind: PropKind::Decor, ..query("") };
        assert_eq!(poly_haven_items(&all, &decor)[0].id, "lamp");

        let files = json!({"gltf": {"4k": {}, "1k": {"gltf": {
            "url": "https://dl.polyhaven.org/file/ph-assets/Models/gltf/1k/office_chair/office_chair_1k.gltf", "size": 100,
            "include": {"office_chair.bin": {"url": "https://x/office_chair.bin", "size": 2000},
                        "textures/office_chair_diff_1k.jpg": {"url": "https://x/d.jpg", "size": 3000}}}}}});
        let parts = poly_haven_download(&files).unwrap();
        assert_eq!(parts[0].0, "office_chair_1k.gltf");
        assert_eq!(parts.len(), 3);
        assert!(parts.iter().any(|(p, ..)| p == "textures/office_chair_diff_1k.jpg"));
        let sneaky = json!({"gltf": {"1k": {"gltf": {"url": "https://x/a.gltf", "include": {"../../evil.dll": {"url": "u"}}}}}});
        assert!(poly_haven_download(&sneaky).is_none());
    }

    #[test]
    fn sends_ipfs_through_a_working_gateway() {
        let g = IPFS_GATEWAY;
        assert_eq!(through_gateway("https://dweb.link/ipfs/QmA/x.vrm"), format!("{g}QmA/x.vrm"));
        assert_eq!(
            through_gateway("https://bafyX.ipfs.w3s.link/ipfs/bafyX/a.vrm"),
            format!("{g}bafyX/a.vrm"),
            "a subdomain gateway that repeats the CID"
        );
        assert_eq!(through_gateway("https://bafyX.ipfs.nftstorage.link/a.png"), format!("{g}bafyX/a.png"));
        assert_eq!(through_gateway("https://arweave.net/abc"), "https://arweave.net/abc");
        assert_eq!(through_gateway(&format!("{g}Qm/1")), format!("{g}Qm/1"));
    }

    #[test]
    fn reads_open_source_avatars() {
        // Their real lists' shape (2026-11-27).
        let projects: Value = serde_json::from_str(
            r#"[{"id":"100avatars-r1","name":"100Avatars R1","creator_id":"Polygonal-Mind","is_public":true,"license":"CC0","avatar_data_file":"avatars/100avatars-r1.json"},
                {"id":"hidden","name":"Hidden","is_public":false,"avatar_data_file":"avatars/hidden.json"},
                {"id":"bad","name":"Bad","is_public":true,"avatar_data_file":"../x.json"}]"#,
        )
        .unwrap();
        let collections = open_avatar_collections(&projects);
        assert_eq!(collections.len(), 1);
        assert_eq!(collections[0].maker, "Polygonal Mind");
        let list: Value = serde_json::from_str(
            r#"[{"id":"a","name":"Devil","model_file_url":"https://arweave.net/gfV","format":"VRM","is_public":true,"is_draft":false,"thumbnail_url":"https://arweave.net/th"},
                {"id":"b","name":"Draft","model_file_url":"https://arweave.net/x","format":"VRM","is_draft":true},
                {"id":"c","name":"Fbx","model_file_url":"https://arweave.net/y","format":"FBX"}]"#,
        )
        .unwrap();
        let items = open_avatar_items(&list, &collections[0]);
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].id.as_str(), items[0].license.as_str(), items[0].kind), ("https://arweave.net/gfV", "CC0", Kind::Avatar));
        assert_eq!(items[0].author, "Polygonal Mind (100Avatars R1)");
        let other = Item { name: "Hero".into(), author: "vipe (VIPE Heroes)".into(), ..items[0].clone() };
        let mixed = mix(vec![vec![items[0].clone(), items[0].clone()], vec![other.clone()]]);
        assert_eq!(mixed.iter().map(|i| i.name.as_str()).collect::<Vec<_>>(), ["Devil", "Hero", "Devil"]);
        assert_eq!(open_avatars_found(&mixed, &query("hero")).len(), 1);
        assert_eq!(open_avatars_found(&mixed, &query("polygonal devil")).len(), 2);
        assert_eq!(open_avatars_found(&mixed, &query("")).len(), 3);
        let avatars = Query { kind: Some(Kind::Avatar), ..query("") };
        assert!(avatars.sites().contains(&Site::OpenAvatars));
        let paid = Query { kind: Some(Kind::Avatar), price: Price::Paid, ..query("") };
        assert!(!paid.sites().contains(&Site::OpenAvatars));
    }

    #[test]
    fn reads_poly_pizza() {
        // Its real answer's shape (2026-11-26): no "popular" list, pages.
        assert_eq!(poly_pizza_search(&query(""), 0), format!("{POLY_PIZZA_API}/search/furniture?Limit={PAGE}&Page=0"));
        let plants = Query { prop_kind: PropKind::Plants, ..query("") };
        assert_eq!(poly_pizza_search(&plants, 2), format!("{POLY_PIZZA_API}/search/plant?Limit={PAGE}&Page=2"));
        assert!(poly_pizza_search(&query("red chair"), 0).contains("/search/red%20chair?"));
        let answer: Value = serde_json::from_str(
            r#"{"total":262,"results":[
                {"ID":"iMNqRzPwwe","Title":"Chair","Creator":{"Username":"Quaternius","DPURL":"x"},"Thumbnail":"https://static.poly.pizza/a.webp","Download":"https://static.poly.pizza/a.glb","Tri Count":216,"Category":"Furniture & Decor","Licence":"CC0 1.0","Animated":false},
                {"ID":"fbx","Title":"No glb","Download":"https://s/fbx.fbx"}]}"#,
        )
        .unwrap();
        let (items, next) = poly_pizza_items(&answer, 0, Kind::Prop);
        assert_eq!(next, Some(1));
        assert_eq!(items.len(), 1);
        assert_eq!((items[0].name.as_str(), items[0].author.as_str(), items[0].license.as_str()), ("Chair", "Quaternius", "CC0 1.0"));
        assert!(items[0].free && items[0].page.ends_with("/m/iMNqRzPwwe"));
        assert_eq!(poly_pizza_items(&answer, 10, Kind::Prop).1, None, "page 11 of 262 at 24 each is the last");
        assert_eq!(poly_pizza_items(&serde_json::json!({"total":0,"results":[]}), 0, Kind::Prop).1, None);
        // Characters: only the rigged ("Animated") ones, as avatars.
        let answer: Value = serde_json::from_str(
            r#"{"total":2,"results":[
                {"ID":"a","Title":"Man","Download":"https://s/a.glb","Animated":true},
                {"ID":"b","Title":"Statue","Download":"https://s/b.glb","Animated":false}]}"#,
        )
        .unwrap();
        let (items, _) = poly_pizza_items(&answer, 0, Kind::Avatar);
        assert_eq!(items.iter().map(|i| (i.name.as_str(), i.kind)).collect::<Vec<_>>(), [("Man", Kind::Avatar)]);
        let avatars = Query { kind: Some(Kind::Avatar), ..query("") };
        assert!(poly_pizza_search(&avatars, 0).contains("/search/character?"));
        // Avatars: one search per tag that means "made to be an avatar".
        let urls = sketchfab_searches(&avatars, Some("24"));
        assert_eq!(urls.len(), SKETCHFAB_AVATAR_TAGS.len() * 2);
        assert!(urls[0].contains("&tags=mixamo&categories=characters-creatures&cursor=24&downloadable=true"));
        assert!(urls[1].contains("&tags=mixamo") && urls[1].contains("purchasable=true"));
        assert!(urls[2].contains("&tags=vrchat"));
        // Or everything tagged "rigged".
        let all = Query { sketchfab_all: true, price: Price::Free, ..avatars.clone() };
        let urls = sketchfab_searches(&all, None);
        assert_eq!(urls.len(), 1);
        assert!(urls[0].contains("&tags=rigged&categories=characters-creatures"));
    }

    #[test]
    fn reads_sketchfab() {
        let q = Query { prop_kind: PropKind::Tech, ..query("gaming mouse") };
        let urls = sketchfab_searches(&q, None);
        assert_eq!(urls.len(), 2);
        assert!(urls[0].contains("q=gaming%20mouse") && urls[0].contains("downloadable=true") && urls[0].contains("categories=electronics-gadgets"));
        assert!(urls[1].contains("purchasable=true"));
        let answer = json!({"cursors": {"next": "24"}, "results": [{
            "uid": "abc", "name": "Mouse", "isDownloadable": true, "viewerUrl": "https://sketchfab.com/3d-models/mouse-abc",
            "user": {"displayName": "Maker"}, "license": {"label": "CC Attribution"},
            "thumbnails": {"images": [{"width": 1024, "url": "big"}, {"width": 256, "url": "small"}, {"width": 100, "url": "tiny"}]},
            "archives": {"glb": {"size": 1234}}}]});
        let (items, next) = sketchfab_items(&answer, false, false);
        assert_eq!(next.as_deref(), Some("24"));
        assert_eq!(items[0].thumb, "small");
        assert_eq!(items[0].big, "big");
        assert!(items[0].free && !items[0].paid);
        assert_eq!((items[0].size, items[0].license.as_str()), (Some(1234), "CC Attribution"));
        // Asked for what's sold: a free one isn't, nor one only to look
        // at; one with a store license is.
        assert!(sketchfab_items(&answer, true, false).0.is_empty());
        let sold = json!({"results": [
            {"uid": "s", "name": "Sold", "isDownloadable": false, "license": {"label": "Standard"}},
            {"uid": "v", "name": "Only to look at", "isDownloadable": false, "license": null},
        ]});
        let (paid, _) = sketchfab_items(&sold, true, false);
        assert_eq!(paid.len(), 1);
        assert!(!paid[0].free && paid[0].paid && paid[0].name == "Sold");
        assert_eq!(sketchfab_glb(&json!({"glb": {"url": "u", "size": 5}})), Some(("u".into(), 5)));
        assert_eq!(sketchfab_glb(&json!({"gltf": {"url": "zip"}})), None);
    }

    #[test]
    fn reads_vroid_hub() {
        assert!(vroid_search(&query(""), None).contains("/api/staff_picks"));
        assert!(vroid_search(&query("cat girl"), Some("99")).contains("keyword=cat%20girl&max_id=99"));
        let answer = json!({"_links": {"next": {"href": "/api/staff_picks?count=24&max_id=777"}}, "data": [
            {"id": "1", "name": null, "is_private": false, "is_downloadable": true,
             "character": {"id": "c1", "name": "Mika", "user": {"name": "Ann"}},
             "portrait_image": {"sq300": {"url": "p1"}},
             "license": {"personal_commercial_use": "allow", "credit": "unnecessary"}},
            {"id": "2", "name": "Robo v2", "is_private": false, "is_downloadable": false,
             "character": {"id": "c2", "name": "Robo", "user": {"name": "Bo"}},
             "character_model_booth_items": [{"booth_item_id": 4242, "part_category": null}]},
            {"id": "3", "name": "Shy", "is_private": false, "is_downloadable": false,
             "character": {"id": "c3", "name": "Shy", "user": {"name": "Cy"}}}
        ]});
        let (items, next) = vroid_items(&answer, &query(""));
        assert_eq!(next.as_deref(), Some("777"));
        // The third can be neither downloaded nor bought: left out.
        assert_eq!(items.len(), 2);
        assert_eq!((items[0].name.as_str(), items[0].author.as_str()), ("Mika", "Ann"));
        assert!(items[0].free && items[0].page.ends_with("/characters/c1/models/1"));
        assert_eq!(items[0].license, "Streaming for money: allowed · Credit: not needed");
        assert_eq!(items[1].shop.as_deref(), Some("https://booth.pm/en/items/4242"));
        let paid = Query { price: Price::Paid, ..query("") };
        assert_eq!(vroid_items(&answer, &paid).0.len(), 1);
    }
}
