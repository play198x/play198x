//! What the targets do with bytes once they know what the bytes should be.
//!
//! Shared so that the `pipeline` target drives each reader, decoder and
//! player exactly as that reader's own target does. Every result is formatted
//! through `common`: errors in full with `{}` and `{:?}`, and successful values
//! by their fields. A value holding a bulk buffer (pixels, sample data, a whole
//! file) is formatted by its fields and the buffer's length rather than by
//! `{:?}` of the whole buffer: those `Debug` impls are derived, so formatting
//! the buffer cannot find anything, and it would cost a megabyte of text per
//! run.
//!
//! Every player renders a bounded amount of audio: a few frames of a tune, or a
//! few dozen ticks of a module. A player that cannot finish that is a hang.
#![allow(dead_code)]

use std::num::NonZeroU32;
use std::time::Duration;

use play198x_core::anim::Animation;
use play198x_core::container::Container;
use play198x_core::decode;
use play198x_core::engine::Engine;
use play198x_core::metadata;
use play198x_core::motion::Motion;
use play198x_core::player::Player;
use play198x_core::player::ay::AyPlayer;
use play198x_core::player::ay::format as ay_format;
use play198x_core::player::gbs::GbsPlayer;
use play198x_core::player::gbs::format as gbs_format;
use play198x_core::player::nsf::NsfPlayer;
use play198x_core::player::nsf::format as nsf_format;
use play198x_core::player::pump::{FramePump, FrameSource};
use play198x_core::player::sap::SapPlayer;
use play198x_core::player::sap::format as sap_format;
use play198x_core::player::sid::SidPlayer;
use play198x_core::player::sid::format as sid_format;
use play198x_core::player::spc::SpcPlayer;
use play198x_core::player::spc::format as spc_format;
use play198x_core::player::ym::{self, YmPlayer};
use play198x_core::probe::{self, Format};

/// Stereo frames per render call: one Web Audio render quantum, which is what
/// the browser player asks for.
pub const QUANTUM: usize = 128;

/// The module engine's sample rate. Low, so a bounded render covers many
/// ticks: 160 frames a tick at the default tempo.
pub const MODULE_RATE: u32 = 8_000;

/// Sample rates a caller might pass a player, picked by a control byte. The
/// first few are real; the rest are the edges `new` floors or divides by.
pub const RATES: [u32; 10] = [48_000, 44_100, 22_050, 8_000, 96_000, 11_025, 50, 49, 1, 0];

/// The name a plain file's one entry takes.
pub const NAME: &str = "fuzz.bin";

/// The most entries read out of one container. Every read parses a ZIP's
/// central directory again, so reading them all is quadratic in the count.
pub const MAX_READS: usize = 16;

/// The most entries the pipeline identifies and plays.
pub const MAX_PLAYED: usize = 4;

/// Every format, so a decoder is asked about bytes it was not built for too.
pub const FORMATS: [Format; 15] = [
    Format::Scr,
    Format::Koala,
    Format::ArtStudio,
    Format::Ilbm,
    Format::ProTracker,
    Format::Ay,
    Format::Sid,
    Format::Nsf,
    Format::Anim,
    Format::Degas,
    Format::Neochrome,
    Format::Ym,
    Format::Gbs,
    Format::Sap,
    Format::Spc,
];

/// Decode `bytes` as a still picture of `format`, and describe the result.
pub fn image(bytes: &[u8], format: Format) {
    let result = decode::image(bytes, format);
    probe!(result.as_ref().map(|image| (
        image.width,
        image.height,
        image.pixel_aspect,
        image.format,
        image.rgba.len(),
        &image.palette,
    )));
    if let Ok(image) = &result {
        probe!(metadata::image_meta(image, "fuzz"));
    }
    let result = Motion::open(bytes, format);
    probe!(result.as_ref().map(|motion| {
        motion
            .as_ref()
            .map(|it| (it.kind(), it.ranges(), it.rgba().len()))
    }));
    if let Ok(Some(mut motion)) = result {
        for step in [0, 17, 320, 60_000] {
            probe!(motion.tick(Duration::from_millis(step)));
        }
        probe!(motion.tick(Duration::MAX));
        probe!(motion.restart());
    }
}

