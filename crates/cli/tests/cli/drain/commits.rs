//! The links that a drain gives to commits (ARCHITECTURE section 5.2), from the event to what `show` says.

use std::fs;
use std::process::Command;

use register_core::event::{Body, Commit};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::Json;
use register_core::marker::Markers;

use super::{
    CLAUDE, CLAUDE_ID, CLAUDE_SUB, CODEX, CODEX_ID, CODEX_SUB, CODEX_SUB_ID, absolute, claude,
    codex,
};
use crate::binary::{path, shell};
use crate::disturbed::Disturbed;
use crate::scope::with;
use crate::{Fixture, git, run_on};

/// 2026-11-03T08:00:00Z, when the sessions of the fixtures begin. The times of the tests are seconds after it.
pub const BEGIN: u64 = 1_793_692_800;

/// The commit whose ID the transcripts of the fixtures show.
const SHOWN: &str = "3f78685";

/// What a link says: the session, the kind, and the evidence.
pub type Link = (SessionKey, String, Vec<String>);

/// Makes a commit of these files in a worktree at a time, and gives its ID.
pub fn commit_in(worktree: &str, seconds: u64, files: &[&str]) -> CommitId {
    for file in files {
        let text = format!("{file} at {seconds}\n");
        crate::write(&format!("{worktree}/{file}"), text.as_bytes());
        git(worktree, &["add", file]);
    }
    let date = format!("{} +0000", BEGIN + seconds);
    let output = Command::new("git")
        .args(["-c", "user.name=x", "-c", "user.email=x@localhost"])
        .args(["commit", "-q", "--allow-empty", "-m", "work", "--"])
        .args(files)
        .current_dir(worktree)
        .env_clear()
        .envs([crate::support::ceiling()])
        .env("PATH", path())
        .env("HOME", "/dev/null")
        .env("GIT_CONFIG_NOSYSTEM", "1")
        .env("GIT_AUTHOR_DATE", &date)
        .env("GIT_COMMITTER_DATE", &date)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    CommitId::new(git(worktree, &["rev-parse", "HEAD"]).trim_end()).unwrap()
}

/// What the hook of Git writes about a commit.
pub fn made(
    worktree: &str,
    seconds: u64,
    commit: &CommitId,
    markers: &[(&str, Option<&str>)],
) -> Body {
    let markers = markers.iter();
    let markers =
        markers.map(|(provider, named)| (provider.to_string(), named.map(str::to_string)));
    Body::Commit(Commit {
        at: Time::new(BEGIN + seconds).unwrap(),
        commit: commit.clone(),
        worktree: absolute(worktree),
        markers: Markers::new(markers.collect()).unwrap(),
    })
}

impl Fixture {
    /// Makes a commit of these files in the first worktree.
    pub fn commit(&self, seconds: u64, files: &[&str]) -> CommitId {
        commit_in(&self.code, seconds, files)
    }

    /// Makes many commits, each at a time and of one file.
    pub fn commit_all(&self, commits: impl Iterator<Item = (u64, String)>) {
        let mut stream = String::new();
        for (number, (seconds, file)) in commits.enumerate() {
            let from = match number {
                0 => "from refs/heads/main^0\n",
                _ => "",
            };
            let time = BEGIN + seconds;
            stream += &format!(
                "commit refs/heads/main\ncommitter x <x@localhost> {time} +0000\ndata 0\n{from}M 100644 inline {file}\ndata <<END\n{number}\nEND\n\n"
            );
        }
        let path_of_stream = self.dir.at("stream");
        crate::write(&path_of_stream, stream.as_bytes());
        let script = format!("git fast-import --quiet < '{path_of_stream}'");
        let output = shell(&script, &self.code, &path());
        assert!(output.status.success(), "{output:?}");
    }

    /// Puts a commit without a marker in the queue.
    pub fn queue_commit(&self, number: u64, seconds: u64, commit: &CommitId) {
        self.queue(number, made(&self.code, seconds, commit, &[]));
    }

    /// A transcript of the fixtures for work in this repository, in which `commit` was made.
    pub fn told(&self, text: &str, commit: &CommitId) -> String {
        let text = text.replace("/work/garden", &self.code);
        text.replace(SHOWN, &commit.as_str()[..7])
    }

