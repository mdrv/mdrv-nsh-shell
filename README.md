# mdrv-nsh-shell

A touch-friendly bar and shell services for Wayland/Hyprland, written in
Rust on [Native Shell](https://github.com/mdrv/nsh) (the `linux+android`
branch, which carries the layer shell support the bar's windows need).
It replaces a QuickShell bar.

Rust only: no TSX. Every service is a crate of its own, shaped like an
nshm module (`crates/`), and the bar is an app that uses them.

| Crate        | What it does                                                                                                                                                                                                                                                                                             |
| ------------ | -------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| nsh-hyprland | Hyprland's two sockets: workspaces, windows and monitors as signals, the event stream, requests and dispatchers                                                                                                                                                                                          |
| nsh-mpris    | the session bus's media players as signals (the players, the active one, play/pause, next, previous, seek)                                                                                                                                                                                               |
| nsh-upower   | the system bus's power daemon as signals: the battery a bar shows (percent, state, time left), the lid, whether the machine runs on a battery                                                                                                                                                            |
| nsh-tray     | the system tray as signals: the items in the order they came, each with the icon to show and its menu, and the calls back (activate, a line of the menu)                                                                                                                                                 |
| nsh-osk      | the on-screen keyboard: a QWERTY layout of two pages as data, an XKB keymap compiled from it, the compositor's virtual keyboard on a thread of its own, and a hand that turns touches into key events (shift latch, backspace repeat)                                                                    |
| nsh-service  | what the service modules share: a channel from a thread of its own to the engine thread, a stop flag, a backoff                                                                                                                                                                                          |
| nsh-dbus     | what the D-Bus modules share: connecting, reading properties, following `PropertiesChanged`, a listener thread that reconnects                                                                                                                                                                           |
| bar          | the strip: a layer-shell window at the bottom edge of each screen, with the workspaces, the active player's track, the window title, the tray (its items, and their menus in a window of their own), the battery and a clock, and a button for each end: it hides itself, it shows the keyboard; `mdrv-bar toggle` or `super+b` hide it, `mdrv-bar menu` opens a tray menu, `mdrv-bar osk` shows the keyboard |

## Layout

```
crates/nsh-hyprland/   the Hyprland module (pure std: ipc, tracker) + its nsh face
crates/nsh-mpris/      the MPRIS module (a listener thread, a pure tracker) + its nsh face
crates/nsh-upower/     the UPower module (a listener thread, a pure tracker) + its nsh face
crates/nsh-service/    the channel, stop flag and backoff the modules share
crates/nsh-dbus/       the D-Bus plumbing the bus modules share
crates/nsh-tray/       the tray module (a listener thread on the `system-tray` client) + its nsh face
crates/nsh-osk/        the keyboard module (layout, keymap, input hand, the virtual keyboard's thread) + its testing wire
bar/                   the bar app (nsh Rust app: layer-shell strip, its modules, the keyboard's window)
```

## Building

The workspace expects the nsh fork next to it (`../nsh/crates/...`, see
`Cargo.toml`): the `nsh` that runs an app must be built from that
checkout, or the app and its host would link two `nsh-core`s.

```sh
cargo test --workspace --features mdrv-bar/testing,nsh-mpris/testing,nsh-osk/testing,nsh-upower/testing,nsh-tray/testing
cargo run -p mdrv-bar        # from bar/, `nsh run` builds the real host

# A player on the session bus, to try the strip's media button by hand
# (`playerctl -p fake play-pause`):
cargo run -p nsh-mpris --features testing --example fake-player -- fake
```
