//! The players on the bus, kept from what the bus says: who came, who
//! changed, who left. Pure state, so it runs under tests without a bus.

use std::time::{Duration, Instant};

use zbus::zvariant::OwnedValue;

use crate::decode;
use crate::model::Playback;

/// The players on the bus, by name.
#[derive(Debug, Default, PartialEq)]
pub struct Tracker {
    players: Vec<crate::model::Player>,
}

impl Tracker {
    /// No players.
    pub fn new() -> Self {
        Self::default()
    }

    /// The players, by name.
    pub fn players(&self) -> &[crate::model::Player] {
        &self.players
    }

    /// The players, to change what the bus says of them.
    pub(crate) fn players_mut(&mut self) -> &mut [crate::model::Player] {
        &mut self.players
    }

    /// A player that came (or was there at the start), from the two
    /// `GetAll` answers. A player that is already known is replaced.
    pub fn appeared(
        &mut self,
        name: &str,
        root: &std::collections::HashMap<String, OwnedValue>,
        player: &std::collections::HashMap<String, OwnedValue>,
    ) -> bool {
        let fresh = decode::player(name, root, player);
        match self.players.iter_mut().find(|p| p.name == name) {
            Some(known) if *known == fresh => false,
            Some(known) => {
                *known = fresh;
                true
            }
            None => {
                self.players.push(fresh);
                self.players.sort_by(|a, b| a.name.cmp(&b.name));
                true
            }
        }
    }

    /// A player left. Whether it was known.
    pub fn vanished(&mut self, name: &str) -> bool {
        let before = self.players.len();
        self.players.retain(|p| p.name != name);
        before != self.players.len()
    }

    /// A player's `PropertiesChanged`: `changed` sets what it can, an
    /// `invalidated` property goes back to its default (the bus gives no
    /// value; the bar asks again when it shows the player). Whether
    /// anything moved.
    pub fn changed(
        &mut self,
        name: &str,
        interface: &str,
        changed: &[(String, OwnedValue)],
        invalidated: &[String],
    ) -> bool {
        if !decode::known_interface(interface) {
            return false;
        }
        let Some(player) = self.players.iter_mut().find(|p| p.name == name) else {
            return false;
        };
        let before = player.clone();
        for (property, value) in changed {
            decode::set(player, property, value);
        }
        for property in invalidated {
            decode::invalidate(player, property);
        }
        *player != before
    }

    /// A player's `Seeked`: its position is `position` from now.
    pub fn seeked(&mut self, name: &str, position: Duration) -> bool {
        let Some(player) = self.players.iter_mut().find(|p| p.name == name) else {
            return false;
        };
        player.position = position;
        player.at = Instant::now();
        true
    }

    /// The player a bar shows: the one playing last, else the first by
    /// name (as the QuickShell bar did, which took the first one).
    pub fn active(&self) -> Option<&crate::model::Player> {
        self.players
            .iter()
            .filter(|p| p.playback == Playback::Playing)
            .max_by_key(|p| p.playing_since)
            .or_else(|| self.players.first())
    }

    /// A player by name.
    pub fn get(&self, name: &str) -> Option<&crate::model::Player> {
        self.players.iter().find(|p| p.name == name)
    }
}

#[cfg(test)]
mod tests {
    use std::collections::HashMap;

    use zbus::zvariant::Value;

    use super::*;

