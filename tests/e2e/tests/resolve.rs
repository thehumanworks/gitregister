//! `resolve`: REQ-LINEAGE-003 and REQ-LINEAGE-005 (ARCHITECTURE §5.7, §7.1 and §7.3, FORMATS §8, DECISIONS D52 and D54).

use e2e::killing::{Step, killing_git};
use e2e::transport::{script, with_each_git};
use e2e::{Format, Json, Repo, Run, Sandbox, Started, link_record, session_id, text};

const RUN_1: &str = "my-agent:run_1";
const RUN_2: &str = "my-agent:run_2";
const CODEX: &str = "codex:s-3";
const EVIDENCE: &str = r#""kind":"agent","evidence":["tool-commit"]"#;
const AT: u64 = 1_766_440_000;
const NO_PROOF: &str = "Equal patches do not prove that one commit was made from the other.";

/// Runs a test with both Gits and both object formats.
fn with_each(test: impl Fn(&Sandbox, Format)) {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            test(&Sandbox::plain(git), format);
        }
    });
}

/// Makes the register of a repository and says that a hook linked these commits. Every commit of a test is made before, so
/// no hook of gitregister sees one.
fn record(repo: &Repo, links: &[(&str, &str)]) {
    repo.register(&["init"]).ok();
    let links = links
        .iter()
        .map(|(commit, session)| link_record(commit, session, AT, EVIDENCE));
    repo.store().add_records(&Vec::from_iter(links));
}

fn short(id: &str) -> &str {
    &id[..12]
}

/// The commits of a range, the oldest first.
fn ids(repo: &Repo, range: &str) -> Vec<String> {
    let listed = repo.git(&["rev-list", "--reverse", range]);
    listed.lines().map(str::to_string).collect()
}

/// `<evidence> <session> [<origin>][: <reason>]` for each item of a list of the one commit.
fn items(json: &Json, list: &str) -> Vec<String> {
    assert_eq!(json.at("commits").items().len(), 1);
    let items = json.at("commits.0").at(list).items().iter();
    let words = items.map(|item| {
        let session = item.get("session").map_or("-", |one| {
            assert_eq!(session_id(one.at("key").text()), one.at("id").text());
            one.at("key").text()
        });
        let mut words = format!("{} {session}", item.at("evidence").text());
        if let Some(origin) = item.get("origin") {
            words += &format!(" {}", short(origin.text()));
        }
        if let Some(reason) = item.get("reason") {
            words += &format!(": {}", reason.text());
        }
        words
    });
    words.collect()
}

/// `<origin> <sessions>` for each commit of a list of the one commit.
fn origins(json: &Json, list: &str) -> Vec<String> {
    let origins = json.at("commits.0").at(list).items().iter();
    let words = origins.map(|one| {
        let sessions = one.at("sessions").items().iter();
        let keys: Vec<&str> = sessions.map(|one| one.at("key").text()).collect();
        format!("{} {}", short(one.at("origin").text()), keys.join(" "))
    });
    words.collect()
}

/// `<kind> <session> [<origin>] <evidence> <observations>` for each link that `show` has of a commit.
fn shown(repo: &Repo, commit: &str) -> Vec<String> {
    let run = repo.register(&["show", commit, "--json"]);
    let json = run.ok().json();
    let sessions = json.at("commits.0.sessions").items().iter();
    let links = sessions.flat_map(|session| {
        session.at("links").items().iter().map(|link| {
            let origin = link
                .get("origin")
                .map_or(String::new(), |origin| format!("{} ", short(origin.text())));
            format!(
                "{} {} {origin}{} {}",
                link.at("kind").text(),
                session.at("key").text(),
                link.at("evidence").strings().join("+"),
                link.at("observations").number()
            )
        })
    });
    links.collect()
}

/// Runs `resolve` and gives its document. The user's repository stays as it is.
#[track_caller]
fn resolved(repo: &Repo, args: &[&str]) -> Json {
    let run = repo.register_watched(&[&["resolve", "--json"], args].concat());
    run.ok().json()
}

/// Runs a `resolve` that writes, and gives its document. It makes one commit of the ledger or, when it has nothing to write,
/// none, and what it leaves is in order.
#[track_caller]
fn written(repo: &Repo, args: &[&str]) -> Json {
    let store = repo.store();
    let count = || match store.ledger_head() {
        Some(head) => store.git(&["rev-list", "--count", &head]),
        None => "0".to_string(),
    };
    let before: u64 = count().parse().unwrap();
    let json = resolved(repo, &[args, &["--write"]].concat());
    assert_eq!(json.at("isWritten").canonical(), "true");
    let commits = json.at("commits").items().iter();
    let is_new = commits
        .clone()
        .any(|one| !one.at("written").items().is_empty());
    let after: u64 = count().parse().unwrap();
    assert_eq!(after - before, u64::from(is_new));
    repo.register(&["verify"]).ok();
    repo.store().assert_sound();
    json
}

/// The new commit on `main` that was made from the last commit of `topic`, by `cherry-pick` and without a hook. The message
/// of both names a session.
struct Picked {
    repo: Repo,
    original: String,
    copy: String,
}

impl Picked {
    fn new(sandbox: &Sandbox, format: Format, name: &str) -> Picked {
        let repo = sandbox.repo_with(name, format);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("new.txt", "new\n");
        let original = repo.commit(&format!("Add a file\n\nAgent-Session: {CODEX}\n"));
        repo.git(&["checkout", "-q", "main"]);
        repo.write("readme.txt", "one\ntwo\nthree\n");
        repo.commit("Third commit");
        repo.git(&["cherry-pick", "topic"]);
        let copy = repo.head();
        assert_ne!(copy, original);
        Picked {
            repo,
            original,
            copy,
        }
    }
}

