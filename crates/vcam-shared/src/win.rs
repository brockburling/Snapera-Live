//! Windows side: shared memory, installing the camera DLL, and turning the
//! camera on and off.
//!
//! The camera DLL runs inside Windows' camera service (Frame Server), not in
//! Snapera. Windows finds it through a COM registration in the machine part of
//! the registry, which needs administrator rights once, and the service must be
//! able to read the DLL, so it is copied to `%ProgramData%\Snapera`.

use std::ffi::c_void;
use std::path::{Path, PathBuf};

use windows::Win32::Foundation::{
    CloseHandle, ERROR_ALREADY_EXISTS, GetLastError, HANDLE, HLOCAL, INVALID_HANDLE_VALUE,
    LocalFree,
};
use windows::Win32::Media::MediaFoundation::{
    IMFVirtualCamera, MF_VERSION, MFSTARTUP_FULL, MFStartup, MFVirtualCameraAccess,
    MFVirtualCameraAccess_CurrentUser, MFVirtualCameraLifetime, MFVirtualCameraLifetime_Session,
    MFVirtualCameraType, MFVirtualCameraType_SoftwareCameraSource,
};
use windows::Win32::Security::Authorization::{
    ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP_ALL_ACCESS, MEMORY_MAPPED_VIEW_ADDRESS, MapViewOfFile,
    OpenFileMappingW, PAGE_READWRITE, UnmapViewOfFile,
};
use windows::Win32::System::Registry::{
    HKEY, HKEY_LOCAL_MACHINE, KEY_WRITE, REG_OPTION_NON_VOLATILE, REG_SZ, RRF_RT_REG_SZ,
    RegCloseKey, RegCreateKeyExW, RegDeleteTreeW, RegGetValueW, RegSetValueExW,
};
use windows::Win32::System::SystemInformation::GetTickCount64;
use windows::Win32::System::Threading::{GetExitCodeProcess, INFINITE, WaitForSingleObject};
use windows::Win32::UI::Shell::{SEE_MASK_NOCLOSEPROCESS, SHELLEXECUTEINFOW, ShellExecuteExW};
use windows::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows::core::{GUID, HRESULT, Interface, PCSTR, PCWSTR};

use crate::frames::{Frames, TOTAL_SIZE};
use crate::{CLSID_STR, DLL_NAME, FRIENDLY_NAME, MAPPING_NAME};

/// Milliseconds since the computer started (the same clock in every process).
pub fn now_ms() -> u64 {
    // SAFETY: no arguments, no side effects.
    unsafe { GetTickCount64() }
}

/// A null-terminated UTF-16 copy of `s`.
pub fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// The shared memory, mapped into this process.
pub struct SharedFrames {
    handle: HANDLE,
    view: MEMORY_MAPPED_VIEW_ADDRESS,
    pub frames: Frames,
}

// SAFETY: the handle and view are process-wide and only released on drop.
unsafe impl Send for SharedFrames {}
unsafe impl Sync for SharedFrames {}

impl Drop for SharedFrames {
    fn drop(&mut self) {
        // SAFETY: the view and handle came from MapViewOfFile and
        // CreateFileMappingW/OpenFileMappingW and are released once.
        unsafe {
            let _ = UnmapViewOfFile(self.view);
            let _ = CloseHandle(self.handle);
        }
    }
}

fn map(handle: HANDLE) -> windows::core::Result<SharedFrames> {
    // SAFETY: a valid file-mapping handle; the view covers TOTAL_SIZE bytes.
    let view = unsafe { MapViewOfFile(handle, FILE_MAP_ALL_ACCESS, 0, 0, TOTAL_SIZE) };
    if view.Value.is_null() {
        let err = windows::core::Error::from_thread();
        // SAFETY: closing the handle we were given, once.
        unsafe {
            let _ = CloseHandle(handle);
        }
        return Err(err);
    }
    // SAFETY: the view is TOTAL_SIZE bytes, page-aligned, and lives until drop.
    let frames = unsafe { Frames::new(view.Value.cast()) };
    Ok(SharedFrames {
        handle,
        view,
        frames,
    })
}

