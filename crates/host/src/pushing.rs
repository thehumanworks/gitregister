//! The Git that pushes. The hook can be a script, a configured command or a manager that starts another Git.
//! Neither the address of a remote nor anything else from a process's arguments is kept.

use std::num::NonZeroU32;
use std::process::id;

/// The farthest Git on the way to this hook whose child names pre-push (FORMATS section 6).
pub fn pusher() -> Option<NonZeroU32> {
    let mut pid = id();
    let mut found = None;
    let mut hook = false;
    // Also bounds the work of a hook in the presence of a cycle from a reused process ID.
    for _ in 0..64 {
        let Some(process) = info(pid) else { break };
        if hook && process.git {
            found = NonZeroU32::new(pid);
        }
        if process.parent <= 1 {
            break;
        }
        hook = process.hook;
        pid = process.parent;
    }
    found
}

struct Process {
    parent: u32,
    git: bool,
    hook: bool,
}

fn is_git(name: &[u8]) -> bool {
    // Nix wraps some builds of Git.
    matches!(name, b"git" | b".git-wrapped" | b"git-push")
}

fn names_hook(args: &[u8]) -> bool {
    // Also when the child is the shell that runs a configured command.
    args.split(|b| *b == 0 || b.is_ascii_whitespace() || b"/'\"".contains(b))
        .any(|part| part == b"pre-push")
}

#[cfg(target_os = "linux")]
fn info(pid: u32) -> Option<Process> {
    use std::fs::File;
    use std::io::Read;

    let stat = std::fs::read(format!("/proc/{pid}/stat")).ok()?;
    // The name in parentheses can have spaces and closing parentheses in it.
    let open = stat.iter().position(|b| *b == b'(')?;
    let close = stat.iter().rposition(|b| *b == b')')?;
    let name = stat.get(open + 1..close)?;
    let fields = std::str::from_utf8(stat.get(close + 1..)?).ok()?;
    let parent = fields.split_ascii_whitespace().nth(1)?.parse().ok()?;
    let mut args = Vec::new();
    if let Ok(file) = File::open(format!("/proc/{pid}/cmdline")) {
        let _ = file.take(8192).read_to_end(&mut args);
    }
    Some(Process {
        parent,
        git: is_git(name),
        hook: names_hook(&args),
    })
}

/// Whether the push has ended, counting a Git that is waiting to be reaped as gone.
/// A problem asking the system is no evidence that the process is gone.
#[cfg(target_os = "linux")]
pub fn gone(pid: NonZeroU32) -> bool {
    match std::fs::read(format!("/proc/{pid}/stat")) {
        Err(error) => {
            error.kind() == std::io::ErrorKind::NotFound
                && std::path::Path::new("/proc/self/stat").exists()
        }
        Ok(stat) => stat
            .rsplit(|b| *b == b')')
            .next()
            .is_some_and(|tail| matches!(tail.get(1), Some(b'Z' | b'X'))),
    }
}

#[cfg(not(target_os = "linux"))]
fn ps(pid: u32, fields: &str) -> Option<std::process::Output> {
    std::process::Command::new("/bin/ps")
        .args(["-ww", "-p", &pid.to_string(), "-o", fields])
        .env_clear()
        .output()
        .ok()
}

#[cfg(not(target_os = "linux"))]
fn info(pid: u32) -> Option<Process> {
    let output = ps(pid, "ppid=,ucomm=,command=")?;
    let mut parts = output
        .stdout
        .split(|b| b.is_ascii_whitespace())
        .filter(|s| !s.is_empty());
    let parent = std::str::from_utf8(parts.next()?).ok()?.parse().ok()?;
    let git = is_git(parts.next()?);
    Some(Process {
        parent,
        git,
        hook: names_hook(&output.stdout),
    })
}

/// The largest process ID of macOS. Its `ps` fails for a larger one as it does for a mistake in its arguments.
#[cfg(target_os = "macos")]
const LARGEST: u32 = 99_999;

/// Whether the pushing Git has gone or is waiting to be reaped by its parent.
#[cfg(not(target_os = "linux"))]
pub fn gone(pid: NonZeroU32) -> bool {
    #[cfg(target_os = "macos")]
    if pid.get() > LARGEST {
        return true;
    }
    let Some(out) = ps(pid.get(), "state=") else {
        return false;
    };
    match out.status.code() {
        Some(1) => out.stdout.is_empty() && out.stderr.is_empty(),
        Some(0) => out.stdout.trim_ascii_start().starts_with(b"Z"),
        _ => false,
    }
}
