//! The camera itself (see the crate docs).

#![allow(non_snake_case)] // COM method names come from Windows.

use std::ffi::c_void;
use std::io::Write as _;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::collections::VecDeque;
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::time::{Duration, Instant};

use snapera_vcam_shared::frames::alive;
use snapera_vcam_shared::win::{SharedFrames, create_shared_frames, log_path, now_ms};
use snapera_vcam_shared::{CLSID_U128, FPS, convert};
use windows::Win32::Foundation::{
    CLASS_E_CLASSNOTAVAILABLE, CLASS_E_NOAGGREGATION, E_FAIL, E_NOTIMPL, ERROR_SET_NOT_FOUND,
    HINSTANCE, S_FALSE, S_OK,
};
use windows::Win32::Media::KernelStreaming::{
    IKsControl, IKsControl_Impl, KSIDENTIFIER, PINNAME_VIDEO_CAPTURE,
};
use windows::Win32::Media::MediaFoundation::*;
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{IClassFactory, IClassFactory_Impl};
use windows::Win32::System::LibraryLoader::GetModuleFileNameW;
use windows::Win32::System::SystemServices::DLL_PROCESS_ATTACH;
use windows::core::{
    BOOL, GUID, HRESULT, IUnknown, Interface, PCWSTR, PWSTR, Ref, Result,
    implement,
};

/// Frame duration in 100-nanosecond units.
const FRAME_TIME: i64 = 10_000_000 / FPS as i64;
/// Sizes offered to apps, largest first is not required; apps choose.
const SIZES: [(u32, u32); 2] = [(1280, 720), (1920, 1080)];
/// Snapera counts as gone if it hasn't sent a frame for this long.
const WRITER_TIMEOUT_MS: u64 = 2000;

static MODULE: AtomicUsize = AtomicUsize::new(0);

/// Appends a line to the camera log. Never fails loudly: logging is a help,
/// not a requirement.
fn log(message: &str) {
    let path = log_path();
    // Keep the log small: start over past 1 MB.
    if std::fs::metadata(&path).is_ok_and(|m| m.len() > 1_000_000) {
        let _ = std::fs::remove_file(&path);
    }
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(&path)
    {
        let _ = writeln!(file, "[{} ms] {message}", now_ms());
    }
}

fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

// ---------------------------------------------------------------------------
// DLL exports
// ---------------------------------------------------------------------------

#[unsafe(no_mangle)]
pub extern "system" fn DllMain(module: HINSTANCE, reason: u32, _reserved: *mut c_void) -> BOOL {
    if reason == DLL_PROCESS_ATTACH {
        MODULE.store(module.0 as usize, Ordering::Relaxed);
    }
    true.into()
}

/// # Safety
/// Called by COM with valid pointers.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllGetClassObject(
    clsid: *const GUID,
    iid: *const GUID,
    out: *mut *mut c_void,
) -> HRESULT {
    if out.is_null() || clsid.is_null() {
        return E_FAIL;
    }
    // SAFETY: COM passes a valid CLSID pointer.
    if unsafe { *clsid } != GUID::from_u128(CLSID_U128) {
        return CLASS_E_CLASSNOTAVAILABLE;
    }
    let factory: IClassFactory = Factory.into();
    // SAFETY: iid and out come from COM.
    unsafe { factory.query(iid, out) }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllCanUnloadNow() -> HRESULT {
    // Stay loaded: the camera service keeps the source around between uses.
    S_FALSE
}

fn module_path() -> Option<std::path::PathBuf> {
    let module = HINSTANCE(MODULE.load(Ordering::Relaxed) as *mut c_void);
    let mut buf = [0u16; 1024];
    // SAFETY: valid module handle and buffer.
    let len = unsafe { GetModuleFileNameW(Some(module.into()), &mut buf) } as usize;
    (len > 0).then(|| std::path::PathBuf::from(String::from_utf16_lossy(&buf[..len])))
}

/// Lets `regsvr32 snapera_vcam.dll` register the camera too.
#[unsafe(no_mangle)]
pub extern "system" fn DllRegisterServer() -> HRESULT {
    match module_path().map(|p| snapera_vcam_shared::win::register(&p)) {
        Some(Ok(())) => S_OK,
        Some(Err(e)) => e.code(),
        None => E_FAIL,
    }
}

#[unsafe(no_mangle)]
pub extern "system" fn DllUnregisterServer() -> HRESULT {
    match snapera_vcam_shared::win::unregister() {
        Ok(()) => S_OK,
        Err(e) => e.code(),
    }
}

// ---------------------------------------------------------------------------
// Class factory and activator
// ---------------------------------------------------------------------------

#[implement(IClassFactory)]
struct Factory;

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        iid: *const GUID,
        out: *mut *mut c_void,
    ) -> Result<()> {
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        log("camera service asked for the camera");
        let activator: IMFActivate = Activator::new()?.into();
        // SAFETY: iid and out come from COM.
        unsafe { activator.query(iid, out) }.ok()
    }

    fn LockServer(&self, _lock: BOOL) -> Result<()> {
        Ok(())
    }
}

