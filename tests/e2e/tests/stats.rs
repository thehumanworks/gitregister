//! `stats`: REQ-QUERY-008 (ARCHITECTURE §5.7, FORMATS §8).

use std::cmp::Reverse;
use std::collections::{BTreeMap, BTreeSet};

use e2e::json::quote;
use e2e::reading::{AGENT, AT, newer, quiet_with};
use e2e::transport::with_each_git;
use e2e::{Format, Json, Repo, Sandbox, link_record};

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

/// A history of merges, roots, renames, deletions and files that become directories, and the sessions that are linked to each commit
/// and that its message names.
fn made_up_history(
    sandbox: &Sandbox,
    repo: &Repo,
    seed: u64,
) -> BTreeMap<String, (BTreeSet<&'static str>, bool)> {
    let mut state = seed;
    let mut below = |bound: u64| {
        // xorshift64
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 16) % bound
    };
    let sessions = ["codex:1", "codex:2", "my-agent:1", "claude-code:1"];
    let addresses = [
        "a@example.com",
        "",
        "A@example.com",
        "\u{e9} b@example.com",
        "z",
    ];
    let (mut stream, mut said) = (String::new(), Vec::new());
    for mark in 1..=80 {
        let author = addresses[below(5) as usize];
        let is_named = below(6) == 0;
        let message = match is_named {
            true => "Work\n\nAgent-Session: codex:named\n",
            false => "Work\n",
        };
        let branch = below(3);
        let at = AT + mark;
        stream += &format!(
            "commit refs/heads/b{branch}\nmark :{mark}\nauthor A <{author}> {at} +0000\ncommitter A <c@example.com> {at} +0000\ndata {}\n{message}",
            message.len()
        );
        // Without one it goes on from the last commit of its branch, and the first one of each is a root.
        let mut parents: BTreeSet<u64> = (0..below(3)).map(|_| 1 + below(mark)).collect();
        // Most of them stand in one long line.
        if mark > 20 && below(4) > 0 {
            parents.insert(mark - 1);
        }
        for (at, parent) in parents.iter().filter(|parent| **parent < mark).enumerate() {
            let word = if at == 0 { "from" } else { "merge" };
            stream += &format!("{word} :{parent}\n");
        }
        for _ in 0..below(8) {
            let top = ["d1", "d2", "a file", "\"\\303\\251\"", "x", "y", "z"][below(7) as usize];
            let top = match below(2) {
                0 => format!("n{}", below(30)),
                _ => top.to_string(),
            };
            stream += &match (below(4), top.starts_with(['"', 'a'])) {
                (0, _) => format!("D {top}\n"),
                (1, false) => format!(
                    "M 100644 inline {top}/deep/f{}\ndata 2\n{}\n\n",
                    below(3),
                    below(9)
                ),
                _ => format!("M 100644 inline {top}\ndata 2\n{}\n\n", below(9)),
            };
        }
        stream += "\n";
        let linked = sessions.into_iter().filter(|_| below(5) == 0);
        said.push((linked.collect::<BTreeSet<_>>(), is_named));
    }
    let marks = sandbox.path("marks");
    let export = format!("--export-marks={}", e2e::text(&marks));
    let args = ["fast-import", "--quiet", "--force", &export];
    repo.env
        .git_at(&repo.dir, AT, &args, stream.as_bytes())
        .ok();
    let mut all = BTreeMap::new();
    for line in std::fs::read_to_string(&marks).unwrap().lines() {
        let (mark, id) = line.strip_prefix(':').unwrap().split_once(' ').unwrap();
        all.insert(
            id.to_string(),
            said[mark.parse::<usize>().unwrap() - 1].clone(),
        );
    }
    let mut records = Vec::new();
    for (id, (linked, _)) in &all {
        for session in linked {
            let provider = session.split(':').next().unwrap();
            let members = AGENT.replace("my-agent", provider);
            records.push(link_record(id, session, AT, &members));
        }
    }
    repo.record(&records);
    all
}

/// Names with how many commits they have and how many of these are linked, in the order of FORMATS §8.
fn in_order(counts: BTreeMap<String, (u64, u64)>) -> Vec<(String, u64, u64)> {
    let rows = counts
        .into_iter()
        .map(|(name, (all, linked))| (name, all, linked));
    let mut rows: Vec<_> = rows.collect();
    rows.sort_by_key(|(name, all, linked)| (Reverse(*linked), Reverse(*all), name.clone()));
    rows
}

