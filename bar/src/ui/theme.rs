//! The bar's look: a dark slate strip in every appearance, as the
//! QuickShell bar it replaces, with its roles as tokens. Sizes are points.

use nsh_core::{
    Hsla,
    element::{
        AdaptiveColor, Easing, JsHost, JsIn, JsKind, JsOwned, JsValue, PropError, Spring, Timing,
        TsTypes, rgba,
    },
};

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

/// A color the settings may name: `#rgb`, `#rgba`, `#rrggbb` or
/// `#rrggbbaa`, as one color in both appearances.
pub(crate) fn color(word: &str) -> Option<AdaptiveColor> {
    let hex = word.strip_prefix('#')?;
    if !hex.chars().all(|c| c.is_ascii_hexdigit()) {
        return None;
    }
    let channel = |at: usize, take: usize| -> Option<f32> {
        let digits = hex.get(at..at + take)?;
        u8::from_str_radix(digits, 16)
            .ok()
            .map(|c| c as f32 / 255.0)
    };
    let digit = |at: usize| -> Option<u32> {
        let digits = hex.get(at..at + 1)?;
        u32::from_str_radix(digits, 16).ok()
    };
    let hsla = match hex.len() {
        // Each channel is one digit, doubled: `f` is `ff`.
        3 | 4 => {
            let (r, g, b) = (digit(0)?, digit(1)?, digit(2)?);
            let a = if hex.len() == 4 { digit(3)? * 17 } else { 255 };
            rgba(r * 17 << 24 | g * 17 << 16 | b * 17 << 8 | a).to_hsla()
        }
        6 | 8 => {
            let (r, g, b) = (channel(0, 2)?, channel(2, 2)?, channel(4, 2)?);
            let a = if hex.len() == 8 { channel(6, 2)? } else { 1.0 };
            rgba(
                ((r * 255.0) as u32) << 24
                    | ((g * 255.0) as u32) << 16
                    | ((b * 255.0) as u32) << 8
                    | ((a * 255.0) as u32),
            )
            .to_hsla()
        }
        _ => return None,
    };
    Some(AdaptiveColor {
        light: hsla,
        dark: hsla,
    })
}

/// The roles of the palette, as the settings name them or by default.
#[derive(Debug, Clone, Copy, PartialEq)]
pub(crate) struct Palette {
    /// The strip itself (the settings' `colors.bar`).
    pub(crate) bar: AdaptiveColor,
    /// Behind the strip's windows and the menus.
    pub(crate) surface: AdaptiveColor,
    /// Text in the strip.
    pub(crate) text: AdaptiveColor,
    /// Text that is information, not the current thing.
    pub(crate) muted: AdaptiveColor,
    /// A hairline between groups.
    pub(crate) separator: AdaptiveColor,
    /// Under the pointer.
    pub(crate) hover: AdaptiveColor,
    /// Under a press.
    pub(crate) active: AdaptiveColor,
    /// The current workspace.
    pub(crate) selected: AdaptiveColor,
    /// A workspace that asks for attention.
    pub(crate) urgent: AdaptiveColor,
    /// The keyboard's ring.
    pub(crate) focus: AdaptiveColor,
    /// A key of the on-screen keyboard.
    pub(crate) key: AdaptiveColor,
    /// A key of the keyboard that does something (shift, backspace, enter).
    pub(crate) key_action: AdaptiveColor,
    /// The edge of a menu's panel or a popup's card.
    pub(crate) border: AdaptiveColor,
    /// A battery below a seventh.
    pub(crate) critical: AdaptiveColor,
    /// A battery below a third.
    pub(crate) warning: AdaptiveColor,
    /// A battery being filled.
    pub(crate) charging: AdaptiveColor,
}

impl Default for Palette {
    fn default() -> Self {
        Self {
            bar: bar(1.0),
            surface: colors::SURFACE,
            text: colors::TEXT,
            muted: colors::MUTED,
            separator: colors::SEPARATOR,
            hover: colors::HOVER,
            active: colors::ACTIVE,
            selected: colors::SELECTED,
            urgent: colors::URGENT,
            focus: colors::FOCUS,
            key: colors::KEY,
            key_action: colors::KEY_ACTION,
            border: colors::BORDER,
            critical: colors::CRITICAL,
            warning: colors::WARNING,
            charging: colors::CHARGING,
        }
    }
}

