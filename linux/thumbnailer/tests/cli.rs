use std::{fs, io::BufReader, path::PathBuf, process::Command};

struct Fixture(PathBuf);

impl Fixture {
    fn new(name: &str) -> Self {
        let path =
            std::env::temp_dir().join(format!("play198x-thumbnail-{}-{name}", std::process::id()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn image_is_read_only_and_thumbnail_is_4_by_3_with_correct_orientation() {
    let dir = Fixture::new("image");
    let input = dir.0.join("four colours' screen.scr");
    let output = dir.0.join("preview image.png");
    let mut bytes = [0; 6912];
    for row in 0..24 {
        for col in 0..32 {
            let paper = match (row < 12, col < 16) {
                (true, true) => 2,
                (true, false) => 6,
                (false, true) => 4,
                (false, false) => 1,
            };
            bytes[6144 + row * 32 + col] = 0x40 | (paper << 3);
        }
    }
    fs::write(&input, bytes).unwrap();
    let status = Command::new(env!("CARGO_BIN_EXE_play198x-scr-thumbnailer"))
        .arg("128")
        .arg(&input)
        .arg(&output)
        .status()
        .unwrap();
    assert!(status.success());
    assert_eq!(fs::read(input).unwrap(), bytes);
    let decoder = png::Decoder::new(BufReader::new(fs::File::open(output).unwrap()));
    let mut reader = decoder.read_info().unwrap();
    let mut rgba = vec![0; reader.output_buffer_size().unwrap()];
    let info = reader.next_frame(&mut rgba).unwrap();
    assert_eq!((info.width, info.height), (128, 96));
    let pixel = |x: usize, y: usize| &rgba[(y * 128 + x) * 4..(y * 128 + x) * 4 + 4];
    assert_eq!(pixel(10, 10), [255, 0, 0, 255]);
    assert_eq!(pixel(100, 10), [255, 255, 0, 255]);
    assert_eq!(pixel(10, 80), [0, 255, 0, 255]);
    assert_eq!(pixel(100, 80), [0, 0, 255, 255]);
}

#[test]
fn bad_inputs_and_existing_outputs_are_left_alone() {
    let dir = Fixture::new("refuse");
    let input = dir.0.join("test.scr");
    let output = dir.0.join("out.png");
    let run = |size| {
        !Command::new(env!("CARGO_BIN_EXE_play198x-scr-thumbnailer"))
            .arg(size)
            .arg(&input)
            .arg(&output)
            .output()
            .unwrap()
            .status
            .success()
    };
    fs::write(&input, [0; 6911]).unwrap();
    assert!(run("128"));
    assert!(!output.exists());
    let mut bytes = [0; 6912];
    bytes[..2].copy_from_slice(b"MZ");
    fs::write(&input, bytes).unwrap();
    assert!(run("128"));
    assert!(!output.exists());
    fs::write(&input, [0; 6912]).unwrap();
    assert!(run("0"));
    assert!(!output.exists());
    fs::write(&output, b"keep").unwrap();
    assert!(run("128"));
    assert_eq!(fs::read(&output).unwrap(), b"keep");
}