// REQ-LINEAGE-005, REQ-LINEAGE-002, REQ-LINK-004, REQ-STORE-004, REQ-QUERY-006: what a cherry-pick kept in its message would
// be written unasked, never, or again and again.
#[test]
fn a_session_that_the_message_names_is_recorded_once() {
    with_each(|sandbox, format| {
        let Picked {
            repo,
            original,
            copy,
        } = Picked::new(sandbox, format, "code");
        record(&repo, &[(&original, RUN_1)]);
        let head = repo.store().ledger_head();
        let (id, from) = (short(&copy), short(&original));
        let run = repo.register_watched(&["resolve", "HEAD"]);
        assert_eq!(
            run.ok().out(),
            format!(
                "{id}  Add a file\n  {CODEX}  named in the message: not recorded yet\n  {RUN_1}  candidate {from}, an equal patch: left out, candidate not accepted\n    {NO_PROOF}\n    'gitregister resolve {copy} --write' records what is not recorded yet\n    'gitregister resolve {copy} --write --accept-candidates' also records the candidate\n"
            )
        );
        let run = repo.register_watched(&["resolve", "HEAD", "--json"]);
        let of = |key: &str| format!(r#"{{"key":"{key}","id":"{}"}}"#, session_id(key));
        assert_eq!(
            run.ok().out(),
            format!(
                "{{\"commits\":[{{\"id\":\"{copy}\",\"subject\":\"Add a file\",\"named\":[{{\"key\":\"{CODEX}\",\"id\":\"{}\",\"hasEntry\":false}}],\"candidates\":[{{\"origin\":\"{original}\",\"sessions\":[{}]}}],\"from\":[],\"written\":[{{\"session\":{},\"evidence\":\"trailer\"}}],\"leftOut\":[{{\"session\":{},\"evidence\":\"patch-id\",\"origin\":\"{original}\",\"reason\":\"candidate not accepted\"}}],\"mayBeIncomplete\":false}}],\"rangeIsCut\":false,\"isWritten\":false,\"candidatesNotSearched\":false,\"queueNotRead\":false}}\n",
                session_id(CODEX),
                of(RUN_1),
                of(CODEX),
                of(RUN_1)
            )
        );
        assert_eq!(repo.store().ledger_head(), head, "it only looks");

        let run = repo.register_watched(&["resolve", "HEAD", "--write"]);
        assert_eq!(
            run.ok().out(),
            format!(
                "{id}  Add a file\n  {CODEX}  named in the message: recorded\n  {RUN_1}  candidate {from}, an equal patch: left out, candidate not accepted\n    {NO_PROOF}\n    'gitregister resolve {copy} --write --accept-candidates' also records the candidate\n"
            )
        );
        repo.register(&["verify"]).ok();
        let expected = [format!("derived {CODEX} trailer 1")];
        assert_eq!(shown(&repo, "HEAD"), expected);

        let head = repo.store().ledger_head();
        let json = written(&repo, &["HEAD"]);
        assert_eq!(items(&json, "written"), [""; 0]);
        let left = [
            format!("trailer {CODEX}: already recorded"),
            format!("patch-id {RUN_1} {from}: candidate not accepted"),
        ];
        assert_eq!(items(&json, "leftOut"), left);
        assert_eq!(json.at("commits.0.named").items().len(), 0);
        repo.register(&["resolve", "HEAD", "--write"])
            .ok()
            .says(&format!(
                "  {CODEX}  named in the message: left out, already recorded\n"
            ));
        assert_eq!(repo.store().ledger_head(), head, "a repeat writes nothing");
        // The original has a link that a hook made, and names another session.
        let json = resolved(&repo, &["topic"]);
        assert_eq!(items(&json, "written"), [format!("trailer {CODEX}")]);
    });
}

/// Three commits on `topic`, each linked to a session, and their copies on `main` after a rebase without hooks.
struct Rebased {
    repo: Repo,
    originals: Vec<String>,
    copies: Vec<String>,
}

const OF_THREE: [&str; 3] = [RUN_1, RUN_2, CODEX];

impl Rebased {
    fn new(sandbox: &Sandbox, format: Format) -> Rebased {
        let repo = sandbox.repo_with("code", format);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("a.txt", "a\n");
        repo.commit("One");
        repo.write("readme.txt", "one\ntwo\n\nmore\n");
        repo.write("sub/b.txt", "b\n");
        repo.commit("Two");
        std::fs::remove_file(repo.dir.join("a.txt")).unwrap();
        repo.commit("Three");
        let originals = ids(&repo, "main..topic");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("src/main.txt", "fn main() {}\n");
        repo.commit("Elsewhere");
        repo.git(&["branch", "old", "topic"]);
        repo.git(&["rebase", "-q", "main", "topic"]);
        let copies = ids(&repo, "main..topic");
        assert_eq!((originals.len(), copies.len()), (3, 3));
        assert!(originals.iter().zip(&copies).all(|(old, new)| old != new));
        let links = originals.iter().map(String::as_str).zip(OF_THREE);
        record(&repo, &Vec::from_iter(links));
        Rebased {
            repo,
            originals,
            copies,
        }
    }

    /// What `show` has of each copy when its original was taken for its origin.
    fn check(&self) {
        let pairs = self.originals.iter().zip(&self.copies).zip(OF_THREE);
        for ((original, copy), session) in pairs {
            let expected = [format!("derived {session} {} patch-id 1", short(original))];
            assert_eq!(shown(&self.repo, copy), expected);
        }
    }
}

// REQ-LINEAGE-003, REQ-LINEAGE-005: after a rebase that no hook saw, a team would not find the sessions of its commits, or an
// equal patch would be taken for a proof.
#[test]
fn a_rebase_that_no_hook_saw() {
    with_each(|sandbox, format| {
        let rebased = Rebased::new(sandbox, format);
        let repo = &rebased.repo;
        let pairs = rebased.originals.iter().zip(&rebased.copies).zip(OF_THREE);
        for ((original, copy), session) in pairs {
            let json = resolved(repo, &[copy]);
            let expected = [format!("{} {session}", short(original))];
            assert_eq!(origins(&json, "candidates"), expected);
            assert_eq!(items(&json, "written"), [""; 0]);
        }
        let head = repo.store().ledger_head();
        let run = repo.register_watched(&["resolve", "main..topic", "--write"]);
        run.ok().says(NO_PROOF);
        for copy in &rebased.copies {
            run.says(&format!(
                "    'gitregister resolve {copy} --write --accept-candidates' also records the candidate\n"
            ));
        }
        assert_eq!(repo.store().ledger_head(), head, "a candidate was written");

        let json = written(repo, &["main..topic", "--accept-candidates"]);
        assert_eq!(json.at("commits").items().len(), 3);
        rebased.check();
        // One commit of the ledger for the three.
        let head = head.unwrap();
        let range = format!("{head}..{}", repo.store().ledger_head().unwrap());
        assert_eq!(repo.store().git(&["rev-list", "--count", &range]), "1");
        // The copies are linked now, and none is a candidate for its original.
        let json = resolved(repo, &[&rebased.originals[0]]);
        assert_eq!(items(&json, "leftOut"), [""; 0]);
    });
}

/// A branch with two linked commits, and its squash on `main`, made by hand with the trailers of the branch's commits.
struct Squashed {
    repo: Repo,
    branch: Vec<String>,
    squash: String,
}

impl Squashed {
    fn new(sandbox: &Sandbox, format: Format) -> Squashed {
        let repo = sandbox.repo_with("code", format);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("a.txt", "a\n");
        repo.commit(&format!("One\n\nAgent-Session: {RUN_1}\n"));
        repo.write("b.txt", "b\n");
        repo.commit(&format!("Two\n\nAgent-Session: {CODEX}\n"));
        let branch = ids(&repo, "main..topic");
        repo.git(&["checkout", "-q", "main"]);
        repo.git(&["merge", "-q", "--squash", "topic"]);
        let message = format!("Both (#7)\n\nAgent-Session: {RUN_1}\nAgent-Session: {CODEX}\n");
        let squash = repo.commit(&message);
        record(
            &repo,
            &[
                (&branch[0], RUN_1),
                (&branch[1], RUN_1),
                (&branch[1], RUN_2),
            ],
        );
        Squashed {
            repo,
            branch,
            squash,
        }
    }
}

// REQ-LINEAGE-005: a person who says where a squash came from would get links that they did not state, or none.
#[test]
fn a_squash_and_the_range_it_was_made_from() {
    with_each(|sandbox, format| {
        let Squashed {
            repo,
            branch,
            squash,
        } = Squashed::new(sandbox, format);
        let [one, two] = [&branch[0], &branch[1]].map(|id| short(id));
        let id = short(&squash);
        let args = ["main", "--from", "main~1..topic"];
        let run = repo.register_watched(&[&["resolve"], &args[..]].concat());
        let newest_first = format!(
            "  {RUN_1}  named in the message: left out, not stated\n  {CODEX}  named in the message: left out, not stated\n  {RUN_1}  from {two}: not recorded yet\n  {RUN_2}  from {two}: not recorded yet\n  {RUN_1}  from {one}: not recorded yet\n"
        );
        assert_eq!(
            run.ok().out(),
            format!(
                "{id}  Both (#7)\n{newest_first}    'gitregister resolve {squash} --from main~1..topic --write' records what is not recorded yet\n"
            )
        );
        let json = written(&repo, &args);
        assert_eq!(
            origins(&json, "from"),
            [format!("{two} {RUN_1} {RUN_2}"), format!("{one} {RUN_1}")]
        );
        assert_eq!(origins(&json, "candidates"), [""; 0]);
        assert_eq!(
            items(&json, "leftOut"),
            [RUN_1, CODEX].map(|key| format!("trailer {key}: not stated"))
        );
        let mut expected = vec![
            format!("derived {RUN_1} {one} range 1"),
            format!("derived {RUN_1} {two} range 1"),
            format!("derived {RUN_2} {two} range 1"),
        ];
        let mut links = shown(&repo, "main");
        links.sort();
        expected.sort();
        assert_eq!(links, expected);
        let json = written(&repo, &args);
        assert_eq!(items(&json, "written"), [""; 0]);

        // A range that has the squash itself, which has links now, and one whose commits have none.
        let json = written(&repo, &["main", "--from", "main~1..main"]);
        let left = items(&json, "leftOut");
        assert!(
            left.contains(&format!("range {RUN_1} {id}: is the commit itself")),
            "{left:?}"
        );
        let run = repo.register_watched(&["resolve", "main~1", "--from", "main~1"]);
        run.ok().says(&format!(
            "  no session  from {}: left out, is the commit itself\n  no commit of the range has a session\n",
            short(&ids(&repo, "main")[1])
        ));
        let json = resolved(&repo, &["main~1", "--from", "main~1"]);
        let expected = format!(
            "range - {}: is the commit itself",
            short(&ids(&repo, "main")[1])
        );
        assert_eq!(items(&json, "leftOut"), [expected]);
    });
}

// REQ-LINK-004, REQ-LINEAGE-005: two ways to one origin would be two links, or the second would be lost.
#[test]
fn two_ways_to_one_origin_are_one_link() {
    with_each(|sandbox, format| {
        let Picked { repo, original, .. } = Picked::new(sandbox, format, "code");
        record(&repo, &[(&original, RUN_1)]);
        let from = short(&original);
        let json = written(&repo, &["main", "--accept-candidates"]);
        let expected = [
            format!("trailer {CODEX}"),
            format!("patch-id {RUN_1} {from}"),
        ];
        assert_eq!(items(&json, "written"), expected);
        // One commit is a range of one.
        let json = written(&repo, &["main", "--from", "topic"]);
        assert_eq!(items(&json, "written"), [format!("range {RUN_1} {from}")]);
        let mut links = shown(&repo, "main");
        links.sort();
        let expected = [
            format!("derived {CODEX} trailer 1"),
            format!("derived {RUN_1} {from} patch-id+range 2"),
        ];
        assert_eq!(links, expected);
    });
}

// REQ-LINEAGE-005, REQ-LINK-009: what a person withdrew would come back by another way.
#[test]
fn a_withdrawn_pair_is_never_proposed() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let picked = Picked::new(&sandbox, Format::Sha1, "code");
        let (repo, original) = (&picked.repo, &picked.original);
        record(repo, &[(original, RUN_1), (original, CODEX)]);
        for key in [RUN_1, CODEX] {
            repo.register(&["unlink", "main", key]).ok();
        }
        let from = short(original);
        // With a link by a person the commit has its sessions, and gets no candidate for them.
        let check = |links: usize| {
            let head = repo.store().ledger_head();
            let json = written(repo, &["main", "--accept-candidates"]);
            assert_eq!(items(&json, "written"), [""; 0]);
            let mut expected = vec![format!("trailer {CODEX}: withdrawn")];
            if links == 0 {
                expected.push(format!("patch-id {CODEX} {from}: withdrawn"));
                expected.push(format!("patch-id {RUN_1} {from}: withdrawn"));
            }
            assert_eq!(items(&json, "leftOut"), expected);
            assert_eq!(json.at("commits.0.named").items().len(), 0);
            let json = written(repo, &["main", "--from", "topic~1..topic"]);
            assert_eq!(items(&json, "written"), [""; 0]);
            let left = items(&json, "leftOut");
            assert_eq!(left.len(), 3, "{left:?}");
            assert!(left.iter().all(|one| one.ends_with(": withdrawn")));
            let run = repo.register(&["resolve", "main"]);
            run.ok().hides("--write").hides("not recorded yet");
            assert_eq!(repo.store().ledger_head(), head);
            assert_eq!(shown(repo, "main").len(), links);
        };
        check(0);
        // Only the word of a person counts for such a pair, also when it was the last one.
        for key in [RUN_1, CODEX] {
            repo.register(&["link", "main", key]).ok();
        }
        check(2);
    });
}

