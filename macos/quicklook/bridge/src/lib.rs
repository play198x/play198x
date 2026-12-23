//! Bounded, read-only HTML for the Finder preview. No macOS dependency here.
use format198x_commodore_amiga_adf::{Disk, EntryKind};
use std::fmt::Write;

const MAX_ENTRIES: usize = 512;
const MAX_DEPTH: usize = 16;
pub const MAX_INPUT: usize = 1_802_240;

fn escape(value: &str) -> String {
    let mut out = String::new();
    for ch in value.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            c if c.is_control() => out.push('\u{fffd}'),
            c => out.push(c),
        }
    }
    out
}

fn tree(disk: &Disk<'_>, path: &str, depth: usize, left: &mut usize, out: &mut String) {
    let Ok(mut entries) = disk.list(path) else {
        out.push_str("<p>Directory could not be read.</p>");
        return;
    };
    entries.sort_by(|a, b| a.name.cmp(&b.name));
    if entries.is_empty() {
        out.push_str("<p>No entries in this directory.</p>");
        return;
    }
    out.push_str("<ul>");
    for entry in entries {
        if *left == 0 {
            out.push_str("<li>Preview entry limit reached.</li>");
            break;
        }
        *left -= 1;
        let name = escape(&entry.name);
        if matches!(entry.kind, EntryKind::Directory) {
            let _ = write!(out, "<li><strong>{name}/</strong>");
            if depth >= MAX_DEPTH {
                out.push_str("<p>Preview depth limit reached.</p>");
            } else if !entry.name.is_empty()
                && !entry.name.contains(['/', ':'])
                && !matches!(entry.name.as_str(), "." | "..")
            {
                let child = if path.is_empty() {
                    entry.name
                } else {
                    format!("{path}/{}", entry.name)
                };
                tree(disk, &child, depth + 1, left, out);
            } else {
                out.push_str("<p>Directory name cannot be navigated.</p>");
            }
            out.push_str("</li>");
        } else {
            let _ = write!(out, "<li>{name} <small>{} bytes</small></li>", entry.size);
        }
    }
    out.push_str("</ul>");
}

pub fn render(bytes: &[u8]) -> String {
    let mut html = String::from(
        r#"<!doctype html><html lang="en"><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'unsafe-inline'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<style>:root{color-scheme:light dark}body{font:16px system-ui;margin:2rem;overflow-wrap:anywhere}
h1{line-height:1.15}small{margin-inline-start:.6rem}li{margin-block:.3rem}ul{padding-inline-start:1.4rem}</style>
<title>Amiga floppy disk</title><body><p>Amiga floppy disk</p>"#,
    );
    if bytes.len() > MAX_INPUT {
        html.push_str(
            "<h1>Preview unavailable</h1><p>This image exceeds the maximum supported ADF size.</p>",
        );
    } else {
        match Disk::open(bytes) {
            Ok(disk) => {
                let label = escape(&disk.label());
                let fs = disk.filesystem().name().to_ascii_uppercase();
                let _ = write!(
                    html,
                    "<h1>{label}</h1><p>{fs} · {} KiB</p><h2>Files</h2>",
                    bytes.len() / 1024
                );
                let mut remaining = MAX_ENTRIES;
                tree(&disk, "", 0, &mut remaining, &mut html);
            }
            Err(error) => {
                let _ = write!(
                    html,
                    "<h1>Preview unavailable</h1><p>{}</p>",
                    escape(&error.to_string())
                );
            }
        }
    }
    html.push_str("</body></html>");
    html
}

/// Render UTF-8 HTML to caller-owned storage; zero means insufficient output space.
///
/// # Safety
/// Input and output must be valid, non-overlapping buffers of the supplied sizes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn play198x_adf_preview(
    input: *const u8,
    input_len: usize,
    output: *mut u8,
    output_capacity: usize,
) -> usize {
    if input.is_null() && input_len != 0 || output.is_null() || input_len > MAX_INPUT {
        return 0;
    }
    // Swift borrows both buffers for this call. Never retain either pointer.
    let bytes = if input_len == 0 {
        &[]
    } else {
        unsafe { std::slice::from_raw_parts(input, input_len) }
    };
    let html = render(bytes);
    if html.len() > output_capacity {
        return 0;
    }
    unsafe { std::ptr::copy_nonoverlapping(html.as_ptr(), output, html.len()) };
    html.len()
}

#[cfg(test)]
mod tests {
    use super::*;
    use format198x_commodore_amiga_adf::{FileSystem, HD, Volume};

    #[test]
    fn renders_ofs_and_ffs_without_treating_disk_names_as_markup() {
        for (fs, label) in [(FileSystem::Ofs, "OFS"), (FileSystem::Ffs, "FFS")] {
            let mut volume = Volume::new("A <tag>", fs);
            if fs == FileSystem::Ffs {
                volume.set_geometry(HD);
            }
            volume.add_dir("docs").unwrap();
            volume.add_file("docs/a&b.txt", b"abc").unwrap();
            let image = volume.build().unwrap();
            let html = render(&image);
            assert!(html.contains("<h1>A &lt;tag&gt;</h1>"));
            assert!(html.contains(&format!("<p>{label} · ")));
            assert!(html.contains("<strong>docs/</strong>"));
            assert!(html.contains("a&amp;b.txt <small>3 bytes</small>"));
            assert!(!html.contains("<tag>"));
        }
    }

    #[test]
    fn an_82_cylinder_image_is_previewed() {
        let mut volume = Volume::new("Magazine", FileSystem::Ofs);
        volume.add_file("readme", b"abc").unwrap();
        let mut image = volume.build().unwrap();
        image.resize(923_648, 0);
        assert!(render(&image).contains("readme <small>3 bytes</small>"));
    }

    #[test]
    fn malformed_and_oversize_images_have_a_readable_failure() {
        assert!(render(b"not an ADF").contains("Preview unavailable"));
        assert!(render(&vec![0; MAX_INPUT + 1]).contains("exceeds"));
    }

    #[test]
    fn bridge_checks_capacity_and_does_not_alter_input() {
        let disk = Volume::new("Test", FileSystem::Ofs).build().unwrap();
        let original = disk.clone();
        let mut output = [0_u8; 4096];
        let len = unsafe {
            play198x_adf_preview(disk.as_ptr(), disk.len(), output.as_mut_ptr(), output.len())
        };
        assert_eq!(std::str::from_utf8(&output[..len]).unwrap(), render(&disk));
        assert_eq!(disk, original);
        assert_eq!(
            unsafe { play198x_adf_preview(disk.as_ptr(), disk.len(), output.as_mut_ptr(), 1) },
            0
        );
    }

    #[test]
    fn tree_depth_is_bounded() {
        let mut disk = Volume::new("Deep", FileSystem::Ffs);
        let path = (0..25).map(|_| "child").collect::<Vec<_>>().join("/");
        disk.add_dir(&path).unwrap();
        assert!(render(&disk.build().unwrap()).contains("Preview depth limit reached"));
    }
}

mod thumbnail;