/// Makes the media source when the camera service activates the camera.
/// Its attributes are a plain Media Foundation attribute store.
#[implement(IMFActivate)]
struct Activator {
    attrs: IMFAttributes,
    source: Mutex<Option<IMFMediaSourceEx>>,
}

impl Activator {
    fn new() -> Result<Self> {
        let mut attrs = None;
        // SAFETY: out pointer for a new attribute store.
        unsafe { MFCreateAttributes(&mut attrs, 4)? };
        Ok(Self {
            attrs: attrs.ok_or(E_FAIL)?,
            source: Mutex::new(None),
        })
    }
}

/// Forwards an IMFAttributes call to the inner store through its vtable.
macro_rules! fwd {
    ($obj:expr, $method:ident $(, $arg:expr)*) => {{
        let a = &$obj;
        // SAFETY: forwarding the caller's arguments unchanged to a valid object.
        unsafe { (Interface::vtable(a).$method)(Interface::as_raw(a) $(, $arg)*) }.ok()
    }};
}

fn raw<T: Interface>(r: &Ref<T>) -> *mut c_void {
    r.as_ref().map_or(std::ptr::null_mut(), Interface::as_raw)
}

/// Implements all of IMFAttributes by forwarding to `self.attrs`.
macro_rules! forward_attributes {
    ($ty:ident) => {
        impl IMFAttributes_Impl for $ty {
            fn GetItem(&self, k: *const GUID, v: *mut PROPVARIANT) -> Result<()> {
                fwd!(self.attrs, GetItem, k, v)
            }
            fn GetItemType(&self, k: *const GUID) -> Result<MF_ATTRIBUTE_TYPE> {
                let mut t = MF_ATTRIBUTE_TYPE::default();
                fwd!(self.attrs, GetItemType, k, &mut t)?;
                Ok(t)
            }
            fn CompareItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<BOOL> {
                let mut r = BOOL::default();
                fwd!(self.attrs, CompareItem, k, v, &mut r)?;
                Ok(r)
            }
            fn Compare(
                &self,
                theirs: Ref<IMFAttributes>,
                t: MF_ATTRIBUTES_MATCH_TYPE,
            ) -> Result<BOOL> {
                let mut r = BOOL::default();
                fwd!(self.attrs, Compare, raw(&theirs), t, &mut r)?;
                Ok(r)
            }
            fn GetUINT32(&self, k: *const GUID) -> Result<u32> {
                let mut v = 0;
                fwd!(self.attrs, GetUINT32, k, &mut v)?;
                Ok(v)
            }
            fn GetUINT64(&self, k: *const GUID) -> Result<u64> {
                let mut v = 0;
                fwd!(self.attrs, GetUINT64, k, &mut v)?;
                Ok(v)
            }
            fn GetDouble(&self, k: *const GUID) -> Result<f64> {
                let mut v = 0.0;
                fwd!(self.attrs, GetDouble, k, &mut v)?;
                Ok(v)
            }
            fn GetGUID(&self, k: *const GUID) -> Result<GUID> {
                let mut v = GUID::zeroed();
                fwd!(self.attrs, GetGUID, k, &mut v)?;
                Ok(v)
            }
            fn GetStringLength(&self, k: *const GUID) -> Result<u32> {
                let mut v = 0;
                fwd!(self.attrs, GetStringLength, k, &mut v)?;
                Ok(v)
            }
            fn GetString(&self, k: *const GUID, s: PWSTR, n: u32, len: *mut u32) -> Result<()> {
                fwd!(self.attrs, GetString, k, s, n, len)
            }
            fn GetAllocatedString(&self, k: *const GUID, s: *mut PWSTR, len: *mut u32) -> Result<()> {
                fwd!(self.attrs, GetAllocatedString, k, s, len)
            }
            fn GetBlobSize(&self, k: *const GUID) -> Result<u32> {
                let mut v = 0;
                fwd!(self.attrs, GetBlobSize, k, &mut v)?;
                Ok(v)
            }
            fn GetBlob(&self, k: *const GUID, b: *mut u8, n: u32, len: *mut u32) -> Result<()> {
                fwd!(self.attrs, GetBlob, k, b, n, len)
            }
            fn GetAllocatedBlob(&self, k: *const GUID, b: *mut *mut u8, n: *mut u32) -> Result<()> {
                fwd!(self.attrs, GetAllocatedBlob, k, b, n)
            }
            fn GetUnknown(&self, k: *const GUID, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
                fwd!(self.attrs, GetUnknown, k, iid, out)
            }
            fn SetItem(&self, k: *const GUID, v: *const PROPVARIANT) -> Result<()> {
                fwd!(self.attrs, SetItem, k, v)
            }
            fn DeleteItem(&self, k: *const GUID) -> Result<()> {
                fwd!(self.attrs, DeleteItem, k)
            }
            fn DeleteAllItems(&self) -> Result<()> {
                fwd!(self.attrs, DeleteAllItems)
            }
            fn SetUINT32(&self, k: *const GUID, v: u32) -> Result<()> {
                fwd!(self.attrs, SetUINT32, k, v)
            }
            fn SetUINT64(&self, k: *const GUID, v: u64) -> Result<()> {
                fwd!(self.attrs, SetUINT64, k, v)
            }
            fn SetDouble(&self, k: *const GUID, v: f64) -> Result<()> {
                fwd!(self.attrs, SetDouble, k, v)
            }
            fn SetGUID(&self, k: *const GUID, v: *const GUID) -> Result<()> {
                fwd!(self.attrs, SetGUID, k, v)
            }
            fn SetString(&self, k: *const GUID, v: &PCWSTR) -> Result<()> {
                fwd!(self.attrs, SetString, k, *v)
            }
            fn SetBlob(&self, k: *const GUID, b: *const u8, n: u32) -> Result<()> {
                fwd!(self.attrs, SetBlob, k, b, n)
            }
            fn SetUnknown(&self, k: *const GUID, u: Ref<IUnknown>) -> Result<()> {
                fwd!(self.attrs, SetUnknown, k, raw(&u))
            }
            fn LockStore(&self) -> Result<()> {
                fwd!(self.attrs, LockStore)
            }
            fn UnlockStore(&self) -> Result<()> {
                fwd!(self.attrs, UnlockStore)
            }
            fn GetCount(&self) -> Result<u32> {
                let mut v = 0;
                fwd!(self.attrs, GetCount, &mut v)?;
                Ok(v)
            }
            fn GetItemByIndex(&self, i: u32, k: *mut GUID, v: *mut PROPVARIANT) -> Result<()> {
                fwd!(self.attrs, GetItemByIndex, i, k, v)
            }
            fn CopyAllItems(&self, dest: Ref<IMFAttributes>) -> Result<()> {
                fwd!(self.attrs, CopyAllItems, raw(&dest))
            }
        }
    };
}

