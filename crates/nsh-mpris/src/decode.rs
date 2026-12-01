//! From D-Bus values to a [`Player`]: lenient, as players are loose.
//!
//! A value of the wrong shape is skipped (the property keeps its last
//! value), never fatal: one player's odd `xesam:artist` must not end the
//! bar.

use std::collections::HashMap;
use std::time::Duration;

use zbus::zvariant::{ObjectPath, OwnedValue, Value};

use crate::model::{LoopStatus, Metadata, Playback, Player};

/// Whether `name` is a player's bus name.
pub(crate) fn is_player(name: &str) -> bool {
    name.strip_prefix(crate::model::PREFIX)
        .is_some_and(|rest| !rest.is_empty())
}

pub(crate) fn playback(value: &Value<'_>) -> Option<Playback> {
    match value {
        Value::Str(s) => match s.as_str() {
            "Playing" => Some(Playback::Playing),
            "Paused" => Some(Playback::Paused),
            "Stopped" => Some(Playback::Stopped),
            _ => None,
        },
        _ => None,
    }
}

pub(crate) fn loop_status(value: &Value<'_>) -> Option<LoopStatus> {
    match value {
        Value::Str(s) => match s.as_str() {
            "None" => Some(LoopStatus::None),
            "Track" => Some(LoopStatus::Track),
            "Playlist" => Some(LoopStatus::Playlist),
            _ => None,
        },
        _ => None,
    }
}

/// A boolean.
pub(crate) fn boolean(value: &Value<'_>) -> Option<bool> {
    match value {
        Value::Bool(b) => Some(*b),
        _ => None,
    }
}

/// A number, from any of the integer and floating types.
pub(crate) fn number(value: &Value<'_>) -> Option<f64> {
    match value {
        Value::U8(v) => Some(f64::from(*v)),
        Value::U16(v) => Some(f64::from(*v)),
        Value::U32(v) => Some(f64::from(*v)),
        Value::U64(v) => Some(*v as f64),
        Value::I16(v) => Some(f64::from(*v)),
        Value::I32(v) => Some(f64::from(*v)),
        Value::I64(v) => Some(*v as f64),
        Value::F64(v) => Some(*v),
        _ => None,
    }
}

/// A string from a string or an object path.
pub(crate) fn string(value: &Value<'_>) -> Option<String> {
    match value {
        Value::Str(s) => Some(s.as_str().to_owned()),
        Value::ObjectPath(p) => Some(p.as_str().to_owned()),
        _ => None,
    }
}

/// Strings from an array of strings, or the one string some players send.
pub(crate) fn strings(value: &Value<'_>) -> Vec<String> {
    match value {
        Value::Array(items) => items.iter().filter_map(string).collect(),
        Value::Str(s) => vec![s.as_str().to_owned()],
        _ => Vec::new(),
    }
}

/// A duration from microseconds (`mpris:length`, `Position`).
pub(crate) fn micros(value: &Value<'_>) -> Option<Duration> {
    number(value)
        .filter(|v| *v >= 0.0)
        .map(|v| Duration::from_micros(v as u64))
}

/// The track's metadata from its `a{sv}`.
pub(crate) fn metadata(value: &Value<'_>) -> Metadata {
    let mut m = Metadata::default();
    let Value::Dict(dict) = value else {
        return m;
    };
    for (key, value) in dict.iter() {
        let (Value::Str(key), value) = (key, value) else {
            continue;
        };
        // The values of a `a{sv}` come as variants: open them.
        let value = match value {
            Value::Value(inner) => inner,
            other => other,
        };
        match key.as_str() {
            "mpris:trackid" => m.track_id = string(value),
            "mpris:length" => m.length = micros(value),
            "mpris:artUrl" => m.art_url = string(value),
            "mpris:url" | "xesam:url" => m.url = string(value),
            "xesam:album" => m.album = string(value),
            "xesam:albumArtist" => m.album_artists = strings(value),
            "xesam:artist" => m.artists = strings(value),
            "xesam:title" => m.title = string(value),
            _ => {}
        }
    }
    m
}