    /// The links of a commit, as `show` gives them.
    pub fn links(&self, commit: &CommitId) -> Vec<Link> {
        let ran = self.run(&["show", commit.as_str(), "--json"]);
        assert_eq!((ran.status, ran.err.as_str()), (0, ""));
        links_in(&ran.json())
    }

    /// The same at a time, when a commit can still wait.
    pub fn links_at(&self, commit: &CommitId, seconds: u64) -> Vec<Link> {
        let mut machine = Disturbed::new(&self.code);
        machine.now = (BEGIN + seconds) * 1_000_000_000;
        machine.drains = true;
        let ran = run_on(&["show", commit.as_str(), "--json"], &mut machine);
        links_in(&ran.json())
    }
}

/// The links in a document of `show` about one commit.
pub fn links_in(document: &Json) -> Vec<Link> {
    let text = |value: &Json, name: &str| value.get(name).unwrap().as_str().unwrap().to_string();
    let list = |value: &Json, name: &str| match value.get(name) {
        Some(Json::Array(of)) => of.clone(),
        other => panic!("{name}: {other:?}"),
    };
    let [commit] = &list(document, "commits")[..] else {
        panic!("{document:?}");
    };
    let mut found = Vec::new();
    for session in list(commit, "sessions") {
        let key = SessionKey::new(&text(&session, "key")).unwrap();
        for link in list(&session, "links") {
            let evidence = list(&link, "evidence");
            let evidence = evidence.iter().map(|tag| tag.as_str().unwrap().to_string());
            found.push((key.clone(), text(&link, "kind"), evidence.collect()));
        }
    }
    found
}

pub fn link(session: SessionKey, kind: &str, evidence: &[&str]) -> Link {
    let evidence = evidence.iter().map(|tag| tag.to_string());
    (session, kind.to_string(), evidence.collect())
}

/// A sub-agent of the session of Claude Code.
fn claude_sub() -> SessionKey {
    claude(&format!("{CLAUDE_ID}.a1b2c3d4e5f60718"))
}

struct Row {
    name: &'static str,
    /// When the commit was made, and what it changed.
    seconds: u64,
    files: &'static [&'static str],
    markers: &'static [(&'static str, Option<&'static str>)],
    expected: Vec<Link>,
}

/// Every row has the same two sessions, each with a sub-agent: the one of Claude Code works from second 11 to 75 and its
/// sub-agent from 602 to 603; the one of Codex works from second 10 to 90.
fn rows() -> Vec<Row> {
    let agent = "agent";
    vec![
        Row {
            name: "a call of the session made it, and its output has the ID",
            seconds: 11,
            files: &["x"],
            markers: &[],
            expected: vec![link(codex(CODEX_ID), agent, &["tool-commit"])],
        },
        Row {
            name: "a marker without a name, and one family at work",
            seconds: 60,
            files: &["x"],
            markers: &[("claude-code", None)],
            expected: vec![link(claude(CLAUDE_ID), agent, &["env:claude-code"])],
        },
        Row {
            name: "a marker without a name, and nobody at work",
            seconds: 3000,
            files: &["x"],
            markers: &[("claude-code", None)],
            expected: Vec::new(),
        },
        Row {
            // The notebook is edited later.
            name: "edited files",
            seconds: 60,
            files: &["beds/north.txt", "shed.txt", "plan.ipynb"],
            markers: &[],
            expected: vec![link(claude(CLAUDE_ID), "assisted", &["files:1"])],
        },
        Row {
            name: "more edited files",
            seconds: 100,
            files: &["beds/north.txt", "shed.txt", "plan.ipynb"],
            markers: &[],
            expected: vec![link(claude(CLAUDE_ID), "assisted", &["files:2"])],
        },
        Row {
            name: "a person, while both agents have a long command running",
            seconds: 45,
            files: &["x"],
            markers: &[],
            expected: Vec::new(),
        },
        Row {
            name: "a sub-agent",
            seconds: 602,
            files: &["x"],
            markers: &[],
            expected: vec![link(claude_sub(), agent, &["tool-commit"])],
        },
    ]
}

