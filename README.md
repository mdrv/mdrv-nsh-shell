# mdrv-nsh-shell

A touch-friendly bar and shell services for Wayland/Hyprland, written in
Rust on [Native Shell](https://github.com/mdrv/nsh) (the `linux+android`
branch, which carries the layer shell support the bar's windows need).
It replaces a QuickShell bar.

Rust only: no TSX. Every service is a crate of its own, shaped like an
nshm module (`crates/`), and the bar is an app that uses them.

| Crate          | What it does                                                                                                    |
| -------------- | --------------------------------------------------------------------------------------------------------------- |
| `nsh-hyprland` | Hyprland's two sockets: workspaces, windows and monitors as signals, the event stream, requests and dispatchers |

Planned: `nsh-mpris`, `nsh-upower`, `nsh-tray`, `nsh-osk`, and `bar`.

## Layout

```
crates/nsh-hyprland/   the Hyprland module (pure std: ipc, tracker) + its nsh face
```

## Building

The workspace expects the nsh fork next to it (`../nsh/crates/...`, see
`Cargo.toml`): the `nsh` that runs an app must be built from that
checkout, or the app and its host would link two `nsh-core`s.

```sh
cargo test -p nsh-hyprland
```