/// The default of a property, as a `PropertiesChanged` invalidation
/// means "ask again" and a player that leaves no answer keeps the last
/// one: a bar shows the player stopped and unable rather than blank.
pub(crate) fn invalidate(player: &mut Player, property: &str) {
    match property {
        "PlaybackStatus" => player.playback = Playback::Stopped,
        "LoopStatus" => player.loop_status = LoopStatus::None,
        "Shuffle" => player.shuffle = false,
        "Rate" => player.rate = 1.0,
        "Volume" => player.volume = None,
        "Metadata" => player.metadata = Metadata::default(),
        "Position" => player.position = Duration::ZERO,
        "CanControl" => player.can.control = false,
        "CanGoNext" => player.can.go_next = false,
        "CanGoPrevious" => player.can.go_previous = false,
        "CanPlay" => player.can.play = false,
        "CanPause" => player.can.pause = false,
        "CanSeek" => player.can.seek = false,
        "Identity" => player.identity = None,
        "DesktopEntry" => player.desktop_entry = None,
        _ => {}
    }
}

/// Sets one property of `player` from its D-Bus value, if the value is
/// one the spec allows.
pub(crate) fn set(player: &mut Player, property: &str, value: &OwnedValue) -> bool {
    let taken = match property {
        "PlaybackStatus" => playback(value).map(|v| player.playback = v),
        "LoopStatus" => loop_status(value).map(|v| player.loop_status = v),
        "Shuffle" => boolean(value).map(|v| player.shuffle = v),
        "Rate" => number(value).filter(|v| *v > 0.0).map(|v| player.rate = v),
        "Volume" => number(value).map(|v| player.volume = Some(v)),
        "Metadata" => {
            player.metadata = metadata(value);
            Some(())
        }
        "Position" => micros(value).map(|v| {
            player.position = v;
            player.at = std::time::Instant::now();
        }),
        "CanControl" => boolean(value).map(|v| player.can.control = v),
        "CanGoNext" => boolean(value).map(|v| player.can.go_next = v),
        "CanGoPrevious" => boolean(value).map(|v| player.can.go_previous = v),
        "CanPlay" => boolean(value).map(|v| player.can.play = v),
        "CanPause" => boolean(value).map(|v| player.can.pause = v),
        "CanSeek" => boolean(value).map(|v| player.can.seek = v),
        "Identity" => string(value).map(|v| player.identity = Some(v)),
        "DesktopEntry" => string(value).map(|v| player.desktop_entry = Some(v)),
        _ => None,
    };
    if property == "PlaybackStatus" && player.playback == Playback::Playing {
        player
            .playing_since
            .get_or_insert_with(std::time::Instant::now);
    }
    if property == "PlaybackStatus" && player.playback != Playback::Playing {
        player.playing_since = None;
    }
    taken.is_some()
}

/// Whether `interface` is one of the two a player answers on.
pub(crate) fn known_interface(interface: &str) -> bool {
    interface == crate::model::PLAYER || interface == crate::model::ROOT
}

/// A player from the two `GetAll` answers, in the spec's order.
pub(crate) fn player(
    name: &str,
    root: &HashMap<String, OwnedValue>,
    player: &HashMap<String, OwnedValue>,
) -> Player {
    let mut p = Player::empty(name);
    for (k, v) in root.iter().chain(player) {
        set(&mut p, k, v);
    }
    if p.playback == Playback::Playing {
        p.playing_since = Some(std::time::Instant::now());
    }
    p
}

/// Whether a `Position` of `value` microseconds is one to show.
pub(crate) fn position(value: i64) -> Option<Duration> {
    (value >= 0).then(|| Duration::from_micros(value as u64))
}

