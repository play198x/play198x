//! The exported C functions, and the only module allowed `unsafe`.
//!
//! The caller's obligations are in `include/play198x.h`. No panic unwinds into
//! Swift: a call that panics reports failure, or renders silence from then on.
#![allow(unsafe_code)]

use std::cell::UnsafeCell;
use std::ffi::{CStr, c_char};
use std::num::NonZeroU32;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use play198x_app::open::{Archive, Opened, open};
use play198x_app::song::{self, About, Song, Source};
use play198x_app::tune::{CHANNELS, Status, Transport};
use play198x_core::anim::{Animation, DEFAULT_JIFFIES};
use play198x_core::decode::Image;
use play198x_core::engine::note;
use play198x_core::motion::{Motion, MotionKind};
use play198x_core::probe::Format;

pub struct Tune {
    about: About,
    song: usize,
    bytes: Arc<[u8]>,
    format: Format,
    sample_rate: u32,
    transport: Transport,
    /// A panic may have left the player half-updated, so never run it again.
    broken: AtomicBool,
    source: UnsafeCell<Source>,
}

// SAFETY: every field but `source` is immutable or thread-safe. Only
// `p198_tune_render` touches `source`, and its contract allows one thread at a
// time.
unsafe impl Sync for Tune {}

impl Tune {
    fn new(song: Song, sample_rate: u32) -> *mut Self {
        Box::into_raw(Box::new(Self {
            transport: Transport::new(&song, sample_rate),
            about: song.about,
            song: song.index,
            bytes: song.bytes,
            format: song.format,
            sample_rate,
            broken: AtomicBool::new(false),
            source: UnsafeCell::new(song.source),
        }))
    }
}

#[repr(C)]
pub struct TuneInfo {
    kind: u32,
    songs: u32,
    song: u32,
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
    motion: Option<Motion>,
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
    motion: u32,
    ranges: u32,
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

/// Where each list starts among `p198_tune_text`'s fields.
const SAMPLES: u32 = 0x1000;
const SONGS: u32 = 0x2000;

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
        Ok(Opened::Tune(song)) => file.tune = Tune::new(*song, sample_rate),
        Ok(Opened::Picture {
            image,
            motion,
            format,
            probable,
        }) => {
            let palette = image.palette.iter().flat_map(|&(r, g, b)| [r, g, b]);
            file.picture = Box::into_raw(Box::new(Picture {
                palette: palette.collect(),
                image,
                motion,
                format,
                probable,
            }));
        }
        // SAFETY: the caller passes `error_capacity` writable bytes.
        Err(message) => unsafe { write_error(&message, error, error_capacity) },
    }
    file
}

