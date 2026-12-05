//! The launcher's state: the settings, the open flag, what is typed and
//! what matches it, the keyboard's hold while open, and the command
//! socket's words.

use std::{sync::Arc, time::Duration};

use nsh_core::{
    desktop::{QuitMode, set_quit_mode},
    element::{desktop as desktop_el, effect},
    keymap::When,
    prelude::*,
};

use crate::{
    apps, config,
    ipc::{self, Command, Item},
    ui,
};

/// How long a written configuration file may keep changing before the
/// watch reads it: editors write in steps.
const SETTLE: Duration = Duration::from_millis(300);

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

    let open = signal(false);
    let query = signal(String::new());
    let selected = signal(0);
    let generation = signal(0_u64);
    let all = signal(apps::scan());
    let entries = computed(move || apps::filter(&query.get(), &all.get()));

    // A fresh open: an empty query from the top, and the applications as
    // they are now (one may have been installed since).
    effect(move || {
        if !open.get() {
            return;
        }
        query.set(String::new());
        // The keys' first hold sits on the row nearest the typed line —
        // the shown window's last from a low corner.
        let settings = config.get_untracked();
        selected.set(if settings.corner.is_bottom() {
            entries
                .get_untracked()
                .len()
                .min(settings.max_rows)
                .saturating_sub(1)
        } else {
            0
        });
        all.set(apps::scan());
    });

    // While open, the keys the field does not take: the list's Up, Down,
    // and Escape to put the launcher away. Return is the field's own
    // (`on_submit`).
    effect(move || {
        if !open.get() {
            return;
        }
        let (selected, entries, open) = (selected, entries, open);
        // The keys hold a row of the window that shows, not the list.
        let window = config.get_untracked().max_rows;
        on_key_with(
            "down",
            KeyOptions {
                repeat: true,
                ..Default::default()
            },
            move |_| step(&selected, 1, &entries, window),
        );
        on_key_with(
            "up",
            KeyOptions {
                repeat: true,
                ..Default::default()
            },
            move |_| step(&selected, -1, &entries, window),
        );
        // Always: the field would otherwise take Escape first (a text
        // line uses it), and the box would want two presses to leave.
        on_key_with(
            "escape",
            KeyOptions {
                when: When::Always,
                ..Default::default()
            },
            move |_| open.set(false),
        );
    });

    // Left alone, the launcher puts itself away: every change of the
    // query re-arms the moment, and the one that outlives the typing
    // closes it (`close_after`, 0 never).
    effect(move || {
        let seconds = config.get().close_after;
        if !open.get() || seconds <= 0.0 {
            return;
        }
        let _typed = query.get();
        let mark = generation.get_untracked().wrapping_add(1);
        generation.set(mark);
        let generation = generation;
        let open = open;
        spawn(async move {
            timer(Duration::from_secs_f64(f64::from(seconds))).await;
            if generation.get_untracked() == mark && open.get_untracked() {
                open.set(false);
            }
        });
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
        let (open, config) = (open, config);
        spawn(async move {
            loop {
                match commands.next().await {
                    Item::Word(Command::Toggle) => open.set(!open.get_untracked()),
                    Item::Word(Command::Show) => open.set(true),
                    Item::Word(Command::Hide) => open.set(false),
                    Item::Word(Command::Reload) => config::reload(commands.clone()),
                    Item::Config(Ok(found)) => {
                        log::info!("the launcher's settings: {}", found.describe());
                        config.set(found);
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
            .map(|display| ui::window(display, config, open, query, selected, entries))
            .into_iter()
            .collect::<Vec<_>>()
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

/// Moves the held row by `step`, around the ends the way `tofi` cycles.
fn step(selected: &Signal<usize>, step: isize, entries: &Memo<Vec<apps::Entry>>, window: usize) {
    let count = entries.get_untracked().len().min(window);
    if count == 0 {
        return;
    }
    let held = selected.get_untracked() as isize + step;
    selected.set(held.rem_euclid(count as isize) as usize);
}
