//! The Browse section: search Poly Haven, Poly Pizza, Open Source Avatars, Sketchfab, VRoid Hub and the Smithsonian, sign in
//! to the sites that need it, and download into the library.

use std::collections::HashMap;

use egui::{Align, Color32, Layout, RichText, Sense, Ui, Vec2};

use super::panel::{Action, PanelInfo};
use super::theme::{Look, radius, with_alpha};
use snapera_shared::look::icons::Icon;
use super::widgets::{Head, button, card, card_with, page_head, primary_button, row, segmented, fold, note};
use crate::browse::{Account, Download};
use crate::browse_api::{Item, Kind, Price, PropKind, Query, Site};

/// BOOTH's 3D characters that mention VRM.
const BOOTH_VRM: &str = "https://booth.pm/en/browse/3D%20Characters";

/// What the Browse section remembers between frames.
#[derive(Default)]
pub struct BrowseUi {
    pub query: Query,
    /// Thumbnails, as the interface draws them (by address).
    pub pictures: HashMap<String, egui::TextureHandle>,
    /// A new search is due (the filters changed).
    dirty: bool,
    /// Every sign-in shown, not only the ones that need something.
    all_sign_ins: bool,
    /// The item in the preview.
    pub selected: Option<Item>,
    /// How long the list was when more results were last asked for.
    more_asked_at: Option<usize>,
}

#[derive(Clone, Copy, PartialEq)]
enum KindChoice {
    All,
    One(Kind),
}

