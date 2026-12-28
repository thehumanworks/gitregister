//! `stats`: REQ-QUERY-008 (ARCHITECTURE §5.7, FORMATS §8).

use e2e::reading::{AGENT, AT, newer, quiet_with};
use e2e::transport::with_each_git;
use e2e::{Format, Repo, Sandbox, link_record};

const NOTE: &str =
    "A link says that a session was recorded with a commit, not who wrote its changes.";

fn link(repo: &Repo, commit: &str, session: &str) {
    let evidence = match session.starts_with("my-agent:") {
        true => AGENT,
        false => r#""kind":"assisted","evidence":["files:1"]"#,
    };
    repo.store()
        .add_records(&[link_record(commit, session, AT, evidence)]);
}

/// Two commits of the harness; one of somebody else with 25 new directories; a branch with a commit of its own beside one whose
/// message names a session; and their merge. The third, the one of the branch and the merge are linked.
fn history(sandbox: &Sandbox, format: Format) -> Repo {
    let repo = quiet_with(sandbox, format.name(), format);
    for number in 1..=25 {
        repo.write(&format!("d{number:02}/deep/file"), "x\n");
    }
    repo.git(&["add", "-A"]);
    let author = "--author=Bo <bo@example.com>";
    repo.git(&["commit", "-q", "-m", "Many", author]);
    link(&repo, &repo.head(), "my-agent:one");
    repo.git(&["checkout", "-q", "-b", "side"]);
    repo.write("d01/other", "x\n");
    link(&repo, &repo.commit("Beside"), "codex:two");
    repo.git(&["checkout", "-q", "main"]);
    repo.write("readme.txt", "three\n");
    repo.commit("Picked\n\nAgent-Session: codex:two");
    repo.git(&["merge", "-q", "--no-ff", "-m", "Merge", "side"]);
    link(&repo, &repo.head(), "my-agent:one");
    repo
}

// REQ-QUERY-008, REQ-QUERY-006, REQ-STORE-004: the whole answer in both forms. The merge is a commit and touches no path, the
// twenty-first path is one of the others, and one commit that touches several of these is one commit.
#[test]
fn the_numbers_of_a_history() {
    with_each_git(|git| {
        for format in [Format::Sha1, Format::Sha256] {
            let sandbox = Sandbox::plain(git);
            let repo = history(&sandbox, format);
            let dirs: String = (2..=20)
                .map(|number| format!("      1       1  d{number:02}\n"))
                .collect();
            let expected = format!(
                "6 commits: 3 linked to a session, 1 whose message only names one\n\n\
                 commits  sessions  agent\n      2         1  my-agent\n      1         1  codex\n\n\
                 commits  linked  author\n      5       2  ada@example.com\n      1       1  bo@example.com\n\n\
                 commits  linked  path\n      2       2  d01\n{dirs}      4       1  7 other paths\n\n{NOTE}\n"
            );
            for args in [&["stats"][..], &["stats", "HEAD"]] {
                let run = repo.register_watched(args);
                assert_eq!(
                    (run.ok().out(), run.err()),
                    (expected.clone(), String::new())
                );
                run.is_safe_for_a_terminal();
            }
            let dirs: String = (2..=20)
                .map(|number| format!(r#",{{"path":"d{number:02}","commits":1,"linked":1}}"#))
                .collect();
            let expected = format!(
                r#"{{"range":{{"commits":6,"isCut":false}},"commits":{{"all":6,"linked":3,"namedOnly":1}},"providers":[{{"kind":"my-agent","commits":2,"sessions":1}},{{"kind":"codex","commits":1,"sessions":1}}],"authors":[{{"address":"ada@example.com","commits":5,"linked":2}},{{"address":"bo@example.com","commits":1,"linked":1}}],"paths":[{{"path":"d01","commits":2,"linked":2}}{dirs}],"otherPaths":{{"paths":7,"commits":4,"linked":1}},"note":"{NOTE}","mayBeIncomplete":false,"queueNotRead":false}}"#
            ) + "\n";
            let run = repo.register_watched(&["stats", "--json"]);
            assert_eq!((run.ok().out(), run.err()), (expected, String::new()));

            // A part of it, and a part with nothing.
            let run = repo.register_watched(&["stats", "HEAD~2..HEAD^1"]);
            assert_eq!(
                run.ok().out(),
                format!(
                    "1 commit: 0 linked to a session, 1 whose message only names one\n\ncommits  linked  author\n      1       0  ada@example.com\n\ncommits  linked  path\n      1       0  readme.txt\n\n{NOTE}\n"
                )
            );
            let run = repo.register_watched(&["stats", "HEAD..HEAD"]);
            assert_eq!(
                run.ok().out(),
                format!("0 commits: 0 linked to a session\n\n{NOTE}\n")
            );
        }
    });
}

// REQ-QUERY-008, REQ-NFR-007: what may be missing is said, and is no reason to say nothing.
#[test]
fn what_may_be_missing_is_said() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = history(&sandbox, Format::Sha1);
        let head = repo.head();
        repo.store().add_records(&[newer("links", &head)]);
        let out = repo.register_watched(&["stats"]).ok().out();
        let says = "1 commit has records of a newer format and may have more sessions: update gitregister to read them.\n";
        assert!(
            out.contains(says) && out.ends_with(&format!("{NOTE}\n")),
            "{out}"
        );
        let json = repo.register_watched(&["stats", "--json"]);
        json.ok().says(r#""mayBeIncomplete":true"#);

        // The history of a shallow clone ends at a commit whose changes nobody knows here.
        let clone = sandbox.clone_of(&repo, "shallow", &["--depth=2"]);
        clone.register(&["init"]).ok();
        let run = clone.register_watched(&["stats"]);
        let out = run.ok().out();
        assert!(out.starts_with("3 commits: 0 linked"), "{out}");
        for says in [
            "This clone is shallow: a range has only those of its commits that are here.\n",
            "This shallow clone does not have what 2 commits were made from, so their paths are not counted.\n",
        ] {
            assert!(out.contains(says), "{out}");
        }
        let json = clone.register_watched(&["stats", "--json"]);
        let json = json.ok();
        json.says(r#""range":{"commits":3,"isCut":true}"#);
        json.says(r#""paths":[],"otherPaths":{"paths":0,"commits":0,"linked":0}"#);
        json.says(r#""mayBeIncomplete":true"#);
    });
}

// REQ-QUERY-008, REQ-LEDGER-002: nothing is fetched. A clone without directories says so.
#[test]
fn a_partial_clone_is_not_filled() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        let repo = history(&sandbox, Format::Sha1);
        let clone = sandbox.clone_of(&repo, "partial", &["--filter=tree:0"]);
        clone.register(&["init"]).ok();
        let run = clone.register_watched(&["stats"]);
        match git {
            None => {
                let out = run.ok().out();
                assert!(out.starts_with("6 commits: 0 linked"), "{out}");
                assert!(
                    out.contains(" could not be compared with the one before, so "),
                    "{out}"
                );
            }
            // It cannot be told not to fetch.
            Some(_) => {
                run.refused(2);
                run.says(
                    "the paths of the commits cannot be counted here: this is a partial clone",
                );
            }
        }
    });
}
