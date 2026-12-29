//! Where a scan looks for the transcripts of a repository.

mod support;

use register_adapters::{Candidate, Format, Moment, Name, claude_transcripts, places};
use register_core::ids::Time;
use register_core::scan::Bound;
use support::{check, ensure};

const DAY: u64 = 86_400;

fn exact(name: &str) -> Name {
    Name::Exact(name.to_string())
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}

fn owned(texts: &[&str]) -> Vec<String> {
    texts.iter().map(|text| text.to_string()).collect()
}

fn moment(text: &str) -> Moment {
    Moment::parse(text).unwrap()
}

fn from(text: &str) -> Bound {
    Bound::From(moment(text).time().unwrap())
}

fn of_claude(worktrees: &[&str], homes: &[&str]) -> Vec<Candidate> {
    let today = moment("2026-12-03T12:00:00Z");
    let (worktrees, homes) = (owned(worktrees), owned(homes));
    let found = places(
        Format::ClaudeCodeJsonl,
        &worktrees,
        &homes,
        Bound::All,
        today,
    );
    // The program does not sort by time, so the bound changes nothing.
    let later = from("2026-12-02T00:00:00Z");
    let same = places(Format::ClaudeCodeJsonl, &worktrees, &homes, later, today);
    assert_eq!(found, same);
    found
}

/// Whether a file is at one of the places.
fn has(places: &[Candidate], path: &str) -> bool {
    places.iter().any(|place| {
        let below = path.strip_prefix(&place.directory);
        let Some(below) = below.and_then(|below| below.strip_prefix('/')) else {
            return false;
        };
        let names: Vec<&str> = below.split('/').collect();
        names.len() == place.names.len()
            && place
                .names
                .iter()
                .zip(names)
                .all(|(name, is)| name.matches(is))
    })
}

// REQ-CAPTURE-007 (ARCHITECTURE section 5.10): named after a worktree, alone or followed by `-`.
#[test]
fn a_claude_session_lies_in_the_directory_of_a_worktree_or_of_one_below() {
    let found = of_claude(
        &["/x/proj", "/trees/one", "/x/proj/"],
        &["/me/.claude", "/moved/"],
    );
    let place = |home: &str, name: Name| Candidate {
        directory: format!("{home}/projects"),
        names: vec![name, pattern("", ".jsonl")],
    };
    let names = [
        exact("-trees-one"),
        exact("-x-proj"),
        pattern("-trees-one-", ""),
        pattern("-x-proj-", ""),
    ];
    let expected =
        ["/me/.claude", "/moved"].map(|home| names.clone().map(|name| place(home, name)));
    assert_eq!(found, expected.concat());

    for (path, expected) in [
        ("/me/.claude/projects/-x-proj/s.jsonl", true),
        ("/moved/projects/-trees-one/s.jsonl", true),
        ("/me/.claude/projects/-x-proj-crates-core/s.jsonl", true),
        // Of another project: the transcript says so.
        ("/me/.claude/projects/-x-proj-other/s.jsonl", true),
        ("/me/.claude/projects/-x-project/s.jsonl", false),
        ("/me/.claude/projects/-x/s.jsonl", false),
        ("/me/.claude/projects/-y-x-proj/s.jsonl", false),
        ("/me/.claude/projects/-x-proj/s.json", false),
        (
            "/me/.claude/projects/-x-proj/s/subagents/agent-1.jsonl",
            false,
        ),
        ("/me/.claude/projects/s.jsonl", false),
        ("/me/.claude/todos/-x-proj/s.jsonl", false),
    ] {
        assert_eq!(has(&found, path), expected, "{path}");
    }
}