pub fn browse_section(ui: &mut Ui, l: &Look, state: &mut BrowseUi, kept: &mut crate::browse::BrowseSettings, info: &PanelInfo, actions: &mut Vec<Action>) {
    let view = &info.browse;
    let crate::browse::BrowseSettings { without, sketchfab_all, sketchfab_unanimated, any_face, not_avatars, worked, .. } = kept;
    // (The sites left out, and how wide Sketchfab is searched, are
    // remembered in the settings.)
    if state.query.without != *without {
        state.query.without = without.clone();
    }
    state.query.sketchfab_all = *sketchfab_all;
    state.query.sketchfab_animated = !*sketchfab_unanimated;
    state.query.face_only = !*any_face;
    // The first look searches by itself (what's popular).
    if !view.searched && !view.searching {
        actions.push(Action::BrowseSearch(state.query.clone()));
    }

    page_head(ui, l, "Find more", "Free avatars and props from websites. Click one to see it, then add it to Snapera.");
    card_with(
        ui,
        l,
        Head { icon: Some(Icon::Find), title: "Search", line: None },
        |_| {},
        |ui| {
            let mut go = false;
            ui.horizontal(|ui| {
                let field = crate::ui::widgets::field(ui, l, &mut state.query.text, (ui.available_width() - 90.0).max(120.0), "desk, gaming mouse, cat girl…");
                if field.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter)) {
                    go = true;
                }
                if primary_button(ui, l, "Search").clicked() {
                    go = true;
                }
            });
            ui.add_space(4.0);
            let q = &mut state.query;
            row(ui, l, "Type", |ui| {
                let mut kind = q.kind.map_or(KindChoice::All, KindChoice::One);
                if segmented(ui, l, &mut kind, &[(KindChoice::All, "All"), (KindChoice::One(Kind::Avatar), "Avatars"), (KindChoice::One(Kind::Prop), "Props")])
                    .changed()
                {
                    q.kind = match kind {
                        KindChoice::All => None,
                        KindChoice::One(k) => Some(k),
                    };
                    state.dirty = true;
                }
            });
            row(ui, l, "Price", |ui| {
                if segmented(ui, l, &mut q.price, &[(Price::Any, "Any"), (Price::Free, "Free"), (Price::Paid, "Paid")]).changed() {
                    state.dirty = true;
                }
            });
            row(ui, l, "From", |ui| {
                // Tick the sites to search; "only" leaves just that one.
                let before = without.clone();
                let on: Vec<Site> = Site::ALL.into_iter().filter(|s| !without.contains(s)).collect();
                let shown = match (on.as_slice(), without.as_slice()) {
                    (_, []) => "All sites".to_string(),
                    ([], _) => "No sites".to_string(),
                    ([one], _) => format!("Only {}", one.name()),
                    (_, [one]) => format!("All but {}", one.name()),
                    (some, _) => format!("{} of {} sites", some.len(), Site::ALL.len()),
                };
                egui::ComboBox::from_id_salt("browse_site").selected_text(shown).width(190.0).show_ui(ui, |ui| {
                    // (Room for the longest name and its "only" beside it.)
                    ui.set_min_width(l.text_size * 19.0);
                    if ui.selectable_label(without.is_empty(), "All sites").clicked() {
                        without.clear();
                    }
                    ui.separator();
                    for site in Site::ALL {
                        ui.horizontal(|ui| {
                            let mut searched = !without.contains(&site);
                            if ui.checkbox(&mut searched, site.name()).changed() {
                                without.retain(|s| *s != site);
                                if !searched {
                                    without.push(site);
                                }
                            }
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                if ui.small_button("only").on_hover_text("Search this site and no other").clicked() {
                                    *without = Site::ALL.into_iter().filter(|s| *s != site).collect();
                                }
                            });
                        });
                    }
                });
                if *without != before {
                    q.without = without.clone();
                    state.dirty = true;
                }
            });
            if q.kind == Some(Kind::Avatar) {
                row(ui, l, "Face", |ui| {
                    if ui
                        .checkbox(&mut q.face_only, "Only avatars with face expressions")
                        .on_hover_text("Leaves out avatars that can't blink or move their mouth. Sketchfab can't always tell, so a few may slip through.")
                        .changed()
                    {
                        *any_face = !q.face_only;
                        state.dirty = true;
                    }
                });
                // The ones this leaves out for having had no face when
                // downloaded: said, and shown on request.
                let faceless = worked.iter().filter(|w| !w.ends_with("|face")).count();
                if q.face_only && faceless > 0 {
                    row(ui, l, "", |ui| {
                        let (text, link) = if q.show_faceless {
                            (format!("Showing {faceless} that turned out to have no face"), "Hide")
                        } else {
                            (format!("Hiding {faceless} that turned out to have no face"), "Show")
                        };
                        ui.label(RichText::new(text).color(l.text_dim).small());
                        if ui.link(RichText::new(link).small()).clicked() {
                            q.show_faceless = !q.show_faceless;
                            state.dirty = true;
                        }
                    });
                }
                if !without.contains(&crate::browse_api::Site::Sketchfab) {
                    row(ui, l, "Can move", |ui| {
                        if ui
                            .checkbox(&mut q.sketchfab_animated, "Only animated characters from Sketchfab")
                            .on_hover_text("Shows fewer results, but most of them can move. Without this, many are statues.")
                            .changed()
                        {
                            *sketchfab_unanimated = !q.sketchfab_animated;
                            state.dirty = true;
                        }
                    });
                }
                if !q.face_only && !without.contains(&crate::browse_api::Site::Sketchfab) {
                    row(ui, l, "Sketchfab", |ui| {
                        let mut strict = !q.sketchfab_all;
                        if ui
                            .checkbox(&mut strict, "Only characters made for avatars")
                            .on_hover_text("Off shows far more, but many are statues or creatures that can't move like a person.")
                            .changed()
                        {
                            q.sketchfab_all = !strict;
                            *sketchfab_all = !strict;
                            state.dirty = true;
                        }
                    });
                }
                // Characters hidden for not having been usable: brought back
                // on request (some can be used anyway now).
                if !not_avatars.is_empty() {
                    row(ui, l, "Hidden", |ui| {
                        ui.label(
                            RichText::new(format!("{} that couldn't be made into avatars", not_avatars.len())).color(l.text_dim).small(),
                        );
                        if ui.link(RichText::new("Show again").small()).clicked() {
                            not_avatars.clear();
                            actions.push(Action::BrowseShowHidden);
                        }
                    });
                }
            }
            if q.kind != Some(Kind::Avatar) {
                row(ui, l, "Kind of prop", |ui| {
                    egui::ComboBox::from_id_salt("browse_prop_kind")
                        .selected_text(q.prop_kind.name())
                        .show_ui(ui, |ui| {
                            for kind in PropKind::ALL {
                                if ui.selectable_value(&mut q.prop_kind, kind, kind.name()).changed() {
                                    state.dirty = true;
                                }
                            }
                        });
                });
            }
            if go || std::mem::take(&mut state.dirty) {
                actions.push(Action::BrowseSearch(state.query.clone()));
            }
        },
    );

    accounts_card(ui, l, state, info, actions);
    more_places(ui, l);

    // What's found.
    ui.add_space(6.0);
    ui.horizontal(|ui| {
        ui.label(RichText::new("Results").font(super::theme::bold(l.text_size * 1.1)).color(l.text));
        if view.searching {
            ui.spinner();
            ui.label(RichText::new("Searching…").color(l.text_faint).small());
        }
    });
    for (site, why) in &view.problems {
        problem(ui, l, *site, why, actions);
    }
    for (site, note) in &view.notes {
        ui.label(RichText::new(format!("{}: {note}", site.name())).color(l.text_faint).small());
    }
    if view.items.is_empty() && !view.searching && view.searched {
        ui.label(RichText::new("Nothing here yet. Try other words or filters.").color(l.text_faint));
    }
    tiles(ui, l, state, info, actions);
    // More results come by themselves as the end of the list nears (once
    // for each length of the list, so a site with nothing new to give isn't
    // asked over and over; the button is still there for that).
    if state.more_asked_at.is_some_and(|n| n > view.items.len()) {
        state.more_asked_at = None;
    }
    if view.can_more {
        ui.add_space(6.0);
        let near_the_end = ui.clip_rect().expand2(Vec2::new(0.0, 900.0)).contains(ui.cursor().min);
        let asked = state.more_asked_at == Some(view.items.len());
        if near_the_end && !asked && !view.searching && view.problems.is_empty() && !view.items.is_empty() {
            state.more_asked_at = Some(view.items.len());
            actions.push(Action::BrowseMore);
        }
        ui.vertical_centered(|ui| {
            if view.searching {
                ui.spinner();
            } else if button(ui, l, "Show more").clicked() {
                state.more_asked_at = Some(view.items.len());
                actions.push(Action::BrowseMore);
            }
        });
    }
}

