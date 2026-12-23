//! The machine as a command sees it.

use std::time::Duration;

use register_host::{Host, HostError, Layout, RealHost};

/// A host that can also find the repository and create the store. The real host has these two beside the trait `Host`;
/// a test with a host in memory gives the answers itself.
pub trait Machine: Host + Sized {
    /// The repository that the command was started in.
    fn discover(&mut self) -> Result<Layout, HostError>;
    /// Creates the store unless it is there. True when this call created it.
    fn ensure_store(&mut self) -> Result<bool, HostError>;
    /// Does nothing for a while.
    fn pause(&mut self, time: Duration) {
        std::thread::sleep(time);
    }
}

impl Machine for RealHost {
    fn discover(&mut self) -> Result<Layout, HostError> {
        RealHost::discover(self)
    }

    fn ensure_store(&mut self) -> Result<bool, HostError> {
        RealHost::ensure_store(self)
    }
}
