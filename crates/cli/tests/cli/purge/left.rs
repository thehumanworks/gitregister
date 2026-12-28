//! Content of a purged session that is still in the store of a clone: every command says so until it is gone, and each of
//! them tries again (ARCHITECTURE section 5.6).

use std::collections::BTreeSet;

use register_core::event::RemoteName;
use register_core::sync::purge::Waiting;

use super::*;
use crate::disturbed::Fault;
use crate::plant;

/// A ref of a person in the store, on the session of the tests.
const MINE: &str = "refs/heads/mine";

impl Fixture {
    /// Whether the file of the session of the tests says that the removal in this clone is not finished.
    pub(super) fn is_open_here(&self) -> bool {
        let Ok(bytes) = fs::read(self.note(SESSION)) else {
            return false;
        };
        let Ok(Parsed::Known(purging)) = Purging::parse(&bytes) else {
            panic!("it cannot be read");
        };
        purging.is_open_here()
    }

    /// The commits that the refs of the register lead to for the session of the tests, in order.
    pub(super) fn led_to(&self) -> Vec<String> {
        let id = key(SESSION).id().as_str().to_string();
        let format = "--format=%(objectname) %(refname)";
        let refs = git(self.store(), &["for-each-ref", format, "refs/register"]);
        let refs = refs.lines().filter(|line| line.ends_with(&id));
        let commits: BTreeSet<&str> = refs.filter_map(|line| line.split(' ').next()).collect();
        commits.into_iter().map(str::to_string).collect()
    }

    /// Makes that ref, and gives the commit.
    fn holds_on(&self) -> String {
        let name = crate::sync::session_name(SESSION);
        git(self.store(), &["update-ref", MINE, &name]);
        let commit = git(self.store(), &["rev-parse", MINE]);
        commit.trim().to_string()
    }

    fn lets_go(&self) {
        git(self.store(), &["update-ref", "-d", MINE]);
    }

    pub(super) fn status_here(&self) -> u64 {
        number(&self.run(&["status", "--json"]).json(), "purgingHere")
    }

    /// Checks that nothing is left and that nobody says so any more.
    #[track_caller]
    pub(super) fn is_rid(&self) {
        assert!(!self.holds(MARKER) && self.holds("Done."));
        assert_eq!(self.names("state/purging"), [""; 0]);
        assert_eq!(self.status_here(), 0);
        assert!(!self.ok(&["status"]).contains("deletions"));
    }
}

/// Whether a run says that the session is still here, in words and in the document of the same command.
#[track_caller]
fn says_left(two: &Two, one: &Fixture, command: &[&str], status: u8) {
    let ran = two.run(one, command);
    assert_eq!(ran.status, status, "{command:?} {}{}", ran.out, ran.err);
    let words = "codex:1 is purged, and it is not known that all of its content is gone from this clone: 'gitregister purge codex:1' says why.";
    assert_eq!(ran.err.contains(words), status == 2, "{}", ran.err);
    assert!(!ran.out.contains("removed here"), "{}", ran.out);
    let ran = two.run(one, &[command, &["--json"]].concat());
    let document = ran.json();
    assert_eq!(
        (ran.status, number(&document, "purgingHere")),
        (status, u64::from(status == 2))
    );
    assert_eq!(document.get("error").is_some(), status == 2);
}

pub(super) fn is_removed(document: &Json) -> bool {
    is(document.get("here").unwrap(), "isRemoved")
}

// REQ-PRIV-002: a ref that is not of gitregister keeps the content. No run says that it is gone, and none deletes that ref.
// When the person has deleted it, whichever command comes next finishes.
#[test]
fn what_a_ref_of_somebody_else_keeps_is_never_called_gone() {
    let rows: [&[&str]; 3] = [&["purge", SESSION], &["sync"], &["fetch"]];
    for (git_program, last) in gits()
        .into_iter()
        .flat_map(|git| rows.map(|row| (git.clone(), row)))
    {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let commit = one.holds_on();
        for number_of_run in 0..2 {
            let done = two.purge(one, 2);
            assert_eq!(results(&done), ended("origin", "done"));
            assert!(!is_removed(&done) && one.holds(MARKER));
            assert_eq!((one.waits(SESSION), one.is_open_here()), (vec![], true));
            let error = text(&done, "error");
            assert!(
                error.contains(&format!("update-ref --no-deref -d '{MINE}' {commit}; ")),
                "{error}"
            );
            let ran = two.run(one, &["purge", SESSION]);
            assert!(
                ran.err.contains(MINE) && !ran.out.contains("removed from"),
                "{ran:?}"
            );
            assert!(ran.out.contains("not known"), "{number_of_run} {ran:?}");
        }
        for command in [
            &["sync"][..],
            &["sync", "origin"],
            &["sync", "--dry-run"],
            &["fetch"],
        ] {
            says_left(&two, one, command, 2);
        }
        let status = one.ok(&["status"]);
        let row = "deletions     1 purged session not known to be gone from this clone: 'gitregister sync' tries again, 'gitregister purge <session>' says why\n";
        assert!(status.contains(row), "{status}");
        assert_eq!(one.status_here(), 1);
        one.shows_purged();
        assert_eq!(git(one.store(), &["rev-parse", MINE]).trim(), commit);

        one.lets_go();
        match last {
            ["purge", _] => assert!(is_removed(&two.purge(one, 0))),
            _ => says_left(&two, one, last, 0),
        }
        one.is_rid();
    }
}