/// Decode a ProTracker module, describe it, and play some of it.
pub fn module(bytes: &[u8]) {
    let result = decode::module(bytes);
    probe!(result.as_ref().map(|module| (
        module.title(),
        module.channels(),
        module.orders(),
        module.restart,
        module.magic,
        module.patterns.len(),
        module.trailing.len(),
    )));
    let Ok(module) = result else {
        return;
    };
    for sample in &module.samples {
        probe!((
            sample.name(),
            sample.finetune(),
            sample.loop_start(),
            sample.loop_len(),
            sample.volume,
            sample.data.len(),
        ));
    }
    // Walks the whole song to time it, so it is the module path most likely
    // to run long.
    probe!(metadata::module_meta(&module, MODULE_RATE));

    let orders = module.orders().len();
    let mut engine = Engine::new(module, MODULE_RATE);
    let mut out = vec![0.0f32; QUANTUM * 2];
    // About 50 ticks at the default speed and tempo.
    for _ in 0..64 {
        probe!(engine.render(&mut out));
    }
    probe!(engine.position());
    probe!(Player::position(&engine));
    for channel in 0..6 {
        probe!(engine.debug_channel_volume(channel));
        probe!(engine.debug_channel_period(channel));
    }
    // A few ticks from each order the song plays, and one past its end.
    for order in (0..orders.min(8)).chain([orders, usize::MAX]) {
        engine.seek_order(order);
        for _ in 0..8 {
            probe!(engine.render(&mut out));
        }
        probe!(engine.position());
    }
    engine.set_playing(false);
    probe!(engine.render(&mut out));
    // An odd-length buffer has a dangling half frame.
    probe!(engine.render(&mut out[..7]));
    // And once more through the trait a worklet holds.
    pump(&mut engine, QUANTUM * 2);
}

/// Open an animation and play it through, twice.
pub fn animation(bytes: &[u8]) {
    let result = Animation::open(bytes.to_vec());
    probe!(result.as_ref().map(|animation| (
        animation.info(),
        animation.rgba().len(),
        animation.palette().len(),
        animation.frame_index(),
        animation.at_end(),
        animation.frame_jiffies(),
    )));
    let Ok(mut animation) = result else {
        return;
    };
    let frames = animation.info().frames.min(64);

    // Played by the clock, a sixtieth of a second at a time.
    animation.set_playing(true);
    for _ in 0..frames + 2 {
        probe!(animation.tick(Duration::from_millis(17)));
    }
    probe!((animation.frame_index(), animation.is_playing()));

    // Restarted, then stepped frame by frame at a forced speed.
    animation.set_forced_jiffies(NonZeroU32::new(3));
    probe!(animation.forced_jiffies());
    probe!(animation.restart());
    for _ in 0..frames + 1 {
        probe!(animation.advance());
        probe!((animation.frame_index(), animation.frame_jiffies()));
    }
    probe!(animation.palette().len());

    // A clock that jumps as far as it can.
    probe!(animation.restart());
    animation.set_forced_jiffies(None);
    animation.set_playing(true);
    probe!(animation.tick(Duration::MAX));
    probe!(animation.tick(Duration::ZERO));
}

/// Describe a parsed `.ay` file.
pub fn ay_file(file: &ay_format::AyFile) {
    probe!((file.player_version, &file.author, &file.misc));
    for song in &file.songs {
        probe!((
            &song.name,
            song.length_frames,
            song.fade_frames,
            song.hi_reg,
            song.lo_reg,
            song.stack,
            song.init,
            song.interrupt,
        ));
        for block in &song.blocks {
            probe!((block.address, block.data.len()));
        }
    }
    probe!(metadata::ay_meta(file));
}

/// Parse an `.ay` file's structure without running it.
pub fn ay_parse(bytes: &[u8]) {
    let result = ay_format::parse(bytes);
    probe!(result.as_ref().map(|file| file.songs.len()));
    if let Ok(file) = &result {
        ay_file(file);
    }
}

