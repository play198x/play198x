//! Plays and pauses one song.

use std::cell::{Cell, RefCell};
use std::rc::{Rc, Weak};
use std::sync::Arc;
use std::time::{Duration, Instant};

use play198x_app::notes;
use play198x_app::song::{self, About, Song, Source};
use play198x_app::tune::{Moment, Status, Transport, solo};
use play198x_core::probe::Format;

use crate::sound::{SAMPLE_RATE, Sound, time as lasting};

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
    sound: RefCell<Option<Sound>>,
    playing: Cell<bool>,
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
            playing: Cell::default(),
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
        self.playing.get()
    }

    /// Why the sound stopped, if it wasn't asked to.
    #[must_use]
    pub fn problem(&self) -> Option<String> {
        self.problem.borrow().clone()
    }

    pub fn play(self: &Rc<Self>) {
        let other = CURRENT.replace(Rc::downgrade(self)).upgrade();
        if let Some(other) = other.filter(|other| !Rc::ptr_eq(other, self)) {
            other.pause();
        }
        self.problem.replace(None);
        if self.sound.borrow().is_none() {
            let source = match self.source.take() {
                Some(source) => source,
                None => match self.again() {
                    Ok(source) => source,
                    Err(message) => {
                        self.problem.replace(Some(message));
                        return;
                    }
                },
            };
            let transport = self.transport.borrow().clone();
            self.sound.replace(Some(Sound::open(source, transport)));
        }
        self.transport.borrow().set_playing(true);
        if let Some(sound) = &*self.sound.borrow() {
            sound.play();
        }
        self.playing.set(true);
    }

    pub fn pause(&self) {
        if let Some(sound) = &*self.sound.borrow() {
            sound.pause();
        }
        self.playing.set(false);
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
        self.transport.replace(Arc::new(transport));
        self.seek(time);
        Ok(song.source)
    }

    /// Notice anything that went wrong. Call this a few times a second while
    /// it plays.
    pub fn check(&self) {
        let problem = self.sound.borrow().as_ref().and_then(Sound::problem);
        if problem.is_some() {
            self.sound.replace(None);
            self.playing.set(false);
            self.problem.replace(problem);
        } else if self.is_playing() && self.transport.borrow().status() == Status::Failed as u8 {
            self.pause();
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
        let sound = self.sound.borrow();
        sound.as_ref().map_or(0, |it| it.delay(Instant::now()))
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
        if !self.playing.get() && self.sound.borrow().is_some() {
            // Windows still holds a moment of the old place, and would play it
            // first. Leave it behind: Play opens the song again, from here.
            self.sound.replace(None);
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
        self.mute(solo(self.muted.get(), channel, self.about.channels));
    }

    /// The text of a module's pattern, one cell for each channel, and whether
    /// each is empty.
    #[must_use]
    pub fn row(&self, pattern: usize, row: usize) -> Vec<(String, bool)> {
        notes::row(&self.transport.borrow(), pattern, row)
    }
}