// REQ-PRIV-002: the text of the first run says what is still there, and not that it was removed.
#[test]
fn the_text_never_says_removed_for_what_is_there() {
    let two = Two::with_session("all", gits()[0].clone());
    two.a.holds_on();
    let ran = two.run(&two.a, &["purge", SESSION]);
    let first = ran.out.lines().next().unwrap();
    assert!(
        first.starts_with("purged  codex:1  (2 snapshots with "),
        "{first}"
    );
    assert!(
        first.ends_with(" of transcripts not known to be gone from this clone)"),
        "{first}"
    );
}

// REQ-PRIV-002: Git does not pack the store. All of the session may be there still, so nothing says otherwise, and the next
// command does it, whichever it is.
#[test]
fn a_removal_that_failed_is_done_by_the_next_command() {
    for git_program in gits() {
        for last in [&["purge", SESSION][..], &["sync"], &["fetch"]] {
            let two = Two::with_session("all", git_program.clone());
            let mut machine = two.machine(&two.a);
            machine.refuses = Some(" gc ");
            let done = purge_on(&mut machine, SESSION, 2);
            assert_eq!(results(&done), ended("origin", "done"));
            assert!(!is_removed(&done) && !text(&done, "error").contains("codex:1"));
            assert!(two.a.is_open_here());
            assert_eq!(two.a.status_here(), 1);
            // It goes wrong again.
            let mut machine = two.machine(&two.a);
            machine.refuses = Some(" gc ");
            assert_eq!(run_on(last, &mut machine).status, 2);
            assert!(two.a.holds(MARKER) && two.a.is_open_here());
            assert_eq!(two.run(&two.a, last).status, 0);
            two.a.is_rid();
        }
    }
}

// REQ-PRIV-002, REQ-INST-006, DECISIONS D101: beside a ref that Git cannot walk the `git gc` of the removal ends with an error. The purge
// sends the person to `repair`, which names the ref, and what is said of it works.
// model: Store.APurgeIsFinished, Store.FinishedHereIsGone
#[test]
fn a_purge_beside_a_ref_that_git_cannot_walk_ends_with_what_repair_says() {
    for git_program in gits() {
        for case in ["no commit", "no ID", "damaged in a pack"] {
            let has_id = case != "no ID";
            let two = Two::with_session("all", git_program.clone());
            let one = &two.a;
            let content = match case {
                "no commit" => "2".repeat(40),
                "no ID" => "garbage".to_string(),
                _ => {
                    // The only copy of what is in a blob, in a pack that has its index.
                    let content = b"text of nobody else\n".repeat(20);
                    let files = [plant::file("only/here", content)];
                    let commit = plant::commit(&one.store(), &files);
                    let blob = git(
                        one.store(),
                        &["rev-parse", &format!("{}:only/here", commit.as_str())],
                    );
                    plant::pack(&one.store(), blob.trim());
                    let packs = fs::read_dir(format!("{}/objects/pack", one.store())).unwrap();
                    let paths = packs.map(|entry| entry.unwrap().path());
                    let newest = paths
                        .filter(|path| path.extension().is_some_and(|end| end == "pack"))
                        .min_by_key(|path| fs::metadata(path).unwrap().len());
                    let pack = newest.unwrap();
                    let mut bytes = fs::read(&pack).unwrap();
                    // After the header of the pack and that of the object.
                    bytes[20..24].iter_mut().for_each(|byte| *byte ^= 0xff);
                    fs::remove_file(&pack).unwrap();
                    fs::write(&pack, bytes).unwrap();
                    commit.as_str().to_string()
                }
            };
            let file = format!("{}/{MINE}", one.store());
            crate::write(&file, format!("{content}\n").as_bytes());
            for _ in 0..2 {
                let ran = two.run(one, &["purge", SESSION]);
                assert_eq!(ran.status, 2, "{}{}", ran.out, ran.err);
                assert!(ran.err.contains("`git gc` failed"), "{}", ran.err);
                assert!(ran.err.contains("Run 'gitregister repair'"), "{}", ran.err);
                assert!(!ran.out.contains("removed from this clone"), "{}", ran.out);
                assert!(one.is_open_here());
                // Nobody lists what is in a damaged pack.
                assert!(case == "damaged in a pack" || one.holds(MARKER));
            }
            let ran = two.run(one, &["repair"]);
            assert_eq!(ran.status, 2, "{}", ran.out);
            let start = format!("  remains: {MINE} ");
            let line = ran.out.lines().find(|line| line.starts_with(&start));
            let line = line.unwrap_or_else(|| panic!("{}", ran.out));
            if has_id {
                let (_, command) = line.split_once("delete the ref with: ").unwrap();
                let (command, _) = command.split_once("; what ").unwrap();
                let shell = std::process::Command::new("/bin/sh")
                    .envs([crate::support::ceiling()])
                    .args(["-c", command])
                    .status();
                assert!(shell.unwrap().success(), "{command}");
            } else {
                assert!(line.contains(&format!("move the file '{file}' out of it")));
                fs::remove_file(&file).unwrap();
            }
            assert!(is_removed(&two.purge(one, 0)));
            one.is_rid();
        }
    }
}

