//! The listener's connection: one async task on the listener's thread
//! (`async_io::block_on`), fed by the system bus's signals.

use std::time::Duration;

use futures_util::{FutureExt, StreamExt};
use zbus::zvariant::OwnedObjectPath;
use zbus::{MatchRule, MessageStream};

use nsh_dbus::{Bus, Changed, connect, properties_changed};

use nsh_dbus::Error;

use crate::decode;
use crate::model::{DAEMON, DEVICE, NAME, PATH};
use crate::tracker::Tracker;

/// What the listener tells the engine thread.
#[derive(Debug, Clone, PartialEq)]
pub(crate) enum Update {
    /// The daemon answered: the power is this.
    Connected(crate::model::Power),
    /// The power is this.
    Power(crate::model::Power),
    /// The daemon went: there is nothing to show.
    Gone,
}

/// How often the listener looks at its stop flag.
const TICK: Duration = Duration::from_millis(250);

/// One connection: asks the daemon for everything, then follows the
/// bus until it goes away (`Err`) or `stopped` says so (`Ok`). A daemon
/// that is not there is an error like any other: the caller waits and
/// tries again.
pub(crate) async fn listen(
    address: Option<&str>,
    sender: &nsh_service::Sender<Update>,
    stopped: &(dyn Fn() -> bool + Sync),
) -> Result<(), Error> {
    let conn = connect(address, Bus::System).await?;
    let dbus = zbus::fdo::DBusProxy::new(&conn).await?;

    // The rules come before the first reading: a change the bus hears
    // of while the daemon is asked waits in the stream and lands on
    // the state the reading made, never between the two.
    let mut owners = dbus
        .receive_name_owner_changed_with_args(&[(0, NAME)])
        .await?;
    let rule = MatchRule::builder()
        .msg_type(zbus::message::Type::Signal)
        .path_namespace(PATH)?
        .interface("org.freedesktop.DBus.Properties")?
        .member("PropertiesChanged")?
        .build();
    let mut properties = MessageStream::for_match_rule(rule, &conn, None).await?;

    let mut tracker = Tracker::new();
    read(&conn, &mut tracker).await?;
    sender.send(Update::Connected(tracker.power().clone()));

    loop {
        let sleep = async_io::Timer::after(TICK);
        futures_util::select! {
            owner = FutureExt::fuse(owners.next()) => {
                let Some(signal) = owner else { return Err(Error::BusEnded) };
                let args = signal.args()?;
                let name = args.name().to_string();
                if name != NAME {
                    continue;
                }
                match (args.old_owner().as_ref(), args.new_owner().as_ref()) {
                    (_, Some(_)) => match read(&conn, &mut tracker).await {
                        Ok(()) => sender.send(Update::Connected(tracker.power().clone())),
                        Err(error) => {
                            log::debug!("UPower: the daemon did not answer: {error}");
                            sender.send(Update::Gone);
                        }
                    },
                    (Some(_), None) => {
                        tracker = Tracker::new();
                        sender.send(Update::Gone);
                    }
                    _ => {}
                }
            }
            message = FutureExt::fuse(properties.next()) => {
                let Some(Ok(message)) = message else { return Err(Error::BusEnded) };
                let Some(changed) = properties_changed(&message) else {
                    continue;
                };
                let changed: Changed = changed;
                if tracker.changed(&changed) {
                    sender.send(Update::Power(tracker.power().clone()));
                }
            }
            _ = FutureExt::fuse(sleep) => {
                if stopped() {
                    return Ok(());
                }
            }
        }
    }
}

/// Asks the daemon for the machine's power, the device it shows, and
/// every device it has.
async fn read(conn: &zbus::Connection, tracker: &mut Tracker) -> Result<(), Error> {
    tracker.daemon(&nsh_dbus::all(conn, NAME, PATH, DAEMON).await?);
    let daemon = zbus::Proxy::new(conn, NAME, PATH, DAEMON).await?;
    let action: String = daemon.call("GetCriticalAction", &()).await?;
    tracker.critical_action(action);

    let display: OwnedObjectPath = daemon.call("GetDisplayDevice", &()).await?;
    let display = display.as_str().to_owned();
    tracker.device(decode::device(
        &display,
        &nsh_dbus::all(conn, NAME, &display, DEVICE).await?,
    ));
    let devices: Vec<OwnedObjectPath> = daemon.call("EnumerateDevices", &()).await?;
    for path in devices {
        let path = path.as_str().to_owned();
        if path == display {
            continue;
        }
        match nsh_dbus::all(conn, NAME, &path, DEVICE).await {
            Ok(properties) => {
                tracker.device(decode::device(&path, &properties));
            }
            Err(error) => log::debug!("UPower: {path} did not answer: {error}"),
        }
    }
    Ok(())
}