forward_attributes!(Activator_Impl);

impl IMFActivate_Impl for Activator_Impl {
    fn ActivateObject(&self, iid: *const GUID, out: *mut *mut c_void) -> Result<()> {
        let mut source = lock(&self.source);
        if source.is_none() {
            log("creating the media source");
            *source = Some(new_source(&self.attrs).inspect_err(|e| {
                log(&format!("could not create the media source: {e}"));
            })?);
        }
        let s = source.as_ref().ok_or(E_FAIL)?;
        // SAFETY: iid and out come from the caller.
        unsafe { s.query(iid, out) }.ok()
    }

    fn ShutdownObject(&self) -> Result<()> {
        if let Some(s) = lock(&self.source).take() {
            // SAFETY: shutting down the source we made.
            let _ = unsafe { s.Shutdown() };
        }
        Ok(())
    }

    fn DetachObject(&self) -> Result<()> {
        lock(&self.source).take();
        Ok(())
    }
}

// ---------------------------------------------------------------------------
// Media types
// ---------------------------------------------------------------------------

fn pack(hi: u32, lo: u32) -> u64 {
    (u64::from(hi) << 32) | u64::from(lo)
}

fn media_type(subtype: GUID, w: u32, h: u32) -> Result<IMFMediaType> {
    // SAFETY: creating and filling a new media type.
    unsafe {
        let t = MFCreateMediaType()?;
        t.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video)?;
        t.SetGUID(&MF_MT_SUBTYPE, &subtype)?;
        t.SetUINT64(&MF_MT_FRAME_SIZE, pack(w, h))?;
        t.SetUINT64(&MF_MT_FRAME_RATE, pack(FPS, 1))?;
        t.SetUINT64(&MF_MT_PIXEL_ASPECT_RATIO, pack(1, 1))?;
        t.SetUINT32(&MF_MT_INTERLACE_MODE, MFVideoInterlace_Progressive.0 as u32)?;
        t.SetUINT32(&MF_MT_ALL_SAMPLES_INDEPENDENT, 1)?;
        let (stride, bytes) = if subtype == MFVideoFormat_NV12 {
            (w, convert::nv12_len(w, h))
        } else {
            (w * 4, (w * h * 4) as usize)
        };
        t.SetUINT32(&MF_MT_DEFAULT_STRIDE, stride)?;
        t.SetUINT32(&MF_MT_AVG_BITRATE, (bytes as u32).saturating_mul(8 * FPS))?;
        Ok(t)
    }
}

