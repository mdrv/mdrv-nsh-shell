# mdrv-nsh-shell: notes on the fork it sits on

This repo is the consumer side of the [nsh fork](https://github.com/mdrv/nsh)
(see its `MDRV.md` for the fork's own story: what is patched against
upstream, the sync history, the branch policy). The bar links the fork's
`linux+android` branch by path deps (`../nsh/crates/...`); CI and the
releases check the fork out at the commit `nsh.rev` names — what is
tested is what a release builds. And it does not
merely prefer the fork — several of its behaviors do not exist upstream.
This file records which, so the next upstream merge knows what to re-verify
on the device beyond the tests.

## Fork behaviors the bar depends on

- **The layer-shell strip.** The bar's windows are layer surfaces anchored
  to the screen's edges, sized by the compositor, with the exclusive zone
  ignored so a strip at an edge moves no window. The fork carries the layer
  shell support; upstream has none.

- **Cross-window anchors** (nsh `b292e0667`). A card can anchor to an
  element of _another_ window. The bar opens its popup cards — the tray
  menus, the keyboard's date-format cards, the clock's card — in
  full-screen panel windows of their own and anchors each card to its
  trigger in the strip or keyboard window; an origin the compositor cannot
  answer falls back in-window. Without the patch the cards would belong to
  the window that made them (the date cards would flip, the tray menus
  would shrink the strip's layout).

- **Hover without a motion** (nsh `b29796f45`) and **the hover cleared on
  leaving** (nsh `79e238bcc`). The keyboard's keys, the picker's cells and
  the strip's buttons wash under a pointer that enters the window without
  a motion to follow (a warp, a tablet's first contact) and un-wash when
  it leaves — at the GTK crossing controllers, not the legacy ones. The
  tooltips on the strip's toggles and the power row wait on the same
  hover: a view is hovered only when its own classes or listeners say it
  is hoverable, so each of these carries a wash that listens for itself
  (a builder's `.hover()` refinement alone is never heard). Without the
  patches a hover works once and then never again.

- **The keyboard's wayland backend** (`crates/nsh-osk`) is a fork crate,
  not a patch: the compositor's virtual keyboard, a keymap compiled from
  the layout and grown for characters it misses (with the device
  recreated when a grown map is not announced back, and the map rebuilt
  around what the hand has been asking for when it outgrows its codes),
  and the seat's input method as a second way to hand text over when the
  compositor offers one.

## When the fork moves

`git -C /g/nsh merge upstream/main`, then before trusting the bar again:
`cargo test --workspace --features mdrv-bar/testing,nsh-mpris/testing,nsh-osk/testing,nsh-upower/testing,nsh-tray/testing,nsh-audio/testing`
headless, and on the device — the strip at its edge under windows, a tray
menu and the date cards anchored to their triggers, a key washed by a
pointer that enters without a motion and cleared when it leaves, a pick
of an emoji the keymap had never grown, a strip toggle's tooltip after
its delay, a slider of the control card dragged (the brightness, a sink),
a sink made the default by a press on its name, and a power word's
confirm card — its question, its take-back, and the ask taken back by
itself after ten seconds.

The bar's headless tests hold the shapes (the title's cut at the middle
half, the picker's grid, the formats' flick directions, the
configuration's settings and what it refuses); the hover and the anchors
are device checks — their platform side has no headless test — and so are
the control card's sliders and its confirm card.

The sync of 2026-12-04 (upstream's v0.8.1 line) left three rules for
the next one. Run the fork's tests as its CI does, or the environment
fails them: a `TMPDIR` outside every Cargo workspace, `nsh-engine`'s
with `--features websocket`, the Linux platform's with no display
(`env -u WAYLAND_DISPLAY -u DISPLAY`; there is no `xvfb-run` here). A
warped pointer proves a hover that enters and one that leaves, nothing
between: on this Hyprland session its motion reaches a client only
when it changes surface, so a hover moving within the keyboard or the
strip takes the hand. And since upstream's #3985 a strip tooltip is
drawn past the strip, in a popup of its own: above a bottom strip, over
the window beneath.

## House rules

- The bar is its own client: `mdrv-bar toggle|osk|emoji|control|menu|reload`
  from `target/debug/`. `super+b` and `super+shift+b` reach these through
  Hyprland's binds (`~/.config/hypr/hyprland.lua`).
- The bar's config is TypeScript at `~/.config/mdrv-bar/config.ts`,
  authored by hand, run by the engine; its settings are the README's
  table, and the picker's `recents.json` sits next to it.
- Relaunching the bar by hand kills the old one first; logs go under
  `target/logs/<name>.log`. A probe or a test app must be killed before
  the user touches the keyboard again.
- An image read from disk (the workspace card's theme icons) needs a
  `capabilities.fs.read` root that holds the file, and `Capabilities::all()`
  grants none: without a root the load only warns (`js: … not granted`)
  and the element paints nothing. `bar/src/main.rs` grants the XDG icon
  directories; `bar/nsh.json` declares the same roots for a manifest run.
- One door: every command is a recipe in the `justfile`, and
  `scripts/fmt.sh`, `scripts/test.sh` are what CI runs too, so a hook, a
  person and a workflow never drift apart. `prek.toml` only calls recipes
  (`just check` at a commit, `just gate` at a push). A release is the
  same door: `just bump X.Y.Z`, `just tag`, then `git push origin main
  --follow-tags`, the tag's workflow running a gate job — a tag pushed
  alone starts no hook. Never `cargo fmt --all` here: it reaches the fork's crates through the path dependencies.

## The launcher (`launch/`)

The same repo also carries `mdrv-launch`, a text-only run box standing in
for tofi: `mdrv-launch` runs the daemon, `mdrv-launch toggle|show|hide|reload`
is the IPC a compositor bind sends (the socket is `mdrv-launch.sock` in the
runtime directory). A pipe makes a dmenu of the box too:
`some-list | mdrv-launch dmenu [-p prompt]` shows the lines of the
standard input as rows, and the picked line comes back to the pipe word
for word — nothing runs on a pick, the deed is the asker's. A dismissal
(Escape, the closing moment, another source shown) answers nothing and
fails the command; `dmenu` is the launcher's own source, and no menu of
the settings may take its name. One layer window in a configurable corner (bottom
right by default), keyboard exclusive while open, closed by Escape, by
the bind, and after `close_after` seconds without typing or moving. Its settings
live at `~/.config/mdrv-launch/config.ts` — prompt, font and colors,
the corner, the typed line's caret, the `windows` prompt, and the
`menus` — watched like the bar's. Beside them the launcher keeps its
TypeScript schema (`mdrv-launch.d.ts` and a `tsconfig.json` that
reads it), rewritten whenever they differ from its own: an editor
typing the file walks with the launcher's rules, the settings wrapped
in `defineConfig` to be checked — a wrapper the launcher itself sees
through. The launcher never reads types: its own rules still refuse
an unknown key or a wrong shape at load. `mdrv-launch check` applies
those rules and, when `tsc` is installed, the TypeScript's too,
saying what each finds.

The settings' tongue: TypeScript by syntax, QuickJS by execution —
nsh's compiler strips the types and the daemon's embedded engine runs
it, the engine the bar's config rides. The file may compute its
values; what it may not do is reach the machine. Bun is a runtime one
installs, not an engine one embeds, so it stays outside the daemon —
and is welcome there, like nu or python, as any other interpreter: a
hand's scripting (a wallpaper walker, a device list) stays a script of
its own, and the settings only aim it, `list` naming the command whose
lines fill a menu and `run` the line a choice becomes.

The box lists more than the applications. Its sources — `apps` by
default, `windows` when the compositor's socket was found, and every
`menus.<name>` of the settings — share one shape: a prompt, rows of
label, detail and keywords, and a deed. `toggle` and `show` may name
one (`mdrv-launch toggle windows`); `/` typed in the box lists them
all; Backspace on an empty line puts the box away. Every word of a
query must be found — a prefix outranks a word's start, that a
substring, that letters in order — and the search reads the label, the
detail and the keywords alike. The windows source lists the mapped
clients by their focus history, the held row starting on the second
(the window that has focus needs no moving), and Enter sends
`focuswindow address:…` — on the user's Lua compositor,
`hl.dsp.focus({ window = … })`. A menu's `rows` carry their own
command — written in the file, or a function of them the box asks at
every open, the settings computing but never reaching out; a `list`
menu runs its command on every open (three seconds to answer), reads
`label<TAB>payload<TAB>preview` lines, and its `run` template's
`{label}` and `{payload}` are quoted whole, one shell word each — or
a `run`, any of the keys beyond Enter's own, may instead be a function
of the row's words, `({ label, payload, shown }) => …`, called when
the key is pressed with the file read again first: `shown` is the
row's third field, or the payload's when it names none, and each word
arrives quoted whole. What the function throws, or anything it
answers that is not a line, leaves the box open and the reason in the
log. The third field — the
third field, when there, is the picture the preview window shows — a
thumbnail, when the payload is too big to load whole. Beyond Enter a
listed row takes `ctrl_run`, `shift_run`, `alt_run` and `tab_run`, a
written row its own `ctrl`, `shift`, `alt` and `tab` — a key without
a line does nothing, and the box stays. A key the menu's `keep_open`
names — `enter`, `ctrl`, `shift`, `alt`, `tab` — runs its line and
leaves the box open, the closing moment re-armed. While the keys
hold a row that shows something — a menu's picture, an entry's or a
window's theme icon — it draws in a window of its own right above the
box, the box's size (below it on a top corner); `preview: false` puts
it away, a menu
asks with `preview: true`, and the pictures a menu shows are read only
from the directories `preview_roots` names, a grant taken when the
launcher starts.

Two facts the next change should not relearn: closing the box quits
Linux apps by default, so the root sets `QuitMode::Explicit` — the
daemon must outlive its window; a `.desktop` INI's header wins
over the action groups under it (an action group must not shadow the
header), while `NoDisplay`, `Hidden` and a non-`Application` type
lose; and the daemon holds its `/tmp/mdrv-launch.lock` itself,
through a std (close-on-exec) file — a `flock` wrapper's lock would
be inherited by every app the launcher starts, and one of them
keeping it locked the daemon out forever.

Two more of the same sort: a bare text never shrinks — its least width
is its content's, whatever `min_w` says — so a long label sits in a
view that shrinks for it, the words ending in an ellipsis while the
detail beside them keeps its room; and the window's content is mounted
once, so anything that must follow a signal — the prompt, the seen
words, the list — reads it inside a `dynamic` of its own.

A task of the engine's spawned under a listener whose box closes in
the same turn is taken before its first poll — the window kept its
place — so the focus's dispatch goes on a thread of its own
(`focus_window_detached`); and a submit's turn takes the entry's
keyboard focus with it, so `enter` — every open, every change of
source — points the field again.

The corner rules: a low corner packs the whole stack — list, then the
typed line — against the window's bottom edge and the keys' first hold
sits on that window's last row; `selected` indexes the whole scan,
over a window of `max_rows` rows that rolls along as the keys move,
so what the highlight names is what Enter launches. And the typed words are drawn twice: a GTK entry
knows no text shadow (the platform input quietly ignores
`textShadow`), so the field's own words go unseen and a shadowed copy
in the row's flow speaks in their place — the prompt rides just
before it, the words end at the corner's edge, and the field lies
over the row with its caret at their end.