/// A site whose search went wrong: what happened, and a button to try it
/// again.
fn problem(ui: &mut Ui, l: &Look, site: Site, why: &str, actions: &mut Vec<Action>) {
    let text = if why.starts_with(site.name()) { why.to_owned() } else { format!("{} {why}", site.name()) };
    egui::Frame::NONE
        .fill(with_alpha(l.warn, 0.12))
        .stroke(egui::Stroke::new(1.0_f32, with_alpha(l.warn, 0.5)))
        .corner_radius(radius(l.control_radius))
        .inner_margin(egui::Margin::same(8))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                if button(ui, l, "Try again").clicked() {
                    actions.push(Action::BrowseRetry(site));
                }
                ui.add(egui::Label::new(RichText::new(text).color(l.warn).small()).wrap());
            });
        });
    ui.add_space(4.0);
}

/// Whether a site's sign-in needs something from the person: signing in,
/// finishing in the browser, or a failed try. Signed-in sites, sites without
/// a sign-in, and ones not set up in this copy stay out of the way.
fn needs_attention(account: &Account) -> bool {
    matches!(account, Account::SignedOut | Account::SigningIn | Account::Failed(_))
}

/// Every site's sign-in, for Settings.
pub fn all_accounts_card(ui: &mut Ui, l: &Look, state: &mut BrowseUi, info: &PanelInfo, actions: &mut Vec<Action>) {
    let was = std::mem::replace(&mut state.all_sign_ins, true);
    accounts_card(ui, l, state, info, actions);
    state.all_sign_ins = was;
}

