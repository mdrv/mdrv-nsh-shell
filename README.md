# mdrv-nsh-shell

A touch-friendly bar and shell services for Wayland/Hyprland, written in
Rust on [Native Shell](https://github.com/mdrv/nsh) (the `linux+android`
branch, which carries the layer shell support the bar's windows need).
It replaces a QuickShell bar.

Rust only: no TSX. Every service is a crate of its own, shaped like an
nshm module (`crates/`), and the bar is an app that uses them.

| Crate          | What it does                                                                                                   |
| -------------- | -------------------------------------------------------------------------------------------------------------- |
| `nsh-hyprland` | Hyprland's two sockets: workspaces, windows and monitors as signals, the event stream, requests and dispatchers |
| `bar`          | the strip itself: a layer-shell window at the screen's bottom edge per monitor, with the workspaces, the active window's title and a clock; hides on `super+b`, `mdrv-bar toggle` or a press on the sliver it leaves behind |

| `nsh-service`  | what the service modules share: a channel from a thread of its own to the engine thread, a stop flag, a backoff |

Planned: `nsh-upower`, `nsh-tray`, and `nsh-osk`.

| `nsh-mpris`    | the session bus's media players as signals (the players, the active one, play/pause, next, previous, seek) |

## Layout

```
crates/nsh-hyprland/   the Hyprland module (pure std: ipc, tracker) + its nsh face
crates/nsh-mpris/      the MPRIS module (a zbus listener thread, a pure tracker) + its nsh face
crates/nsh-service/    the channel, stop flag and backoff the modules share
bar/                   the bar app (nsh Rust app: layer-shell strip + modules)
```

## Building

The workspace expects the nsh fork next to it (`../nsh/crates/...`, see
`Cargo.toml`): the `nsh` that runs an app must be built from that
checkout, or the app and its host would link two `nsh-core`s.

```sh
cargo test -p nsh-hyprland -p nsh-mpris --features nsh-mpris/testing
cargo run -p mdrv-bar        # from bar/, `nsh run` builds the real host
```
