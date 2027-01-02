//! The commit that a remote gets as its ledger, signed by the user's Git with a key of the test, and why it is not made.

mod commands;

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, Permissions};
use std::os::unix::fs::PermissionsExt;
use std::process::Command;
use std::time::Duration;

use register_core::check::{History, Signature};
use register_core::event::RemoteName;
use register_core::ids::{CommitId, Time};
use register_core::sync::sign::{Key, SETTINGS, Settings, ToSign, TreeId};
use register_host::{
    Host, HostError, Leftover, Limits, Locked, NotSigned, Repo, Signed, Store, StoreError,
};

use crate::support::{git, plain_env};
use crate::{Clone, Field, assert_same, each_git, script};

const FORMATS: [&str; 2] = ["sha1", "sha256"];
const AT: u64 = 1_766_430_000;

impl Field {
    /// Makes a key without a password, and has Git accept what it signs. Gives the path of the key.
    pub fn accepted_key(&self, name: &str) -> String {
        let key = self.key(name);
        let public = fs::read_to_string(format!("{key}.pub")).unwrap();
        let allowed = self.at("allowed");
        let before = fs::read_to_string(&allowed).unwrap_or_default();
        fs::write(&allowed, format!("{before}* {public}")).unwrap();
        key
    }

    /// Makes a key, which nobody accepts.
    pub fn key(&self, name: &str) -> String {
        let key = self.at(name);
        let home = self.dir.at("home");
        let made = Command::new("ssh-keygen")
            .args(["-q", "-t", "ed25519", "-N", "", "-C", name, "-f", &key])
            .env_clear()
            .envs(plain_env(home.as_ref()))
            .status();
        assert!(made.unwrap().success());
        key
    }

    /// Has the user sign with SSH, and accept the keys of [`Field::accepted_key`].
    pub fn sign_with_ssh(&self) {
        self.configure("gpg.format", "ssh");
        self.configure("gpg.ssh.allowedSignersFile", &self.at("allowed"));
    }
}

/// What a program does that signs nothing and says so nowhere: it writes rubbish where the signature belongs.
const RUBBISH: &str = "for last; do :; done; echo rubbish > \"$last.sig\"";

/// The key that the configuration of the user names.
fn key_of(clone: &mut Clone) -> Key {
    let args = ["config", "--get-regexp", "-z", SETTINGS];
    let printed = clone.host.git(Repo::Code, &args, b"").unwrap();
    Settings::read(&printed.stdout).key()
}

/// A key with this name, as `user.signingkey` would give it.
pub fn named(name: &str) -> Key {
    Settings::read(format!("user.signingkey\n{name}\0").as_bytes()).key()
}