    fn props(entries: &[(&str, Value<'_>)]) -> HashMap<String, OwnedValue> {
        entries
            .iter()
            .map(|(k, v)| (k.to_string(), v.clone().try_to_owned().unwrap()))
            .collect()
    }

    fn status(s: &str) -> Vec<(String, OwnedValue)> {
        vec![(
            "PlaybackStatus".to_owned(),
            Value::from(s).try_to_owned().unwrap(),
        )]
    }

    #[test]
    fn the_active_player_is_the_one_playing_last_else_the_first() {
        let mut t = Tracker::new();
        assert!(t.active().is_none());

        t.appeared(
            "org.mpris.MediaPlayer2.b",
            &HashMap::new(),
            &props(&[("PlaybackStatus", Value::from("Paused"))]),
        );
        t.appeared(
            "org.mpris.MediaPlayer2.a",
            &HashMap::new(),
            &props(&[("PlaybackStatus", Value::from("Playing"))]),
        );
        assert_eq!(t.players()[0].name, "org.mpris.MediaPlayer2.a", "by name");
        assert_eq!(t.active().unwrap().name, "org.mpris.MediaPlayer2.a");

        std::thread::sleep(Duration::from_millis(2));
        assert!(t.changed(
            "org.mpris.MediaPlayer2.b",
            crate::model::PLAYER,
            &status("Playing"),
            &[]
        ));
        assert_eq!(
            t.active().unwrap().name,
            "org.mpris.MediaPlayer2.b",
            "the one playing last"
        );
        assert!(t.changed(
            "org.mpris.MediaPlayer2.b",
            crate::model::PLAYER,
            &status("Stopped"),
            &[]
        ));
        assert_eq!(t.active().unwrap().name, "org.mpris.MediaPlayer2.a");

        assert!(t.vanished("org.mpris.MediaPlayer2.a"));
        assert_eq!(
            t.active().unwrap().name,
            "org.mpris.MediaPlayer2.b",
            "stopped, but the first"
        );
        assert!(!t.vanished("org.mpris.MediaPlayer2.a"));
        t.vanished("org.mpris.MediaPlayer2.b");
        assert!(t.active().is_none());
    }

    #[test]
    fn a_change_is_applied_and_an_odd_one_is_not_a_change() {
        let mut t = Tracker::new();
        t.appeared("org.mpris.MediaPlayer2.a", &HashMap::new(), &HashMap::new());
        assert!(
            !t.changed(
                "org.mpris.MediaPlayer2.a",
                "org.other",
                &status("Playing"),
                &[]
            ),
            "another interface"
        );
        assert!(
            !t.changed(
                "org.mpris.MediaPlayer2.zzz",
                crate::model::PLAYER,
                &status("Playing"),
                &[]
            ),
            "unknown player"
        );
        assert!(
            !t.changed(
                "org.mpris.MediaPlayer2.a",
                crate::model::PLAYER,
                &[("Rate".into(), Value::from("fast").try_to_owned().unwrap())],
                &[]
            ),
            "a bad value is not a change"
        );
        assert_eq!(
            t.get("org.mpris.MediaPlayer2.a").unwrap().playback,
            Playback::Stopped
        );

        assert!(t.changed(
            "org.mpris.MediaPlayer2.a",
            crate::model::PLAYER,
            &status("Playing"),
            &["Volume".to_owned()]
        ));
        let p = t.get("org.mpris.MediaPlayer2.a").unwrap();
        assert_eq!(p.playback, Playback::Playing);
        assert_eq!(p.volume, None);

        assert!(t.seeked("org.mpris.MediaPlayer2.a", Duration::from_secs(7)));
        assert_eq!(
            t.get("org.mpris.MediaPlayer2.a").unwrap().position,
            Duration::from_secs(7)
        );
        assert!(!t.seeked("org.mpris.MediaPlayer2.nobody", Duration::ZERO));
    }

    #[test]
    fn a_player_that_comes_again_is_replaced_not_doubled() {
        let mut t = Tracker::new();
        assert!(t.appeared("org.mpris.MediaPlayer2.a", &HashMap::new(), &HashMap::new()));
        t.appeared(
            "org.mpris.MediaPlayer2.a",
            &HashMap::new(),
            &props(&[("PlaybackStatus", Value::from("Playing"))]),
        );
        assert_eq!(t.players().len(), 1);
        assert_eq!(t.players()[0].playback, Playback::Playing);
    }
}
