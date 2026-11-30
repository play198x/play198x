//! Amiga ANIM files built in code, and a read-only survey of their structure.
//!
//! The survey is a measuring instrument for the corpus sweep in
//! `anim_corpus.rs`, not a decoder: it walks the IFF tree, reads each frame's
//! `ANHD`, and says whether the file falls inside the cohort the ANIM
//! specification accepts (`docs/specs/2026-08-31-amiga-anim.md` in the
//! `play198x/docs` repo). `anim_survey.rs` checks it against files built here,
//! so that a corpus figure means what it says.
//!
//! `ANHD` layout, from the IFF ANIM specification (Sparta Inc., 1988): 40
//! bytes — `operation:u8 mask:u8 w:u16 h:u16 x:i16 y:i16 abstime:u32
//! reltime:u32 interleave:u8 pad0:u8 bits:u32 pad:[u8; 16]`, big-endian.

use std::collections::BTreeMap;

use format198x_commodore_amiga_ilbm as ilbm;

/// `ANHD` payload length in bytes.
pub const ANHD_LEN: usize = 40;

/// One IFF chunk: ID, big-endian length, payload, pad byte to even length.
pub fn chunk(id: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len() + 1);
    out.extend_from_slice(id);
    out.extend_from_slice(&u32::try_from(payload.len()).unwrap().to_be_bytes());
    out.extend_from_slice(payload);
    if payload.len() % 2 == 1 {
        out.push(0);
    }
    out
}

/// A `FORM` of type `kind` around already-encoded child chunks.
pub fn form(kind: &[u8; 4], children: &[u8]) -> Vec<u8> {
    let mut payload = kind.to_vec();
    payload.extend_from_slice(children);
    chunk(b"FORM", &payload)
}

/// The `ANHD` fields a fixture varies; everything else is zero.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Anhd {
    pub operation: u8,
    pub interleave: u8,
    pub bits: u32,
    pub reltime: u32,
    /// Fill `pad0` and the trailing pad with non-zero bytes, as writers that
    /// never cleared the header did.
    pub pad_junk: bool,
}

impl Anhd {
    /// The accepted shape: operation 5, default interleave, store.
    pub fn op5(reltime: u32) -> Self {
        Self {
            operation: 5,
            interleave: 0,
            bits: 0,
            reltime,
            pad_junk: false,
        }
    }

    pub fn bytes(self) -> [u8; ANHD_LEN] {
        let mut p = [0u8; ANHD_LEN];
        p[0] = self.operation;
        p[14..18].copy_from_slice(&self.reltime.to_be_bytes());
        p[18] = self.interleave;
        p[20..24].copy_from_slice(&self.bits.to_be_bytes());
        if self.pad_junk {
            p[19] = 0xA5;
            p[24..].fill(0x5A);
        }
        p
    }
}

/// One op in an operation-5 column, as the ANIM specification lists them.
#[derive(Debug, Clone)]
pub enum Op {
    /// `n` (1..=0x7F): move down `n` rows.
    Skip(u8),
    /// `0, count, value`: write `value` into `count` rows.
    Same(u8, u8),
    /// `0x80 | len`, then the bytes: write one per row.
    Uniq(Vec<u8>),
}

/// An operation-5 `DLTA`: sixteen plane pointers, then each present plane's
/// op lists, one list per byte column. `None` leaves a plane unchanged.
pub fn dlta(planes: &[Option<Vec<Vec<Op>>>]) -> Vec<u8> {
    let mut out = vec![0u8; 64];
    for (plane, columns) in planes.iter().enumerate() {
        let Some(columns) = columns else { continue };
        let at = u32::try_from(out.len()).unwrap();
        out[plane * 4..plane * 4 + 4].copy_from_slice(&at.to_be_bytes());
        for ops in columns {
            out.push(u8::try_from(ops.len()).unwrap());
            for op in ops {
                match op {
                    Op::Skip(n) => out.push(*n),
                    Op::Same(count, value) => out.extend_from_slice(&[0, *count, *value]),
                    Op::Uniq(bytes) => {
                        out.push(0x80 | u8::try_from(bytes.len()).unwrap());
                        out.extend_from_slice(bytes);
                    }
                }
            }
        }
    }
    out
}

/// A delta frame applying `dlta` with the accepted header shape.
pub fn delta(reltime: u32, dlta: Vec<u8>) -> DeltaFrame {
    DeltaFrame {
        anhd: Anhd::op5(reltime),
        extra: Vec::new(),
        dlta: Some(dlta),
    }
}

/// One delta frame: a `FORM ILBM` holding `ANHD`, then any extra chunks in
/// order, then `DLTA` unless `dlta` is `None`.
pub struct DeltaFrame {
    pub anhd: Anhd,
    pub extra: Vec<([u8; 4], Vec<u8>)>,
    pub dlta: Option<Vec<u8>>,
}