/// Run an `.ay` tune's init routine, then `frames` interrupts: some run
/// directly, the rest through the frame pump a worklet uses.
pub fn ay_play(bytes: &[u8], song: usize, rate: u32, frames: usize) {
    let result = AyPlayer::new(bytes, song, rate);
    let mut player = match result {
        Ok(player) => player,
        Err(error) => {
            probe!(error);
            return;
        }
    };
    let direct = frames / 2;
    let mut out = vec![0.0f32; 2 * (rate as usize / 50).max(1)];
    for _ in 0..direct {
        probe!(player.frame());
        probe!(player.render_frame(&mut out));
        probe!((player.buffered_beeper_samples(), player.peak_before_clamp()));
    }
    probe!((player.any_port_read, player.ay_read, player.ay_reads_non_ff));
    probe!((
        player.host.ay_register,
        player.host.ay_written,
        player.host.speaker_written,
        player.host.paging_written,
        player.host.paging_values_seen,
        player.host.io_read,
        player.host.mem.paged_bank(),
        player.host.mem.paging_locked(),
    ));

    let per_frame = (rate as usize / 50).max(1);
    let mut pumped = FramePump::new(player);
    pump(&mut pumped, per_frame * (frames - direct));
}

/// Parse a SID file's header without running it.
pub fn sid_parse(bytes: &[u8]) {
    let result = sid_format::parse(bytes);
    probe!(result.as_ref().map(sid_header));
    if let Ok(file) = &result {
        for song in 0..34 {
            probe!(file.speed(song));
        }
        probe!(file.speed(usize::MAX));
        probe!(metadata::sid_meta(file));
    }
}

/// A SID file's header fields, everything but the payload itself.
fn sid_header(file: &sid_format::SidFile) -> impl std::fmt::Debug + '_ {
    (
        (
            file.kind,
            file.version,
            file.load_address,
            file.init_address,
        ),
        (
            file.play_address,
            file.songs,
            file.start_song,
            file.speed_bits,
        ),
        (&file.title, &file.author, &file.released),
        (file.clock, file.model, file.mus_player),
        (
            file.second_sid_address,
            file.third_sid_address,
            file.data.len(),
        ),
    )
}

/// Run a PSID tune's init routine, then `frames` play calls: some direct, the
/// rest through the frame pump.
pub fn sid_play(bytes: &[u8], song: usize, rate: u32, frames: usize) {
    let result = SidPlayer::new(bytes, song, rate);
    crate::common::probe_err(&result);
    let Ok(mut player) = result else {
        return;
    };
    probe!(sid_header(&player.file));
    let direct = frames / 2;
    for _ in 0..direct {
        probe!(player.frame());
        probe!(player.last_error());
    }
    // A frame's worth at 50Hz; a 60Hz tune just pumps a little further.
    let per_frame = (rate as usize / 50).max(1);
    let mut pump_player = FramePump::new(player);
    pump(&mut pump_player, per_frame * (frames - direct));
    probe!(pump_player.source().last_error());
}

/// Parse an NSF file's header without running it.
pub fn nsf_parse(bytes: &[u8]) {
    let result = nsf_format::parse(bytes);
    probe!(result.as_ref().map(nsf_header));
    if let Ok(file) = &result {
        probe!((file.is_banked(), file.chips()));
        probe!(metadata::nsf_meta(file));
    }
}

/// An NSF file's header fields, everything but the payload itself.
fn nsf_header(file: &nsf_format::NsfFile) -> impl std::fmt::Debug + '_ {
    (
        (file.version, file.songs, file.start_song, file.region),
        (file.load_address, file.init_address, file.play_address),
        (&file.title, &file.author, &file.copyright),
        (file.ntsc_period, file.pal_period, file.banks),
        (file.chip_bits, file.data.len()),
    )
}

/// Run an NSF tune's init routine, then `frames` play calls: some direct, the
/// rest through the frame pump.
pub fn nsf_play(bytes: &[u8], song: usize, rate: u32, frames: usize) {
    let result = NsfPlayer::new(bytes, song, rate);
    crate::common::probe_err(&result);
    let Ok(mut player) = result else {
        return;
    };
    probe!(nsf_header(&player.file));
    let direct = frames / 2;
    for _ in 0..direct {
        probe!(player.frame());
        probe!(player.last_error());
    }
    // A frame's worth at 60Hz; a slower tune just stops a little short.
    let per_frame = (rate as usize / 60).max(1);
    let mut pump_player = FramePump::new(player);
    pump(&mut pump_player, per_frame * (frames - direct));
    probe!(pump_player.source().last_error());
}

