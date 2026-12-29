//! A remote that changes just before each command of Git that asks it, as a test says: the ref of the session, its ledger, and what
//! goes wrong with the answer. And what the remote had each time, so that a test can tell what the command could know.

use std::cell::RefCell;
use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;
use std::rc::Rc;

use register_core::ids::CommitId;
use register_core::ledger::Ledger;
use register_core::record::Record;

use super::world::*;
use crate::disturbed::Fault;
use crate::plant::{self, File, file, session_files};
use crate::recorded::{linked, tombstone};
use crate::support::put_program;
use crate::sync::{Two, refs, session_name};
use crate::{Ran, copy, git, make, run_on};

/// What only the falsified states have.
pub const FALSE: &str = "quuxfrob";
/// Another session, which both clones know and which has a transcript on the remote.
pub const OTHER: &str = "codex:2";
const LEDGER: &str = "refs/register/ledger";

/// The states of the session that the remote can have, by their numbers: the old one, the current one, one with other text, and
/// one with other text that has the current one as its parent.
pub const OLD: usize = 0;
pub const NEW: usize = 1;
pub const FOREIGN: usize = 2;
pub const CHILD: usize = 3;

/// What the ledger of the remote can get. It never loses anything.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Add {
    /// Somebody's record about something else.
    Record(u8),
    /// The entry of the current state.
    Entry,
    /// The tombstone of the session.
    Purge,
    /// The tombstone of [`OTHER`].
    PurgeOther,
}

/// What goes wrong with the next connection.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Wrong {
    #[default]
    Nothing,
    /// It ends without an answer.
    Silent,
    /// What it sends lacks a file.
    Hollow,
    /// It sends another state than the one that is asked for.
    Another(usize),
    /// The ref gets this state when the remote has said what there is and has not sent it.
    Late(usize),
}

/// What happens at the remote just before it is asked.
#[derive(Debug, Clone, Default)]
pub struct Step {
    /// What the ref of the session gets, if anything: a state, or none.
    pub to: Option<Option<usize>>,
    pub adds: Vec<Add>,
    pub wrong: Wrong,
}

/// What the remote had when it was asked.
#[derive(Debug, Clone, PartialEq)]
pub struct Had {
    /// Whether it was a look for the session.
    pub is_look: bool,
    pub state: Option<usize>,
    pub adds: Vec<Add>,
    pub wrong: Wrong,
}

/// What came of one run of the command.
pub struct Run {
    pub ran: Ran,
    pub had: Vec<Had>,
    /// How many connections and packs the remote saw.
    pub connections: usize,
    pub packs: usize,
}

impl Run {
    /// What the remote had at the looks for the session.
    pub fn looks(&self) -> Vec<&Had> {
        self.had.iter().filter(|one| one.is_look).collect()
    }
}

/// The remote.
pub struct Remote {
    path: String,
    name: String,
    /// The program that serves it.
    program: String,
    commits: [String; 4],
    base: Ledger,
    entry: Record,
    /// The commits of the ledger, by what they have beside the first one, in the order in which it came.
    ledgers: RefCell<BTreeMap<Vec<Add>, String>>,
}

impl Remote {
    fn record(&self, add: Add) -> Record {
        match add {
            Add::Record(number) => {
                let session = format!("codex:{}", 100 + usize::from(number));
                linked(&"a".repeat(40), &session, &["trailer"], None)
            }
            Add::Entry => self.entry.clone(),
            Add::Purge => tombstone(SESSION, None),
            Add::PurgeOther => tombstone(OTHER, None),
        }
    }

    /// The commit of the ledger with these, each on top of the one before.
    fn ledger(&self, adds: &[Add]) -> String {
        if let Some(commit) = self.ledgers.borrow().get(adds) {
            return commit.clone();
        }
        let parent = CommitId::new(&self.ledger(&adds[..adds.len() - 1])).unwrap();
        let mut ledger = self.base.clone();
        for add in adds {
            assert!(ledger.insert(self.record(*add)), "{add:?} twice");
        }
        let files = ledger.files().map(|(path, content)| file(path, content));
        let files: Vec<File> = files.collect();
        let commit = plant::commit_at(&self.path, 1, "records\n", Some(&parent), &files);
        let commit = commit.as_str().to_string();
        let mut ledgers = self.ledgers.borrow_mut();
        ledgers.insert(adds.to_vec(), commit.clone());
        commit
    }

    /// Gives the remote this state and this ledger.
    pub fn has(&self, state: Option<usize>, adds: &[Add]) {
        self.points(state);
        plant::point(&self.path, LEDGER, &self.ledger(adds));
    }

    fn points(&self, state: Option<usize>) {
        match state {
            Some(state) => plant::point(&self.path, &self.name, &self.commits[state]),
            None => drop(git(&self.path, &["update-ref", "-d", &self.name])),
        }
    }