impl DeltaFrame {
    /// An accepted-shape frame with an empty operation-5 delta: sixteen zero
    /// plane pointers, so every plane is unchanged.
    pub fn unchanged(reltime: u32) -> Self {
        Self {
            anhd: Anhd::op5(reltime),
            extra: Vec::new(),
            dlta: Some(vec![0; 64]),
        }
    }

    fn encode(&self) -> Vec<u8> {
        let mut children = chunk(b"ANHD", &self.anhd.bytes());
        for (id, payload) in &self.extra {
            children.extend_from_slice(&chunk(id, payload));
        }
        if let Some(dlta) = &self.dlta {
            children.extend_from_slice(&chunk(b"DLTA", dlta));
        }
        form(b"ILBM", &children)
    }
}

/// A `FORM ANIM`: the initial frame as a complete `FORM ILBM` (as
/// `ilbm::encode` writes it), then each delta frame.
pub fn anim(initial: &[u8], frames: &[DeltaFrame]) -> Vec<u8> {
    let mut children = initial.to_vec();
    for frame in frames {
        children.extend_from_slice(&frame.encode());
    }
    form(b"ANIM", &children)
}

/// A small initial frame: `width × height`, `n_planes` planes, every pixel
/// index distinct enough to notice a misplaced byte.
pub fn initial_ilbm(width: u16, height: u16, n_planes: u8) -> Vec<u8> {
    let max = if n_planes == 8 {
        0xFF
    } else {
        (1u8 << n_planes) - 1
    };
    let pixels = (0..usize::from(width) * usize::from(height))
        .map(|i| (i as u8).wrapping_mul(37) & max)
        .collect();
    let image = ilbm::Ilbm {
        width,
        height,
        n_planes,
        palette: (0..=max).map(|i| [i, i, i]).collect(),
        pixels,
        camg: 0,
        x_aspect: 10,
        y_aspect: 11,
    };
    ilbm::encode(&image, ilbm::Compression::ByteRun1).unwrap()
}

/// What one delta frame's `ANHD` declared.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DeltaInfo {
    pub operation: u8,
    pub interleave: u8,
    pub bits: u32,
    pub reltime: u32,
    /// Whether `pad0` or the 16 trailing pad bytes are non-zero — evidence
    /// that the writer left the structure uninitialised.
    pub pad_nonzero: bool,
}

/// The structure of one `FORM ANIM`, as far as the survey reads it.
#[derive(Debug, Default)]
pub struct Survey {
    pub width: u16,
    pub height: u16,
    pub n_planes: u8,
    pub camg: u32,
    /// Delta frames: every nested `FORM ILBM` after the first.
    pub deltas: Vec<DeltaInfo>,
    /// Delta frames that carry a `CMAP`.
    pub palette_changes: usize,
    /// Delta frames whose `BMHD` or `CAMG` differs from the initial frame.
    pub geometry_changes: usize,
    /// `SBDY` chunks or nested `FORM 8SVX` anywhere in the file.
    pub audio: usize,
    /// Nested FORMs that are neither `ILBM` nor `8SVX`.
    pub other_forms: usize,
    /// Every chunk ID seen inside delta frames, with its count.
    pub delta_chunks: BTreeMap<String, usize>,
}

/// Where a file falls against the accepted cohort.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Verdict {
    Accepted,
    /// Well-formed but outside the cohort; names what put it there.
    Refused(String),
}

impl Survey {
    pub fn verdict(&self) -> Verdict {
        if self.audio > 0 {
            return Verdict::Refused("embedded audio".to_owned());
        }
        if self.other_forms > 0 {
            return Verdict::Refused("nested FORM that is not ILBM".to_owned());
        }
        if self.geometry_changes > 0 {
            return Verdict::Refused("geometry or display mode changes".to_owned());
        }
        for delta in &self.deltas {
            if delta.operation != 5 {
                return Verdict::Refused(format!("operation {}", delta.operation));
            }
            if delta.interleave != 0 {
                return Verdict::Refused(format!("interleave {}", delta.interleave));
            }
            if delta.bits != 0 {
                return Verdict::Refused(format!("bits {:#x}", delta.bits));
            }
        }
        Verdict::Accepted
    }
}

/// Is this a `FORM ANIM`? Four bytes of magic plus the form type.
pub fn is_anim(bytes: &[u8]) -> bool {
    bytes.get(0..4) == Some(b"FORM") && bytes.get(8..12) == Some(b"ANIM")
}

