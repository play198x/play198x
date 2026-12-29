//! Whether there is a newer version. Nothing here downloads or installs one.

use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;

use gtk::gio::prelude::*;
use gtk::{gio, glib};

const HOST: &str = "play198x.github.io";
/// Where the website keeps the newest version, as `{ "version": "0.1.0" }`.
const FILE: &str = "/linux.json";
const WEEK: i64 = 7 * 24 * 60 * 60;
const GROUP: &str = "updates";

/// The website didn't answer, or its answer makes no sense.
#[derive(Debug, PartialEq, Eq)]
pub struct NoAnswer;

/// `1.10` as `[1, 10, 0]`, or `None` for anything that isn't a plain version.
#[must_use]
pub fn numbers(version: &str) -> Option<[u32; 3]> {
    let mut numbers = [0; 3];
    let mut slots = numbers.iter_mut();
    for part in version.split('.') {
        let is_number = part.bytes().all(|it| it.is_ascii_digit());
        *slots.next()? = part.parse().ok().filter(|_| is_number)?;
    }
    Some(numbers)
}

/// The version in the website's file, if it is newer than `mine`. An error is
/// a file that makes no sense.
fn newer(file: &str, mine: &str) -> Result<Option<String>, NoAnswer> {
    // GLib's own text format reads this much of JSON.
    let kind = glib::VariantTy::new("a{ss}").map_err(|_| NoAnswer)?;
    let file = glib::Variant::parse(Some(kind), file.trim()).map_err(|_| NoAnswer)?;
    let mut file: HashMap<String, String> = file.get().ok_or(NoAnswer)?;
    let newest = file.remove("version").ok_or(NoAnswer)?;
    let is_newer = numbers(&newest).ok_or(NoAnswer)? > numbers(mine).ok_or(NoAnswer)?;
    Ok(is_newer.then_some(newest))
}

/// Ask the website for the newest version. The request says nothing about this
/// computer, its reader or the version they have.
pub async fn look() -> Result<Option<String>, NoAnswer> {
    let file = fetch().await.map_err(|_| NoAnswer)?;
    newer(&file, env!("CARGO_PKG_VERSION"))
}

async fn fetch() -> Result<String, glib::Error> {
    let client = gio::SocketClient::new();
    client.set_tls(true);
    client.set_timeout(20);
    let connection = client.connect_to_host_future(HOST, 443).await?;
    let request = format!("GET {FILE} HTTP/1.0\r\nHost: {HOST}\r\n\r\n");
    let written = connection
        .output_stream()
        .write_all_future(request.into_bytes(), glib::Priority::DEFAULT)
        .await;
    written.map_err(|(_, error)| error)?;
    // Far more than the answer needs, and it ends when the server hangs up.
    let read = connection
        .input_stream()
        .read_all_future(vec![0; 16 * 1024], glib::Priority::DEFAULT)
        .await;
    let (bytes, length, _) = read.map_err(|(_, error)| error)?;
    let answer = String::from_utf8_lossy(&bytes[..length]);
    match answer.split_once("\r\n\r\n") {
        Some((head, body)) if head.split(' ').nth(1) == Some("200") => Ok(body.to_owned()),
        _ => Err(glib::Error::new(gio::IOErrorEnum::Failed, "no answer")),
    }
}

/// What to do when the app opens.
#[derive(Debug, PartialEq, Eq)]
pub enum Launch {
    Nothing,
    /// Ask whether to look without being asked.
    Ask,
    Look,
}

/// What the app remembers between launches.
pub struct Memory {
    path: PathBuf,
    file: glib::KeyFile,
}

impl Memory {
    #[must_use]
    pub fn open() -> Self {
        Self::at(
            glib::user_config_dir()
                .join("play198x")
                .join("settings.ini"),
        )
    }

    fn at(path: PathBuf) -> Self {
        let file = glib::KeyFile::new();
        // There isn't one until the app has something to remember.
        let _ = file.load_from_file(&path, glib::KeyFileFlags::NONE);
        Self { path, file }
    }

    /// Whether to look by itself. Off until the reader agrees.
    #[must_use]
    pub fn is_automatic(&self) -> bool {
        self.file.boolean(GROUP, "automatic").unwrap_or(false)
    }

    pub fn set_automatic(&self, automatic: bool) {
        self.file.set_boolean(GROUP, "automatic", automatic);
        self.save();
    }

