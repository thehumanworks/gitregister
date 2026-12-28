//! `register_core::agent_trace`: who wrote the added lines of a commit, and the bytes of a record (REQ-QUERY-007, REQ-PRIV-005,
//! FORMATS section 9).

mod support;

use std::collections::BTreeMap;

use register_core::agent_trace::{Record, Search, Session, Tie, Writers, first_link};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::{Json, Limits, parse};
use register_core::ledger::{Ledger, LogicalLink};
use register_core::patch::{Added, Changed, read};
use register_core::record::{Body, Evidence, Link, LinkKind, Provider, Record as Stored};
use register_core::written::{Block, Call, Ends, InTree, Tree, Wanted};
use register_kernel::sha256::hex_digest;
use support::{Rng, check};

const ID: &str = "3333333333333333333333333333333333333333";
const ORIGIN: &str = "2222222222222222222222222222222222222222";
const LONG: &str = "4444444444444444444444444444444444444444444444444444444444444444";

fn commit(id: &str) -> CommitId {
    CommitId::new(id).unwrap()
}

/// The path of a file, and for each run that it gets the first line and the lines.
type Gets<'a> = (&'a str, &'a [(u64, &'a [&'a str])]);

/// A patch that adds these runs to files.
fn patch(files: &[Gets<'_>]) -> String {
    let mut out = format!("{ID}\n");
    for (path, runs) in files {
        out += &format!("diff --git a/x b/x\n+++ b/{path}\n");
        for (start, lines) in *runs {
            out += &format!("@@ -1,0 +{start},{} @@\n", lines.len());
            lines.iter().for_each(|line| out += &format!("+{line}\n"));
        }
    }
    out
}

fn files_of(patch: &str) -> Vec<Added<'_>> {
    let mut changed: Vec<Changed<'_>> = read(patch.as_bytes()).unwrap();
    changed.pop().unwrap().files
}

fn json(text: &str) -> Json {
    parse(text.as_bytes(), Limits::TRANSCRIPT_LINE).unwrap()
}

/// Something that a session did: the files, the arguments, the time and whether it failed.
#[derive(Debug)]
struct Did {
    files: Vec<String>,
    args: Json,
    at: Option<u64>,
    has_failed: bool,
}

fn did(files: &[&str], args: &str) -> Did {
    Did {
        files: files.iter().map(|file| file.to_string()).collect(),
        args: json(args),
        at: Some(5),
        has_failed: false,
    }
}

impl Did {
    fn call(&self) -> Call<'_> {
        Call {
            files: &self.files,
            args: Some(&self.args),
            at: self.at,
            has_failed: self.has_failed,
        }
    }
}

