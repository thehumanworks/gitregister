//! A second process that a test can kill: this test binary, started again to run only `child`.

use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use register_host::{Host, Locked};

use crate::host;
use crate::running::Running;

const JOB: &str = "GITREGISTER_TEST_JOB";
const PLACE: &str = "GITREGISTER_TEST_PLACE";

/// How large the contents are that the job `write` alternates between.
pub const WRITTEN: usize = 300_000;

/// Starts `job` on `place` in a second process and waits until it says that it is ready.
pub fn start(job: &str, place: &str) -> Running {
    let mut command = Command::new(std::env::current_exe().unwrap());
    command.envs([crate::support::ceiling()]);
    command
        .args(["--exact", "child::child", "--nocapture"])
        .env(JOB, job)
        .env(PLACE, place)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped());
    let mut child = Running::start(&mut command);
    child
        .stdin
        .take()
        .unwrap()
        .write_all(b"for the hook")
        .unwrap();
    let mut lines = BufReader::new(child.stdout.take().unwrap()).lines();
    assert!(lines.any(|line| line.unwrap().contains("ready")));
    child
}

/// Ends a child at once, like `kill -9`.
pub fn kill(mut child: Running) {
    child.kill().unwrap();
    child.wait().unwrap();
}

/// The same for the child and everything it started.
pub fn kill_with_children(mut child: Running) {
    let kill = format!("kill -s KILL -- -{}", child.id());
    let done = Command::new("/bin/sh")
        .envs([crate::support::ceiling()])
        .args(["-c", &kill])
        .status();
    assert!(done.unwrap().success());
    child.wait().unwrap();
}

/// Not a test of its own: the body of the second process. Without a job it does nothing.
#[test]
fn child() {
    let Some(job) = std::env::var_os(JOB) else {
        return;
    };
    let place = std::env::var(PLACE).unwrap();
    let ready = || {
        println!("ready");
        std::io::stdout().flush().unwrap();
    };
    let mut host = host("/");
    match job.to_str().unwrap() {
        "lock" => {
            assert_eq!(host.try_lock(&place), Ok(Locked::Held));
            ready();
        }
        "write" => {
            ready();
            // Nobody ends it when the test itself is killed.
            let start = Instant::now();
            for byte in b"ab".iter().cycle() {
                if start.elapsed() > Duration::from_secs(300) {
                    return;
                }
                host.write_file_atomic(&place, &vec![*byte; WRITTEN])
                    .unwrap();
            }
        }
        "input" => {
            let output = host.run("cat", &[], b"").unwrap();
            assert_eq!(output.stdout, b"");
            ready();
        }
        "store" => {
            ready();
            let _ = crate::host(&place).ensure_store();
        }
        job => panic!("no job {job}"),
    }
    std::thread::sleep(Duration::from_secs(600));
}