    /// It asks permission once, and not the first time, when the reader has
    /// only just met the app.
    pub fn launched(&self, now: i64) -> Launch {
        let launches = self.file.integer(GROUP, "launches").unwrap_or(0);
        let launches = launches.saturating_add(1);
        self.file.set_integer(GROUP, "launches", launches);
        let has_answered = self.file.has_key(GROUP, "automatic").unwrap_or(false);
        let has_asked = self.file.boolean(GROUP, "asked").unwrap_or(false);
        let launch = if !has_answered && !has_asked && launches >= 2 {
            self.file.set_boolean(GROUP, "asked", true);
            Launch::Ask
        } else {
            let last = self.file.int64(GROUP, "last").unwrap_or(0);
            // A clock that has gone backwards mustn't stop the checks.
            let is_due = now.abs_diff(last) >= WEEK.unsigned_abs();
            if self.is_automatic() && is_due {
                Launch::Look
            } else {
                Launch::Nothing
            }
        };
        self.save();
        launch
    }

    /// After looking by itself. Returns whether to mention `version`, which it
    /// does once.
    pub fn found(&self, version: Option<&str>, now: i64) -> bool {
        self.file.set_int64(GROUP, "last", now);
        let mentioned = self.file.string(GROUP, "mentioned").ok();
        let is_news = version.is_some_and(|it| mentioned.as_deref() != Some(it));
        if let Some(version) = version.filter(|_| is_news) {
            self.file.set_string(GROUP, "mentioned", version);
        }
        self.save();
        is_news
    }

    /// If this fails, it only asks again next time.
    fn save(&self) {
        if let Some(folder) = self.path.parent() {
            let _ = std::fs::create_dir_all(folder);
        }
        let _ = self.file.save_to_file(&self.path);
    }
}

/// Seconds since 1970.
#[must_use]
pub fn now() -> i64 {
    let since = std::time::UNIX_EPOCH.elapsed().unwrap_or(Duration::ZERO);
    i64::try_from(since.as_secs()).unwrap_or(0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_only_plain_versions() {
        assert_eq!(numbers("1.10"), Some([1, 10, 0]));
        assert!(numbers("0.10.0") > numbers("0.9.9"));
        for odd in ["", "1.", "1.2.3.4", "1.x", "+1", "-1", "v1", "99999999999"] {
            assert_eq!(numbers(odd), None, "{odd}");
        }
    }

    #[test]
    fn reads_the_websites_file() {
        let file = "{ \"version\": \"0.2.0\" }\n";
        assert_eq!(newer(file, "0.1.9"), Ok(Some("0.2.0".to_owned())));
        assert_eq!(newer(file, "0.2.0"), Ok(None));
        assert_eq!(newer(file, "0.3.0"), Ok(None));
        for odd in [
            "",
            "<html>",
            "{}",
            "{ \"version\": 2 }",
            "{ \"version\": \"new\" }",
        ] {
            assert_eq!(newer(odd, "0.1.0"), Err(NoAnswer), "{odd}");
        }
    }

    #[test]
    fn asks_once_then_looks_weekly() {
        let folder = std::env::temp_dir().join(format!("play198x-updates-{}", std::process::id()));
        let path = folder.join("settings.ini");
        let _ = std::fs::remove_dir_all(&folder);
        let launch = |now| Memory::at(path.clone()).launched(now);
        let start = 100 * WEEK;
        assert_eq!(launch(start), Launch::Nothing);
        assert_eq!(launch(start), Launch::Ask);
        assert_eq!(launch(start), Launch::Nothing);

        Memory::at(path.clone()).set_automatic(true);
        assert_eq!(launch(start), Launch::Look);
        let found = |version| Memory::at(path.clone()).found(version, start);
        assert!(found(Some("0.2.0")));
        assert!(!found(Some("0.2.0")));
        assert!(!found(None));
        assert_eq!(launch(start + WEEK - 1), Launch::Nothing);
        assert_eq!(launch(start + WEEK), Launch::Look);
        assert_eq!(launch(start - WEEK), Launch::Look);

        Memory::at(path.clone()).set_automatic(false);
        assert_eq!(launch(start + 2 * WEEK), Launch::Nothing);
        let _ = std::fs::remove_dir_all(folder);
    }
}
