//! The launcher's state and its life: the sources and which one is
//! active, the open flag, what is typed and what matches it, the keys
//! while the box is open, and the command socket's words.

use std::{rc::Rc, sync::Arc, time::Duration};

use nsh_core::{
    desktop::{QuitMode, set_quit_mode},
    element::{ElementRef, desktop as desktop_el, effect, element_ref},
    keymap::When,
    prelude::*,
};

use crate::{
    config, ipc,
    ipc::{Command, Item, Word},
    source::{Deed, Key, Preview, Row, Sources, switcher},
    ui,
};

/// How long a written configuration file may keep changing before the
/// watch reads it: editors write in steps.
const SETTLE: Duration = Duration::from_millis(300);

/// What every part of the box needs to act: the settings and the
/// sources, which source is active, whether the box is open, what is
/// typed, and which rank of the list the keys hold (the best match is
/// rank 0, wherever the corner paints it). Copied as a signal is.
#[derive(Clone, Copy)]
pub(crate) struct State {
    pub(crate) config: Signal<Arc<config::Config>>,
    pub(crate) sources: Signal<Rc<Sources>>,
    /// The active source's name.
    pub(crate) active: Signal<String>,
    pub(crate) open: Signal<bool>,
    pub(crate) query: Signal<String>,
    pub(crate) selected: Signal<usize>,
    /// What the row the keys hold shows in the preview window across
    /// the corner, or none — then the window stays closed.
    pub(crate) held: Signal<Option<Preview>>,
    /// The closing moment: what is typed, the held rank's move, and a
    /// run that keeps the box open each re-arm it; the one that
    /// outlives them all closes the box.
    pub(crate) moment: Signal<u64>,
    /// The line being typed at, to focus again whenever the box opens or
    /// the source changes: a submit's turn takes the entry's focus with
    /// it, and the words a hand types then land nowhere.
    pub(crate) field: ElementRef,
}

