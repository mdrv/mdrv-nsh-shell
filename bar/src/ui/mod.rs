//! The bar's `ui` layer: its tokens and the controls every feature
//! composes. Features read colors, sizes and motion from [`theme`] only.

pub(crate) mod button;
pub(crate) mod keys;
pub(crate) mod scrim;
pub(crate) mod slider;
pub(crate) mod text;
pub(crate) mod theme;

pub(crate) use button::bar_button;
pub(crate) use keys::key_button;
pub(crate) use slider::slider;