// REQ-CAPTURE-007: a repository in the root, whose directories have no `-` more than it has; and names that are cut.
#[test]
fn the_root_and_long_paths_have_names_too() {
    let of = |worktree: &str| of_claude(&[worktree], &["/c"]);
    let file = |name: &str| format!("/c/projects/{name}/s.jsonl");
    for (path, expected) in [("-", true), ("-work", true), ("work", false)] {
        assert_eq!(has(&of("/"), &file(path)), expected, "{path}");
    }
    for length in 197..=203 {
        let worktree = "/".to_string() + &"a".repeat(length - 1);
        let below = format!("{worktree}/b");
        let mangled = |path: &str| {
            let name = path.replace('/', "-");
            // What stands for the hash is any text.
            match name.len() {
                0..=200 => name,
                _ => format!("{}-1x2y3z", &name[..200]),
            }
        };
        let found = of(&worktree);
        assert!(has(&found, &file(&mangled(&worktree))), "{length}");
        assert!(has(&found, &file(&mangled(&below))), "{length}");
        assert!(!has(&found, &file(&mangled(&worktree)[..190])), "{length}");
    }
}

// REQ-CAPTURE-007: from the day before the bound to the one after today, as it is written and as it is compressed.
#[test]
fn a_codex_thread_lies_in_the_directory_of_its_day() {
    let homes = owned(&["/me/.codex", "/moved/"]);
    let of = |bound, today| places(Format::CodexJsonl, &[], &homes, bound, moment(today));
    let bound = from("2027-01-01T00:00:00Z");
    let found = of(bound, "2027-01-01T23:59:59Z");
    let place = |home: &str, [year, month, day]: [&str; 3], end: &str| Candidate {
        directory: format!("{home}/sessions"),
        names: vec![
            exact(year),
            exact(month),
            exact(day),
            pattern("rollout-", end),
        ],
    };
    // What a person archives has no day.
    let archived = |home: &str| {
        [".jsonl", ".jsonl.zst"].map(|end| Candidate {
            directory: format!("{home}/archived_sessions"),
            names: vec![pattern("rollout-", end)],
        })
    };
    let days = [
        ["2026", "12", "31"],
        ["2027", "01", "01"],
        ["2027", "01", "02"],
    ];
    let mut expected = Vec::new();
    for home in ["/me/.codex", "/moved"] {
        for day in days {
            expected.extend([".jsonl", ".jsonl.zst"].map(|end| place(home, day, end)));
        }
        expected.extend(archived(home));
    }
    assert_eq!(found, expected);
    assert!(has(
        &found,
        "/moved/sessions/2027/01/02/rollout-x.jsonl.zst"
    ));
    for path in [
        "/me/.codex/sessions/2026/12/30/rollout-x.jsonl",
        "/me/.codex/sessions/2027/01/03/rollout-x.jsonl",
        "/me/.codex/sessions/2027/01/01/x.jsonl",
        "/me/.codex/sessions/2027/01/01/rollout-x.jsonl.gz",
        "/me/.codex/archived_sessions/x.jsonl",
        "/me/.codex/archived_sessions/2027/01/01/rollout-x.jsonl",
    ] {
        assert!(!has(&found, path), "{path}");
    }
    // The last second of a day has the day before as well, and so has the first of 1970, which has none.
    let of_last_second = of(from("2027-01-01T23:59:59Z"), "2027-01-01T00:00:00Z");
    assert_eq!(of_last_second, expected);
    let first = of(from("1970-01-01T00:00:00Z"), "1970-01-01T00:00:00Z");
    assert_eq!(first.len(), 2 * (2 * 2 + 2));
    // Of the clock of a machine that is set back.
    let set_back = of(from("2027-01-05T00:00:00Z"), "2027-01-02T00:00:00Z");
    assert_eq!(set_back, ["/me/.codex", "/moved"].map(archived).concat());
}