/// A track id as the object path a `SetPosition` takes.
pub(crate) fn track_path(track_id: &str) -> Option<ObjectPath<'static>> {
    ObjectPath::try_from(track_id.to_owned()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dict(entries: &[(&str, Value<'static>)]) -> Value<'static> {
        use std::str::FromStr;

        let mut dict = zbus::zvariant::Dict::new(
            &zbus::zvariant::Signature::from_str("s").unwrap(),
            &zbus::zvariant::Signature::from_str("v").unwrap(),
        );
        for (key, value) in entries {
            dict.add((*key).to_owned(), value.clone()).unwrap();
        }
        Value::Dict(dict)
    }

    #[test]
    fn metadata_reads_the_spec_s_keys_and_opens_variants() {
        let dict = dict(&[
            (
                "mpris:trackid",
                Value::from(ObjectPath::try_from("/a/1").unwrap()),
            ),
            ("mpris:length", Value::from(90_000_000_i64)),
            ("xesam:title", Value::from("Song")),
            ("xesam:artist", Value::from(vec!["A", "B"])),
            ("xesam:albumArtist", Value::from("Solo")),
            ("mpris:artUrl", Value::from("file:///cover.png")),
        ]);
        let m = metadata(&dict);
        assert_eq!(m.track_id.as_deref(), Some("/a/1"));
        assert_eq!(m.length, Some(Duration::from_secs(90)));
        assert_eq!(m.title.as_deref(), Some("Song"));
        assert_eq!(m.artists, ["A", "B"]);
        assert_eq!(m.album_artists, ["Solo"]);
        assert_eq!(m.art_url.as_deref(), Some("file:///cover.png"));
        assert_eq!(m.url, None);
    }

    #[test]
    fn a_player_is_decoded_from_its_properties_and_a_bad_value_keeps_the_last() {
        let root = HashMap::from([
            (
                "Identity".to_owned(),
                Value::from("Player One").try_to_owned().unwrap(),
            ),
            (
                "DesktopEntry".to_owned(),
                Value::from("one").try_to_owned().unwrap(),
            ),
        ]);
        let playing = HashMap::from([
            (
                "PlaybackStatus".to_owned(),
                Value::from("Playing").try_to_owned().unwrap(),
            ),
            (
                "Volume".to_owned(),
                Value::from(0.5_f64).try_to_owned().unwrap(),
            ),
            (
                "CanControl".to_owned(),
                Value::from(true).try_to_owned().unwrap(),
            ),
            (
                "CanPause".to_owned(),
                Value::from(true).try_to_owned().unwrap(),
            ),
            (
                "Rate".to_owned(),
                Value::from(0_u32).try_to_owned().unwrap(),
            ),
            (
                "Metadata".to_owned(),
                dict(&[("xesam:title", Value::from("First"))])
                    .try_to_owned()
                    .unwrap(),
            ),
        ]);
        let mut p = player("org.mpris.MediaPlayer2.one", &root, &playing);
        assert_eq!(p.label(), "Player One");
        assert_eq!(p.desktop_entry.as_deref(), Some("one"));
        assert_eq!(p.playback, Playback::Playing);
        assert_eq!(p.volume, Some(0.5));
        assert_eq!(p.rate, 1.0, "a zero rate is not one the spec allows");
        assert!(p.takes("PlayPause") && !p.takes("Play"));
        assert!(p.playing_since.is_some());

        let paused = Value::from("Paused").try_to_owned().unwrap();
        assert!(set(&mut p, "PlaybackStatus", &paused));
        assert_eq!(p.playback, Playback::Paused);
        assert!(p.playing_since.is_none());

        let odd = Value::from(7_u8).try_to_owned().unwrap();
        assert!(!set(&mut p, "PlaybackStatus", &odd));
        assert_eq!(p.playback, Playback::Paused, "kept");

        invalidate(&mut p, "Metadata");
        assert_eq!(p.metadata.title, None);
        assert!(is_player("org.mpris.MediaPlayer2.a") && !is_player("org.mpris.MediaPlayer2"));
        assert!(!is_player("org.freedesktop.DBus"));
    }
}