/// Creates (or opens) the shared memory. Used by the camera DLL, which runs in
/// the camera service and may create "Global\" objects. The security
/// descriptor lets Snapera, running as the signed-in user, open it too.
pub fn create_shared_frames() -> windows::core::Result<SharedFrames> {
    // Full access for the service, the system, admins and interactive users;
    // low integrity label so a normal (medium) process can write it.
    let sddl = wide("D:(A;;GA;;;SY)(A;;GA;;;LS)(A;;GA;;;BA)(A;;GA;;;IU)S:(ML;;NW;;;LW)");
    let mut sd = PSECURITY_DESCRIPTOR::default();
    // SAFETY: valid null-terminated string; sd receives a LocalAlloc'd buffer.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(sddl.as_ptr()),
            SDDL_REVISION_1,
            &mut sd,
            None,
        )?;
    }
    let attributes = SECURITY_ATTRIBUTES {
        nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
        lpSecurityDescriptor: sd.0,
        bInheritHandle: false.into(),
    };
    let name = wide(MAPPING_NAME);
    let size = TOTAL_SIZE as u64;
    // SAFETY: pagefile-backed mapping of TOTAL_SIZE bytes with our name.
    let handle = unsafe {
        CreateFileMappingW(
            INVALID_HANDLE_VALUE,
            Some(&attributes),
            PAGE_READWRITE,
            (size >> 32) as u32,
            size as u32,
            PCWSTR(name.as_ptr()),
        )
    };
    // SAFETY: GetLastError right after the call; sd was allocated above.
    let existed = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    unsafe {
        let _ = LocalFree(Some(HLOCAL(sd.0)));
    }
    let shared = map(handle?)?;
    if !existed || !shared.frames.is_valid() {
        shared.frames.initialize();
    }
    Ok(shared)
}

/// Opens the shared memory made by the camera DLL. Fails when no app is
/// using the camera (the DLL isn't loaded then), which is fine: there's
/// nobody to send frames to.
pub fn open_shared_frames() -> windows::core::Result<SharedFrames> {
    let name = wide(MAPPING_NAME);
    // SAFETY: opening a named mapping by a valid null-terminated name.
    let handle = unsafe { OpenFileMappingW(FILE_MAP_ALL_ACCESS.0, false, PCWSTR(name.as_ptr()))? };
    let shared = map(handle)?;
    if !shared.frames.is_valid() {
        return Err(windows::core::Error::empty());
    }
    Ok(shared)
}

// ---------------------------------------------------------------------------
// Installing
// ---------------------------------------------------------------------------

fn clsid_key() -> String {
    format!("Software\\Classes\\CLSID\\{CLSID_STR}")
}

/// Where the DLL is installed: `%ProgramData%\Snapera`.
pub fn install_dir() -> PathBuf {
    std::env::var_os("ProgramData")
        .map_or_else(|| PathBuf::from("C:\\ProgramData"), PathBuf::from)
        .join("Snapera")
}

/// The camera's log file, written by the DLL.
pub fn log_path() -> PathBuf {
    install_dir().join("vcam.log")
}

fn set_string(key: HKEY, name: Option<&str>, value: &str) -> windows::core::Result<()> {
    let data = wide(value);
    let name_w = name.map(wide);
    let name_ptr = name_w
        .as_ref()
        .map_or(PCWSTR::null(), |n| PCWSTR(n.as_ptr()));
    // SAFETY: data is a null-terminated UTF-16 string, passed as bytes.
    let bytes =
        unsafe { std::slice::from_raw_parts(data.as_ptr().cast::<u8>(), data.len() * 2) };
    // SAFETY: key is open for writing.
    unsafe { RegSetValueExW(key, name_ptr, None, REG_SZ, Some(bytes)).ok() }
}