// REQ-PRIV-002: a file that cannot be removed may hold content, so the removal is not done.
#[test]
fn a_leftover_that_stays_is_said() {
    let two = Two::with_session("all", gits()[0].clone());
    let path = format!("{}/objects/pack/tmp_pack_Ab12", two.a.store());
    crate::write(&path, MARKER.as_bytes());
    let mut machine = two.machine(&two.a);
    machine.keeps = Some("tmp_pack_Ab12");
    assert!(!is_removed(&purge_on(&mut machine, SESSION, 2)));
    two.a.ok(&["fetch"]);
    assert!(!fs::exists(path).unwrap());
    two.a.is_rid();
}

// REQ-PRIV-002, REQ-STORE-007: the file is written before anything else. When it cannot be, nothing is purged, and nothing of a
// tombstone that arrives is merged.
#[test]
fn no_ref_goes_before_it_is_noted() {
    let two = Two::with_session("all", gits()[0].clone());
    let (before, there) = (two.a.everything(), two.refs());
    let mut machine = two.machine(&two.a);
    machine.unwritten = Some("state/purging/");
    let ran = run_on(&["purge", SESSION], &mut machine);
    assert!(
        ran.status == 2 && ran.err.contains("nothing was purged"),
        "{ran:?}"
    );
    assert_eq!((two.a.everything(), two.refs()), (before, there));
    assert!(is_removed(&two.purge(&two.a, 0)));
    two.a.is_rid();

    // The same in a clone that receives the tombstone.
    let mut machine = two.machine(&two.b);
    machine.unwritten = Some("state/purging/");
    assert_eq!(run_on(&["fetch"], &mut machine).status, 2);
    assert!(two.b.refs().contains(&crate::sync::session_name(SESSION)));
    assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
    two.b.is_rid();
}

// REQ-PRIV-002: the refs are not dropped, and everything after that works. The problem is said, and nobody calls it done.
#[test]
fn refs_that_do_not_go_are_said() {
    let two = Two::with_session("all", gits()[0].clone());
    // The first call of this kind writes the tombstone, and the second takes the refs away.
    let (register, saved) = (two.a.register(), two.a.dir.at("saved"));
    crate::copy(&register, &saved);
    let mut machine = two.machine(&two.a);
    purge_on(&mut machine, SESSION, 0);
    let mut calls = machine.git.iter().zip(&machine.of_git);
    calls.find(|(line, _)| line.contains("update-ref")).unwrap();
    let (_, at) = calls.find(|(line, _)| line.contains("update-ref")).unwrap();
    let fault = Some((*at, Fault::Fails));
    drop(machine);
    crate::copy(&saved, &register);
    let mut machine = two.machine(&two.a);
    machine.fault = fault;
    let done = purge_on(&mut machine, SESSION, 2);
    assert!(text(&done, "error").contains("was ended by signal 9"));
    assert!(!is_removed(&done));
    // The merge with the remote, in the same run, or this one takes the refs.
    two.a.ok(&["fetch"]);
    two.a.is_rid();
}

// REQ-PRIV-002: a killed writer left a ref with a state of the session that no other ref names. It is one of what is looked for.
#[test]
fn a_draft_of_a_killed_writer_is_looked_for_too() {
    for receives in [false, true] {
        let two = Two::with_session("all", gits()[0].clone());
        if receives {
            two.purge(&two.a, 0);
        }
        let one = if receives { &two.b } else { &two.a };
        let commit = one.holds_on();
        let id = key(SESSION).id().as_str().to_string();
        let later = Command::new("git")
            .envs([crate::support::ceiling()])
            .args(["-c", "user.name=t", "-c", "user.email=t@example.com"])
            .args(["commit-tree", "-m", "later", &format!("{commit}^{{tree}}")])
            .current_dir(one.store())
            .output()
            .unwrap();
        let later = String::from_utf8(later.stdout).unwrap().trim().to_string();
        let draft = format!("refs/register/tmp/1766430000000000000-2-3/{id}");
        git(one.store(), &["update-ref", &draft, &later]);
        git(one.store(), &["update-ref", MINE, &later]);
        let all = one.led_to();
        assert!(all.contains(&later) && all.len() > 1);
        let command = if receives {
            &["fetch"][..]
        } else {
            &["purge", SESSION]
        };
        assert_eq!(two.run(one, command).status, 2);
        assert!(one.is_open_here());
        one.lets_go();
        assert_eq!(two.run(one, command).status, 0);
        one.is_rid();
    }
}

