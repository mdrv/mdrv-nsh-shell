//! What a tray holds, as a bar reads it: the items in the order they
//! came, each with the icon to show and its menu.
//!
//! The item is the freedesktop `StatusNotifierItem` specification's, as
//! `system-tray` reads it; the menu is `DBusMenu`'s layout, a tree of
//! entries. What a bar cannot use is left out (movies, overlay icons,
//! shortcuts), so a bar draws one icon per item, by name or by pixels.

use std::path::PathBuf;
use std::sync::Arc;

use system_tray::item::StatusNotifierItem;
use system_tray::menu::{MenuItem, MenuType, ToggleState, ToggleType, TrayMenu};

/// An icon's pixels: straight (not premultiplied) RGBA, 8 bits each, rows
/// from the top, `width * height * 4` bytes.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Icon {
    /// Its width in pixels.
    pub width: u32,
    /// Its height in pixels.
    pub height: u32,
    /// Its pixels.
    pub rgba: Arc<[u8]>,
}

impl Icon {
    /// The pixmap closest to `size` pixels, as the specification sends it
    /// (ARGB32 in network byte order), or `None` when there is none.
    pub fn from_pixmaps(pixmaps: &[(i32, i32, Vec<u8>)], size: u32) -> Option<Self> {
        let (width, height, pixels) = pixmaps.iter().min_by_key(|(width, height, _)| {
            (width.unsigned_abs() as i64 - size as i64).abs()
                + (height.unsigned_abs() as i64 - size as i64).abs()
        })?;
        let (width, height) = (width.unsigned_abs(), height.unsigned_abs());
        if width == 0 || height == 0 || pixels.len() < (width * height * 4) as usize {
            return None;
        }
        let rgba: Vec<u8> = pixels[..(width * height * 4) as usize]
            .as_chunks::<4>()
            .0
            .iter()
            .flat_map(|argb| [argb[1], argb[2], argb[3], argb[0]])
            .collect();
        Some(Self {
            width,
            height,
            rgba: rgba.into(),
        })
    }
}

/// Where an item's icon comes from.
#[derive(Debug, Clone, PartialEq, Eq)]
#[non_exhaustive]
pub enum IconSource {
    /// Pixels the item sent.
    Pixels(Icon),
    /// A theme icon's name, with the file it was found in when a theme
    /// had it.
    Name {
        /// The icon's name in the theme.
        name: String,
        /// The file a theme had it in, when one did.
        path: Option<PathBuf>,
    },
    /// Nothing to show.
    None,
}

/// How loud an item is.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Status {
    /// Passive: shown, not asking for anything.
    Passive,
    /// Active: the usual.
    #[default]
    Active,
    /// It wants attention.
    NeedsAttention,
    /// Something else.
    Unknown,
}

impl From<system_tray::item::Status> for Status {
    fn from(status: system_tray::item::Status) -> Self {
        use system_tray::item::Status as Theirs;
        match status {
            Theirs::Passive => Self::Passive,
            Theirs::Active => Self::Active,
            Theirs::NeedsAttention => Self::NeedsAttention,
            Theirs::Unknown => Self::Unknown,
        }
    }
}

/// What an item says about itself on hover.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tooltip {
    /// Its title.
    pub title: String,
    /// A line under it.
    pub description: String,
}

/// Whether an entry shows a mark when it is on.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Toggle {
    /// A check mark.
    Checkmark,
    /// A dot, one of a group.
    Radio,
    /// No mark.
    #[default]
    None,
}

/// One line of an item's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    /// Its id, as the item's menu numbers it (what a click sends back).
    pub id: i32,
    /// A separator between groups.
    pub separator: bool,
    /// Its text.
    pub label: Option<String>,
    /// It cannot be chosen now.
    pub disabled: bool,
    /// The menu hides it.
    pub hidden: bool,
    /// The mark it shows when on.
    pub toggle: Toggle,
    /// On, off or neither, when it toggles.
    pub checked: Option<bool>,
    /// A theme icon's name beside the label.
    pub icon_name: Option<String>,
    /// A submenu's lines.
    pub children: Vec<Entry>,
}

