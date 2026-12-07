# mdrv-nsh-shell

> [!CAUTION]
> **Personal setup, not for general use.**
> A Wayland bar built for my own machines (a Hyprland laptop and an
> aarch64 tablet) on my [nsh fork](https://github.com/mdrv/nsh), heavily
> LLM-assisted and verified only against my own setup. No support, no
> stability guarantee, no release schedule. If you're not me, you'll have
> a far better time with [Waybar](https://github.com/Alexays/Waybar),
> [ironbar](https://github.com/JakeStanger/ironbar) or
> [ashell](https://github.com/MalpenZibo/ashell).

A touch-friendly bar and shell services for Wayland/Hyprland, written in
Rust on my [nsh fork](https://github.com/mdrv/nsh) (the `linux+android`
branch, which carries the layer shell support the bar's windows need).

Rust only: no TSX. Every service is a crate of its own, shaped like an
nsh module (`crates/`), and the bar is an app that uses them.

![The strip and the on-screen keyboard](assets/screenshot.png)

| Crate        | What it does                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                              |
| ------------ | ----------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------------- |
| nsh-hyprland | Hyprland's two sockets: workspaces, windows and monitors as signals, the event stream, requests and dispatchers                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| nsh-mpris    | the session bus's media players as signals (the players, the active one, play/pause, next, previous, seek)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                |
| nsh-upower   | the system bus's power daemon as signals: the battery a bar shows (percent, state, time left), the lid, whether the machine runs on a battery                                                                                                                                                                                                                                                                                                                                                                                                                                                                                             |
| nsh-tray     | the system tray as signals: the items in the order they came, each with the icon to show and its menu, and the calls back (activate, a line of the menu)                                                                                                                                                                                                                                                                                                                                                                                                                                                                                  |
| nsh-osk      | the on-screen keyboard: a QWERTY layout of two pages as data, an XKB keymap compiled from it, the compositor's virtual keyboard on a thread of its own, and a hand that turns touches into key events (shift latch, backspace repeat)                                                                                                                                                                                                                                                                                                                                                                                                     |
| nsh-audio    | the machine's sinks as signals (the default sink, each sink's volume and mute), read through `pactl` and followed on its event stream, and the calls back (a sink's volume, its mute, the default sink)                                                                                                                                                                                                                                                                                                                                                                                                                                   |
| nsh-service  | what the service modules share: a channel from a thread of its own to the engine thread, a stop flag, a backoff                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                                           |
| nsh-dbus     | what the D-Bus modules share: connecting, reading properties, following `PropertiesChanged`, a listener thread that reconnects; and logind's power words (power off, reboot, suspend)                                                                                                                                                                                                                                                                                                                                                                                                                                                     |
| bar          | the strip: a layer-shell window at the bottom edge of each screen, with the workspaces, the active player's track, the window title, the tray (its items, and their menus in a window of their own), the battery and a clock, and a button for each end: it hides itself, it shows the keyboard, it shows the emoji picker, it shows the control card (the screen's brightness, the sinks' volume, and the power words, each asking again before it goes through); `mdrv-bar toggle` or `super+b` hide it, `mdrv-bar menu` opens a tray menu, `mdrv-bar osk` shows the keyboard, `mdrv-bar emoji` the picker, `mdrv-bar control` the card |

## Layout

```
crates/nsh-hyprland/   the Hyprland module (pure std: ipc, tracker) + its nsh face
crates/nsh-mpris/      the MPRIS module (a listener thread, a pure tracker) + its nsh face
crates/nsh-upower/     the UPower module (a listener thread, a pure tracker) + its nsh face
crates/nsh-service/    the channel, stop flag and backoff the modules share
crates/nsh-dbus/       the D-Bus plumbing the bus modules share, and logind's power words
crates/nsh-tray/       the tray module (a listener thread on the `system-tray` client) + its nsh face
crates/nsh-osk/        the keyboard module (layout, keymap, input hand, the virtual keyboard's thread) + its testing wire
crates/nsh-audio/      the audio module (a listener thread on `pactl subscribe`, a pure decoder of `pactl`'s JSON) + its testing face
bar/                   the bar app (nsh Rust app: layer-shell strip, its modules, the windows of the keyboard, the picker and the control card)
```

## Using it

The bar is its own client: the binary runs the strip, and the same binary
sent a word drives it, so a compositor key binding can.

| Word                                     | What the bar does                                                   |
| ---------------------------------------- | ------------------------------------------------------------------- |
| `toggle`, `show`, `hide`                 | the strip's visibility                                              |
| `osk`                                    | the on-screen keyboard, shown or hidden                             |
| `emoji`                                  | the emoji picker of the first screen, shown or hidden               |
| `control`                                | the control card of the first screen, shown or hidden               |
| `menu`                                   | the menu of the tray's first item that has one, opened or closed    |
| `top`, `bottom`, `left`, `right`, `flip` | the strip's edge: a named one, or the one across from where it lies |
| `reload`                                 | the configuration file, read again and applied                      |

The control card holds the screen's brightness, a row for each sink (its
slider, its mute; a press on the sink's name makes it the default one)
and the power words: suspend, reboot and power off. A power word asks again
first — a card over the card, with its question and two answers — unless
the configuration says otherwise; an ask left waiting is taken back after
ten seconds. The picker keeps what was picked lately (`recents.json`, next
to the configuration), so the next pick is one tap away.

A bind reaches the words from the compositor:

```lua
-- ~/.config/hypr/hyprland.lua
local mainMod = 'SUPER'

hl.bind(mainMod .. ' + B', hl.dsp.exec_cmd('mdrv-bar osk'))
hl.bind(mainMod .. ' + SHIFT + B', hl.dsp.exec_cmd('mdrv-bar emoji'))
hl.bind(mainMod .. ' + C', hl.dsp.exec_cmd('mdrv-bar control'))
```

## The launcher

`mdrv-launch` is the run box a compositor bind opens: one layer window in
a corner (the bottom right), the applications as text, the compositor's
windows by name, and the menus of its own settings file — a wallpaper
walker's list with a preview of the held row's picture, for one. The
same binary runs it and drives it:

| Word              | What the launcher does                         |
| ----------------- | ---------------------------------------------- |
| `toggle [source]` | open the launcher, or close it when it is open |
| `show [source]`   | open it                                        |
| `hide`            | close it                                       |
| `reload`          | read the settings file again                   |
| `check`           | check the settings file                        |
| `dmenu [-p word]` | choose a line of the standard input, the pick printed |

A source is named bare: `mdrv-launch toggle windows`, `mdrv-launch toggle
wallpaper` for a menu of the settings. A pipe makes a dmenu of the box:
`list | mdrv-launch dmenu` shows the pipe's lines as rows, and the
picked one comes back to the pipe word for word — nothing at all and a
failing status when the box is put away without a pick (`-p` names the
prompt over the lines). While it is open the keyboard is
its own: type to filter, Up and Down walk the list (the box shows a
window of rows that rolls along), Enter runs, and Ctrl+Enter, Shift+Enter,
Alt+Enter and Tab run what the settings carry for them. The keys beyond
Enter, the rows' previews, the menus' rows and the colors are all the
settings file's (`~/.config/mdrv-launch/config.ts`), and its full
reference is `MDRV.md`.

Its settings are typed: beside the file the launcher keeps its TypeScript
schema (`mdrv-launch.d.ts` and a `tsconfig.json` that reads it,
rewritten whenever they differ from the binary's own rules). Wrap the
file in `defineConfig` and an editor checks every key and shape as it is
typed; `mdrv-launch check` applies the launcher's own rules and, when
`tsc` is installed, the TypeScript's too. The launcher itself never
reads types — its refusals at load stand as always.

## Configuring

The settings are TypeScript at `~/.config/mdrv-bar/config.ts`, authored by
hand. The bar reads the file when it starts and watches it while it runs;
`mdrv-bar reload` reads it either way. A file that does not compile, that
throws, or that names a setting that is not one is refused whole: the bar
keeps its settings and says why in its log.

| Setting            | Default  | What it is                                                                   |
| ------------------ | -------- | ---------------------------------------------------------------------------- |
| `position`         | `bottom` | the screen edge the strip lies on: `bottom`, `top`, `left` or `right`        |
| `opacity.bar`      | `0.72`   | how much of the strip's color covers the desktop: 0 is see-through, 1 solid  |
| `opacity.keyboard` | `1.0`    | the same for the keyboard's surface                                          |
| `locale`           | `en`     | the language the day and the month are named in: `en` or `id`                |
| `watch`            | `true`   | whether a change of the file applies while the bar runs                      |
| `power.confirm`    | `true`   | whether a power word asks again before it goes through; `false` acts at once |
| `colors`           | —        | the roles the strip paints with, as CSS colors: `bar`, `surface`, `text`, `muted`, `separator`, `hover`, `active`, `selected`, `urgent`, `focus`, `key`, `key_action`, `border`, `critical`, `warning`, `charging`; a role not named keeps its own |
| `modules`          | all      | the modules the strip shows, in order, edge to edge; a module not named does not show |

```ts
// ~/.config/mdrv-bar/config.ts
export default defineConfig({
	position: 'bottom',
	opacity: { bar: 0.72, keyboard: 1.0 },
	locale: 'en',
	watch: true,
	power: { confirm: true },
	modules: ['workspaces', 'tray', 'clock'], // the rest stays off
	colors: { selected: '#64727d' }, // the roles not named keep theirs
})
```

The colors are one word each: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`,
the same in both appearances.

The bar keeps its TypeScript schema beside the file — `mdrv-bar.d.ts`
and a `tsconfig.json`, rewritten when they differ from the running
binary's rules — so an editor checks the settings' shape as they are
typed; the `defineConfig` wrap is a global that is nothing at all, seen
through so the editor has something to hold on to. `mdrv-bar check`
applies the bar's rules on the file and, when `tsc` is installed, the
types.

## Building

The workspace expects the nsh fork next to it (`../nsh/crates/...`, see
`Cargo.toml`): the `nsh` that runs an app must be built from that
checkout, or the app and its host would link two `nsh-core`s. CI and
the releases build against the commit `nsh.rev` names; move the file
when the fork moves.

```sh
just check                   # the format, as CI reads it
just test                    # clippy, then every test
cargo run -p mdrv-bar        # from bar/, `nsh run` builds the real host

# A player on the session bus, to try the strip's media button by hand
# (`playerctl -p fake play-pause`):
cargo run -p nsh-mpris --features testing --example fake-player -- fake
```

Every command is a recipe in the `justfile` (`just` lists them), and
`scripts/fmt.sh` and `scripts/test.sh` are what CI
(`.github/workflows/ci.yml`) runs too, on an Ubuntu runner: a hook, a
person and a workflow never drift apart. The tests need no display. CI
also builds the release binary. A push of a `v*` tag builds the release
for both architectures and publishes it (`.github/workflows/release.yml`).

`prek install` in a clone puts the hooks in place: `just check` at every
commit, `just gate` at every push. A clone without it commits without
them.

A release walks the same door: `just bump X.Y.Z` says the version in
every place the repo keeps one and commits it, `just tag` marks that
commit with an annotated tag, and `git push origin main --follow-tags`
sends both. The tag's workflow (`release.yml`) runs a gate job before
it builds anything: a tag pushed alone starts no hook.

## Installing

On Arch and Arch Linux ARM, a personal pacman repo carries it:

```ini
# /etc/pacman.conf
[mdrv]
SigLevel = Optional TrustAll
Server = https://mdrv.github.io/alarm/$arch
```

```sh
sudo pacman -Syu mdrv-bar
```

Without the repo, a release is two archives, one per architecture
(`x86_64`, `aarch64`), each with a checksum. A machine installs the bar
from the latest one without building it:

```sh
arch=$(uname -m)   # x86_64 or aarch64
cd "$(mktemp -d)"
curl -fLO "https://github.com/mdrv/mdrv-nsh-shell/releases/latest/download/mdrv-bar-linux-$arch.tar.zst"
curl -fLO "https://github.com/mdrv/mdrv-nsh-shell/releases/latest/download/mdrv-bar-linux-$arch.tar.zst.sha256"
sha256sum -c "mdrv-bar-linux-$arch.tar.zst.sha256"
mkdir -p ~/.local/bin
tar -xf "mdrv-bar-linux-$arch.tar.zst" -C ~/.local/bin mdrv-bar
```

The binary links GTK4 and gtk4-layer-shell, and draws the strip's icons
with JetBrainsMono Nerd Font; without the font the glyphs fall back to
boxes. The layer shell is packaged nearly everywhere:

| Where                             | Package                                                                             |
| --------------------------------- | ----------------------------------------------------------------------------------- |
| Arch, Arch Linux ARM              | `gtk4-layer-shell` (extra)                                                          |
| Debian 13, Ubuntu 25.04 and newer | `libgtk4-layer-shell0`                                                              |
| Fedora, Alpine edge               | `gtk4-layer-shell`                                                                  |
| Ubuntu 24.04                      | none packaged: build v1.3.0 from source (CI's `linux-deps` action has the commands) |

At run time the strip reads the machine through what is on it: `pactl`
for the sinks (without it the control card has no sink rows),
`brightnessctl` for the backlight, and logind over the system bus for the
power words. Hyprland answers the workspaces and the window's title; the
bar runs without them, thinner.

The session starts it once, guarded against a second copy:

```lua
-- ~/.config/hypr/hyprland.lua
hl.on('hyprland.start', function()
	hl.exec_cmd('flock -n /tmp/mdrv-bar.lock mdrv-bar')
end)
```

## License

Apache-2.0 (`LICENSE`), as nsh. The fork the workspace links is
[`mdrv/nsh`](https://github.com/mdrv/nsh), branch `linux+android`; a
release says which commit of it it was built against.
