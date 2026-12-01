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

## Layout

```
┌──────────────────────────────────────────────────────────────────┐
│ [1 2 3 4] ▮ song - artist      a title                 │ 42% ▮ 1:30 │ 12:34:56 │ ▾ │
└──────────────────────────────────────────────────────────────────────────────┘
  left: workspaces of this     center: the middle half,   right: battery, clock, hide
  monitor, then the media      no touch, an ellipsis
  button
```

The title takes the middle half of the screen so the groups at the ends
can grow without pushing it off center. The left end grows with the
workspaces; the right end with what comes (memory, the tray). Between
the title and the clock, the battery: UPower's display device, hidden
without one, `100%` with a bolt when charging, a filling battery glyph
otherwise and the time left under it; critical under a seventh,
warning under a third, as QuickShell's bar judged it.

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

Window icons and counts in the workspaces, memory, the tray, a
settings menu, and a test on a second monitor (the strip finds its
compositor monitor by the display's name).
