//! The battery: the display device's charge, and whether it is being
//! filled, as UPower reports it on the system bus.

use nsh_core::{
    element::{Accessible, AnyElement},
    prelude::*,
};
use nsh_upower::Upower;

use super::ui::{self, theme};
use crate::ui::theme::Palette;

/// Nerd Font glyphs: a battery as full as its quarters, and the bolt of
/// a charge.
const EMPTY: &str = "\u{f244}";
const QUARTER: &str = "\u{f243}";
const HALF: &str = "\u{f242}";
const THREE_QUARTERS: &str = "\u{f241}";
const FULL: &str = "\u{f240}";
const BOLT: &str = "\u{f0e7}";

/// The battery, in the strip: nothing until UPower has a battery to
/// show (a desktop has none). Along a vertical edge it is the glyph alone,
/// as the numbers have no room.
pub(crate) fn battery(upower: Upower, vertical: bool, palette: &Palette) -> AnyElement {
    let battery = upower.battery();
    let colors = *palette;
    dynamic(move || {
        let device = battery.get()?;
        if device.percent <= 0.0 {
            return None;
        }
        let charging = device.charging().unwrap_or(false);
        let color = if device.is_critical() {
            colors.critical
        } else if device.is_warning() {
            colors.warning
        } else if charging {
            colors.charging
        } else {
            colors.text
        };
        let icon = icon(device.percent, charging);
        let content = if vertical {
            icon.to_owned()
        } else {
            format!(
                "{}% {icon}{left}",
                device.percent.round() as u32,
                left = device
                    .time_left()
                    .filter(|_| !charging)
                    .map(|left| format!(" {}", hours(left)))
                    .unwrap_or_default(),
            )
        };
        let label = format!(
            "Battery {percent} percent{charging}",
            percent = device.percent.round() as u32,
            charging = if charging { ", charging" } else { "" },
        );
        let cell = view().flex().items_center();
        let cell = if vertical {
            cell.w_full().h(px(theme::TARGET))
        } else {
            cell.h_full().px(px(theme::TARGET / 4.0))
        };
        Some(cell.label(label).child(ui::text::label(content, color)))
    })
}

/// The glyph of a battery `percent` full (`charging` shows the bolt).
fn icon(percent: f64, charging: bool) -> &'static str {
    if charging {
        return BOLT;
    }
    match percent.round() as u32 {
        0..=12 => EMPTY,
        13..=37 => QUARTER,
        38..=62 => HALF,
        63..=87 => THREE_QUARTERS,
        _ => FULL,
    }
}

/// A duration as `h:mm` (or `m` under an hour).
fn hours(left: std::time::Duration) -> String {
    let minutes = left.as_secs() / 60;
    let (hours, minutes) = (minutes / 60, minutes % 60);
    match hours {
        0 => format!("{minutes}m"),
        _ => format!("{hours}:{minutes:02}"),
    }
}

#[cfg(test)]
mod tests {
    use std::{sync::OnceLock, time::Duration};

    use nsh_testing::Headless;

    use super::*;

    static ADDRESS: OnceLock<String> = OnceLock::new();
    const WAIT: Duration = Duration::from_secs(10);

    #[component]
    fn Probe() -> impl IntoElement {
        let upower = Upower::to(ADDRESS.get().unwrap()).unwrap();
        view()
            .h(px(crate::ui::theme::HEIGHT))
            .child(battery(upower, false, &Palette::default()))
    }

    #[test]
    fn the_strip_shows_the_charge_and_colors_it_by_its_level() {
        let fake = nsh_upower::testing::FakeDaemon::start().unwrap();
        ADDRESS.set(fake.address.clone()).unwrap();
        let mut app = Headless::start(nsh_engine::EngineConfig::new(nsh_testing::windowed_root::<
            Probe,
        >()))
        .unwrap();
        app.first_render().unwrap();
        // Full on AC counts as charging: the bolt, as the QuickShell bar had it.
        app.wait_for_within(&format!("100% {BOLT}"), WAIT).unwrap();
        assert_eq!(icon(100.0, false), FULL);

        fake.set(nsh_upower::testing::State {
            on_battery: true,
            state: 2,
            percent: 42.0,
            time_to_empty: 5400,
            ..Default::default()
        });
        app.wait_for_within(&format!("42% {HALF} 1:30"), WAIT)
            .unwrap();

        fake.set(nsh_upower::testing::State {
            on_battery: true,
            state: 2,
            percent: 10.0,
            time_to_empty: 1800,
            warning: 4,
            ..Default::default()
        });
        app.wait_for_within(&format!("10% {EMPTY} 30m"), WAIT)
            .unwrap();

        assert_eq!(icon(100.0, true), BOLT);
        assert_eq!(hours(std::time::Duration::from_secs(3600)), "1:00");
        assert_eq!(hours(std::time::Duration::from_secs(59)), "0m");
    }
}
