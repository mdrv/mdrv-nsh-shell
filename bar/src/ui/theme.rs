//! The bar's look: a dark slate strip in every appearance, as the
//! QuickShell bar it replaces, with its roles as tokens. Sizes are points.

use nsh_core::element::{AdaptiveColor, Easing, Spring, Timing, rgba};

/// The strip's typeface, as the QuickShell bar's.
pub(crate) const FONT: &str = "JetBrainsMono Nerd Font, JetBrains Mono, sans-serif";

/// The strip's height. Every control fills it, so each is 36 pt tall
/// (touch targets want 44 on their smallest side: the controls widen
/// past it, and the strip sits at the screen's edge, where a finger
/// lands anyway).
pub(crate) const HEIGHT: f32 = 36.0;
/// A control's smallest width.
pub(crate) const TARGET: f32 = 44.0;
/// A control's corner.
pub(crate) const RADIUS: f32 = 6.0;
/// Text in the strip.
pub(crate) const TEXT: f32 = 13.0;
/// Between an icon and its text.
pub(crate) const GAP: f32 = 6.0;
/// A vertical hairline.
pub(crate) const SEPARATOR: f32 = 1.0;
/// A control's padding from its sides.
pub(crate) const INSET: f32 = 10.0;

const fn tone(hex: u32, alpha: f32) -> AdaptiveColor {
    let color = rgba(hex << 8 | (alpha * 255.0 + 0.5) as u32).to_hsla();
    AdaptiveColor {
        light: color,
        dark: color,
    }
}

/// The strip: slate, `alpha` see-through (the configuration's `opacity.bar`).
pub(crate) const fn bar(alpha: f32) -> AdaptiveColor {
    tone(0x2b303c, alpha)
}

/// A surface of the bar's dark: opaque for the host window behind the
/// strip's windows and the menus, or `alpha` see-through for the
/// keyboard (the configuration's `opacity.keyboard`).
pub(crate) const fn surface(alpha: f32) -> AdaptiveColor {
    tone(0x1a1c20, alpha)
}

/// The roles of the palette.
pub(crate) mod colors {
    use super::{AdaptiveColor, surface, tone};

    /// The host window behind the strip's windows.
    pub(crate) const SURFACE: AdaptiveColor = surface(1.0);
    /// Text in the strip.
    pub(crate) const TEXT: AdaptiveColor = tone(0xffffff, 1.0);
    /// Text that is information, not the current thing.
    pub(crate) const MUTED: AdaptiveColor = tone(0xffffff, 0.67);
    /// A hairline between groups.
    pub(crate) const SEPARATOR: AdaptiveColor = tone(0xffffff, 0.2);
    /// Under the pointer.
    pub(crate) const HOVER: AdaptiveColor = tone(0xffffff, 0.1);

    /// Nothing: the color a wash leaves behind when the pointer is
    /// elsewhere.
    pub(crate) const CLEAR: AdaptiveColor = tone(0xffffff, 0.0);
    /// Under a press.
    pub(crate) const ACTIVE: AdaptiveColor = tone(0xffffff, 0.18);
    /// The current workspace.
    pub(crate) const SELECTED: AdaptiveColor = tone(0x64727d, 1.0);
    /// A workspace that asks for attention.
    pub(crate) const URGENT: AdaptiveColor = tone(0xeb4d4b, 1.0);
    /// The keyboard's ring.
    pub(crate) const FOCUS: AdaptiveColor = tone(0xffffff, 0.6);
    /// A key of the on-screen keyboard.
    pub(crate) const KEY: AdaptiveColor = tone(0x3a4150, 1.0);
    /// A key of the keyboard that does something (shift, backspace, enter).
    pub(crate) const KEY_ACTION: AdaptiveColor = tone(0x4d5666, 1.0);

    /// The edge of a menu's panel or a popup's card.
    pub(crate) const BORDER: AdaptiveColor = tone(0xffffff, 0.25);
    /// A battery below a seventh.
    pub(crate) const CRITICAL: AdaptiveColor = tone(0xe74c3c, 1.0);
    /// A battery below a third.
    pub(crate) const WARNING: AdaptiveColor = tone(0xf39c12, 1.0);
    /// A battery being filled.
    pub(crate) const CHARGING: AdaptiveColor = tone(0x26a65b, 1.0);
}

/// The on-screen keyboard's sizes: a key is a finger's target, taller than
/// the strip's controls, and the keys fill the screen's width.
pub(crate) mod osk {
    /// A key's height.
    pub(crate) const ROW: f32 = 52.0;
    /// Between the keys, and around them.
    pub(crate) const GAP: f32 = 6.0;
    /// A key's text.
    pub(crate) const TEXT: f32 = 20.0;
}

/// The strip's motion: the pointer's feedback is instant, a change of
/// place settles, the strip itself slides.
pub(crate) mod motion {
    use super::{Easing, Spring, Timing};

    /// A wash appearing under the pointer.
    pub(crate) const INSTANT: Timing = Timing::new(120.0, Easing::EaseOut);
    /// The strip leaving or arriving.
    pub(crate) const SLIDE: Timing = Timing::new(240.0, Easing::EaseInOut);
    /// Sinking under the finger and back.
    pub(crate) const PRESS: Spring = Spring {
        stiffness: 520.0,
        damping: 34.0,
        mass: 1.0,
        velocity: None,
        frame_rate: None,
    };
    /// The selection settling on its workspace.
    pub(crate) const SETTLE: Spring = Spring {
        stiffness: 320.0,
        damping: 30.0,
        mass: 1.0,
        velocity: None,
        frame_rate: None,
    };
}
