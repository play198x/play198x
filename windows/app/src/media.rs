//! Windows' own media controls, and the keyboard's media keys.
//!
//! They appear when a tune first plays, follow whichever played last, and go
//! away with it.

use std::cell::RefCell;
use std::rc::{Rc, Weak};

use play198x_windows::player::Player;
use windows::Foundation::TypedEventHandler;
use windows::Media::Playback::MediaPlayer;
use windows::Media::{
    MediaPlaybackStatus, MediaPlaybackType, SystemMediaTransportControls,
    SystemMediaTransportControlsButton as Key, SystemMediaTransportControlsButtonPressedEventArgs,
};
use windows_core::HSTRING;
use windows_reactor::ComponentCompletion;

use crate::tune::Message;

struct Controls {
    /// It plays nothing. An app without one has no other way to the controls
    /// that is safe.
    _host: MediaPlayer,
    controls: SystemMediaTransportControls,
    page: usize,
    player: Weak<Player>,
    title: String,
    pressed: i64,
}

thread_local! {
    static CONTROLS: RefCell<Option<Controls>> = const { RefCell::new(None) };
}

/// Give the controls to the tune on `page`, which is about to play. Without
/// them, the app works as before.
pub fn follow(page: usize, to: &ComponentCompletion<Message>, title: &str, player: &Rc<Player>) {
    let is_ours = CONTROLS.with_borrow(|it| it.as_ref().is_some_and(|it| it.page == page));
    if is_ours {
        CONTROLS.with_borrow_mut(|it| {
            if let Some(it) = it {
                it.player = Rc::downgrade(player);
            }
        });
    } else {
        CONTROLS.set(appear(page, to, title, player).ok());
    }
    update(true);
}

/// Take them away again if they are `page`'s.
pub fn leave(page: usize) {
    let ours = CONTROLS.with_borrow_mut(|it| it.take_if(|it| it.page == page));
    if let Some(it) = ours {
        let _ = it.controls.RemoveButtonPressed(it.pressed);
        let _ = it.controls.SetIsEnabled(false);
    }
}

fn appear(
    page: usize,
    to: &ComponentCompletion<Message>,
    title: &str,
    player: &Rc<Player>,
) -> windows_core::Result<Controls> {
    let last = CONTROLS.with_borrow(|it| it.as_ref().map(|it| it.page));
    if let Some(last) = last {
        leave(last);
    }
    let host = MediaPlayer::new()?;
    // Or it would answer the keys itself.
    host.CommandManager()?.SetIsEnabled(false)?;
    let controls = host.SystemMediaTransportControls()?;
    controls.SetIsEnabled(true)?;
    controls.SetIsPlayEnabled(true)?;
    controls.SetIsPauseEnabled(true)?;
    let to = to.clone();
    let pressed = controls.ButtonPressed(&TypedEventHandler::new(
        move |_, event: windows_core::Ref<SystemMediaTransportControlsButtonPressedEventArgs>| {
            let message = match event.ok()?.Button()? {
                Key::Play => Message::Play(true),
                Key::Pause | Key::Stop => Message::Play(false),
                Key::Next => Message::Step(1),
                Key::Previous => Message::Step(-1),
                _ => return Ok(()),
            };
            let _ = to.clone().complete(message);
            Ok(())
        },
    ))?;
    Ok(Controls {
        _host: host,
        controls,
        page,
        player: Rc::downgrade(player),
        title: title.to_owned(),
        pressed,
    })
}

/// Tell Windows whether the tune is playing and, if `everything`, what it is.
pub fn update(everything: bool) {
    CONTROLS.with_borrow(|it| {
        if let Some(it) = it {
            let _ = tell(it, everything);
        }
    });
}

fn tell(it: &Controls, everything: bool) -> windows_core::Result<()> {
    let Some(player) = it.player.upgrade() else {
        return Ok(());
    };
    let status = if player.is_playing() {
        MediaPlaybackStatus::Playing
    } else {
        MediaPlaybackStatus::Paused
    };
    if it.controls.PlaybackStatus()? != status {
        it.controls.SetPlaybackStatus(status)?;
    }
    if everything {
        let songs = player.about.songs.len();
        it.controls.SetIsPreviousEnabled(player.index > 0)?;
        it.controls.SetIsNextEnabled(player.index + 1 < songs)?;
        let shown = it.controls.DisplayUpdater()?;
        shown.SetType(MediaPlaybackType::Music)?;
        let music = shown.MusicProperties()?;
        music.SetTitle(&HSTRING::from(&it.title))?;
        music.SetArtist(&HSTRING::from(&player.about.author))?;
        shown.Update()?;
    }
    Ok(())
}
