//! `fetch`: what comes in, what is refused, and what is left after an interruption (ARCHITECTURE section 5.5, steps 1 to
//! 4). What a remote has is written there with plain Git.

mod accepted;
mod ended;
mod held_back;
mod refused;
mod several;
mod stalled;
mod words;

use std::fs;

use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::Json;
use register_core::ledger::Ledger;
use register_core::record::Record;
use register_core::sync::{Parsed, RemoteError, Trusted};
use register_kernel::names::LEDGER_REF;

use crate::disturbed::Disturbed;
use crate::import::EXAMPLE;
use crate::make::link;
use crate::plant::{self, File, file, ledger_format};
use crate::support::Footprint;
use crate::{Fixture, Ran, git, run_on};

/// The ref that keeps the ledger of `origin`.
const KEPT: &str = "refs/register/remotes/origin/ledger";

/// A repository without a register, and the bare repository that is its `origin`.
struct Pair {
    here: Fixture,
    remote: String,
}

impl Pair {
    fn new(object_format: &str) -> Pair {
        let here = Fixture::new(object_format);
        let remote = here.dir.at("remote.git");
        let format = format!("--object-format={object_format}");
        git(
            "/",
            &[
                "init",
                "-q",
                "--bare",
                "--initial-branch=main",
                &format,
                &remote,
            ],
        );
        git(&here.code, &["remote", "add", "origin", &remote]);
        git(&here.code, &["push", "-q", "origin", "main"]);
        Pair { here, remote }
    }

    /// Makes a commit with these files the ledger of the remote.
    fn publish(&self, parent: Option<&CommitId>, files: &[File]) -> CommitId {
        let id = plant::commit_at(&self.remote, 1, "records\n", parent, files);
        plant::point(&self.remote, LEDGER_REF, id.as_str());
        id
    }

    /// The same with these records and nothing else.
    fn share(&self, parent: Option<&CommitId>, records: &[Record]) -> CommitId {
        self.publish(parent, &files(records))
    }

    /// Runs `fetch origin --json`, checks the status and that nothing of the repository changed but the one setting, and
    /// gives what is said about `origin`.
    fn fetch(&self, status: u8) -> Json {
        self.fetch_on(&mut Disturbed::new(&self.here.code), status)
    }

    fn fetch_on(&self, machine: &mut Disturbed, status: u8) -> Json {
        let ran = run_on(&["fetch", "origin", "--json"], machine);
        assert_eq!(ran.status, status, "{} {}", ran.out, ran.err);
        about(&ran, "origin")
    }

    fn trusted_path(&self) -> String {
        format!("{}/state/remotes/origin/trusted", self.here.register())
    }

    fn trusted(&self) -> Option<CommitId> {
        let bytes = fs::read(self.trusted_path()).ok()?;
        match Trusted::parse(&bytes) {
            Ok(Parsed::Known(trusted)) => {
                assert_eq!(trusted.at, Time::new(1_800_000_000).unwrap());
                Some(trusted.commit)
            }
            other => panic!("{other:?}"),
        }
    }

    fn error_path(&self) -> String {
        format!("{}/state/remotes/origin/error", self.here.register())
    }

    /// The kind of the problem that is remembered about `origin`.
    fn error(&self) -> Option<&'static str> {
        let bytes = fs::read(self.error_path()).ok()?;
        match RemoteError::parse(&bytes) {
            Ok(Parsed::Known(error)) => {
                assert_eq!(error.name().unwrap().as_str(), LEDGER_REF);
                assert_eq!(error.at(), Time::new(1_800_000_000).unwrap());
                Some(error.reason().as_str())
            }
            other => panic!("{other:?}"),
        }
    }

    /// The commit that the store keeps as the ledger of `origin`.
    fn kept(&self) -> Option<CommitId> {
        let ids = git(
            self.here.store(),
            &["for-each-ref", "--format=%(objectname)", KEPT],
        );
        CommitId::new(ids.trim())
    }

    /// Everything that a fetch may change: the refs of the store and the state files.
    fn left(&self) -> (String, Vec<Option<Vec<u8>>>) {
        let files = [self.trusted_path(), self.error_path()];
        let state = files.iter().map(|path| fs::read(path).ok()).collect();
        (git(self.here.store(), &["for-each-ref"]), state)
    }

    fn records(&self) -> Ledger {
        self.here.ledger()
    }
}

/// The files of a ledger with these records.
fn files(records: &[Record]) -> Vec<File> {
    let records = records.iter();
    let records = records.map(|record| file(record.path(), record.encode()));
    [ledger_format()].into_iter().chain(records).collect()
}

