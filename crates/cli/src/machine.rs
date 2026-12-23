//! The machine as a command sees it.

use std::path::{Component, PathBuf};
use std::time::Duration;

use register_host::{Host, HostError, Layout, RealHost};

/// A host that can also find the repository and create the store. The real host has these two beside the trait `Host`;
/// a test with a host in memory gives the answers itself.
pub trait Machine: Host + Sized {
    /// The repository that the command was started in.
    fn discover(&mut self) -> Result<Layout, HostError>;
    /// Creates the store unless it is there. True when this call created it.
    fn ensure_store(&mut self) -> Result<bool, HostError>;
    /// One absolute name for a file, wherever the program is started. It is for comparing and not for opening: `..` takes
    /// away the name before it, also when that is a symbolic link.
    fn absolute(&self, path: &str) -> Result<String, HostError>;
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

    // The host has no question for its working directory. That of the program is the same one: `main` makes the host
    // after it has gone to the directory that `-C` names.
    fn absolute(&self, path: &str) -> Result<String, HostError> {
        let failed = |error: std::io::Error| HostError::Io {
            operation: "find the absolute path of",
            path: path.to_string(),
            kind: error.kind(),
            code: error.raw_os_error(),
        };
        let mut absolute = PathBuf::new();
        for component in std::path::absolute(path).map_err(failed)?.components() {
            match component {
                Component::ParentDir => {
                    absolute.pop();
                }
                component => absolute.push(component),
            }
        }
        let absolute = absolute.into_os_string().into_string();
        absolute.map_err(|_| HostError::UnsupportedPath {
            directory: path.to_string(),
        })
    }
}