// REQ-LINEAGE-003: a merge or an empty commit would end the command, or have a patch equal to that of every other one.
#[test]
fn commits_without_a_patch_have_no_candidates() {
    with_each(|sandbox, format| {
        let repo = sandbox.repo_with("code", format);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("a.txt", "a\n");
        repo.commit("One");
        repo.git(&["checkout", "-q", "main"]);
        repo.git(&["commit", "-q", "--allow-empty", "-m", "Empty"]);
        repo.git(&["commit", "-q", "--allow-empty", "-m", "Empty too"]);
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "topic"]);
        repo.git(&["checkout", "-q", "-b", "other", "HEAD~1"]);
        repo.git(&["merge", "-q", "--no-ff", "-m", "Merge again", "topic"]);
        // The first commit of a history is a change too.
        repo.git(&["checkout", "-q", "--orphan", "alone", "main~4"]);
        repo.commit("First commit, once more");
        // Each has a session of its own: for one that a commit has too it would get no candidate anyway.
        let commits = ids(&repo, "--all");
        let sessions = commits.iter().map(|id| format!("my-agent:{id}"));
        let sessions = Vec::from_iter(sessions);
        let links = commits.iter().map(String::as_str);
        let links = links.zip(sessions.iter().map(String::as_str));
        record(&repo, &Vec::from_iter(links));
        for name in ["main", "main~1", "main~2", "other", "topic"] {
            let json = resolved(&repo, &[name]);
            assert_eq!(origins(&json, "candidates"), [""; 0], "{name}");
            let flag = json.at("commits.0.mayBeIncomplete").canonical();
            assert_eq!(flag, "false", "{name}");
        }
        let first = repo.git(&["rev-list", "--max-parents=0", "main"]);
        let json = resolved(&repo, &["alone"]);
        let expected = format!("{} my-agent:{first}", short(&first));
        assert_eq!(origins(&json, "candidates"), [expected]);
        let run = repo.register(&["resolve", "main", "--from", "HEAD..HEAD"]);
        run.ok().says("no commit of the range has a session");
        // Nothing is asked about no commit.
        assert_eq!(repo.register(&["resolve", "HEAD..HEAD"]).ok().out(), "");
    });
}

/// Kills a run at its first call of Git, then one at its second, and so on until one gets through, and checks after each that
/// all was written or nothing, and that the same command then completes the work.
fn killed_at_each_call_of_git(step: Step) {
    let sandbox = Sandbox::new();
    let rebased = Rebased::new(&sandbox, Format::Sha1);
    let (repo, store) = (&rebased.repo, rebased.repo.store());
    let head = store.ledger_head().unwrap();
    let picture = repo.picture();
    let args = ["resolve", "main..topic", "--write", "--accept-candidates"];
    let mut was_done = false;
    for call in 1.. {
        assert!(call < 100, "it calls Git a hundred times");
        store.git(&["update-ref", "refs/register/ledger", &head]);
        let path = killing_git(&sandbox, call, step);
        let run = repo.env.register_with(&repo.dir, &args, &[("PATH", &path)]);
        run.assert_no_panic();
        store.assert_readable();
        // All of it or nothing.
        let links = store.records("links").len();
        assert!([3, 6].contains(&links), "{links} after call {call}");
        was_done |= links == 6 && run.status.is_none();
        repo.register(&args).ok();
        assert_eq!(store.records("links").len(), 6, "killed at call {call}");
        rebased.check();
        if run.status == Some(0) {
            assert!(call > 10, "it calls Git only {} times", call - 1);
            break;
        }
        assert_eq!(run.status, None, "{}", run.describe());
    }
    assert!(was_done || !matches!(step, Step::After));
    // What a killed writer leaves is gone after the next one that has something to write.
    store.git(&["update-ref", "refs/register/ledger", &head]);
    repo.register(&args).ok();
    store.assert_sound();
    picture.assert_same(&repo.picture());
}

// REQ-STORE-007: a writer that dies between two steps would leave work that nobody completes.
#[test]
fn a_run_that_dies_before_each_step_is_continued() {
    killed_at_each_call_of_git(Step::Before);
}

// REQ-STORE-007: a Git that goes on alone would work against the next run.
#[test]
fn a_run_whose_git_goes_on_alone_is_continued() {
    killed_at_each_call_of_git(Step::While);
}

// REQ-STORE-007: a step that was done, and that nobody knows of, would be done twice.
#[test]
fn a_run_that_dies_after_each_step_is_continued() {
    killed_at_each_call_of_git(Step::After);
}

// REQ-STORE-004, REQ-LINEAGE-003, ARCHITECTURE §5.7 and §7.1: a query would start the programs of the user's configuration, or
// its settings would change which commits have an equal patch.
#[test]
fn the_configuration_starts_nothing_and_changes_no_candidate() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let numbers = |first: &str, last: &str| {
            let middle: String = (2..40).map(|number| format!("{number}\n")).collect();
            format!("{first}\n{middle}{last}\n")
        };
        repo.write("a.txt", "a\n\nb\nc\n");
        repo.write("b.txt", &numbers("1", "40"));
        repo.commit("Base");
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("a.txt", "a\n\nb\nC\n");
        repo.write("b.txt", &numbers("1", "forty"));
        let original = repo.commit("Change");
        repo.git(&["checkout", "-q", "main"]);
        repo.write("b.txt", &numbers("one", "40"));
        repo.commit("Elsewhere");
        repo.git(&["cherry-pick", "topic"]);
        record(&repo, &[(&original, RUN_1)]);
        let expected = [format!("{} {RUN_1}", short(&original))];
        assert_eq!(origins(&resolved(&repo, &["main"]), "candidates"), expected);

        let ran = sandbox.path("ran");
        let program = sandbox.path("program");
        let body = format!("echo x >>'{}'\n", text(&ran));
        script(&program, &body);
        for (key, value) in [
            ("diff.suppressBlankEmpty", "true"),
            ("core.fsmonitor", text(&program)),
            ("diff.external", text(&program)),
            ("diff.x.textconv", text(&program)),
            ("diff.x.command", text(&program)),
            ("diff.noprefix", "true"),
            ("diff.renames", "copies"),
            ("diff.context", "0"),
            ("diff.algorithm", "histogram"),
            ("diff.ignoreSubmodules", "all"),
            ("color.ui", "always"),
            ("core.quotePath", "false"),
        ] {
            repo.git(&["config", key, value]);
        }
        let attributes = repo.git_dir().join("info/attributes");
        std::fs::create_dir_all(attributes.parent().unwrap()).unwrap();
        std::fs::write(attributes, "*.txt diff=x\n").unwrap();
        // The commands of the test itself ran it.
        let quiet = |args: &[&str]| {
            let _ = std::fs::remove_file(&ran);
            let run = repo.register(args);
            assert!(!ran.exists(), "a program ran for {args:?}");
            run.ok().json()
        };
        let json = quiet(&["resolve", "main", "--json"]);
        assert_eq!(origins(&json, "candidates"), expected);
        let json = quiet(&[
            "resolve",
            "main",
            "--json",
            "--write",
            "--accept-candidates",
        ]);
        assert_eq!(items(&json, "written").len(), 1);
    });
}

/// Stops the file-system daemon of one repository when a test ends, however it ends.
struct NoDaemon<'r>(&'r Repo);

impl Drop for NoDaemon<'_> {
    fn drop(&mut self) {
        // An old Git does not have it, and mostly there is none.
        self.0.git_run(&["fsmonitor--daemon", "stop"]);
    }
}

// REQ-STORE-004, ARCHITECTURE §7.1: a query would leave a program running that watches the user's files.
#[test]
fn no_daemon_is_started() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let Picked { repo, original, .. } = Picked::new(&sandbox, Format::Sha1, "code");
        record(&repo, &[(&original, RUN_1)]);
        let _daemon = NoDaemon(&repo);
        repo.git(&["config", "core.fsmonitor", "true"]);
        let json = written(&repo, &["main", "--accept-candidates"]);
        assert_eq!(items(&json, "written").len(), 2);
        let left = std::fs::read_dir(repo.git_dir()).unwrap();
        let left = left.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let left: Vec<String> = left.filter(|name| name.contains("fsmonitor")).collect();
        assert!(left.is_empty(), "{left:?}");
        let status = repo.git_run(&["fsmonitor--daemon", "status"]);
        assert_ne!(status.status, Some(0), "{}", status.describe());
    });
}

/// How many objects of its history a clone lacks.
fn missing(repo: &Repo) -> usize {
    repo.git(&["rev-list", "--objects", "--all", "--missing=print"])
        .matches('?')
        .count()
}

const OLD_GIT: &str = "No candidates were looked for: this is a partial clone, and Git 2.34 would fetch what it lacks. Install Git 2.45 or later.\n";
const NO_TREES: &str =
    "No candidates were looked for: this partial clone lacks directories of the history.\n";

// REQ-NFR-009, REQ-PRIV-001, ARCHITECTURE §5.7: a query would make Git contact the remote, or a commit that cannot be compared
// would count as one that makes another change.
#[test]
fn a_partial_clone_is_compared_as_far_as_its_files_are_here() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let source = Picked::new(&sandbox, Format::Sha1, "source");
        // One more change of the same file on the branch, whose content only the source has.
        source
            .repo
            .git(&["checkout", "-q", "-b", "second", "topic~1"]);
        source.repo.write("new.txt", "something else\n");
        let other = source.repo.commit("Another file");
        source.repo.git(&["checkout", "-q", "main"]);
        let links = [(source.original.as_str(), RUN_1), (&other, RUN_2)];
        let from = short(&source.original);
        // The remote is there and would answer.
        let repo = sandbox.clone_of(&source.repo, "blobs", &["--filter=blob:none"]);
        record(&repo, &links);
        let before = missing(&repo);
        assert!(before > 0, "the clone has every object");
        let candidates = format!("{from} {RUN_1}");
        if git.is_some() {
            check_unsearched(&repo, OLD_GIT);
        } else {
            let json = resolved(&repo, &["main"]);
            assert_eq!(origins(&json, "candidates"), [candidates]);
            assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
            assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "true");
            let run = repo.register_watched(&["resolve", "main"]);
            run.ok().says("  1 linked commit could not be compared with it: this partial clone lacks files of the change\n");
            // Its own file is missing, and nothing else changes that one.
            let json = resolved(&repo, &["main~1"]);
            assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "false");
            let json = resolved(&repo, &["origin/second"]);
            assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "true");
            let run = repo.register_watched(&["resolve", "origin/second"]);
            run.ok().says("  it could not be compared with other commits: this partial clone lacks files of the change\n");
            let json = written(&repo, &["main", "--accept-candidates"]);
            let expected = [
                format!("trailer {CODEX}"),
                format!("patch-id {RUN_1} {from}"),
            ];
            assert_eq!(items(&json, "written"), expected);
        }
        assert_eq!(missing(&repo), before, "objects were fetched");

        let bare = ["--filter=tree:0", "--bare"];
        let bare = sandbox.clone_of(&source.repo, "trees", &bare);
        record(&bare, &links);
        let packs = || {
            let packs = std::fs::read_dir(bare.dir.join("objects/pack")).unwrap();
            packs.count()
        };
        let before = packs();
        let why = if git.is_some() { OLD_GIT } else { NO_TREES };
        check_unsearched(&bare, why);
        assert_eq!(packs(), before, "objects were fetched");
    });
}

