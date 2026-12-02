//! The listener's connection: one async task on the listener's thread
//! (`async_io::block_on`), fed by the session bus's signals.

use std::collections::HashMap;
use std::time::{Duration, Instant};

use futures_util::{FutureExt, StreamExt};
use nsh_dbus::Error;
use zbus::zvariant::OwnedValue;
use zbus::{MatchRule, Message, MessageStream};

use nsh_dbus::{Bus, Changed, connect, properties_changed};

use crate::decode;
use crate::model::{PATH, PLAYER, ROOT};
use crate::tracker::Tracker;

/// What the listener tells the engine thread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Update {
    /// The bus answered: the players are these.
    Connected(Vec<crate::model::Player>),
    /// The players are these.
    Players(Vec<crate::model::Player>),
    /// The bus went: there are no players.
    Gone,
}

/// How often the listener looks at its stop flag, and refreshes the
/// position of a playing player.
const TICK: Duration = Duration::from_millis(250);
/// Every so many ticks a playing player's `Position` is read again: it
/// has no change signal, and a bar that shows progress wants it fresh.
const POSITION_EVERY: u32 = 4;

/// One connection: asks for the players, then follows the bus until it
/// goes away (`Err`) or `stopped` says so (`Ok`). A bus that is not
/// there is an error like any other: the caller waits and tries again.
pub(crate) async fn listen(
    address: Option<&str>,
    sender: &nsh_service::Sender<Update>,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Result<(), Error> {
    let conn = connect(address, Bus::Session).await?;
    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;

    // The rules come before the first reading: a change the bus hears
    // of while the players are asked waits in the stream and lands on
    // the state the reading made, never between the two.
    let mut owners = dbus.receive_name_owner_changed().await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(PATH)?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut properties = MessageStream::for_match_rule(rule, &conn, None).await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path(PATH)?
        .interface(PLAYER)?
        .member("Seeked")?
        .build();
    let mut seeks = MessageStream::for_match_rule(rule, &conn, None).await?;

    let mut tracker = Tracker::new();
    // The bus names players sign their signals with are the unique ones;
    // this gets back to the names people know.
    let mut unique: HashMap<String, String> = HashMap::new();
    for name in dbus.list_names().await? {
        let name = name.as_str().to_owned();
        if !decode::is_player(&name) {
            continue;
        }
        match read(&conn, &name).await {
            Ok((root, player)) => {
                tracker.appeared(&name, &root, &player);
                if let Ok(owner) = dbus
                    .get_name_owner(zbus::names::BusName::try_from(name.as_str()).unwrap())
                    .await
                {
                    unique.insert(owner.as_str().to_owned(), name);
                }
            }
            Err(error) => log::debug!("MPRIS: {name} did not answer: {error}"),
        }
    }
    sender.send(Update::Connected(tracker.players().to_vec()));
    let mut tick = 0_u32;

    loop {
        let sleep = async_io::Timer::after(TICK);
        futures_util::select! {
            owner = FutureExt::fuse(owners.next()) => {
                let Some(signal) = owner else { return Err(Error::BusEnded) };
                let args = signal.args()?;
                let name = args.name().to_string();
                if !decode::is_player(&name) {
                    continue;
                }
                match (args.old_owner().as_ref(), args.new_owner().as_ref()) {
                    (_, Some(new)) => {
                        unique.insert(new.as_str().to_owned(), name.clone());
                        match read(&conn, &name).await {
                            Ok((root, player)) => {
                                tracker.appeared(&name, &root, &player);
                                sender.send(Update::Players(tracker.players().to_vec()));
                            }
                            Err(error) => log::debug!("MPRIS: {name} did not answer: {error}"),
                        }
                    }
                    (Some(_), None) => {
                        unique.retain(|_, known| known != &name);
                        if tracker.vanished(&name) {
                            sender.send(Update::Players(tracker.players().to_vec()));
                        }
                    }
                    _ => {}
                }
            }
            message = FutureExt::fuse(properties.next()) => {
                let Some(Ok(message)) = message else { return Err(Error::BusEnded) };
                let Some(sender_name) = message.header().sender().and_then(|s| unique.get(s.as_str())) else {
                    continue;
                };
                let Some(Changed { interface, changed, invalidated, .. }) = properties_changed(&message)
                else {
                    continue;
                };
                let sender_name = sender_name.clone();
                if tracker.changed(&sender_name, &interface, &changed, &invalidated) {
                    sender.send(Update::Players(tracker.players().to_vec()));
                }
            }
            message = FutureExt::fuse(seeks.next()) => {
                let Some(Ok(message)) = message else { return Err(Error::BusEnded) };
                let Some(sender_name) = message.header().sender().and_then(|s| unique.get(s.as_str())) else {
                    continue;
                };
                let Ok(position) = message.body().deserialize::<i64>() else {
                    continue;
                };
                let sender_name = sender_name.clone();
                if let Some(moved) = decode::position(position)
                    .filter(|position| tracker.seeked(&sender_name, *position))
                {
                    let _ = moved;
                    sender.send(Update::Players(tracker.players().to_vec()));
                }
            }
            _ = FutureExt::fuse(sleep) => {
                tick = tick.wrapping_add(1);
                if stopped() {
                    return Ok(());
                }
                if tick.is_multiple_of(POSITION_EVERY) {
                    refresh_positions(&conn, &mut tracker, Instant::now()).await;
                    sender.send(Update::Players(tracker.players().to_vec()));
                }
            }
        }
    }
}

/// Asks a player for everything it has, on both its interfaces.
async fn read(
    conn: &zbus::Connection,
    name: &str,
) -> Result<(HashMap<String, OwnedValue>, HashMap<String, OwnedValue>), Error> {
    let root = nsh_dbus::all(conn, name, PATH, ROOT).await?;
    let player = nsh_dbus::all(conn, name, PATH, PLAYER).await?;
    Ok((root, player))
}

/// Reads `Position` again for the players that play.
async fn refresh_positions(conn: &zbus::Connection, tracker: &mut Tracker, _now: Instant) {
    for player in tracker.players_mut() {
        if player.playback != crate::model::Playback::Playing {
            continue;
        }
        let proxy = zbus::Proxy::new(conn, player.name.as_str(), PATH, PLAYER).await;
        let Ok(proxy) = proxy else { continue };
        let Ok(position) = proxy.get_property::<i64>("Position").await else {
            continue;
        };
        if let Some(position) = decode::position(position) {
            player.position = position;
            player.at = Instant::now();
        }
    }
}

/// One call on a player, on a connection of its own (see
/// [`nsh_dbus::call`]): a player that is gone says so by name.
pub(crate) fn call<
    B: zbus::zvariant::DynamicType + zbus::export::serde::Serialize + std::fmt::Debug,
>(
    address: Option<&str>,
    player: &str,
    method: &str,
    body: &B,
) -> Result<Message, crate::Error> {
    match nsh_dbus::call(address, Bus::Session, player, PATH, PLAYER, method, body) {
        Ok(reply) => Ok(reply),
        Err(zbus::Error::MethodError(name, _, _)) if gone(&name) => Err(crate::Error::PlayerGone {
            player: player.to_owned(),
        }),
        Err(error) => Err(crate::Error::Bus(error.into())),
    }
}

/// Whether an error reply's name means there is no such player.
pub(crate) fn gone(name: &zbus::names::ErrorName<'_>) -> bool {
    matches!(
        name.as_str(),
        "org.freedesktop.DBus.Error.ServiceUnknown"
            | "org.freedesktop.DBus.Error.UnknownObject"
            | "org.freedesktop.DBus.Error.UnknownMethod"
    )
}
