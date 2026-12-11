//! Amiga IFF ANIM operation 5, built from the IFF ANIM specification's
//! layout (Sparta Inc., 1988) around an initial frame from the ILBM writer.
//!
//! `ANHD` is 40 bytes: `operation:u8 mask:u8 w:u16 h:u16 x:i16 y:i16
//! abstime:u32 reltime:u32 interleave:u8 pad0:u8 bits:u32 pad:[u8; 16]`.
//! A `DLTA` is sixteen plane pointers, then one op list per byte column.

use format198x_commodore_amiga_ilbm as ilbm;

use crate::images::chunk;
use crate::{Seeds, item};

/// One op in an operation-5 column.
enum Op {
    /// Move down `n` rows (1..=0x7F).
    Skip(u8),
    /// `0, count, value`: write `value` into `count` rows.
    Same(u8, u8),
    /// `0x80 | len` then the bytes, one per row.
    Uniq(Vec<u8>),
}

/// Writes the `anim` seeds and returns them.
pub fn all(seeds: &mut Seeds) -> Vec<(String, Vec<u8>)> {
    let small = initial(16, 6, 2, 0);
    let delta = || {
        dlta(&[
            Some(vec![
                vec![Op::Same(3, 0xAA), Op::Skip(1), Op::Uniq(vec![1, 2])],
                vec![Op::Uniq(vec![0xFF; 6])],
            ]),
            Some(vec![vec![], vec![Op::Skip(2), Op::Same(4, 0x0F)]]),
        ])
    };
    let mut items = vec![
        item("initial-frame-only", anim(&small, &[])),
        item(
            "three-deltas",
            anim(
                &small,
                &[
                    frame(anhd(5, 2, false), delta(), &[]),
                    frame(anhd(5, 3, false), delta(), &[]),
                    frame(anhd(5, 1, false), dlta(&[None, None]), &[]),
                ],
            ),
        ),
        // Every reltime zero: the file does not set its own speed.
        item(
            "speed-unset",
            anim(
                &small,
                &[
                    frame(anhd(5, 0, false), delta(), &[]),
                    frame(anhd(5, 0, false), delta(), &[]),
                ],
            ),
        ),
        // Palette changes beside empty deltas, as colour-cycling files do, and
        // one that grows the palette.
        item(
            "palette-cycling",
            anim(
                &small,
                &[
                    frame(
                        anhd(5, 1, false),
                        Vec::new(),
                        &[(*b"CMAP", vec![9, 8, 7, 6, 5, 4, 3, 2, 1, 0, 0, 0])],
                    ),
                    frame(
                        anhd(5, 1, false),
                        Vec::new(),
                        &[(*b"CMAP", (0..15).collect())],
                    ),
                ],
            ),
        ),
        // A header nobody cleared: interleave and bits are junk and ignored.
        item(
            "uninitialised-header",
            anim(
                &small,
                &[frame(
                    {
                        let mut header = anhd(5, 4, true);
                        header[18] = 7;
                        header[20..24].copy_from_slice(&0xDEAD_BEEFu32.to_be_bytes());
                        header
                    },
                    delta(),
                    &[],
                )],
            ),
        ),
        // Repeated BMHD and CAMG in a delta frame that agree with the first.
        item("repeated-geometry", {
            let first = initial(16, 6, 2, 0);
            let bmhd = find(&first, b"BMHD");
            anim(
                &first,
                &[frame(
                    anhd(5, 2, false),
                    delta(),
                    &[(*b"BMHD", bmhd), (*b"CAMG", vec![0, 0, 0, 0])],
                )],
            )
        }),
        item(
            "ham6",
            anim(
                &initial(16, 4, 6, 0x800),
                &[frame(anhd(5, 1, false), six_plane_delta(), &[])],
            ),
        ),
        item(
            "extra-half-brite",
            anim(
                &initial(16, 4, 6, 0x80),
                &[frame(anhd(5, 1, false), six_plane_delta(), &[])],
            ),
        ),
        item(
            "hires-8-planes",
            anim(
                &initial(32, 3, 8, ilbm::CAMG_HIRES),
                &[frame(
                    anhd(5, 1, false),
                    dlta(
                        &(0..8)
                            .map(|plane| {
                                (plane == 7).then(|| {
                                    (0..4).map(|column| vec![Op::Same(3, column)]).collect()
                                })
                            })
                            .collect::<Vec<_>>(),
                    ),
                    &[],
                )],
            ),
        ),
    ];
    // Unknown chunks beside the frames, which are skipped.
    let mut extra = items[1].1.clone();
    let annotation = chunk(b"ANNO", b"made by seedgen");
    extra.extend_from_slice(&annotation);
    let size = (extra.len() - 8) as u32;
    extra[4..8].copy_from_slice(&size.to_be_bytes());
    items.push(item("trailing-annotation", extra));

    seeds.target(
        "anim",
        |bytes| play198x_core::anim::Animation::open(bytes.to_vec()).is_ok(),
        &items,
    );
    items
}

