//! The desktop's own media controls and the keyboard's media keys, through
//! MPRIS (<https://specifications.freedesktop.org/mpris-spec/latest/>).
//!
//! The controls appear when a tune first plays, follow whichever played last,
//! and go away with it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::{Rc, Weak};
use std::time::Duration;

use gtk::glib::variant::{ObjectPath, ToVariant, Variant};
use gtk::prelude::*;
use gtk::{gio, glib};
use play198x_linux::player::Player;

const APP: &str = "io.github.play198x.Play198x";
const PATH: &str = "/org/mpris/MediaPlayer2";
const ROOT: &str = "org.mpris.MediaPlayer2";
const PLAYER: &str = "org.mpris.MediaPlayer2.Player";
const INTERFACES: &str = r#"<node>
  <interface name="org.mpris.MediaPlayer2">
    <method name="Raise"/>
    <method name="Quit"/>
    <property name="CanQuit" type="b" access="read"/>
    <property name="CanRaise" type="b" access="read"/>
    <property name="HasTrackList" type="b" access="read"/>
    <property name="Identity" type="s" access="read"/>
    <property name="DesktopEntry" type="s" access="read"/>
    <property name="SupportedUriSchemes" type="as" access="read"/>
    <property name="SupportedMimeTypes" type="as" access="read"/>
  </interface>
  <interface name="org.mpris.MediaPlayer2.Player">
    <method name="Next"/>
    <method name="Previous"/>
    <method name="Pause"/>
    <method name="PlayPause"/>
    <method name="Stop"/>
    <method name="Play"/>
    <method name="Seek"><arg name="Offset" type="x" direction="in"/></method>
    <method name="SetPosition">
      <arg name="TrackId" type="o" direction="in"/>
      <arg name="Position" type="x" direction="in"/>
    </method>
    <method name="OpenUri"><arg name="Uri" type="s" direction="in"/></method>
    <signal name="Seeked"><arg name="Position" type="x"/></signal>
    <property name="PlaybackStatus" type="s" access="read"/>
    <property name="Rate" type="d" access="read"/>
    <property name="MinimumRate" type="d" access="read"/>
    <property name="MaximumRate" type="d" access="read"/>
    <property name="Metadata" type="a{sv}" access="read"/>
    <property name="Volume" type="d" access="read"/>
    <property name="Position" type="x" access="read"/>
    <property name="CanGoNext" type="b" access="read"/>
    <property name="CanGoPrevious" type="b" access="read"/>
    <property name="CanPlay" type="b" access="read"/>
    <property name="CanPause" type="b" access="read"/>
    <property name="CanSeek" type="b" access="read"/>
    <property name="CanControl" type="b" access="read"/>
  </interface>
</node>"#;

/// What the controls can do to a tune's page.
pub trait Tune {
    fn player(&self) -> Rc<Player>;
    fn title(&self) -> String;
    fn play(self: Rc<Self>, play: bool);
    /// Back to the start of the song, paused.
    fn stop(self: Rc<Self>);
    /// Another song from the file, by how many places away it is.
    fn step(self: Rc<Self>, songs: isize);
    fn go_to(&self, time: Duration);
    fn raise(&self);
}

struct Controls {
    connection: gio::DBusConnection,
    tune: Weak<dyn Tune>,
    objects: Vec<gio::RegistrationId>,
    name: Option<gio::OwnerId>,
    /// What the desktop was last told.
    told: HashMap<&'static str, Variant>,
}

thread_local! {
    static CONTROLS: RefCell<Option<Controls>> = const { RefCell::new(None) };
}

/// Give the controls to `tune`, which is about to play.
pub fn follow(tune: Weak<dyn Tune>) {
    let is_ready =
        CONTROLS.with_borrow_mut(|it| it.as_mut().map(|it| it.tune = tune.clone()).is_some());
    if !is_ready && let Some(controls) = appear(tune) {
        CONTROLS.set(Some(controls));
    }
    update();
}

/// Take them away again if they are `tune`'s.
pub fn leave(tune: &Weak<dyn Tune>) {
    let is_ours =
        CONTROLS.with_borrow(|it| it.as_ref().is_some_and(|it| Weak::ptr_eq(&it.tune, tune)));
    if is_ours && let Some(controls) = CONTROLS.take() {
        for object in controls.objects {
            let _ = controls.connection.unregister_object(object);
        }
        if let Some(name) = controls.name {
            gio::bus_unown_name(name);
        }
    }
}

/// Without a session bus there are no controls, and the app works as before.
fn appear(tune: Weak<dyn Tune>) -> Option<Controls> {
    let connection = gio::Application::default()?.dbus_connection()?;
    let node = gio::DBusNodeInfo::for_xml(INTERFACES).ok()?;
    let objects = [ROOT, PLAYER]
        .iter()
        .filter_map(|name| {
            connection
                .register_object(PATH, &node.lookup_interface(name)?)
                .method_call(|_, _, _, _, method, arguments, invocation| {
                    call(method, &arguments);
                    invocation.return_value(None);
                })
                .property(|_, _, _, _, name| property(name))
                .build()
                .ok()
        })
        .collect();
    let name = gio::bus_own_name_on_connection(
        &connection,
        &format!("{ROOT}.{APP}"),
        gio::BusNameOwnerFlags::NONE,
        |_, _| (),
        |_, _| (),
    );
    Some(Controls {
        connection,
        tune,
        objects,
        name: Some(name),
        told: HashMap::new(),
    })
}

