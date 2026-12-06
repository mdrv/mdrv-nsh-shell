//! The machine's memory, and its graphics memory when a GPU reports
//! one: the strip carries the share in use, red as it nears full.

use std::time::Duration;

use nsh_core::{element::AnyElement, prelude::*};

use super::ui::{self, theme};
use crate::ui::theme::Palette;

/// How often the use is read again.
const REFRESH: Duration = Duration::from_secs(2);

/// The share past which the reading turns red.
const FULL: f64 = 90.0;

/// Nerd Font glyphs: a stack of memory, and a chip.
const MEMORY: &str = "\u{f49b}";
const CHIP: &str = "\u{f2db}";

/// The share of the machine's memory in use, as `MemTotal` and
/// `MemAvailable` in `/proc/meminfo` have it (what is left for the
/// programs, not what the page cache holds).
pub(crate) fn memory_percent() -> Option<f64> {
    let meminfo = std::fs::read_to_string("/proc/meminfo").ok()?;
    let mut total = 0.0;
    let mut available = 0.0;
    for line in meminfo.lines() {
        let value = |line: &str| -> Option<f64> { line.strip_suffix("kB")?.trim().parse().ok() };
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total = value(rest)?;
        }
        if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available = value(rest)?;
        }
    }
    if total <= 0.0 {
        return None;
    }
    Some(ratio(total - available, total))
}

/// One card's graphics memory, of the first dedicated one: `amdgpu`
/// reports its own in the sysfs, an NVIDIA one through `nvidia-smi`;
/// an integrated Intel chip shares the machine's memory and reports
/// none.
#[derive(Debug)]
enum Graphics {
    Amd(String),
    Nvidia,
}

/// The first card a reader can be had for, if any.
fn graphics_reader() -> Option<Graphics> {
    for entry in std::fs::read_dir("/sys/class/drm").ok()? {
        let Ok(entry) = entry else { continue };
        let name = entry.file_name().to_string_lossy().into_owned();
        // `card1`, not `card1-DP-1`.
        let Some(rest) = name.strip_prefix("card") else {
            continue;
        };
        if rest.is_empty() || !rest.chars().all(|c| c.is_ascii_digit()) {
            continue;
        }
        let device = entry.path().join("device");
        let Ok(vendor) = std::fs::read_to_string(device.join("vendor")) else {
            continue;
        };
        match vendor.trim() {
            "0x1002" => return Some(Graphics::Amd(device.to_string_lossy().into_owned())),
            "0x10de" => return Some(Graphics::Nvidia),
            _ => {}
        }
    }
    None
}

impl Graphics {
    /// The share of the card's memory in use, or nothing when the
    /// card does not say.
    fn percent(&self) -> Option<f64> {
        match self {
            Graphics::Amd(device) => {
                let used: u64 = std::fs::read_to_string(format!("{device}/mem_info_vram_used"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()?;
                let total: u64 = std::fs::read_to_string(format!("{device}/mem_info_vram_total"))
                    .ok()?
                    .trim()
                    .parse()
                    .ok()?;
                if total == 0 {
                    return None;
                }
                Some(ratio(used as f64, total as f64))
            }
            Graphics::Nvidia => {
                let output = std::process::Command::new("nvidia-smi")
                    .args([
                        "--query-gpu=memory.used,memory.total",
                        "--format=csv,noheader,nounits",
                    ])
                    .output()
                    .ok()?;
                if !output.status.success() {
                    return None;
                }
                let text = String::from_utf8_lossy(&output.stdout);
                let (used, total) = text.trim().split_once(", ")?;
                Some(ratio(used.parse().ok()?, total.parse().ok()?))
            }
        }
    }
}

/// A share as the round percent of `total`.
fn ratio(used: f64, total: f64) -> f64 {
    if total <= 0.0 {
        return 0.0;
    }
    (used / total * 100.0).clamp(0.0, 100.0)
}

/// The machine's memory in the strip.
pub(crate) fn memory(vertical: bool, palette: &Palette) -> AnyElement {
    let used = signal(memory_percent().unwrap_or(0.0));
    set_interval(REFRESH, move || {
        if let Some(value) = memory_percent() {
            used.set(value);
        }
    });
    use_item(MEMORY, "Memory", used, vertical, palette)
}

/// The graphics memory in the strip, when a card reports any.
pub(crate) fn graphics(vertical: bool, palette: &Palette) -> Option<AnyElement> {
    let reader = graphics_reader()?;
    let used = signal(reader.percent().unwrap_or(0.0));
    set_interval(REFRESH, move || {
        if let Some(value) = reader.percent() {
            used.set(value);
        }
    });
    Some(use_item(CHIP, "Graphics memory", used, vertical, palette))
}

/// One reading in the strip: the glyph and the percent along a
/// horizontal edge, the percent alone along a vertical one, red as it
/// nears full.
fn use_item(
    glyph: &'static str,
    what: &'static str,
    used: Signal<f64>,
    vertical: bool,
    palette: &Palette,
) -> AnyElement {
    let colors = *palette;
    dynamic(move || {
        let value = used.get();
        let percent = value.round() as u32;
        let color = if value >= FULL {
            colors.critical
        } else {
            colors.text
        };
        let content = if vertical {
            format!("{percent}%")
        } else {
            format!("{glyph} {percent}%")
        };
        let cell = view().flex().items_center();
        let cell = if vertical {
            cell.w_full().h(px(theme::TARGET))
        } else {
            cell.h_full().px(px(theme::TARGET / 4.0))
        };
        Some(
            cell.label(format!("{what} {percent} percent in use"))
                .child(ui::text::label(content, color)),
        )
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_ratio_is_the_round_share_of_the_total() {
        assert_eq!(ratio(50.0, 200.0), 25.0);
        assert!((ratio(1.0, 3.0) - 33.33).abs() < 0.01);
        assert_eq!(ratio(4.0, 0.0), 0.0);
        assert_eq!(ratio(9.0, 3.0), 100.0);
    }

    #[test]
    fn the_memory_reading_is_a_share() {
        let percent = memory_percent().unwrap();
        assert!((0.0..=100.0).contains(&percent));
    }
}