impl Entry {
    /// The lines of a menu, its separators included, in its order.
    pub fn all(items: &[MenuItem]) -> Vec<Self> {
        items.iter().map(Self::from_item).collect()
    }

    fn from_item(item: &MenuItem) -> Self {
        let separator = matches!(item.menu_type, MenuType::Separator);
        let toggle = match item.toggle_type {
            ToggleType::Checkmark => Toggle::Checkmark,
            ToggleType::Radio => Toggle::Radio,
            ToggleType::CannotBeToggled => Toggle::None,
        };
        let checked = match item.toggle_state {
            ToggleState::On if toggle != Toggle::None => Some(true),
            ToggleState::Off if toggle != Toggle::None => Some(false),
            _ => None,
        };
        Self {
            id: item.id,
            separator,
            label: item.label.clone(),
            disabled: !item.enabled,
            hidden: !item.visible,
            toggle,
            checked,
            icon_name: item.icon_name.clone(),
            children: Self::all(&item.submenu),
        }
    }
}

/// An item's menu.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Menu {
    /// Its lines.
    pub entries: Vec<Entry>,
}

impl Menu {
    /// The menu of a layout, without its root.
    pub fn new(layout: &TrayMenu) -> Self {
        Self {
            entries: Entry::all(&layout.submenus),
        }
    }

    /// The entry with an id, anywhere in the menu.
    pub fn find(&self, id: i32) -> Option<&Entry> {
        self.entries.iter().find_map(|entry| entry.find(id))
    }
}

impl Entry {
    fn find(&self, id: i32) -> Option<&Entry> {
        if self.id == id {
            return Some(self);
        }
        self.children.iter().find_map(|entry| entry.find(id))
    }
}

/// One item of the tray.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TrayItem {
    /// Its address on the bus: what its menu and its activations are
    /// sent to.
    pub address: String,
    /// Its id, as it calls itself.
    pub id: String,
    /// Its title.
    pub title: Option<String>,
    /// How loud it is.
    pub status: Status,
    /// Its icon.
    pub icon: IconSource,
    /// What it says about itself.
    pub tooltip: Option<Tooltip>,
    /// It only has a menu: a press asks for it, never for an activation.
    pub item_is_menu: bool,
    /// Its menu's path on the bus, and its lines when they were read.
    pub menu: Option<(String, Menu)>,
}

impl TrayItem {
    /// An item as `system-tray` read it, its menu when it has one.
    pub fn new(
        address: &str,
        item: &StatusNotifierItem,
        menu_path: Option<&str>,
        menu: Option<&TrayMenu>,
        icon_size: u32,
    ) -> Self {
        let icon = Self::icon(item, icon_size);
        let tooltip = item.tool_tip.as_ref().map(|tip| Tooltip {
            title: tip.title.clone(),
            description: tip.description.clone(),
        });
        Self {
            address: address.to_owned(),
            id: item.id.clone(),
            title: item.title.clone(),
            status: item.status.into(),
            icon,
            tooltip,
            item_is_menu: item.item_is_menu,
            menu: menu_path.map(|path| {
                let menu = match menu {
                    Some(layout) => Menu::new(layout),
                    None => Menu {
                        entries: Vec::new(),
                    },
                };
                (path.to_owned(), menu)
            }),
        }
    }

    /// What a press asks for: a menu when the item only is one, else its
    /// activation.
    pub fn wants_menu(&self) -> bool {
        self.item_is_menu || self.menu.is_some()
    }