/// The launcher, as the app's root: one window per display's first (the
/// window model keeps the host window this returns hidden).
#[component]
pub fn Launch() -> impl IntoElement {
    // Closing the box is not quitting: the launcher waits for the next
    // word (Linux quits an app whose last window went by default).
    set_quit_mode(QuitMode::Explicit);

    let (config, path) = config::load();
    let watch = config.watch;
    let config = signal(Arc::new(config));

    // The windows are the compositor's to focus: without one the
    // launcher simply has no window switcher.
    let hypr = match nsh_hyprland::Hyprland::connect() {
        Ok(hypr) => Some(Rc::new(hypr)),
        Err(e) => {
            log::warn!("Hyprland: {e}; the launcher lists no windows");
            None
        }
    };
    let sources = signal(Rc::new(Sources::build(
        &config.get_untracked(),
        hypr.clone(),
    )));

    let state = State {
        config,
        sources,
        active: signal(Sources::DEFAULT.to_owned()),
        open: signal(false),
        query: signal(String::new()),
        selected: signal(0),
        held: signal(None),
        moment: signal(0_u64),
        field: element_ref(),
    };

    // What the box lists: the active source's rows matching what is
    // typed — or, when the first character typed is `/`, every source
    // there is, matching what follows it.
    let rows = computed(move || {
        let typed = state.query.get();
        let sources = state.sources.get();
        if let Some(after) = typed.strip_prefix('/') {
            return switcher(after, &sources, &state.config.get());
        }
        sources
            .get(&state.active.get())
            .map(|source| source.rows(&typed))
            .unwrap_or_default()
    });

    // Opening starts the active source afresh: nothing typed, whatever
    // the source does when opened, and the keys on the rank it holds
    // first.
    effect(move || {
        if !state.open.get() {
            return;
        }
        enter(&state, &state.active.get_untracked());
    });

    // The row the keys hold shows itself across the corner while it has
    // something to show and the box is open.
    effect(move || {
        if !state.open.get() {
            state.held.set(None);
            return;
        }
        let shown = rows.get();
        if shown.is_empty() {
            state.held.set(None);
            return;
        }
        let held = state.selected.get().min(shown.len() - 1);
        let preview = shown[held].preview.clone();
        // An svg theme icon would draw nothing: no icon, no window.
        let preview = match preview {
            Some(Preview::Icon(name)) => nsh_tray::model::theme_icon(name.trim(), None, 96)
                .filter(|path| path.extension().is_none_or(|extension| extension != "svg"))
                .map(|_| Preview::Icon(name)),
            other => other,
        };
        state.held.set(preview);
    });

    // While open, the keys the field does not take: the list's Down and
    // Up, Backspace on an empty line, and Escape to put the launcher
    // away. Return is the field's own (`on_submit`).
    effect(move || {
        if !state.open.get() {
            return;
        }
        // A low corner paints the list bottom-up — the best match sits
        // nearest the typed line, at the bottom — so Down walks toward
        // the typed line: to the next rank.
        //
        // `Always`: the field holds the focus, and an arrow is a key a
        // text line "edits" with (`When::Auto` would never fire).
        let low = state.config.get().corner.is_bottom();
        let selected = state.selected;
        on_key_with(
            "down",
            KeyOptions {
                when: When::Always,
                repeat: true,
                ..Default::default()
            },
            move |_| step(&selected, if low { -1 } else { 1 }, &rows),
        );
        on_key_with(
            "up",
            KeyOptions {
                when: When::Always,
                repeat: true,
                ..Default::default()
            },
            move |_| step(&selected, if low { 1 } else { -1 }, &rows),
        );
        // Always: the field would otherwise take Escape first (a text
        // line uses it), and the box would want two presses to leave.
        on_key_with(
            "escape",
            KeyOptions {
                when: When::Always,
                ..Default::default()
            },
            move |_| state.open.set(false),
        );
        // Enter, its shifted cousins, and Tab ask the held row what
        // each does — the row's own deed for Enter, an alternate one
        // for the rest, nothing where the row carries none. The key
        // goes no further: a plain Return would reach the field and
        // submit twice.
        for (name, key) in [
            ("return", Key::Enter),
            ("ctrl+return", Key::ControlEnter),
            ("shift+return", Key::ShiftEnter),
            ("alt+return", Key::AltEnter),
            ("tab", Key::Tab),
        ] {
            on_key_with(
                name,
                KeyOptions {
                    when: When::Always,
                    ..Default::default()
                },
                move |_| accept_with(state, rows, key),
            );
        }
        // Backspace on nothing typed puts the launcher away: opened by
        // a keybind, there is no source to go back to. The key goes on
        // to the field, which deletes with it whenever something is
        // typed.
        on_key_with(
            "backspace",
            KeyOptions {
                when: When::Always,
                pass_through: true,
                ..Default::default()
            },
            move |_| {
                if state.query.get_untracked().is_empty() {
                    state.open.set(false);
                }
            },
        );
    });

    // Left alone, the launcher puts itself away: every change of the
    // query re-arms the moment, and the one that outlives the typing
    // closes it (`close_after`, 0 never).
    let generation = signal(0_u64);
    effect(move || {
        let seconds = state.config.get().close_after;
        if !state.open.get() || seconds <= 0.0 {
            return;
        }
        let _typed = state.query.get();
        // Moving the keys is being there too: it re-arms the moment,
        // or a list walked without typing closes under the walker.
        let _moved = state.selected.get();
        // A run that keeps the box open is being there too.
        let _ran = state.moment.get();
        let mark = generation.get_untracked().wrapping_add(1);
        generation.set(mark);
        let open = state.open;
        spawn(async move {
            timer(Duration::from_secs_f64(f64::from(seconds))).await;
            if generation.get_untracked() == mark && open.get_untracked() {
                open.set(false);
            }
        });
    });

    // The process a dmenu's ask came from hears its dismissal: the box
    // put away, or another source shown, answers nothing. A pick has
    // already answered by then — a pick puts the box away too.
    effect(move || {
        let open = state.open.get();
        let active = state.active.get();
        if !open || active != "dmenu" {
            state.sources.get().dmenu().dismiss();
        }
    });

    // The words (`mdrv-launch toggle` and friends) on the socket, and the
    // configuration file's changes, reach the engine thread here.
    let commands = match ipc::socket_path().map(|path| ipc::Commands::listen(&path)) {
        Some(Ok(commands)) => Some(commands),
        Some(Err(e)) => {
            log::warn!("the launcher's socket: {e}; words reach it no more");
            None
        }
        None => {
            log::warn!("there is no runtime directory; the launcher hears no words");
            None
        }
    };
    if let Some(path) = path.filter(|_| watch)
        && let Some(commands) = commands.clone()
    {
        config::watch(path, SETTLE, move |found| {
            commands.deliver(Item::Config(found.map(Arc::new).map_err(Arc::new)));
        });
    }
    if let Some(commands) = commands {
        spawn(async move {
            loop {
                match commands.next().await {
                    Item::Word(word) => hear(&state, &commands, word),
                    Item::Dmenu {
                        prompt,
                        lines,
                        reply,
                    } => {
                        // The ask fills the dmenu and shows it, the
                        // asking process waiting on the other end of
                        // the stream.
                        let dmenu = state.sources.get_untracked().dmenu();
                        dmenu.ask(prompt, lines, reply);
                        show(&state, Some("dmenu".to_owned()));
                    }
                    Item::Config(Ok(found)) => {
                        log::info!("the launcher's settings: {}", found.describe());
                        state.config.set(found);
                        // The menus are sources: new settings make new
                        // ones, and a box that is open starts its source
                        // afresh under them (a menu's list is made again).
                        state.sources.set(Rc::new(Sources::build(
                            &state.config.get_untracked(),
                            hypr.clone(),
                        )));
                        if state.open.get_untracked() {
                            enter(&state, &state.active.get_untracked());
                        }
                    }
                    Item::Config(Err(e)) => log::error!("{e}; the launcher keeps its settings"),
                }
            }
        });
    }

    // The window, on the first display there is.
    let displays = desktop_el::displays();
    let windows = dynamic(move || {
        displays
            .first()
            .map(|display| {
                vec![
                    ui::window(display, state, rows),
                    ui::preview_window(display, state),
                ]
            })
            .unwrap_or_default()
    });

    view()
        .flex()
        .flex_col()
        .gap_3()
        .p_6()
        .w_full()
        .h_full()
        .child(text("The launcher"))
        .child(text(
            "Its box is a layer-shell window; this window stays hidden.",
        ))
        .child(windows)
}

