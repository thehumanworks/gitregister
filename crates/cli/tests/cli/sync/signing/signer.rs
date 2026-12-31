//! A key of the test, and a program that signs with it and can wait for the test as for a person.

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use register_cli::Machine;

use super::super::*;
use crate::support::put_program;

/// What the program does when it is asked: it signs, it says no, or it ends well and has signed nothing, or written something
/// that is no signature.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Says {
    Yes,
    No,
    Nothing,
    Rubbish,
}

impl Says {
    fn word(self) -> &'static str {
        match self {
            Says::Yes => "yes",
            Says::No => "no",
            Says::Nothing => "nothing",
            Says::Rubbish => "rubbish",
        }
    }
}

/// The program that signs. It writes down each commit that it is asked to sign, in a file with a number. While there is a file
/// `waits` it ends only with an answer for that number, or when the directory of the test is gone.
const PROGRAM: &str = r#"#!/bin/sh
d='DIR'
[ "$2" = sign ] || exec ssh-keygen "$@"
for last; do :; done
n=1
while ! mkdir "$d/asked/$n" 2>/dev/null; do
    [ -d "$d/asked/$n" ] && [ "$n" -lt 10000 ] || exit 1
    n=$((n + 1))
done
cp "$last" "$d/asked/$n/new" && mv "$d/asked/$n/new" "$d/asked/$n/commit"
i=0
while [ -e "$d/waits" ] && [ ! -e "$d/answers/$n" ]; do
    [ -d "$d" ] && [ "$i" -lt 30000 ] || exit 1
    i=$((i + 1))
    sleep 0.01 || exit 1
done
says=$(cat "$d/answers/$n" 2>/dev/null || cat "$d/says")
case "$says" in
no) echo "the key said no" >&2; exit 1 ;;
nothing) exit 0 ;;
rubbish) echo "rubbish" > "$last.sig"; exit 0 ;;
esac
exec ssh-keygen "$@"
"#;

// A killed test can lose its directory before the first request. A second
// mkdir would have spun forever. Count attempts so even the old code exits.
#[test]
fn a_signing_helper_gives_up_when_its_directory_is_gone() {
    let dir = crate::TempDir::new();
    let program = PROGRAM.replace("DIR", &dir.at("gone"));
    let script = format!(
        "calls=0; mkdir() {{ calls=$((calls + 1)); [ $calls -le 1 ] || exit 99; return 1; }}\n{program}"
    );
    let status = std::process::Command::new("/bin/sh")
        .args(["-c", &script, "sh", "-Y", "sign"])
        .status()
        .unwrap();
    assert_eq!(status.code(), Some(1));
}

/// The user of a clone whose Git signs every commit with an SSH key of the test.
pub struct Signer {
    dir: String,
    config: String,
}

impl Signer {
    pub fn of(fixture: &Fixture) -> Signer {
        let dir = fixture.dir.at("signer");
        let home = fixture.dir.at("home");
        for directory in [&home, &format!("{dir}/asked"), &format!("{dir}/answers")] {
            fs::create_dir_all(directory).unwrap();
        }
        let signer = Signer {
            config: format!("{home}/.gitconfig"),
            dir,
        };
        let key = signer.at("key");
        let made = std::process::Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", "a test", "-f", &key])
            .envs([crate::support::ceiling()])
            .status();
        assert!(made.unwrap().success());
        let public = fs::read_to_string(format!("{key}.pub")).unwrap();
        fs::write(signer.at("allowed"), format!("somebody {public}")).unwrap();
        put_program(
            signer.at("sign"),
            PROGRAM.replace("DIR", &signer.dir),
            0o755,
        );
        signer.says(Says::Yes);
        for (name, value) in [
            ("gpg.format", "ssh"),
            ("user.signingkey", &key),
            ("gpg.ssh.program", &signer.at("sign")),
            ("commit.gpgsign", "true"),
        ] {
            signer.set(name, value);
        }
        signer
    }

    pub fn at(&self, name: &str) -> String {
        format!("{}/{name}", self.dir)
    }

    /// Changes the configuration of the user.
    pub fn set(&self, name: &str, value: &str) {
        git("/", &["config", "--file", &self.config, name, value]);
    }

    pub fn unset(&self, name: &str) {
        git("/", &["config", "--file", &self.config, "--unset", name]);
    }

    /// What the program does when nobody answers for it.
    pub fn says(&self, says: Says) {
        fs::write(self.at("says"), says.word()).unwrap();
    }

    /// The commits that it was asked to sign, without the lines that have a time.
    pub fn asked(&self) -> Vec<String> {
        let commits = (1..).map_while(|number| self.commit(number));
        let without_time = |commit: String| -> String {
            let is_time =
                |line: &&str| line.starts_with("author ") || line.starts_with("committer ");
            commit
                .lines()
                .filter(|line| !is_time(line))
                .collect::<Vec<_>>()
                .join("\n")
        };
        commits.map(without_time).collect()
    }

    fn commit(&self, number: usize) -> Option<String> {
        fs::read_to_string(self.at(&format!("asked/{number}/commit"))).ok()
    }

