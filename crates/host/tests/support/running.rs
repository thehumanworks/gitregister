//! Programs that a test starts and does not wait for at once. It uses nothing of this crate but `support`, so that the
//! tests of another crate can include it with `#[path]`.

use std::fs;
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

/// The command that sends a signal to a process, or to a group, which has a `-` before its number. It fails when there is
/// none. The signal `0` only asks.
///
/// Most shells need the `--` before a group. The one of busybox, which is `/bin/sh` in the sandbox of Nix, takes it for a
/// process that is not there: it sends the signal and fails. So the shell is asked first, about itself.
pub fn kill(name: &str, process: &str) -> Command {
    let script = "if kill -s 0 -- $$; then kill -s \"$1\" -- \"$2\"; else kill -s \"$1\" \"$2\"; fi 2> /dev/null";
    let mut command = Command::new("/bin/sh");
    command.envs([crate::support::ceiling()]);
    command.args(["-c", script, "sh", name, process]);
    command
}

/// Sends a signal like `kill`. False when there is no such process or group.
pub fn signal(name: &str, process: &str) -> bool {
    let sent = kill(name, process).status();
    sent.is_ok_and(|status| status.success())
}

/// Sends a signal to processes and groups until each of them is gone, for longer than any machine needs. When one is still
/// there, the test fails and says whether it is only a process that has ended.
pub fn wait_until_gone<S: AsRef<str>>(what: &str, name: &str, processes: &[S]) {
    let start = Instant::now();
    while processes.iter().any(|one| signal(name, one.as_ref())) {
        let is_late = start.elapsed() > Duration::from_secs(120);
        assert!(!is_late, "waited for: {what}{}", not_reaped(processes));
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// For the message of a test that finds a process which had to be gone: which of these processes and groups have ended and
/// are there only because nobody took their status. Nothing when there is none, and where there is no `/proc`.
///
/// The parent has to take the status, or the first process of the machine for a process whose parent is gone. In a container
/// the first process can be a program that does not. Then this is no fault of what is tested.
pub fn not_reaped<S: AsRef<str>>(processes: &[S]) -> String {
    let mut words = String::new();
    for entry in fs::read_dir("/proc").into_iter().flatten().flatten() {
        let stat = fs::read(entry.path().join("stat")).unwrap_or_default();
        let stat = String::from_utf8_lossy(&stat);
        // `<number> (<name>) <state> <parent> <group> ...`, where the name can have anything in it.
        let Some((start, end)) = stat.rsplit_once(") ") else {
            continue;
        };
        let number = start.split(' ').next().unwrap_or_default();
        let mut end = end.split(' ');
        let [state, parent, group] = [(); 3].map(|()| end.next().unwrap_or_default());
        let group = format!("-{group}");
        let is_meant = |one: &S| [number, &group].contains(&one.as_ref());
        if state == "Z" && processes.iter().any(is_meant) {
            words.push_str(&format!(
                "; process {number} has ended and is a zombie, because its parent, process {parent}, did not take its status"
            ));
        }
    }
    if !words.is_empty() {
        words.push_str(
            " (when the parent is process 1 of a container, start the container with one that does: `docker run --init`)",
        );
    }
    words
}

/// Waits until a process or a group is gone, but not for ever.
pub fn wait_for_end(process: &str) {
    let start = Instant::now();
    while signal("0", process) && start.elapsed() < Duration::from_secs(10) {
        std::thread::sleep(Duration::from_millis(5));
    }
}