/// What `resolve main` does in a clone in which no patch can be made: the candidates alone are missing, and it is said.
fn check_unsearched(repo: &Repo, why: &str) {
    // A whole ID is the one name that could make an old Git look for a commit that is not here.
    let id = repo.git(&["rev-parse", "main"]);
    for name in ["main", &id] {
        let json = resolved(repo, &[name]);
        assert_eq!(json.at("candidatesNotSearched").canonical(), "true");
        assert_eq!(items(&json, "written"), [format!("trailer {CODEX}")]);
        assert_eq!(items(&json, "leftOut"), [""; 0]);
    }
    let run = repo.register_watched(&["resolve", "main"]);
    assert!(
        run.ok().out().ends_with(&format!("\n\n{why}")),
        "{}",
        run.out()
    );
    let head = repo.store().ledger_head();
    let run = repo.register_watched(&["resolve", "main", "--write", "--accept-candidates"]);
    run.refused(2)
        .says("No candidates were looked for")
        .says("leave out --accept-candidates");
    assert_eq!(repo.store().ledger_head(), head);
    let json = written(repo, &["main"]);
    assert_eq!(items(&json, "written"), [format!("trailer {CODEX}")]);
    let topic = match repo
        .git_run(&["rev-parse", "--verify", "origin/topic"])
        .status
    {
        Some(0) => "origin/topic",
        _ => "topic",
    };
    let json = written(repo, &["main", "--from", topic]);
    assert_eq!(items(&json, "written").len(), 1);
    assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
}

// REQ-NFR-009, ARCHITECTURE §5.7: at the end of a shallow clone Git shows a commit as if it had added every file. That patch is
// not what the commit changed.
#[test]
fn a_commit_at_the_end_of_a_shallow_clone_is_not_compared() {
    with_each(|sandbox, format| {
        let repo = sandbox.repo_with("source", format);
        repo.write("a.txt", "a\n");
        repo.commit("Third commit");
        repo.write("b.txt", "b\n");
        let last = repo.commit("Fourth commit");
        let clone = sandbox.clone_of(&repo, "shallow", &["--depth=2"]);
        let [end, head] = ["HEAD~1", "HEAD"].map(|name| clone.git(&["rev-parse", name]));
        assert_eq!(head, last);
        // A first commit that adds what the whole tree of the last but one has.
        clone.git(&["checkout", "-q", "--orphan", "alone", "HEAD~1"]);
        let alone = clone.commit("All of it");
        clone.git(&["checkout", "-q", "-b", "next", "main"]);
        clone.write("c.txt", "c\n");
        clone.commit("Fifth commit");
        record(&clone, &[(&end, RUN_1), (&alone, RUN_2), (&head, CODEX)]);
        const WHY: &str = "the history of this shallow clone ends there";
        for name in ["main~1", "alone"] {
            let json = resolved(&clone, &[name]);
            assert_eq!(origins(&json, "candidates"), [""; 0], "{name}");
            assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "true");
            clone.register(&["resolve", name]).ok().says(&format!(
                "  it could not be compared with other commits: {WHY}\n"
            ));
        }
        let json = resolved(&clone, &["next"]);
        assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "true");
        assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
        let run = clone.register(&["resolve", "next"]);
        run.ok().says(&format!(
            "  2 linked commits could not be compared with it: {WHY}\n"
        ));
        // A range can be without its older commits, and so without their sessions.
        let json = resolved(&clone, &["next", "--from", "main"]);
        assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "false");
        let args = ["resolve", "next", "--from", "main~1..main"];
        clone
            .register(&args)
            .ok()
            .says("This clone is shallow: a range has only those of its commits that are here.");
        let json = resolved(&clone, &args[1..]);
        assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "true");
        let whole = ids(&repo, "HEAD")[0].clone();
        let run = clone.register(&["resolve", &whole]);
        run.ok().says(&format!(
            "{}  (not in this clone)\n  neither its message nor its change can be read here\n",
            short(&whole)
        ));
        let json = resolved(&clone, &[&whole]);
        assert_eq!(json.at("commits.0.mayBeIncomplete").canonical(), "true");
        assert_eq!(json.at("commits.0").get("subject"), None);
    });
}

// REQ-STORE-001, REQ-LINEAGE-005, ARCHITECTURE §4.1 and §5.9: `resolve` is none of the commands that make a register, also
// when it has something to write. A person whose register was deleted would have one again without having asked for it.
#[test]
fn no_register_is_made_for_what_is_to_be_recorded() {
    with_each(|sandbox, format| {
        let Picked { repo, .. } = Picked::new(sandbox, format, "code");
        for args in [
            &["resolve", "main"][..],
            &["resolve", "main", "--write"],
            &["resolve", "main", "--write", "--accept-candidates"],
        ] {
            let run = repo.register_watched(args);
            run.refused(2).says("has no register yet").says("init");
            assert!(!repo.register_dir().exists(), "{args:?}");
        }
        repo.register(&["init"]).ok();
        let json = written(&repo, &["main"]);
        assert_eq!(items(&json, "written"), [format!("trailer {CODEX}")]);
    });
}

// REQ-INST-005, REQ-LINEAGE-005: a person would think that candidates were accepted, or that a range counted for every commit.
#[test]
fn arguments_that_do_not_go_together_are_refused() {
    let sandbox = Sandbox::new();
    let Picked { repo, original, .. } = Picked::new(&sandbox, Format::Sha1, "code");
    record(&repo, &[(&original, RUN_1)]);
    let head = repo.store().ledger_head();
    let cases: [(&[&str], &str); 11] = [
        (&[], "commit"),
        (&["main", "--accept-candidates"], "--write"),
        (
            &["main", "--from", "topic", "--write", "--accept-candidates"],
            "--from",
        ),
        (
            &["main", "--from", "topic", "--accept-candidates"],
            "--from",
        ),
        (
            &["main", "topic", "--from", "topic", "--write"],
            "one commit",
        ),
        (
            &["main~2..main", "--from", "topic", "--write"],
            "one commit",
        ),
        (&["main..main", "--from", "topic", "--write"], "one commit"),
        (&["main", "--from", "nope..topic", "--write"], "nope..topic"),
        (&["main", "nope", "--write"], "'nope' names no commit"),
        (&["HEAD:src", "--write"], "names no commit"),
        (&["main", "--from"], "--from"),
    ];
    for (args, says) in cases {
        let run = repo.register_watched(&[&["resolve"], args].concat());
        run.refused(2).says(says);
        assert_eq!(run.out(), "");
        let run = repo.register_watched(&[&["resolve", "--json"], args].concat());
        assert!(run.status(2).json().get("error").is_some());
    }
    assert_eq!(repo.store().ledger_head(), head);
    // The same commit twice is one.
    let json = resolved(&repo, &["main", "HEAD", "--from", "topic"]);
    assert_eq!(items(&json, "written").len(), 1);
}

// REQ-NFR-008: a subject and a name of a branch would steer the terminal of whoever asks, or a command that is shown would do
// something else when it is typed.
#[test]
fn everything_is_safe_to_print_and_to_copy() {
    let sandbox = Sandbox::new();
    let repo = sandbox.repo("code");
    repo.git(&["branch", "a$(touch${IFS}x)"]);
    let subject = "Red \u{1b}[31m \u{202e}";
    repo.write("f", "x\n");
    let id = repo.commit(subject);
    record(&repo, &[(&ids(&repo, "main")[1], RUN_1)]);
    let run = repo.register_watched(&["resolve", "main", "--from", "a$(touch${IFS}x)"]);
    run.ok().is_safe_for_a_terminal();
    run.says(&format!("{}  Red \\u{{1b}}[31m \\u{{202e}}\n", short(&id)))
        .says("    the same command with --write records what is not recorded yet\n")
        .hides("touch");
    let run = repo.register_watched(&["resolve", "main", "--json"]);
    run.ok().is_safe_for_a_terminal();
    assert_eq!(run.json().at("commits.0.subject").text(), subject);
}

// REQ-LINEAGE-005: a server has the repository without a working tree.
#[test]
fn a_bare_repository() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let source = Picked::new(&sandbox, Format::Sha1, "source");
        let bare = sandbox.clone_of(&source.repo, "bare", &["--bare"]);
        record(&bare, &[(&source.original, RUN_1)]);
        let json = written(&bare, &["main", "--accept-candidates"]);
        assert_eq!(items(&json, "written").len(), 2);
        let run = bare.register(&["resolve", "main"]);
        run.ok().says("left out, already recorded");
    });
}

/// The one commit that a document is about, as far as nobody could compare it whole.
fn is_incomplete(json: &Json) -> bool {
    assert_eq!(json.at("commits").items().len(), 1);
    json.at("commits.0.mayBeIncomplete").canonical() == "true"
}

/// A commit with this change on a new branch that starts at `from`.
fn change(repo: &Repo, branch: &str, from: &str, files: &[(&str, &[u8])]) -> String {
    repo.git(&["checkout", "-q", "-f", "-b", branch, from]);
    for (name, content) in files {
        repo.write(name, "");
        std::fs::write(repo.dir.join(name), content).unwrap();
    }
    repo.commit(&format!("On {branch}"))
}