/// The initial frame: a complete ILBM from the writer.
fn initial(width: u16, height: u16, n_planes: u8, camg: u32) -> Vec<u8> {
    let colours = if camg & 0x800 != 0 {
        16
    } else {
        1usize << n_planes
    };
    let pixels = (0..usize::from(width) * usize::from(height))
        .map(|i| ((i * 37) % (1usize << n_planes)) as u8)
        .collect();
    let image = ilbm::Ilbm {
        width,
        height,
        n_planes,
        palette: (0..colours)
            .map(|i| [i as u8, 0x40, 0xFF - i as u8])
            .collect(),
        pixels,
        camg,
        x_aspect: 10,
        y_aspect: 11,
    };
    ilbm::encode(&image, ilbm::Compression::ByteRun1).expect("ilbm")
}

/// An `ANHD` for `operation`, with junk in its pad bytes when `junk`.
fn anhd(operation: u8, reltime: u32, junk: bool) -> [u8; 40] {
    let mut header = [0u8; 40];
    header[0] = operation;
    header[14..18].copy_from_slice(&reltime.to_be_bytes());
    if junk {
        header[19] = 0xA5;
        header[24..].fill(0x5A);
    }
    header
}

/// An operation-5 `DLTA`; `None` leaves a plane unchanged.
fn dlta(planes: &[Option<Vec<Vec<Op>>>]) -> Vec<u8> {
    let mut out = vec![0u8; 64];
    for (plane, columns) in planes.iter().enumerate() {
        let Some(columns) = columns else { continue };
        let at = out.len() as u32;
        out[plane * 4..plane * 4 + 4].copy_from_slice(&at.to_be_bytes());
        for ops in columns {
            out.push(ops.len() as u8);
            for op in ops {
                match op {
                    Op::Skip(n) => out.push(*n),
                    Op::Same(count, value) => out.extend_from_slice(&[0, *count, *value]),
                    Op::Uniq(bytes) => {
                        out.push(0x80 | bytes.len() as u8);
                        out.extend_from_slice(bytes);
                    }
                }
            }
        }
    }
    out
}

/// A delta touching every plane of a six-plane frame, so HAM and EHB control
/// bits change.
fn six_plane_delta() -> Vec<u8> {
    let planes: Vec<_> = (0..6u8)
        .map(|plane| {
            Some(vec![
                vec![Op::Same(2, 0x55 ^ plane)],
                vec![Op::Skip(1), Op::Uniq(vec![plane, !plane, plane])],
            ])
        })
        .collect();
    dlta(&planes)
}

/// One delta frame: `FORM ILBM` holding `ANHD`, any extra chunks, then the
/// `DLTA`.
fn frame(anhd: [u8; 40], dlta: Vec<u8>, extra: &[([u8; 4], Vec<u8>)]) -> Vec<u8> {
    let mut children = chunk(b"ANHD", &anhd);
    for (id, payload) in extra {
        children.extend(chunk(id, payload));
    }
    children.extend(chunk(b"DLTA", &dlta));
    form(b"ILBM", &children)
}

fn form(kind: &[u8; 4], children: &[u8]) -> Vec<u8> {
    let mut payload = kind.to_vec();
    payload.extend_from_slice(children);
    chunk(b"FORM", &payload)
}

/// A `FORM ANIM` around the initial frame and the deltas.
fn anim(initial: &[u8], frames: &[Vec<u8>]) -> Vec<u8> {
    let mut children = initial.to_vec();
    for frame in frames {
        children.extend_from_slice(frame);
    }
    form(b"ANIM", &children)
}

/// The payload of the first `id` chunk inside a `FORM`.
fn find(form: &[u8], id: &[u8; 4]) -> Vec<u8> {
    let mut at = 12;
    while at + 8 <= form.len() {
        let len = u32::from_be_bytes(form[at + 4..at + 8].try_into().expect("len")) as usize;
        if &form[at..at + 4] == id {
            return form[at + 8..at + 8 + len].to_vec();
        }
        at += 8 + len + len % 2;
    }
    panic!("no {} chunk", String::from_utf8_lossy(id));
}
