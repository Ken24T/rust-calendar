//! Listen to output and panel changes without querying Cinnamon on idle frames.
use gtk::{gio, glib};
use std::cell::Cell;
use std::rc::Rc;

pub(super) struct MonitorWatch {
    context: glib::MainContext,
    connection: gio::DBusConnection,
    subscriptions: Vec<gio::SignalSubscriptionId>,
    changed: Rc<Cell<bool>>,
}

impl MonitorWatch {
    pub fn new() -> Option<Self> {
        let connection = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
        // GIO delivers subscriptions on the registering thread's context.
        // A private one also works when the GTK tray is disabled.
        let context = glib::MainContext::new();
        let changed = Rc::new(Cell::new(false));
        let subscriptions = context
            .with_thread_default(|| {
                [
                    ("org.Cinnamon", "/org/Cinnamon"),
                    (
                        "org.cinnamon.Muffin.DisplayConfig",
                        "/org/cinnamon/Muffin/DisplayConfig",
                    ),
                ]
                .into_iter()
                .map(|(service, path)| {
                    let flag = changed.clone();
                    connection.signal_subscribe(
                        Some(service),
                        Some(service),
                        Some("MonitorsChanged"),
                        Some(path),
                        None,
                        gio::DBusSignalFlags::NONE,
                        move |_, _, _, _, _, _| flag.set(true),
                    )
                })
                .collect()
            })
            .ok()?;
        Some(Self {
            context,
            connection,
            subscriptions,
            changed,
        })
    }

    pub fn changed(&self) -> bool {
        self.context.iteration(false);
        self.changed.replace(false)
    }
}

impl Drop for MonitorWatch {
    fn drop(&mut self) {
        for id in self.subscriptions.drain(..) {
            self.connection.signal_unsubscribe(id);
        }
    }
}
