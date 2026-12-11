//! Making other kinds of character into Snapera's: FBX, glTF, MMD (.pmx),
//! Unity packages and the zips they come in, made into a VRM avatar with
//! bones (moved here from Snapera Live 2026-12-08, so Snapera Live and
//! Snapera Create convert the same way; each app has them built in).
//!
//! - [`import`]: unpacking zips, finding the model, the steps in order.
//! - [`glb_avatar`]: a rigged .glb made into a VRM (bones found by name).
//! - [`fbx_model`], [`pmx_model`], [`unity_package`]: the other kinds.
//! - [`sway`], [`face_guess`], [`decals`]: hair that sways, face shapes
//!   worked out from what they move, painted-on parts kept on the skin.

// (Moved as they were in Live, without rewriting them for these.)
#![allow(unknown_lints, clippy::map_entry, clippy::collapsible_if, clippy::type_complexity, clippy::needless_range_loop, clippy::chunks_exact_to_as_chunks)]

pub mod decals;
pub mod face_guess;
pub mod fbx_model;
pub mod glb_avatar;
pub mod import;
pub mod pmx_model;
pub mod sway;
pub mod unity_package;