// REQ-LINK-005, REQ-LINK-007, REQ-LINK-008, REQ-CAPTURE-001, REQ-LINEAGE-001: each row of the table of ARCHITECTURE section
// 5.2, by the program itself. The event goes, and another drain has nothing to do.
#[test]
fn a_commit_gets_the_links_that_its_evidence_gives() {
    for (row, format) in rows()
        .into_iter()
        .zip(["sha1", "sha256"].into_iter().cycle())
    {
        let fixture = Fixture::with_store(format);
        let commit = fixture.commit(row.seconds, row.files);
        let told = |text: &str| fixture.told(text, &commit);
        let transcript = fixture.place("p/s.jsonl", told(CLAUDE));
        fixture.place(
            "p/s/subagents/agent-a1b2c3d4e5f60718.jsonl",
            told(CLAUDE_SUB),
        );
        let other = fixture.place("c/s.jsonl", told(CODEX));
        fixture.queue(1, made(&fixture.code, row.seconds, &commit, row.markers));
        fixture.stop(2, &claude(CLAUDE_ID), &transcript);
        fixture.stop(3, &codex(CODEX_ID), &other);
        fixture.drain();
        assert_eq!(
            (fixture.queued(), fixture.log()),
            Default::default(),
            "{}",
            row.name
        );
        assert_eq!(fixture.links(&commit), row.expected, "{}", row.name);

        let before = fixture.everything();
        fixture.drain();
        assert_eq!(fixture.everything(), before, "{}", row.name);
    }
}

// REQ-LINK-005, REQ-CAPTURE-001, DECISIONS D33: the session that the marker names was never seen before. Its transcript is
// where its program keeps it, and it is captured with the link. The marker of a session that is nowhere names nobody.
#[test]
fn a_session_that_only_a_marker_names_is_captured() {
    let fixture = Fixture::with_store("sha1");
    let home = fixture.dir.at("home");
    let commit = fixture.commit(60, &["x"]);
    let project = |c: char| if c.is_ascii_alphanumeric() { c } else { '-' };
    let project: String = fixture.code.chars().map(project).collect();
    let text = fixture.told(CLAUDE, &commit);
    let place = format!("home/.claude/projects/{project}/{CLAUDE_ID}.jsonl");
    fixture.place(&place, &text);
    let gone = CLAUDE_ID.replace("5b1e", "0000");
    let drain = |id: &str| {
        let markers = [("claude-code", Some(id))];
        fixture.queue(1, made(&fixture.code, 60, &commit, &markers));
        let machine = with(&fixture.code, &[("HOME", &home)]);
        assert_eq!(run_on(&["drain"], machine).status, 0);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
    };
    drain(&gone);
    assert_eq!(fixture.links(&commit), []);
    assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [""; 0]);

    drain(CLAUDE_ID);
    let expected = link(claude(CLAUDE_ID), "agent", &["env:claude-code"]);
    assert_eq!(fixture.links(&commit), [expected]);
    assert_eq!(fixture.stored(&claude(CLAUDE_ID)), [text]);
}

// REQ-LINK-008: what is stored decides, not the file of the agent, which can be gone by the time of the commit's event, or
// be of no use.
#[test]
fn a_commit_is_decided_from_what_is_stored() {
    for (has_facts, now) in [
        (true, "gone"),
        (false, "gone"),
        (true, "no file"),
        (true, "of another session"),
        (true, "too large"),
        (true, "beside another file"),
    ] {
        let fixture = Fixture::with_store("sha1");
        let commit = fixture.commit(11, &["x"]);
        let session = codex(CODEX_ID);
        let own = |id: &str| format!("c/2026/11/03/rollout-2026-11-03T08-00-00-{id}.jsonl");
        let transcript = fixture.place(&own(CODEX_ID), fixture.told(CODEX, &commit));
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        fs::remove_file(&transcript).unwrap();
        match now {
            "no file" => fs::create_dir(&transcript).unwrap(),
            "of another session" => fs::write(&transcript, CLAUDE).unwrap(),
            "too large" => {
                fs::write(&transcript, [b'x'; 2000]).unwrap();
                fixture.configure("register.maxTranscriptBytes", "1000");
            }
            "beside another file" => {
                fixture.place(&own(CODEX_ID), CODEX);
                fixture.place(&own(&format!("{CODEX_ID}_x")), CLAUDE);
            }
            _ => {}
        }
        if !has_facts {
            let id = session.id();
            let facts = format!("{}/state/facts/{}", fixture.register(), id.as_str());
            fs::remove_file(facts).unwrap();
        }
        fixture.queue_commit(2, 11, &commit);
        fixture.drain();
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        let expected = link(session, "agent", &["tool-commit"]);
        assert_eq!(fixture.links(&commit), [expected], "{has_facts} {now}");
    }
}