/// Registers the camera DLL at `dll` (COM class in the machine registry).
/// Needs administrator rights.
pub fn register(dll: &Path) -> windows::core::Result<()> {
    let path = format!("{}\\InprocServer32", clsid_key());
    let mut key = HKEY::default();
    let subkey = wide(&path);
    // SAFETY: creating/opening a key under HKLM with write access.
    unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut key,
            None,
        )
        .ok()?;
    }
    let result = set_string(key, None, &dll.to_string_lossy())
        .and_then(|()| set_string(key, Some("ThreadingModel"), "Both"));
    // SAFETY: closing the key opened above.
    unsafe {
        let _ = RegCloseKey(key);
    }
    result?;

    // A readable name on the class key itself.
    let mut class_key = HKEY::default();
    let class = wide(&clsid_key());
    // SAFETY: as above.
    unsafe {
        RegCreateKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(class.as_ptr()),
            None,
            PCWSTR::null(),
            REG_OPTION_NON_VOLATILE,
            KEY_WRITE,
            None,
            &mut class_key,
            None,
        )
        .ok()?;
    }
    let result = set_string(class_key, None, FRIENDLY_NAME);
    // SAFETY: closing the key opened above.
    unsafe {
        let _ = RegCloseKey(class_key);
    }
    result
}

/// Removes the registration. Needs administrator rights.
pub fn unregister() -> windows::core::Result<()> {
    let key = wide(&clsid_key());
    // SAFETY: deleting our own key tree under HKLM.
    unsafe { RegDeleteTreeW(HKEY_LOCAL_MACHINE, PCWSTR(key.as_ptr())).ok() }
}

/// The registered DLL path, if the camera is installed and the file exists.
pub fn installed_dll() -> Option<PathBuf> {
    let subkey = wide(&format!("{}\\InprocServer32", clsid_key()));
    let mut buf = vec![0u16; 1024];
    let mut size = (buf.len() * 2) as u32;
    // SAFETY: reading the default string value into a buffer of `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            PCWSTR::null(),
            RRF_RT_REG_SZ,
            None,
            Some(buf.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let len = (size as usize / 2).saturating_sub(1).min(buf.len());
    let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
    path.exists().then_some(path)
}

/// Copies the DLL next to Snapera into `%ProgramData%\Snapera`, lets the
/// camera service read it and write its log there, and registers it.
/// Runs in the elevated copy of Snapera (`--install-camera`).
pub fn install_from(exe_dir: &Path) -> Result<PathBuf, String> {
    let source = exe_dir.join(DLL_NAME);
    if !source.exists() {
        return Err(format!("{} not found next to Snapera", source.display()));
    }
    let dir = install_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("create {}: {e}", dir.display()))?;
    // Let the camera service (LOCAL SERVICE) read the DLL and write its log.
    let _ = std::process::Command::new("icacls")
        .arg(&dir)
        .args(["/grant", "*S-1-5-19:(OI)(CI)M", "/grant", "*S-1-5-32-545:(OI)(CI)RX"])
        .output();
    let target = dir.join(DLL_NAME);
    // A camera in use keeps the old DLL loaded; copy to a new name then.
    let target = match std::fs::copy(&source, &target) {
        Ok(_) => target,
        Err(_) => {
            let alt = dir.join(format!("snapera_vcam_{}.dll", now_ms()));
            std::fs::copy(&source, &alt).map_err(|e| format!("copy DLL: {e}"))?;
            alt
        }
    };
    register(&target).map_err(|e| format!("register: {e}"))?;
    Ok(target)
}

/// Runs `exe args` as administrator (Windows shows the UAC prompt) and waits
/// for it. Returns its exit code.
pub fn run_elevated(exe: &Path, args: &str) -> Result<u32, String> {
    let verb = wide("runas");
    let file = wide(&exe.to_string_lossy());
    let params = wide(args);
    let mut info = SHELLEXECUTEINFOW {
        cbSize: std::mem::size_of::<SHELLEXECUTEINFOW>() as u32,
        fMask: SEE_MASK_NOCLOSEPROCESS,
        lpVerb: PCWSTR(verb.as_ptr()),
        lpFile: PCWSTR(file.as_ptr()),
        lpParameters: PCWSTR(params.as_ptr()),
        nShow: SW_HIDE.0,
        ..Default::default()
    };
    // SAFETY: info is fully initialized and its strings outlive the call.
    unsafe { ShellExecuteExW(&mut info) }.map_err(|e| format!("could not start: {e}"))?;
    if info.hProcess.is_invalid() {
        return Err("no process handle".into());
    }
    let mut code = 0u32;
    // SAFETY: waiting on and reading the process we started, then closing it.
    unsafe {
        WaitForSingleObject(info.hProcess, INFINITE);
        let _ = GetExitCodeProcess(info.hProcess, &mut code);
        let _ = CloseHandle(info.hProcess);
    }
    Ok(code)
}