// REQ-LINEAGE-003, REQ-LINK-004, ARCHITECTURE §5.7: at the second run the copies of one commit would become each other's
// origin, and `show` would name a copy as the place that a session came from.
#[test]
fn a_second_run_over_copies_writes_nothing() {
    with_each(|sandbox, format| {
        let repo = sandbox.repo_with("code", format);
        let original = change(&repo, "topic", "main", &[("new.txt", b"new\n")]);
        let [one, two, three, _] = ["one", "two", "three", "later"].map(|name| {
            change(&repo, name, "main", &[(name, name.as_bytes())]);
            repo.git(&["cherry-pick", "topic"]);
            repo.head()
        });
        let copies = [one, two, three];
        record(&repo, &[(&original, RUN_1)]);
        let names = ["one", "two", "three"];
        let all = [&names[..], &["--accept-candidates"]].concat();
        let json = written(&repo, &all);
        for (at, copy) in copies.iter().enumerate() {
            let one = json.at(&format!("commits.{at}"));
            assert_eq!(one.at("id").text(), copy);
            assert_eq!(one.at("written").items().len(), 1);
            let expected = [format!("derived {RUN_1} {} patch-id 1", short(&original))];
            assert_eq!(shown(&repo, copy), expected);
        }
        let head = repo.store().ledger_head();
        for _ in 0..2 {
            let json = written(&repo, &all);
            for one in json.at("commits").items() {
                assert_eq!(one.at("written").items().len(), 0);
                assert_eq!(one.at("candidates").items().len(), 0, "it has it");
            }
        }
        for more in [&[][..], &["--write"]] {
            let run = repo.register_watched(&[&["resolve"], &names[..], more].concat());
            run.ok().hides("--write").hides("--accept-candidates").says(
                "  no session is named in the message, and no new one is found by an equal patch\n",
            );
        }
        assert_eq!(repo.store().ledger_head(), head);
        // One that is asked about later comes from the original and from none of the copies.
        let json = resolved(&repo, &["later"]);
        let expected = [format!("{} {RUN_1}", short(&original))];
        assert_eq!(origins(&json, "candidates"), expected);
        // The original does not come from its copies either.
        let json = resolved(&repo, &["topic"]);
        assert_eq!(origins(&json, "candidates"), [""; 0]);
        // A person who names a copy says something of it.
        let json = written(&repo, &["one", "--from", "two"]);
        let expected = [format!("range {RUN_1} {}", short(&copies[1]))];
        assert_eq!(items(&json, "written"), expected);
    });
}

// REQ-LINEAGE-003, REQ-LINK-004, ARCHITECTURE §5.7: copies whose message kept the line would get 6 links, and then 6 more, that
// say nothing new.
#[test]
fn copies_that_name_their_session_get_no_candidate_for_it() {
    with_each(|sandbox, format| {
        let repo = sandbox.repo_with("code", format);
        repo.git(&["checkout", "-q", "-b", "topic"]);
        repo.write("new.txt", "new\n");
        let original = repo.commit(&format!("Add a file\n\nAgent-Session: {RUN_1}\n"));
        let names = ["one", "two", "three"];
        let copies = names.map(|name| {
            change(&repo, name, "main", &[(name, name.as_bytes())]);
            repo.git(&["cherry-pick", "topic"]);
            repo.head()
        });
        // One whose message lost the line.
        change(&repo, "lost", "main", &[("lost", b"lost")]);
        repo.git(&["cherry-pick", "--no-commit", "topic"]);
        let lost = repo.commit("Add a file");
        record(&repo, &[(&original, RUN_1)]);

        let preview = resolved(&repo, &["one"]);
        assert_eq!(items(&preview, "written"), [format!("trailer {RUN_1}")]);
        assert_eq!(origins(&preview, "candidates"), [""; 0]);
        assert_eq!(items(&preview, "leftOut"), [""; 0]);
        let all = [&names[..], &["--accept-candidates"]].concat();
        for _ in 0..2 {
            written(&repo, &all);
            assert_eq!(repo.store().records("links").len(), 4);
            for copy in &copies {
                let expected = [format!("derived {RUN_1} trailer 1")];
                assert_eq!(shown(&repo, copy), expected);
            }
        }

        // The links of the original are not in this register. A copy that a trailer links can have been the original.
        let clone = sandbox.clone_of(&repo, "clone", &[]);
        clone.register(&["init"]).ok();
        written(&clone, &["origin/one"]);
        let json = written(&clone, &["origin/lost", "--accept-candidates"]);
        let expected = [format!("patch-id {RUN_1} {}", short(&copies[0]))];
        assert_eq!(items(&json, "written"), expected, "{lost}");
    });
}

// REQ-LINEAGE-003, REQ-LINK-004, ARCHITECTURE §5.7: every linked copy would be an origin of every copy that is not: 10 and 10 would
// get 100 links.
#[test]
fn copies_of_many_linked_commits_get_one_link_each() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let copies: Vec<String> = (0..20)
            .map(|number| {
                let line = format!("\n\nAgent-Session: {RUN_1}\n");
                let line = if number < 10 { line.as_str() } else { "" };
                let message = format!("Copy {number}{line}");
                repo.git(&["commit-tree", "-p", "main~1", "-m", &message, "main^{tree}"])
            })
            .collect();
        for (number, copy) in copies.iter().enumerate() {
            repo.git(&["branch", &format!("copy-{number}"), copy]);
        }
        repo.register(&["init"]).ok();
        let names = copies.iter().map(String::as_str);
        let all: Vec<&str> = names.chain(["--accept-candidates"]).collect();
        // First what the messages name, then what these links can give, and then nothing.
        for links in [10, 20, 20] {
            written(&repo, &all);
            assert_eq!(repo.store().records("links").len(), links);
        }
        let first = copies[..10].iter().min().unwrap();
        for copy in &copies[10..] {
            let expected = [format!("derived {RUN_1} {} patch-id 1", short(first))];
            assert_eq!(shown(&repo, copy), expected);
        }
    });
}

// REQ-LINEAGE-003: thirty commits with one patch would get 29 links, and then 812 more.
#[test]
fn thirty_commits_with_one_patch_have_one_origin() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let copies: Vec<String> = (0..30)
            .map(|number| {
                let message = format!("Copy {number}");
                repo.git(&["commit-tree", "-p", "main~1", "-m", &message, "main^{tree}"])
            })
            .collect();
        for (number, copy) in copies.iter().enumerate() {
            repo.git(&["branch", &format!("copy-{number}"), copy]);
        }
        record(&repo, &[(&copies[0], RUN_1)]);
        let names = copies.iter().map(String::as_str);
        let all: Vec<&str> = names.chain(["--accept-candidates"]).collect();
        for _ in 0..3 {
            written(&repo, &all);
            assert_eq!(repo.store().records("links").len(), 30);
        }
    });
}

const NO_TEXT: &str = "a part of the change is not text to Git";

// REQ-LINEAGE-003, ARCHITECTURE §5.7: an old Git gives every change of a file that is no text one patch ID, so an update of
// another package would be a candidate. A new one tells a copy on another base from its original, and would say that nothing is
// equal.
#[test]
fn a_change_that_is_not_text_is_not_compared() {
    with_each(|sandbox, format| {
        let lock = |package: usize, other: usize| -> Vec<u8> {
            let lines = (0..50).map(|at| match at {
                _ if at == package => format!("package {at} 2.0\n"),
                _ if at == other => format!("package {at} 3.0\n"),
                _ => format!("package {at} 1.0\n"),
            });
            lines.collect::<String>().into_bytes()
        };
        let none = 50;
        type Files = Vec<(&'static str, Vec<u8>)>;
        let binary = |byte: u8| vec![0, byte, b'\n'];
        // What the base has, what the linked commit makes of it, and what the one that is asked about makes of it.
        let cases: [(&str, Files, Files, Files); 5] = [
            (
                "another update",
                vec![("a.lock", lock(none, none))],
                vec![("a.lock", lock(2, none))],
                vec![("a.lock", lock(30, none))],
            ),
            (
                "the same update",
                vec![("a.lock", lock(none, none))],
                vec![("a.lock", lock(2, none))],
                vec![("a.lock", lock(2, none))],
            ),
            (
                "a picture",
                vec![("a.png", binary(1))],
                vec![("a.png", binary(2))],
                vec![("a.png", binary(3))],
            ),
            (
                "text and an update",
                vec![("a.lock", lock(none, none)), ("a.txt", b"1\n".to_vec())],
                vec![("a.lock", lock(2, none)), ("a.txt", b"2\n".to_vec())],
                vec![("a.lock", lock(30, none)), ("a.txt", b"2\n".to_vec())],
            ),
            (
                "text and a new picture",
                vec![("a.txt", b"1\n".to_vec())],
                vec![("a.txt", b"2\n".to_vec()), ("a.png", binary(1))],
                vec![("a.txt", b"2\n".to_vec()), ("a.png", binary(1))],
            ),
        ];
        for (at, (name, base, linked, asked)) in cases.into_iter().enumerate() {
            let repo = sandbox.repo_with(&format!("code-{at}"), format);
            repo.write(".gitattributes", "*.lock -diff\n");
            let borrowed = |files: &Files| -> Vec<(&'static str, Vec<u8>)> { files.clone() };
            let commit = |branch: &str, from: &str, files: &Files| {
                let files = borrowed(files);
                let files = files.iter().map(|(name, bytes)| (*name, &bytes[..]));
                change(&repo, branch, from, &Vec::from_iter(files))
            };
            commit("base", "main", &base);
            let original = commit("topic", "base", &linked);
            let copy = commit("asked", "base", &asked);
            // Only text, of a file with another name.
            change(&repo, "text", "base", &[("b.txt", b"b\n")]);
            record(&repo, &[(&original, RUN_1)]);
            let json = resolved(&repo, &["asked"]);
            assert_eq!(origins(&json, "candidates"), [""; 0], "{name}");
            assert!(is_incomplete(&json), "{name}");
            assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
            let run = repo.register_watched(&["resolve", "asked"]);
            run.ok()
                .says(&format!(
                    "  it could not be compared with other commits: {NO_TEXT}\n"
                ))
                .says(&format!(
                    "  1 linked commit could not be compared with it: {NO_TEXT}\n"
                ))
                .hides("equal patch");
            assert!(!is_incomplete(&resolved(&repo, &["text"])), "{name}");
            let json = written(&repo, &["asked", "--accept-candidates"]);
            assert_eq!(items(&json, "written"), [""; 0], "{name}");
            let json = written(&repo, &["asked", "--from", "topic"]);
            let expected = [format!("range {RUN_1} {}", short(&original))];
            assert_eq!(items(&json, "written"), expected, "{name}: {copy}");
        }
    });
}

// REQ-LINEAGE-003: what looks like the words of Git for a file that is no text can stand in a file, or be its name.
#[test]
fn text_that_looks_like_the_words_of_git_is_text() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        const WORDS: &[u8] = b"Binary files a/x and b/x differ\n";
        let own = format!("{}\nBinary files a/x and b/x differ\n", repo.head());
        let files = [
            ("f", WORDS),
            ("Binary files a and b differ", WORDS),
            ("g", own.as_bytes()),
        ];
        let original = change(&repo, "topic", "main", &files);
        change(&repo, "other", "main", &[("h", b"h\n")]);
        repo.git(&["cherry-pick", "topic"]);
        record(&repo, &[(&original, RUN_1)]);
        let json = resolved(&repo, &["other"]);
        let expected = [format!("{} {RUN_1}", short(&original))];
        assert_eq!(origins(&json, "candidates"), expected);
        assert!(!is_incomplete(&json));
    });
}