// REQ-LINK-008, REQ-CAPTURE-005: a file that got shorter does not take facts from the longer transcript that is stored.
#[test]
fn facts_are_those_of_the_snapshot_that_they_name() {
    // Those of an older snapshot are there when a drain was killed before it wrote the new ones.
    for before in ["its own", "none", "older"] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let commit = fixture.commit(60, &["plan.txt", "beds/north.txt"]);
        let text = fixture.told(CLAUDE, &commit);
        // The first edit is there, and the second is not.
        let end = text.find("\"toolu_03\"").unwrap();
        let end = text[..end].rfind('\n').unwrap() + 1;
        let transcript = fixture.place("p/s.jsonl", &text[..end]);
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        let facts = format!(
            "{}/state/facts/{}",
            fixture.register(),
            session.id().as_str()
        );
        let older = fs::read(&facts).unwrap();
        fixture.place("p/s.jsonl", &text);
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        let current = fixture.current(&session);
        let whole = fs::read(&facts).unwrap();
        assert_ne!(older, whole);
        match before {
            "none" => fs::remove_file(&facts).unwrap(),
            "older" => fs::write(&facts, older).unwrap(),
            _ => {}
        }

        fixture.place("p/s.jsonl", &text[..end]);
        fixture.stop(2, &session, &transcript);
        fixture.queue_commit(3, 60, &commit);
        fixture.drain();
        assert_eq!(fixture.current(&session), current);
        assert_eq!(fs::read(&facts).unwrap(), whole, "{before}");
        let expected = link(session, "assisted", &["files:2"]);
        assert_eq!(fixture.links(&commit), [expected]);
    }
}

// REQ-LINK-007: a path belongs to the innermost worktree that has it. The first worktree has a commit with a file at the same
// path, from before the other worktree was there.
#[test]
fn an_edit_in_a_worktree_inside_is_no_evidence_outside() {
    for has_inner in [false, true] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let commit = fixture.commit(60, &["inner/beds/north.txt"]);
        let text = fixture.told(CLAUDE, &commit);
        let edit = format!("{}/beds/north.txt", fixture.code);
        let inside = format!("{}/inner/beds/north.txt", fixture.code);
        let transcript = fixture.place("p/s.jsonl", text.replace(&edit, &inside));
        let mut expected = vec![link(session.clone(), "assisted", &["files:1"])];
        if has_inner {
            let inner = format!("{}/inner", fixture.code);
            fs::remove_dir_all(&inner).unwrap();
            git(&fixture.code, &["worktree", "add", "-q", &inner, "side"]);
            expected.clear();
        }
        fixture.queue_commit(1, 60, &commit);
        fixture.stop(2, &session, &transcript);
        fixture.drain();
        assert_eq!(fixture.links(&commit), expected, "{has_inner}");
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
    }
}

// REQ-LINK-008: whether a status hides the submodule has no bearing on the paths changed by a commit.
#[test]
fn a_hidden_submodule_still_changed() {
    let fixture = Fixture::with_store("sha1");
    let root = fixture.commit(1, &["root"]);
    let modules = b"[submodule \"north\"]\n path = mod\n url = ../north\n ignore = all\n";
    crate::write(&format!("{}/.gitmodules", fixture.code), modules);
    git(&fixture.code, &["add", ".gitmodules"]);
    let point_at = |id: &CommitId| {
        let entry = format!("160000,{},mod", id.as_str());
        git(
            &fixture.code,
            &["update-index", "--add", "--cacheinfo", &entry],
        );
    };
    point_at(&root);
    let previous = fixture.commit(10, &[]);
    point_at(&previous);
    let commit = fixture.commit(60, &[]);
    let text = fixture.told(CLAUDE, &root).replace("beds/north.txt", "mod");
    let transcript = fixture.place("p/s.jsonl", text);
    let session = claude(CLAUDE_ID);
    fixture.queue_commit(1, 60, &commit);
    fixture.stop(2, &session, &transcript);
    fixture.drain();
    assert_eq!(
        fixture.links(&commit),
        [link(session, "assisted", &["files:1"])]
    );
}

