//! Shared-memory frame exchange between Snapera (writer) and the camera DLL
//! (reader), which run in different processes.
//!
//! Layout: a 4 KiB header, then [`SLOTS`] frame slots of up to
//! [`MAX_WIDTH`] × [`MAX_HEIGHT`] BGRA pixels. The writer fills a slot that is
//! not the newest one, then publishes it. Each slot has a sequence number that
//! is odd while it is being written, so the reader can detect a torn frame
//! and keep its previous one instead.
//!
//! Heartbeats (milliseconds since boot) tell each side the other is alive:
//! Snapera only copies frames off the GPU while the camera is being used.

use std::sync::atomic::{AtomicU32, AtomicU64, Ordering};

pub const MAGIC: u32 = 0x534E_4150; // "SNAP"
pub const VERSION: u32 = 1;
pub const MAX_WIDTH: u32 = 1920;
pub const MAX_HEIGHT: u32 = 1080;
pub const SLOTS: usize = 3;
pub const HEADER_SIZE: usize = 4096;
pub const SLOT_SIZE: usize = (MAX_WIDTH * MAX_HEIGHT * 4) as usize;
/// Total size of the shared memory.
pub const TOTAL_SIZE: usize = HEADER_SIZE + SLOTS * SLOT_SIZE;

// Header field offsets (all 8-byte aligned).
const OFF_MAGIC: usize = 0;
const OFF_VERSION: usize = 4;
const OFF_LATEST: usize = 8; // u32: newest slot + 1, 0 = none yet
const OFF_WRITER_BEAT: usize = 16; // u64
const OFF_READER_BEAT: usize = 24; // u64
const OFF_SLOTS: usize = 64; // per slot: seq u64, width u32, height u32

fn slot_meta(i: usize) -> usize {
    OFF_SLOTS + i * 16
}

/// A view of the shared memory. Both sides use it through raw pointers,
/// because the memory belongs to two processes at once.
pub struct Frames {
    base: *mut u8,
}

// SAFETY: all shared fields are accessed atomically, and pixel data is only
// read or written under the per-slot sequence protocol.
unsafe impl Send for Frames {}
unsafe impl Sync for Frames {}

impl Frames {
    /// # Safety
    /// `base` must point to at least [`TOTAL_SIZE`] bytes, aligned to 8, that
    /// stay valid for as long as this value is used.
    pub unsafe fn new(base: *mut u8) -> Self {
        Self { base }
    }

    fn u32_at(&self, off: usize) -> &AtomicU32 {
        // SAFETY: offsets are inside the header and 4-aligned (see `new`).
        unsafe { AtomicU32::from_ptr(self.base.add(off).cast()) }
    }

    fn u64_at(&self, off: usize) -> &AtomicU64 {
        // SAFETY: offsets are inside the header and 8-aligned (see `new`).
        unsafe { AtomicU64::from_ptr(self.base.add(off).cast()) }
    }

    fn pixels(&self, slot: usize) -> *mut u8 {
        // SAFETY: slot < SLOTS keeps this inside TOTAL_SIZE.
        unsafe { self.base.add(HEADER_SIZE + slot * SLOT_SIZE) }
    }

    /// Writes the header of fresh shared memory (done by the camera DLL,
    /// which creates it).
    pub fn initialize(&self) {
        self.u32_at(OFF_VERSION).store(VERSION, Ordering::Relaxed);
        self.u32_at(OFF_LATEST).store(0, Ordering::Relaxed);
        self.u32_at(OFF_MAGIC).store(MAGIC, Ordering::Release);
    }

    pub fn is_valid(&self) -> bool {
        self.u32_at(OFF_MAGIC).load(Ordering::Acquire) == MAGIC
            && self.u32_at(OFF_VERSION).load(Ordering::Relaxed) == VERSION
    }

    pub fn reader_heartbeat(&self) -> u64 {
        self.u64_at(OFF_READER_BEAT).load(Ordering::Relaxed)
    }

    pub fn set_reader_heartbeat(&self, now_ms: u64) {
        self.u64_at(OFF_READER_BEAT).store(now_ms, Ordering::Relaxed);
    }

    pub fn writer_heartbeat(&self) -> u64 {
        self.u64_at(OFF_WRITER_BEAT).load(Ordering::Relaxed)
    }

