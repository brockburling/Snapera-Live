//! The preview of the output, with its handles for moving props and the
//! camera, and the notes that float over it.

use crate::props::rotate_prop;
use crate::settings::{AttachTarget, Settings};
use crate::ui::theme::{self, bold, Look, radius, with_alpha};
use crate::ui::widgets::{button, primary_button};
use egui::{Align, Context, Layout, RichText, Sense, Ui, Vec2};
use crate::ui::panel::{AXIS_COLORS, Action, CONTROLS_BUTTON_STAYS, Dragging, Locks, PROP_SCALE, PanelInfo, PanelState, Section};
use crate::ui::pages::avatar::pretty_bone;

/// A small floating note over the preview when Snapera Camera isn't
/// installed, with a shortcut to its settings. Close it with × (until next
/// start) or "Don't remind me" (for good).
pub(crate) fn camera_reminder(
    ctx: &Context,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    let v = &info.vcam;
    let show = v.supported
        && !v.installed
        && !v.busy
        && settings.output.remind_camera_install
        && !state.camera_reminder_closed
        && state.section != Section::Output;
    if !show {
        return;
    }
    egui::Area::new(egui::Id::new("camera_reminder"))
        .anchor(egui::Align2::RIGHT_TOP, Vec2::new(-34.0, 104.0))
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            theme::card(l).show(ui, |ui| {
                ui.set_max_width(l.text_size * 22.0);
                ui.horizontal(|ui| {
                    let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
                    ui.painter().circle_filled(dot.center(), 4.5, l.accent);
                    ui.label(
                        RichText::new("Snapera Camera isn't installed")
                            .font(bold(l.text_size))
                            .color(l.text),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(l.text_size * 1.3).color(l.text_faint)).frame(false))
                            .on_hover_text("Hide until next start")
                            .clicked()
                        {
                            state.camera_reminder_closed = true;
                        }
                    });
                });
                ui.label(
                    RichText::new(
                        "Discord, Zoom, Teams and browsers need this to show your avatar as a webcam. You only do this once.",
                    )
                    .color(l.text_faint)
                    .small(),
                );
                ui.add_space(4.0);
                ui.horizontal(|ui| {
                    if primary_button(ui, l, "Set up Snapera Camera").clicked() {
                        state.section = Section::Output;
                    }
                    if ui
                        .add(
                            egui::Button::new(
                                RichText::new("Don't remind me").color(l.text_faint).small(),
                            )
                            .frame(false),
                        )
                        .clicked()
                    {
                        settings.output.remind_camera_install = false;
                    }
                });
            });
        });
}

/// One line of the DLSS prompt: a dot for where it stands, what's needed,
/// and what to do about it.
pub(crate) fn dlss_need(ui: &mut Ui, l: &Look, state: Option<bool>, title: &str, detail: &str, more: impl FnOnce(&mut Ui)) {
    let (color, mark) = match state {
        Some(true) => (l.good, "Ready"),
        Some(false) => (l.warn, "To do"),
        None => (l.text_faint, "Checked once the rest is ready"),
    };
    ui.horizontal(|ui| {
        let (dot, _) = ui.allocate_exact_size(Vec2::splat(10.0), Sense::hover());
        ui.painter().circle_filled(dot.center(), 4.5, color);
        ui.label(RichText::new(title).font(bold(l.text_size)).color(l.text));
        ui.label(RichText::new(mark).color(color).small());
    });
    ui.indent(title, |ui| {
        ui.add(egui::Label::new(RichText::new(detail).color(l.text_dim).small()).wrap());
        ui.horizontal_wrapped(more);
    });
    ui.add_space(6.0);
}