fn tune() -> Option<Rc<dyn Tune>> {
    CONTROLS.with_borrow(|it| it.as_ref()?.tune.upgrade())
}

fn call(method: &str, arguments: &Variant) {
    if method == "Quit" {
        if let Some(app) = gio::Application::default() {
            app.quit();
        }
        return;
    }
    let Some(tune) = tune() else {
        return;
    };
    let player = tune.player();
    let micros = |index| arguments.try_child_value(index)?.get::<i64>();
    match method {
        "Raise" => tune.raise(),
        "Next" => tune.step(1),
        "Previous" => tune.step(-1),
        "Play" => tune.play(true),
        "Pause" => tune.play(false),
        "PlayPause" => tune.play(!player.is_playing()),
        "Stop" => tune.stop(),
        "Seek" => {
            if let Some(offset) = micros(0) {
                seek(&*tune, position(&player).saturating_add(offset));
            }
        }
        "SetPosition" => {
            let is_current = arguments
                .try_child_value(0)
                .is_some_and(|it| it.str() == Some(track(&player).as_str()));
            if let Some(time) = micros(1).filter(|_| is_current) {
                seek(&*tune, time);
            }
        }
        _ => (),
    }
}

fn seek(tune: &dyn Tune, micros: i64) {
    let player = tune.player();
    let time = Duration::from_micros(micros.try_into().unwrap_or(0));
    let is_inside = player.about.duration.is_none_or(|it| time <= it);
    if player.can_seek() && is_inside {
        tune.go_to(time);
        moved(time);
    }
}

/// Tell the desktop that the tune is suddenly somewhere else.
pub fn moved(time: Duration) {
    CONTROLS.with_borrow(|it| {
        if let Some(it) = it {
            let time = (micros(time),).to_variant();
            let _ = it
                .connection
                .emit_signal(None, PATH, PLAYER, "Seeked", Some(&time));
        }
    });
}

/// Tell the desktop what has changed. Call this often: it says nothing when
/// nothing has.
pub fn update() {
    let now: Vec<_> = [
        "PlaybackStatus",
        "Metadata",
        "CanGoNext",
        "CanGoPrevious",
        "CanSeek",
    ]
    .into_iter()
    .map(|name| (name, property(name)))
    .collect();
    CONTROLS.with_borrow_mut(|it| {
        let Some(it) = it else {
            return;
        };
        let changed = glib::VariantDict::new(None);
        for (name, value) in now {
            if it.told.get(name) != Some(&value) {
                changed.insert_value(name, &value);
                it.told.insert(name, value);
            }
        }
        let changed = changed.end();
        if changed.n_children() > 0 {
            let body = Variant::tuple_from_iter([
                PLAYER.to_variant(),
                changed,
                Vec::<String>::new().to_variant(),
            ]);
            let properties = "org.freedesktop.DBus.Properties";
            let _ =
                it.connection
                    .emit_signal(None, PATH, properties, "PropertiesChanged", Some(&body));
        }
    });
}

fn property(name: &str) -> Variant {
    let tune = tune();
    let player = tune.as_ref().map(|it| it.player());
    let player = player.as_ref();
    match name {
        "Identity" => "Play198x".to_variant(),
        "DesktopEntry" => APP.to_variant(),
        "SupportedUriSchemes" | "SupportedMimeTypes" => Vec::<String>::new().to_variant(),
        "PlaybackStatus" => match player {
            Some(player) if player.is_playing() => "Playing",
            Some(player) if !player.time().is_zero() => "Paused",
            _ => "Stopped",
        }
        .to_variant(),
        "Rate" | "MinimumRate" | "MaximumRate" | "Volume" => 1.0_f64.to_variant(),
        "Position" => player.map_or(0, |it| position(it)).to_variant(),
        "Metadata" => {
            let about = glib::VariantDict::new(None);
            if let (Some(tune), Some(player)) = (&tune, player) {
                if let Ok(track) = ObjectPath::try_from(track(player)) {
                    about.insert("mpris:trackid", track);
                }
                about.insert("xesam:title", tune.title());
                if !player.about.author.is_empty() {
                    about.insert("xesam:artist", vec![player.about.author.clone()]);
                }
                if let Some(duration) = player.about.duration {
                    about.insert("mpris:length", micros(duration));
                }
            }
            about.end()
        }
        "CanGoNext" => player
            .is_some_and(|it| it.index + 1 < it.about.songs.len())
            .to_variant(),
        "CanGoPrevious" => player.is_some_and(|it| it.index > 0).to_variant(),
        "CanSeek" => player.is_some_and(|it| it.can_seek()).to_variant(),
        // CanQuit, CanRaise, CanPlay, CanPause and CanControl.
        name => (name != "HasTrackList").to_variant(),
    }
}

fn track(player: &Player) -> String {
    format!("/io/github/play198x/Play198x/song/{}", player.index)
}

fn position(player: &Player) -> i64 {
    micros(player.time())
}

fn micros(time: Duration) -> i64 {
    i64::try_from(time.as_micros()).unwrap_or(i64::MAX)
}