// REQ-PRIV-002: a clone that receives the tombstone checks too. It looks at the remote, which has nothing any more, never
// counts the session as removed here, and says so with every run until it is gone.
#[test]
fn a_clone_that_receives_the_tombstone_checks_too() {
    for git_program in gits() {
        for command in [&["fetch"][..], &["sync"]] {
            let two = Two::with_session("all", git_program.clone());
            two.purge(&two.a, 0);
            two.b.holds_on();
            let ran = two.run(&two.b, &[command, &["--json"]].concat());
            assert_eq!(ran.status, 2, "{}", ran.err);
            let origin = list(&ran.json(), "remotes").remove(0);
            // The remote is done. It is this clone that is not.
            assert!(origin.get("error").is_none());
            let arrived = origin.get("arrived").unwrap();
            assert_eq!(
                (
                    number(arrived, "tombstones"),
                    number(arrived, "removedHere")
                ),
                (1, 0)
            );
            assert_eq!(number(&ran.json(), "purgingHere"), 1);
            assert_eq!((two.b.waits(SESSION), two.b.is_open_here()), (vec![], true));
            assert!(two.b.holds(MARKER));
            two.b.shows_purged();
            says_left(&two, &two.b, command, 2);
            let ran = two.run(&two.b, &["purge", SESSION]);
            assert!(ran.status == 2 && ran.err.contains(MINE), "{ran:?}");
            two.b.lets_go();
            says_left(&two, &two.b, command, 0);
            two.b.is_rid();
        }
    }
}

// REQ-PRIV-002: the same when Git does not pack the store there.
#[test]
fn a_clone_that_could_not_remove_the_objects_says_so() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        two.purge(&two.a, 0);
        let mut machine = two.machine(&two.b);
        machine.refuses = Some(" gc ");
        let ran = run_on(&["fetch"], &mut machine);
        assert_eq!(ran.status, 2);
        assert!(
            !ran.out.contains("removed here") && ran.err.contains("codex:1 is purged"),
            "{ran:?}"
        );
        // It shows while the remote is worked on, so its row has the sentence, and nothing is remembered against it.
        assert!(ran.out.contains("origin  incomplete"), "{}", ran.out);
        assert_eq!(two.b.error(), None);
        assert!(two.b.holds(MARKER) && two.b.status_here() == 1);
        assert_eq!(two.run(&two.b, &["fetch"]).status, 0);
        two.b.is_rid();
    }
}

// REQ-PRIV-002, REQ-NFR-007: a tombstone that arrives over a damaged file of its session. The clone writes the file anew and says
// so, with a removal here that is not finished and every remote that may hold something, none of them ordered.
#[test]
fn a_damaged_file_is_written_anew_by_a_tombstone_that_arrives() {
    for command in ["fetch", "sync"] {
        let two = Two::with_session("all", gits()[0].clone());
        two.purge(&two.a, 0);
        two.b.holds_on();
        let note = two.b.note(SESSION);
        crate::write(&note, b"{");
        let mut machine = two.machine(&two.b);
        // It is seen as it was written, before a remote is taken out of it.
        let written = std::rc::Rc::new(std::cell::RefCell::new(Vec::new()));
        let (seen, path) = (written.clone(), note.clone());
        machine.meanwhile = Some(Box::new(move || {
            seen.borrow_mut().push(fs::read(&path).unwrap());
        }));
        let ran = run_on(&[command], &mut machine);
        drop(machine);
        assert_eq!(ran.status, 2);
        assert!(ran.err.contains("so it was written anew"), "{}", ran.err);
        assert!(two.b.is_open_here() && two.b.waits(SESSION).is_empty());
        let Some(Ok(Parsed::Known(file))) =
            written.borrow().last().map(|bytes| Purging::parse(bytes))
        else {
            panic!("it was not written before the ledger moved");
        };
        let [origin] = file.remotes() else {
            panic!("{file:?}");
        };
        assert!(file.is_open_here() && !origin.is_ordered);
        two.b.lets_go();
        two.b.ok(&[command]);
        two.b.is_rid();
    }
}

// REQ-PRIV-002, REQ-NFR-007: over the file of a newer version nothing is merged from that remote, and the others go on.
#[test]
fn a_file_of_a_newer_version_stops_the_merge() {
    for command in ["fetch", "sync"] {
        let two = Two::with_session("all", gits()[0].clone());
        super::traces::second_remote(&two, &two.b, true);
        two.purge(&two.a, 0);
        let note = two.b.note(SESSION);
        let newer = br#"{"t":"purging","v":9}"#;
        crate::write(&note, newer);
        let refs = two.b.refs();
        let ran = two.run(&two.b, &[command, "--json"]);
        assert_eq!(ran.status, 2);
        assert!(ran.err.contains("newer gitregister"), "{}", ran.err);
        let remotes = list(&ran.json(), "remotes");
        let has_error = |remote| {
            let mut found = remotes.iter().filter(|one| text(one, "remote") == remote);
            found.next().unwrap().get("error").is_some()
        };
        assert!(has_error("origin") && !has_error("alpha"), "{}", ran.out);
        assert_eq!(fs::read(&note).unwrap(), newer);
        assert_eq!(two.b.refs(), refs);
        fs::remove_file(&note).unwrap();
        two.b.ok(&["fetch"]);
        assert!(!two.b.holds(MARKER));
    }
}