// REQ-LINK-005, REQ-LINK-008: the previous change of a path is one of an earlier commit, however far back it is and whatever
// signs the path has. An edit from before it says nothing.
#[test]
fn an_edit_counts_only_after_the_previous_change_of_its_path() {
    // The session edits the path at second 20.
    for (name, between) in [
        ("beds/north.txt", 1),
        ("[a]*?\\ \u{e9}.txt", 3),
        ("a\nb\r", 3),
        ("c", 120),
    ] {
        for (before, is_linked) in [(19, true), (20, false)] {
            let fixture = Fixture::with_store("sha1");
            let session = claude(CLAUDE_ID);
            fixture.commit(before, &[name, "plan.txt"]);
            // The session edits this one too, but not since it was changed last.
            let between = (0..between).map(|_| (before + 1, "plan.txt".to_string()));
            let others = ["a", "north.txt"].map(|other| (before + 1, other.to_string()));
            fixture.commit_all(between.chain(others));
            let commit = fixture.commit(60, &[name, "plan.txt"]);
            let escaped = name
                .replace('\\', "\\\\")
                .replace('\n', "\\n")
                .replace('\r', "\\r");
            let text = fixture.told(CLAUDE, &commit);
            let text = text.replace("beds/north.txt", &escaped);
            // To the second, as Git has it.
            let text = text.replace("08:00:20.400Z", "08:00:20.000Z");
            let transcript = fixture.place("p/s.jsonl", text);
            fixture.queue_commit(1, 60, &commit);
            fixture.stop(2, &session, &transcript);
            fixture.drain();
            let expected = is_linked.then(|| link(session, "assisted", &["files:1"]));
            let expected: Vec<Link> = expected.into_iter().collect();
            assert_eq!(fixture.links(&commit), expected, "{name:?} {before}");
            assert_eq!((fixture.queued(), fixture.log()), Default::default());
        }
    }
}

// REQ-LINK-008: a merge changed what it brought into the branch, and is compared with its first parent.
#[test]
fn a_merge_is_a_change_of_what_it_brought() {
    let fixture = Fixture::with_store("sha1");
    let session = claude(CLAUDE_ID);
    let other = fixture.dir.at("other");
    git(&fixture.code, &["worktree", "add", "-q", &other, "side"]);
    commit_in(&other, 5, &["beds/north.txt"]);
    // At second 1,700,000,000 of the clock, long before the session.
    let merge = ["merge", "-q", "--no-ff", "-m", "merged", "side"];
    git(&fixture.code, &["checkout", "-q", "-f", "main"]);
    git(&fixture.code, &merge);
    let merged = CommitId::new(git(&fixture.code, &["rev-parse", "HEAD"]).trim_end()).unwrap();
    let commit = fixture.commit(60, &["beds/north.txt"]);
    let transcript = fixture.place("p/s.jsonl", fixture.told(CLAUDE, &commit));
    fixture.queue_commit(1, 60, &commit);
    fixture.queue_commit(2, 60, &merged);
    fixture.stop(3, &session, &transcript);
    fixture.drain();
    let expected = link(session, "assisted", &["files:1"]);
    assert_eq!(fixture.links(&commit), [expected]);
    // The session edited the file long after the merge.
    assert_eq!(fixture.links(&merged), []);
    assert_eq!((fixture.queued(), fixture.log()), Default::default());
}

