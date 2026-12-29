//! What Snapera and its virtual camera share.
//!
//! - [`frames`]: the shared-memory frame exchange (layout, writer, reader).
//! - [`convert`]: BGRA to NV12 / RGB32, scaled to the camera size.
//! - [`win`] (Windows only): creating and opening the shared memory,
//!   installing the camera DLL, and turning the camera on.

pub mod convert;
pub mod frames;
#[cfg(windows)]
pub mod win;

/// COM class id of the camera's media source.
pub const CLSID_STR: &str = "{4E8A7C21-6B3D-4F9E-9C5A-2D7B1E8F3A60}";
pub const CLSID_U128: u128 = 0x4E8A7C21_6B3D_4F9E_9C5A_2D7B1E8F3A60;

/// Name other apps see.
pub const FRIENDLY_NAME: &str = "Snapera Camera";

/// Name of the shared memory. "Global\" so the camera service (another
/// session) and Snapera see the same object.
pub const MAPPING_NAME: &str = "Global\\SnaperaVirtualCamera";

/// File name of the camera DLL.
pub const DLL_NAME: &str = "snapera_vcam.dll";

/// Camera frame rate.
pub const FPS: u32 = 30;