/// What DLSS needs, with where each thing stands on this PC and links for
/// what's missing. Comes up by itself the first time DLSS is chosen while
/// something is still to do, and from "Setup help" beside the upscaler.
pub(crate) fn dlss_help(ctx: &Context, l: &Look, state: &mut PanelState, info: &PanelInfo, actions: &mut Vec<Action>) {
    if !state.dlss_help {
        return;
    }
    let n = info.upscale.dlss;
    let link = |ui: &mut Ui, text: &str, url: &str| {
        ui.hyperlink_to(RichText::new(text).color(l.accent).underline().small(), url)
            .on_hover_text(format!("Opens in your browser: {url}"));
    };
    // Over everything else, which is dimmed behind it. (Cards are see-through
    // glass elsewhere; this one is solid, to read over the preview.)
    ctx.layer_painter(egui::LayerId::new(egui::Order::Middle, egui::Id::new("dlss_help_dim")))
        .rect_filled(ctx.content_rect(), 0.0, with_alpha(egui::Color32::BLACK, 0.5));
    egui::Area::new(egui::Id::new("dlss_help"))
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .order(egui::Order::Foreground)
        .show(ctx, |ui| {
            theme::card(l).fill(with_alpha(l.background, 1.0)).show(ui, |ui| {
                ui.set_max_width(l.text_size * 34.0);
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Setting up DLSS").font(bold(l.text_size * 1.15)).color(l.text));
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if ui
                            .add(egui::Button::new(RichText::new("×").size(l.text_size * 1.3).color(l.text_faint)).frame(false))
                            .clicked()
                        {
                            state.dlss_help = false;
                        }
                    });
                });
                ui.add(
                    egui::Label::new(
                        RichText::new(if n.ready() {
                            "Everything DLSS needs is here."
                        } else {
                            "DLSS is NVIDIA's upscaler. It needs a few things that Snapera can't set up for \
                             you. Until they're all ready, Snapera uses FSR 1 instead."
                        })
                        .color(l.text_dim)
                        .small(),
                    )
                    .wrap(),
                );
                ui.add_space(8.0);
                let card = n.card_checked().then_some(n.available);
                dlss_need(
                    ui,
                    l,
                    card,
                    "A GeForce RTX graphics card",
                    "DLSS runs on NVIDIA GeForce RTX cards (20 series and newer). Other cards can use FSR.",
                    |ui| link(ui, "About DLSS and the cards that have it", crate::dlss::CARDS_URL),
                );
                dlss_need(
                    ui,
                    l,
                    card,
                    "A current NVIDIA driver",
                    "An old driver can stop DLSS from starting. NVIDIA's app updates it, or download the \
                     newest one.",
                    |ui| link(ui, "NVIDIA's driver downloads", crate::dlss::DRIVERS_URL),
                );
                dlss_need(
                    ui,
                    l,
                    Some(n.built_in),
                    "Snapera Live with DLSS",
                    if n.built_in {
                        "This copy of Snapera Live includes DLSS."
                    } else {
                        "This copy of Snapera Live was made without DLSS. You need the copy that includes it. \
                         (Building it yourself: start it with .\\run-dlss.cmd in the Snapera folder. Plain \
                         \"cargo run\" or \"cargo build\" makes the copy without DLSS again. See \
                         third_party\\README.md.)"
                    },
                    |_| {},
                );
                use crate::dlss::Fetch;
                let fetched = info.dlss_fetch == Fetch::Done;
                dlss_need(
                    ui,
                    l,
                    Some(n.library || fetched),
                    &format!("{} beside the program", crate::dlss::LIBRARY),
                    if n.library || fetched {
                        "NVIDIA's DLSS library is where it should be."
                    } else if n.built_in {
                        "NVIDIA's DLSS library has to be in the same folder as the Snapera Live program, and it isn't \
                         there. Snapera can download it from NVIDIA for you (about 30 MB)."
                    } else {
                        "NVIDIA's DLSS library has to be in the same folder as the Snapera Live program. It comes with \
                         the copy of Snapera Live that includes DLSS."
                    },
                    |ui| {
                        if n.library || fetched || !n.built_in {
                            return;
                        }
                        match &info.dlss_fetch {
                            Fetch::Running(done) => {
                                let percent = *done as f32 / crate::dlss::FETCH_BYTES as f32 * 100.0;
                                ui.label(
                                    RichText::new(format!("Downloading from NVIDIA… {percent:.0}%"))
                                        .color(l.accent)
                                        .small(),
                                );
                            }
                            other => {
                                if primary_button(ui, l, "Download from NVIDIA").clicked() {
                                    actions.push(Action::FetchDlssLibrary);
                                }
                                link(ui, "NVIDIA's license", crate::dlss::LICENSE_URL);
                                if button(ui, l, "Open Snapera's folder").clicked() {
                                    actions.push(Action::OpenProgramFolder);
                                }
                                if let Fetch::Failed(why) = other {
                                    ui.end_row();
                                    ui.label(RichText::new(why).color(l.warn).small());
                                }
                            }
                        }
                    },
                );
                // (Once fetched, it's used from the next start.)
                let restart_done = n.vulkan && !fetched;
                dlss_need(
                    ui,
                    l,
                    Some(restart_done),
                    "Start Snapera Live again",
                    if fetched {
                        "The library is downloaded. Close Snapera Live and start it again: DLSS starts with it."
                    } else if n.vulkan {
                        "Snapera is running on the Vulkan renderer, which DLSS needs."
                    } else {
                        "DLSS needs the Vulkan renderer, which is picked when Snapera starts. With DLSS chosen, \
                         close Snapera Live and start it again."
                    },
                    |_| {},
                );
                ui.horizontal(|ui| {
                    if primary_button(ui, l, "Close").clicked() {
                        state.dlss_help = false;
                    }
                    ui.label(
                        RichText::new("To see this again: Output, Speed, Setup help.")
                            .color(l.text_faint)
                            .small(),
                    );
                });
            });
        });
}

/// Largest rectangle with the aspect ratio of `size` that fits in `area`, centered.
pub(crate) fn fit(area: egui::Rect, size: Vec2) -> egui::Rect {
    if size.x <= 0.0 || size.y <= 0.0 {
        return area;
    }
    let scale = (area.width() / size.x).min(area.height() / size.y);
    egui::Rect::from_center_size(area.center(), size * scale)
}

pub(crate) fn output_image(ui: &mut Ui, rect: egui::Rect, info: &PanelInfo, rounding: egui::CornerRadius) {
    if let Some((texture, size)) = info.output {
        let image_rect = fit(rect, size);
        ui.put(
            image_rect,
            egui::Image::new(egui::load::SizedTexture::new(texture, image_rect.size()))
                .corner_radius(rounding),
        );
    }
}

