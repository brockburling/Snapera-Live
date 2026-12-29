//! What Snapera needs to know about this PC to say how well the AI tools will
//! run: graphics cards (with their own video memory), system memory, and
//! free disk space. On Windows it asks DXGI and the system; elsewhere it
//! reports what it can (nothing yet), and callers show "unknown".

use std::path::Path;

/// One graphics card.
#[derive(Clone, Debug, PartialEq)]
pub struct Gpu {
    pub name: String,
    /// Video memory on the card itself, in MB (0 for most integrated GPUs).
    pub vram_mb: u64,
    /// Shares system memory instead of having its own (laptops, iGPUs).
    pub integrated: bool,
}

/// Graphics cards, best (most video memory) first. Software adapters
/// (Microsoft Basic Render Driver) are left out.
pub fn gpus() -> Vec<Gpu> {
    let mut list = platform::gpus();
    list.sort_by_key(|g| std::cmp::Reverse(g.vram_mb));
    list
}

/// Installed system memory, in MB.
pub fn ram_mb() -> Option<u64> {
    platform::ram_mb()
}

/// Free space for the current user on the drive holding `path`, in MB. The
/// path doesn't need to exist yet: its nearest existing parent is used.
pub fn free_disk_mb(path: &Path) -> Option<u64> {
    let mut p = path;
    while !p.exists() {
        p = p.parent()?;
    }
    platform::free_disk_mb(p)
}

#[cfg(windows)]
mod platform {
    use std::path::Path;

    use windows::Win32::Graphics::Dxgi::{
        CreateDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE, IDXGIFactory1,
    };
    use windows::Win32::Storage::FileSystem::GetDiskFreeSpaceExW;
    use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    use windows::core::PCWSTR;

    use super::Gpu;

    const MB: u64 = 1024 * 1024;

    pub fn gpus() -> Vec<Gpu> {
        let mut out = Vec::new();
        // SAFETY: DXGI calls with valid out-parameters.
        unsafe {
            let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
                return out;
            };
            let mut i = 0;
            while let Ok(adapter) = factory.EnumAdapters1(i) {
                i += 1;
                let Ok(desc) = adapter.GetDesc1() else {
                    continue;
                };
                if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                    continue;
                }
                let len = desc.Description.iter().position(|&c| c == 0).unwrap_or(128);
                let name = String::from_utf16_lossy(&desc.Description[..len]);
                let vram = desc.DedicatedVideoMemory as u64 / MB;
                // The same card can be listed twice (one per output); keep one.
                if out.iter().any(|g: &Gpu| g.name == name) {
                    continue;
                }
                out.push(Gpu {
                    name,
                    vram_mb: vram,
                    // Integrated GPUs get a small carve-out at most.
                    integrated: vram < 1024,
                });
            }
        }
        out
    }

    pub fn ram_mb() -> Option<u64> {
        let mut status = MEMORYSTATUSEX {
            dwLength: size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        // SAFETY: valid struct with its size set.
        unsafe { GlobalMemoryStatusEx(&mut status) }.ok()?;
        Some(status.ullTotalPhys / MB)
    }

    pub fn free_disk_mb(path: &Path) -> Option<u64> {
        let wide: Vec<u16> = path
            .to_string_lossy()
            .encode_utf16()
            .chain(std::iter::once(0))
            .collect();
        let mut free = 0u64;
        // SAFETY: valid null-terminated path and out-parameter.
        unsafe { GetDiskFreeSpaceExW(PCWSTR(wide.as_ptr()), Some(&mut free), None, None) }
            .ok()?;
        Some(free / MB)
    }
}

#[cfg(not(windows))]
mod platform {
    use std::path::Path;

    use super::Gpu;

    pub fn gpus() -> Vec<Gpu> {
        Vec::new()
    }

    pub fn ram_mb() -> Option<u64> {
        let text = std::fs::read_to_string("/proc/meminfo").ok()?;
        let line = text.lines().find(|l| l.starts_with("MemTotal:"))?;
        let kb: u64 = line.split_whitespace().nth(1)?.parse().ok()?;
        Some(kb / 1024)
    }

    pub fn free_disk_mb(_path: &Path) -> Option<u64> {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn free_disk_walks_up_to_an_existing_folder() {
        // Never panics, even for a folder that doesn't exist yet.
        let _ = free_disk_mb(Path::new("/definitely/not/here/models"));
    }

    #[test]
    fn best_gpu_first() {
        let list = gpus();
        assert!(list.windows(2).all(|w| w[0].vram_mb >= w[1].vram_mb));
    }
}
