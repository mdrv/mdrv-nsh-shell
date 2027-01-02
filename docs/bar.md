---
title: The bar
description: "mdrv-nsh-shell: a touch-friendly Wayland bar and shell services for Hyprland, written in Rust on the mdrv/nsh fork — the strip, its modules, the keyboard, the picker, the control card and the launcher."
order: 10
group: consumers
---

# The bar

[mdrv-nsh-shell](https://github.com/mdrv/mdrv-nsh-shell) is mdrv's
Wayland shell: a touch-friendly bar strip and its windows, plus the
launcher, for a Hyprland laptop and an aarch64 tablet. Rust only, no
TSX; every service is a crate of its own, shaped like an nsh module.
It builds on the [engine fork](./index.md) — the layer shell,
`WindowExclusiveZone::Ignore`, the cross-window overlay anchor and the
hover-on-enter patches are what the bar's windows need.

> [!CAUTION]
> Personal setup, not for general use: no support, no stability
> guarantee. If you are not mdrv, look at
> [Waybar](https://github.com/Alexays/Waybar),
> [ironbar](https://github.com/JakeStanger/ironbar) or
> [ashell](https://github.com/MalpenZibo/ashell).

## The strip

A layer-shell window at the bottom edge of each screen (`screenAnchor:
fullBottom`, `exclusiveZone: ignore` — the strip keeps no room and
moves for no window's room). Its modules, edge to edge:

| Module          | What it shows                                                                 |
| --------------- | ----------------------------------------------------------------------------- |
| `workspaces`    | Hyprland's workspaces; the current one marked, urgent ones flagged            |
| `media`         | the active MPRIS player's track                                               |
| `active_window` | the focused window's title                                                    |
| `tray`          | the system tray's items; a press opens the item's menu in a window of its own |
| `battery`       | percent, state, time left; color roles for warning, critical and charging     |
| `system`        | the machine's vitals                                                          |
| `clock`         | the time; its date card opens above the strip, anchored across windows        |
| `keyboard`      | a button for the on-screen keyboard                                           |

A button at each end hides the strip, shows the keyboard, shows the
emoji picker and shows the control card. The settings name the modules
and their order ([Configuring](./bar-settings.md)).

## The windows

- **The on-screen keyboard** — a QWERTY layout of two pages over the
  compositor's virtual keyboard; a hand turns touches into key events
  (shift latch, backspace repeat). Its ring follows focus.
- **The emoji picker** — its recents kept in `recents.json` beside the
  configuration; a pick is typed through the keyboard's wire into the
  window that holds the focus, and joins the recents.
- **The control card** — the screen's brightness, a row for each sink
  (its slider, its mute; a press on the sink's name makes it the
  default sink) and the power words: suspend, reboot, power off. The
  sliders answer a tap — the value lands where you tapped — and a drag
  rides from there. A power word asks again first, in a card over the
  card, unless `power.confirm` is false; an ask left waiting takes
  itself back after ten seconds.

## The launcher

`mdrv-launch` is the run box a compositor bind opens: one layer window
in a corner, the applications as text, the compositor's windows by
name, and the menus of its own settings file — a wallpaper walker's
list with a preview of the held row's picture, for one. Type to
filter, Up and Down walk the list, Enter runs; Ctrl+Enter, Shift+Enter,
Alt+Enter and Tab run what the settings carry for them. Piped input
makes it a dmenu:

```sh
list | mdrv-launch dmenu          # the pick comes back word for word
mdrv-launch toggle wallpaper      # a menu of the settings
```

## Driving it

The binaries run their windows and, sent a word, drive them — a
compositor key binding reaches both:

| Word                                     | What the bar does                                                   |
| ---------------------------------------- | ------------------------------------------------------------------- |
| `toggle`, `show`, `hide`                 | the strip's visibility                                              |
| `osk`                                    | the keyboard, shown or hidden                                       |
| `emoji`                                  | the emoji picker of the first screen, shown or hidden               |
| `control`                                | the control card of the first screen, shown or hidden               |
| `menu`                                   | the menu of the tray's first item that has one, opened or closed    |
| `top`, `bottom`, `left`, `right`, `flip` | the strip's edge: a named one, or the one across from where it lies |
| `reload`                                 | the configuration, read again and applied                           |

| Word                     | What the launcher does                  |
| ------------------------ | --------------------------------------- |
| `toggle [source]`        | open it, or close it when it is open    |
| `show [source]` / `hide` | open / close it                         |
| `reload`, `check`        | the settings file, read again / checked |
| `dmenu [-p word]`        | choose a line of the standard input     |

```lua
-- ~/.config/hypr/hyprland.lua
hl.bind('SUPER + B', hl.dsp.exec_cmd('mdrv-bar osk'))
hl.bind('SUPER + SHIFT + B', hl.dsp.exec_cmd('mdrv-bar emoji'))
hl.bind('SUPER + C', hl.dsp.exec_cmd('mdrv-bar control'))
```

The session starts the bar once, guarded against a second copy:

```lua
hl.on('hyprland.start', function()
	hl.exec_cmd('flock -n /tmp/mdrv-bar.lock mdrv-bar')
end)
```

## The services

`crates/` holds the bar's modules as crates of their own:
`nsh-hyprland` (the two sockets), `nsh-mpris` (media players),
`nsh-upower` (the power daemon), `nsh-tray` (the system tray),
`nsh-osk` (the keyboard), `nsh-audio` (sinks through `pactl`),
`nsh-dbus` (bus plumbing and logind's power words) and `nsh-service`
(the thread channel, stop flag and backoff they share).

## Installing

On Arch and Arch Linux ARM, the personal pacman repo:

```ini
# /etc/pacman.conf
[mdrv]
SigLevel = Optional TrustAll
Server = https://mdrv.github.io/alarm/$arch
```

```sh
sudo pacman -Syu mdrv-bar
```

Anywhere else, a release is two archives with checksums:

```sh
arch=$(uname -m)   # x86_64 or aarch64
cd "$(mktemp -d)"
curl -fLO "https://github.com/mdrv/mdrv-nsh-shell/releases/latest/download/mdrv-bar-linux-$arch.tar.zst"
curl -fLO "https://github.com/mdrv/mdrv-nsh-shell/releases/latest/download/mdrv-bar-linux-$arch.tar.zst.sha256"
sha256sum -c "mdrv-bar-linux-$arch.tar.zst.sha256"
mkdir -p ~/.local/bin
tar -xf "mdrv-bar-linux-$arch.tar.zst" -C ~/.local/bin mdrv-bar
```

The binary links GTK4 and `gtk4-layer-shell`, draws the strip's icons
with JetBrainsMono Nerd Font, and reads the machine through what is on
it: `pactl` for the sinks, `brightnessctl` for the backlight, logind
for the power words, Hyprland for workspaces and titles — those last
four optional; the bar runs without them, thinner.
