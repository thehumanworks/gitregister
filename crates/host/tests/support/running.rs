//! Programs that a test starts and does not wait for at once. It uses nothing of this crate but `support`, so that the
//! tests of another crate can include it with `#[path]`.

use std::ops::{Deref, DerefMut};
use std::os::unix::process::CommandExt;
use std::process::{Child, Command};
use std::time::{Duration, Instant};

/// A program that a test started, in a group of its own. When the test ends, also by a panic, and the program still runs,
/// it is ended with its group. A test declares it after the directory in which it works, so that this happens before the
/// directory goes.
pub struct Running(Option<Child>);

impl Running {
    pub fn start(command: &mut Command) -> Running {
        Running(Some(command.process_group(0).spawn().unwrap()))
    }
}

impl Deref for Running {
    type Target = Child;

    fn deref(&self) -> &Child {
        self.0.as_ref().unwrap()
    }
}

impl DerefMut for Running {
    fn deref_mut(&mut self) -> &mut Child {
        self.0.as_mut().unwrap()
    }
}

/// For a test that waits for the end from here on.
impl From<Running> for Child {
    fn from(mut running: Running) -> Child {
        running.0.take().unwrap()
    }
}

impl Drop for Running {
    fn drop(&mut self) {
        // As long as nobody asked for its status, the number of a process is given to no other one.
        if let Some(child) = &mut self.0
            && matches!(child.try_wait(), Ok(None))
        {
            let group = format!("-{}", child.id());
            signal("KILL", &group);
            let _ = child.wait();
            wait_for_end(&group);
        }
    }
}

/// Sends a signal to a process, or to a group, which has a `-` before its number. False when there is none. The signal `0`
/// only asks.
pub fn signal(name: &str, process: &str) -> bool {
    let script = "kill -s \"$1\" -- \"$2\" 2> /dev/null";
    let mut command = Command::new("/bin/sh");
    command.envs([crate::support::ceiling()]);
    let sent = command.args(["-c", script, "sh", name, process]).status();
    sent.is_ok_and(|status| status.success())
}

/// Waits until a process or a group is gone, but not for ever.
pub fn wait_for_end(process: &str) {
    let start = Instant::now();
    while signal("0", process) && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
    }
}
