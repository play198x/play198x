//! The exported C functions, and the only module allowed `unsafe`.
//!
//! The caller's obligations are in `include/play198x.h`. No panic unwinds into
//! Swift: a call that panics reports failure, or renders silence from then on.
#![allow(unsafe_code)]

use std::cell::UnsafeCell;
use std::ffi::{CStr, c_char};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};

use play198x_core::engine::Engine;
use play198x_core::metadata::ModuleMeta;

use crate::tune::{Transport, open};

pub struct Tune {
    meta: ModuleMeta,
    transport: Transport,
    /// A panic may have left the engine half-updated, so never run it again.
    broken: AtomicBool,
    engine: UnsafeCell<Engine>,
}

// SAFETY: every field but `engine` is immutable or atomic. Only
// `p198_tune_render` touches `engine`, and its contract allows one thread at a
// time.
unsafe impl Sync for Tune {}

#[repr(C)]
pub struct TuneInfo {
    channels: u32,
    patterns: u32,
    orders: u32,
    sample_slots: u32,
    duration_ms: u64,
    loops: bool,
}

#[repr(C)]
pub struct Position {
    order: u32,
    pattern: u32,
    row: u32,
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_open(
    bytes: *const u8,
    len: usize,
    name: *const c_char,
    sample_rate: u32,
    error: *mut c_char,
    error_capacity: usize,
) -> *mut Tune {
    let opened = catch_unwind(|| {
        let bytes = if bytes.is_null() || len == 0 {
            Vec::new()
        } else {
            // SAFETY: the caller passes `len` readable bytes, borrowed for
            // this call and copied here.
            unsafe { std::slice::from_raw_parts(bytes, len) }.to_vec()
        };
        // SAFETY: the caller passes a NUL-terminated string.
        let name = unsafe { CStr::from_ptr(name) }.to_string_lossy();
        open(bytes, &name, sample_rate)
    })
    .unwrap_or_else(|_| Err("Something went wrong while reading this file.".to_owned()));
    match opened {
        Ok(opened) => Box::into_raw(Box::new(Tune {
            meta: opened.meta,
            transport: Transport::default(),
            broken: AtomicBool::new(false),
            engine: UnsafeCell::new(opened.engine),
        })),
        Err(message) => {
            if error_capacity > 0 {
                let mut end = message.len().min(error_capacity - 1);
                while !message.is_char_boundary(end) {
                    end -= 1;
                }
                // SAFETY: `end + 1` is within the caller's `error_capacity`
                // writable bytes.
                unsafe {
                    std::ptr::copy_nonoverlapping(message.as_ptr(), error.cast::<u8>(), end);
                    *error.add(end) = 0;
                }
            }
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_free(tune: *mut Tune) {
    if !tune.is_null() {
        // SAFETY: the pointer came from `p198_tune_open` and is freed once.
        drop(unsafe { Box::from_raw(tune) });
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_info(tune: *const Tune) -> TuneInfo {
    // SAFETY: the caller passes a live tune.
    let meta = unsafe { &(*tune).meta };
    TuneInfo {
        channels: u32::from(meta.channels),
        patterns: count(meta.patterns),
        orders: count(meta.orders),
        sample_slots: count(meta.sample_names.len()),
        duration_ms: u64::try_from(meta.timing.duration.as_millis()).unwrap_or(u64::MAX),
        loops: meta.timing.loops,
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_text(
    tune: *const Tune,
    field: u32,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller passes a live tune.
    let meta = unsafe { &(*tune).meta };
    let text = match field {
        0 => meta.title.as_str(),
        1 => meta.format_tag.as_str(),
        slot => meta
            .sample_names
            .get(slot as usize - 2)
            .map_or("", String::as_str),
    };
    if !out.is_null() {
        let len = text.len().min(capacity);
        // SAFETY: the caller passes `capacity` writable bytes.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, len) };
    }
    text.len()
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_set_playing(tune: *const Tune, playing: bool) {
    // SAFETY: the caller passes a live tune; the field is atomic.
    unsafe { &(*tune).transport }.set_playing(playing);
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_position(tune: *const Tune) -> Position {
    // SAFETY: the caller passes a live tune; the field is atomic.
    let (order, pattern, row) = unsafe { &(*tune).transport }.position();
    Position {
        order,
        pattern,
        row,
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_render(tune: *const Tune, out: *mut f32, frames: usize) {
    // SAFETY: the caller passes a live tune.
    let tune = unsafe { &*tune };
    // SAFETY: the caller passes room for `frames` interleaved stereo frames.
    let out = unsafe { std::slice::from_raw_parts_mut(out, frames * 2) };
    if !tune.broken.load(Ordering::Relaxed) {
        // SAFETY: the caller renders a tune from one thread at a time, and
        // nothing else touches the engine.
        let engine = unsafe { &mut *tune.engine.get() };
        let rendered = catch_unwind(AssertUnwindSafe(|| tune.transport.render(engine, out)));
        if rendered.is_ok() {
            return;
        }
        tune.broken.store(true, Ordering::Relaxed);
    }
    out.fill(0.0);
}