/// What a document says about a remote. When something was not done, the document says so as a whole too, and names it.
fn about(ran: &Ran, remote: &str) -> Json {
    let document = ran.json();
    let Some(Json::Array(remotes)) = document.get("remotes") else {
        panic!("{}", ran.out);
    };
    let one = remotes.iter().find(|one| text(one, "remote") == remote);
    let one = one.unwrap_or_else(|| panic!("{}", ran.out)).clone();
    let is_done = ["merged", "unchanged", "no ledger"].contains(&text(&one, "fetched").as_str());
    assert_eq!(one.get("error").is_none(), is_done, "{}", ran.out);
    if !is_done {
        let all = text(&document, "error");
        assert!(all.contains(remote), "{}", ran.out);
        if remotes.len() == 1 {
            assert_eq!(all, format!("{remote}: {}", text(&one, "error")));
        }
        let said = ran.err.lines().filter(|line| line.contains(remote));
        assert_eq!(said.count(), 1, "{}", ran.err);
    }
    one
}

fn text(document: &Json, name: &str) -> String {
    match document.get(name) {
        Some(Json::String(text)) => text.clone(),
        other => panic!("{name}: {other:?}"),
    }
}

/// The numbers of what arrived: links, sessions, voids, tombstones, records of a newer format, what was removed here, and
/// what is kept although it is older.
fn arrived(one: &Json) -> [u64; 7] {
    let arrived = one.get("arrived").unwrap();
    let names = [
        "links",
        "sessions",
        "voids",
        "tombstones",
        "newerFormat",
        "removedHere",
        "keptOlder",
    ];
    names.map(|name| match arrived.get(name) {
        Some(Json::Number(number)) => number.parse().unwrap(),
        other => panic!("{name}: {other:?}"),
    })
}

fn is_enabled(pair: &Pair) -> bool {
    let all = git(&pair.here.code, &["config", "--local", "--list"]);
    let ours = all.lines().filter(|line| line.starts_with("register."));
    match ours.collect::<Vec<_>>().as_slice() {
        [] => false,
        ["register.origin.fetch=true"] => true,
        others => panic!("{others:?}"),
    }
}

