//! Plays and pauses one song.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use play198x_app::song::{self, About, Song, Source};
use play198x_app::tune::{Moment, Status, Transport};
use play198x_core::probe::Format;
use pulseaudio::ClientError;

use crate::sound::{Reading, SAMPLE_RATE, Sound, time as lasting};

thread_local! {
    /// Only one tune sounds at a time, whichever window it is in.
    static CURRENT: RefCell<Weak<Player>> = const { RefCell::new(Weak::new()) };
}

/// One song, which starts paused. For the interface's thread only.
pub struct Player {
    pub about: About,
    pub format: Format,
    /// Which of `about.songs` this is.
    pub index: usize,
    bytes: Arc<[u8]>,
    transport: RefCell<Arc<Transport>>,
    /// Waiting for the first press of Play, which hands it to the sound.
    source: Cell<Option<Source>>,
    sound: RefCell<Option<Rc<Sound>>>,
    reading: Cell<Option<Reading>>,
    /// What the listener last asked for. The server catches up in `settle`.
    wanted: Cell<bool>,
    sounding: Cell<bool>,
    settling: Cell<bool>,
    /// When the last of a finished song will have been heard.
    ending: Cell<Option<Instant>>,
    muted: Cell<u32>,
    problem: RefCell<Option<String>>,
}

impl Player {
    #[must_use]
    pub fn new(song: Song) -> Rc<Self> {
        Rc::new(Self {
            transport: RefCell::new(Arc::new(Transport::new(&song, SAMPLE_RATE))),
            source: Cell::new(Some(song.source)),
            about: song.about,
            format: song.format,
            index: song.index,
            bytes: song.bytes,
            sound: RefCell::default(),
            reading: Cell::default(),
            wanted: Cell::default(),
            sounding: Cell::default(),
            settling: Cell::default(),
            ending: Cell::default(),
            muted: Cell::default(),
            problem: RefCell::default(),
        })
    }

    /// Another song from this file, or this one again, paused at its start.
    pub fn song(&self, index: usize) -> Result<Rc<Self>, String> {
        let song = song::open(self.bytes.clone(), self.format, Some(index), SAMPLE_RATE)?;
        let player = Self::new(song);
        player.mute(self.muted.get());
        Ok(player)
    }

    #[must_use]
    pub fn is_module(&self) -> bool {
        self.format == Format::ProTracker
    }

    /// Other tunes are programs, and would have to run all the way there.
    #[must_use]
    pub fn can_seek(&self) -> bool {
        self.is_module() || self.format == Format::Ym
    }

    #[must_use]
    pub fn is_playing(&self) -> bool {
        self.wanted.get()
    }