/// NV12 first (what most apps prefer), then RGB32, at each size.
fn media_types() -> Result<Vec<Option<IMFMediaType>>> {
    let mut out = Vec::new();
    for subtype in [MFVideoFormat_NV12, MFVideoFormat_RGB32] {
        for (w, h) in SIZES {
            out.push(Some(media_type(subtype, w, h)?));
        }
    }
    Ok(out)
}

// ---------------------------------------------------------------------------
// Event queue helpers (both the source and the stream generate events)
// ---------------------------------------------------------------------------

fn queue_of(q: &Option<IMFMediaEventQueue>) -> Result<&IMFMediaEventQueue> {
    q.as_ref().ok_or_else(|| MF_E_SHUTDOWN.into())
}

// ---------------------------------------------------------------------------
// Media source
// ---------------------------------------------------------------------------

struct SourceState {
    queue: Option<IMFMediaEventQueue>,
    attributes: IMFAttributes,
    descriptor: IMFPresentationDescriptor,
    stream: Option<IMFMediaStream2>,
    started_once: bool,
}

#[implement(IMFMediaSourceEx, IMFGetService, IKsControl)]
struct Source {
    state: Mutex<SourceState>,
    stream_obj: windows_core::ComObject<Stream>,
}

fn new_source(activate_attrs: &IMFAttributes) -> Result<IMFMediaSourceEx> {
    // SAFETY: Media Foundation object creation with valid arguments.
    unsafe {
        let mut attrs = None;
        MFCreateAttributes(&mut attrs, 4)?;
        let attributes = attrs.ok_or(E_FAIL)?;
        // Keep whatever the camera service put on the activator.
        let _ = activate_attrs.CopyAllItems(&attributes);

        let types = media_types()?;
        let stream_desc = MFCreateStreamDescriptor(0, &types)?;
        let handler = stream_desc.GetMediaTypeHandler()?;
        handler.SetCurrentMediaType(types[0].as_ref().ok_or(E_FAIL)?)?;
        // What the camera service needs to know about the stream.
        let mut sattrs = None;
        MFCreateAttributes(&mut sattrs, 4)?;
        let stream_attrs: IMFAttributes = sattrs.ok_or(E_FAIL)?;
        for a in [&stream_attrs, &stream_desc.cast::<IMFAttributes>()?] {
            a.SetGUID(&MF_DEVICESTREAM_STREAM_CATEGORY, &PINNAME_VIDEO_CAPTURE)?;
            a.SetUINT32(&MF_DEVICESTREAM_STREAM_ID, 0)?;
            a.SetUINT32(&MF_DEVICESTREAM_FRAMESERVER_SHARED, 1)?;
            a.SetUINT32(
                &MF_DEVICESTREAM_ATTRIBUTE_FRAMESOURCE_TYPES,
                MFFrameSourceTypes_Color.0 as u32,
            )?;
        }
        let descriptor = MFCreatePresentationDescriptor(Some(&[Some(stream_desc.clone())]))?;
        descriptor.SelectStream(0)?;

        let shared = Arc::new(StreamShared {
            state: Mutex::new(StreamState {
                queue: Some(MFCreateEventQueue()?),
                source: None,
                descriptor: stream_desc,
                attributes: stream_attrs,
                running: false,
                frames: None,
                last_attach_ms: 0,
                pixels: Vec::new(),
                pending: VecDeque::new(),
                exit: false,
            }),
            wake: Condvar::new(),
        });
        let thread_shared = shared.clone();
        std::thread::Builder::new()
            .name("snapera-camera-frames".into())
            .spawn(move || frame_thread(thread_shared))
            .map_err(|_| windows::core::Error::from(E_FAIL))?;
        let stream_obj = windows_core::ComObject::new(Stream { shared });
        let stream: IMFMediaStream2 = stream_obj.to_interface();
        let source_obj = windows_core::ComObject::new(Source {
            state: Mutex::new(SourceState {
                queue: Some(MFCreateEventQueue()?),
                attributes,
                descriptor,
                stream: Some(stream),
                started_once: false,
            }),
            stream_obj: stream_obj.clone(),
        });
        let source: IMFMediaSourceEx = source_obj.to_interface();
        stream_obj.lock().source = Some(source.cast()?);
        log("media source ready");
        Ok(source)
    }
}