/// # Safety
/// `error` must have `capacity` writable bytes.
unsafe fn write_error(message: &str, error: *mut c_char, capacity: usize) {
    if capacity > 0 {
        let end = message.floor_char_boundary(capacity - 1);
        // SAFETY: `end + 1` is within the caller's `capacity` writable bytes.
        unsafe {
            std::ptr::copy_nonoverlapping(message.as_ptr(), error.cast::<u8>(), end);
            *error.add(end) = 0;
        }
    }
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
    let motion = picture.motion.as_ref();
    PictureInfo {
        format: picture.format.as_ptr(),
        probable: picture.probable,
        width: image.width,
        height: image.height,
        pixel_width: image.pixel_aspect.0,
        pixel_height: image.pixel_aspect.1,
        pixels: motion.map_or(&*image.rgba, Motion::rgba).as_ptr(),
        colours: count(image.palette.len()),
        palette: picture.palette.as_ptr(),
        motion: match motion.map(Motion::kind) {
            Some(MotionKind::Flash) => 1,
            Some(MotionKind::Cycle) => 2,
            _ => 0,
        },
        ranges: count(motion.map_or(0, Motion::ranges)),
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_picture_tick(picture: *mut Picture, elapsed_ns: u64) -> bool {
    // SAFETY: the caller passes a live picture that nothing else is using.
    let picture = unsafe { &mut *picture };
    step_picture(picture, |motion| {
        motion.tick(Duration::from_nanos(elapsed_ns))
    })
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_picture_restart(picture: *mut Picture) -> bool {
    // SAFETY: the caller passes a live picture that nothing else is using.
    let picture = unsafe { &mut *picture };
    step_picture(picture, Motion::restart)
}

/// Moves a picture on. One that can't go on becomes still.
fn step_picture(
    picture: &mut Picture,
    go: impl FnOnce(&mut Motion) -> Result<bool, play198x_core::Error>,
) -> bool {
    let Some(motion) = &mut picture.motion else {
        return false;
    };
    if let Ok(Ok(changed)) = catch_unwind(AssertUnwindSafe(|| go(motion))) {
        return changed;
    }
    picture.motion = None;
    true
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
pub unsafe extern "C" fn p198_tune_song(
    tune: *const Tune,
    song: u32,
    error: *mut c_char,
    error_capacity: usize,
) -> *mut Tune {
    // SAFETY: the caller passes a live tune.
    let tune = unsafe { &*tune };
    let opened = catch_unwind(AssertUnwindSafe(|| {
        song::open(
            tune.bytes.clone(),
            tune.format,
            Some(song as usize),
            tune.sample_rate,
        )
    }))
    .unwrap_or_else(|_| Err("Something went wrong while opening this song.".to_owned()));
    match opened {
        Ok(song) => Tune::new(song, tune.sample_rate),
        Err(message) => {
            // SAFETY: the caller passes `error_capacity` writable bytes.
            unsafe { write_error(&message, error, error_capacity) };
            std::ptr::null_mut()
        }
    }
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_status(tune: *const Tune) -> u32 {
    // SAFETY: the caller passes a live tune; the fields are atomic.
    let tune = unsafe { &*tune };
    if tune.broken.load(Ordering::Relaxed) {
        return Status::Failed as u32;
    }
    tune.transport.status().into()
}

/// # Safety
/// See `play198x.h`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn p198_tune_info(tune: *const Tune) -> TuneInfo {
    // SAFETY: the caller passes a live tune.
    let tune = unsafe { &*tune };
    let about = &tune.about;
    let duration = about.duration.unwrap_or_default();
    TuneInfo {
        kind: match tune.format {
            Format::Ay => 1,
            Format::Sid => 2,
            Format::Nsf => 3,
            Format::Ym => 4,
            Format::Gbs => 5,
            Format::Sap => 6,
            Format::Spc => 7,
            _ => 0,
        },
        songs: count(about.songs.len()),
        song: count(tune.song),
        channels: u32::from(about.channels),
        patterns: count(about.patterns),
        orders: count(about.orders),
        sample_slots: count(about.samples.len()),
        duration_ms: u64::try_from(duration.as_millis()).unwrap_or(u64::MAX),
        loops: about.loops,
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
    let about = unsafe { &(*tune).about };
    let name = |names: &[String], index: u32| names.get(index as usize).cloned();
    let text = match field {
        0 => Some(about.title.clone()),
        1 => Some(about.format.clone()),
        2 => Some(about.author.clone()),
        3 => Some(about.comment.clone()),
        SAMPLES..SONGS => name(&about.samples, field - SAMPLES),
        SONGS.. => name(&about.songs, field - SONGS),
        _ => None,
    };
    let text = text.as_deref().unwrap_or_default();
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
    let seeker = unsafe { &(*tune).transport }.seeker();
    let cell = seeker
        .and_then(|seeker| seeker.module().patterns.get(pattern as usize))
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
        // nothing else touches the source.
        let source = unsafe { &mut *tune.source.get() };
        let rendered = catch_unwind(AssertUnwindSafe(|| tune.transport.render(source, out)));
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
        motion: 0,
        ranges: 0,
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