/// Walk the chunks of a FORM payload (after its type), calling `each` with
/// every child's ID, payload, and whole encoded bytes. Rejects any child that
/// overruns its parent.
fn children<'a>(
    payload: &'a [u8],
    mut each: impl FnMut(&'a [u8], &'a [u8], &'a [u8]) -> Result<(), String>,
) -> Result<(), String> {
    let mut pos = 0usize;
    while pos + 8 <= payload.len() {
        let id = &payload[pos..pos + 4];
        let size = u32::from_be_bytes(payload[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let end = (pos + 8)
            .checked_add(size)
            .filter(|&end| end <= payload.len())
            .ok_or_else(|| format!("{} chunk overruns its parent", ascii(id)))?;
        each(id, &payload[pos + 8..end], &payload[pos..end])?;
        pos = end + (size & 1);
    }
    Ok(())
}

fn ascii(id: &[u8]) -> String {
    id.iter()
        .map(|&b| {
            if b.is_ascii_graphic() || b == b' ' {
                b as char
            } else {
                '?'
            }
        })
        .collect()
}

/// Survey a `FORM ANIM`. `Err` means corrupt: truncated, overrunning, an
/// initial frame the ILBM decoder rejects, or a delta frame with no `ANHD`
/// or no `DLTA`.
pub fn survey(bytes: &[u8]) -> Result<Survey, String> {
    if !is_anim(bytes) {
        return Err("not a FORM ANIM".to_owned());
    }
    let size = u32::from_be_bytes(bytes[4..8].try_into().unwrap()) as usize;
    let payload = bytes
        .get(12..8 + size)
        .filter(|_| size >= 4)
        .ok_or("FORM ANIM truncated")?;

    let mut survey = Survey::default();
    let mut initial: Option<(Vec<u8>, u32)> = None;

    children(payload, |id, body, whole| {
        match id {
            b"FORM" => {
                let kind = body.get(0..4).ok_or("nested FORM has no type")?;
                match kind {
                    b"ILBM" => {}
                    b"8SVX" => {
                        survey.audio += 1;
                        return Ok(());
                    }
                    _ => {
                        survey.other_forms += 1;
                        return Ok(());
                    }
                }
                let frame = &body[4..];
                match &initial {
                    None => {
                        let image =
                            ilbm::decode(whole).map_err(|err| format!("initial frame: {err}"))?;
                        survey.width = image.width;
                        survey.height = image.height;
                        survey.n_planes = image.n_planes;
                        survey.camg = image.camg;
                        let bmhd = find(frame, b"BMHD")?.unwrap_or_default();
                        initial = Some((bmhd.get(0..10).unwrap_or_default().to_vec(), image.camg));
                    }
                    Some((initial_bmhd, initial_camg)) => {
                        let mut anhd = None;
                        let mut dlta = false;
                        let mut changed = false;
                        let mut palette = false;
                        children(frame, |id, body, _| {
                            *survey.delta_chunks.entry(ascii(id)).or_default() += 1;
                            match id {
                                b"ANHD" => {
                                    if body.len() < 24 {
                                        return Err("ANHD shorter than 24 bytes".to_owned());
                                    }
                                    anhd = Some(DeltaInfo {
                                        operation: body[0],
                                        reltime: u32::from_be_bytes(
                                            body[14..18].try_into().unwrap(),
                                        ),
                                        interleave: body[18],
                                        bits: u32::from_be_bytes(body[20..24].try_into().unwrap()),
                                        pad_nonzero: body[19] != 0
                                            || body
                                                .get(24..)
                                                .is_some_and(|pad| pad.iter().any(|&b| b != 0)),
                                    });
                                }
                                b"DLTA" => dlta = true,
                                b"CMAP" => palette = true,
                                b"SBDY" => survey.audio += 1,
                                b"BMHD" => {
                                    changed |= body.get(0..10) != Some(initial_bmhd.as_slice())
                                }
                                b"CAMG" => {
                                    changed |= body
                                        .get(0..4)
                                        .map(|b| u32::from_be_bytes(b.try_into().unwrap()))
                                        != Some(*initial_camg);
                                }
                                _ => {}
                            }
                            Ok(())
                        })?;
                        let anhd = anhd.ok_or("delta frame has no ANHD")?;
                        if !dlta {
                            return Err("delta frame has no DLTA".to_owned());
                        }
                        survey.deltas.push(anhd);
                        survey.palette_changes += usize::from(palette);
                        survey.geometry_changes += usize::from(changed);
                    }
                }
            }
            b"SBDY" => survey.audio += 1,
            _ => {}
        }
        Ok(())
    })?;

    if initial.is_none() {
        return Err("no initial FORM ILBM".to_owned());
    }
    Ok(survey)
}

/// The payload of the first `id` chunk among a FORM's children.
fn find<'a>(frame: &'a [u8], id: &[u8; 4]) -> Result<Option<&'a [u8]>, String> {
    let mut found = None;
    children(frame, |child, body, _| {
        if found.is_none() && child == id {
            found = Some(body);
        }
        Ok(())
    })?;
    Ok(found)
}