/// TS: an object of CSS colors, one per role (`{ bar: string, ... }`):
/// what a component's prop takes the palette as.
impl JsValue for Palette {
    fn ts_type(_types: &mut TsTypes) -> String {
        "{ bar: string, surface: string, text: string, muted: string, separator: string, \
         hover: string, active: string, selected: string, urgent: string, focus: string, \
         key: string, key_action: string, border: string, critical: string, warning: string, \
         charging: string }"
            .into()
    }

    fn from_js(value: JsIn<'_>) -> Result<Self, PropError> {
        if value.kind() != JsKind::Object {
            return Err(value.expected("an object of colors"));
        }
        // Every role is flat (one color in both appearances): a word
        // from JS is that color in each.
        let at = |name: &str| -> Result<AdaptiveColor, PropError> {
            let field = value.field(name)?.get();
            Hsla::from_js(field)
                .map(Into::into)
                .map_err(|e| PropError(format!("`{name}`: {e}")))
        };
        Ok(Self {
            bar: at("bar")?,
            surface: at("surface")?,
            text: at("text")?,
            muted: at("muted")?,
            separator: at("separator")?,
            hover: at("hover")?,
            active: at("active")?,
            selected: at("selected")?,
            urgent: at("urgent")?,
            focus: at("focus")?,
            key: at("key")?,
            key_action: at("key_action")?,
            border: at("border")?,
            critical: at("critical")?,
            warning: at("warning")?,
            charging: at("charging")?,
        })
    }

    fn to_js<'a>(&self, host: &'a dyn JsHost) -> Result<JsOwned<'a>, PropError> {
        let owned = JsOwned::new(host, host.new_object()?);
        let object = owned.get().raw();
        let _ = (
            host.set_field(object, "bar", self.bar.light.to_js(host)?.into_raw())?,
            host.set_field(
                object,
                "surface",
                self.surface.light.to_js(host)?.into_raw(),
            )?,
            host.set_field(object, "text", self.text.light.to_js(host)?.into_raw())?,
            host.set_field(object, "muted", self.muted.light.to_js(host)?.into_raw())?,
            host.set_field(
                object,
                "separator",
                self.separator.light.to_js(host)?.into_raw(),
            )?,
            host.set_field(object, "hover", self.hover.light.to_js(host)?.into_raw())?,
            host.set_field(object, "active", self.active.light.to_js(host)?.into_raw())?,
            host.set_field(
                object,
                "selected",
                self.selected.light.to_js(host)?.into_raw(),
            )?,
            host.set_field(object, "urgent", self.urgent.light.to_js(host)?.into_raw())?,
            host.set_field(object, "focus", self.focus.light.to_js(host)?.into_raw())?,
            host.set_field(object, "key", self.key.light.to_js(host)?.into_raw())?,
            host.set_field(
                object,
                "key_action",
                self.key_action.light.to_js(host)?.into_raw(),
            )?,
            host.set_field(object, "border", self.border.light.to_js(host)?.into_raw())?,
            host.set_field(
                object,
                "critical",
                self.critical.light.to_js(host)?.into_raw(),
            )?,
            host.set_field(
                object,
                "warning",
                self.warning.light.to_js(host)?.into_raw(),
            )?,
            host.set_field(
                object,
                "charging",
                self.charging.light.to_js(host)?.into_raw(),
            )?,
        );
        Ok(owned)
    }
}

impl Palette {
    /// The strip's color at `alpha` of itself: the settings' `colors.bar`
    /// see-through by the settings' `opacity.bar`.
    pub(crate) fn painted(&self, alpha: f32) -> AdaptiveColor {
        let paint = |mut color: AdaptiveColor| {
            color.light.a = alpha;
            color.dark.a = alpha;
            color
        };
        paint(self.bar)
    }

    /// The keyboard's surface at `alpha` of itself.
    pub(crate) fn flooded(&self, alpha: f32) -> AdaptiveColor {
        let paint = |mut color: AdaptiveColor| {
            color.light.a = alpha;
            color.dark.a = alpha;
            color
        };
        paint(self.surface)
    }
}

/// The roles of the palette, by their default.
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