// REQ-QUERY-008, FORMATS §8 (`stats`): for histories that are made up and ranges of each form, the document has the numbers that come
// from asking plain Git about one commit after the other.
#[test]
fn the_numbers_are_those_that_git_gives() {
    with_each_git(|git| {
        for (seed, format) in [(7, Format::Sha1), (1_234_567, Format::Sha256)] {
            let sandbox = Sandbox::plain(git);
            let repo = quiet_with(&sandbox, format.name(), format);
            let known = made_up_history(&sandbox, &repo, seed);
            let ranges = [
                "b0", "b0..b1", "b1..b0", "b0...b2", "b2^@", "b1^!", "b2~1..", "..b1", "b1..b1",
                "b0~1",
            ];
            for range in ranges {
                let listed = repo.git(&["rev-list", "--parents", range]);
                let (mut linked, mut named) = (0, 0);
                let mut authors: BTreeMap<String, (u64, u64)> = BTreeMap::new();
                let mut kinds: BTreeMap<&str, (u64, BTreeSet<&str>)> = BTreeMap::new();
                let mut paths: BTreeMap<String, (u64, u64)> = BTreeMap::new();
                let mut touched = Vec::new();
                for line in listed.lines() {
                    let ids: Vec<&str> = line.split(' ').collect();
                    let none = (BTreeSet::new(), false);
                    let (sessions, is_named) = known.get(ids[0]).unwrap_or(&none);
                    let one = u64::from(!sessions.is_empty());
                    linked += one;
                    named += u64::from(*is_named && one == 0);
                    let of: BTreeSet<&str> = sessions
                        .iter()
                        .map(|it| it.split(':').next().unwrap())
                        .collect();
                    for kind in of {
                        let count = kinds.entry(kind).or_default();
                        count.0 += 1;
                        count.1.extend(
                            sessions
                                .iter()
                                .filter(|it| it.split(':').next() == Some(kind)),
                        );
                    }
                    let count = authors.entry(repo.git(&["show", "-s", "--format=%ae", ids[0]]));
                    let count = count.or_default();
                    *count = (count.0 + 1, count.1 + one);
                    let changed = match ids[..] {
                        [id] => repo.git(&["ls-tree", "-r", "-z", "--name-only", id]),
                        [id, parent] => {
                            let diff = ["diff", "--no-renames", "-z", "--name-only"];
                            repo.git(&[&diff[..], &[parent, id]].concat())
                        }
                        _ => String::new(),
                    };
                    let tops = changed
                        .split_terminator('\0')
                        .map(|path| path.split('/').next().unwrap());
                    let tops: BTreeSet<String> = tops.map(str::to_string).collect();
                    for top in &tops {
                        let count = paths.entry(top.clone()).or_default();
                        *count = (count.0 + 1, count.1 + one);
                    }
                    touched.push((tops, one));
                }
                let counted = |word: &str, rows: &[(String, u64, u64)]| {
                    let rows = rows.iter().map(|(name, all, linked)| {
                        format!(
                            r#"{{"{word}":{},"commits":{all},"linked":{linked}}}"#,
                            quote(name)
                        )
                    });
                    rows.collect::<Vec<_>>().join(",")
                };
                let kinds = kinds.into_iter().map(|(kind, (commits, sessions))| {
                    (kind.to_string(), (commits, sessions.len() as u64))
                });
                let mut kinds: Vec<(String, (u64, u64))> = kinds.collect();
                kinds.sort_by_key(|(kind, (commits, _))| (Reverse(*commits), kind.clone()));
                let kinds = kinds.into_iter().map(|(kind, (commits, sessions))| {
                    format!(r#"{{"kind":"{kind}","commits":{commits},"sessions":{sessions}}}"#)
                });
                let paths = in_order(paths);
                let (first, others) = paths.split_at(paths.len().min(20));
                let of_others =
                    |tops: &BTreeSet<String>| others.iter().any(|(name, _, _)| tops.contains(name));
                let beside = touched.iter().filter(|(tops, _)| of_others(tops));
                let beside: Vec<u64> = beside.map(|(_, one)| *one).collect();
                let expected = format!(
                    r#"{{"range":{{"commits":{all},"isCut":false}},"commits":{{"all":{all},"linked":{linked},"namedOnly":{named}}},"providers":[{}],"authors":[{}],"paths":[{}],"otherPaths":{{"paths":{},"commits":{},"linked":{}}},"note":"{NOTE}","mayBeIncomplete":false,"queueNotRead":false}}"#,
                    kinds.collect::<Vec<_>>().join(","),
                    counted("address", &in_order(authors)),
                    counted("path", first),
                    others.len(),
                    beside.len(),
                    beside.iter().sum::<u64>(),
                    all = listed.lines().count(),
                );
                let run = repo.register(&["stats", "--json", range]);
                assert_eq!(
                    Json::parse(&run.ok().out()),
                    Json::parse(&expected),
                    "seed {seed}, {range}"
                );
            }
        }
    });
}

// REQ-QUERY-008, FORMATS §8 (`stats`): a repository that was just made has nothing to count, which is no mistake of the person.
// The document is that of a range without a commit.
#[test]
fn a_branch_without_a_commit() {
    with_each_git(|git| {
        let sandbox = Sandbox::plain(git);
        for format in [Format::Sha1, Format::Sha256] {
            let repo = sandbox.empty_repo(&format!("{format:?}"), format);
            repo.register(&["init"]).ok();
            let numbers = "0 commits: 0 linked to a session\n";
            let nothing = format!(
                "{numbers}\nThere is no commit on this branch yet, so there is nothing to count.\n\n{NOTE}\n"
            );
            let mut documents = Vec::new();
            for args in [&["stats"][..], &["stats", "HEAD"]] {
                let run = repo.register(args);
                assert_eq!(
                    (run.ok().out(), run.err()),
                    (nothing.clone(), String::new())
                );
                let run = repo.register(&[args, &["--json"]].concat());
                documents.push(run.ok().json().canonical());
            }
            repo.commit("One");
            let empty = repo.register(&["stats", "HEAD..HEAD"]);
            assert_eq!(empty.ok().out(), format!("{numbers}\n{NOTE}\n"));
            let empty = repo
                .register(&["stats", "HEAD..HEAD", "--json"])
                .ok()
                .json();
            assert_eq!(documents, [empty.canonical(), empty.canonical()]);
            repo.register(&["stats"]).ok().says("1 commit: 0 linked");
        }
    });
}
