//! Putting a program, a hook or a stand-in where a test starts it. This is the one way in which a test here does that.
//!
//! A second process writes the file. Linux does not start a file that is open for writing in any process ("Text file
//! busy"), and a child that another test thread starts has a copy of every open file of this process until it runs its
//! own program. A file that this process never opens cannot be held by it.

use std::fs::File;
use std::io::Write;
use std::path::Path;
use std::process::{Child, Command, Stdio};

use crate::ceiling;

/// Writes a file that can be run. Its directory is made when it is not there.
#[track_caller]
pub fn put_program(path: &Path, content: impl AsRef<[u8]>) {
    let mut child = writer(path, Stdio::piped());
    let mut input = child.stdin.take().expect("standard input is a pipe");
    let written = input.write_all(content.as_ref());
    drop(input);
    finish(child, path);
    written.expect("the content of a program can be handed over");
}

/// Makes a copy of a program that can be run. Its directory is made when it is not there.
#[track_caller]
pub fn copy_program(from: &Path, to: &Path) {
    let from = File::open(from).expect("the program can be read");
    finish(writer(to, from.into()), to);
}

/// The process that writes what it reads.
fn writer(path: &Path, input: Stdio) -> Child {
    let script = "mkdir -p \"${1%/*}\" && cat > \"$1\" && chmod 755 \"$1\"";
    Command::new("/bin/sh")
        .envs([ceiling()])
        .args(["-c", script, "sh"])
        .arg(path)
        .stdin(input)
        .spawn()
        .expect("a shell")
}

#[track_caller]
fn finish(mut writer: Child, path: &Path) {
    let status = writer.wait().expect("the status of a child");
    assert!(status.success(), "{} was not written", path.display());
}

/// Ends every process of this group at once. True when the group was there. The `kill` of the shell is asked, in the way
/// that this shell understands: most need the `--` before a group, that of busybox takes it for a process that is not there.
/// The program `kill` does not agree with itself from one system to the next.
pub fn kill_group(leader: u32) -> bool {
    const KILL: &str =
        "if kill -s 0 -- $$ 2>/dev/null; then kill -s KILL -- \"$1\"; else kill -s KILL \"$1\"; fi";
    let sent = std::process::Command::new("/bin/sh")
        .envs([crate::ceiling()])
        .args(["-c", KILL, "sh", &format!("-{leader}")])
        .stderr(std::process::Stdio::null())
        .status();
    sent.expect("a shell starts").success()
}