/// Puts a pack beside the others that has all of theirs and no index. Gives its path.
pub(super) fn without_index(one: &Fixture) -> String {
    let store = one.store();
    git(&store, &["repack", "-q", "-a", "-d"]);
    let packs = format!("{store}/objects/pack");
    let names = fs::read_dir(&packs).unwrap();
    let mut names = names.map(|entry| entry.unwrap().path());
    let whole = names.find(|path| path.extension().unwrap() == "pack");
    let odd = format!("{packs}/pack-{}.pack", "1".repeat(40));
    fs::copy(whole.unwrap(), &odd).unwrap();
    odd
}

// REQ-PRIV-002, REQ-STORE-007: a pack that has no index is what a Git leaves that was killed between its two renames. It can
// hold the transcript, and no Git ever looks into it. It gets its index, however old it is, and the same run takes the content.
#[test]
fn what_is_in_a_pack_without_its_index_goes() {
    for git_program in gits() {
        for command in ["purge codex:1", "repair"] {
            let two = Two::with_session("all", git_program.clone());
            let one = &two.a;
            let odd = without_index(one);
            let words: Vec<&str> = command.split(' ').collect();
            let ran = two.run(one, &words);
            assert_eq!(ran.status, 0, "{ran:?}");
            // One of the two packs is enough.
            assert!(!fs::exists(&odd).unwrap(), "{command}");
            if words[0] == "repair" {
                let done = "none to remove; made the index of 1 pack that had none";
                assert!(ran.out.contains(done), "{}", ran.out);
                assert!(one.holds(MARKER));
                one.ok(&["verify"]);
            } else {
                assert!(!one.holds(MARKER));
                one.is_rid();
            }
        }
    }
}

// REQ-PRIV-002, DECISIONS D101 point 6: a pack that a person moved out of the store is out of reach of a purge. What it brings when it is
// put back afterwards the same purge takes away once more.
// model: Store.FinishedHereIsGone
#[test]
fn a_purge_after_a_pack_came_back_takes_what_it_brought() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let odd = without_index(one);
        let mut machine = two.machine(one);
        let refusal = register_host::Output {
            status: 128,
            stdout: Vec::new(),
            stderr: b"fatal: Out of memory, malloc failed\n".to_vec(),
        };
        machine.answers = Some(("index-pack", refusal));
        assert!(!is_removed(&purge_on(&mut machine, SESSION, 2)));
        let ran = run_on(&["repair"], &mut machine);
        assert!(ran.status == 2 && ran.out.contains(&odd), "{}", ran.out);
        drop(machine);
        let outside = one.dir.at("outside.pack");
        fs::rename(&odd, &outside).unwrap();
        assert!(is_removed(&two.purge(one, 0)));
        one.is_rid();

        fs::copy(&outside, &odd).unwrap();
        let ran = two.run(one, &["repair"]);
        assert_eq!(ran.status, 0, "{}", ran.out);
        assert!(ran.out.contains("made the index of 1 pack"), "{}", ran.out);
        assert!(one.holds(MARKER));
        assert_eq!(two.run(one, &["purge", SESSION]).status, 0);
        one.is_rid();
    }
}

// REQ-PRIV-002, REQ-STORE-007, DECISIONS D96: a damaged single copy makes Git refuse a good pack. A purge does not try it in
// another way: it names the pack and stays open. A repair puts it right, and then the purge finishes.
#[test]
fn a_purge_beside_a_damaged_single_copy_is_finished_after_a_repair() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let store = one.store();
        let odd = without_index(one);
        let whole = fs::read(&odd).unwrap();
        let packs = format!("{store}/objects/pack");
        for entry in fs::read_dir(&packs).unwrap() {
            fs::remove_file(entry.unwrap().path()).unwrap();
        }
        plant::git_with(&store, &["unpack-objects", "-q"], &whole);
        fs::write(&odd, &whole).unwrap();
        let ledger = git(&store, &["rev-parse", "refs/register/ledger:format"]);
        let (start, end) = ledger.trim_end().split_at(2);
        let copy = format!("{store}/objects/{start}/{end}");
        fs::remove_file(&copy).unwrap();
        fs::write(&copy, "garbage").unwrap();

        let ran = two.run(one, &["purge", SESSION]);
        assert_eq!(ran.status, 2, "{ran:?}");
        assert!(ran.err.contains("repair"), "{ran:?}");
        assert!(fs::exists(&odd).unwrap() && fs::exists(&copy).unwrap());
        let ran = two.run(one, &["repair"]);
        let done = "removed 1 damaged file; made the index of 1 pack that had none";
        assert!(ran.status == 0 && ran.out.contains(done), "{ran:?}");
        assert!(one.holds(MARKER));
        assert_eq!(two.run(one, &["purge", SESSION]).status, 0);
        one.is_rid();
    }
}