// REQ-CAPTURE-007, REQ-NFR-004: for `all`, and for more days than are named one by one, the caller lists what is there, and a name
// counts when it can be that of a year, a month or a day.
#[test]
fn many_days_are_found_by_what_is_there() {
    let homes = owned(&["/c"]);
    let today = moment("2026-12-03T12:00:00Z");
    let of = |bound| places(Format::CodexJsonl, &[], &homes, bound, today);
    let days_ago = |days: u64| {
        let day = today.seconds() / DAY - days;
        Bound::From(Time::new(day * DAY).unwrap())
    };
    let all = of(Bound::All);
    assert_eq!(all.len(), 2 + 2);
    // With the day before it and the one after today there are three more than days ago.
    assert_eq!(of(days_ago(997)).len(), 2 * 1000 + 2);
    assert_eq!(of(days_ago(998)), all);
    assert_eq!(of(from("1970-01-01T00:00:00Z")), all);
    for (path, expected) in [
        ("2026/12/03/rollout-x.jsonl", true),
        ("2019/01/31/rollout-x.jsonl.zst", true),
        ("2026/12/3/rollout-x.jsonl", false),
        ("2026/dec/03/rollout-x.jsonl", false),
        ("26/12/03/rollout-x.jsonl", false),
        ("2026/12/rollout-x.jsonl", false),
        ("２026/12/03/rollout-x.jsonl", false),
        ("2026/12/03/other.jsonl", false),
    ] {
        assert_eq!(
            has(&all, &format!("/c/sessions/{path}")),
            expected,
            "{path}"
        );
    }
}

// REQ-CAPTURE-007, REQ-NFR-004: with more names than are looked for one by one there is one place for every project.
#[test]
fn many_worktrees_are_found_by_what_is_there() {
    let trees: Vec<String> = (0..501).map(|number| format!("/w/{number}")).collect();
    let trees: Vec<&str> = trees.iter().map(String::as_str).collect();
    assert_eq!(of_claude(&trees[..500], &["/c"]).len(), 1000);
    let wide = Candidate {
        directory: "/c/projects".to_string(),
        names: vec![pattern("", ""), pattern("", ".jsonl")],
    };
    assert_eq!(of_claude(&trees, &["/c"]), [wide]);
}

// REQ-CAPTURE-007, DECISIONS D60: nothing in a file of Antigravity says where the session worked, so no place is named. Nor is one
// without a worktree, or without a directory of the agent.
#[test]
fn an_agent_that_does_not_say_where_it_worked_has_no_places() {
    let today = moment("2026-12-03T12:00:00Z");
    let (trees, homes) = (owned(&["/w"]), owned(&["/me/.gemini"]));
    for format in [Format::AntigravityJsonl, Format::GenericJsonl] {
        for bound in [Bound::All, from("2026-12-02T00:00:00Z")] {
            assert_eq!(places(format, &trees, &homes, bound, today), []);
        }
    }
    assert_eq!(of_claude(&[], &["/c"]), []);
    assert_eq!(of_claude(&["w", ""], &["/c"]), []);
    assert_eq!(of_claude(&["/w"], &[]), []);
    assert_eq!(
        places(Format::CodexJsonl, &trees, &[], Bound::All, today),
        []
    );
}

// REQ-CAPTURE-007: whatever the names of the directories are, the file of a session that began in a worktree, or anywhere below one,
// is at one of the places. The function for the file of a known session says where it is.
#[test]
fn a_session_of_a_directory_below_is_always_found() {
    check(3000, 40, |rng, size| {
        let part = |rng: &mut support::Rng| {
            let length = 1 + rng.below(size);
            let signs = ['a', 'Z', '0', '-', '.', '_', ' ', 'é', '日', '\u{1f600}'];
            (0..length).map(|_| *rng.pick(&signs)).collect::<String>()
        };
        let path = |rng: &mut support::Rng, most| {
            (0..rng.below(most))
                .map(|_| format!("/{}", part(rng)))
                .collect::<String>()
        };
        let worktree = path(rng, 8);
        let below = worktree.clone() + &path(rng, 4);
        let [worktree, below] = [worktree, below].map(|path| match path.as_str() {
            "" => "/".to_string(),
            _ => path,
        });
        let found = of_claude(&[&worktree], &["/c"]);
        let file = claude_transcripts("s", &below, "/c").remove(0);
        let directory = match &file.names[0] {
            Name::Exact(name) => name.clone(),
            // The rest is a hash.
            Name::Pattern { prefix, .. } => prefix.clone() + "-h4sh",
            other => {
                return Err(if matches!(other, Name::Digits(_)) {
                    "digits"
                } else {
                    "around"
                });
            }
        };
        ensure(
            has(&found, &format!("/c/projects/{directory}/s.jsonl")),
            "the file is at none of the places",
        )
    });
}
