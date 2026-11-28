//! Keeping Snapera light while you game.
//!
//! Lower process priority: when your game and Snapera both want the CPU,
//! Windows serves the game first. Snapera still gets plenty of time to keep
//! the avatar smooth, because its work per frame is small.

/// Sets this process to below-normal priority (`low`) or back to normal.
pub fn set_low_priority(low: bool) {
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{
            BELOW_NORMAL_PRIORITY_CLASS, GetCurrentProcess, NORMAL_PRIORITY_CLASS, SetPriorityClass,
        };
        let class = if low {
            BELOW_NORMAL_PRIORITY_CLASS
        } else {
            NORMAL_PRIORITY_CLASS
        };
        // SAFETY: GetCurrentProcess returns a pseudo-handle for this process
        // that is always valid and needs no closing; SetPriorityClass only
        // reads it.
        let ok = unsafe { SetPriorityClass(GetCurrentProcess(), class) };
        if ok == 0 {
            eprintln!("[perf] could not change the process priority");
        }
    }
    #[cfg(not(windows))]
    let _ = low;
}