/// The sessions that wrote each run when the commit has these files.
fn writers(files: &[Added<'_>], calls: &[(usize, Did)], tree: &[&str]) -> Writers {
    let mut search = Search::new(files, 10);
    for (session, did) in calls {
        search.call(*session, &did.call());
    }
    assert!(!search.is_cut_off());
    let tree: Tree<'_> = tree.iter().map(|path| (*path, InTree::File)).collect();
    let mut asked = search.questions();
    asked
        .values_mut()
        .for_each(|ends| ends.answer(std::slice::from_ref(&tree)));
    search.writers(&asked)
}

const ONE: &str = "this is the first line";
const TWO: &str = "this is the second line";

// REQ-QUERY-007, FORMATS section 9 (`ranges`): a run is a session's when one call of it has all lines of the run in a row.
#[test]
fn a_run_has_one_writer_or_none() {
    let patch = patch(&[
        (
            "src/a",
            &[(1, &[ONE, TWO]), (9, &["}"]), (12, &["12 bytes.. x"])],
        ),
        ("b", &[(3, &[ONE])]),
    ]);
    let files = files_of(&patch);
    let whole = format!(r#"{{"content":"{ONE}\n{TWO}\n}}\n12 bytes.. x\n"}}"#);
    let of = |calls: &[(usize, Did)]| writers(&files, calls, &[]);
    let none = vec![vec![None, None, None], vec![None]];
    assert_eq!(of(&[]), none);
    // A short run is never a session's, although the call has it.
    let first = |session| vec![vec![Some(session), None, None], vec![None]];
    let args = whole.replace("12 bytes.. x", "12 bytes..");
    assert_eq!(of(&[(0, did(&["/w/src/a"], &args))]), first(0));
    // One of two lines, and both in the calls of two sessions, are not all lines in a row.
    let half = |line: &str| did(&["/w/src/a"], &format!(r#"{{"new":"{line}"}}"#));
    assert_eq!(of(&[(0, half(ONE)), (0, half(TWO))]), none);
    assert_eq!(of(&[(0, half(&format!("{TWO}\\n{ONE}")))]), none);
    // Of several sessions it is the last one, as `why` has it, in whatever order they are read.
    let three = |session| (session, did(&["/w/src/a"], &args));
    assert_eq!(of(&[three(1), three(2), three(0)]), first(2));
    // Another file, one whose name only ends alike, and two files whose name is the same.
    assert_eq!(of(&[(0, did(&["/w/src/c"], &whole))]), none);
    assert_eq!(of(&[(0, did(&["/w/xsrc/a"], &whole))]), none);
    assert_eq!(
        of(&[(0, did(&["/w/b"], &whole))]),
        [vec![None, None, None], vec![Some(0)]]
    );
    // The rules of `why`: late, failed, taken away, and one text for two files.
    let late = |at, has_failed| Did {
        at,
        has_failed,
        ..did(&["/w/src/a"], &args)
    };
    assert_eq!(of(&[(0, late(Some(11), false))]), none);
    assert_eq!(of(&[(0, late(Some(10), false))]), first(0));
    assert_eq!(of(&[(0, late(None, false))]), first(0));
    assert_eq!(of(&[(0, late(None, true))]), none);
    let old = args.replace("content", "old_string");
    assert_eq!(of(&[(0, did(&["/w/src/a"], &old))]), none);
    assert_eq!(of(&[(0, did(&["/w/src/a", "/w/b"], &args))]), none);
    let keyed = format!(r#"{{"/w/b":{args}}}"#);
    assert_eq!(
        of(&[(0, did(&["/w/src/a", "/w/b"], &keyed))]),
        [vec![None, None, None], vec![Some(0)]]
    );
}

// REQ-QUERY-007, DECISIONS D79: a call that wrote a longer path of the commit is none for the shorter one, and then an earlier
// session is looked for.
#[test]
fn a_file_with_the_same_name() {
    let patch = patch(&[("README.md", &[(1, &[ONE])])]);
    let files = files_of(&patch);
    let args = format!(r#"{{"content":"{ONE}"}}"#);
    let calls = || {
        [
            (0, did(&["/w/README.md"], &args)),
            (1, did(&["/w/docs/README.md"], &args)),
        ]
    };
    assert_eq!(writers(&files, &calls(), &[]), [[Some(1)]]);
    let tree = ["README.md", "docs/README.md"];
    assert_eq!(writers(&files, &calls(), &tree), [[Some(0)]]);
    // Without an answer nothing is claimed.
    let mut search = Search::new(&files, 10);
    search.call(1, &calls()[1].1.call());
    let asked = search.questions();
    let names: Vec<&str> = asked[&(0, 1)].asked().collect();
    assert_eq!(
        names,
        ["docs", "docs/README.md", "w", "w/docs", "w/docs/README.md"]
    );
    assert_eq!(search.writers(&asked), [[None]]);
    assert_eq!(search.writers(&BTreeMap::new()), [[None]]);
}

// REQ-QUERY-007: many sessions that each worked in a worktree of their own can write one file of a commit that joins their work.
// What has to be asked about one of them leaves room for the others, as it does when `why` is asked about their lines one by one.
#[test]
fn many_sessions_in_places_of_their_own() {
    let file = "packages/server/src/components/button.ts";
    let lines: Vec<String> = (0..60)
        .map(|n| format!("this is the line of session {n}"))
        .collect();
    let runs: Vec<[&str; 1]> = lines.iter().map(|line| [line.as_str()]).collect();
    let runs: Vec<(u64, &[&str])> = (0..)
        .map(|n| 2 * n + 1)
        .zip(runs.iter().map(|run| &run[..]))
        .collect();
    let patch = patch(&[(file, &runs)]);
    let files = files_of(&patch);
    let place = |n: usize| {
        format!("/Users/somebody/Documents/code/company/product/.worktrees/agent-{n}/{file}")
    };
    let calls: Vec<(usize, Did)> = (0..60)
        .map(|n| {
            let args = format!(r#"{{"content":"{}"}}"#, lines[n]);
            (n, did(&[&place(n)], &args))
        })
        .collect();
    let expected: Vec<Option<usize>> = (0..60).map(Some).collect();
    assert_eq!(writers(&files, &calls, &[file]), [expected]);
}

// REQ-NFR-008: a path that is not UTF-8 stands in no transcript.
#[test]
fn a_path_that_is_no_text_has_no_writer() {
    let patch = format!("{ID}\ndiff --git a/x b/x\n+++ \"b/\\377\"\n@@ -0,0 +1 @@\n+{ONE}\n");
    let files = files_of(&patch);
    let args = format!(r#"{{"content":"{ONE}"}}"#);
    let calls = [(0, did(&["/w/\u{fffd}", "\u{fffd}"], &args))];
    assert_eq!(writers(&files, &calls, &[]), [[None]]);
}

// REQ-NFR-008: the search comes to an end however many runs there are and however long the texts of the calls. What was not
// looked for has no writer.
#[test]
fn the_work_has_a_limit() {
    let lines: Vec<String> = (0..500).map(|n| format!("this is the line {n}")).collect();
    let runs: Vec<[&str; 1]> = lines.iter().map(|line| [line.as_str()]).collect();
    let runs: Vec<(u64, &[&str])> = (0..)
        .map(|n| 2 * n + 1)
        .zip(runs.iter().map(|run| &run[..]))
        .collect();
    let patch = patch(&[("a", &runs)]);
    let files = files_of(&patch);
    let args = format!(r#"{{"content":{:?}}}"#, lines.join("\n"));
    let did = did(&["/w/a"], &args);
    let found = |most| {
        let mut search = Search::new(&files, 10).with_work(most);
        search.call(0, &did.call());
        let mut asked = search.questions();
        asked
            .values_mut()
            .for_each(|ends| ends.answer(&[Tree::new()]));
        let writers = search.writers(&asked);
        let found = writers[0].iter().filter(|one| one.is_some()).count();
        (found, search.is_cut_off())
    };
    assert_eq!(found(u64::MAX), (500, false));
    assert_eq!(found(0), (0, true));
    let (some, is_cut_off) = found(100_000);
    assert!(is_cut_off && some > 0 && some < 500, "{some}");
    // Calls that are about other files cost nothing, nor do those that were too late or that failed.
    let costs = |place: &str, at: Option<u64>, has_failed: bool| {
        let mut search = Search::new(&files, 10).with_work(0);
        let one = self::did(&[place], &args);
        search.call(
            0,
            &Call {
                at,
                has_failed,
                ..one.call()
            },
        );
        search.is_cut_off()
    };
    assert!(costs("/w/a", Some(10), false));
    assert!(!costs("/w/b", Some(10), false));
    assert!(!costs("/w/ba", Some(10), false));
    assert!(!costs("/w/a", Some(11), false));
    assert!(!costs("/w/a", Some(10), true));
}

// REQ-NFR-008, REQ-QUERY-007: a later call that was not looked at could be the one that wrote the lines, so nobody is named for them,
// although an earlier one has them.
#[test]
fn a_run_that_was_not_looked_for_everywhere() {
    let patch = patch(&[("a", &[(1, &["this is the line"])])]);
    let files = files_of(&patch);
    let has_it = did(&["/w/a"], r#"{"content":"this is the line"}"#);
    let other = did(
        &["/w/a"],
        &format!(r#"{{"content":"{}"}}"#, "x".repeat(10_000)),
    );
    let found = |most| {
        let mut search = Search::new(&files, 10).with_work(most);
        search.call(0, &has_it.call());
        search.call(1, &other.call());
        let mut asked = search.questions();
        assert_eq!(asked.len(), 1);
        asked
            .values_mut()
            .for_each(|ends| ends.answer(&[Tree::new()]));
        (search.writers(&asked)[0].clone(), search.is_cut_off())
    };
    assert_eq!(found(u64::MAX), (vec![Some(0)], false));
    assert_eq!(found(5_000), (vec![None], true));
}

// REQ-NFR-008: a run is compared at each line of a call that is its first one, so each of these costs the length of the run. A
// call that repeats that line without end would be cheap to look at otherwise.
#[test]
fn a_line_that_comes_often_costs_its_run_each_time() {
    let run = ["this is the first line", "and this the second one"];
    let patch = patch(&[("a", &[(1, &run)])]);
    let files = files_of(&patch);
    let text = [run[0], run[0], run[0], run[1]].join("\n");
    let args = format!(r#"{{"content":{text:?}}}"#);
    let did = did(&["/w/a"], &args);
    // The object and the string in it are two values.
    let once = 2 + text.len();
    // In the patch each line has a sign and a line feed.
    let all = once + 3 * (run[0].len() + run[1].len() + 4);
    for (most, is_enough) in [(all, true), (all - 1, false), (once, false)] {
        let mut search = Search::new(&files, 10).with_work(most as u64);
        search.call(0, &did.call());
        assert_eq!(search.is_cut_off(), !is_enough, "{most} of {all}");
        assert_eq!(search.questions().len(), usize::from(is_enough));
    }
}

/// Calls of three sessions and the added lines of two files, from few lines, so that much is equal.
#[derive(Debug)]
struct Made {
    patch: String,
    calls: Vec<(usize, Did)>,
    tree: Vec<&'static str>,
}

const PATHS: [&str; 4] = ["a", "d/a", "d/d/a", "b"];

fn any_search(rng: &mut Rng, size: usize) -> Made {
    let texts = ["this is long enough", "}", "and another long one", "x"];
    let some =
        |rng: &mut Rng| -> Vec<&str> { (0..1 + rng.below(3)).map(|_| *rng.pick(&texts)).collect() };
    let mut patch = format!("{ID}\n");
    for path in &PATHS[..1 + rng.below(4)] {
        patch += &format!("diff --git a/x b/x\n+++ b/{path}\n");
        let mut free = 1;
        for _ in 0..1 + rng.below(3) {
            let lines = some(rng);
            patch += &format!("@@ -1,0 +{free},{} @@\n", lines.len());
            lines.iter().for_each(|line| patch += &format!("+{line}\n"));
            free += lines.len() + 1;
        }
    }
    let calls = (0..size).map(|_| {
        let files = ["/a", "/d/a", "/w/d/a", "/w/d/d/a", "/w/b", "a", "w/a"];
        let files: Vec<String> = (0..1 + rng.below(2))
            .map(|_| rng.pick(&files).to_string())
            .collect();
        let text = some(rng).join("\\n");
        let key = *rng.pick(&["content", "old_string", "new", &files[0]]);
        let args = format!(
            r#"{{"{key}":"{text}","other":"{}"}}"#,
            some(rng).join("\\n")
        );
        let at = [None, Some(5), Some(10), Some(11)][rng.below(4)];
        let did = Did {
            files,
            args: json(&args),
            at,
            has_failed: rng.below(8) == 0,
        };
        (rng.below(3), did)
    });
    let calls = calls.collect();
    let tree = PATHS.into_iter().filter(|_| rng.below(2) == 0).collect();
    Made { patch, calls, tree }
}

// REQ-QUERY-007: for any calls, a run has the session that `why` would name for it: that of the last call that would be a
// writing call for the block of these lines, asked one after the other.
#[test]
fn every_run_has_the_writer_that_why_would_name() {
    let count = std::cell::Cell::new(0_u32);
    check(20_000, 12, any_search, |made| {
        let files = files_of(&made.patch);
        let given = writers(&files, &made.calls, &made.tree);
        let tree: Tree<'_> = made.tree.iter().map(|path| (*path, InTree::File)).collect();
        let expected = files.iter().map(|file| {
            let path = std::str::from_utf8(&file.path).unwrap();
            let runs = file.runs.iter().map(|run| {
                let calls = &made.calls;
                let block = Block::of(run.lines());
                let wanted = Wanted {
                    path,
                    block: &block,
                    committed: 10,
                };
                let writes = |did: &Did| {
                    let mut places = did.call().places(&wanted).into_iter();
                    places.any(|place| {
                        let mut ends = Ends::default();
                        ends.ask(place, path);
                        ends.answer(std::slice::from_ref(&tree));
                        ends.name(place, path)
                    })
                };
                let of = calls
                    .iter()
                    .filter(|(_, did)| block.can_tell() && writes(did));
                of.map(|(session, _)| *session).max()
            });
            runs.collect()
        });
        let expected: Writers = expected.collect();
        let some = expected
            .iter()
            .flatten()
            .filter(|one| one.is_some())
            .count();
        count.set(count.get() + some as u32);
        given == expected
    });
    assert!(
        count.get() > 5_000,
        "too few have a writer: {}",
        count.get()
    );
}

fn key(text: &str) -> SessionKey {
    SessionKey::new(text).unwrap()
}

/// The links of a pair, from observations: the kind, the evidence, the origin and the time.
fn links(
    session: &SessionKey,
    of: &[(LinkKind, &[Evidence], Option<&str>, u64)],
) -> Vec<LogicalLink> {
    let mut ledger = Ledger::new();
    for (kind, evidence, origin, at) in of {
        let origin = origin.map(commit);
        let at = Time::new(*at).unwrap();
        let link = Link::new(
            commit(ID),
            session.clone(),
            *kind,
            evidence.to_vec(),
            origin,
            Vec::new(),
            at,
        );
        ledger.insert(Stored::new(Body::Link(link.unwrap())).unwrap());
    }
    ledger.pair(&commit(ID), session).links().to_vec()
}

fn written(record: &Record<'_>) -> String {
    let mut out = String::new();
    record.write(&mut out).unwrap();
    out
}

/// The `id` of a record by the words of FORMATS section 9, written another way than in the product.
fn uuid(commit: &str) -> String {
    let hash = hex_digest(format!("gitregister agent-trace 1\0{commit}").as_bytes());
    let mut digits: Vec<char> = hash.chars().take(32).collect();
    digits[12] = '8';
    let variant = 8 + digits[16].to_digit(16).unwrap() % 4;
    digits[16] = char::from_digit(variant, 16).unwrap();
    for at in [20, 16, 12, 8] {
        digits.insert(at, '-');
    }
    digits.into_iter().collect()
}

// REQ-QUERY-007, FORMATS section 9: the whole record, key by key.
#[test]
fn the_bytes_of_a_record() {
    let patch = patch(&[
        (
            "src/a \u{1}\"é",
            &[(1, &[ONE, TWO]), (5, &["x"]), (7, &[TWO])],
        ),
        ("b", &[(3, &[ONE])]),
    ]);
    let files = files_of(&patch);
    let [one, two, three] = ["codex:one", "claude-code:two", "my-agent:three"].map(key);
    let of_one = links(
        &one,
        &[
            (
                LinkKind::Assisted,
                &[Evidence::Files(2)],
                None,
                1_766_430_100,
            ),
            (
                LinkKind::Agent,
                &[Evidence::ToolCommit],
                None,
                1_766_430_050,
            ),
        ],
    );
    let of_two = links(
        &two,
        &[(
            LinkKind::Derived,
            &[Evidence::Range],
            Some(ORIGIN),
            1_766_430_200,
        )],
    );
    let of_three = links(&three, &[(LinkKind::Manual, &[], None, 1_766_430_300)]);
    let codex = Provider::new("codex", Some("Codex"), None, Some("gpt-6"), Some("1.2")).unwrap();
    let claude = Provider::new("claude-code", Some("Codex"), None, None, Some("1.2")).unwrap();
    let mine = Provider::new("my-agent", Some("Codex"), None, Some("m-1"), Some("1.2")).unwrap();
    let linked = [
        Session {
            key: &one,
            tie: Tie::Links(&of_one),
            provider: Some(&codex),
        },
        Session {
            key: &two,
            tie: Tie::Links(&of_two),
            provider: Some(&claude),
        },
        Session {
            key: &three,
            tie: Tie::Links(&of_three),
            provider: Some(&mine),
        },
    ];
    let id = commit(ID);
    let writers = vec![vec![Some(0), None, Some(1)], vec![Some(2)]];
    let record = Record {
        commit: &id,
        timestamp: "T",
        program_version: "9.9",
        sessions: &linked,
        files: Some((&files, &writers)),
    };
    let hash = |text: &str| format!("sha256:{}", hex_digest(text.as_bytes()));
    let range = |start: u64, end: u64, text: &str| {
        format!(
            r#"{{"start_line":{start},"end_line":{end},"content_hash":"{}"}}"#,
            hash(text)
        )
    };
    let ai = |key: &SessionKey, model: &str, ranges: &str| {
        let id = key.id().as_str();
        format!(
            r#"{{"url":"urn:gitregister:session:{id}","contributor":{{"type":"ai"{model}}},"ranges":[{ranges}]}}"#
        )
    };
    // The order of the sessions is that of their IDs.
    let mut order = [&one, &two];
    order.sort_by_key(|key| key.id().as_str());
    let of = |key: &SessionKey| match key.provider() {
        "codex" => ai(
            key,
            r#","model_id":"openai/gpt-6""#,
            &range(1, 2, &format!("{ONE}\n{TWO}\n")),
        ),
        _ => ai(key, "", &range(7, 7, &format!("{TWO}\n"))),
    };
    let name = |key: &SessionKey| {
        format!(
            r#""session":{{"key":"{}","id":"{}"}}"#,
            key.as_str(),
            key.id().as_str()
        )
    };
    let mut links = [
        (
            &one,
            format!(
                r#"{{{0},"kind":"agent","evidence":["tool-commit"]}},{{{0},"kind":"assisted","evidence":["files:2"]}}"#,
                name(&one)
            ),
        ),
        (
            &two,
            format!(
                r#"{{{},"kind":"derived","evidence":["range"],"origin":"{ORIGIN}"}}"#,
                name(&two)
            ),
        ),
        (
            &three,
            format!(r#"{{{},"kind":"manual","evidence":[]}}"#, name(&three)),
        ),
    ];
    links.sort_by_key(|(key, _)| key.id().as_str());
    let links = links.map(|(_, text)| text).join(",");
    let expected = format!(
        r#"{{"version":"0.1.0","id":"{}","timestamp":"T","vcs":{{"type":"git","revision":"{ID}"}},"tool":{{"name":"Codex","version":"1.2"}},"files":[{{"path":"src/a \u0001\"é","conversations":[{},{},{{"contributor":{{"type":"unknown"}},"ranges":[{}]}}]}},{{"path":"b","conversations":[{}]}}],"metadata":{{"gitregister":{{"version":"9.9","links":[{links}]}}}}}}"#,
        uuid(ID),
        of(order[0]),
        of(order[1]),
        range(5, 5, "x\n"),
        ai(&three, "", &range(3, 3, &format!("{ONE}\n"))),
    );
    assert_eq!(written(&record), expected);
    assert_eq!(first_link(&linked), Time::new(1_766_430_050));
    assert_eq!(first_link(&[]), None);
}

// FORMATS section 9 (`tool`): it is there only when all sessions say the same.
#[test]
fn the_tool_of_a_record() {
    let provider = |agent, version| Provider::new("codex", agent, None, None, version).unwrap();
    let [plain, named, newer, unversioned] = [
        provider(None, Some("1")),
        provider(Some("codex"), Some("1")),
        provider(Some("codex"), Some("2")),
        provider(None, None),
    ];
    let keys = [key("codex:one"), key("codex:two")];
    let id = commit(LONG);
    for (providers, tool) in [
        (
            vec![Some(&plain)],
            r#""tool":{"name":"codex","version":"1"},"#,
        ),
        // The kind stands for a name that is not there.
        (
            vec![Some(&plain), Some(&named)],
            r#""tool":{"name":"codex","version":"1"},"#,
        ),
        (vec![Some(&named), Some(&newer)], ""),
        (vec![Some(&unversioned)], r#""tool":{"name":"codex"},"#),
        (vec![Some(&unversioned), Some(&plain)], ""),
        // Of a session that was never captured only the kind is known.
        (vec![None], r#""tool":{"name":"codex"},"#),
        (vec![None, Some(&plain)], ""),
    ] {
        let linked: Vec<Session<'_>> = keys
            .iter()
            .zip(&providers)
            .map(|(key, provider)| Session {
                key,
                tie: Tie::Links(&[]),
                provider: *provider,
            })
            .collect();
        let record = Record {
            commit: &id,
            timestamp: "T",
            program_version: "1",
            sessions: &linked,
            files: Some((&[], &Vec::new())),
        };
        let expected = format!(
            r#"{{"version":"0.1.0","id":"{}","timestamp":"T","vcs":{{"type":"git","revision":"{LONG}"}},{tool}"files":[],"metadata":{{"gitregister":{{"version":"1","links":[]}}}}}}"#,
            uuid(LONG)
        );
        assert_eq!(written(&record), expected);
    }
}

// REQ-QUERY-007, FORMATS section 9 (`conversations`, `startedSessions`): a session that a linked one started has its own
// conversation, and is named with the one that started it when it has one. It says nothing of the tool or the time.
#[test]
fn a_session_that_a_linked_one_started() {
    let patch = format!(
        "{ID}\ndiff --git a/x b/x\n+++ \"b/\\377\"\n@@ -0,0 +1 @@\n+{ONE}\n@@ -1,0 +3 @@\n+{TWO}\n@@ -2,0 +5 @@\n+{ONE}\n"
    );
    let files = files_of(&patch);
    let [main, first, second, third] = ["a:main", "codex:1", "codex:2", "codex:3"].map(key);
    let links = links(&main, &[(LinkKind::Manual, &[], None, 7)]);
    let [linked, started] =
        ["a", "codex"].map(|kind| Provider::new(kind, None, None, Some("m"), Some("1")).unwrap());
    let by = |key, parent| Session {
        key,
        tie: Tie::StartedBy(parent),
        provider: Some(&started),
    };
    let sessions = [
        by(&first, &main),
        Session {
            key: &main,
            tie: Tie::Links(&links),
            provider: Some(&linked),
        },
        by(&third, &main),
        // This one was started by one that was started itself.
        by(&second, &first),
    ];
    let id = commit(ID);
    let of = |writers: [Option<usize>; 3]| {
        let writers = vec![writers.to_vec()];
        let record = Record {
            commit: &id,
            timestamp: "T",
            program_version: "1",
            sessions: &sessions,
            files: Some((&files, &writers)),
        };
        let written = written(&record);
        for key in [&main, &first, &second, &third] {
            let is_there = written.contains(key.id().as_str());
            assert_eq!(record.named().contains(key), is_there, "{key:?}");
        }
        json(&written)
    };
    let text = |of: &Json| of.as_str().unwrap().to_string();
    let named = |record: &Json| {
        let ours = record.get("metadata").unwrap().get("gitregister").unwrap();
        let Json::Object(members) = ours else {
            panic!("no object");
        };
        let names: Vec<String> = members.iter().map(|(name, _)| name.clone()).collect();
        let started = ours.get("startedSessions").map(|started| {
            let started = started.as_array().unwrap().iter();
            let started = started.map(|one| {
                let Json::Object(members) = one else {
                    panic!("no object");
                };
                assert_eq!(members[0].0, "session");
                assert_eq!((members[1].0.as_str(), members.len()), ("of", 2));
                let session = one.get("session").unwrap();
                let id = text(session.get("id").unwrap());
                assert_eq!(key(&text(session.get("key").unwrap())).id().as_str(), id);
                (id, text(one.get("of").unwrap()))
            });
            started.collect::<Vec<_>>()
        });
        (names, started)
    };
    let id_of = |key: &SessionKey| key.id().as_str().to_string();
    let record = of([Some(3), Some(0), Some(2)]);
    let mut expected = vec![
        (id_of(&first), id_of(&main)),
        (id_of(&second), id_of(&first)),
        (id_of(&third), id_of(&main)),
    ];
    expected.sort();
    let names = ["version", "links", "startedSessions", "pathNotUtf8"];
    assert_eq!(
        named(&record),
        (names.map(str::to_string).into(), Some(expected.clone()))
    );
    let tool = record.get("tool").unwrap();
    assert_eq!(text(tool.get("name").unwrap()), "a");
    let conversations = record.get("files").unwrap().as_array().unwrap()[0].get("conversations");
    let conversations = conversations.unwrap().as_array().unwrap().iter();
    let conversations: Vec<(String, String, usize)> = conversations
        .map(|one| {
            let model = one.get("contributor").unwrap().get("model_id").unwrap();
            let ranges = one.get("ranges").unwrap().as_array().unwrap();
            (text(one.get("url").unwrap()), text(model), ranges.len())
        })
        .collect();
    let mut own = [&first, &second, &third].map(id_of);
    own.sort();
    let own = own.map(|id| {
        let url = format!("urn:gitregister:session:{id}");
        (url, "openai/m".to_string(), 1)
    });
    assert_eq!(conversations, own);
    assert_eq!(first_link(&sessions), Time::new(7));
    // The one that started it can be named without a conversation or a link of its own.
    let (_, one) = named(&of([None, Some(3), None]));
    assert_eq!(one, Some(vec![(id_of(&second), id_of(&first))]));
    // Only a session with a conversation is named, and a linked one is among the links already.
    let names = ["version", "links", "pathNotUtf8"].map(str::to_string);
    assert_eq!(named(&of([Some(1), None, None])), (names.into(), None));
}

// REQ-NFR-009, packet M5-8 points 2 and 3: what could not be read or written as it is is said, and a reader still gets JSON.
#[test]
fn what_a_record_lacks_is_said() {
    let id = commit(ID);
    let record = |files: Option<(&[Added<'_>], &Writers)>| {
        let record = Record {
            commit: &id,
            timestamp: "T",
            program_version: "1",
            sessions: &[],
            files,
        };
        written(&record)
    };
    let unread = record(None);
    let end =
        r#""files":[],"metadata":{"gitregister":{"version":"1","links":[],"patchNotRead":true}}}"#;
    assert!(unread.ends_with(end), "{unread}");
    let patch = format!("{ID}\ndiff --git a/x b/x\n+++ \"b/\\377x\"\n@@ -0,0 +1 @@\n+{ONE}\n");
    let files = files_of(&patch);
    let lossy = record(Some((&files, &vec![vec![None]])));
    assert!(lossy.contains("\"path\":\"\u{fffd}x\""), "{lossy}");
    let end = r#""links":[],"pathNotUtf8":true}}}"#;
    assert!(lossy.ends_with(end), "{lossy}");
    json(&lossy);
    // A replacement character that a path has of its own is none that was put in.
    let patch =
        format!("{ID}\ndiff --git a/x b/x\n+++ \"b/\\357\\277\\275\"\n@@ -0,0 +1 @@\n+{ONE}\n");
    let files = files_of(&patch);
    let own = record(Some((&files, &vec![vec![None]])));
    assert!(own.ends_with(r#""links":[]}}}"#), "{own}");
}