/// Does what a word from the socket says. A word without a source means
/// the default one; `toggle` closes the box when it shows what the word
/// names, and shows it otherwise.
fn hear(state: &State, commands: &ipc::Commands, Word { command, source }: Word) {
    match command {
        Command::Toggle => {
            let shown = source
                .as_deref()
                .is_none_or(|name| name == state.active.get_untracked());
            if shown && state.open.get_untracked() {
                state.open.set(false);
            } else {
                show(state, source);
            }
        }
        Command::Show => show(state, source),
        Command::Hide => state.open.set(false),
        Command::Reload => config::reload(commands.clone()),
    }
}

/// Shows a source's rows in the box — the default source's when none is
/// named — opening the box for them when it is closed.
fn show(state: &State, named: Option<String>) {
    let mut named = named.unwrap_or_else(|| Sources::DEFAULT.to_owned());
    if state.sources.get_untracked().get(&named).is_none() {
        log::warn!("there is no source named `{named}`; the default one shows");
        named = Sources::DEFAULT.to_owned();
    }
    if state.open.get_untracked() {
        if state.active.get_untracked() != named {
            enter(state, &named);
        }
    } else {
        // The opening effect starts the source.
        state.active.set(named);
        state.open.set(true);
    }
}

/// Starts `name`'s source in the box afresh: nothing typed, whatever the
/// source does when opened (the applications are read again; a menu's
/// list is made), and the keys on the rank it holds first.
fn enter(state: &State, name: &str) {
    let Some(source) = state.sources.get_untracked().get(name) else {
        return;
    };
    state.active.set(source.name().to_owned());
    state.query.set(String::new());
    source.opened();
    let shown = untracked(|| source.rows("")).len();
    state
        .selected
        .set(source.opening_hold().min(shown.saturating_sub(1)));
    state.field.focus();
}

/// Does what `key` pressed on the held row says — the row's own deed
/// for `Enter`, an alternate one for the rest — a source of the
/// switcher becomes the active one — and puts the box away when it is
/// done, never when the row carries no deed for the key.
pub(crate) fn accept_with(state: State, rows: Memo<Vec<Row>>, key: Key) {
    let shown = rows.get_untracked();
    if shown.is_empty() {
        return;
    }
    let row = &shown[state.selected.get_untracked().min(shown.len() - 1)];
    let deed = row.deed_for(key);
    match &deed {
        Deed::Switch(name) => enter(&state, name),
        Deed::None => {}
        Deed::App(_)
        | Deed::Shell(_)
        | Deed::Focus(_)
        | Deed::Computed { .. }
        | Deed::Choose(_) => {
            let Some(source) = state
                .sources
                .get_untracked()
                .get(&state.active.get_untracked())
            else {
                return;
            };
            if source.pick(&deed, &state.config.get_untracked()) {
                if row.keeps(key) {
                    state
                        .moment
                        .set(state.moment.get_untracked().wrapping_add(1));
                } else {
                    state.open.set(false);
                }
            }
        }
    }
}

/// Moves the held rank by `step`, around the ends the way `tofi` cycles.
/// The keys hold the whole list.
fn step(selected: &Signal<usize>, step: isize, rows: &Memo<Vec<Row>>) {
    let count = rows.get_untracked().len();
    if count == 0 {
        return;
    }
    let held = selected.get_untracked() as isize + step;
    selected.set(held.rem_euclid(count as isize) as usize);
}
