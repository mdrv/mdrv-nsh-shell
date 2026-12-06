// The settings the bar reads, as an editor and `tsc` know them — the
// bar itself never reads types: it applies its own rules when it loads,
// refusing an unknown key or a wrong shape there. These declarations
// walk along with it, and wrap the settings in `defineConfig` to have
// them checked:
//
//     export default defineConfig({
//         position: "bottom",
//         colors: { text: "#e6e6e6" },
//     });

interface Config {
	/** The edge the strip lies on: bottom, top, left or right. */
	position?: 'bottom' | 'top' | 'left' | 'right'
	/** How see-through the strip is, 0 to 1. */
	opacity?: OpacitySettings
	/** The words the strip and the keyboard speak: en or id. */
	locale?: 'en' | 'id'
	/** Watch the settings file and apply its changes as they are
	 *  written. */
	watch?: boolean
	/** The power controls' settings. */
	power?: PowerSettings
	/** The colors the strip paints with, as CSS colors. */
	colors?: ColorSettings
	/** The modules the strip shows, in order, edge to edge; a module
	 *  not named here does not show. */
	modules?: ModuleName[]
}

interface OpacitySettings {
	/** How see-through the strip is, 0 to 1. */
	bar?: number
	/** How see-through the on-screen keyboard is, 0 to 1. */
	keyboard?: number
}

interface PowerSettings {
	/** Whether the power words ask again before they act, in a card
	 *  that takes itself back after ten seconds. */
	confirm?: boolean
}

interface ColorSettings {
	/** The strip itself. */
	bar?: string
	/** Behind the strip's windows and the menus. */
	surface?: string
	/** Text in the strip. */
	text?: string
	/** Text that is information, not the current thing. */
	muted?: string
	/** A hairline between groups. */
	separator?: string
	/** Under the pointer. */
	hover?: string
	/** Under a press. */
	active?: string
	/** The current workspace. */
	selected?: string
	/** A workspace that asks for attention. */
	urgent?: string
	/** The keyboard's ring. */
	focus?: string
	/** A key of the on-screen keyboard. */
	key?: string
	/** A key of the keyboard that does something (shift, backspace,
	 *  enter). */
	key_action?: string
	/** The edge of a menu's panel or a popup's card. */
	border?: string
	/** A battery below a seventh. */
	critical?: string
	/** A battery below a third. */
	warning?: string
	/** A battery being filled. */
	charging?: string
}

/** The modules the strip can show, as its settings name them. */
type ModuleName =
	| 'workspaces'
	| 'media'
	| 'active_window'
	| 'tray'
	| 'battery'
	| 'system'
	| 'clock'
	| 'keyboard'

/** A global that is nothing at all: the bar reads `export default`
 *  through it, so an editor can check the settings' shape against this
 *  file's declarations. */
declare function defineConfig(
	settings: Config,
): Config
