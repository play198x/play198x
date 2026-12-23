//! Open a file and find out whether it is something to hear or to look at.

use std::ffi::CStr;

use play198x_core::container::Container;
use play198x_core::decode::Image;
use play198x_core::engine::Engine;
use play198x_core::metadata::{ModuleMeta, module_meta};
use play198x_core::probe::{Confidence, Format, identify};
use play198x_core::{Error, decode};

pub enum Opened {
    Tune {
        meta: ModuleMeta,
        engine: Box<Engine>,
    },
    Picture {
        image: Image,
        format: &'static CStr,
        /// The file has no signature, so this is a guess from its size.
        probable: bool,
    },
}

/// Open the one file in `bytes`. Errors are messages for the reader.
pub fn open(bytes: Vec<u8>, name: &str, sample_rate: u32) -> Result<Opened, String> {
    let container = Container::from_bytes(bytes, name).map_err(message)?;
    let entries = container.entries().map_err(message)?;
    let [entry] = entries.as_slice() else {
        return Err(format!(
            "This holds {} files. Play198x can't list them yet.",
            entries.len()
        ));
    };
    let bytes = container.read(&entry.path).map_err(message)?;
    let Some((format, confidence)) = identify(&bytes) else {
        return Err("Play198x doesn't recognise this file.".to_owned());
    };
    let picture = |name| {
        Ok(Opened::Picture {
            image: decode::image(&bytes, format).map_err(message)?,
            format: name,
            probable: confidence == Confidence::Probable,
        })
    };
    match format {
        Format::ProTracker => {
            let module = decode::module(&bytes).map_err(message)?;
            Ok(Opened::Tune {
                meta: module_meta(&module, sample_rate),
                engine: Box::new(Engine::new(module, sample_rate)),
            })
        }
        Format::Scr => picture(c"ZX Spectrum screen"),
        Format::Koala => picture(c"C64 Koala picture"),
        Format::ArtStudio => picture(c"C64 Art Studio picture"),
        Format::Ilbm => picture(c"Amiga ILBM picture"),
        Format::Anim => Err(not_yet("an Amiga animation")),
        Format::Ay => Err(not_yet("a ZX Spectrum .ay tune")),
        Format::Sid => Err(not_yet("a C64 SID tune")),
        _ => Err(not_yet("a file from a newer format")),
    }
}

fn not_yet(what: &str) -> String {
    format!("This is {what}. Play198x can't play those yet.")
}

/// The core's own message, as a sentence.
fn message(error: Error) -> String {
    let text = error.to_string();
    let mut chars = text.chars();
    chars.next().map_or_else(String::new, |first| {
        format!("{}{}.", first.to_uppercase(), chars.as_str())
    })
}