// REQ-NFR-004, REQ-LINK-008: the number of Git's commands does not grow with the commits of a rebase, nor with sessions.
#[test]
fn many_commits_cost_as_many_commands_as_one() {
    let commands = |commits: u64, sessions: u64| {
        let fixture = Fixture::with_store("sha1");
        let made: Vec<CommitId> = (0..commits)
            .map(|number| fixture.commit(30 + number, &["plan.txt", "beds/north.txt"]))
            .collect();
        for (number, commit) in (1..).zip(&made) {
            fixture.queue_commit(number, 100, commit);
        }
        for number in 0..sessions {
            let id = CLAUDE_ID.replace("0c1d2e3f4a5b", &format!("{number:012}"));
            let text = fixture.told(CLAUDE, &made[0]).replace(CLAUDE_ID, &id);
            let transcript = fixture.place(&format!("p/{id}.jsonl"), text);
            fixture.stop(500 + number, &claude(&id), &transcript);
        }
        let mut machine = Disturbed::new(&fixture.code);
        fixture.drain_with(&mut machine);
        assert_eq!((fixture.queued(), fixture.log()), Default::default());
        assert_eq!(fixture.links(&made[0]).len() as u64, sessions);
        machine.git.len()
    };
    let one = commands(1, 1);
    assert!(one < 30, "{one}");
    assert!(commands(40, 1) <= one, "{one}");
    assert!(commands(3, 20) <= one, "{one}");
}

// REQ-LINK-005, REQ-STORE-001: a sub-agent of Codex, whose file lies in a directory with all others, and the code repository
// stays as it is.
#[test]
fn a_drain_with_commits_leaves_the_code_repository_alone() {
    let fixture = Fixture::with_store("sha1");
    let commit = fixture.commit(60, &["x"]);
    let transcript = fixture.place("c/s.jsonl", fixture.told(CODEX_SUB, &commit));
    fixture.stop(1, &codex(CODEX_SUB_ID), &transcript);
    let markers = [("codex", Some(CODEX_SUB_ID))];
    fixture.queue(2, made(&fixture.code, 60, &commit, &markers));
    let code = crate::Footprint::of(&fixture.code);
    let output = shell("\"$1\" drain", &fixture.code, &path());
    assert_eq!(output.status.code(), Some(0));
    assert_eq!(crate::Footprint::of(&fixture.code), code);
    let expected = link(codex(CODEX_SUB_ID), "agent", &["env:codex"]);
    assert_eq!(fixture.links(&commit), [expected]);
}

// REQ-LINK-008, REQ-PRIV-004. In a later round, nominate from this clone's current, bounded redacted facts only.
#[test]
fn a_second_worktree_needs_current_facts_and_no_exclusion() {
    for cache in [
        "current",
        "absent",
        "excluded",
        "too large",
        "wrong snapshot",
    ] {
        let fixture = Fixture::with_store("sha1");
        let session = claude(CLAUDE_ID);
        let inner = format!("{}/inner", fixture.code);
        git(&fixture.code, &["worktree", "add", "-q", &inner, "side"]);
        let text = fixture.told(CLAUDE, &fixture.commit(11, &["x"]));
        let edit = format!("{}/beds/north.txt", fixture.code);
        let file = format!("{inner}/beds/north.txt");
        assert!(text.contains(&edit));
        let transcript = fixture.place("p/s.jsonl", text.replace(&edit, &file));
        fixture.stop(1, &session, &transcript);
        fixture.drain();
        let facts = format!(
            "{}/state/facts/{}",
            fixture.register(),
            session.id().as_str()
        );
        let previous = fs::read_to_string(&facts).unwrap();
        match cache {
            "absent" => fs::remove_file(&facts).unwrap(),
            "excluded" => fixture.configure("register.exclude", "other.txt"),
            "too large" => fs::File::create(&facts)
                .unwrap()
                .set_len(32 * 1024 * 1024 + 1)
                .unwrap(),
            "wrong snapshot" => {
                let prior = previous
                    .split_once(r#""snapshot":""#)
                    .unwrap()
                    .1
                    .split('"')
                    .next()
                    .unwrap();
                let changed = previous.replace(prior, &"a".repeat(prior.len()));
                fs::write(&facts, changed).unwrap();
            }
            _ => {}
        }
        let commit = commit_in(&inner, 60, &["beds/north.txt"]);
        fixture.queue(2, made(&inner, 60, &commit, &[]));
        fixture.drain();
        let links = fixture.links(&commit);
        if cache == "current" {
            assert_eq!(links, [link(session, "assisted", &["files:1"])]);
        } else {
            assert!(links.is_empty(), "{cache}: {links:?}");
        }
    }
}
