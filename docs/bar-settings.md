---
title: Configuring the bar
description: "The bar's TypeScript settings at ~/.config/mdrv-bar/config.ts: every key, the color roles, the modules, and the schema that checks them in your editor."
order: 20
group: consumers
---

# Configuring the bar

The settings are TypeScript at `~/.config/mdrv-bar/config.ts`,
authored by hand. The bar reads the file when it starts and watches it
while it runs; `mdrv-bar reload` reads it either way. A file that does
not compile, that throws, or that names a setting that is not one is
refused whole: the bar keeps its settings and says why in its log.

## The schema beside the file

Beside the file the bar keeps its TypeScript schema (`mdrv-bar.d.ts`
and a `tsconfig.json` that reads it, rewritten whenever they differ
from the running binary's rules), so an editor checks the settings'
shape as they are typed. The `defineConfig` wrap is a global that is
nothing at all, seen through so the editor has something to hold on
to; the bar itself never reads types — its refusals at load stand as
always. `mdrv-bar check` applies the bar's rules on the file and, when
`tsc` is installed, the types too.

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

## Every setting

| Setting            | Default  | What it is                                                                   |
| ------------------ | -------- | ---------------------------------------------------------------------------- |
| `position`         | `bottom` | the screen edge the strip lies on: `bottom`, `top`, `left` or `right`        |
| `opacity.bar`      | `0.72`   | how much of the strip's color covers the desktop: 0 see-through, 1 solid     |
| `opacity.keyboard` | `1.0`    | the same for the keyboard's surface                                          |
| `locale`           | `en`     | the language the day and the month are named in: `en` or `id`                |
| `watch`            | `true`   | whether a change of the file applies while the bar runs                      |
| `power.confirm`    | `true`   | whether a power word asks again before it goes through; `false` acts at once |
| `colors`           | —        | the roles the strip paints with, below                                       |
| `modules`          | all      | the modules the strip shows, in order; a module not named does not show      |

## The modules

`workspaces`, `media`, `active_window`, `tray`, `battery`, `system`,
`clock`, `keyboard` — the strip's full set; see [The bar](./bar.md)
for what each shows. The `modules` list names them in order, edge to
edge; the ends' buttons (strip, keyboard, picker, control card) are
not modules and always exist.

## The color roles

Colors are one word each: `#rgb`, `#rgba`, `#rrggbb` or `#rrggbbaa`,
the same in both appearances (the light and the dark). A role not
named keeps its own:

| Role         | Paints                                              |
| ------------ | --------------------------------------------------- |
| `bar`        | the strip itself                                    |
| `surface`    | behind the strip's windows and the menus            |
| `text`       | text in the strip                                   |
| `muted`      | text that is information, not the current thing     |
| `separator`  | a hairline between groups                           |
| `hover`      | under the pointer                                   |
| `active`     | under a press                                       |
| `selected`   | the current workspace                               |
| `urgent`     | a workspace that asks for attention                 |
| `focus`      | the keyboard's ring                                 |
| `key`        | a key of the on-screen keyboard                     |
| `key_action` | a key that does something (shift, backspace, enter) |
| `border`     | the edge of a menu's panel or a popup's card        |
| `critical`   | a battery below a seventh                           |
| `warning`    | a battery below a third                             |
| `charging`   | a battery being filled                              |

## The launcher's settings

The launcher's file is `~/.config/mdrv-launch/config.ts`, typed the
same way (`mdrv-launch.d.ts` beside it, `mdrv-launch check` to apply
the rules): the keys beyond Enter, the rows' previews, the menus' rows
and the colors. Its full reference is [MDRV.md](https://github.com/mdrv/mdrv-nsh-shell/blob/main/MDRV.md#the-launcher-launch)
in the repository, under "The launcher".