    fn state(&self) -> Option<usize> {
        let there = refs(&self.path, &self.name).into_iter().next()?.1;
        self.commits.iter().position(|commit| *commit == there)
    }

    /// Says how the next connection goes.
    fn goes(&self, wrong: Wrong) {
        let word = match wrong {
            Wrong::Nothing => "right -".to_string(),
            Wrong::Silent => "silent -".to_string(),
            Wrong::Hollow => "hollow -".to_string(),
            Wrong::Another(state) => format!("another {}", self.commits[state]),
            Wrong::Late(state) => format!("late {}", self.commits[state]),
        };
        std::fs::write(format!("{}.mode", self.program), format!("{word}\n")).unwrap();
    }

    /// Writes the program, and the one that it packs with.
    fn put_programs(&self) {
        let (program, path, name) = (&self.program, &self.path, &self.name);
        let serve = format!(
            r#"#!/bin/sh
echo x >> '{program}.runs'
read mode more < '{program}.mode'
[ "$mode" != silent ] || exit 1
exec git -c uploadpack.packObjectsHook='{program}.pack' upload-pack '{path}'
"#
        );
        put_program(program, serve, 0o755);
        // The input begins with the commit that is asked for.
        let pack = format!(
            r#"#!/bin/sh
echo x >> '{program}.packs'
read mode more < '{program}.mode'
list() {{ git -C '{path}' rev-list --objects --no-object-names "$1"; }}
pack() {{ git -C '{path}' pack-objects -q --stdout; }}
case "$mode" in
hollow) want=$(cat | sed -n 1p); list "$want" | sed '$d' | pack;;
another) cat > /dev/null; list "$more" | pack;;
late) git -C '{path}' update-ref {name} "$more"; exec "$@";;
*) exec "$@";;
esac
"#
        );
        put_program(format!("{program}.pack"), pack, 0o755);
    }

    fn count(&self, what: &str) -> usize {
        let lines = std::fs::read_to_string(format!("{}.{what}", self.program));
        lines.map_or(0, |lines| lines.lines().count())
    }
}

/// Two clones and the remote. The second clone knows of the session and has nothing of it.
pub struct Served {
    pub two: Two,
    pub remote: Rc<Remote>,
    /// At which requests of the next run for the lock another program of the clone was cut in its merge with the remote, as that is
    /// then. At 0 it was before the run.
    pub cuts: RefCell<BTreeSet<usize>>,
}