fn accounts_card(ui: &mut Ui, l: &Look, state: &mut BrowseUi, info: &PanelInfo, actions: &mut Vec<Action>) {
    let sites = [Site::Sketchfab, Site::VroidHub];
    let account = |site: Site| info.browse.accounts.get(&site).cloned().unwrap_or_default();
    let wanted: Vec<Site> = sites.into_iter().filter(|site| needs_attention(&account(*site))).collect();
    if wanted.is_empty() && !state.all_sign_ins {
        // Nothing to do here: signed-in sites are in Settings.
        return;
    }
    let shown: Vec<Site> = if state.all_sign_ins { sites.to_vec() } else { wanted };
    card(
        ui,
        l,
        "Websites for avatars and props",
        |_| {},
        |ui| {
            for site in shown {
                row(ui, l, site.name(), |ui| match account(site) {
                    Account::NotSetUp => {
                        ui.label(RichText::new("Not set up yet in this copy of Snapera").color(l.text_faint).small());
                    }
                    Account::SignedOut => {
                        if button(ui, l, format!("Sign in to {}", site.name())).clicked() {
                            actions.push(Action::BrowseSignIn(site));
                        }
                        ui.label(RichText::new(needs(site)).color(l.text_faint).small());
                    }
                    Account::SigningIn => {
                        ui.spinner();
                        ui.label(RichText::new("Finish signing in in your browser…").color(l.accent).small());
                        if button(ui, l, "Cancel").clicked() {
                            actions.push(Action::BrowseSignOut(site));
                        }
                    }
                    Account::SignedIn(user) => {
                        let who = if user.is_empty() { "Signed in".to_owned() } else { format!("Signed in as {user}") };
                        ui.label(RichText::new(who).color(l.good));
                        if button(ui, l, "Sign out").clicked() {
                            actions.push(Action::BrowseSignOut(site));
                        }
                    }
                    Account::Failed(why) => {
                        if button(ui, l, "Try again").clicked() {
                            actions.push(Action::BrowseSignIn(site));
                        }
                        ui.label(RichText::new(why).color(l.warn).small());
                    }
                });
            }
            if state.all_sign_ins {
                row(ui, l, "Poly Haven, Poly Pizza, Open Source Avatars, Smithsonian", |ui| {
                    ui.label(RichText::new("No account needed").color(l.text_faint).small());
                });
            }
        },
    );
}

fn needs(site: Site) -> &'static str {
    match site {
        Site::Sketchfab => "Needed to download from Sketchfab (searching works without)",
        _ => "Needed to search and download VRoid Hub avatars",
    }
}

fn tiles(ui: &mut Ui, l: &Look, state: &BrowseUi, info: &PanelInfo, actions: &mut Vec<Action>) {
    let view = &info.browse;
    // Developer check (`SNAPERA_BROWSE_PICK=1`): previews the first found.
    if state.selected.is_none()
        && std::env::var_os("SNAPERA_BROWSE_PICK").is_some()
        && let Some(first) = view.items.first()
    {
        actions.push(Action::BrowsePreview(Box::new(first.clone())));
    }
    let gap = 8.0;
    let width = ui.available_width();
    let per_row = ((width + gap) / (150.0 + gap)).floor().max(1.0) as usize;
    let tile_w = (width - gap * (per_row as f32 - 1.0)) / per_row as f32;
    for chunk in view.items.chunks(per_row) {
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = gap;
            for item in chunk {
                ui.allocate_ui_with_layout(Vec2::new(tile_w, 0.0), Layout::top_down(Align::Min), |ui| {
                    ui.set_width(tile_w);
                    tile(ui, l, state, info, item, tile_w, actions);
                });
            }
        });
        ui.add_space(gap);
    }
}

/// " · 2.8 MB", where the site says how big the file is.
fn file_size(bytes: Option<u64>) -> String {
    match bytes {
        None | Some(0) => String::new(),
        Some(b) if b < 104_858 => format!(" · {} KB", b.div_ceil(1024)),
        Some(b) => format!(" · {:.1} MB", b as f64 / 1_048_576.0),
    }
}

