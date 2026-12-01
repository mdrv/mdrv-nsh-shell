//! A player as the bar reads it: the MPRIS properties that matter to a
//! strip, decoded once into plain values.

use std::fmt;
use std::time::{Duration, Instant};

/// The prefix of every player's bus name, dot included; the rest is the
/// player's.
pub const PREFIX: &str = "org.mpris.MediaPlayer2.";

/// The one object path every player exports.
pub const PATH: &str = "/org/mpris/MediaPlayer2";

/// The root interface: who the player is.
pub const ROOT: &str = "org.mpris.MediaPlayer2";

/// The player interface: what it plays and what it can do.
pub const PLAYER: &str = "org.mpris.MediaPlayer2.Player";

/// Where a player's playback is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Playback {
    /// Playing.
    Playing,
    /// Paused: a position it will resume from.
    Paused,
    /// Stopped, or not started.
    #[default]
    Stopped,
}

impl fmt::Display for Playback {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Playing => "Playing",
            Self::Paused => "Paused",
            Self::Stopped => "Stopped",
        })
    }
}

/// What the player does at the end of the queue.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum LoopStatus {
    /// Stops.
    #[default]
    None,
    /// Repeats the track.
    Track,
    /// Repeats the queue.
    Playlist,
}

impl fmt::Display for LoopStatus {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::None => "None",
            Self::Track => "Track",
            Self::Playlist => "Playlist",
        })
    }
}

/// The track's metadata (`mpris:trackid`, `mpris:length`, `xesam:*`).
///
/// Every field is optional: the spec requires only the track id, and
/// players differ in what else they send.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Metadata {
    /// `mpris:trackid`, the id a `SetPosition` names.
    pub track_id: Option<String>,
    /// `mpris:length`, the track's length.
    pub length: Option<Duration>,
    /// `xesam:title`.
    pub title: Option<String>,
    /// `xesam:album`.
    pub album: Option<String>,
    /// `xesam:artist`, in order.
    pub artists: Vec<String>,
    /// `xesam:albumArtist`, in order.
    pub album_artists: Vec<String>,
    /// `mpris:artUrl`.
    pub art_url: Option<String>,
    /// `mpris:url` or `xesam:url`.
    pub url: Option<String>,
}

/// The flags a player raises for the calls it takes.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub struct Abilities {
    /// `CanControl`: the rest mean something only when it is set.
    pub control: bool,
    /// `CanGoNext`.
    pub go_next: bool,
    /// `CanGoPrevious`.
    pub go_previous: bool,
    /// `CanPlay`.
    pub play: bool,
    /// `CanPause`.
    pub pause: bool,
    /// `CanSeek`.
    pub seek: bool,
}

/// A player's state at one moment.
#[derive(Debug, Clone, PartialEq)]
pub struct Player {
    /// Its bus name, `org.mpris.MediaPlayer2.<player>`.
    pub name: String,
    /// The root interface's `Identity`, a name for people.
    pub identity: Option<String>,
    /// The root interface's `DesktopEntry`.
    pub desktop_entry: Option<String>,
    /// `PlaybackStatus`.
    pub playback: Playback,
    /// `LoopStatus`.
    pub loop_status: LoopStatus,
    /// `Shuffle`.
    pub shuffle: bool,
    /// `Rate`.
    pub rate: f64,
    /// `Volume`, 0..1 as a rule; absent when a player sends none.
    pub volume: Option<f64>,
    /// `Metadata`.
    pub metadata: Metadata,
    /// The `Can*` properties.
    pub can: Abilities,
    /// `Position` when it was read last.
    pub position: Duration,
    /// When [`Self::position`] was read: the position runs from there.
    pub at: Instant,
    /// When it started playing last, to pick the active player.
    pub playing_since: Option<Instant>,
}