/// Over the picture: where it goes and how fast at the top left; the
/// avatar, props and camera locks at the top right.
fn picture_labels(ui: &mut Ui, l: &Look, image: egui::Rect, settings: &mut Settings, info: &PanelInfo) {
    let to = if settings.output.raw_camera {
        "Your webcam"
    } else {
        match settings.output.output_to() {
            crate::settings::OutputTo::Camera => "Snapera Camera",
            crate::settings::OutputTo::Window => "OBS window",
            crate::settings::OutputTo::Spout => "Spout",
        }
    };
    let text = format!("{to} · {} × {} · {:.0} fps", settings.output.width, settings.output.height, info.output_fps);
    let font = egui::FontId::proportional(l.text_size * 0.9);
    let galley = ui.painter().layout_no_wrap(text, font, egui::Color32::WHITE);
    let chip = egui::Rect::from_min_size(image.left_top() + Vec2::new(10.0, 10.0), galley.size() + Vec2::new(20.0, 10.0));
    // (Only where it leaves room for the locks.)
    if chip.right() < image.right() - l.text_size * 22.0 {
        ui.painter().rect_filled(chip, radius(l.control_radius), egui::Color32::from_black_alpha(150));
        ui.painter().galley(chip.min + Vec2::new(10.0, 5.0), galley, egui::Color32::WHITE);
    }
    let bar = egui::Rect::from_min_max(
        egui::pos2(image.left() + 10.0, image.top() + 8.0),
        egui::pos2(image.right() - 8.0, image.top() + 8.0 + ui.spacing().interact_size.y + 6.0),
    );
    ui.scope_builder(egui::UiBuilder::new().max_rect(bar).layout(Layout::right_to_left(Align::Center)), |ui| {
        lock_button(ui, l, Locks::Camera, &mut settings.scene.camera_locked);
        lock_button(ui, l, Locks::Scene, &mut settings.scene.locked);
        lock_button(ui, l, Locks::Avatar, &mut settings.avatar.locked);
    });
}

/// In a card whose settings a lock holds: "Locked", and where to unlock it.
pub(crate) fn locked_note(ui: &mut Ui, l: &Look, locked: bool, what: Locks) {
    if !locked {
        return;
    }
    let name = match what {
        Locks::Avatar => "Avatar",
        Locks::Scene => "Props",
        Locks::Camera => "Camera",
    };
    ui.label(RichText::new("Locked").color(l.accent))
        .on_hover_text(format!("Unlock it with the {name} button at the top right of the picture."));
}

/// One of the locks: its name, and a padlock and orange while locked.
pub(crate) fn lock_button(ui: &mut Ui, l: &Look, what: Locks, locked: &mut bool) {
    let (name, hint) = match what {
        Locks::Avatar => ("Avatar", "Lock the avatar's place, size and turn: no dragging, and its sliders greyed out"),
        Locks::Scene => (
            "Props",
            "Lock the props where they are: no dragging, no arrows or circles, no resizing, re-attaching or \
             deleting. Showing and hiding them still works.",
        ),
        Locks::Camera => (
            "Camera",
            "Lock the camera where it is: no turning, sliding or zooming by mouse over the picture, and its \
             Framing sliders greyed out. Loading a scene still brings its camera.",
        ),
    };
    let font = egui::FontId::proportional(l.text_size * 0.92);
    let galley = ui.painter().layout_no_wrap(name.to_owned(), font, egui::Color32::WHITE);
    let icon = l.text_size * 0.95;
    let h = ui.spacing().interact_size.y;
    let size = Vec2::new(galley.size().x + icon + 26.0, h);
    let (rect, response) = ui.allocate_exact_size(size, Sense::click());
    if response.clicked() {
        *locked = !*locked;
    }
    let (fill, ink) = if *locked {
        (l.accent, l.on_accent)
    } else if response.hovered() {
        (egui::Color32::from_black_alpha(190), egui::Color32::WHITE)
    } else {
        (egui::Color32::from_black_alpha(150), egui::Color32::from_white_alpha(220))
    };
    let painter = ui.painter();
    painter.rect_filled(rect, radius(l.control_radius), fill);
    let at = rect.left_center() + Vec2::new(10.0 + icon / 2.0, 0.0);
    let symbol = match (what, *locked) {
        (_, true) => snapera_shared::look::icons::Icon::Lock,
        (Locks::Avatar, false) => snapera_shared::look::icons::Icon::Avatar,
        (Locks::Scene, false) => snapera_shared::look::icons::Icon::Scene,
        (Locks::Camera, false) => snapera_shared::look::icons::Icon::Camera,
    };
    snapera_shared::look::icons::paint(painter, symbol, at, icon, ink);
    painter.galley(egui::pos2(at.x + icon / 2.0 + 6.0, rect.center().y - galley.size().y / 2.0), galley, ink);
    response.on_hover_text(if *locked { format!("{name} locked: click to unlock") } else { hint.to_owned() });
    ui.add_space(4.0);
}

/// Distance from a point to the line piece a-b.
pub(crate) fn distance_to_piece(p: egui::Pos2, a: egui::Pos2, b: egui::Pos2) -> f32 {
    let ab = b - a;
    let t = if ab.length_sq() > 0.0 { ((p - a).dot(ab) / ab.length_sq()).clamp(0.0, 1.0) } else { 0.0 };
    (a + ab * t).distance(p)
}