impl Clone {
    pub fn store(&mut self) -> Store<'_, register_host::RealHost> {
        Store::new(&mut self.host, &self.layout, Limits::default())
    }

    /// The commit to make, with the tree of a commit in the store, in the directory in which Git is to make it.
    pub fn prepared(&mut self, like: &CommitId, parent: Option<&CommitId>, key: Key) -> ToSign {
        self.prepared_at(AT, like, parent, key)
    }

    fn prepared_at(
        &mut self,
        at: u64,
        like: &CommitId,
        parent: Option<&CommitId>,
        key: Key,
    ) -> ToSign {
        let at = Time::new(at).unwrap();
        let mut store = self.store();
        let tree = store.tree_id(like).unwrap();
        let prepared = store.prepare_to_sign(tree, parent.cloned(), at, key, Locked::Held);
        prepared.unwrap()
    }

    /// The signed commit with the tree of a commit in the store, which has it afterwards.
    pub fn signed(&mut self, like: &CommitId, parent: Option<&CommitId>, key: Key) -> CommitId {
        let wanted = self.prepared(like, parent, key);
        let signed = self.sign(wanted).unwrap();
        self.store().bring_in(&signed, Locked::Held).unwrap()
    }

    /// Has Git make a commit, and does not care how long that takes.
    fn sign(&mut self, wanted: ToSign) -> Result<Signed, NotSigned> {
        let signed = self.store().sign(&wanted, &mut || {});
        self.store().leave(&wanted);
        signed
    }

    /// The directory in which Git is to make a commit.
    fn own(&self, wanted: &ToSign) -> String {
        format!("{}/{}", self.layout.signing(), wanted.place.name())
    }

    /// The directories in which Git is to make a commit, or was.
    fn all_own(&self) -> Vec<String> {
        let entries = fs::read_dir(self.layout.signing()).unwrap();
        let paths = entries.map(|entry| entry.unwrap().path().display().to_string());
        paths.collect()
    }

    /// Whether the store has this object.
    fn has(&mut self, id: &str) -> bool {
        self.store().measure(&[id.to_string()]).unwrap()[0].is_some()
    }

    /// Takes away everything that no ref leads to, as a removal does (ARCHITECTURE section 5.6).
    fn remove_unreferenced(&self) {
        git(self.layout.store(), &["gc", "-q", "--prune=now"]);
    }

    fn text(&self, commit: &CommitId) -> String {
        git(
            self.layout.store(),
            &["cat-file", "commit", commit.as_str()],
        )
    }

    /// What Git says of the only commit of a ledger.
    fn signature(&mut self, commit: &CommitId) -> Signature {
        let heads = BTreeMap::from([("origin".to_string(), Some(commit.clone()))]);
        let found = self
            .store()
            .signatures(&heads, &BTreeMap::new(), &BTreeSet::new());
        let found = found.unwrap().unwrap();
        match &found.ledgers[0].history {
            History::Whole(commits) => commits[0].1,
            History::NotRead => panic!("not read"),
        }
    }
}

// REQ-LEDGER-004, REQ-STORE-004, REQ-PRIV-005: the commit is in the store, signed by the key of the user, and names nobody,
// whatever the environment and the configuration say. The code repository is as it was.
#[test]
fn the_users_git_signs_the_commit_that_was_asked_for() {
    each_git(|program| {
        for format in FORMATS {
            let field = Field::new(program, format);
            field.sign_with_ssh();
            let key = field.accepted_key("key");
            field.configure("user.signingkey", &key);
            field.configure("i18n.commitEncoding", "ISO-8859-1");
            field.configure("commit.gpgsign", "true");
            field.configure("trace2.normalTarget", "2");
            let code = field.clone("a").code;
            let mut a = field.open_with(
                &code,
                &[
                    ("GIT_AUTHOR_NAME", "A U Thor"),
                    ("GIT_AUTHOR_EMAIL", "a@example.com"),
                    ("GIT_AUTHOR_DATE", "1 +0200"),
                    ("GIT_COMMITTER_NAME", "C O Mitter"),
                    ("GIT_COMMITTER_EMAIL", "c@example.com"),
                    ("GIT_COMMITTER_DATE", "2 +0200"),
                    ("GIT_OBJECT_DIRECTORY", &format!("{code}/.git/objects")),
                    ("GIT_TRACE", "1"),
                ],
            );
            let before = a.footprint();
            let one = a.commit(&[("one", "1\n")], &[]);
            let two = a.commit(&[("one", "1\n"), ("two", "2\n")], &[&one]);
            let key = key_of(&mut a);
            let mut parent = None;
            // The first one of a remote, and one after it, at the ends of what a time can be.
            for (like, at) in [(&one, 0), (&two, AT), (&two, 99_999_999_999)] {
                let asked = a.prepared_at(at, like, parent.as_ref(), key.clone());
                let (own, tree) = (a.own(&asked), asked.tree.clone());
                assert_eq!(a.all_own(), [own.as_str()]);
                // Private, as everything in the register.
                for (path, expected) in [
                    (a.layout.signing(), 0o700),
                    (own.clone(), 0o700),
                    (format!("{own}/lock"), 0o600),
                ] {
                    let mode = fs::metadata(&path).unwrap().permissions().mode();
                    assert_eq!(mode & 0o7777, expected, "{path}");
                }
                let in_store = git(a.layout.store(), &["count-objects", "-v"]);
                let signed = a.sign(asked).unwrap();
                assert!(signed.is_of(&tree, parent.as_ref()));
                assert!(!signed.is_of(&tree, Some(&one)));
                // Until it is brought in, the store is as it was, and the directory is gone already.
                assert_eq!(git(a.layout.store(), &["count-objects", "-v"]), in_store);
                assert!(a.all_own().is_empty());
                let made = a.store().bring_in(&signed, Locked::Held).unwrap();
                // Once more is the same.
                assert_eq!(a.store().bring_in(&signed, Locked::Held), Ok(made.clone()));
                assert_eq!(
                    a.store().bring_in(&signed, Locked::Busy),
                    Err(StoreError::Busy)
                );
                let who = format!("gitregister <gitregister@localhost> {at} +0000");
                let text = a.text(&made);
                let (head, signature) = text.split_once("\ngpgsig").unwrap();
                let parents = parent.map(|id: CommitId| format!("\nparent {}", id.as_str()));
                let expected = format!(
                    "tree {}{}\nauthor {who}\ncommitter {who}",
                    tree.as_str(),
                    parents.unwrap_or_default()
                );
                assert_eq!(head, expected);
                assert!(signature.ends_with("-----END SSH SIGNATURE-----\n\npublish\n"));
                assert_eq!(a.signature(&made), Signature::Accepted);
                parent = Some(made);
            }
            assert_eq!(git(a.layout.store(), &["for-each-ref"]), "");
            assert_same(&before, &a.footprint());
        }
    });
}