    /// Publishes a BGRA frame. Frames larger than the maximum are rejected.
    pub fn write(&self, width: u32, height: u32, bgra: &[u8], now_ms: u64) -> bool {
        let len = width as usize * height as usize * 4;
        if width == 0 || height == 0 || width > MAX_WIDTH || height > MAX_HEIGHT || bgra.len() < len {
            return false;
        }
        let latest = self.u32_at(OFF_LATEST).load(Ordering::Acquire) as usize;
        // Write the slot after the newest one, so the reader's likely slot
        // (the newest) is left alone.
        let slot = latest % SLOTS;
        let meta = slot_meta(slot);
        let seq = self.u64_at(meta);
        let start = seq.load(Ordering::Relaxed);
        seq.store(start | 1, Ordering::Release); // odd: being written
        std::sync::atomic::fence(Ordering::Release);
        // SAFETY: the slot holds SLOT_SIZE >= len bytes.
        unsafe { std::ptr::copy_nonoverlapping(bgra.as_ptr(), self.pixels(slot), len) };
        self.u32_at(meta + 8).store(width, Ordering::Relaxed);
        self.u32_at(meta + 12).store(height, Ordering::Relaxed);
        seq.store((start | 1) + 1, Ordering::Release); // even: done
        self.u32_at(OFF_LATEST).store(slot as u32 + 1, Ordering::Release);
        self.u64_at(OFF_WRITER_BEAT).store(now_ms, Ordering::Relaxed);
        true
    }

    /// Copies the newest complete frame into `out` and returns its size.
    /// None if there is no frame yet or it was being rewritten.
    pub fn read(&self, out: &mut Vec<u8>) -> Option<(u32, u32)> {
        let latest = self.u32_at(OFF_LATEST).load(Ordering::Acquire) as usize;
        if latest == 0 || latest > SLOTS {
            return None;
        }
        let slot = latest - 1;
        let meta = slot_meta(slot);
        let seq = self.u64_at(meta);
        let before = seq.load(Ordering::Acquire);
        if before & 1 == 1 {
            return None;
        }
        let width = self.u32_at(meta + 8).load(Ordering::Relaxed);
        let height = self.u32_at(meta + 12).load(Ordering::Relaxed);
        if width == 0 || height == 0 || width > MAX_WIDTH || height > MAX_HEIGHT {
            return None;
        }
        let len = width as usize * height as usize * 4;
        out.resize(len, 0);
        // SAFETY: the slot holds SLOT_SIZE >= len bytes.
        unsafe { std::ptr::copy_nonoverlapping(self.pixels(slot), out.as_mut_ptr(), len) };
        std::sync::atomic::fence(Ordering::Acquire);
        (seq.load(Ordering::Acquire) == before).then_some((width, height))
    }
}

/// True if a heartbeat at `beat_ms` is recent at `now_ms`.
pub fn alive(beat_ms: u64, now_ms: u64, within_ms: u64) -> bool {
    beat_ms != 0 && now_ms.saturating_sub(beat_ms) <= within_ms
}

#[cfg(test)]
mod tests {
    use super::*;

    fn memory() -> Vec<u64> {
        vec![0u64; TOTAL_SIZE / 8]
    }

    #[test]
    fn round_trips_a_frame() {
        let mut mem = memory();
        // SAFETY: the buffer is TOTAL_SIZE bytes, 8-aligned, and outlives `f`.
        let f = unsafe { Frames::new(mem.as_mut_ptr().cast()) };
        f.initialize();
        assert!(f.is_valid());
        let mut out = Vec::new();
        assert_eq!(f.read(&mut out), None, "no frame yet");
        let frame: Vec<u8> = (0..4 * 4 * 2).map(|i| i as u8).collect();
        assert!(f.write(4, 2, &frame, 10));
        assert_eq!(f.read(&mut out), Some((4, 2)));
        assert_eq!(out, frame);
        // A second frame replaces it.
        let frame2 = vec![7u8; 2 * 2 * 4];
        assert!(f.write(2, 2, &frame2, 20));
        assert_eq!(f.read(&mut out), Some((2, 2)));
        assert_eq!(out, frame2);
        assert_eq!(f.writer_heartbeat(), 20);
    }

    #[test]
    fn rejects_oversized_frames() {
        let mut mem = memory();
        // SAFETY: as above.
        let f = unsafe { Frames::new(mem.as_mut_ptr().cast()) };
        f.initialize();
        assert!(!f.write(MAX_WIDTH + 1, 1, &[], 0));
    }

    #[test]
    fn heartbeats() {
        assert!(alive(1000, 1500, 2000));
        assert!(!alive(1000, 4000, 2000));
        assert!(!alive(0, 10, 2000));
    }
}