// REQ-QUERY-006, REQ-NFR-009, FORMATS §8: a pipeline that resolves a range in a shallow clone would take a part of it for the
// whole.
#[test]
fn a_range_that_a_shallow_clone_cuts() {
    with_each(|sandbox, format| {
        let source = sandbox.repo_with("source", format);
        source.git(&["branch", "old"]);
        for name in ["a", "b", "c"] {
            source.write(name, name);
            source.commit(&format!("Add {name}\n\nAgent-Session: {CODEX}\n"));
        }
        source.register(&["init"]).ok();
        let of = |json: &Json| json.at("rangeIsCut").canonical();
        for name in ["old..main", "main"] {
            let json = written(&source, &[name]);
            assert_eq!(of(&json), "false", "{name}");
        }
        let clone = sandbox.clone_of(&source, "shallow", &["--depth=2"]);
        clone.git(&["fetch", "-q", "--depth=1", "origin", "old:old"]);
        clone.register(&["init"]).ok();
        let json = written(&clone, &["old..main"]);
        assert_eq!(json.at("commits").items().len(), 2, "of three");
        assert_eq!(of(&json), "true");
        let of_show = clone.register(&["show", "old..main", "--json"]);
        assert_eq!(of(&of_show.ok().json()), "true");
        // No range is asked for, and the one of `--from` says it of the commit.
        let json = resolved(&clone, &["main"]);
        assert_eq!((of(&json).as_str(), is_incomplete(&json)), ("false", true));
        clone.write("d", "d");
        clone.commit("Add d");
        let json = resolved(&clone, &["main", "--from", "old..main~1"]);
        assert_eq!((of(&json).as_str(), is_incomplete(&json)), ("false", true));
        let json = resolved(&clone, &["main~1..main", "--from", "main~1"]);
        assert_eq!((of(&json).as_str(), is_incomplete(&json)), ("true", false));
    });
}

// REQ-QUERY-006, REQ-NFR-009, FORMATS §8: a clone that has not fetched a commit would give a part of a range for the whole,
// or fetch it.
#[test]
fn a_range_that_lacks_a_commit_in_a_partial_clone() {
    const LACKS: &str = "This clone lacks a commit of the range: a missing commit and those behind it are not shown.\n";
    with_each_git(|git| {
        for has_graph in [false, true] {
            let sandbox = Sandbox::plain(git);
            let source = sandbox.repo("source");
            source.git(&["branch", "old"]);
            for name in ["a", "b", "c", "d"] {
                source.write(name, name);
                source.commit(&format!("Add {name}\n\nAgent-Session: {CODEX}\n"));
            }
            let repo = sandbox.clone_of(&source, "clone", &["--filter=blob:none"]);
            repo.git(&["branch", "old", "origin/old"]);
            // An object of its own can be lost, one in a pack cannot.
            let packs = repo.git_dir().join("objects/pack");
            let away = sandbox.path("packs");
            std::fs::rename(&packs, &away).unwrap();
            std::fs::create_dir(&packs).unwrap();
            for entry in std::fs::read_dir(&away).unwrap() {
                let path = entry.unwrap().path();
                if path.extension().is_some_and(|end| end == "pack") {
                    let pack = std::fs::read(&path).unwrap();
                    let args = ["unpack-objects", "-q"];
                    repo.env.git_at(&repo.dir, AT, &args, &pack).ok();
                }
            }
            if has_graph {
                repo.git(&["commit-graph", "write", "--reachable"]);
            }
            repo.register(&["init"]).ok();
            let ids = ids(&repo, "old..main");
            lose(&repo, &ids[1]);
            let of = |json: &Json| json.at("rangeIsCut").canonical();
            // An old Git that finds the way in the objects cannot go on past one that is not there.
            if git.is_some() && !has_graph {
                let run = repo.register_watched(&["resolve", "old..main"]);
                run.refused(2)
                    .says("Git cannot list the commits of 'old..main'");
                continue;
            }
            let json = resolved(&repo, &["old..main"]);
            let found = json.at("commits").items().iter();
            let found: Vec<&str> = found.map(|one| one.at("id").text()).collect();
            assert_eq!(found, [&ids[3], &ids[2]]);
            assert_eq!(of(&json), "true");
            let run = repo.register_watched(&["resolve", "old..main"]);
            assert!(run.ok().out().contains(LACKS), "{}", run.describe());
            // The part of it that is here is whole, and so is one commit.
            for name in ["main~1..main", "main"] {
                let json = resolved(&repo, &[name]);
                assert_eq!(of(&json), "false", "{name}");
                let run = repo.register_watched(&["resolve", name]);
                run.ok().hides(LACKS);
            }
            // The range of `--from` says it of the commit.
            let json = resolved(&repo, &["main", "--from", "old..main~1"]);
            assert_eq!((of(&json).as_str(), is_incomplete(&json)), ("false", true));
            let run = repo.register_watched(&["resolve", "main", "--from", "old..main~1"]);
            run.ok().says(LACKS);
            // What is here is recorded, and nothing was fetched.
            written(&repo, &["old..main"]);
            assert_eq!(repo.store().records("links").len(), 2);
            let object = repo.git_dir().join("objects").join(&ids[1][..2]);
            assert!(!object.join(&ids[1][2..]).exists(), "it was fetched");
            assert_eq!(std::fs::read_dir(&packs).unwrap().count(), 0, "a fetch");
        }
    });
}

/// The commands that an answer shows, whole: what stands between two quotes.
fn commands(run: &Run) -> Vec<String> {
    let out = run.ok().out();
    let quoted = out.split('\'').skip(1).step_by(2);
    let commands = quoted.filter(|words| words.starts_with("gitregister resolve "));
    commands.map(str::to_string).collect()
}

/// The links of a ledger, each as `<commit> <session> <evidence> <origin>`.
fn links(repo: &Repo) -> Vec<String> {
    let records = repo.store().records("links");
    let links = records.iter().map(|(_, link)| {
        format!(
            "{} {} {} {}",
            link.at("commit").text(),
            link.at("session").text(),
            link.at("evidence").strings().join("+"),
            link.get("origin").map_or("-", Json::text)
        )
    });
    let mut links = Vec::from_iter(links);
    links.sort();
    links
}

/// Runs a printed command as somebody who copies it, and checks that it records what the preview says.
#[track_caller]
fn copied(sandbox: &Sandbox, repo: &Repo, command: &str, preview: &Json) {
    let program = sandbox.env.bin().join("gitregister");
    if !program.exists() {
        std::os::unix::fs::symlink(e2e::binary(), program).unwrap();
    }
    let mut expected = links(repo);
    for one in preview.at("commits").items() {
        let id = one.at("id").text();
        expected.extend(one.at("written").items().iter().map(|item| {
            format!(
                "{id} {} {} {}",
                item.at("session.key").text(),
                item.at("evidence").text(),
                item.get("origin").map_or("-", Json::text)
            )
        }));
    }
    expected.sort();
    let mut shell = repo.env.command("sh", &repo.dir);
    shell.args(["-c", command]);
    Started::new(shell, b"").wait().ok();
    assert_eq!(links(repo), expected, "{command}");
}

// REQ-LINEAGE-005, ARCHITECTURE §5.7: a person who copies the command would link another commit than the one that is shown, or
// be told that there is none.
#[test]
fn a_command_that_is_copied_does_what_was_shown() {
    with_each(|sandbox, format| {
        // Twelve digits name no commit that is not here.
        let source = sandbox.repo_with("source", format);
        source.write("a", "a");
        source.commit("Third commit");
        let clone = sandbox.clone_of(&source, "shallow", &["--depth=1"]);
        let old = ids(&source, "main")[0].clone();
        record(&clone, &[(&clone.head(), RUN_1)]);
        let args = ["resolve", old.as_str(), "--from", "main"];
        let shown = commands(&clone.register_watched(&args));
        assert_eq!(
            shown,
            [format!("gitregister resolve {old} --from main --write")]
        );
        let preview = resolved(&clone, &args[1..]);
        assert_eq!(items(&preview, "written").len(), 1);
        copied(sandbox, &clone, &shown[0], &preview);

        // A branch can have the first twelve digits of a commit for its name, and wins.
        let Picked {
            repo,
            original,
            copy,
        } = Picked::new(sandbox, format, "code");
        repo.git(&["branch", short(&copy), "main~1"]);
        repo.git(&["branch", short(&original), "main~1"]);
        record(&repo, &[(&original, RUN_1)]);
        let shown = commands(&repo.register_watched(&["resolve", "main"]));
        let command = format!("gitregister resolve {copy} --write");
        assert_eq!(
            shown,
            [command.clone(), format!("{command} --accept-candidates")]
        );
        copied(sandbox, &repo, &shown[0], &resolved(&repo, &["main"]));
        // What the first one recorded is no longer in the way of the second.
        let candidate = format!("{copy} {RUN_1} patch-id {original}");
        assert!(!links(&repo).contains(&candidate));
        let nothing = resolved(&repo, &["main"]);
        assert_eq!(items(&nothing, "written"), [""; 0]);
        let mut shell = repo.env.command("sh", &repo.dir);
        shell.args(["-c", &shown[1]]);
        Started::new(shell, b"").wait().ok();
        assert!(links(&repo).contains(&candidate));
    });
}