    /// Ends the wait of the program for this number.
    pub fn answer(&self, number: usize, says: Says) {
        self.answers()(number, says);
    }

    /// The same for somebody who does not have the key itself.
    pub fn answers(&self) -> impl Fn(usize, Says) + 'static {
        let dir = self.at("answers");
        move |number, says| {
            let answer = format!("{dir}/{number}");
            fs::write(format!("{answer}.new"), says.word()).unwrap();
            fs::rename(format!("{answer}.new"), answer).unwrap();
        }
    }

    /// Lets the program wait for an answer from now on.
    pub fn waits(&self) {
        fs::write(self.at("waits"), "").unwrap();
    }

    fn waits_no_more(&self) {
        let _ = fs::remove_file(self.at("waits"));
    }

    /// Waits until the program is asked for this time.
    pub fn wait_for(&self, number: usize) {
        crate::install::drained::wait_until("the key to be asked", || {
            self.commit(number).is_some()
        });
    }

    /// Runs a command, and each time that the program is asked, `meanwhile` with the number of that time. The program waits
    /// until that has given its answer.
    pub fn run_beside(
        &self,
        machine: impl Machine,
        arguments: &[&str],
        mut meanwhile: impl FnMut(usize) -> Says + Send,
    ) -> Ran {
        /// Ends the wait of both sides, also when one of them fails.
        struct Ends<'a>(&'a Signer, &'a AtomicBool);
        impl Drop for Ends<'_> {
            fn drop(&mut self) {
                self.1.store(true, Ordering::SeqCst);
                self.0.waits_no_more();
            }
        }
        let before = self.asked().len();
        self.waits();
        let is_over = AtomicBool::new(false);
        thread::scope(|scope| {
            let beside = scope.spawn(|| {
                let _ends = Ends(self, &is_over);
                let mut number = before + 1;
                while !is_over.load(Ordering::SeqCst) {
                    if self.commit(number).is_some() {
                        let says = meanwhile(number - before);
                        self.answer(number, says);
                        number += 1;
                    }
                    thread::sleep(Duration::from_millis(2));
                }
            });
            let ran = {
                let _ends = Ends(self, &is_over);
                run_on(arguments, machine)
            };
            beside.join().unwrap();
            ran
        })
    }
}

impl Two {
    /// Two clones that share at this level, and the key of the user of the first one.
    pub fn signing(level: &str, git_program: &Path) -> (Two, Signer) {
        let two = Two::sharing(level, git_program.to_path_buf());
        let signer = Signer::of(&two.a);
        (two, signer)
    }

    /// Runs `sync` in the first clone beside something else, checks the status, and gives what is said about `origin`.
    #[track_caller]
    pub fn sync_beside(
        &self,
        signer: &Signer,
        status: u8,
        meanwhile: impl FnMut(usize) -> Says + Send,
    ) -> Json {
        let mut machine = self.machine(&self.a);
        let ran = signer.run_beside(&mut machine, &["sync", "origin", "--json"], meanwhile);
        assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
        about(&ran, "origin")
    }

    /// Whether the remote has everything that its refs lead to.
    #[track_caller]
    pub fn remote_is_whole(&self) {
        git(&self.remote, &["fsck", "--strict", "--no-dangling"]);
    }

    /// The commits of the ledger of the remote, the newest first.
    pub fn published(&self) -> Vec<String> {
        match self.refs().iter().any(|(name, _)| name == LEDGER_REF) {
            true => {
                let commits = git(&self.remote, &["rev-list", LEDGER_REF]);
                commits.lines().map(str::to_string).collect()
            }
            false => Vec::new(),
        }
    }

    /// Whether Git finds the signature of this commit of the remote good.
    #[track_caller]
    pub fn is_signed_well(&self, signer: &Signer, commit: &str) {
        let allowed = format!("gpg.ssh.allowedSignersFile={}", signer.at("allowed"));
        git(&self.remote, &["-c", &allowed, "verify-commit", commit]);
    }
}

/// Whether nothing is left of the directory of any run.
pub fn no_directory(fixture: &Fixture) -> bool {
    let signing = format!("{}/signing", fixture.register());
    fs::read_dir(signing).map_or(true, |mut entries| entries.next().is_none())
}

/// Adds records to the ledger as a command does, which has the lock meanwhile.
pub fn add_with_lock(fixture: &Fixture, records: Vec<Record>) {
    let (mut host, layout) = (real(&fixture.code), fixture.layout());
    crate::take(&mut host, &layout.lock());
    let limits = register_host::Limits::default();
    let mut store = register_host::Store::new(&mut host, &layout, limits);
    let head = store.ledger_head().unwrap();
    let plan = crate::make::adding(head, records);
    let done = store.apply(&plan, register_host::Locked::Held);
    assert!(
        matches!(done, Ok(register_host::Applied::Done(_))),
        "{done:?}"
    );
    register_host::Host::unlock(&mut host, &layout.lock()).unwrap();
}

/// Takes out of the store what no ref leads to, as a removal does.
pub fn remove_unreachable(fixture: &Fixture) {
    git(fixture.store(), &["gc", "-q", "--prune=now"]);
}