/// How far a prop's position setting changes along an axis for a mouse
/// move of `delta`, when one unit of the setting moves it `per_unit` on
/// screen. Nothing for an axis that points straight at the camera.
pub(crate) fn along_axis(delta: Vec2, per_unit: Vec2) -> f32 {
    let len = per_unit.length_sq();
    if len < 4.0 { 0.0 } else { delta.dot(per_unit) / len }
}

/// The turn (radians) for a mouse move from `from` to `to` around `center`,
/// about an axis that points toward the camera (+) or away from it (-).
pub(crate) fn turn_around(center: egui::Pos2, from: egui::Pos2, to: egui::Pos2, toward: f32) -> f32 {
    let (a, b) = (from - center, to - center);
    if a.length_sq() < 1.0 || b.length_sq() < 1.0 {
        return 0.0;
    }
    // Screen y runs downward: counterclockwise as seen is negative here.
    let angle = (a.x * b.y - a.y * b.x).atan2(a.dot(b));
    if toward >= 0.0 { -angle } else { angle }
}

/// The selected prop's handles over the output preview: arrows to move it
/// along each axis, circles to turn it, and (while attaching) the spots it
/// can be attached to. Returns whether the mouse is theirs this frame.
pub(crate) fn prop_handles(
    ui: &mut Ui,
    image: egui::Rect,
    response: &egui::Response,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) -> bool {
    if settings.scene.locked {
        state.attaching = None;
        return false;
    }
    let g = &info.gizmo;
    let Some(id) = g.id.filter(|id| state.selected_prop == Some(*id) && state.section == Section::Scene) else {
        state.attaching = None;
        if matches!(state.dragging, Some(Dragging::Axis(..) | Dragging::Ring(..))) {
            state.dragging = None;
        }
        return false;
    };
    let at = |uv: [f32; 2]| image.min + Vec2::new(uv[0] * image.width(), uv[1] * image.height());
    let scale = |uv: [f32; 2]| Vec2::new(uv[0] * image.width(), uv[1] * image.height());
    let origin = at(g.origin);
    let painter = ui.painter().with_clip_rect(image);
    let mouse = response.hover_pos().or_else(|| response.interact_pointer_pos());

    // Attaching: spots to click.
    if state.attaching == Some(id) {
        let mut chosen = None;
        let font = egui::FontId::proportional(12.0);
        let scene_spot = egui::Rect::from_min_size(image.min + Vec2::splat(10.0), Vec2::new(150.0, 26.0));
        let over_scene = mouse.is_some_and(|m| scene_spot.contains(m));
        painter.rect_filled(scene_spot, 6.0, if over_scene { egui::Color32::from_rgb(70, 110, 220) } else { egui::Color32::from_black_alpha(170) });
        painter.text(scene_spot.center(), egui::Align2::CENTER_CENTER, "Scene (not attached)", font.clone(), egui::Color32::WHITE);
        if over_scene {
            chosen = Some(AttachTarget::Scene);
        }
        let nearest = mouse
            .and_then(|m| {
                g.spots
                    .iter()
                    .map(|s| (at(s.at).distance(m), s))
                    .min_by(|a, b| a.0.total_cmp(&b.0))
            })
            .filter(|(d, _)| *d < 22.0 && !over_scene)
            .map(|(_, s)| s);
        for spot in &g.spots {
            let p = at(spot.at);
            let hot = nearest.is_some_and(|n| n == spot);
            let color = match spot.target {
                AttachTarget::Prop(_) => egui::Color32::from_rgb(245, 180, 60),
                _ => egui::Color32::from_rgb(90, 170, 255),
            };
            painter.circle_filled(p, if hot { 9.0 } else { 6.0 }, color);
            painter.circle_stroke(p, if hot { 9.0 } else { 6.0 }, egui::Stroke::new(1.5_f32, egui::Color32::WHITE));
            // Every spot is named; the one under the mouse stands out.
            let name = match &spot.target {
                AttachTarget::Bone(bone) => pretty_bone(bone),
                _ => spot.name.clone(),
            };
            let size = if hot { 13.0 } else { 10.5 };
            let text = painter.layout_no_wrap(name, egui::FontId::proportional(size), egui::Color32::WHITE);
            let pos = p + Vec2::new(12.0, -text.size().y / 2.0);
            let back = egui::Color32::from_black_alpha(if hot { 220 } else { 120 });
            painter.rect_filled(egui::Rect::from_min_size(pos, text.size()).expand(3.0), 4.0, back);
            painter.galley(pos, text, egui::Color32::WHITE);
            if hot {
                chosen = Some(spot.target.clone());
            }
        }
        if response.clicked() {
            match chosen {
                Some(to) => state.attach_picked = Some((id, to)),
                None => state.attaching = None,
            }
        }
        if ui.input(|i| i.key_pressed(egui::Key::Escape)) {
            state.attaching = None;
        }
        return true;
    }

    // The handles: circles to turn, arrows to move.
    let rings: [Vec<egui::Pos2>; 3] = std::array::from_fn(|i| g.rings[i].iter().map(|p| at(*p)).collect());
    let tips: [egui::Pos2; 3] = std::array::from_fn(|i| at(g.tips[i]));
    let mut over = None;
    if state.dragging.is_none()
        && let Some(m) = mouse
    {
        for (i, tip) in tips.iter().enumerate() {
            if tip.distance(m) < 11.0 || distance_to_piece(m, origin + (*tip - origin) * 0.25, *tip) < 5.0 {
                over = Some(Dragging::Axis(id, i));
            }
        }
        if over.is_none() {
            let ring = (0..3)
                .filter_map(|i| {
                    rings[i]
                        .windows(2)
                        .map(|w| distance_to_piece(m, w[0], w[1]))
                        .min_by(f32::total_cmp)
                        .map(|d| (d, i))
                })
                .min_by(|a, b| a.0.total_cmp(&b.0))
                .filter(|(d, _)| *d < 6.0);
            over = ring.map(|(_, i)| Dragging::Ring(id, i));
        }
    }
    let active = match state.dragging {
        Some(d @ (Dragging::Axis(..) | Dragging::Ring(..))) => Some(d),
        _ => over,
    };
    for i in 0..3 {
        let hot = active == Some(Dragging::Ring(id, i));
        let stroke = egui::Stroke::new(if hot { 3.0_f32 } else { 1.5 }, AXIS_COLORS[i].gamma_multiply(if hot { 1.0 } else { 0.75 }));
        painter.add(egui::Shape::line(rings[i].clone(), stroke));
    }
    for i in 0..3 {
        let hot = active == Some(Dragging::Axis(id, i));
        let dir = tips[i] - origin;
        if dir.length() < 6.0 {
            continue;
        }
        let stroke = egui::Stroke::new(if hot { 4.0_f32 } else { 2.5 }, AXIS_COLORS[i]);
        painter.line_segment([origin, tips[i]], stroke);
        painter.circle_filled(tips[i], if hot { 7.0 } else { 5.0 }, AXIS_COLORS[i]);
        painter.text(
            tips[i] + dir.normalized() * 12.0,
            egui::Align2::CENTER_CENTER,
            ["X", "Y", "Z"][i],
            egui::FontId::proportional(11.0),
            egui::Color32::WHITE,
        );
    }
    painter.circle_filled(origin, 3.5, egui::Color32::WHITE);

    if response.drag_started()
        && let Some(grabbed) = over
    {
        state.dragging = Some(grabbed);
    }
    let delta = response.drag_delta();
    let prop = settings.props.iter_mut().find(|p| p.id == id);
    match (state.dragging, prop) {
        (Some(Dragging::Axis(_, i)), Some(prop)) => {
            prop.position[i] += along_axis(delta, scale(g.per_unit[i]));
        }
        (Some(Dragging::Ring(_, i)), Some(prop)) => {
            if let Some(m) = response.interact_pointer_pos()
                && delta != Vec2::ZERO
            {
                rotate_prop(prop, i, turn_around(origin, m - delta, m, g.toward[i]));
            }
        }
        _ => {}
    }
    let ours = matches!(state.dragging, Some(Dragging::Axis(..) | Dragging::Ring(..)));
    if ours && !response.dragged() {
        state.dragging = None;
    }
    if ours || over.is_some() {
        ui.ctx().set_cursor_icon(if ours { egui::CursorIcon::Grabbing } else { egui::CursorIcon::Grab });
        return true;
    }
    false
}