// REQ-LINEAGE-005, REQ-LINEAGE-002, ARCHITECTURE §5.7: the commands that `show` offers would look at the commit of a branch
// that has twelve digits for its name.
#[test]
fn a_command_of_show_that_is_copied_is_about_the_commit_that_was_shown() {
    with_each(|sandbox, format| {
        let Picked {
            repo,
            original,
            copy,
        } = Picked::new(sandbox, format, "code");
        record(&repo, &[(&original, RUN_1)]);
        let before = repo.git(&["rev-parse", "main~1"]);
        for id in [&copy, &before] {
            repo.git(&["branch", short(id), "main~2"]);
        }
        // One that names a session, and one of which nothing is known.
        let run = repo.register_watched(&["show", "main", "main~1"]);
        let expected = [
            format!("gitregister resolve {copy} --write"),
            format!("gitregister resolve {before}"),
        ];
        assert_eq!(commands(&run), expected);
        copied(sandbox, &repo, &expected[0], &resolved(&repo, &["main"]));
        let expected = format!("{copy} {CODEX} trailer -");
        assert!(links(&repo).contains(&expected));
    });
}

// REQ-LINEAGE-005, ARCHITECTURE §5.7: a person who types the candidate that is shown would record the session of a commit that a
// branch with its first twelve digits for a name leads to.
#[test]
fn a_candidate_that_is_typed_is_the_one_that_was_shown() {
    with_each(|sandbox, format| {
        let Picked { repo, original, .. } = Picked::new(sandbox, format, "code");
        let twin = change(&repo, "twin", "main~1", &[("new.txt", b"new\n")]);
        let wrong = change(&repo, "wrong", "main~1", &[("other.txt", b"other\n")]);
        repo.git(&["checkout", "-q", "main"]);
        const WRONG: &str = "codex:wrong";
        record(
            &repo,
            &[(&original, RUN_1), (&twin, RUN_2), (&wrong, WRONG)],
        );
        for id in [&original, &twin] {
            repo.git(&["branch", short(id), &wrong]);
        }
        let out = repo.register_watched(&["resolve", "main"]).ok().out();
        for (id, session) in [(&original, RUN_1), (&twin, RUN_2)] {
            let mut lines = out.lines().filter(|line| line.contains(session));
            let line = lines.next().unwrap();
            let shown = line.split("candidate ").nth(1).unwrap();
            let shown = shown.split(',').next().unwrap();
            let json = resolved(&repo, &["main", "--from", shown]);
            let expected = [format!("range {session} {}", short(id))];
            assert_eq!(items(&json, "written"), expected, "{out}");
        }
    });
}

// REQ-NFR-008, ARCHITECTURE §5.7: `m{1..1}` is the range from `m{1` to `1}` for Git, and the branch `m1` for a shell.
#[test]
fn a_range_that_a_shell_reads_otherwise_is_not_shown() {
    let sandbox = Sandbox::new();
    let Picked { repo, original, .. } = Picked::new(&sandbox, Format::Sha1, "code");
    for (name, at) in [("m{1", "main~1"), ("1}", "topic"), ("m1", "main~1")] {
        repo.git(&["branch", name, at]);
    }
    record(&repo, &[(&original, RUN_1)]);
    const SAME: &str = "    the same command with --write records what is not recorded yet\n";
    for (range, is_shown) in [
        ("m{1..1}", false),
        ("m{1...1}", false),
        ("1}", false),
        ("topic@{0}", false),
        ("main~1..topic", true),
        ("topic^..topic", true),
        ("topic^0", true),
    ] {
        let run = repo.register_watched(&["resolve", "main", "--from", range]);
        let shown = commands(&run);
        if is_shown {
            let copy = repo.head();
            let expected = format!("gitregister resolve {copy} --from {range} --write");
            assert_eq!(shown, [expected]);
        } else {
            assert_eq!(shown, [""; 0]);
            run.says(SAME).hides(range);
        }
    }
    let preview = resolved(&repo, &["main", "--from", "topic^..topic"]);
    let run = repo.register(&["resolve", "main", "--from", "topic^..topic"]);
    copied(&sandbox, &repo, &commands(&run)[0], &preview);
}

// REQ-LINEAGE-005: whoever names a branch for a squash would think that all of its commits were taken.
#[test]
fn a_branch_is_one_commit() {
    let sandbox = Sandbox::new();
    let squashed = Squashed::new(&sandbox, Format::Sha1);
    let repo = &squashed.repo;
    let last = short(&squashed.branch[1]);
    let says = format!(
        "  --from took one commit, {last}. A range such as main..topic takes the commits of a branch.\n"
    );
    for more in [&[][..], &["--write"]] {
        let args = [&["resolve", "main", "--from", "topic"], more].concat();
        repo.register_watched(&args).ok().says(&says);
    }
    let run = repo.register(&["resolve", "main", "--from", "topic~2..topic"]);
    run.ok().hides("took one commit");
}

// REQ-LINEAGE-003, ARCHITECTURE §7.1: a setting that hides the changes of a submodule would make two changes out of one, and the
// commit that moves it a candidate for one that does not.
#[test]
fn a_change_of_a_submodule_is_seen() {
    with_each(|sandbox, format| {
        let repo = sandbox.repo_with("code", format);
        let settings = "[submodule \"sub\"]\n\tpath = sub\n\turl = ./sub\n\tignore = all\n";
        repo.write(".gitmodules", settings);
        std::fs::create_dir(repo.dir.join("sub")).unwrap();
        repo.git(&["add", ".gitmodules"]);
        let digits = repo.head().len();
        let commit = |digit: Option<&str>, message: &str| {
            if let Some(digit) = digit {
                let entry = format!("160000,{},sub", digit.repeat(digits));
                repo.git(&["update-index", "--add", "--cacheinfo", &entry]);
            }
            repo.git(&["commit", "-q", "-m", message]);
            repo.head()
        };
        commit(Some("a"), "With a submodule");
        let mut made = Vec::new();
        for (branch, digit) in [("moves", Some("b")), ("only", None), ("again", Some("b"))] {
            repo.git(&["checkout", "-q", "-b", branch, "main"]);
            repo.write("f", "f\n");
            repo.git(&["add", "f"]);
            made.push(commit(digit, branch));
        }
        // One that moves it elsewhere, and two that do nothing else.
        repo.git(&["checkout", "-q", "-b", "elsewhere", "main"]);
        repo.write("f", "f\n");
        repo.git(&["add", "f"]);
        commit(Some("c"), "elsewhere");
        for branch in ["alone", "alone-again"] {
            repo.git(&["checkout", "-q", "-b", branch, "main"]);
            made.push(commit(Some("d"), branch));
        }
        record(&repo, &[(&made[0], RUN_1), (&made[3], RUN_2)]);
        for setting in [None, Some("dirty"), Some("all")] {
            if let Some(value) = setting {
                repo.git(&["config", "diff.ignoreSubmodules", value]);
                repo.git(&["config", "submodule.sub.ignore", value]);
            }
            for name in ["only", "elsewhere"] {
                let json = resolved(&repo, &[name]);
                assert_eq!(origins(&json, "candidates"), [""; 0], "{setting:?}");
                assert!(!is_incomplete(&json));
            }
            for (name, at, session) in [("again", 0, RUN_1), ("alone-again", 3, RUN_2)] {
                let json = resolved(&repo, &[name]);
                let expected = [format!("{} {session}", short(&made[at]))];
                assert_eq!(origins(&json, "candidates"), expected, "{setting:?}");
            }
        }
    });
}

/// Loses an object that no pack has.
fn lose(repo: &Repo, name: &str) {
    let id = repo.git(&["rev-parse", name]);
    let path = format!("objects/{}/{}", &id[..2], &id[2..]);
    std::fs::remove_file(repo.git_dir().join(path)).unwrap();
}

const NO_PATCH: &str = "Git makes no patch of the change";

// REQ-NFR-009, REQ-LINEAGE-005, ARCHITECTURE §5.7: one damaged commit would end the command for every other, and what a message
// names could not be recorded.
#[test]
fn a_linked_commit_that_git_cannot_compare_is_left_out() {
    with_each(|sandbox, format| {
        // Of one the content, of one a directory, and of one both.
        for (name, lost) in [
            ("content", &["bad:new.txt"][..]),
            ("directory", &["dir:sub"]),
            ("both", &["bad:new.txt", "dir:sub"]),
        ] {
            let Picked {
                repo,
                original,
                copy,
            } = Picked::new(sandbox, format, name);
            let bad = change(&repo, "bad", "main~1", &[("new.txt", b"lost\n")]);
            let dir = change(&repo, "dir", "main~1", &[("sub/f", b"lost too\n")]);
            repo.git(&["checkout", "-q", "main"]);
            record(&repo, &[(&original, RUN_1), (&bad, RUN_2), (&dir, RUN_2)]);
            for object in lost {
                lose(&repo, object);
            }
            let json = resolved(&repo, &["main"]);
            let expected = [format!("{} {RUN_1}", short(&original))];
            assert_eq!(origins(&json, "candidates"), expected, "{name}");
            assert!(is_incomplete(&json), "{name}");
            assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
            let count = match lost.len() {
                1 => "1 linked commit",
                _ => "2 linked commits",
            };
            let run = repo.register_watched(&["resolve", "main"]);
            run.ok().says(&format!(
                "  {count} could not be compared with it: {NO_PATCH}\n"
            ));
            let run = repo.register(&["resolve", "main", "--write", "--accept-candidates"]);
            run.ok();
            let from = short(&original);
            let mut links = shown(&repo, &copy);
            links.sort();
            let expected = [
                format!("derived {CODEX} trailer 1"),
                format!("derived {RUN_1} {from} patch-id 1"),
            ];
            assert_eq!(links, expected, "{name}");
            // Git still lists the files of the one that lost its content, and these are others.
            let json = resolved(&repo, &["dir"]);
            assert_eq!(is_incomplete(&json), lost.contains(&"dir:sub"));
        }
    });
}

