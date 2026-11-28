//! Keeps other apps' overlays out of Snapera.
//!
//! Game overlays and recorders (Overwolf, Steam, Discord, OBS's game
//! capture, frame counters…) hook into every graphics program: as Vulkan
//! "implicit layers" that sit between Snapera and the graphics driver, and
//! as DLLs pushed in through Windows' old extension points. Snapera needs
//! none of them (OBS takes its output through Spout or window capture), and
//! they can stall it: a freeze snapshot on 2026-11-27 had three loaded.
//!
//! `SNAPERA_ALLOW_OVERLAYS=1` lets them in again.

/// Run first thing in `main`, before any thread starts.
pub fn keep_out() {
    if std::env::var_os("SNAPERA_ALLOW_OVERLAYS").is_some() {
        return;
    }
    // The Vulkan loader (1.3.234 and later) skips every implicit layer.
    // (Snapera picks its graphics card itself, so the GPU-switching layers
    // aren't needed either.)
    if std::env::var_os("VK_LOADER_LAYERS_DISABLE").is_none() {
        // SAFETY: called before any other thread exists.
        unsafe { std::env::set_var("VK_LOADER_LAYERS_DISABLE", "~implicit~") };
    }
    #[cfg(windows)]
    block_extension_points();
}

/// No DLLs from AppInit_DLLs, global window hooks or old input methods.
#[cfg(windows)]
fn block_extension_points() {
    use windows::Win32::System::SystemServices::PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY;
    use windows::Win32::System::Threading::{ProcessExtensionPointDisablePolicy, SetProcessMitigationPolicy};
    let mut policy = PROCESS_MITIGATION_EXTENSION_POINT_DISABLE_POLICY::default();
    policy.Anonymous.Flags = 1; // DisableExtensionPoints
    // SAFETY: the policy lives for the call and its size is given.
    let _ = unsafe {
        SetProcessMitigationPolicy(
            ProcessExtensionPointDisablePolicy,
            (&raw const policy).cast(),
            std::mem::size_of_val(&policy),
        )
    };
}