    fn icon(item: &StatusNotifierItem, size: u32) -> IconSource {
        let name_icon = |name: &Option<String>| {
            let name = name.as_deref().filter(|name| !name.is_empty())?;
            let path = theme_icon(name, item.icon_theme_path.as_deref(), size);
            Some(IconSource::Name {
                name: name.to_owned(),
                path,
            })
        };
        let pixmaps = |pixmaps: &Option<Vec<system_tray::item::IconPixmap>>| {
            pixmaps.as_ref().and_then(|list| {
                let list: Vec<(i32, i32, Vec<u8>)> = list
                    .iter()
                    .map(|pixmap| (pixmap.width, pixmap.height, pixmap.pixels.clone()))
                    .collect();
                Icon::from_pixmaps(&list, size).map(IconSource::Pixels)
            })
        };
        if Status::from(item.status) == Status::NeedsAttention {
            if let Some(icon) = pixmaps(&item.attention_icon_pixmap) {
                return icon;
            }
            if let Some(icon) = name_icon(&item.attention_icon_name) {
                return icon;
            }
        }
        if let Some(icon) = pixmaps(&item.icon_pixmap) {
            return icon;
        }
        name_icon(&item.icon_name).unwrap_or(IconSource::None)
    }
}

/// The file of a theme icon: in the item's own theme directory when it
/// sent one, else in the desktop's theme.
pub fn theme_icon(name: &str, theme_path: Option<&str>, size: u32) -> Option<PathBuf> {
    if let Some(dir) = theme_path.filter(|dir| !dir.is_empty()) {
        let candidates = [size, 24, 22, 16, 32, 48, 64];
        let mut found: Option<PathBuf> = None;
        for candidate in candidates {
            for extension in ["svg", "png", "xpm"] {
                let path = PathBuf::from(dir)
                    .join(format!("{candidate}x{candidate}"))
                    .join(format!("{name}.{extension}"));
                if path.is_file() {
                    if candidate == size {
                        return Some(path);
                    }
                    found = found.or(Some(path));
                }
            }
        }
        if found.is_some() {
            return found;
        }
    }
    freedesktop_icons::lookup(name)
        .with_size(size as u16)
        .with_cache()
        .find()
}

#[cfg(test)]
mod tests {
    use system_tray::item::{Category, IconPixmap, Tooltip as TheirTooltip};
    use system_tray::menu::{MenuItem, MenuType as TheirType, TrayMenu};

    use super::*;

    fn pixmap(width: i32, height: i32, argb: &[u8]) -> (i32, i32, Vec<u8>) {
        (width, height, argb.to_vec())
    }

    #[test]
    fn a_pixmap_becomes_the_icon_closest_to_the_size_in_rgba() {
        let small = pixmap(8, 8, &[0x80, 0x11, 0x22, 0x33].repeat(16));
        let big = pixmap(32, 32, &[0xff, 0x44, 0x55, 0x66].repeat(1024));
        let icon = Icon::from_pixmaps(&[small, big], 24).unwrap();
        assert_eq!((icon.width, icon.height), (32, 32));
        assert_eq!(&icon.rgba[..4], &[0x44, 0x55, 0x66, 0xff]);
        assert!(Icon::from_pixmaps(&[pixmap(0, 0, &[])], 24).is_none());
        assert!(Icon::from_pixmaps(&[pixmap(4, 4, &[0; 8])], 24).is_none());
    }