/// Makes commits that Git cannot compare, because their content was lost. Each changes `f`, the one file of `originals`.
fn add_damaged(repo: &Repo, count: usize) -> Vec<String> {
    let base = repo.git(&["rev-parse", "originals"]);
    let zeros = base.len() - 8;
    let lost = (0..count).map(|number| format!("{:0>zeros$}{number:08x}", "abc"));
    let trees: String = lost.map(|id| format!("100644 blob {id}\tf\n\n")).collect();
    let args = ["mktree", "--missing", "--batch"];
    let made = repo.env.git_at(&repo.dir, AT, &args, trees.as_bytes());
    let made = made.ok().out();
    let trees = made.lines().filter(|tree| !tree.is_empty());
    let ids = trees.map(|tree| repo.git(&["commit-tree", "-p", &base, "-m", "Damaged", tree]));
    let ids = Vec::from_iter(ids);
    assert_eq!(ids.len(), count);
    ids
}

/// How often a run started `diff-tree` on many commits.
fn comparisons(repo: &Repo, args: &[&str]) -> usize {
    let trace = repo.dir.join("../trace");
    let _ = std::fs::remove_file(&trace);
    let mut command = repo.env.command(e2e::binary(), &repo.dir);
    command.args(args).env("GIT_TRACE2_EVENT", &trace);
    Started::new(command, b"").wait().ok();
    let events = std::fs::read_to_string(&trace).unwrap();
    let starts = events
        .lines()
        .filter(|line| line.contains("\"event\":\"start\""));
    starts
        .filter(|line| line.contains("\"diff-tree\",\"--stdin\""))
        .count()
}

// REQ-NFR-005, REQ-NFR-009, ARCHITECTURE §5.7: with twenty damaged commits in a large register half of the originals were not
// found, and those that Git can compare were said to have no patch.
#[test]
fn every_original_is_found_among_damaged_commits() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        for damaged in [20, 150] {
            let repo = sandbox.repo(&format!("code-{damaged}"));
            // Each of these has a copy on another branch.
            let mut stream = String::new();
            for branch in ["originals", "copies"] {
                stream += &format!("reset refs/heads/{branch}\n");
                for number in 0..400 {
                    let content = format!("{number}\n");
                    stream += &format!(
                        "commit refs/heads/{branch}\ncommitter A <a@example.com> {} +0000\ndata {}\n{branch}\nM 644 inline f\ndata {}\n{content}\n",
                        AT + number,
                        branch.len(),
                        content.len()
                    );
                }
            }
            let args = ["fast-import", "--quiet"];
            repo.env
                .git_at(&repo.dir, AT, &args, stream.as_bytes())
                .ok();
            let originals = ids(&repo, "originals");
            let bad = add_damaged(&repo, damaged);
            let sessions = (0..400).map(|number| format!("my-agent:{number}"));
            let sessions = Vec::from_iter(sessions);
            let good = originals.iter().map(String::as_str);
            let mut links = Vec::from_iter(good.zip(sessions.iter().map(String::as_str)));
            links.extend(bad.iter().map(|id| (id.as_str(), CODEX)));
            record(&repo, &links);
            let json = resolved(&repo, &["copies~50..copies"]);
            assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
            // The first commit after the start is the one with the number 350, and the last one comes first.
            let commits = json.at("commits").items();
            assert_eq!(commits.len(), 50);
            for (at, one) in commits.iter().enumerate() {
                assert_eq!(one.at("candidates").items().len(), 1);
                assert_eq!(one.at("candidates.0.origin").text(), originals[399 - at]);
                assert_eq!(one.at("mayBeIncomplete").canonical(), "true");
            }
            let args = ["resolve", "copies"];
            let run = repo.register_watched(&args);
            run.ok().says(&format!(
                "  {damaged} linked commits could not be compared with it: {NO_PATCH}\n"
            ));
            // One for the files, and one more for the patches than there are damaged commits.
            assert_eq!(comparisons(&repo, &args), 1 + damaged + 1);
        }
    });
}

// REQ-NFR-009, ARCHITECTURE §5.7: a rebase of which half of the commits have files with a setting that Git refuses. The others
// would be said to have no patch too.
#[test]
fn a_setting_that_git_refuses_for_some_files_hides_no_other_commit() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = sandbox.repo("code");
        let mut stream = String::new();
        for (branch, from) in [("old", "main~1"), ("new", "main")] {
            let from = repo.git(&["rev-parse", from]);
            stream += &format!("reset refs/heads/{branch}\nfrom {from}\n\n");
            for number in 0..120 {
                let end = if number % 2 == 0 { "txt" } else { "py" };
                stream += &format!(
                    "commit refs/heads/{branch}\ncommitter A <a@example.com> {} +0000\ndata 1\nc\nM 644 inline f{number}.{end}\ndata 2\nx\n\n",
                    AT + number
                );
            }
        }
        let args = ["fast-import", "--quiet"];
        repo.env
            .git_at(&repo.dir, AT, &args, stream.as_bytes())
            .ok();
        let originals = ids(&repo, "main~1..old");
        assert_eq!(originals.len(), 120);
        record(
            &repo,
            &Vec::from_iter(originals.iter().map(|id| (id.as_str(), RUN_1))),
        );
        std::fs::create_dir_all(repo.git_dir().join("info")).unwrap();
        std::fs::write(repo.git_dir().join("info/attributes"), "*.py diff=d\n").unwrap();
        repo.git(&["config", "diff.d.xfuncname", "("]);
        let json = resolved(&repo, &["main..new"]);
        assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
        let commits = json.at("commits").items();
        assert_eq!(commits.len(), 120);
        for (at, one) in commits.iter().enumerate() {
            let number = 119 - at;
            let is_good = number % 2 == 0;
            let found = one.at("candidates").items().iter();
            let found: Vec<&str> = found.map(|one| one.at("origin").text()).collect();
            let expected = is_good.then_some(originals[number].as_str());
            assert_eq!(found, Vec::from_iter(expected), "{number}");
            let is_unsure = one.at("mayBeIncomplete").canonical() == "true";
            assert_eq!(is_unsure, !is_good, "{number}");
        }
    });
}

const NO_PATCHES: &str = "No candidates were looked for: Git makes no patch of the commits that would be compared. 'git show' of one of them says why.";

// REQ-LINEAGE-005, REQ-INST-005, ARCHITECTURE §5.7: a setting that Git refuses would keep what a message names from being
// recorded, or the answer would say that no commit has an equal patch.
#[test]
fn a_setting_that_git_refuses_ends_the_search_and_nothing_else() {
    with_each(|sandbox, format| {
        // The second is refused before any commit is looked at, and by `cat-file` too.
        let settings = [
            "[diff \"d\"]\n\txfuncname = (\n",
            "[diff \"d\"]\n\txfuncname\n",
        ];
        for (at, setting) in settings.iter().enumerate() {
            let Picked { repo, original, .. } = Picked::new(sandbox, format, &format!("code-{at}"));
            // One that has another file changes no file of that driver.
            let other = change(&repo, "other", "main", &[("a.md", b"a\n")]);
            let twin = change(&repo, "twin", "main~1", &[("a.md", b"a\n")]);
            repo.git(&["checkout", "-q", "main"]);
            record(&repo, &[(&original, RUN_1), (&other, RUN_2)]);
            std::fs::create_dir_all(repo.git_dir().join("info")).unwrap();
            std::fs::write(repo.git_dir().join("info/attributes"), "*.txt diff=d\n").unwrap();
            let config = repo.git_dir().join("config");
            let before = std::fs::read_to_string(&config).unwrap();
            std::fs::write(&config, format!("{before}{setting}")).unwrap();
            let json = resolved(&repo, &["main"]);
            assert_eq!(json.at("candidatesNotSearched").canonical(), "true");
            assert_eq!(origins(&json, "candidates"), [""; 0]);
            assert_eq!(items(&json, "written"), [format!("trailer {CODEX}")]);
            let run = repo.register_watched(&["resolve", "main"]);
            run.ok().says(&format!("\n\n{NO_PATCHES}\n"));
            run.hides("equal patch");
            let head = repo.store().ledger_head();
            let run = repo.register(&["resolve", "main", "--write", "--accept-candidates"]);
            run.refused(2)
                .says(NO_PATCHES)
                .says("leave out --accept-candidates");
            assert_eq!(repo.store().ledger_head(), head);
            // Git makes the patches of the others, unless it refuses to start.
            let json = resolved(&repo, &["twin"]);
            let expected = match at {
                0 => vec![format!("{} {RUN_2}", short(&other))],
                _ => Vec::new(),
            };
            assert_eq!(origins(&json, "candidates"), expected, "{twin}");
            let json = resolved(&repo, &["main", "twin"]);
            assert_eq!(
                json.at("candidatesNotSearched").canonical(),
                (at == 1).to_string()
            );
            let run = repo.register(&["resolve", "main", "--write", "--json"]);
            let json = run.ok().json();
            assert_eq!(items(&json, "written"), [format!("trailer {CODEX}")]);
            let run = repo.register(&["resolve", "main", "--from", "topic", "--write", "--json"]);
            assert_eq!(items(&run.ok().json(), "written").len(), 1);
        }
    });
}

// REQ-NFR-009: a shallow clone has links to commits that it does not have. Git would fail on the first of them.
#[test]
fn linked_commits_that_a_shallow_clone_lacks_are_no_candidates() {
    with_each(|sandbox, format| {
        let source = sandbox.repo_with("source", format);
        for name in ["a", "b", "c"] {
            source.write(name, name);
            source.commit(&format!("Add {name}"));
        }
        let clone = sandbox.clone_of(&source, "shallow", &["--depth=2"]);
        let copy = change(&clone, "copy", "main", &[("d", b"d\n")]);
        let twin = change(&clone, "twin", "main~1", &[("d", b"d\n")]);
        let older = ids(&source, "main~2");
        assert!(older.len() == 3 && ids(&clone, "main").len() == 2);
        let mut links = Vec::from_iter(older.iter().map(|id| (id.as_str(), RUN_2)));
        links.push((&twin, RUN_1));
        record(&clone, &links);
        let json = written(&clone, &["copy", "--accept-candidates"]);
        let expected = [format!("patch-id {RUN_1} {}", short(&twin))];
        assert_eq!(items(&json, "written"), expected, "{copy}");
        assert_eq!(json.at("candidatesNotSearched").canonical(), "false");
        assert!(!is_incomplete(&json));
    });
}
