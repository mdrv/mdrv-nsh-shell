//! What the daemon keeps, as a card reads it.

/// An output the sound goes to: its name for the setters, its words
/// for a row, its volume and mute.
#[derive(Debug, Clone, PartialEq)]
pub struct Sink {
    /// The sink's name, as `pactl` asks for it back.
    pub name: String,
    /// The words a row shows.
    pub description: String,
    /// Whether the sink takes no sound.
    pub mute: bool,
    /// The volume, as a fraction of 100% (a sink may be louder).
    pub volume: f32,
    /// Whether the sink is the sounds' default way out.
    pub default: bool,
    /// The port the sink speaks through, as its own word ("Speaker",
    /// "HDMI3"), when the daemon says one.
    pub port: Option<String>,
}

/// All the sinks as the daemon says, with the default one's name.
#[derive(Debug, Clone, PartialEq)]
pub struct Sinks {
    /// The sinks, in the daemon's order.
    pub list: Vec<Sink>,
    /// The default sink's name, empty when none is known.
    pub default: String,
}

impl Sinks {
    /// The answer a gone daemon leaves: nothing.
    pub fn gone() -> Self {
        Self {
            list: Vec::new(),
            default: String::new(),
        }
    }
}