/// The ID of a transcript of a session.
fn transcript(one: &Fixture, session: &str) -> String {
    let name = crate::sync::session_name(session);
    let inside = git(one.store(), &["ls-tree", "-r", &name]);
    let line = inside.lines().find(|line| line.ends_with("/transcript"));
    line.unwrap().split_whitespace().nth(2).unwrap().to_string()
}

/// The file that a single object has.
fn single(one: &Fixture, id: &str) -> String {
    let (start, end) = id.split_at(2);
    format!("{}/objects/{start}/{end}", one.store())
}

/// Makes every object a single one, and gives the file of the transcript of a session.
fn single_transcript(one: &Fixture, session: &str) -> String {
    let store = one.store();
    let id = transcript(one, session);
    git(&store, &["repack", "-q", "-a", "-d"]);
    let packs = format!("{store}/objects/pack");
    let mut whole = Vec::new();
    for entry in fs::read_dir(&packs).unwrap() {
        let path = entry.unwrap().path();
        if path.extension().unwrap() == "pack" {
            whole = fs::read(&path).unwrap();
        }
        fs::remove_file(path).unwrap();
    }
    plant::git_with(&store, &["unpack-objects", "-q"], &whole);
    single(one, &id)
}

// REQ-PRIV-002, REQ-STORE-007, DECISIONS D96 point 7: beside a file that is no object the newer Git ends its `gc` with an error when no
// ref reaches the object whose name the file has. The purge takes the file away first, whatever object it was.
// model: Store.FinishedHereIsGone, Store.APurgeIsFinished
#[test]
fn a_purge_beside_a_file_that_is_no_object_is_finished() {
    for git_program in gits() {
        for of in ["nothing", "the session", "the ledger"] {
            for content in ["", "garbage"] {
                let two = Two::with_session("all", git_program.clone());
                let one = &two.a;
                let store = one.store();
                let name = match of {
                    "nothing" => "12".repeat(20),
                    "the session" => transcript(one, SESSION),
                    _ => git(&store, &["rev-parse", "refs/register/ledger:format"]),
                };
                git(&store, &["repack", "-q", "-a", "-d"]);
                let copy = single(one, name.trim_end());
                crate::write(&copy, content.as_bytes());

                let ran = two.run(one, &["purge", SESSION]);
                assert_eq!(ran.status, 0, "{of}, {content:?}: {ran:?}");
                assert!(!fs::exists(&copy).unwrap(), "{of}, {content:?}");
                one.is_rid();
            }
        }
    }
}

// REQ-PRIV-002, REQ-STORE-007, DECISIONS D96 point 7: a `gc` that stops drops nothing, and neither does a purge whose question
// about the single files has no answer. The content is still there, so the purge stays open and says so.
// model: Store.FinishedHereIsGone
#[test]
fn a_gc_that_drops_nothing_ends_no_removal() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        // The other session needs it, and there is no other copy.
        let copy = single_transcript(one, "codex:7");
        let whole = fs::read(&copy).unwrap();
        fs::remove_file(&copy).unwrap();
        for content in [&whole[..whole.len() - 4], b"garbage"] {
            crate::write(&copy, content);
            let ran = two.run(one, &["purge", SESSION]);
            assert_eq!(ran.status, 2, "{ran:?}");
            assert!(!ran.out.contains("removed from this clone"), "{ran:?}");
            assert!(one.is_open_here());
            assert_eq!(fs::read(&copy).unwrap(), content);
            // It sends to the command that names the file, and not to a look at the person's own repository. What Git began is
            // gone: it can be as large as the store, and each try leaves one more.
            let advice = "in the store of the register. Run 'gitregister repair'";
            assert!(ran.err.contains(advice), "{ran:?}");
            assert!(!ran.err.contains("git fsck"), "{ran:?}");
            let unfinished = fs::read_dir(format!("{}/objects/pack", one.store()));
            let mut unfinished = unfinished.unwrap().map(|file| file.unwrap().file_name());
            assert!(!unfinished.any(|name| name.to_str().unwrap().contains("tmp")));
            let ran = two.run(one, &["repair"]);
            assert!(ran.status == 2 && ran.out.contains(&copy), "{ran:?}");
        }
        crate::write(&copy, &whole);
        assert!(one.holds(MARKER));
        let mut machine = two.machine(one);
        machine.refuses = Some("Loose: git");
        let ran = crate::run_on(&["purge", SESSION], &mut machine);
        assert_eq!(ran.status, 2, "{ran:?}");
        assert!(one.is_open_here() && one.holds(MARKER));
        assert!(!machine.git.iter().any(|command| command.contains(" gc ")));
        drop(machine);
        assert_eq!(two.run(one, &["purge", SESSION]).status, 0);
        one.is_rid();
    }
}

