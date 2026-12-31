//! Creating an AppIndicator can succeed even without a panel to display it.
use gtk::gio::{self, prelude::DBusProxyExt};
use std::cell::OnceCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

pub(super) struct TrayHost {
    watcher: Rc<OnceCell<Option<gio::DBusProxy>>>,
    started: Instant,
}

impl TrayHost {
    pub(super) fn watch() -> Self {
        let watcher = Rc::new(OnceCell::new());
        let result = watcher.clone();
        // GTK dispatches the reply and subsequent changes to the cached
        // properties on the UI thread. Never wait for D-Bus in a close event.
        gio::DBusProxy::for_bus(
            gio::BusType::Session,
            gio::DBusProxyFlags::DO_NOT_AUTO_START,
            None,
            "org.kde.StatusNotifierWatcher",
            "/StatusNotifierWatcher",
            "org.kde.StatusNotifierWatcher",
            gio::Cancellable::NONE,
            move |proxy| {
                let _ = result.set(proxy.ok());
            },
        );
        Self {
            watcher,
            started: Instant::now(),
        }
    }

    pub(super) fn available(&self) -> bool {
        match self.watcher.get() {
            // Give the first asynchronous query a bounded grace period.
            None => self.started.elapsed() < Duration::from_secs(1),
            Some(None) => false,
            Some(Some(proxy)) => {
                proxy.name_owner().is_some()
                    && proxy
                        .cached_property("IsStatusNotifierHostRegistered")
                        .and_then(|value| value.get::<bool>())
                        == Some(true)
            }
        }
    }
}