/// Parse a GBS file's header without running it.
pub fn gbs_parse(bytes: &[u8]) {
    let result = gbs_format::parse(bytes);
    probe!(result.as_ref().map(gbs_header));
    if let Ok(file) = &result {
        probe!((
            file.uses_timer(),
            file.is_double_speed(),
            file.has_handlers()
        ));
        probe!(metadata::gbs_meta(file));
    }
}

/// A GBS file's header fields, everything but the payload itself.
fn gbs_header(file: &gbs_format::GbsFile) -> impl std::fmt::Debug + '_ {
    (
        (file.songs, file.start_song, file.stack_pointer),
        (file.load_address, file.init_address, file.play_address),
        (&file.title, &file.author, &file.copyright),
        (file.timer_modulo, file.timer_control),
        file.data.len(),
    )
}

/// Run a GBS tune's init routine, then `frames` pictures: some direct, the
/// rest through the frame pump.
pub fn gbs_play(bytes: &[u8], song: usize, rate: u32, frames: usize) {
    let result = GbsPlayer::new(bytes, song, rate);
    crate::common::probe_err(&result);
    let Ok(mut player) = result else {
        return;
    };
    probe!(gbs_header(&player.file));
    let direct = frames / 2;
    for _ in 0..direct {
        probe!(player.frame());
        probe!(player.last_error());
    }
    let per_frame = (rate as usize / 60).max(1);
    let mut pump_player = FramePump::new(player);
    pump(&mut pump_player, per_frame * (frames - direct));
    probe!(pump_player.source().last_error());
}

/// Parse an SPC file without running it.
pub fn spc_parse(bytes: &[u8]) {
    let result = spc_format::parse(bytes);
    probe!(result.as_ref().map(metadata::spc_meta));
}

/// Pick up an SPC snapshot, then run `frames` frames: some direct, the rest
/// through the frame pump.
pub fn spc_play(bytes: &[u8], rate: u32, frames: usize) {
    let result = SpcPlayer::new(bytes, rate);
    crate::common::probe_err(&result);
    let Ok(mut player) = result else {
        return;
    };
    let direct = frames / 2;
    for _ in 0..direct {
        probe!(player.frame());
        probe!(player.last_error());
    }
    let per_frame = (rate as usize / 50).max(1);
    let ending = player.ends_after();
    let mut pump_player = FramePump::new(player);
    if let Some((length, fade)) = ending {
        pump_player.end_after(length, fade);
    }
    pump(&mut pump_player, per_frame * (frames - direct));
    probe!(pump_player.source().last_error());
}

/// Parse a SAP file without running it.
pub fn sap_parse(bytes: &[u8]) {
    let result = sap_format::parse(bytes);
    probe!(result.as_ref().map(sap_header));
    if let Ok(file) = &result {
        probe!(metadata::sap_meta(file));
    }
}

/// A SAP file's header fields and the shape of its blocks, not their bytes.
fn sap_header(file: &sap_format::SapFile) -> impl std::fmt::Debug + '_ {
    let blocks = file.blocks.iter();
    let shapes: Vec<_> = blocks.map(|it| (it.address, it.data.len())).collect();
    (
        (file.kind, file.songs, file.start_song, file.lines_per_call),
        (&file.title, &file.author, &file.date),
        (file.stereo, file.ntsc, &file.lengths),
        shapes,
    )
}

/// Run a SAP tune's init routine, then `frames` pictures: some direct, the
/// rest through the frame pump.
pub fn sap_play(bytes: &[u8], song: usize, rate: u32, frames: usize) {
    let result = SapPlayer::new(bytes, song, rate);
    crate::common::probe_err(&result);
    let Ok(mut player) = result else {
        return;
    };
    probe!(sap_header(&player.file));
    let direct = frames / 2;
    for _ in 0..direct {
        probe!(player.frame());
        probe!(player.last_error());
    }
    let per_frame = (rate as usize / 50).max(1);
    let ending = player.ends_after();
    let mut pump_player = FramePump::new(player);
    if let Some(length) = ending {
        pump_player.end_after(length, 0);
    }
    pump(&mut pump_player, per_frame * (frames - direct));
    probe!(pump_player.source().last_error());
}