// REQ-PRIV-002, REQ-STORE-007: Git cannot make the index of a pack that was cut short. Nobody can tell what is in it, so it is named and
// nothing is called done until a person says that nothing is running.
#[test]
fn a_pack_that_cannot_get_an_index_keeps_the_purge_open() {
    let last = [&["purge", SESSION][..], &["sync"], &["fetch"]];
    // The older Git deletes such a pack when it packs the store itself.
    for (last, git_program) in last.into_iter().zip(gits().into_iter().rev().cycle()) {
        let two = Two::with_session("all", git_program);
        let one = &two.a;
        let path = format!("objects/pack/pack-{}.pack", "1".repeat(40));
        let odd = format!("{}/{path}", one.store());
        crate::write(&odd, MARKER.as_bytes());
        let words = format!(
            "A pack in the store has no index and Git cannot make one, so nobody can read it or empty it: {path}."
        );
        for command in [&["purge", SESSION][..], &["sync"], &["fetch"]] {
            let ran = two.run(one, command);
            assert!(ran.status == 2 && ran.err.contains(&words), "{ran:?}");
            assert!(ran.err.contains("repair --nothing-running"), "{ran:?}");
            assert!(!ran.out.contains("removed from this clone"), "{ran:?}");
            assert!(one.is_open_here());
        }
        let ran = two.run(one, &["repair"]);
        assert_eq!(ran.status, 2);
        for words in [
            &format!("{path} has no index, and Git cannot make one"),
            "repair --nothing-running'",
            // Packing would delete it with an older Git.
            "the store cannot be packed",
        ] {
            assert!(ran.out.contains(words), "{}", ran.out);
        }
        let ran = one.run(&["doctor"]);
        assert!(ran.out.contains("1 unfinished files"), "{}", ran.out);
        assert!(ran.out.contains(&path), "{}", ran.out);
        assert!(fs::exists(&odd).unwrap());

        let ran = two.run(one, &["repair", "--nothing-running"]);
        assert_eq!(ran.status, 0, "{ran:?}");
        assert!(ran.out.contains("removed 1 unindexed pack"), "{}", ran.out);
        assert!(!fs::exists(&odd).unwrap() && one.is_open_here());
        assert_eq!(two.run(one, last).status, 0, "{last:?}");
        one.is_rid();
    }
}

// REQ-STORE-007: a person packs the store, and gitregister comes when the new pack has its name and not its index yet.
// Afterwards that Git gives it the index and deletes the old packs, so the new one is all there is.
// model: Store.RefsNameWhatIsThere
#[test]
fn a_pack_that_a_person_is_making_is_not_taken() {
    for git_program in gits() {
        for command in [None, Some("repair"), Some("purge codex:7")] {
            let two = Two::with_session("all", git_program.clone());
            let (store, packed) = (two.a.store(), two.a.dir.at("packed.git"));
            git(&store, &["repack", "-q", "-a", "-d"]);
            two.a.did("codex:8", "more", 1, "HEAD");
            crate::copy(&store, &packed);
            git(&packed, &["repack", "-q", "-a", "-d"]);
            let packs = |store: &str| {
                let names = fs::read_dir(format!("{store}/objects/pack")).unwrap();
                let mut names: Vec<String> = names
                    .map(|entry| entry.unwrap().file_name().into_string().unwrap())
                    .collect();
                names.retain(|name| name.ends_with(".pack"));
                names
            };
            let (old, new) = (packs(&store), packs(&packed).remove(0));
            assert!(old.len() == 1 && old[0] != new);
            let place = |store: &str, name: &str| format!("{store}/objects/pack/{name}");
            let index = |name: &str| name.replace(".pack", ".idx");
            fs::copy(place(&packed, &new), place(&store, &new)).unwrap();

            if let Some(command) = command {
                let words: Vec<&str> = command.split(' ').collect();
                let ran = two.run(&two.a, &words);
                assert_eq!(ran.status, 0, "{ran:?}");
            }
            two.a.did("codex:9", "while it packs", 1, "HEAD");
            assert!(command.is_some() || !fs::exists(place(&store, &index(&new))).unwrap());

            // Git puts its index in place whether or not there is one, and deletes the packs that it listed at the start.
            let end = place(&store, &index(&new));
            let _ = fs::remove_file(&end);
            fs::copy(place(&packed, &index(&new)), &end).unwrap();
            for name in [&old[0], &index(&old[0])] {
                let _ = fs::remove_file(place(&store, name));
            }
            git(&store, &["prune-packed", "-q"]);
            two.a.ok(&["verify"]);
            assert!(two.a.holds(MARKER));
            let purged = command.is_some_and(|command| command.starts_with("purge"));
            let stay = ["codex:7", "codex:8", "codex:9"];
            for session in &stay[usize::from(purged)..] {
                assert!(
                    !two.a.ok(&["transcript", session]).is_empty(),
                    "{command:?}"
                );
            }
        }
    }
}

