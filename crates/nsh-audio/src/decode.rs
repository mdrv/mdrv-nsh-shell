//! `pactl`'s answers, read.

use crate::model::{Sink, Sinks};

/// The raw volume 100% stands for: PulseAudio keeps a scale of 65536.
const FULL: f64 = 65536.0;

/// The sinks and the default one, out of `pactl --format json list
/// sinks` and `pactl get-default-sink`. A sink whose JSON is not as
/// expected is left out with a word.
pub fn sinks(sinks_json: &str, default: &str) -> Option<Sinks> {
    let parsed: serde_json::Value = serde_json::from_str(sinks_json).ok()?;
    let mut list = Vec::new();
    for sink in parsed.as_array()? {
        let name = sink.get("name")?.as_str()?.to_owned();
        let description = sink
            .get("description")
            .and_then(|d| d.as_str())
            .unwrap_or(&name)
            .to_owned();
        let mute = sink.get("mute").and_then(|m| m.as_bool()).unwrap_or(false);
        // The volume is the channels' plain mean: PulseAudio's own
        // percent of the loudest channel hides a balanced one.
        let volume = sink
            .get("volume")
            .and_then(|v| v.as_object())
            .map(|channels| {
                let values: Vec<f64> = channels
                    .values()
                    .filter_map(|c| c.get("value").and_then(|v| v.as_f64()))
                    .collect();
                let mean = if values.is_empty() {
                    0.0
                } else {
                    values.iter().sum::<f64>() / values.len() as f64
                };
                (mean / FULL) as f32
            })
            .unwrap_or(0.0);
        let port = sink.get("active_port").and_then(|p| p.as_str()).map(|p| {
            p.strip_prefix("[Out] ")
                .or_else(|| p.strip_prefix("[In] "))
                .unwrap_or(p)
                .to_owned()
        });
        list.push(Sink {
            default: name == default,
            name,
            description,
            mute,
            volume,
            port,
        });
    }
    Some(Sinks {
        list,
        default: default.to_owned(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    /// `pactl --format json list sinks`, cut to two sinks of this
    /// machine's: an HDMI one and the speaker.
    const FIXTURE: &str = r#"[
  {
    "index": 46,
    "name": "alsa_output.pci-0000_00_1f.3-platform-skl_hda_dsp_generic.HiFi__HDMI_1__sink",
    "description": "400 Series Chipset Family On-Package HD Audio Digital Stereo (HDMI 1)",
    "mute": false,
    "state": "SUSPENDED",
    "volume": {
      "front-left": { "value": 0, "value_percent": "0%" },
      "front-right": { "value": 0, "value_percent": "0%" }
    }
  },
  {
    "index": 49,
    "name": "alsa_output.pci-0000_00_1f.3-platform-skl_hda_dsp_generic.HiFi__Speaker__sink",
    "description": "400 Series Chipset Family On-Package HD Audio Speaker",
    "mute": false,
    "active_port": "[Out] Speaker",
    "state": "SUSPENDED",
    "volume": {
      "front-left": { "value": 28864, "value_percent": "44%" },
      "front-right": { "value": 28864, "value_percent": "44%" }
    }
  }
]"#;

    #[test]
    fn a_fixture_reads_into_sinks_and_their_volumes() {
        let default =
            "alsa_output.pci-0000_00_1f.3-platform-skl_hda_dsp_generic.HiFi__Speaker__sink";
        let sinks = sinks(FIXTURE, default).expect("the fixture reads");
        assert_eq!(sinks.list.len(), 2, "both sinks come");
        assert_eq!(sinks.default, default);
        let (hdmi, speaker) = (&sinks.list[0], &sinks.list[1]);
        assert!(!hdmi.default, "the HDMI sink is not the default one");
        assert_eq!(hdmi.port, None, "a port the daemon does not say is none");
        assert_eq!(
            sinks.list[1].port.as_deref(),
            Some("Speaker"),
            "the port the sink speaks through, as its own word"
        );
        assert_eq!(hdmi.volume, 0.0, "the HDMI sink is silent");
        assert!(
            speaker.default,
            "the speaker carries the default one's name"
        );
        // 28864 of 65536: a little under 44%.
        assert!(
            (speaker.volume - 28864.0 / 65536.0).abs() < 1e-6,
            "the speaker's volume is its channels' mean, {}",
            speaker.volume
        );
        assert_eq!(
            speaker.description, "400 Series Chipset Family On-Package HD Audio Speaker",
            "a sink keeps its words"
        );
    }

    #[test]
    fn a_json_not_as_expected_reads_as_nothing() {
        assert!(sinks("no sinks here", "").is_none());
        assert!(sinks("[]", "any").is_none_or(|s| s.list.is_empty()));
    }
}