fn tile(ui: &mut Ui, l: &Look, state: &BrowseUi, info: &PanelInfo, item: &Item, w: f32, actions: &mut Vec<Action>) {
    let frame = egui::Frame::NONE
        .fill(l.control)
        .stroke(egui::Stroke::new(1.0_f32, l.edge))
        .corner_radius(radius(l.control_radius + 2.0))
        .inner_margin(egui::Margin::same(6));
    frame.show(ui, |ui| {
        let inner = w - 12.0;
        ui.set_width(inner);
        // The picture, square.
        let (rect, response) = ui.allocate_exact_size(Vec2::splat(inner), Sense::click());
        ui.painter().rect_filled(rect, radius(l.control_radius), with_alpha(l.background, 0.6));
        if let Some(texture) = state.pictures.get(&item.thumb) {
            let size = texture.size_vec2();
            let scale = (rect.width() / size.x).min(rect.height() / size.y);
            let shown = egui::Rect::from_center_size(rect.center(), size * scale);
            ui.painter().image(texture.id(), shown, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
        }
        if state.selected.as_ref().is_some_and(|s| s.site == item.site && s.id == item.id) {
            ui.painter().rect_stroke(rect, radius(l.control_radius), egui::Stroke::new(2.0_f32, l.accent), egui::StrokeKind::Inside);
        }
        if response.on_hover_text("Show this on the right").clicked() {
            actions.push(Action::BrowsePreview(Box::new(item.clone())));
        }
        // One that was made into an avatar before: said on the picture.
        if let Some(face) = info.browse.worked.get(&crate::browse::item_key(item)) {
            let text = if *face { "✔ Worked · has face" } else { "✔ Worked" };
            let font = egui::FontId::proportional(l.text_size * 0.72);
            let at = rect.left_bottom() + Vec2::new(6.0, -6.0);
            let galley = ui.painter().layout_no_wrap(text.to_owned(), font, l.good);
            let back = egui::Rect::from_min_size(at - Vec2::new(3.0, galley.size().y + 2.0), galley.size() + Vec2::new(6.0, 4.0));
            ui.painter().rect_filled(back, radius(4.0), with_alpha(Color32::BLACK, 0.7));
            ui.painter().galley(at - Vec2::new(0.0, galley.size().y), galley, l.good);
        }
        // A tag for where it's from, on the picture.
        ui.painter().text(
            rect.left_top() + Vec2::new(6.0, 6.0),
            egui::Align2::LEFT_TOP,
            item.site.name(),
            egui::FontId::proportional(l.text_size * 0.72),
            with_alpha(Color32::WHITE, 0.9),
        );
        ui.add_space(4.0);
        ui.add(egui::Label::new(RichText::new(&item.name).strong()).truncate());
        let by = if item.author.is_empty() { String::new() } else { format!("by {}", item.author) };
        ui.add(egui::Label::new(RichText::new(by).color(l.text_dim).small()).truncate());
        if !item.license.is_empty() {
            ui.add(egui::Label::new(RichText::new(&item.license).color(l.text_faint).small()).truncate())
                .on_hover_text(&item.license);
        }
        // The kind of file it is, and its size where the site says.
        let size = file_size(item.size);
        ui.label(RichText::new(format!("{}{size}", item.site.file_kind())).color(l.text_faint).small())
            .on_hover_text("The kind of file the download is. Snapera makes glTF and GLB characters into VRM avatars itself.");
        ui.add_space(2.0);
        item_actions(ui, l, info, item, actions);
    });
}

/// What can be done with an item: download (and then use it), buy, see its
/// page. On its tile and in the preview.
fn item_actions(ui: &mut Ui, l: &Look, info: &PanelInfo, item: &Item, actions: &mut Vec<Action>) {
    let key = (item.site, item.id.clone());
    match info.browse.downloads.get(&key) {
        Some(Download::Going(done)) => {
            ui.horizontal(|ui| {
                ui.spinner();
                ui.label(RichText::new(format!("Downloading {:.0}%", done * 100.0)).color(l.accent).small());
            });
        }
        Some(Download::Done(file)) => {
            ui.label(RichText::new("Added to Snapera").color(l.good).small());
            let (text, action) = match item.kind {
                Kind::Avatar => ("Use this avatar", Action::BrowseUseAvatar(file.clone())),
                Kind::Prop => ("Add to scene", Action::AddPropFromLibrary(file.clone())),
            };
            if button(ui, l, text).clicked() {
                actions.push(action);
            }
        }
        Some(Download::Failed(why)) => {
            ui.label(RichText::new(why).color(l.warn).small());
            // Only some bones weren't found: it can be used as it is.
            if why.contains(crate::glb_avatar::MISSING_BONES) {
                if button(ui, l, "Use anyway")
                    .on_hover_text("The parts named above won't move.")
                    .clicked()
                {
                    actions.push(Action::BrowseDownloadAnyway(Box::new(item.clone())));
                }
            } else if button(ui, l, "Try again").clicked() {
                actions.push(Action::BrowseDownload(Box::new(item.clone())));
            }
        }
        None if item.free => {
            let needs_sign_in = !item.site.free_only()
                && !matches!(info.browse.accounts.get(&item.site), Some(Account::SignedIn(_)));
            if needs_sign_in {
                ui.label(RichText::new(format!("Sign in to {} first", item.site.name())).color(l.text_faint).small());
            } else if primary_button(ui, l, "Add to Snapera")
                .clicked()
            {
                actions.push(Action::BrowseDownload(Box::new(item.clone())));
            }
        }
        None => {
            let shop = item.shop.clone().unwrap_or_else(|| item.page.clone());
            let text = match (item.paid, item.site) {
                (true, Site::Sketchfab) => "Find on Fab",
                (true, _) => "Buy on the website",
                (false, _) => "Open website",
            };
            if button(ui, l, text).clicked() {
                actions.push(Action::BrowseOpen(shop));
            }
            if item.paid {
                ui.label(
                    RichText::new(if item.site == Site::Sketchfab {
                        "Paid. Sketchfab's shop moved to Fab, so this searches there by name. After buying, add the file on the Avatar or Scene and props page."
                    } else {
                        "Paid. After buying, add the file on the Avatar or Scene and props page."
                    })
                        .color(l.text_faint)
                        .small(),
                );
            }
        }
    }
}

/// Where the output usually is, while browsing: the item clicked, big, in
/// 3D where it can be (drag to turn it), with its details and buttons.
pub fn preview_card(ui: &mut Ui, l: &Look, state: &mut BrowseUi, info: &PanelInfo, actions: &mut Vec<Action>) {
    let frame = egui::Frame::NONE
        .fill(with_alpha(l.control, 0.5))
        .corner_radius(radius(l.control_radius + 4.0))
        .inner_margin(egui::Margin::same(14));
    frame.show(ui, |ui| {
        ui.set_width(ui.available_width());
        ui.set_height(ui.available_height());
        let Some(item) = state.selected.clone() else {
            ui.centered_and_justified(|ui| {
                ui.label(RichText::new("Click an avatar or prop to see it here.").color(l.text_faint));
            });
            return;
        };
        ui.horizontal(|ui| {
            ui.heading(RichText::new(&item.name).strong());
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if button(ui, l, "Close").clicked() {
                    state.selected = None;
                }
                if button(ui, l, "Open website ↗").clicked() {
                    actions.push(Action::BrowseOpen(item.page.clone()));
                }
            });
        });
        let by = if item.author.is_empty() { String::new() } else { format!("by {} · ", item.author) };
        let size = file_size(item.size);
        ui.label(RichText::new(format!("{by}{} · {} · {}{size}", item.site.name(), item.site.file_kind(), item.license)).color(l.text_dim).small());
        ui.add_space(6.0);
        // The view: square-ish, filling what's left above the buttons.
        let below = 74.0;
        let avail = ui.available_size();
        let side = (avail.x).min(avail.y - below).max(120.0);
        let (rect, response) = ui.allocate_exact_size(Vec2::new(avail.x, side), Sense::drag());
        ui.painter().rect_filled(rect, radius(l.control_radius), Color32::from_rgb(26, 26, 33));
        let square = egui::Rect::from_center_size(rect.center(), Vec2::splat(side));
        let (state3d, texture) = match &info.browse_preview {
            Some((s, t)) => (s.clone(), Some(*t)),
            None => (crate::browse_preview::PreviewState::None, None),
        };
        use crate::browse_preview::PreviewState as P;
        let picture = |ui: &mut Ui| {
            // (The bigger picture once it's here; the tile's until then.)
            if let Some(texture) = state.pictures.get(&item.big).or(state.pictures.get(&item.thumb)) {
                let size = texture.size_vec2();
                let scale = (square.width() / size.x).min(square.height() / size.y);
                let shown = egui::Rect::from_center_size(square.center(), size * scale);
                ui.painter().image(texture.id(), shown, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
            }
        };
        let note = |ui: &mut Ui, text: &str, color: Color32| {
            ui.painter().text(
                rect.center_bottom() - Vec2::new(0.0, 10.0),
                egui::Align2::CENTER_BOTTOM,
                text,
                egui::FontId::proportional(l.text_size * 0.85),
                color,
            );
        };
        match state3d {
            P::Ready => {
                if let Some(texture) = texture {
                    ui.painter().image(texture, square, egui::Rect::from_min_max(egui::pos2(0.0, 0.0), egui::pos2(1.0, 1.0)), Color32::WHITE);
                }
                if response.dragged() {
                    let d = response.drag_delta();
                    actions.push(Action::BrowsePreviewTurn(d.x, d.y));
                }
                note(ui, "Drag to turn", with_alpha(Color32::WHITE, 0.6));
            }
            P::Fetching(done) => {
                picture(ui);
                note(ui, &format!("Getting the 3D model… {:.0}%", done * 100.0), l.accent);
            }
            P::Loading => {
                picture(ui);
                note(ui, "Loading the 3D model…", l.accent);
            }
            P::PictureOnly(why) => {
                picture(ui);
                note(ui, &why, with_alpha(Color32::WHITE, 0.6));
            }
            P::Failed(why) => {
                picture(ui);
                note(ui, &format!("No 3D preview: {why}"), l.warn);
            }
            P::None => picture(ui),
        }
        ui.add_space(8.0);
        item_actions(ui, l, info, &item, actions);
    });
}