/// The camera by mouse, over the preview: the right button held turns it
/// round the avatar, the middle one (or Shift with the right) slides it,
/// and Shift with the wheel brings it nearer or farther. It writes the
/// scene's Framing, as the sliders do. Returns whether it has the mouse.
pub(crate) fn camera_by_mouse(ui: &mut Ui, image: egui::Rect, response: &egui::Response, settings: &mut Settings) -> bool {
    if settings.scene.camera_locked {
        return false;
    }
    let held_id = ui.id().with("camera_by_mouse");
    let (right, middle, shift, delta, scroll, at) = ui.input(|i| {
        (
            i.pointer.button_down(egui::PointerButton::Secondary),
            i.pointer.button_down(egui::PointerButton::Middle),
            i.modifiers.shift,
            i.pointer.delta(),
            i.smooth_scroll_delta,
            i.pointer.hover_pos(),
        )
    });
    // It starts over the picture, and then goes on wherever the mouse is.
    let was: bool = ui.data(|d| d.get_temp(held_id)).unwrap_or(false);
    let over = response.hovered() || at.is_some_and(|p| image.contains(p) && response.contains_pointer());
    let held = (right || middle) && (was || over);
    if held != was {
        ui.data_mut(|d| d.insert_temp(held_id, held));
    }
    let o = &mut settings.output;
    if held && delta != Vec2::ZERO {
        if middle || shift {
            // (As far as the picture moves at the avatar's distance.)
            let per_point = 2.0 * o.camera_distance.max(0.1) * (o.camera_fov.to_radians() / 2.0).tan() / image.height().max(1.0);
            o.camera_side = (o.camera_side - delta.x * per_point).clamp(-2.0, 2.0);
            o.camera_height = (o.camera_height + delta.y * per_point).clamp(0.0, 2.5);
        } else {
            let mut yaw = o.camera_yaw - delta.x * 0.4;
            if yaw > 180.0 {
                yaw -= 360.0;
            } else if yaw < -180.0 {
                yaw += 360.0;
            }
            o.camera_yaw = yaw;
            o.camera_pitch = (o.camera_pitch + delta.y * 0.3).clamp(-60.0, 60.0);
        }
    }
    // (Shift turns the wheel sideways on some systems.)
    let wheel = if scroll.y != 0.0 { scroll.y } else { scroll.x };
    let zoomed = over && shift && wheel != 0.0;
    if zoomed {
        o.camera_distance = (o.camera_distance * (1.0 - wheel * 0.002)).clamp(0.3, 6.0);
    }
    if held {
        ui.ctx().set_cursor_icon(if middle || shift { egui::CursorIcon::Move } else { egui::CursorIcon::Grabbing });
    }
    held || zoomed
}

