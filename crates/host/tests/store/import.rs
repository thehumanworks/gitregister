//! An importer that outlives its writer must get the entire stream (REQ-STORE-007, D31).

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};
use std::thread::sleep;
use std::time::{Duration, Instant};

use register_core::ledger::Ledger;
use register_core::plan::{Draft, Run};
use register_host::{Host, Locked, Repo};

use crate::make::{at, redacted, session, snapshot};
use crate::plant::{commit_at, ledger_format};
use crate::reader::gits;
use crate::running::Running;
use crate::support::{ceiling, plain_env, put_program};
use crate::{FORMATS, Fixture, hold, host, wait_until};

const PLACE: &str = "GITREGISTER_TEST_IMPORT";
const IMPORT: [&str; 3] = ["fast-import", "--depth=0", "--quiet"];
const TRANSCRIPT_BYTES: usize = 1024 * 1024;

/// A merge with two parents, and for the interruption test more than a pipeful after the merge.
fn stream(store: &str, long: bool) -> Vec<u8> {
    let commit = |n| commit_at(store, n, "records\n", None, &[ledger_format()]);
    let theirs = (commit(1), &Ledger::new());
    let text = redacted(&"a".repeat(if long { TRANSCRIPT_BYTES } else { 0 }));
    let mut draft = Draft::join(theirs, (commit(2), Ledger::new()), at(0));
    if long {
        let key = session(1);
        draft
            .add_session(&key, vec![snapshot(&key, 1, &text)])
            .unwrap();
    }
    draft.import(Run::new(1, 2, 3)).stream().unwrap().to_vec()
}

/// The writer that the test kills before Git reads its first byte.
#[test]
fn writer() {
    let Ok(place) = std::env::var(PLACE) else {
        return;
    };
    let mut host = host(&format!("{place}/code"));
    let layout = host.discover().unwrap();
    if fs::exists(format!("{place}/lock")).unwrap() {
        hold(&mut host, &layout);
    }
    let input = fs::read(format!("{place}/stream")).unwrap();
    host.git(Repo::Store, &IMPORT, &input).unwrap();
    panic!("the writer should be dead before Git answers");
}

#[test]
fn a_git_whose_writer_died_gets_the_whole_merge() {
    for git in gits() {
        for format in FORMATS {
            for locked in [true, false] {
                let mut fixture = Fixture::new(format);
                let dir = &fixture.dir;
                let place = dir.path().to_str().unwrap();
                let input = stream(&fixture.layout.store(), true);
                fs::write(dir.at("stream"), input).unwrap();
                if locked {
                    fs::write(dir.at("lock"), b"").unwrap();
                }
                // Give a broken writer no opportunity to make Git spin on a short merge.
                let git = git.display();
                let script = format!(
                    "#!/bin/sh
                    for arg; do [ \"$arg\" = fast-import ] && stop=yes; done
                    [ -z \"$stop\" ] && exec '{git}' \"$@\"
                    cd_here='{place}'
                    : > \"$cd_here/waiting\"
                    n=0
                    while [ -d \"$cd_here\" ] && [ ! -e \"$cd_here/go\" ]; do
                        n=$((n + 1)); [ $n -gt 12000 ] && exit 99; sleep 0.01
                    done
                    if [ -f /dev/fd/0 ]; then
                        # Like stdout, a pipe for diagnostics has lost its reader. Even
                        # quiet Git can print a graft hint. Keep fd 2 when it holds the lock.
                        [ -e \"$cd_here/lock\" ] || exec 2>/dev/null
                        '{git}' \"$@\" > \"$cd_here/ids\"
                        echo $? > \"$cd_here/end\"
                    else
                        echo pipe > \"$cd_here/end\"
                    fi"
                );
                put_program(dir.at("bin/git"), script, 0o755);
                let mut command = Command::new(std::env::current_exe().unwrap());
                let path = std::env::var("PATH").unwrap();
                command
                    .args(["--exact", "import::writer"])
                    .envs([ceiling()])
                    .env("PATH", format!("{place}/bin:{path}"))
                    .env(PLACE, place);
                let mut child = Running::start(&mut command);
                wait_until("the importer", || {
                    assert!(child.try_wait().unwrap().is_none());
                    fs::exists(dir.at("waiting")).unwrap()
                });
                child.kill().unwrap();
                child.wait().unwrap();
                let lock = fixture.layout.lock();
                if locked {
                    assert_eq!(fixture.host.try_lock(&lock), Ok(Locked::Busy));
                }
                fs::write(dir.at("go"), b"").unwrap();
                wait_until("Git to finish", || {
                    fs::read_to_string(dir.at("end")).is_ok_and(|s| s.ends_with('\n'))
                });
                assert_eq!(fs::read_to_string(dir.at("end")).unwrap(), "0\n");
                hold(&mut fixture.host, &fixture.layout);
                let ids = fs::read_to_string(dir.at("ids")).unwrap();
                assert_eq!(ids.lines().count(), 2);
                let merge = ids.lines().next().unwrap();
                let parents = fixture.git(&["log", "-1", "--format=%P", merge]);
                assert_eq!(parents.split_whitespace().count(), 2);
                let session = ids.lines().nth(1).unwrap();
                let tree = format!("{session}:snapshots");
                let snapshot = fixture.git(&["ls-tree", "--name-only", &tree]);
                let path = format!("{tree}/{}/transcript", snapshot.trim_end());
                let text = fixture.git(&["cat-file", "blob", &path]);
                assert_eq!(text.len(), TRANSCRIPT_BYTES);
                assert!(text.bytes().all(|byte| byte == b'a'));
            }
        }
    }
}

// Like the other measurements, run on request. The number belongs to Git, not to gitregister.
// No raw prefix is ever sent to an unbounded Git. In particular a cut inside the second
// parent's ID can make Git grow indefinitely. Fail closed if the shell cannot set the limit.
#[test]
fn measure_what_git_does_at_every_cut_of_a_merge() {
    if std::env::var_os("GITREGISTER_MEASURE").is_none() {
        return;
    }
    for git in gits() {
        let fixture = Fixture::new("sha1");
        let store = fixture.layout.store();
        let input = stream(&store, false);
        let mut late = vec![];
        for cut in 0..=input.len() {
            let mut command = Command::new("/bin/sh");
            command
                .env_clear()
                .envs(plain_env(fixture.dir.path()))
                .current_dir(&store)
                .args(["-c", "ulimit -v 131072 || exit 99; exec \"$@\"", "sh"])
                .arg(&git)
                .args(IMPORT)
                .stdin(Stdio::piped())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            let mut child = Running::start(&mut command);
            child
                .stdin
                .take()
                .unwrap()
                .write_all(&input[..cut])
                .unwrap();
            let start = Instant::now();
            let limit = if cut == input.len() {
                crate::PATIENCE
            } else {
                Duration::from_millis(500)
            };
            loop {
                if let Some(status) = child.try_wait().unwrap() {
                    assert_ne!(status.code(), Some(99));
                    if cut == input.len() {
                        assert!(status.success());
                    }
                    break;
                }
                if start.elapsed() > limit {
                    child.kill().unwrap();
                    child.wait().unwrap();
                    late.push(cut);
                    assert!(cut < input.len());
                    break;
                }
                sleep(Duration::from_millis(2));
            }
        }
        println!(
            "{}: waited half a second for cuts {late:?} of {}",
            git.display(),
            input.len()
        );
    }
}
