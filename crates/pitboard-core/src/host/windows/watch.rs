//! A folder watched on Windows: ReadDirectoryChangesW through `notify`, which tells the folder's
//! own removal, an error that ends the watch and every event it dropped as an event of its own.

use std::path::Path;
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

// notify lets its handler go once it has closed the folder's handle, and never where Windows
// would not cancel the read.
const LET_GO: Duration = Duration::from_secs(5);

/// Dropped, it stops the watch, and has let go of the folder by the time that returns.
#[derive(Debug)]
pub(crate) struct Watcher {
    watcher: Option<notify::ReadDirectoryChangesWatcher>,
    handler_gone: Receiver<()>,
}

impl Watcher {
    /// Watches `dir`, not what is below it, telling `handler` each event.
    pub(crate) fn on(
        dir: &Path,
        mut handler: impl notify::EventHandler,
    ) -> notify::Result<Watcher> {
        use notify::Watcher as _;
        let (held, handler_gone) = channel::<()>();
        let mut watcher = notify::ReadDirectoryChangesWatcher::new(
            move |event| {
                let _held = &held;
                handler.handle_event(event);
            },
            notify::Config::default(),
        )?;
        watcher.watch(dir, notify::RecursiveMode::NonRecursive)?;
        Ok(Watcher {
            watcher: Some(watcher),
            handler_gone,
        })
    }
}

impl Drop for Watcher {
    fn drop(&mut self) {
        drop(self.watcher.take());
        let _ = self.handler_gone.recv_timeout(LET_GO);
    }
}