/// Read a YM tune, describe it, and play `frames` of its frames with a seek
/// half way.
pub fn ym_play(bytes: &[u8], place: u64, rate: u32, frames: usize) {
    let result = YmPlayer::new(bytes, rate);
    crate::common::probe_err(&result);
    let Ok(player) = result else {
        return;
    };
    probe!((metadata::ym_meta(player.ym()), ym::timing(player.ym())));
    let per_frame = player.longest_frame();
    let mut pump_player = FramePump::new(player);
    pump(&mut pump_player, per_frame * (frames - frames / 2));
    probe!(pump_player.seek(place));
    pump(&mut pump_player, per_frame * (frames / 2));
    for voice in 0..4 {
        probe!(pump_player.source().voice_pitch(voice));
    }
}

/// Ask a player for `frames` stereo frames a quantum at a time, then for some
/// while paused.
pub fn pump(player: &mut impl Player, frames: usize) {
    let mut out = vec![0.0f32; QUANTUM * 2];
    let mut left = frames;
    while left > 0 {
        let take = left.min(QUANTUM);
        probe!(player.render(&mut out[..take * 2]));
        left -= take;
    }
    probe!(player.position());
    player.set_playing(false);
    probe!(player.render(&mut out));
    probe!(player.position());
    player.set_playing(true);
    // An odd-length buffer has a dangling half frame.
    probe!(player.render(&mut out[..3]));
}

/// Which shape a container took, without formatting the bytes it holds.
pub fn kind(container: &Container) -> &'static str {
    match container {
        Container::Plain(_) => "plain",
        Container::PlainBytes(..) => "plain bytes",
        Container::Zip(_) => "zip",
        Container::Adf(_) => "adf",
        _ => "other",
    }
}

/// List a container, read the first [`MAX_READS`] entries back, and ask for
/// some that are not there. Returns what was read.
pub fn container(container: &Container) -> Vec<Vec<u8>> {
    let entries = tap!(container.entries());
    let mut read = Vec::new();
    if let Ok(entries) = &entries {
        for entry in entries.iter().take(MAX_READS) {
            let result = container.read(&entry.path);
            probe!(result.as_ref().map(Vec::len));
            if let Ok(bytes) = result {
                read.push(bytes);
            }
            // The directory an entry sits in is listed nowhere, but a caller
            // can still ask for it by name, with or without a ZIP's slash.
            if let Some((dir, _)) = entry.path.rsplit_once('/') {
                probe!(container.read(dir).map(|bytes| bytes.len()));
                probe!(container.read(&format!("{dir}/")).map(|bytes| bytes.len()));
            }
        }
    }
    for name in [NAME, "", "missing", "dir/missing", "/", "//"] {
        probe!(container.read(name).map(|bytes| bytes.len()));
    }
    read
}

/// Identify bytes and hand them to whatever plays or decodes that format, as
/// a shell does with a dropped file.
pub fn play_any(bytes: &[u8]) {
    let identified = probe::identify(bytes);
    probe!(identified);
    let Some((format, _)) = identified else {
        return;
    };
    match format {
        Format::Scr
        | Format::Koala
        | Format::ArtStudio
        | Format::Ilbm
        | Format::Degas
        | Format::Neochrome => image(bytes, format),
        Format::ProTracker => module(bytes),
        Format::Anim => animation(bytes),
        Format::Ay => {
            ay_parse(bytes);
            ay_play(bytes, 0, 22_050, 2);
        }
        Format::Sid => {
            sid_parse(bytes);
            let song = sid_format::parse(bytes)
                .map_or(0, |file| usize::from(file.start_song.saturating_sub(1)));
            sid_play(bytes, song, 22_050, 2);
        }
        Format::Nsf => {
            nsf_parse(bytes);
            let song = nsf_format::parse(bytes).map_or(0, |file| usize::from(file.start_song - 1));
            nsf_play(bytes, song, 22_050, 2);
        }
        Format::Gbs => {
            gbs_parse(bytes);
            let song = gbs_format::parse(bytes).map_or(0, |file| usize::from(file.start_song - 1));
            gbs_play(bytes, song, 22_050, 2);
        }
        Format::Spc => {
            spc_parse(bytes);
            spc_play(bytes, 22_050, 2);
        }
        Format::Sap => {
            sap_parse(bytes);
            let song = sap_format::parse(bytes).map_or(0, |file| usize::from(file.start_song));
            sap_play(bytes, song, 22_050, 2);
        }
        Format::Ym => ym_play(bytes, 0, 22_050, 2),
        _ => {}
    }
}