// REQ-LEDGER-004, REQ-NFR-008: every way in which the key, the program or the configuration of the user fails is told from
// the others. With Git 2.34 a program that writes nothing and ends well gives an unsigned commit and the status 0.
#[test]
fn a_failure_of_the_key_has_the_words_of_git() {
    each_git(|program| {
        for format in FORMATS {
            let field = Field::new(program, format);
            field.sign_with_ssh();
            let key = field.accepted_key("key");
            let mut a = field.clone("a");
            let before = a.footprint();
            let one = a.commit(&[("one", "1\n")], &[]);
            let no_key = format!("{key}-not-there");
            let (nowhere, rubbish) = (field.at("nowhere"), field.at("rubbish"));
            script(&rubbish, RUBBISH);
            let is_old = !program.is_empty();
            // The words that Git or the program has for it, where both versions have some.
            let cases: [(&str, &[&str], &str); 7] = [
                (&no_key, &[], "not-there"),
                (&key, &["gpg.ssh.program=false"], ""),
                (&key, &["gpg.ssh.program=true"], ""),
                (&key, &[&format!("gpg.ssh.program={rubbish}")], ""),
                (&key, &[&format!("gpg.ssh.program={nowhere}")], "nowhere"),
                (&key, &["gpg.format=nonsense"], "nonsense"),
                // Nothing says which key: no agent and no command are there to be asked.
                ("", &[], "gpg.ssh.defaultKeyCommand"),
            ];
            for (key, settings, said) in cases {
                for setting in settings {
                    let (name, value) = setting.split_once('=').unwrap();
                    git(&a.code, &["config", name, value]);
                }
                let asked = a.prepared(&one, Some(&one), named(key));
                let failed = a.sign(asked).unwrap_err();
                assert!(a.all_own().is_empty());
                let without_a_word = match settings {
                    ["gpg.ssh.program=true"] => is_old,
                    [setting] => setting.ends_with("/rubbish"),
                    _ => false,
                };
                let words = match (&failed, without_a_word) {
                    (NotSigned::ByGit { words }, false) => words,
                    (NotSigned::Nothing { words }, true) => words,
                    _ => panic!("{key} {settings:?}: {failed:?}"),
                };
                assert!(words.contains(said), "{settings:?}: {words}");
                // They are for whoever escapes them.
                let shown = format!("{failed:?} {failed}");
                assert!(!shown.contains("not-there") && !shown.contains("nonsense"));
                for setting in settings {
                    let (name, _) = setting.split_once('=').unwrap();
                    git(&a.code, &["config", "--unset", name]);
                }
            }
            assert_same(&before, &a.footprint());
        }
    });
}