impl IMFMediaEventGenerator_Impl for Source_Impl {
    fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
        // Not under the lock: GetEvent can block.
        let q = queue_of(&lock(&self.state).queue)?.clone();
        // SAFETY: valid queue.
        unsafe { q.GetEvent(flags.0) }
    }
    fn BeginGetEvent(&self, cb: Ref<IMFAsyncCallback>, state: Ref<IUnknown>) -> Result<()> {
        let s = lock(&self.state);
        // SAFETY: valid queue and caller's objects.
        unsafe { queue_of(&s.queue)?.BeginGetEvent(cb.as_ref(), state.as_ref()) }
    }
    fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
        let s = lock(&self.state);
        // SAFETY: as above.
        unsafe { queue_of(&s.queue)?.EndGetEvent(result.as_ref()) }
    }
    fn QueueEvent(
        &self,
        met: u32,
        ext: *const GUID,
        hr: HRESULT,
        value: *const PROPVARIANT,
    ) -> Result<()> {
        let s = lock(&self.state);
        // SAFETY: as above.
        unsafe { queue_of(&s.queue)?.QueueEventParamVar(met, ext, hr, value) }
    }
}

impl IMFMediaSource_Impl for Source_Impl {
    fn GetCharacteristics(&self) -> Result<u32> {
        Ok(MFMEDIASOURCE_IS_LIVE.0 as u32)
    }

    fn CreatePresentationDescriptor(&self) -> Result<IMFPresentationDescriptor> {
        let s = lock(&self.state);
        queue_of(&s.queue)?;
        // SAFETY: cloning our own descriptor.
        unsafe { s.descriptor.Clone() }
    }

    fn Start(
        &self,
        descriptor: Ref<IMFPresentationDescriptor>,
        _time_format: *const GUID,
        _start: *const PROPVARIANT,
    ) -> Result<()> {
        if descriptor.is_null() {
            return Err(windows::Win32::Foundation::E_POINTER.into());
        }
        let mut s = lock(&self.state);
        let queue = queue_of(&s.queue)?.clone();
        let stream = s.stream.clone().ok_or(MF_E_SHUTDOWN)?;
        // SAFETY: queuing events on our own queues.
        unsafe {
            let event = if s.started_once {
                MEUpdatedStream
            } else {
                MENewStream
            };
            queue.QueueEventParamUnk(event.0 as u32, &GUID::zeroed(), S_OK, &stream.cast::<IUnknown>()?)?;
            s.started_once = true;
            self.stream_obj.start()?;
            queue.QueueEventParamVar(MESourceStarted.0 as u32, &GUID::zeroed(), S_OK, std::ptr::null())?;
        }
        log("camera started");
        Ok(())
    }

    fn Stop(&self) -> Result<()> {
        let s = lock(&self.state);
        let queue = queue_of(&s.queue)?.clone();
        drop(s);
        self.stream_obj.stop()?;
        // SAFETY: queuing on our own queue.
        unsafe { queue.QueueEventParamVar(MESourceStopped.0 as u32, &GUID::zeroed(), S_OK, std::ptr::null())? };
        log("camera stopped");
        Ok(())
    }

