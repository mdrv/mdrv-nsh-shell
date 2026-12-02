# The bar's design

A strip along the bottom edge of every screen, 36 pt tall, in every
appearance the same dark slate: it sits over whatever is there and must
read over a bright page or a dark one. It keeps no room for itself
(`exclusiveZone: none`), as the QuickShell bar did: windows go under it
and the compositor's gaps keep them clear of it.

## Tokens (`ui/theme.rs`)

| Token                               | Value                             | Use                                      |
| ----------------------------------- | --------------------------------- | ---------------------------------------- |
| `HEIGHT`                            | 36                                | the strip; every control fills it        |
| `TARGET`                            | 44                                | a control's smallest width               |
| `RADIUS`                            | 6                                 | a control's corner, the selection's fill |
| `TEXT`                              | 13                               | labels and titles                        |
| `BAR`                               | `#2b303c` at 72%                  | the strip                                |
| `TEXT` / `MUTED`                    | white at 100 / 67%               | the current thing / information          |
| `SEPARATOR`                         | white at 20%                      | a hairline between groups                |
| `GAP`                              | 6                                 | between an icon and its text             |
| `HOVER` / `ACTIVE`                  | white at 10 / 18%                 | under the pointer / under a press        |
| `SELECTED`                          | `#64727d`                         | the current workspace's fill             |
| `URGENT`                            | `#eb4d4b`                         | a workspace that asks for attention      |
| `WARNING` / `CRITICAL` / `CHARGING` | `#f39c12` / `#e74c3c` / `#26a65b` | battery, with its module                 |
| `SURFACE`                            | `#1a1c20`                         | a panel over the strip (a menu)          |
| `BORDER`                             | white at 15%                      | the panel's edge                         |

## Layout

```
┌──────────────────────────────────────────────────────────────────┐
│ [1 2 3 4] ▮ song - artist      a title           │ ✉ ⚙ │ 42% ▮ 1:30 │ 12:34:56 │ ▾ │
└────────────────────────────────────────────────────────────────────────────────┘
  left: workspaces of this     center: the middle half,   right: the tray, battery,
  monitor, then the media      no touch, an ellipsis     clock, hide
  button
```

The title takes the middle half of the screen so the groups at the ends
can grow without pushing it off center. The left end grows with the
workspaces; the right end with the tray and what comes (memory). Between
the title and the clock, the battery: UPower's display device, hidden
without one, `100%` with a bolt when charging, a filling battery glyph
otherwise and the time left under it; critical under a seventh,
warning under a third, as QuickShell's bar judged it.

## The tray and its menu

The tray group is the items in the order they came, 20 pt icons two
points apart, each in a `BarButton` named by its title. A press on an
item activates it where the press landed (an item that only is a menu
opens that instead); a long press or a right click opens its menu, as
QuickShell's bar did with a right click. An icon is the item's pixels, a
theme's file, or the initial of its name when it has neither.

The menu is its own window: the whole screen, clear, on the overlay
level over the strip, so a press anywhere else closes it, with the panel
above the pressed item (8 pt in from the screen's edges). The panel is
220 pt wide: a row of 32 pt per line with its mark (a check, a dot for a
radio line, a blank otherwise), the label in one line with an ellipsis,
and an arrow on a line with children, which follow it indented 16 pt (a
flyout is still to come). A disabled line sits at 40% and takes no
press. A press tells the item (`Event`, after `AboutToShow` on the root
when the menu opened) and closes the menu. The window opens with the
screen's size because a layer window opened late keeps the size of its
first commit (the sliver below keeps open for the same reason).

## Motion inventory

| Interaction                            | Motion                                                        | Token                      | Reduced motion      |
| -------------------------------------- | ------------------------------------------------------------- | -------------------------- | ------------------- |
| The pointer enters or leaves a control | its wash fades in or out                                      | `INSTANT` 120 ms, ease-out | at once             |
| A press goes down and comes up         | the control sinks to 0.97 and springs back                    | `PRESS` spring             | no movement (nsh's) |
| The current workspace changes          | the selection's fill settles from the old one to the new      | `SETTLE` spring            | jumps               |
| The strip hides                        | it slides down behind the screen's edge, then its window goes | `SLIDE` 240 ms, ease-in    | gone at once        |
| The strip shows                        | its window comes up and the strip slides in from the edge     | `SLIDE` 240 ms, ease-out   | shown at once       |
| The title changes                      | nothing: titles change in bursts while typing or switching    |                            |                     |
| The clock ticks                        | nothing                                                       |                            |                     |
| The tray's menu opens or closes        | nothing yet: the panel is there and gone (a grow from the item is planned) |              |                     |
| A tray item comes or goes              | the group appears or shortens at once                          |                            |                     |

The first placement of the selection is a jump (there is nothing to
settle from), as a window's first frame is.

## States

Hover, press, the keyboard's ring (`FOCUS`, white at 60%), disabled (40%
opacity) and selected (the row's fill, the label in `TEXT`; screen
readers hear "selected") come from `nsh_base`'s button, styled once in
`ui::BarButton`.

## Touch

A finger's target is 44 pt on its smallest side. Every control is the
strip's 36 pt tall and at least 44 wide; a hidden strip comes back from
an 8 pt sliver at the bottom edge, where a finger lands anyway.

## Not yet

Window icons and counts in the workspaces, memory, submenus as flyouts,
a menu's grow-from-item motion, Escape closing a menu (the window takes
no keyboard), a settings menu, and a test on a second monitor (the strip
finds its compositor monitor by the display's name).