    /// Why the sound stopped, if it wasn't asked to.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        self.problem.borrow().clone()
    }

    pub async fn play(self: &Rc<Self>) {
        let other = CURRENT.replace(Rc::downgrade(self)).upgrade();
        self.wanted.set(true);
        if let Some(other) = other.filter(|other| !Rc::ptr_eq(other, self)) {
            other.pause().await;
        }
        self.settle().await;
    }

    pub async fn pause(&self) {
        self.wanted.set(false);
        self.settle().await;
    }

    /// Bring the server into line with `wanted`, however often that changes
    /// while it is thinking.
    async fn settle(&self) {
        if self.settling.replace(true) {
            return;
        }
        while self.wanted.get() != self.sounding.get() {
            let result = if self.wanted.get() {
                self.start().await
            } else {
                self.stop().await
            };
            match result {
                Ok(()) => {
                    self.problem.replace(None);
                }
                Err(message) => self.fail(message),
            }
        }
        self.settling.set(false);
    }

    async fn start(&self) -> Result<(), String> {
        let sound = self.sound.borrow().clone();
        let sound = match sound {
            Some(sound) => sound,
            None => {
                let source = match self.source.take() {
                    Some(source) => source,
                    None => self.again()?,
                };
                let transport = self.transport.borrow().clone();
                let sound = Rc::new(Sound::open(source, transport).await.map_err(no_sound)?);
                self.sound.replace(Some(sound.clone()));
                sound
            }
        };
        self.transport.borrow().set_playing(true);
        sound.play().await.map_err(no_sound)?;
        self.reading
            .set(Some(sound.read().await.map_err(no_sound)?));
        self.sounding.set(true);
        Ok(())
    }

    async fn stop(&self) -> Result<(), String> {
        let sound = self.sound.borrow().clone();
        if let Some(sound) = sound {
            sound.pause().await.map_err(no_sound)?;
            self.reading
                .set(Some(sound.read().await.map_err(no_sound)?));
        }
        self.sounding.set(false);
        Ok(())
    }

    /// The last connection took the song with it. Open it again, at the same
    /// place if it can go there.
    fn again(&self) -> Result<Source, String> {
        let song = song::open(
            self.bytes.clone(),
            self.format,
            Some(self.index),
            SAMPLE_RATE,
        )?;
        let transport = Transport::new(&song, SAMPLE_RATE);
        transport.set_muted(self.muted.get());
        let time = self.time();
        self.reading.set(None);
        self.transport.replace(Arc::new(transport));
        self.seek(time);
        Ok(song.source)
    }

    fn fail(&self, message: String) {
        self.sound.replace(None);
        self.wanted.set(false);
        self.sounding.set(false);
        self.problem.replace(Some(message));
    }

    /// Ask the server where the speaker is. Call this a few times a second
    /// while it plays: the delay changes when the output does.
    pub async fn check(&self) {
        let sound = self.sound.borrow().clone();
        if let Some(sound) = sound.filter(|_| self.sounding.get()) {
            match sound.read().await {
                Ok(reading) => self.reading.set(Some(reading)),
                Err(error) => self.fail(no_sound(error)),
            }
        }
        if self.transport.borrow().status() == Status::Failed as u8 && self.is_playing() {
            self.pause().await;
            let message = "This song’s own program went wrong, so it can’t go on.";
            self.problem.replace(Some(message.to_owned()));
        }
    }

    /// The song reached its end, which a module never does. Ask often: it
    /// waits for the last of the song to get from here to the speaker.
    #[must_use]
    pub fn has_ended(&self) -> bool {
        if self.transport.borrow().status() != Status::Finished as u8 {
            self.ending.set(None);
            return false;
        }
        let now = Instant::now();
        let end = self
            .ending
            .get()
            .unwrap_or_else(|| now + lasting(self.delay()));
        self.ending.set(Some(end));
        now >= end
    }

    /// Frames between rendering a sound and hearing it.
    fn delay(&self) -> u64 {
        match (&*self.sound.borrow(), self.reading.get()) {
            (Some(sound), Some(reading)) => sound.delay(&reading, Instant::now()),
            _ => 0,
        }
    }

    /// What is being heard now.
    #[must_use]
    pub fn moment(&self) -> Moment {
        self.transport.borrow().moment(self.delay())
    }

    #[must_use]
    pub fn time(&self) -> Duration {
        self.transport.borrow().time(self.moment())
    }

    /// The last of one channel's wave to be heard, oldest first.
    pub fn wave(&self, channel: usize, out: &mut [i8]) {
        self.transport.borrow().wave(self.delay(), channel, out);
    }

    pub fn seek(&self, time: Duration) {
        if !self.wanted.get() && !self.settling.get() && self.sound.borrow().is_some() {
            // The server still holds a moment of the old place, and would play
            // it first. Leave it behind: Play opens the song again, from here.
            self.sound.replace(None);
            self.reading.set(None);
        }
        self.transport.borrow().seek(time);
    }

    /// One bit a channel, from the lowest.
    #[must_use]
    pub fn muted(&self) -> u32 {
        self.muted.get()
    }

    pub fn mute(&self, channels: u32) {
        self.muted.set(channels);
        self.transport.borrow().set_muted(channels);
    }

    pub fn toggle_mute(&self, channel: usize) {
        self.mute(self.muted.get() ^ 1 << channel);
    }

    /// Play one channel alone, or all of them if it already is alone.
    pub fn toggle_solo(&self, channel: usize) {
        let all = (1 << self.about.channels) - 1;
        let others = all & !(1 << channel);
        self.mute(if self.muted.get() == others {
            0
        } else {
            others
        });
    }

    /// The text of a module's pattern, one cell for each channel, and whether
    /// each is empty.
    #[must_use]
    pub fn row(&self, pattern: usize, row: usize) -> Vec<(String, bool)> {
        let transport = self.transport.borrow();
        let row = transport
            .seeker()
            .and_then(|it| it.module().patterns.get(pattern)?.get(row));
        row.into_iter()
            .flatten()
            .map(|cell| {
                let text = crate::notes::cell(cell.period, cell.sample, cell.effect, cell.param);
                (
                    text,
                    (cell.period, cell.sample, cell.effect, cell.param) == (0, 0, 0, 0),
                )
            })
            .collect()
    }
}

fn no_sound(error: ClientError) -> String {
    match error {
        ClientError::ServerUnavailable => {
            "This computer’s sound server couldn’t be found.".to_owned()
        }
        ClientError::Disconnected => {
            "The sound server went away. Press Play to try again.".to_owned()
        }
        error => format!("The sound couldn’t play. {error}."),
    }
}