/// Moves or resizes the avatar by dragging or scrolling over the preview.
/// Dragging in the output preview moves the prop under the mouse, or else
/// the avatar (unless its position is locked). Scrolling resizes whichever
/// is under the mouse; clicking a prop opens it under Scene and props.
pub(crate) fn drag_preview(
    ui: &mut Ui,
    image: egui::Rect,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    let response = ui.interact(image, ui.id().with("drag_preview"), Sense::click_and_drag());
    if camera_by_mouse(ui, image, &response, settings) {
        return;
    }
    if prop_handles(ui, image, &response, settings, state, info) {
        return;
    }
    // Ask what's under the mouse (not mid-drag, so the target stays put).
    if let Some(p) = response.hover_pos()
        && state.dragging.is_none()
    {
        state.hover_request = Some([
            (p.x - image.left()) / image.width().max(1.0),
            (p.y - image.top()) / image.height().max(1.0),
        ]);
    }
    let hovered = info
        .prop_hover
        .filter(|h| settings.props.iter().any(|p| p.id == h.id && p.visible));
    let locked = settings.avatar.locked;
    let scene_locked = settings.scene.locked;
    if response.drag_started() {
        state.dragging = match hovered {
            Some(h) => {
                state.selected_prop = Some(h.id);
                (!scene_locked).then_some(Dragging::Prop(h))
            }
            None if !locked => Some(Dragging::Avatar),
            None => None,
        };
    }
    let fov = (settings.output.camera_fov.to_radians() / 2.0).tan();
    let delta = response.drag_delta();
    match state.dragging {
        Some(Dragging::Avatar) if delta != Vec2::ZERO => {
            let o = &settings.output;
            // Meters per point at the avatar's distance from the camera.
            let depth = (o.camera_distance - settings.avatar.position[2]).max(0.1);
            let per_point = 2.0 * depth * fov / image.height().max(1.0);
            let p = &mut settings.avatar.position;
            p[0] += delta.x * per_point;
            p[1] -= delta.y * per_point;
        }
        Some(Dragging::Axis(..) | Dragging::Ring(..)) => {}
        Some(Dragging::Prop(h)) if delta != Vec2::ZERO => {
            let per_point = 2.0 * h.depth * fov / image.height().max(1.0);
            let (dx, dy) = (delta.x * per_point, -delta.y * per_point);
            if let Some(prop) = settings.props.iter_mut().find(|p| p.id == h.id) {
                for i in 0..3 {
                    prop.position[i] += h.right[i] * dx + h.up[i] * dy;
                }
            }
        }
        _ => {}
    }
    if !response.dragged() {
        state.dragging = None;
    }
    if response.clicked()
        && let Some(h) = hovered
    {
        state.selected_prop = Some(h.id);
        state.section = Section::Scene;
        state.tabs.scene = crate::ui::panel::SceneTab::Props;
    }
    if response.hovered() {
        // Plain scroll resizes; Ctrl + scroll is the interface zoom.
        let (scroll, ctrl) = ui.input(|i| (i.smooth_scroll_delta.y, i.modifiers.command));
        if scroll != 0.0 && !ctrl {
            let factor = 1.0 + scroll * 0.002;
            if let Some(h) = hovered {
                if !scene_locked
                    && let Some(prop) = settings.props.iter_mut().find(|p| p.id == h.id)
                {
                    prop.scale = (prop.scale * factor).clamp(PROP_SCALE.0, PROP_SCALE.1);
                }
            } else if !locked {
                let s = &mut settings.avatar.scale;
                *s = (*s * factor).clamp(0.2, 3.0);
            }
        }
    }
    let movable = if hovered.is_some() { !scene_locked } else { !locked };
    let cursor = if state.dragging.is_some() {
        egui::CursorIcon::Grabbing
    } else if movable {
        egui::CursorIcon::Grab
    } else {
        egui::CursorIcon::Default
    };
    let response = response.on_hover_cursor(cursor);
    if let Some(h) = hovered
        && state.dragging.is_none()
    {
        let name = settings
            .props
            .iter()
            .find(|p| p.id == h.id)
            .map_or("Prop", |p| p.name.as_str());
        response.on_hover_text(if scene_locked {
            format!("{name}: props are locked · click to select")
        } else {
            format!("{name}: drag to move · scroll to resize · click to edit")
        });
    } else if locked && state.dragging.is_none() {
        response.on_hover_text(if scene_locked {
            "The avatar and props are locked"
        } else {
            "The avatar is locked. Props can still be moved."
        });
    }
}