// ---------------------------------------------------------------------------
// The virtual camera
// ---------------------------------------------------------------------------

type CreateVirtualCamera = unsafe extern "system" fn(
    MFVirtualCameraType,
    MFVirtualCameraLifetime,
    MFVirtualCameraAccess,
    PCWSTR,
    PCWSTR,
    *const GUID,
    u32,
    *mut *mut c_void,
) -> HRESULT;

/// True on Windows versions that can host a software camera (Windows 11).
pub fn camera_supported() -> bool {
    create_fn().is_some()
}

/// Finds MFCreateVirtualCamera at runtime, so Snapera still starts on
/// Windows 10, which doesn't have it.
fn create_fn() -> Option<CreateVirtualCamera> {
    let lib = wide("mfsensorgroup.dll");
    // SAFETY: loading a system DLL by name; it stays loaded for the process.
    let module = unsafe { LoadLibraryW(PCWSTR(lib.as_ptr())) }.ok()?;
    // SAFETY: looking up an exported function by a null-terminated name.
    let f = unsafe { GetProcAddress(module, PCSTR(c"MFCreateVirtualCamera".as_ptr().cast())) }?;
    // SAFETY: the export has exactly this signature (mfvirtualcamera.h).
    Some(unsafe { std::mem::transmute::<unsafe extern "system" fn() -> isize, CreateVirtualCamera>(f) })
}

/// A running "Snapera Camera". It disappears when dropped or when Snapera exits.
pub struct VirtualCamera(IMFVirtualCamera);

impl VirtualCamera {
    /// Creates and starts the camera. Call on a thread that stays alive while
    /// the camera is on.
    pub fn start() -> Result<Self, String> {
        let create = create_fn().ok_or("This version of Windows can't host a virtual camera (Windows 11 is needed)")?;
        // SAFETY: COM and Media Foundation start-up for this thread.
        unsafe {
            let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
            MFStartup(MF_VERSION, MFSTARTUP_FULL).map_err(|e| format!("Media Foundation: {e}"))?;
        }
        let name = wide(FRIENDLY_NAME);
        let source = wide(CLSID_STR);
        let mut raw: *mut c_void = std::ptr::null_mut();
        // SAFETY: valid strings, no categories, out pointer for the camera.
        let hr = unsafe {
            create(
                MFVirtualCameraType_SoftwareCameraSource,
                MFVirtualCameraLifetime_Session,
                MFVirtualCameraAccess_CurrentUser,
                PCWSTR(name.as_ptr()),
                PCWSTR(source.as_ptr()),
                std::ptr::null(),
                0,
                &mut raw,
            )
        };
        hr.ok().map_err(|e| format!("create camera: {e}"))?;
        if raw.is_null() {
            return Err("create camera: no camera returned".into());
        }
        // SAFETY: raw is an owned IMFVirtualCamera pointer from the call above.
        let camera = unsafe { IMFVirtualCamera::from_raw(raw) };
        // SAFETY: starting the camera we own, without a callback.
        unsafe { camera.Start(None) }.map_err(|e| format!("start camera: {e}"))?;
        Ok(Self(camera))
    }
}

impl Drop for VirtualCamera {
    fn drop(&mut self) {
        // SAFETY: removing and shutting down the camera we own.
        unsafe {
            let _ = self.0.Remove();
            let _ = self.0.Shutdown();
        }
    }
}
