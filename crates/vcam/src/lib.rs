//! Snapera Camera: a Windows 11 virtual camera.
//!
//! Windows' camera service (Frame Server) loads this DLL when an app opens
//! "Snapera Camera". It creates a Media Foundation media source with one video
//! stream. Each time the service asks for a frame, the stream takes the newest
//! frame Snapera put in shared memory, converts it to the format the app chose
//! (NV12 or RGB32, 1280×720 or 1920×1080), and hands it over. With Snapera
//! closed, it sends dark frames instead.
//!
//! The pieces Windows needs, from the outside in:
//! - DLL exports: `DllGetClassObject`, `DllCanUnloadNow`, `DllRegisterServer`,
//!   `DllUnregisterServer`.
//! - [`Factory`]: the COM class factory, which makes an [`Activator`].
//! - [`Activator`] (`IMFActivate`): makes the media source on demand.
//! - [`Source`] (`IMFMediaSourceEx`): describes the stream, starts and stops it.
//! - [`Stream`] (`IMFMediaStream2`): delivers frames.
//!
//! What it does is logged to `%ProgramData%\Snapera\vcam.log`.

#[cfg(windows)]
mod camera;

#[cfg(windows)]
#[allow(unused_imports)]
pub use camera::*;
