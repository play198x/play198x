//! ProTracker modules, built as `Module` values and written by the Format198x
//! encoder. Small samples of generated waveforms, and patterns that walk
//! every effect and every song-flow command the engine implements.

use format198x_commodore_amiga_mod::{
    self as pt, CHANNELS, Module, NUM_SAMPLES, Note, ORDER_TABLE_LEN, ROWS_PER_PATTERN, Sample,
};

use crate::{Seeds, item, noise};

type Pattern = [[Note; CHANNELS]; ROWS_PER_PATTERN];

/// Periods from the ProTracker table, octaves 1 to 3, plus two that are not in
/// it, which the engine must look up without finding.
const PERIODS: [u16; 14] = [
    856, 762, 678, 604, 538, 480, 428, 381, 339, 302, 254, 113, 1000, 57,
];

/// Writes the `module` seeds and returns them.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let mut items = vec![
        item("every-effect", encode(&every_effect())),
        item("extended-effects", encode(&extended_effects())),
        item("song-flow", encode(&song_flow())),
        item("stops", encode(&stops())),
        item("waveforms", encode(&waveforms())),
        item("finetunes", encode(&finetunes())),
        item("silent-one-order", encode(&silent())),
    ];
    for magic in [b"M!K!", b"FLT4", b"4CHN"] {
        let mut module = silent();
        module.magic = *magic;
        module.patterns[0][0][0] = note(1, 428, 0xC, 0x40);
        items.push(item(
            &format!("magic-{}", String::from_utf8_lossy(magic)),
            encode(&module),
        ));
    }
    seeds.target(
        "module",
        |bytes| play198x_core::decode::module(bytes).is_ok(),
        &items,
    );
    items
}

fn encode(module: &Module) -> Vec<u8> {
    pt::encode(module).expect("module")
}

fn note(sample: u8, period: u16, effect: u8, param: u8) -> Note {
    Note {
        sample,
        period,
        effect,
        param,
    }
}

fn sample(name: &str, data: Vec<u8>, volume: u8, finetune: u8, loop_words: (u16, u16)) -> Sample {
    let mut name_bytes = [0u8; 22];
    name_bytes[..name.len()].copy_from_slice(name.as_bytes());
    Sample {
        name_bytes,
        data,
        volume,
        finetune_byte: finetune,
        repeat_start_words: loop_words.0,
        repeat_length_words: loop_words.1,
    }
}

fn empty_sample() -> Sample {
    sample("", Vec::new(), 0, 0, (0, 1))
}

/// A square wave of `len` bytes.
fn square(len: usize, cycle: usize) -> Vec<u8> {
    (0..len)
        .map(|i| if i % cycle < cycle / 2 { 0x40 } else { 0xC0 })
        .collect()
}

/// Three instruments: a looped square, a one-shot noise burst and a looped
/// ramp whose loop starts part-way in. The other 28 slots are empty but named,
/// as authors used them for messages.
fn instruments() -> [Sample; NUM_SAMPLES] {
    std::array::from_fn(|slot| match slot {
        0 => sample("square", square(64, 16), 64, 0, (0, 32)),
        1 => sample("noise", noise(200, 7), 48, 0, (0, 1)),
        2 => sample(
            "ramp",
            (0..128).map(|i| (i * 2) as u8).collect(),
            40,
            0x0F,
            (16, 24),
        ),
        _ => {
            let mut empty = empty_sample();
            let text = format!("message line {slot}");
            empty.name_bytes[..text.len()].copy_from_slice(text.as_bytes());
            empty
        }
    })
}

fn module(patterns: Vec<Pattern>, orders: &[u8]) -> Module {
    let mut order_table = [0u8; ORDER_TABLE_LEN];
    order_table[..orders.len()].copy_from_slice(orders);
    let mut title_bytes = [0u8; 20];
    title_bytes[..9].copy_from_slice(b"seed\xE9tune");
    Module {
        title_bytes,
        samples: instruments(),
        song_length: orders.len() as u8,
        order_table,
        restart: 0,
        magic: *b"M.K.",
        patterns,
        trailing: Vec::new(),
    }
}

fn blank() -> Pattern {
    [[Note::default(); CHANNELS]; ROWS_PER_PATTERN]
}

/// Every main effect 0..=F except the song-flow ones, each on a fresh note
/// in one channel and running on in the others, at speed 2 so a bounded
/// render reaches deep into the pattern.
fn every_effect() -> Module {
    let mut patterns = vec![blank(), blank()];
    patterns[0][0][3] = note(0, 0, 0xF, 0x02); // speed 2
    let effects = [0x0, 0x1, 0x2, 0x3, 0x4, 0x5, 0x6, 0x7, 0x8, 0x9, 0xA, 0xC];
    for (pattern, rows) in patterns.iter_mut().zip([0usize, 1]) {
        for row in 0..ROWS_PER_PATTERN {
            let index = row + rows * ROWS_PER_PATTERN;
            let effect = effects[index % effects.len()];
            let param = match effect {
                0xA => [0x0F, 0xF0, 0x23][index % 3], // down, up, both
                0x9 => 0x01,
                _ => (index as u8).wrapping_mul(0x37) | 0x11,
            };
            let period = PERIODS[index % PERIODS.len()];
            let instrument = (index % 3) as u8 + 1;
            pattern[row][0] = note(instrument, period, effect, param);
            if row % 4 == 0 {
                pattern[row][1] = note(instrument, PERIODS[(index + 3) % PERIODS.len()], 0, 0);
            }
            pattern[row][2] = note(0, 0, effect, param);
        }
    }
    // A tempo change near the end, and a sample number with no note.
    patterns[1][40][3] = note(0, 0, 0xF, 0x96);
    patterns[1][41][1] = note(2, 0, 0, 0);
    module(patterns, &[0, 1])
}