    fn Pause(&self) -> Result<()> {
        Err(MF_E_INVALID_STATE_TRANSITION.into())
    }

    fn Shutdown(&self) -> Result<()> {
        let mut s = lock(&self.state);
        if let Some(q) = s.queue.take() {
            // SAFETY: shutting down our own queue.
            let _ = unsafe { q.Shutdown() };
        }
        s.stream = None;
        drop(s);
        self.stream_obj.shutdown();
        log("camera shut down");
        Ok(())
    }
}

impl IMFMediaSourceEx_Impl for Source_Impl {
    fn GetSourceAttributes(&self) -> Result<IMFAttributes> {
        Ok(lock(&self.state).attributes.clone())
    }

    fn GetStreamAttributes(&self, id: u32) -> Result<IMFAttributes> {
        if id != 0 {
            return Err(MF_E_INVALIDSTREAMNUMBER.into());
        }
        Ok(self.stream_obj.lock().attributes.clone())
    }

    fn SetD3DManager(&self, _manager: Ref<IUnknown>) -> Result<()> {
        // Frames are made in system memory; no GPU device needed.
        Ok(())
    }
}

impl IMFGetService_Impl for Source_Impl {
    fn GetService(&self, _s: *const GUID, _i: *const GUID, _o: *mut *mut c_void) -> Result<()> {
        Err(MF_E_UNSUPPORTED_SERVICE.into())
    }
}

/// No camera controls (exposure, focus...): every property is "not found".
macro_rules! no_ks_control {
    ($ty:ident) => {
        impl IKsControl_Impl for $ty {
            fn KsProperty(&self, _p: *const KSIDENTIFIER, _pl: u32, _d: *mut c_void, _dl: u32, _r: *mut u32) -> Result<()> {
                Err(ERROR_SET_NOT_FOUND.to_hresult().into())
            }
            fn KsMethod(&self, _p: *const KSIDENTIFIER, _pl: u32, _d: *mut c_void, _dl: u32, _r: *mut u32) -> Result<()> {
                Err(ERROR_SET_NOT_FOUND.to_hresult().into())
            }
            fn KsEvent(&self, _p: *const KSIDENTIFIER, _pl: u32, _d: *mut c_void, _dl: u32, _r: *mut u32) -> Result<()> {
                Err(ERROR_SET_NOT_FOUND.to_hresult().into())
            }
        }
    };
}

no_ks_control!(Source_Impl);
no_ks_control!(Stream_Impl);

// ---------------------------------------------------------------------------
// Stream
// ---------------------------------------------------------------------------

struct StreamState {
    queue: Option<IMFMediaEventQueue>,
    source: Option<IMFMediaSource>,
    descriptor: IMFStreamDescriptor,
    attributes: IMFAttributes,
    running: bool,
    /// Shared memory with Snapera, created on first use.
    frames: Option<SharedFrames>,
    last_attach_ms: u64,
    /// The newest frame from Snapera (BGRA).
    pixels: Vec<u8>,
    /// Frame requests waiting for the frame thread (each with its token).
    pending: VecDeque<Option<IUnknown>>,
    /// Tells the frame thread to end (the stream was shut down).
    exit: bool,
}

// SAFETY: the Media Foundation objects inside are free-threaded, and all
// access goes through the mutex.
unsafe impl Send for StreamState {}

/// State shared by the stream object and its frame thread.
struct StreamShared {
    state: Mutex<StreamState>,
    /// Wakes the frame thread: a request arrived, or the stream stopped.
    wake: Condvar,
}

#[implement(IMFMediaStream2, IKsControl)]
struct Stream {
    shared: Arc<StreamShared>,
}

