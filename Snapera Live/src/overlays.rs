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
    // The loader on a test computer (December 2026) took no notice of
    // that and put Overwolf's and OBS's layers in all the same, whether or
    // not those programs were running. So each is also switched off by the
    // name its own file gives for that, which every loader honors.
    for name in [
        "DISABLE_VULKAN_OBS_CAPTURE",
        "DISABLE_VULKAN_OW_OVERLAY_LAYER_V2",
        "DISABLE_VULKAN_OW_OBS_CAPTURE_V2",
        "DISABLE_VULKAN_OW_OVERLAY_LAYER",
        "DISABLE_VULKAN_OW_OBS_CAPTURE",
        "DISABLE_RTSS_LAYER",
    ] {
        if std::env::var_os(name).is_none() {
            // SAFETY: called before any other thread exists.
            unsafe { std::env::set_var(name, "1") };
        }
    }
    // Developer check: `SNAPERA_VULKAN_DEBUG=1` has the Vulkan loader say
    // (in the terminal) which layers it finds and what it does with them.
    if std::env::var_os("SNAPERA_VULKAN_DEBUG").is_some() {
        // SAFETY: called before any other thread exists.
        unsafe { std::env::set_var("VK_LOADER_DEBUG", "layer") };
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

/// The files of other programs loaded inside Snapera right now: what isn't
/// Windows' own, Snapera's, or the graphics card maker's. Overlays and
/// recorders that got in all the same show up here (they push themselves
/// into running programs, which Windows gives no way to refuse).
#[cfg(windows)]
pub fn hooked() -> Vec<String> {
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetCurrentProcess() -> isize;
        fn K32EnumProcessModules(process: isize, modules: *mut isize, bytes: u32, needed: *mut u32) -> i32;
        fn GetModuleFileNameW(module: isize, name: *mut u16, size: u32) -> u32;
    }
    let mut modules = vec![0isize; 2048];
    let mut needed = 0u32;
    // SAFETY: the list and its size in bytes are given; `needed` is ours.
    let ok = unsafe { K32EnumProcessModules(GetCurrentProcess(), modules.as_mut_ptr(), (modules.len() * size_of::<isize>()) as u32, &raw mut needed) };
    if ok == 0 {
        return Vec::new();
    }
    modules.truncate((needed as usize / size_of::<isize>()).min(modules.len()));
    // (AMD's and NVIDIA's files are in `assets`, which isn't always beside
    // the program.)
    let beside = std::env::current_exe().ok().and_then(|e| e.parent().map(std::path::Path::to_path_buf));
    let assets = snapera_shared::paths::tidy(&snapera_shared::paths::assets_dir());
    let ours: Vec<String> = beside.into_iter().chain([assets]).map(|p| p.to_string_lossy().to_lowercase()).collect();
    let windows = std::env::var("SystemRoot").unwrap_or_else(|_| "C:\\Windows".into()).to_lowercase();
    let mut out = Vec::new();
    for module in modules {
        let mut name = [0u16; 1024];
        // SAFETY: the buffer and its length are given.
        let len = unsafe { GetModuleFileNameW(module, name.as_mut_ptr(), name.len() as u32) } as usize;
        let path = String::from_utf16_lossy(&name[..len.min(name.len())]);
        if is_outside(&path, &windows, &ours) {
            out.push(path);
        }
    }
    out.sort();
    out.dedup();
    out
}

#[cfg(not(windows))]
pub fn hooked() -> Vec<String> {
    Vec::new()
}

/// Whether a loaded file is another program's (see [`hooked`]).
fn is_outside(path: &str, windows: &str, ours: &[String]) -> bool {
    let low = path.to_lowercase();
    !(low.is_empty()
        || low.starts_with(windows)
        || ours.iter().any(|o| low.starts_with(o.as_str()))
        || low.contains("\\nvidia corporation\\")
        || low.contains("\\nvidia\\")
        || low.contains("\\amd\\")
        || low.contains("\\intel\\"))
}

#[cfg(test)]
mod tests {
    use super::is_outside;

    #[test]
    fn tells_other_programs_files_from_its_own() {
        let (windows, ours) = ("c:\\windows", &["c:\\program files\\snapera live".to_owned(), "d:\\snapera\\assets".to_owned()]);
        assert!(!is_outside("D:\\Snapera\\assets\\fsr\\amd_fidelityfx_loader_vk.dll", windows, ours));
        assert!(is_outside("C:\\Program Files (x86)\\Overwolf\\0.317.0.19\\OWClient.dll", windows, ours));
        assert!(is_outside("C:\\ProgramData\\obs-studio-hook\\graphics-hook64.dll", windows, ours));
        assert!(!is_outside("C:\\Windows\\System32\\vulkan-1.dll", windows, ours));
        assert!(!is_outside("C:\\Program Files\\Snapera Live\\snapera-live.exe", windows, ours));
        assert!(!is_outside("C:\\Program Files\\NVIDIA Corporation\\NvTelemetry\\NvTelemetryAPI64.dll", windows, ours));
        assert!(!is_outside("C:\\ProgramData\\NVIDIA\\NGX\\models\\dlss\\x.bin", windows, ours));
    }
}