// REQ-LEDGER-004, DECISIONS D99: a removal takes the tree and the parent out of the store while the key waits. Git needs neither
// there, so what comes of it is what the key says.
// model: Signing.OnlyTheKeysFailureIsRemembered
#[test]
fn what_goes_from_the_store_meanwhile_does_not_matter() {
    each_git(|program| {
        for format in FORMATS {
            let field = Field::new(program, format);
            field.sign_with_ssh();
            let key = field.accepted_key("key");
            let mut a = field.clone("a");
            let one = a.commit(&[("one", "1\n")], &[]);
            let two = a.commit(&[("two", "2\n")], &[]);
            let good = a.prepared(&two, Some(&one), named(&key));
            let bad = a.prepared(&two, Some(&one), named("/not/there"));
            let tree = good.tree.clone();
            a.remove_unreferenced();
            assert!(!a.has(tree.as_str()) && !a.has(one.as_str()));
            let failed = a.sign(bad).unwrap_err();
            assert!(matches!(failed, NotSigned::ByGit { .. }), "{failed:?}");
            let signed = a.sign(good).unwrap();
            let made = a.store().bring_in(&signed, Locked::Held).unwrap();
            assert!(a.has(made.as_str()) && !a.has(tree.as_str()));
        }
    });
}

// REQ-LEDGER-004: what is not in the store is not signed, and leaves nothing.
#[test]
fn a_tree_or_a_parent_that_is_not_there_is_not_prepared() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let tree = a.store().tree_id(&one).unwrap();
        // A commit and a tree that only the code repository has are not in the store.
        let head = git(&a.code, &["rev-parse", "HEAD", "HEAD^{tree}"]);
        let (head, of_head) = head.trim_end().split_once('\n').unwrap();
        let absent = "0123456789012345678901234567890123456789";
        for (tree, parent) in [
            (absent, one.as_str()),
            (tree.as_str(), absent),
            (of_head, one.as_str()),
            (tree.as_str(), head),
        ] {
            let (tree, parent) = (TreeId::new(tree).unwrap(), CommitId::new(parent));
            let at = Time::new(AT).unwrap();
            let mut store = a.store();
            let failed = store.prepare_to_sign(tree, parent, at, named("x"), Locked::Held);
            let Err(StoreError::Host(HostError::GitFailed { operation, .. })) = failed else {
                panic!("{:?}", failed.map(|_| ()));
            };
            assert_eq!(operation, "pack-objects");
            assert!(a.all_own().is_empty());
        }
        let at = Time::new(AT).unwrap();
        let busy = a
            .store()
            .prepare_to_sign(tree, None, at, named("x"), Locked::Busy);
        assert_eq!(busy.map(|_| ()), Err(StoreError::Busy));
    });
}

// REQ-LEDGER-004: a directory that is gone, or that takes no file any more, is no fault of the key either.
#[test]
fn a_directory_that_is_gone_or_closed_is_the_failure() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        field.sign_with_ssh();
        let key = field.accepted_key("key");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        for key in [key.as_str(), "/not/there"] {
            let asked = a.prepared(&one, None, named(key));
            fs::remove_dir_all(a.own(&asked)).unwrap();
            assert_eq!(a.sign(asked), Err(NotSigned::Gone));
            // Nobody makes it again.
            assert!(a.all_own().is_empty());

            let asked = a.prepared(&one, None, named(key));
            let own = a.own(&asked);
            fs::set_permissions(&own, Permissions::from_mode(0o500)).unwrap();
            assert_eq!(a.sign(asked), Err(NotSigned::Gone));
            fs::set_permissions(&own, Permissions::from_mode(0o700)).unwrap();
            // What could not be removed is a leftover, and goes with the next writer.
            // A program that another test starts can have a copy of its lock for a moment.
            let mut found = a.store().leftovers(Locked::Held).unwrap();
            crate::wait_until("the lock", || {
                found = a.store().leftovers(Locked::Held).unwrap();
                found.of(Leftover::Signature) == 1
            });
            let tidied = a.store().tidy(Locked::Held).unwrap();
            assert_eq!((tidied.removed, tidied.problem), (found, None));
            assert!(a.all_own().is_empty());
        }

        let asked = a.prepared(&one, None, named(&key));
        fs::remove_dir_all(a.layout.store()).unwrap();
        let gone = NotSigned::Host(HostError::NoStore);
        assert_eq!(a.sign(asked), Err(gone));
    });
}

