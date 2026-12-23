//! The exported C functions, and the only module allowed `unsafe`.
//!
//! The caller's obligations are in `include/play198x.h`. No panic unwinds into
//! Swift: a call that panics reports failure, or renders silence from then on.
#![allow(unsafe_code)]

use std::cell::UnsafeCell;
use std::ffi::{CStr, c_char};
use std::num::NonZeroU32;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use play198x_core::anim::{Animation, DEFAULT_JIFFIES};
use play198x_core::decode::Image;
use play198x_core::engine::{Engine, note};
use play198x_core::metadata::ModuleMeta;

use crate::open::{Archive, Opened, open};
use crate::tune::{CHANNELS, Transport};

pub struct Tune {
    meta: ModuleMeta,
    transport: Transport,
    /// A panic may have left the engine half-updated, so never run it again.
    broken: AtomicBool,
    engine: UnsafeCell<Engine>,
}

// SAFETY: every field but `engine` is immutable or thread-safe. Only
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
    time_ms: u64,
    samples: [u8; CHANNELS],
    notes: [u8; CHANNELS],
}

#[repr(C)]
pub struct Cell {
    note: u8,
    sample: u8,
    effect: u8,
    param: u8,
}

pub struct Picture {
    image: Image,
    format: &'static CStr,
    probable: bool,
    /// The palette as red, green and blue bytes.
    palette: Vec<u8>,
}

#[repr(C)]
pub struct PictureInfo {
    format: *const c_char,
    probable: bool,
    width: u32,
    height: u32,
    pixel_width: u32,
    pixel_height: u32,
    pixels: *const u8,
    colours: u32,
    palette: *const u8,
}

#[repr(C)]
pub struct AnimationState {
    frames: u32,
    frame: u32,
    playing: bool,
    speed_set: bool,
    rate: u32,
}

/// At most one is set.
#[repr(C)]
pub struct File {
    tune: *mut Tune,
    picture: *mut Picture,
    animation: *mut Animation,
    archive: *mut Archive,
}

#[repr(C)]
pub struct Kind {
    name: *const c_char,
    opens: bool,
    is_archive: bool,
}