/// Delivers frames at the camera's frame rate, like real camera hardware.
///
/// Apps ask for each frame with RequestSample. Some (Chromium-based apps such
/// as Discord, browsers) ask again as soon as a frame arrives; answering at
/// once would flood them with hundreds of frames a second. So requests wait
/// here and are answered one per frame interval.
fn frame_thread(shared: Arc<StreamShared>) {
    let interval = Duration::from_nanos(1_000_000_000 / u64::from(FPS));
    let mut next_due = Instant::now();
    let mut sent = 0u32;
    let mut period = Instant::now();
    loop {
        let mut s = lock(&shared.state);
        while !s.exit && !(s.running && !s.pending.is_empty()) {
            s = shared.wake.wait(s).unwrap_or_else(|p| p.into_inner());
        }
        if s.exit {
            return;
        }
        let now = Instant::now();
        if now < next_due {
            let (guard, _) = shared
                .wake
                .wait_timeout(s, next_due - now)
                .unwrap_or_else(|p| p.into_inner());
            drop(guard);
            continue;
        }
        // Keep a steady rhythm, but don't try to catch up after a pause.
        next_due = if now > next_due + interval {
            now + interval
        } else {
            next_due + interval
        };
        let Some(token) = s.pending.pop_front() else {
            continue;
        };
        let Ok(queue) = queue_of(&s.queue).cloned() else {
            continue;
        };
        let sample = make_sample(&mut s);
        drop(s);
        match sample {
            Ok(sample) => {
                // SAFETY: tagging our sample and queuing it on our queue.
                let result = unsafe {
                    if let Some(t) = &token {
                        let _ = sample.SetUnknown(&MFSampleExtension_Token, t);
                    }
                    sample.cast::<IUnknown>().and_then(|unk| {
                        queue.QueueEventParamUnk(MEMediaSample.0 as u32, &GUID::zeroed(), S_OK, &unk)
                    })
                };
                if let Err(e) = result {
                    log(&format!("could not deliver a frame: {e}"));
                }
                sent += 1;
            }
            Err(e) => log(&format!("frame: {e}")),
        }
        if period.elapsed() >= Duration::from_secs(10) {
            log(&format!(
                "delivered {:.1} frames per second",
                sent as f32 / period.elapsed().as_secs_f32()
            ));
            sent = 0;
            period = Instant::now();
        }
    }
}

impl Stream {
    fn lock(&self) -> MutexGuard<'_, StreamState> {
        lock(&self.shared.state)
    }

    fn start(&self) -> Result<()> {
        let mut s = self.lock();
        s.running = true;
        let q = queue_of(&s.queue)?.clone();
        drop(s);
        // SAFETY: queuing on our own queue.
        unsafe { q.QueueEventParamVar(MEStreamStarted.0 as u32, &GUID::zeroed(), S_OK, std::ptr::null()) }
    }

    fn stop(&self) -> Result<()> {
        let mut s = self.lock();
        s.running = false;
        // Requests made before stopping are dropped, as Media Foundation expects.
        s.pending.clear();
        let q = queue_of(&s.queue)?.clone();
        drop(s);
        // SAFETY: as above.
        unsafe { q.QueueEventParamVar(MEStreamStopped.0 as u32, &GUID::zeroed(), S_OK, std::ptr::null()) }
    }

    fn shutdown(&self) {
        let mut s = self.lock();
        s.exit = true;
        s.pending.clear();
        self.shared.wake.notify_all();
        if let Some(q) = s.queue.take() {
            // SAFETY: shutting down our own queue.
            let _ = unsafe { q.Shutdown() };
        }
        s.source = None;
        s.running = false;
        s.frames = None;
    }
}

/// Builds one video sample for the current media type from the newest frame.
fn make_sample(s: &mut StreamState) -> Result<IMFSample> {
    // SAFETY: reading our own descriptor's current type.
    let (subtype, w, h) = unsafe {
        let t = s.descriptor.GetMediaTypeHandler()?.GetCurrentMediaType()?;
        let size = t.GetUINT64(&MF_MT_FRAME_SIZE)?;
        (t.GetGUID(&MF_MT_SUBTYPE)?, (size >> 32) as u32, size as u32)
    };

    // Connect to Snapera's shared memory (retry now and then).
    let now = now_ms();
    if s.frames.is_none() && now.saturating_sub(s.last_attach_ms) > 1000 {
        s.last_attach_ms = now;
        match create_shared_frames() {
            Ok(f) => {
                log("shared memory ready");
                s.frames = Some(f);
            }
            Err(e) => log(&format!("shared memory: {e}")),
        }
    }
    let mut source_size = None;
    if let Some(shared) = &s.frames {
        shared.frames.set_reader_heartbeat(now);
        if alive(shared.frames.writer_heartbeat(), now, WRITER_TIMEOUT_MS) {
            let mut pixels = std::mem::take(&mut s.pixels);
            source_size = shared.frames.read(&mut pixels);
            s.pixels = pixels;
        }
    }

    let nv12 = subtype == MFVideoFormat_NV12;
    let len = if nv12 {
        convert::nv12_len(w, h)
    } else {
        (w * h * 4) as usize
    };
    // SAFETY: a new sample with one system-memory buffer of `len` bytes,
    // written while locked.
    unsafe {
        let buffer = MFCreateMemoryBuffer(len as u32)?;
        let mut data: *mut u8 = std::ptr::null_mut();
        buffer.Lock(&mut data, None, None)?;
        let out = std::slice::from_raw_parts_mut(data, len);
        match source_size {
            Some((sw, sh)) if nv12 => convert::to_nv12(&s.pixels, sw, sh, out, w, h),
            Some((sw, sh)) => convert::to_rgb32(&s.pixels, sw, sh, out, w, h),
            None => dark_frame(out, w, h, nv12),
        }
        buffer.Unlock()?;
        buffer.SetCurrentLength(len as u32)?;
        let sample = MFCreateSample()?;
        sample.AddBuffer(&buffer)?;
        sample.SetSampleTime(MFGetSystemTime())?;
        sample.SetSampleDuration(FRAME_TIME)?;
        Ok(sample)
    }
}