impl Player {
    /// A player with a name and nothing else: stopped, able to do nothing.
    pub fn empty(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            identity: None,
            desktop_entry: None,
            playback: Playback::Stopped,
            loop_status: LoopStatus::None,
            shuffle: false,
            rate: 1.0,
            volume: None,
            metadata: Metadata::default(),
            can: Abilities::default(),
            position: Duration::ZERO,
            at: Instant::now(),
            playing_since: None,
        }
    }

    /// The part of its name after the prefix.
    pub fn short_name(&self) -> &str {
        self.name.strip_prefix(PREFIX).unwrap_or(&self.name)
    }

    /// A name for people: the identity, else the short name.
    pub fn label(&self) -> &str {
        self.identity
            .as_deref()
            .unwrap_or_else(|| self.short_name())
    }

    /// The position now: the one read, plus what played since, within
    /// the track's length.
    pub fn position_now(&self) -> Duration {
        if self.playback != Playback::Playing {
            return self.position;
        }
        let elapsed = self.at.elapsed().as_secs_f64() * self.rate;
        let mut now = self
            .position
            .checked_add(Duration::from_secs_f64(elapsed))
            .unwrap_or(self.position);
        if let Some(length) = self.metadata.length {
            now = now.min(length);
        }
        now
    }

    /// The title line of its track: `artist - title`, or the one there
    /// is, or `None` when the track has neither.
    pub fn track_label(&self) -> Option<String> {
        let m = &self.metadata;
        match (m.artists.first(), &m.title) {
            (Some(artist), Some(title)) => Some(format!("{artist} - {title}")),
            (Some(artist), None) => Some(artist.clone()),
            (None, Some(title)) => Some(title.clone()),
            (None, None) => None,
        }
    }

    /// Whether it takes `method` (`PlayPause`, `Next`, ...): the flags
    /// say, with `PlayPause` answered by play or pause.
    pub fn takes(&self, method: &str) -> bool {
        let can = self.can;
        match method {
            "PlayPause" => can.control && (can.play || can.pause),
            "Play" => can.control && can.play,
            "Pause" => can.control && can.pause,
            "Next" => can.control && can.go_next,
            "Previous" => can.control && can.go_previous,
            "Seek" | "SetPosition" => can.control && can.seek,
            "Stop" => can.control,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_playing_position_runs_and_stops_at_the_end() {
        let mut player = Player::empty("org.mpris.MediaPlayer2.a");
        player.metadata.length = Some(Duration::from_secs(10));
        player.playback = Playback::Playing;
        assert!(player.position_now() < Duration::from_millis(5));

        player.rate = 2.0;
        player.position = Duration::from_secs(3);
        player.at = Instant::now() - Duration::from_millis(500);
        let now = player.position_now();
        assert!(
            now >= Duration::from_millis(4000) && now <= Duration::from_millis(4200),
            "{now:?}"
        );

        player.position = Duration::from_secs(9);
        assert_eq!(player.position_now(), Duration::from_secs(10));
    }

    #[test]
    fn a_paused_position_stays_where_it_was_read() {
        let mut player = Player::empty("org.mpris.MediaPlayer2.a");
        player.position = Duration::from_secs(3);
        player.at = Instant::now() - Duration::from_secs(60);
        player.playback = Playback::Paused;
        assert_eq!(player.position_now(), Duration::from_secs(3));
    }

    #[test]
    fn a_track_line_names_the_artist_and_the_title() {
        let mut player = Player::empty("org.mpris.MediaPlayer2.playerctld");
        assert_eq!(player.short_name(), "playerctld");
        assert_eq!(player.label(), "playerctld");
        assert_eq!(player.track_label(), None);

        player.identity = Some("Clementine".into());
        player.metadata.title = Some("Song".into());
        assert_eq!(player.label(), "Clementine");
        assert_eq!(player.track_label().as_deref(), Some("Song"));

        player.metadata.artists = vec!["A".into(), "B".into()];
        assert_eq!(player.track_label().as_deref(), Some("A - Song"));
    }

    #[test]
    fn the_flags_answer_what_a_player_takes() {
        let mut player = Player::empty("org.mpris.MediaPlayer2.a");
        assert!(!player.takes("PlayPause"));
        player.can = Abilities {
            control: true,
            pause: true,
            ..Abilities::default()
        };
        assert!(player.takes("PlayPause"));
        assert!(player.takes("Pause"));
        assert!(!player.takes("Play"));
        assert!(!player.takes("Next"));
        assert!(!player.takes("Nonsense"));
    }
}
