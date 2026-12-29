//! Writes the module that clicks about once a second, for `try.sh` to open.
//!
//! cargo run --example click -- click.mod

fn main() -> std::io::Result<()> {
    let path = std::env::args_os().nth(1).unwrap_or("click.mod".into());
    std::fs::write(path, play198x_linux::click::module())
}