/// Dark gray, shown while Snapera isn't sending frames.
fn dark_frame(out: &mut [u8], w: u32, h: u32, nv12: bool) {
    if nv12 {
        let luma = (w * h) as usize;
        out[..luma].fill(40);
        out[luma..].fill(128);
    } else {
        for px in out.chunks_exact_mut(4) {
            px.copy_from_slice(&[30, 30, 30, 255]);
        }
    }
}

impl IMFMediaEventGenerator_Impl for Stream_Impl {
    fn GetEvent(&self, flags: MEDIA_EVENT_GENERATOR_GET_EVENT_FLAGS) -> Result<IMFMediaEvent> {
        let q = queue_of(&self.lock().queue)?.clone();
        // SAFETY: valid queue.
        unsafe { q.GetEvent(flags.0) }
    }
    fn BeginGetEvent(&self, cb: Ref<IMFAsyncCallback>, state: Ref<IUnknown>) -> Result<()> {
        let s = self.lock();
        // SAFETY: valid queue and caller's objects.
        unsafe { queue_of(&s.queue)?.BeginGetEvent(cb.as_ref(), state.as_ref()) }
    }
    fn EndGetEvent(&self, result: Ref<IMFAsyncResult>) -> Result<IMFMediaEvent> {
        let s = self.lock();
        // SAFETY: as above.
        unsafe { queue_of(&s.queue)?.EndGetEvent(result.as_ref()) }
    }
    fn QueueEvent(
        &self,
        met: u32,
        ext: *const GUID,
        hr: HRESULT,
        value: *const PROPVARIANT,
    ) -> Result<()> {
        let s = self.lock();
        // SAFETY: as above.
        unsafe { queue_of(&s.queue)?.QueueEventParamVar(met, ext, hr, value) }
    }
}

impl IMFMediaStream_Impl for Stream_Impl {
    fn GetMediaSource(&self) -> Result<IMFMediaSource> {
        self.lock().source.clone().ok_or_else(|| MF_E_SHUTDOWN.into())
    }

    fn GetStreamDescriptor(&self) -> Result<IMFStreamDescriptor> {
        Ok(self.lock().descriptor.clone())
    }

    fn RequestSample(&self, token: Ref<IUnknown>) -> Result<()> {
        let mut s = self.lock();
        queue_of(&s.queue)?;
        if !s.running {
            return Err(MF_E_INVALIDREQUEST.into());
        }
        // Answered by the frame thread at the frame rate.
        s.pending.push_back(token.cloned());
        self.shared.wake.notify_all();
        Ok(())
    }
}

impl IMFMediaStream2_Impl for Stream_Impl {
    fn SetStreamState(&self, value: MF_STREAM_STATE) -> Result<()> {
        let running = value == MF_STREAM_STATE_RUNNING;
        if running {
            self.start()
        } else {
            self.stop()
        }
    }

    fn GetStreamState(&self) -> Result<MF_STREAM_STATE> {
        Ok(if self.lock().running {
            MF_STREAM_STATE_RUNNING
        } else {
            MF_STREAM_STATE_STOPPED
        })
    }
}

#[allow(dead_code)]
fn _unused() -> HRESULT {
    E_NOTIMPL
}