// REQ-SYNC-007, REQ-SYNC-006, REQ-STORE-004: a second clone reads what the first one recorded, without sharing anything
// itself, and its repository is byte for byte as before but for one setting.
#[test]
fn a_second_clone_reads_what_the_first_one_recorded() {
    for format in ["sha1", "sha256"] {
        let Pair {
            here: first,
            remote,
        } = Pair::new(format);
        crate::real(&first.code).ensure_store().unwrap();
        first.imported(EXAMPLE);
        first.ok(&["link", "HEAD", "my-agent:run_42"]);
        let to = format!("{LEDGER_REF}:{LEDGER_REF}");
        git(first.store(), &["push", "-q", &remote, &to]);

        let second = first.dir.at("second");
        git("/", &["clone", "-q", &remote, &second]);
        let run = |arguments: &[&str]| run_on(arguments, &mut Disturbed::new(&second));
        let before = Footprint::of(&second);
        let ran = run(&["fetch", "origin"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        let commit = git(first.store(), &["rev-parse", LEDGER_REF]);
        let expected = format!(
            "origin  merged  ({})\n  arrived: 1 link, 1 session record\n",
            &commit[..10]
        );
        assert_eq!(ran.out, expected);
        let shown = run(&["show", "HEAD"]);
        assert!(
            shown.out.contains("my-agent:run_42"),
            "{} {}",
            shown.out,
            shown.err
        );
        assert!(run(&["sessions"]).out.contains("my-agent:run_42"));

        // From now on without its name.
        let again = run(&["fetch"]);
        assert_eq!(
            again.out,
            format!("origin  unchanged  ({})\n", &commit[..10])
        );
        let set = git(&second, &["config", "--local", "register.origin.fetch"]);
        assert_eq!(set, "true\n");
        git(
            &second,
            &["config", "--local", "--remove-section", "register.origin"],
        );
        assert_eq!(Footprint::of(&second), before);
        // Nothing went back.
        let refs = git(&remote, &["for-each-ref", "--format=%(refname)"]);
        assert_eq!(refs, "refs/heads/main\nrefs/register/ledger\n");
    }
}

// REQ-SYNC-007: with nothing enabled there is nothing to do, and the message says how to begin.
#[test]
fn without_a_remote_nothing_is_done() {
    let pair = Pair::new("sha1");
    let before = pair.here.everything();
    let out = pair.here.ok(&["fetch"]);
    for next in [
        "'gitregister fetch <remote>'",
        "'gitregister share <remote>'",
    ] {
        assert!(out.contains(next), "{out}");
    }
    assert_eq!(
        pair.here.ok(&["fetch", "--json"]),
        "{\"remotes\":[],\"purgingHere\":0}\n"
    );
    // A name that is no remote is a typing error, and a URL is not repeated with its password.
    let refused = pair.here.refused(&["fetch", "orgin"]);
    assert!(refused.contains("there is no remote 'orgin' here"));
    let refused = pair
        .here
        .refused(&["fetch", "https://ada:hunter2@example.com/x"]);
    assert!(!refused.contains("hunter2"), "{refused}");
    assert_eq!(pair.here.everything(), before);
}

// REQ-SYNC-007: nobody shared yet. That is no failure, and the remote is not enabled by it.
#[test]
fn a_remote_without_a_ledger_is_done() {
    let pair = Pair::new("sha1");
    let one = pair.fetch(0);
    assert_eq!(text(&one, "fetched"), "no ledger");
    assert!(one.get("ledger").is_none() && one.get("arrived").is_none());
    assert_eq!(pair.here.ok(&["fetch", "origin"]), "origin  no ledger\n");
    assert!(!is_enabled(&pair));
    assert_eq!(
        (pair.kept(), pair.trusted(), pair.error()),
        (None, None, None)
    );
}

// REQ-SYNC-006, REQ-LEDGER-002, REQ-LEDGER-005: what is new is added to what is here, and what is here stays.
#[test]
fn what_is_new_is_merged_into_what_is_here() {
    for format in ["sha1", "sha256"] {
        let pair = Pair::new(format);
        assert_eq!(pair.here.run(&["fetch"]).status, 0);
        crate::real(&pair.here.code).ensure_store().unwrap();
        pair.here.add(vec![link(1, 1, 0), link(2, 1, 0)]);
        let first = pair.share(None, &[link(2, 1, 0), link(3, 1, 0)]);
        let one = pair.fetch(0);
        assert_eq!(text(&one, "fetched"), "merged");
        assert_eq!(text(&one, "ledger"), first.as_str());
        assert_eq!(arrived(&one), [1, 0, 0, 0, 0, 0, 0]);
        assert_eq!(pair.records().len(), 3);
        assert_eq!(
            (pair.kept(), pair.trusted()),
            (Some(first.clone()), Some(first.clone()))
        );
        assert!(is_enabled(&pair));
        let parents = git(
            pair.here.store(),
            &["rev-list", "--parents", "-1", LEDGER_REF],
        );
        assert_eq!(parents.split_whitespace().nth(2), Some(first.as_str()));

        let state = pair.left();
        let one = pair.fetch(0);
        assert_eq!(
            (text(&one, "fetched"), arrived(&one)),
            ("unchanged".into(), [0; 7])
        );
        assert_eq!(pair.left(), state);

        // Two commits at once, one of them without anything new for this clone.
        let own = [link(2, 1, 0), link(3, 1, 0), link(1, 1, 0)];
        let second = pair.share(Some(&first), &own);
        let one = pair.fetch(0);
        assert_eq!(
            (text(&one, "fetched"), arrived(&one)),
            ("merged".into(), [0; 7])
        );
        let all = [&own[..], &[crate::make::void(1, 1, 5)]].concat();
        let third = pair.share(Some(&second), &all);
        let one = pair.fetch(0);
        assert_eq!(
            (text(&one, "fetched"), arrived(&one)),
            ("merged".into(), [0, 0, 1, 0, 0, 0, 0])
        );
        assert_eq!(
            (pair.kept(), pair.trusted()),
            (Some(third.clone()), Some(third))
        );
        assert_eq!(pair.records().len(), 4);
        let verified = pair.here.ok(&["verify"]);
        assert!(!verified.is_empty());
    }
}

// REQ-SYNC-006, REQ-SYNC-009: a branch whose name ends like the ref of the ledger is not taken for it.
#[test]
fn a_branch_with_the_name_of_the_ledger_is_no_ledger() {
    let pair = Pair::new("sha1");
    let like = format!("refs/heads/{LEDGER_REF}");
    let main = git(&pair.remote, &["rev-parse", "refs/heads/main"]);
    plant::point(&pair.remote, &like, main.trim());
    assert_eq!(text(&pair.fetch(0), "fetched"), "no ledger");
    let ledger = pair.share(None, &[link(1, 1, 0)]);
    let one = pair.fetch(0);
    assert_eq!(
        (text(&one, "fetched"), text(&one, "ledger")),
        ("merged".into(), ledger.as_str().into())
    );
    assert_eq!(pair.records().len(), 1);
}

// REQ-STORE-007, D96 point 10. Both receiving commands go through the same
// transport. Every fetch into the store tidies before Git is allowed to write.
// model: Store.ACommandFailsForAReason, Store.RefsNameWhatIsThere
#[test]
fn a_fetch_beside_an_empty_file_gets_through() {
    use crate::processes::gits;
    use crate::sync::Two;
    for program in gits() {
        for command in ["fetch", "sync"] {
            let two = Two::sharing("ledger", program.clone());
            two.a.did("codex:1", "first", 1, "HEAD");
            two.sync(&two.a, &[], 0);
            let read = git(&two.remote, &["rev-parse", &format!("{LEDGER_REF}:format")]);
            let id = read.trim();
            let store = two.b.store();
            let empty = format!("{store}/objects/{}/{}", &id[..2], &id[2..]);
            crate::write(&empty, b"");
            let stale = format!("{store}/{LEDGER_REF}.lock");
            crate::write(&stale, b"");
            // Without locks all fixed names stay, and a lock in the way stops the fetch.
            let mut no_lock = two.machine(&two.b);
            no_lock.without_locks = true;
            let ran = run_on(&[command, "origin"], &mut no_lock);
            assert_eq!(ran.status, 2, "{}{}", ran.out, ran.err);
            assert!(format!("{}{}", ran.out, ran.err).contains("repair --nothing-running"));
            assert!(
                no_lock.git.iter().all(|cmd| !cmd.contains(" fetch ")),
                "{:?}",
                no_lock.git
            );
            assert_eq!(fs::metadata(&empty).unwrap().len(), 0);
            assert!(fs::exists(&stale).unwrap());
            let mut machine = two.machine(&two.b);
            let check = empty.clone();
            machine.before_git = Some(Box::new(move |args| {
                if args.contains(&"fetch") {
                    assert!(!fs::exists(&check).unwrap() && !fs::exists(&stale).unwrap());
                }
            }));
            let ran = run_on(&[command, "origin"], &mut machine);
            assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
            assert!(machine.git.iter().any(|cmd| cmd.contains(" fetch ")));
            assert_eq!(git(&store, &["cat-file", "-t", id]).trim(), "blob");
            assert_eq!(two.b.run(&["verify", "--full"]).status, 0);
        }
    }
}

// REQ-INST-005, REQ-NFR-006. Git accepts the name but the register cannot
// use it for a remote. Other enabled remotes still get their turn.
#[test]
fn a_remote_with_a_slash_is_named_even_beside_an_enabled_one() {
    let pair = Pair::new("sha1");
    let repo = &pair.here;
    let name = "team/upstream";
    git(&repo.code, &["remote", "add", name, &pair.remote]);
    let before = repo.everything();
    for command in ["share", "fetch", "sync"] {
        let msg = repo.refused(&[command, name]);
        assert!(
            msg.contains(name) && msg.contains("cannot use") && msg.contains("'/'"),
            "{msg}"
        );
        assert!(!msg.contains("no remote"), "{msg}");
    }
    assert_eq!(repo.everything(), before);

    repo.configure("register.team/upstream.fetch", "true");
    for origin in [false, true] {
        if origin {
            repo.configure("register.origin.fetch", "true");
        }
        for command in ["fetch", "sync"] {
            let ran = repo.run(&[command]);
            assert_eq!(ran.status, 2, "{ran:?}");
            assert!(
                ran.err.contains(name) && ran.err.contains("left out"),
                "{ran:?}"
            );
            assert!(!ran.out.contains("No remote is enabled"), "{ran:?}");
            let ran = repo.run(&[command, "--json"]);
            assert_eq!(ran.status, 2, "{ran:?}");
            let doc = ran.json();
            let remotes = crate::sync::list(&doc, "remotes");
            assert_eq!(remotes.len(), usize::from(origin), "{ran:?}");
            assert!(crate::sync::text(&doc, "error").contains(name));
            if origin {
                assert_eq!(crate::sync::text(&remotes[0], "remote"), "origin");
            }
            let named = repo.run(&[command, "origin"]);
            assert_eq!(named.status, 0, "{named:?}");
            assert!(!named.err.contains(name));
        }
    }
    repo.configure("register.team/upstream.fetch", "false");
    assert_eq!(repo.run(&["fetch"]).status, 0);
    assert_eq!(repo.run(&["sync"]).status, 0);
    // A value that looks like a login is never repeated, even in a key typed by hand.
    repo.configure(
        "register.https://someone:neverprintme@example.test/x.fetch",
        "true",
    );
    let ran = repo.run(&["fetch", "--json"]);
    assert_eq!(ran.status, 2);
    assert!(!ran.err.contains("neverprintme") && !ran.out.contains("neverprintme"));
}