// REQ-STORE-007, DECISIONS D99: whoever takes leftovers away leaves the directory of a run at work, and takes that of one that
// was killed. Without locks its age decides.
// model: Signing.NothingStaysOfAKilledRun
#[test]
fn the_directory_of_a_run_at_work_stays() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        let asked = a.prepared(&one, None, named("x"));
        let own = a.own(&asked);
        let strange = format!("{}/of-a-newer-version", a.layout.signing());
        fs::create_dir(&strange).unwrap();
        let mut other = field.open(&a.code);
        for lock in [Locked::Held, Locked::Unsupported] {
            assert!(other.store().leftovers(lock).unwrap().is_empty());
            let tidied = other.store().tidy(lock).unwrap();
            assert!(tidied.removed.is_empty() && tidied.problem.is_none());
        }
        assert!(other.store().tidy_undisturbed().unwrap().removed.is_empty());
        assert!(fs::exists(format!("{own}/pack")).unwrap());

        // The run ends, and the system takes its lock.
        drop(a);
        let count = |clone: &mut Clone, lock| {
            let found = clone.store().leftovers(lock).unwrap();
            found.of(Leftover::Signature)
        };
        assert_eq!(count(&mut other, Locked::Unsupported), 0);
        crate::wait_until("the lock", || count(&mut other, Locked::Held) == 1);
        let tidied = other.store().tidy(Locked::Held).unwrap();
        assert_eq!(tidied.removed.of(Leftover::Signature), 1);
        assert_eq!(other.all_own(), [strange]);
    });
}

// REQ-LEDGER-004, REQ-NFR-006: the status of Git alone is never believed.
// model: Signing.NothingUnsignedLands
#[test]
fn another_commit_than_the_one_that_was_asked_for_is_not_taken() {
    let field = Field::new("", "sha1");
    field.sign_with_ssh();
    let key = field.accepted_key("key");
    let real = field.real_git();
    let code = field.clone("a").code;
    script(&field.at("bin/git"), &format!("exec '{real}' \"$@\""));
    let path = format!("{}:{}", field.at("bin"), field.path());
    let mut a = field.open_with(&code, &[("PATH", &path)]);
    let one = a.commit(&[("one", "1\n")], &[]);
    let tree = a.store().tree_id(&one).unwrap();
    let absent = "0123456789012345678901234567890123456789";
    let cases = [
        ("export GIT_AUTHOR_NAME=other".to_string(), false),
        ("export GIT_COMMITTER_DATE='@1 +0000'".to_string(), false),
        ("echo; exit 0".to_string(), false),
        (format!("echo {}; exit 0", tree.as_str()), false),
        (format!("echo {} {0}; exit 0", one.as_str()), false),
        (format!("echo {}; exit 0", one.as_str()), false),
        (format!("echo {absent}; exit 0"), false),
        ("rm -r \"$GIT_OBJECT_DIRECTORY\"; exit 1".to_string(), true),
        ("rm -r \"$GIT_OBJECT_DIRECTORY\"; exit 0".to_string(), true),
    ];
    for (instead, is_gone) in cases {
        let body = format!("case \"$*\" in *commit-tree*) {instead};; esac; exec '{real}' \"$@\"");
        script(&field.at("bin/git"), &body);
        let asked = a.prepared(&one, Some(&one), named(&key));
        let failed = a.sign(asked).unwrap_err();
        match is_gone {
            true => assert_eq!(failed, NotSigned::Gone, "{instead}"),
            false => assert!(matches!(failed, NotSigned::ByGit { .. }), "{instead}"),
        }
    }
}