fn count(value: usize) -> u32 {
    u32::try_from(value).unwrap_or(u32::MAX)
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_open(
    bytes: *const u8,
    len: usize,
    name: *const c_char,
    sample_rate: u32,
    error: *mut c_char,
    error_capacity: usize,
) -> File {
    let opened = || {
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
    };
    // SAFETY: the caller passes `error_capacity` writable bytes.
    unsafe { hand_over(opened, sample_rate, error, error_capacity) }
}

/// # Safety
/// `error` must have `error_capacity` writable bytes.
unsafe fn hand_over(
    opened: impl FnOnce() -> Result<Opened, String>,
    sample_rate: u32,
    error: *mut c_char,
    error_capacity: usize,
) -> File {
    let mut file = File {
        tune: std::ptr::null_mut(),
        picture: std::ptr::null_mut(),
        animation: std::ptr::null_mut(),
        archive: std::ptr::null_mut(),
    };
    let opened = catch_unwind(AssertUnwindSafe(opened))
        .unwrap_or_else(|_| Err("Something went wrong while reading this file.".to_owned()));
    match opened {
        Ok(Opened::Animation(animation)) => file.animation = Box::into_raw(animation),
        Ok(Opened::Archive(archive)) => file.archive = Box::into_raw(Box::new(archive)),
        Ok(Opened::Tune { meta, engine }) => {
            file.tune = Box::into_raw(Box::new(Tune {
                transport: Transport::new(&engine, meta.timing, sample_rate),
                meta,
                broken: AtomicBool::new(false),
                engine: UnsafeCell::new(*engine),
            }));
        }
        Ok(Opened::Picture {
            image,
            format,
            probable,
        }) => {
            let palette = image.palette.iter().flat_map(|&(r, g, b)| [r, g, b]);
            file.picture = Box::into_raw(Box::new(Picture {
                palette: palette.collect(),
                image,
                format,
                probable,
            }));
        }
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
        }
    }
    file
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_archive_count(archive: *const Archive) -> usize {
    // SAFETY: the caller passes a live archive.
    unsafe { &*archive }.entries().len()
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_archive_path(
    archive: *const Archive,
    index: usize,
    out: *mut u8,
    capacity: usize,
) -> usize {
    // SAFETY: the caller passes a live archive.
    let entry = unsafe { &*archive }.entries().get(index);
    // SAFETY: the caller passes `capacity` writable bytes.
    unsafe { copy_text(entry.map_or("", |entry| &entry.path), out, capacity) }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_archive_kind(archive: *const Archive, index: usize) -> Kind {
    // SAFETY: the caller passes a live archive.
    let archive = unsafe { &*archive };
    catch_unwind(AssertUnwindSafe(|| archive.kind(index))).map_or(
        Kind {
            name: std::ptr::null(),
            opens: false,
            is_archive: false,
        },
        |kind| Kind {
            name: kind.name.map_or(std::ptr::null(), CStr::as_ptr),
            opens: kind.opens,
            is_archive: kind.is_archive,
        },
    )
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_archive_open(
    archive: *const Archive,
    index: usize,
    sample_rate: u32,
    error: *mut c_char,
    error_capacity: usize,
) -> File {
    // SAFETY: the caller passes a live archive.
    let archive = unsafe { &*archive };
    // SAFETY: the caller passes `error_capacity` writable bytes.
    unsafe {
        hand_over(
            || archive.open(index, sample_rate),
            sample_rate,
            error,
            error_capacity,
        )
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_archive_free(archive: *mut Archive) {
    if !archive.is_null() {
        // SAFETY: the pointer came from an opened file and is freed once.
        drop(unsafe { Box::from_raw(archive) });
    }
}

/// # Safety
/// `out` must be null or have `capacity` writable bytes.
unsafe fn copy_text(text: &str, out: *mut u8, capacity: usize) -> usize {
    if !out.is_null() {
        let len = text.len().min(capacity);
        // SAFETY: at most `capacity` bytes are written.
        unsafe { std::ptr::copy_nonoverlapping(text.as_ptr(), out, len) };
    }
    text.len()
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_picture_info(picture: *const Picture) -> PictureInfo {
    // SAFETY: the caller passes a live picture.
    let picture = unsafe { &*picture };
    let image = &picture.image;
    PictureInfo {
        format: picture.format.as_ptr(),
        probable: picture.probable,
        width: image.width,
        height: image.height,
        pixel_width: image.pixel_aspect.0,
        pixel_height: image.pixel_aspect.1,
        pixels: image.rgba.as_ptr(),
        colours: count(image.palette.len()),
        palette: picture.palette.as_ptr(),
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_picture_free(picture: *mut Picture) {
    if !picture.is_null() {
        // SAFETY: the pointer came from `p198_open` and is freed once.
        drop(unsafe { Box::from_raw(picture) });
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_free(tune: *mut Tune) {
    if !tune.is_null() {
        // SAFETY: the pointer came from `p198_open` and is freed once.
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
    // SAFETY: the caller passes `capacity` writable bytes.
    unsafe { copy_text(text, out, capacity) }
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
pub unsafe extern "C" fn p198_tune_position(tune: *const Tune, delay: u64) -> Position {
    // SAFETY: the caller passes a live tune; the field is thread-safe.
    let transport = unsafe { &(*tune).transport };
    let moment = transport.moment(delay);
    Position {
        order: moment.order.into(),
        pattern: moment.pattern.into(),
        row: moment.row.into(),
        time_ms: u64::try_from(transport.time(moment).as_millis()).unwrap_or(u64::MAX),
        samples: moment.channels.map(|(sample, _)| sample),
        notes: moment.channels.map(|(_, note)| note),
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_wave(
    tune: *const Tune,
    delay: u64,
    channel: u32,
    out: *mut i8,
    count: usize,
) {
    // SAFETY: the caller passes a live tune; the field is thread-safe.
    let transport = unsafe { &(*tune).transport };
    // SAFETY: the caller passes `count` writable bytes.
    let out = unsafe { std::slice::from_raw_parts_mut(out, count) };
    transport.wave(delay, channel as usize, out);
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_seek(tune: *const Tune, time_ms: u64) {
    // SAFETY: the caller passes a live tune; the field is thread-safe.
    let transport = unsafe { &(*tune).transport };
    // The walk only reads, so a panic leaves the tune where it was.
    let _ = catch_unwind(AssertUnwindSafe(|| {
        transport.seek(Duration::from_millis(time_ms));
    }));
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_set_muted(tune: *const Tune, channels: u32) {
    // SAFETY: the caller passes a live tune; the field is atomic.
    unsafe { &(*tune).transport }.set_muted(channels);
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_cell(
    tune: *const Tune,
    pattern: u32,
    row: u32,
    channel: u32,
) -> Cell {
    // SAFETY: the caller passes a live tune.
    let module = unsafe { &(*tune).transport }.seeker().module();
    let cell = module
        .patterns
        .get(pattern as usize)
        .and_then(|rows| rows.get(row as usize)?.get(channel as usize));
    cell.map_or(
        Cell {
            note: 0,
            sample: 0,
            effect: 0,
            param: 0,
        },
        |cell| Cell {
            note: note(cell.period).map_or(0, |note| u8::try_from(note + 1).unwrap_or(0)),
            sample: cell.sample,
            effect: cell.effect,
            param: cell.param,
        },
    )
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

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_animation_frame(animation: *const Animation) -> PictureInfo {
    // SAFETY: the caller passes a live animation.
    let animation = unsafe { &*animation };
    let info = animation.info();
    PictureInfo {
        format: c"Amiga animation".as_ptr(),
        probable: false,
        width: info.width,
        height: info.height,
        pixel_width: info.pixel_aspect.0,
        pixel_height: info.pixel_aspect.1,
        pixels: animation.rgba().as_ptr(),
        colours: count(animation.palette().len()),
        palette: animation.palette().as_flattened().as_ptr(),
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_animation_state(animation: *const Animation) -> AnimationState {
    // SAFETY: the caller passes a live animation.
    let animation = unsafe { &*animation };
    AnimationState {
        frames: count(animation.info().frames),
        frame: count(animation.frame_index()),
        playing: animation.is_playing(),
        speed_set: animation.info().speed_set,
        rate: match animation.rate() {
            Some(rate) => rate.get().into(),
            None if animation.info().speed_set => 0,
            None => 60 / DEFAULT_JIFFIES,
        },
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_animation_play(
    animation: *mut Animation,
    playing: bool,
    looping: bool,
    jiffies: u32,
) {
    // SAFETY: the caller passes a live animation that nothing else is using.
    let animation = unsafe { &mut *animation };
    animation.set_playing(playing);
    animation.set_looping(looping);
    animation.set_forced_jiffies(NonZeroU32::new(jiffies));
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_animation_tick(animation: *mut Animation, elapsed_ns: u64) -> bool {
    // SAFETY: the caller passes a live animation that nothing else is using.
    let animation = unsafe { &mut *animation };
    step(animation, |it| it.tick(Duration::from_nanos(elapsed_ns)))
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_animation_show(animation: *mut Animation, frame: u32) -> bool {
    // SAFETY: the caller passes a live animation that nothing else is using.
    let animation = unsafe { &mut *animation };
    step(animation, |it| it.show(frame as usize).map(|()| true))
}

/// Moves an animation on. One that can't go on is paused, not lost: opening
/// it checked every frame, so only a palette missing a colour gets here.
fn step(
    animation: &mut Animation,
    go: impl FnOnce(&mut Animation) -> Result<bool, play198x_core::Error>,
) -> bool {
    match catch_unwind(AssertUnwindSafe(|| go(animation))) {
        Ok(Ok(changed)) => changed,
        _ => {
            animation.set_playing(false);
            false
        }
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_animation_free(animation: *mut Animation) {
    if !animation.is_null() {
        // SAFETY: the pointer came from `p198_open` and is freed once.
        drop(unsafe { Box::from_raw(animation) });
    }
}
