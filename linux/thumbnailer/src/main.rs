//! A narrow Linux file-manager adapter, not the general Play198x CLI.
#![forbid(unsafe_code)]
use play198x_core::{decode, probe};
use std::{
    error::Error,
    fs::File,
    io::{self, Read},
    path::Path,
};

const SCR_LEN: usize = 6912;

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn thumbnail(path: &Path, requested: u32) -> Result<Vec<u8>, Box<dyn Error>> {
    if !std::fs::metadata(path)?.is_file() {
        return Err(invalid("input is not a regular file").into());
    }
    let file = File::open(path)?;
    if !file.metadata()?.is_file() {
        return Err(invalid("input is not a regular file").into());
    }
    let mut bytes = Vec::with_capacity(SCR_LEN + 1);
    file.take((SCR_LEN + 1) as u64).read_to_end(&mut bytes)?;
    // Raw screens have no magic. Refuse identifiable foreign formats even
    // when their size matches, notably Windows executables named .scr.
    if bytes.len() != SCR_LEN
        || bytes.starts_with(b"MZ")
        || !matches!(probe::identify(&bytes), Some((probe::Format::Scr, _)))
    {
        return Err(invalid("not a supported raw Spectrum screen").into());
    }
    let image = decode::image(&bytes, probe::Format::Scr)?;
    let width = requested.min(image.width);
    let height = (image.height * width / image.width).max(1);
    let mut scaled = Vec::with_capacity((width * height * 4) as usize);
    for y in 0..height {
        for x in 0..width {
            let offset =
                ((y * image.height / height * image.width + x * image.width / width) * 4) as usize;
            scaled.extend_from_slice(&image.rgba[offset..offset + 4]);
        }
    }

    let mut png = Vec::new();
    let mut encoder = png::Encoder::new(&mut png, width, height);
    encoder.set_color(png::ColorType::Rgba);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(&scaled)?;
    writer.finish()?;
    Ok(png)
}

fn run() -> Result<(), Box<dyn Error>> {
    let args: Vec<_> = std::env::args_os().skip(1).collect();
    let [size, input, output] = args.as_slice() else {
        return Err(invalid("usage: play198x-scr-thumbnailer SIZE INPUT OUTPUT").into());
    };
    let size: u32 = size
        .to_str()
        .ok_or_else(|| invalid("invalid size"))?
        .parse()?;
    if size == 0 {
        return Err(invalid("size must be positive").into());
    }
    let png = thumbnail(Path::new(input), size)?;
    // The thumbnail service supplies a fresh output path. Never clobber a
    // pre-existing path (including the source image or an output symlink).
    std::io::Write::write_all(&mut File::create_new(output)?, &png)?;
    Ok(())
}

fn main() {
    if let Err(error) = run() {
        eprintln!("play198x-scr-thumbnailer: {error}");
        std::process::exit(1);
    }
}