    #[test]
    fn a_menu_keeps_its_lines_marks_and_submenus() {
        let line = |id: i32,
                    kind: TheirType,
                    label: &str,
                    toggle: system_tray::menu::ToggleType,
                    state: ToggleState| MenuItem {
            id,
            menu_type: kind,
            label: Some(label.to_owned()),
            enabled: true,
            visible: true,
            toggle_type: toggle,
            toggle_state: state,
            ..MenuItem::default()
        };
        let layout = TrayMenu {
            id: 0,
            submenus: vec![
                line(
                    1,
                    TheirType::Standard,
                    "Open",
                    system_tray::menu::ToggleType::CannotBeToggled,
                    ToggleState::Off,
                ),
                line(
                    2,
                    TheirType::Separator,
                    "",
                    system_tray::menu::ToggleType::CannotBeToggled,
                    ToggleState::Off,
                ),
                MenuItem {
                    enabled: false,
                    toggle_type: system_tray::menu::ToggleType::Checkmark,
                    toggle_state: ToggleState::On,
                    ..line(
                        3,
                        TheirType::Standard,
                        "Mute",
                        system_tray::menu::ToggleType::CannotBeToggled,
                        ToggleState::Off,
                    )
                },
                MenuItem {
                    visible: false,
                    submenu: vec![MenuItem {
                        toggle_type: system_tray::menu::ToggleType::Radio,
                        toggle_state: ToggleState::On,
                        ..line(
                            5,
                            TheirType::Standard,
                            "Speaker",
                            system_tray::menu::ToggleType::CannotBeToggled,
                            ToggleState::Off,
                        )
                    }],
                    ..line(
                        4,
                        TheirType::Standard,
                        "Devices",
                        system_tray::menu::ToggleType::CannotBeToggled,
                        ToggleState::Off,
                    )
                },
            ],
        };
        let menu = Menu::new(&layout);
        assert_eq!(menu.entries.len(), 4);
        assert!(menu.entries[1].separator);
        assert_eq!(menu.entries[2].checked, Some(true));
        assert!(menu.entries[2].disabled);
        assert!(menu.entries[3].hidden);
        assert_eq!(menu.entries[3].children[0].toggle, Toggle::Radio);
        assert_eq!(
            menu.find(5).and_then(|entry| entry.label.as_deref()),
            Some("Speaker")
        );
        assert!(menu.find(9).is_none());
    }

    #[test]
    fn an_item_shows_the_icon_its_status_calls_for_and_asks_for_a_menu_when_it_only_is_one() {
        let item = StatusNotifierItem {
            id: "nm".to_owned(),
            category: Category::SystemServices,
            title: Some("Network".to_owned()),
            status: system_tray::item::Status::NeedsAttention,
            window_id: 0,
            icon_theme_path: None,
            icon_name: Some("network".to_owned()),
            icon_pixmap: None,
            overlay_icon_name: None,
            overlay_icon_pixmap: None,
            attention_icon_name: Some("network-vpn".to_owned()),
            attention_icon_pixmap: None,
            attention_movie_name: None,
            tool_tip: Some(TheirTooltip {
                icon_name: String::new(),
                icon_data: Vec::new(),
                title: "Network".to_owned(),
                description: "VPN on".to_owned(),
            }),
            item_is_menu: true,
            menu: Some("/MenuBar".to_owned()),
        };
        let tray_item = TrayItem::new("org.item", &item, Some("/MenuBar"), None, 24);
        assert_eq!(tray_item.status, Status::NeedsAttention);
        assert!(matches!(&tray_item.icon, IconSource::Name { name, .. } if name == "network-vpn"));
        assert_eq!(
            tray_item
                .tooltip
                .as_ref()
                .map(|tip| tip.description.as_str()),
            Some("VPN on")
        );
        assert!(tray_item.wants_menu());
        assert_eq!(
            tray_item.menu.as_ref().map(|(path, _)| path.as_str()),
            Some("/MenuBar")
        );

        // Active, it shows its own icon; with no name to find, its pixels.
        let active = StatusNotifierItem {
            status: system_tray::item::Status::Active,
            ..item
        };
        let tray_item = TrayItem::new("org.item", &active, None, None, 24);
        assert!(matches!(&tray_item.icon, IconSource::Name { name, .. } if name == "network"));
        let tray_item = TrayItem::new(
            "org.item",
            &StatusNotifierItem {
                icon_name: None,
                icon_pixmap: Some(vec![IconPixmap {
                    width: 2,
                    height: 2,
                    pixels: [0xff, 0x01, 0x02, 0x03].repeat(4),
                }]),
                ..active
            },
            None,
            None,
            24,
        );
        assert!(matches!(tray_item.icon, IconSource::Pixels(_)));
    }
}