/// Places with avatars and props that can't be searched from here (they
/// have no way for a program to ask): what each has, and a button to
/// open it. What's downloaded there is added with "Add avatar" or "Add
/// prop", zip and all. (Only places whose things aren't already found
/// here: Quaternius, Kenney and KayKit come through Poly Pizza.)
const PLACES: [(&str, &str, &str); 3] = [
    ("BOOTH", BOOTH_VRM, "The biggest shop for VRChat and VTuber avatars, many of them free."),
    ("Niconi Solid", "https://3d.nicovideo.jp/", "MMD models (.pmx), free with a Niconico account. Read each model's rules: many forbid changing it or using it to earn."),
    ("Mixamo", "https://www.mixamo.com/", "Adobe's free rigged characters and animations (.fbx), with an Adobe account."),
];

fn more_places(ui: &mut Ui, l: &Look) {
    fold(ui, l, "other-websites", "Other websites", "BOOTH, Niconi Solid, Mixamo", |ui| {
        note(ui, l, "Download on the website, then add the file on the Avatar or Scene and props page. A zip works as it is.");
        for (name, url, what) in PLACES {
            ui.horizontal(|ui| {
                if button(ui, l, format!("Open {name}")).clicked() {
                    ui.ctx().open_url(egui::OpenUrl::new_tab(url));
                }
                ui.add(egui::Label::new(RichText::new(what).color(l.text_dim).small()).wrap());
            });
        }
    });
    ui.add_space(10.0 * l.density);
}
