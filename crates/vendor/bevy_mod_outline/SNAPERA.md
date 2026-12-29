# bevy_mod_outline 0.12.1, with one change

This is the crate as published on crates.io (version 0.12.1, MIT or
Apache-2.0: see the licence files here), without its examples, with one
change in `src/pipeline_key.rs`: the stencil pass keeps the view's motion
vector prepass in its pipeline key.

Why: without it, drawing a skinned mesh that has an outline in a view with
a motion vector prepass (DLSS, FSR) stops the program with a wgpu
validation error ("skinned_motion_mesh_bind_group ... is not compatible
with ... skinned_mesh_layout ... of RenderPipeline outline_pipeline"). Seen
with a VRoid avatar with outlines and DLSS on, Snapera Live 1.5.0.

The workspace's Cargo.toml uses this copy in place of the published one
(`[patch.crates-io]`). When a later version of the crate has this fixed,
this folder and that patch can go.
