//! What a store with a migration pending is backed up with: the operating
//! system's filesystem (a store is opened at its real path, so its backup
//! is made at one), and a [`Time`] on the system's clock. The backup is named for
//! the instant it is taken at; nothing here waits, so its sleep is tokio's
//! and its draw the thread's.

use std::sync::Arc;
use std::time::{Duration, SystemTime};

use angzarr_embedded::angzarr_store_sqlite::connect::{Backer, Settings};
use angzarr_ports::time::{Time, UnixTime};
use angzarr_ports::BoxFuture;
use file_system::Os;

/// The system's time: the wall clock, tokio's timer, thread-local randomness.
struct SystemTimes;

impl Time for SystemTimes {
    fn sleep(&self, after: Duration) -> BoxFuture<'_, ()> {
        Box::pin(tokio::time::sleep(after))
    }

    fn now(&self) -> UnixTime {
        UnixTime::from(SystemTime::now())
    }

    fn draw(&self) -> f64 {
        rand::random_range(0.0..1.0)
    }
}

/// The settings every open of a store is made with: the defaults, and a
/// backer, so a store with migrations pending is backed up before they run
/// rather than refused. The filesystem is the host's, the way angzarr's own
/// `run` makes it: the paths the backup is made at are already real.
pub(crate) fn settings() -> Settings {
    let fs = match std::env::current_dir() {
        Ok(cwd) => Os::new(os::host(), &cwd),
        Err(why) => Ok(Os::without_cwd(os::host(), why)),
    }
    .unwrap_or_else(|why| Os::without_cwd(os::host(), why));
    Settings {
        backer: Some(Backer {
            time: Arc::new(SystemTimes),
            fs: Arc::new(fs),
        }),
        ..Settings::default()
    }
}
