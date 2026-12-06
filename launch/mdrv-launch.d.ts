// The settings the launcher reads, as an editor and `tsc` know them —
// the launcher itself never reads types: it applies its own rules when
// it loads, refusing an unknown key or a wrong shape there. These
// declarations walk along with it, and wrap the settings in
// `defineConfig` to have them checked:
//
//     export default defineConfig({
//         prompt: "run:",
//         menus: { … },
//     });

interface Config {
  /** The line shown before what is typed. */
  prompt?: string;
  /** The list's font, a CSS font-family list. */
  font?: string;
  /** The text's size, in points. */
  font_size?: number;
  /** The height of one row, × `font_size`. */
  line_height?: number;
  /** The box's width, in points. */
  width?: number;
  /** The box's distance from the screen's edges, in points. */
  gap?: number;
  /** The box's extra distance from the top, in points. */
  clearance?: number;
  /** The corner the box tucks into: bottom_right, bottom_left,
   *  top_right or top_left (any spelling of them). */
  corner?:
    | "bottom_right"
    | "bottom_left"
    | "top_right"
    | "top_left";
  /** How many rows the box shows at a time; the keys hold the whole
   *  list and the window rolls along. */
  max_rows?: number;
  /** Seconds of no typing or moving before the box closes itself;
   *  0 never. */
  close_after?: number;
  /** The caret's width, in points — or false, for no caret of its
   *  own. */
  caret?: number | false;
  /** Watch the settings file and apply its changes as they are
   *  written. */
  watch?: boolean;
  /** Whether the held row's preview window shows at all. */
  preview?: boolean;
  /** How an entry chosen in the terminal runs: the terminal command
   *  the entry is given to. */
  terminal?: string;
  /** Directories the menu rows' preview pictures may come from; a
   *  change of them waits for the launcher to start again. */
  preview_roots?: string[];
  /** The windows source's settings. */
  windows?: WindowsSettings;
  /** The menus the compositor's binds can name. */
  menus?: Record<string, MenuSettings>;
  /** The colors the box paints with, as CSS colors. */
  colors?: ColorSettings;
  /** The text's shadow, in points. */
  shadow?: ShadowSettings;
}

interface WindowsSettings {
  /** The line shown before what is typed in the windows source. */
  prompt?: string;
}

interface ColorSettings {
  /** The text's color. */
  text?: string;
  /** The rows' second line's color. */
  muted?: string;
  /** The held row's color. */
  accent?: string;
  /** The text's shadow's color. */
  shadow?: string;
}

interface ShadowSettings {
  /** How strongly the shadow shows, 0 to 1. */
  opacity?: number;
  /** How far it sits from the text, in points. */
  offset?: number;
  /** How much it blurs, in points. */
  blur?: number;
}

/** The keys a deed can be carried for, and the ones `keep_open`
 *  names. */
type KeyName = "enter" | "ctrl" | "shift" | "alt" | "tab";

interface MenuSettings {
  /** The line shown before what is typed in the menu. */
  prompt?: string;
  /** Whether the held row's preview window shows for the menu. */
  preview?: boolean;
  /** The menu's rows, written here — or computed at every open by a
   *  function of the settings, which may compute but never reach
   *  out. */
  rows?: WrittenRow[] | (() => WrittenRow[]);
  /** The command whose `label<TAB>payload<TAB>shown` lines fill the
   *  menu at every open (three seconds to answer). */
  list?: string;
  /** The line a listed row becomes: `{label}` and `{payload}` are
   *  quoted whole, one shell word each — or a function of the row's
   *  words, called when the key is pressed, the file read again
   *  first. */
  run?: string | ((row: ListedRow) => string);
  /** What a listed row becomes on Ctrl+Enter. */
  ctrl_run?: string | ((row: ListedRow) => string);
  /** What a listed row becomes on Shift+Enter. */
  shift_run?: string | ((row: ListedRow) => string);
  /** What a listed row becomes on Alt+Enter. */
  alt_run?: string | ((row: ListedRow) => string);
  /** What a listed row becomes on Tab. */
  tab_run?: string | ((row: ListedRow) => string);
  /** The keys whose lines leave the box open after they run. */
  keep_open?: KeyName[];
}

/** The words of a listed row, each quoted whole as the shell needs
 *  them. */
interface ListedRow {
  /** The row's line in the list. */
  label: string;
  /** The row's second field: the path, the word — whatever the list
   *  command meant by it. */
  payload: string;
  /** The row's third field, the picture the preview shows — or the
   *  payload's, when the row names none. */
  shown: string;
}

interface WrittenRow {
  /** The row's line in the list. */
  label: string;
  /** Extra words the row is found by. */
  keywords?: string;
  /** The line the row runs when it is picked. */
  run: string;
  /** What the row runs on Ctrl+Enter. */
  ctrl?: string;
  /** What the row runs on Shift+Enter. */
  shift?: string;
  /** What the row runs on Alt+Enter. */
  alt?: string;
  /** What the row runs on Tab. */
  tab?: string;
}

/** Wraps the settings so an editor checks them; the launcher sees
 *  through it, the value unchanged. */
declare function defineConfig(config: Config): Config;