// REQ-PRIV-002: Git keeps the whole of a pack that is marked as one of a partial clone. That is what is said, with its name, and
// not that a ref holds the content.
#[test]
fn a_pack_that_git_keeps_whole_is_named() {
    for git_program in gits() {
        let two = Two::with_session("all", git_program);
        let store = two.a.store();
        git(&store, &["repack", "-q", "-a", "-d"]);
        let names = fs::read_dir(format!("{store}/objects/pack")).unwrap();
        let mut names = names.map(|entry| entry.unwrap().path());
        let pack = names
            .find(|path| path.extension().unwrap() == "pack")
            .unwrap();
        fs::write(pack.with_extension("promisor"), "").unwrap();
        let done = two.purge(&two.a, 2);
        let error = text(&done, "error");
        // Git writes such a pack anew too, and the new one has a mark of its own.
        let marked = || {
            let names = fs::read_dir(format!("{store}/objects/pack")).unwrap();
            let mut paths: Vec<_> = names.map(|entry| entry.unwrap().path()).collect();
            paths.retain(|path| path.extension().unwrap() == "promisor");
            paths
        };
        assert!(!marked().is_empty());
        for mark in marked() {
            assert!(error.contains(mark.to_str().unwrap()), "{error}");
        }
        assert!(
            error.contains(".promisor") && !error.contains("refs"),
            "{error}"
        );
        assert!(!is_removed(&done));
        for mark in marked() {
            fs::remove_file(mark).unwrap();
        }
        two.a.ok(&["sync"]);
        two.a.is_rid();
    }
}

/// Writes a file by hand.
fn plant(one: &Fixture, note: &Purging) {
    let bytes = note.encode().unwrap().unwrap();
    crate::write(&one.note(SESSION), &bytes);
}

// REQ-PRIV-002, REQ-STORE-007: a file alone is what a purge leaves that ended before its tombstone. Whatever command comes next
// goes on from it: the tombstone with the time of the file, and the removal here and there. The part here needs no remote.
#[test]
fn a_file_without_a_tombstone_is_gone_on_from() {
    let commands = [&["sync"][..], &["fetch"], &["purge", SESSION]];
    let all = commands
        .iter()
        .flat_map(|one| [(*one, false), (*one, true)]);
    for (command, is_away) in all {
        let two = Two::with_session("all", gits()[0].clone());
        let time = register_core::ids::Time::new(5).unwrap();
        let stamp = register_core::event::EventName::new(1, 2, 3).unwrap();
        let origin = Waiting {
            is_ordered: true,
            ..Waiting::new(&RemoteName::new("origin").unwrap(), None, stamp)
        };
        plant(
            &two.a,
            &Purging::purge(&key(SESSION), time, vec![origin], None),
        );
        let away = two.a.dir.at("away.git");
        if is_away {
            fs::rename(&two.remote, &away).unwrap();
        }
        let status = two.run(&two.a, command).status;
        assert_eq!(status, 2 * u8::from(is_away), "{command:?}");
        assert!(!two.a.holds(MARKER) && !two.a.is_open_here());
        two.a.shows_purged();
        let at = register_core::sync::purge::purged_at(&key(SESSION), &two.a.ledger());
        assert_eq!(at, Some(time));
        if is_away {
            fs::rename(&away, &two.remote).unwrap();
        }
        assert_eq!(two.has_marker(), is_away || command == ["fetch"]);
        two.a.ok(&["sync"]);
        assert!(!two.has_marker());
        two.a.is_rid();
    }
}

// REQ-PRIV-002: a file of an earlier form does not name its session. Without the tombstone nobody knows which one is meant, so
// nothing is deleted, and it is said how to go on.
#[test]
fn a_file_that_names_no_session_deletes_nothing() {
    let two = Two::with_session("all", gits()[0].clone());
    let commit = "1".repeat(40);
    let note = format!(
        r#"{{"at":5,"here":["{commit}"],"kind":"purge","remotes":[{{"remote":"origin"}}],"t":"purging","v":1}}"#
    );
    crate::write(&two.a.note(SESSION), note.as_bytes());
    let (refs, there) = (two.a.refs(), two.refs());
    for command in ["sync", "fetch"] {
        let ran = two.run(&two.a, &[command]);
        assert_eq!(ran.status, 2);
        assert!(ran.err.contains("with its whole key"), "{}", ran.err);
    }
    assert_eq!((two.a.refs(), two.refs()), (refs, there));
    assert!(two.a.holds(MARKER));
    two.purge(&two.a, 0);
    two.a.is_rid();
}

// REQ-PRIV-003: this version cannot finish a scrub. It leaves the note and the session, and never deletes the whole instead.
#[test]
fn a_scrub_that_waits_is_no_purge() {
    let two = Two::with_session("all", gits()[0].clone());
    let note = r#"{"at":5,"kind":"scrub","remotes":[{"remote":"origin"}],"t":"purging","v":1}"#;
    crate::write(&two.a.note(SESSION), note.as_bytes());
    let there = two.refs();
    let ran = two.run(&two.a, &["sync"]);
    assert_eq!(ran.status, 2);
    assert!(ran.err.contains("a scrub of the session"), "{}", ran.err);
    assert_eq!(two.refs(), there);
    assert!(two.a.holds(MARKER));
    // Of a session that was purged since, too: what waits is still called a scrub.
    two.a.refused(&["purge", SESSION, "--give-up", "origin"]);
    assert_eq!(fs::read(two.a.note(SESSION)).unwrap(), note.as_bytes());
}