impl Served {
    pub fn new(git_program: PathBuf) -> Served {
        let two = recorded(git_program);
        two.a.did(OTHER, "something else", 1, "HEAD");
        two.sync(&two.a, &[], 0);
        let ran = two.run(&two.b, &["fetch", "origin"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let old = two.session_on_remote(SESSION).unwrap();
        let base = two.a.ledger();
        let first = git(&two.remote, &["rev-parse", LEDGER]);

        let prompt = format!("{MARKER} is what I ask for");
        two.a.did(SESSION, &prompt, 4, "HEAD");
        two.sync(&two.a, &[], 0);
        let new = two.session_on_remote(SESSION).unwrap();
        let (manifest, text) = captured(&two.a, SESSION);
        let ended = manifest.body().ended().seconds();
        let text = String::from_utf8(text).unwrap();
        let text = text.replacen("is what ", FALSE, 1);
        let files = session_files(&manifest, text.as_bytes());
        let foreign = put(&two.remote, SESSION, ended, &files);
        let parent = CommitId::new(&new).unwrap();
        let child = plant::commit_at(&two.remote, ended, FALSE, Some(&parent), &files);
        let remote = Remote {
            path: two.remote.clone(),
            name: session_name(SESSION),
            program: two.b.dir.at("serves"),
            commits: [old, new, foreign, child.as_str().to_string()],
            base,
            entry: make::entry(&manifest),
            ledgers: RefCell::new(BTreeMap::from([(Vec::new(), first.trim().to_string())])),
        };
        remote.put_programs();
        remote.goes(Wrong::Nothing);
        remote.has(Some(OLD), &[]);
        let key = "remote.origin.uploadpack";
        git(&two.b.code, &["config", key, &remote.program]);
        Served {
            two,
            remote: Rc::new(remote),
            cuts: RefCell::default(),
        }
    }

    /// The commit of a state.
    pub fn commit(&self, state: usize) -> &str {
        &self.remote.commits[state]
    }

    /// Which state the store of the second clone keeps of the remote.
    pub fn kept(&self) -> Option<usize> {
        let kept = refs(&self.two.b.store(), &kept_as("origin", SESSION));
        let kept = &kept.first()?.1;
        let state = self.remote.commits.iter().position(|one| one == kept);
        Some(state.expect("one of the four"))
    }

    pub fn speaks(&self, protocol: usize) {
        let version = protocol.to_string();
        git(&self.two.b.code, &["config", "protocol.version", &version]);
    }

    /// The second clone fetches the ledger as the remote has it.
    pub fn fetches(&self) {
        let ran = self.two.run(&self.two.b, &["fetch"]);
        assert_eq!(ran.status, 0, "{}", ran.err);
    }

    /// Keeps the second clone as it is, under a name.
    pub fn saves(&self, name: &str) -> String {
        let saved = self.two.b.dir.at(name);
        copy(&self.two.b.code, &saved);
        saved
    }

    pub fn restores(&self, saved: &str) {
        copy(saved, &self.two.b.code);
    }

    /// Runs the command, with one step before each command of Git that asks the remote. After the last step the remote stands still.
    /// `adds` is what its ledger has at the start. The process can end after one of its calls.
    pub fn runs(&self, adds: Vec<Add>, steps: Vec<Step>, killed_at: Option<usize>) -> Run {
        self.runs_in(adds, steps, killed_at, false)
    }

    /// The same schedule, also on a filesystem on which the lock is unsupported.
    pub fn runs_in(
        &self,
        mut adds: Vec<Add>,
        steps: Vec<Step>,
        killed_at: Option<usize>,
        without_locks: bool,
    ) -> Run {
        for what in ["runs", "packs"] {
            let _ = std::fs::remove_file(format!("{}.{what}", self.remote.program));
        }
        let had = Rc::new(RefCell::new(Vec::new()));
        let mut machine = self.two.machine(&self.two.b);
        machine.without_locks = without_locks;
        machine.fault = killed_at.map(|at| (at, Fault::EndsAfter));
        let (remote, seen) = (self.remote.clone(), had.clone());
        let mut steps = steps.into_iter();
        machine.before_git = Some(Box::new(move |args| {
            if !args.contains(&"ls-remote") && !args.contains(&"fetch") {
                return;
            }
            // One for the ledger alone is part of the fetch of the ledger.
            let is_look = args.contains(&"ls-remote") && args.contains(&&*remote.name);
            let step = steps.next().unwrap_or_default();
            if let Some(to) = step.to {
                remote.points(to);
            }
            for add in step.adds {
                if !adds.contains(&add) {
                    adds.push(add);
                    plant::point(&remote.path, LEDGER, &remote.ledger(&adds));
                }
            }
            remote.goes(step.wrong);
            seen.borrow_mut().push(Had {
                is_look,
                state: remote.state(),
                adds: adds.clone(),
                wrong: step.wrong,
            });
        }));
        let (cuts, mut request) = (self.cuts.take(), 0);
        let (path, store) = (self.remote.path.clone(), self.two.b.store());
        let mut cuts_now = move || {
            if cuts.contains(&request) {
                takes_the_copy(&store, &path);
            }
            request += 1;
        };
        cuts_now();
        machine.before_lock = Some(Box::new(cuts_now));
        let ran = run_on(&FETCH, &mut machine);
        machine.before_git = None;
        drop(machine);
        self.remote.goes(Wrong::Nothing);
        Run {
            ran,
            had: had.take(),
            connections: self.remote.count("runs"),
            packs: self.remote.count("packs"),
        }
    }

    /// The objects in the store of the second clone that no ref leads to. Those that the ledger of the remote has are left out: when
    /// that moves between a look and its fetch, Git brings the newer one too, here as for `fetch`, and the next look takes it.
    pub fn left(&self) -> BTreeSet<String> {
        let fsck = ["fsck", "--unreachable", "--no-reflogs"];
        let said = plant::git_with(&self.two.b.store(), &fsck, b"");
        assert!(!said.contains("missing"), "{said}");
        let ids = said.lines().filter_map(|line| line.split(' ').nth(2));
        let left: BTreeSet<String> = ids.map(str::to_string).collect();
        &left - &self.list(&[LEDGER])
    }

    fn list(&self, tips: &[&str]) -> BTreeSet<String> {
        let list = ["rev-list", "--objects", "--no-object-names"];
        let listed = git(&self.remote.path, &[&list[..], tips].concat());
        listed.lines().map(str::to_string).collect()
    }

    /// The objects of these states that nothing else has.
    pub fn objects(&self, states: &[usize]) -> BTreeSet<String> {
        let states = states.iter().map(|state| self.commit(*state));
        let states: Vec<&str> = states.collect();
        let others = self.list(&[&session_name(OTHER), LEDGER]);
        &self.list(&states) - &others
    }

    /// All objects of the store of the second clone.
    pub fn stored(&self) -> BTreeSet<String> {
        let all = [
            "cat-file",
            "--batch-all-objects",
            "--batch-check=%(objectname)",
        ];
        let all = plant::git_with(&self.two.b.store(), &all, b"");
        all.lines().map(str::to_string).collect()
    }
}