// REQ-LEDGER-004: who waits for Git hears of it while Git still waits for the key, and once. The program ends only when that was
// told. A program that is done in time is not told of.
#[test]
fn a_key_that_takes_its_time_is_told_while_git_waits() {
    each_git(|program| {
        let field = Field::new(program, "sha1");
        field.sign_with_ssh();
        let key = field.accepted_key("key");
        let (told, waits) = (field.at("told"), field.at("waits"));
        script(
            &waits,
            &format!("until [ -e '{told}' ]; do sleep 0.01; done; exec ssh-keygen \"$@\""),
        );
        field.configure("gpg.ssh.program", &waits);
        let mut a = field.clone("a");
        let one = a.commit(&[("one", "1\n")], &[]);
        for (patience, expected) in [
            (Duration::ZERO, 1),
            (Duration::from_millis(30), 1),
            (Duration::from_secs(3600), 0),
        ] {
            a.host = field.open(&a.code).host.with_patience(patience);
            let asked = a.prepared(&one, None, named(&key));
            // The third time the file is there already.
            let mut count = 0;
            let signed = a.store().sign(&asked, &mut || {
                count += 1;
                fs::write(&told, "").unwrap();
            });
            a.store().leave(&asked);
            let made = a.store().bring_in(&signed.unwrap(), Locked::Held).unwrap();
            assert!(a.store().is_signed(&made).unwrap());
            assert_eq!(count, expected, "{patience:?}");
            if patience.is_zero() {
                fs::remove_file(&told).unwrap();
            }
        }
        assert!(!a.store().is_signed(&one).unwrap());
    });
}

// REQ-LEDGER-004: what the program that signs prints is no matter of the signature, as it is none for the commits of the user, and
// neither is a program that it leaves behind. With SSH both have the output of Git.
#[test]
fn what_the_program_prints_or_leaves_behind_does_not_matter() {
    each_git(|program| {
        for format in FORMATS {
            let field = Field::new(program, format);
            field.sign_with_ssh();
            let key = field.accepted_key("key");
            let (signs, over, late) = (field.at("signs"), field.at("over"), field.at("late"));
            field.configure("gpg.ssh.program", &signs);
            let mut a = field.clone("a");
            let one = a.commit(&[("one", "1\n")], &[]);
            // It ends when the test says so, and writes a file when that took far too long.
            let behind = format!(
                "(n=0; until [ -e '{over}' ]; do n=$((n + 1)); [ $n -lt 1000 ] || {{ : > '{late}'; exit; }}; sleep 0.01; done) 2>/dev/null </dev/null &"
            );
            let much = "head -c 300000 /dev/zero | tr '\\0' x; echo";
            for (before, after) in [
                ("echo hello", ""),
                ("printf hello", ""),
                ("", "echo bye"),
                (much, ""),
                (&behind, ""),
            ] {
                let body = format!(
                    "[ \"$2\" = sign ] || exec ssh-keygen \"$@\"\n{before}\nssh-keygen \"$@\" || exit 1\n{after}"
                );
                script(&signs, &body);
                a.host = field
                    .open(&a.code)
                    .host
                    .with_patience(Duration::from_secs(30));
                let asked = a.prepared(&one, None, named(&key));
                let mut count = 0;
                let signed = a.store().sign(&asked, &mut || count += 1);
                a.store().leave(&asked);
                assert!(!fs::exists(&late).unwrap(), "it was waited for");
                assert_eq!(count, 0, "nobody was waited for: {before}{after}");
                let made = a.store().bring_in(&signed.unwrap(), Locked::Held).unwrap();
                assert_eq!(a.signature(&made), Signature::Accepted);
                assert!(a.all_own().is_empty());
            }
            fs::write(&over, "").unwrap();
        }
    });
}

// REQ-STORE-007, REQ-LEDGER-004: a run that is killed while it writes the first file of its directory leaves that under a name that
// no listing shows. It goes with the directory, which would otherwise stay for good and make every `repair` fail.
// model: Signing.NothingStaysOfAKilledRun
#[test]
fn the_directory_of_a_run_that_was_killed_as_it_began_goes() {
    let field = Field::new("", "sha1");
    let mut a = field.clone("a");
    for lock in [Locked::Held, Locked::Unsupported] {
        // With locks the name is always the same, and without them each writer has one of its own.
        for name in [".gitregister.tmp", ".gitregister.tmp.1-2-3"] {
            let own = format!("{}/1766430000000000000-2-3", a.layout.signing());
            fs::create_dir_all(&own).unwrap();
            fs::write(format!("{own}/{name}"), "A gitreg").unwrap();
            let tidied = a.store().tidy(lock).unwrap();
            assert_eq!(tidied.problem, None);
            assert_eq!(tidied.removed.of(Leftover::Signature), 1);
            assert!(a.all_own().is_empty());
        }
    }
}