/// Every extended effect E0..=EF, each with two parameters, on notes.
fn extended_effects() -> Module {
    let mut pattern = blank();
    pattern[0][3] = note(0, 0, 0xF, 0x03); // speed 3
    for sub in 0..16u8 {
        for (offset, low) in [(0usize, 0x1u8), (1, 0x2)] {
            let row = usize::from(sub) * 4 + offset * 2;
            // E6 and EE are song flow; they get their own module.
            let sub = if sub == 0x6 || sub == 0xE { 0x9 } else { sub };
            pattern[row][0] = note(1, PERIODS[row % 11], 0xE, (sub << 4) | low);
            pattern[row][1] = note(3, PERIODS[(row + 5) % 11], 0xE, (sub << 4) | (low + 2));
            pattern[row + 1][0] = note(0, 0, 0xE, (sub << 4) | low);
        }
    }
    module(vec![pattern], &[0])
}

/// Pattern loops, a pattern delay, a pattern break to a row and a position
/// jump back to the start, so the song loops and timing reports where.
fn song_flow() -> Module {
    let mut patterns = vec![blank(), blank(), blank()];
    patterns[0][0][3] = note(0, 0, 0xF, 0x01); // speed 1
    patterns[0][0][0] = note(1, 428, 0, 0);
    patterns[0][2][1] = note(0, 0, 0xE, 0x60); // loop start
    patterns[0][3][0] = note(2, 381, 0, 0);
    patterns[0][5][1] = note(0, 0, 0xE, 0x62); // loop twice
    patterns[0][6][2] = note(0, 0, 0xE, 0xE2); // delay two rows
    patterns[0][8][0] = note(0, 0, 0xD, 0x10); // break to row 10
    patterns[1][10][0] = note(3, 254, 0, 0);
    patterns[1][12][2] = note(0, 0, 0xE, 0x61);
    patterns[1][14][3] = note(0, 0, 0xE, 0x60); // a nested loop start
    patterns[1][15][3] = note(0, 0, 0xE, 0x63);
    patterns[1][20][0] = note(0, 0, 0xB, 0x02); // jump to order 2
    patterns[1][20][1] = note(0, 0, 0xD, 0x05); // and break with it
    patterns[2][6][0] = note(0, 0, 0xD, 0x99); // a break past the pattern's end
    patterns[2][7][0] = note(1, 856, 0xB, 0x00); // never reached
    let mut module = module(patterns, &[0, 1, 2, 1]);
    module.restart = 1;
    module
}

/// A song that stops itself with `F00`.
fn stops() -> Module {
    let mut pattern = blank();
    pattern[0][0] = note(1, 428, 0xF, 0x01);
    pattern[3][0] = note(2, 339, 0, 0);
    pattern[5][1] = note(0, 0, 0xF, 0x00);
    module(vec![pattern], &[0])
}

/// Vibrato and tremolo under every waveform control value, tone portamento
/// with glissando, and the combined slides.
fn waveforms() -> Module {
    let mut pattern = blank();
    pattern[0][3] = note(0, 0, 0xF, 0x02);
    for control in 0..8u8 {
        let row = usize::from(control) * 8;
        pattern[row][0] = note(1, 428, 0xE, 0x40 | control);
        pattern[row][1] = note(3, 302, 0xE, 0x70 | control);
        pattern[row][2] = note(1, 856, 0xE, 0x30 | (control & 1));
        for step in 1..8 {
            let at = row + step;
            pattern[at][0] = note(0, 0, 0x4, 0x8F - step as u8);
            pattern[at][1] = note(0, 0, 0x7, 0x4C + step as u8);
            pattern[at][2] = note(0, if step == 1 { 113 } else { 0 }, 0x3, 0x08);
            pattern[at][3] = note(0, 0, if step % 2 == 0 { 0x5 } else { 0x6 }, 0x21);
        }
    }
    module(vec![pattern], &[0])
}

/// Sixteen instruments, one per finetune value, each played once.
fn finetunes() -> Module {
    let mut module = module(vec![blank()], &[0]);
    for slot in 0..16 {
        module.samples[slot] = sample(
            &format!("finetune {slot}"),
            square(32, 8),
            64,
            slot as u8,
            (0, 16),
        );
        module.patterns[0][slot * 2][slot % CHANNELS] =
            note(slot as u8 + 1, PERIODS[slot % 11], 0xE, 0x50 | slot as u8);
    }
    module
}

/// One pattern with nothing in it.
fn silent() -> Module {
    module(vec![blank()], &[0])
}