pub(crate) fn output_card(
    ui: &mut Ui,
    l: &Look,
    settings: &mut Settings,
    state: &mut PanelState,
    info: &PanelInfo,
) {
    let frame = theme::card(l);
    let inner = frame.show(ui, |ui| {
        ui.set_min_width(ui.available_width());
        // A line above the picture only while there's something to say.
        if let Some(why) = &info.avatar_failed {
            ui.label(RichText::new("This avatar couldn't be read: pick another on the Avatar page").color(l.warn))
                .on_hover_text(why.as_str());
        } else if info.avatar_loading {
            ui.label(RichText::new("Loading the avatar…").color(l.accent));
            ui.ctx().request_repaint();
        } else if let Some((waiting, total)) = info.props_loading {
            ui.label(RichText::new(format!("Loading props: {} of {total}", total - waiting)).color(l.accent))
                .on_hover_text("The avatar and props appear together once everything has loaded");
            ui.ctx().request_repaint();
        }
        let full = ui.available_rect_before_wrap();
        // The picture across the card's width, at the top, and the shortcuts
        // under it: no empty band above or below.
        let size = info.output.map_or(Vec2::new(16.0, 9.0), |(_, s)| s);
        let room_for_shortcuts = (l.text_size * 1.55 + 6.0) * 2.0 + 24.0;
        let tall = (full.width() * size.y / size.x.max(1.0)).min((full.height() - room_for_shortcuts).max(full.height() * 0.5));
        let area = egui::Rect::from_min_size(full.min, Vec2::new(full.width(), tall));
        // Background color behind the image, so letterboxing matches it.
        ui.painter().rect_filled(
            fit(area, info.output.map_or(area.size(), |(_, s)| s)),
            radius(l.control_radius),
            // (A see-through output shows over a neutral grey here.)
            if settings.output.transparent {
                egui::Color32::from_gray(48)
            } else {
                theme::rgb(settings.output.background)
            },
        );
        output_image(ui, area, info, radius(l.control_radius));
        let image = fit(area, info.output.map_or(area.size(), |(_, s)| s));
        drag_preview(ui, image, settings, state, info);
        picture_labels(ui, l, image, settings, info);
        let under = egui::Rect::from_min_max(egui::pos2(full.left(), area.bottom()), full.max);
        let bottom = shortcuts_legend(ui, l, under, settings);
        ui.allocate_rect(egui::Rect::from_min_max(full.min, egui::pos2(full.right(), bottom)), Sense::hover());
    });
    theme::paint_rim(ui.painter(), inner.response.rect, l);
}

/// Only the output, filling the window. Letterbox bars use the background
/// color, so a chroma key in OBS removes them too.
pub(crate) fn clean_output(ctx: &Context, l: &Look, settings: &mut Settings, state: &mut PanelState, info: &PanelInfo) {
    let background = theme::rgb(settings.output.background);
    egui::CentralPanel::default()
        .frame(egui::Frame::NONE.fill(background))
        .show(ctx, |ui| {
            let area = ui.max_rect();
            output_image(ui, area, info, egui::CornerRadius::ZERO);
            show_controls_button(ui, l, area, settings, state);
        });
}

/// How visible the "show controls" button is (0 to 1), for the time since
/// the mouse last moved over the window: there while it moves, then fading
/// out, so it isn't in what OBS captures.
pub(crate) fn controls_button_alpha(since_moved: f32, mouse_inside: bool) -> f32 {
    if !mouse_inside {
        return 0.0;
    }
    ((CONTROLS_BUTTON_STAYS - since_moved) / 0.5).clamp(0.0, 1.0)
}

/// While only the output shows: a small button that brings the controls
/// back (like F1). Drag it to move it; it remembers where it was put.
pub(crate) fn show_controls_button(ui: &mut Ui, l: &Look, area: egui::Rect, settings: &mut Settings, state: &mut PanelState) {
    let (since_moved, mouse) = ui.input(|i| (i.pointer.time_since_last_movement(), i.pointer.latest_pos()));
    let dragging = ui.ctx().is_being_dragged(ui.id().with("show_controls"));
    let alpha = if dragging {
        1.0
    } else {
        controls_button_alpha(since_moved, mouse.is_some_and(|p| area.contains(p)))
    };
    if alpha <= 0.0 {
        return;
    }
    let text = "Show controls";
    let font = egui::FontId::proportional(l.text_size * 0.9);
    let galley = ui.painter().layout_no_wrap(text.to_owned(), font, l.text);
    let size = galley.size() + Vec2::new(22.0, 12.0);
    // Its place is kept as a share of the window, so it stays put when the
    // window changes size; always wholly inside.
    let [fx, fy] = settings.output.controls_button;
    let room = (area.size() - size).max(Vec2::ZERO);
    let at = area.min + Vec2::new(fx.clamp(0.0, 1.0) * room.x, fy.clamp(0.0, 1.0) * room.y);
    let rect = egui::Rect::from_min_size(at, size);
    let response = ui
        .interact(rect, ui.id().with("show_controls"), Sense::click_and_drag())
        .on_hover_cursor(egui::CursorIcon::PointingHand)
        .on_hover_text("Click to show the controls (or press F1). Drag to move this button.");
    if response.dragged() {
        let moved = at + response.drag_delta() - area.min;
        settings.output.controls_button = [
            if room.x > 0.0 { (moved.x / room.x).clamp(0.0, 1.0) } else { fx },
            if room.y > 0.0 { (moved.y / room.y).clamp(0.0, 1.0) } else { fy },
        ];
    }
    if response.clicked() {
        state.clean = false;
    }
    let strength = alpha * if response.hovered() || dragging { 1.0 } else { 0.9 };
    let painter = ui.painter();
    painter.rect_filled(rect, size.y / 2.0, with_alpha(egui::Color32::BLACK, 0.72 * strength));
    painter.rect_stroke(
        rect,
        size.y / 2.0,
        egui::Stroke::new(1.0_f32, with_alpha(egui::Color32::WHITE, 0.35 * strength)),
        egui::StrokeKind::Inside,
    );
    painter.galley_with_override_text_color(
        rect.center() - galley.size() / 2.0,
        galley,
        with_alpha(egui::Color32::WHITE, strength),
    );
}