// REQ-SYNC-008, REQ-LEDGER-004, model: AutoSync.OneAutomaticQuestion. A run waits for the key of the remote that it named, from the hold
// in which it made its directory until it has noted the answer. One that names none, and one that was killed, say nothing.
#[test]
fn a_run_says_for_which_remote_it_waits() {
    let field = Field::new("", "sha1");
    let mut a = field.clone("a");
    let one = a.commit(&[("one", "1\n")], &[]);
    let name = |name| RemoteName::new(name).unwrap();
    let (origin, other) = (name("origin"), name("origin2"));
    let mut b = field.open(&a.code);
    let awaited = |b: &mut Clone| {
        let mut is = |name| b.store().is_key_awaited(name).unwrap();
        (is(&origin), is(&other))
    };
    assert_eq!(awaited(&mut b), (false, false));
    // As a purge has it.
    let nameless = a.prepared(&one, None, named("x"));
    assert_eq!(awaited(&mut b), (false, false));
    let asked = a.prepared(&one, None, named("x"));
    a.store().name_remote(&asked, &origin).unwrap();
    let path = format!("{}/remote", a.own(&asked));
    assert_eq!(fs::read(path).unwrap(), b"origin");
    assert_eq!(awaited(&mut b), (true, false));
    // Git has not answered well, and until that is noted the run is still the one that waits.
    assert!(a.store().sign(&asked, &mut || {}).is_err());
    assert_eq!(awaited(&mut b), (true, false));
    a.store().leave(&asked);
    assert_eq!(awaited(&mut b), (false, false));

    let killed = a.prepared(&one, None, named("x"));
    a.store().name_remote(&killed, &origin).unwrap();
    assert_eq!(awaited(&mut b), (true, false));
    a.host = field.open(&a.code).host;
    crate::wait_until("the lock", || awaited(&mut b) == (false, false));
    assert!(fs::exists(a.own(&killed)).unwrap());
    // A directory that cannot be removed says nothing either, once the run is over.
    let stuck = a.prepared(&one, None, named("x"));
    a.store().name_remote(&stuck, &origin).unwrap();
    let own = a.own(&stuck);
    fs::set_permissions(&own, Permissions::from_mode(0o500)).unwrap();
    a.store().leave(&stuck);
    fs::set_permissions(&own, Permissions::from_mode(0o700)).unwrap();
    crate::wait_until("the lock", || awaited(&mut b) == (false, false));
    a.store().leave(&nameless);
}

// REQ-LEDGER-004: a directory that takes no file is said as that, and not as a fault of the store.
#[test]
fn a_directory_that_takes_nothing_is_named_before_the_key_is_asked() {
    let field = Field::new("", "sha1");
    let mut a = field.clone("a");
    let one = a.commit(&[("one", "1\n")], &[]);
    let tree = a.store().tree_id(&one).unwrap();
    let signing = a.layout.signing();
    // Git loses its directory between the two writes, as with a disk that is full.
    let real = field.real_git();
    let body = format!(
        "case \"$*\" in *pack-objects*) rm -r '{signing}'/*; exit 128;; esac; exec '{real}' \"$@\""
    );
    script(&field.at("bin/git"), &body);
    let path = format!("{}:{}", field.at("bin"), field.path());
    let mut a = field.open_with(&a.code, &[("PATH", &path)]);
    let at = Time::new(AT).unwrap();
    let failed = a
        .store()
        .prepare_to_sign(tree, None, at, named("x"), Locked::Held);
    let Err(StoreError::Host(HostError::Io { path, .. })) = failed else {
        panic!("{:?}", failed.map(|_| ()));
    };
    assert!(path.starts_with(&signing), "{path}");
}