/// Keyboard and mouse shortcuts, as a compact strip of key chips under the
/// preview (wrapping on narrow windows). H or a click hides it. Where it
/// ends, down the screen.
pub(crate) fn shortcuts_legend(ui: &mut Ui, l: &Look, area: egui::Rect, settings: &mut Settings) -> f32 {
    let painter = ui.painter_at(area);
    let font = egui::FontId::proportional(l.text_size * 0.76);
    let key_font = bold(l.text_size * 0.72);
    let h = (l.text_size * 1.55).round();
    let gap = 6.0;
    let margin = 10.0;

    if !settings.theme.show_shortcuts {
        let r = ui.put(
            egui::Rect::from_min_size(area.left_top() + Vec2::new(margin, margin), Vec2::new(l.text_size * 7.5, h)),
            egui::Button::new(RichText::new("Shortcuts (H)").font(font).color(l.text_dim))
                .fill(with_alpha(l.glass_strong, 0.9))
                .corner_radius(radius(h / 2.0)),
        );
        if r.clicked() {
            settings.theme.show_shortcuts = true;
        }
        return r.rect.bottom() + margin;
    }

    let mut keys: Vec<(&str, &str)> = vec![
        ("F1", "Hide controls"),
        ("Ctrl + Z", "Undo"),
        ("T", "Tracking"),
        ("C", "Line up face"),
        ("R", "Turn around"),
    ];
    keys.extend([("Drag", "Move"), ("Scroll", "Resize"), ("Click prop", "Edit it")]);
    if !settings.scene.camera_locked {
        keys.extend([("Right-drag", "Turn camera"), ("Middle-drag", "Slide camera"), ("Shift + scroll", "Camera distance")]);
    }
    keys.extend([("Ctrl + scroll", "Size of controls"), ("H", "Hide these keys")]);

    // Lay the chips out left to right, wrapping.
    let chips: Vec<_> = keys
        .iter()
        .map(|(key, what)| {
            let k = ui.fonts_mut(|f| f.layout_no_wrap((*key).to_owned(), key_font.clone(), l.text));
            let t = ui.fonts_mut(|f| f.layout_no_wrap((*what).to_owned(), font.clone(), l.text_dim));
            let w = k.size().x + t.size().x + 26.0;
            (k, t, w)
        })
        .collect();
    let max_w = (area.width() - margin * 2.0).max(60.0);
    let mut rows: Vec<Vec<usize>> = vec![Vec::new()];
    let mut x = 0.0;
    for (i, (_, _, w)) in chips.iter().enumerate() {
        if x > 0.0 && x + w > max_w {
            rows.push(Vec::new());
            x = 0.0;
        }
        if let Some(r) = rows.last_mut() {
            r.push(i);
        }
        x += w + gap;
    }
    let mut bounds = egui::Rect::NOTHING;
    for (row_index, row) in rows.iter().enumerate() {
        let y = area.top() + margin + row_index as f32 * (h + gap);
        let mut x = area.left() + margin;
        for &i in row {
            let (k, t, w) = &chips[i];
            let rect = egui::Rect::from_min_size(egui::pos2(x, y), Vec2::new(*w, h));
            bounds = bounds.union(rect);
            painter.rect(
                rect,
                radius(h / 2.0),
                with_alpha(l.glass_strong, 0.9),
                egui::Stroke::new(1.0_f32, l.edge),
                egui::StrokeKind::Inside,
            );
            let key = egui::Rect::from_min_size(
                egui::pos2(rect.left() + 4.0, rect.top() + 3.0),
                Vec2::new(k.size().x + 10.0, h - 6.0),
            );
            painter.rect_filled(key, radius((h - 6.0) / 2.0), l.control);
            painter.galley(
                egui::pos2(key.left() + 5.0, key.center().y - k.size().y / 2.0),
                k.clone(),
                l.text,
            );
            painter.galley(
                egui::pos2(key.right() + 6.0, rect.center().y - t.size().y / 2.0),
                t.clone(),
                l.text_dim,
            );
            x += w + gap;
        }
    }
    if ui
        .interact(bounds, ui.id().with("shortcuts"), Sense::click())
        .on_hover_text("Click or press H to hide")
        .clicked()
    {
        settings.theme.show_shortcuts = false;
    }
    bounds.bottom() + margin
}
