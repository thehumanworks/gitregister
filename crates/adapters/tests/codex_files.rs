//! Where the rollout file of a Codex thread lies, by the ID of the thread.

use register_adapters::{Candidate, Moment, Name, codex_transcripts};

fn exact(name: &str) -> Name {
    Name::Exact(name.to_string())
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}

/// The candidates in `sessions` below `home`: for the first file of a thread in each of the directories `first`, and for the
/// files that go on with it in each of `later`, each as it is written and as it is compressed.
fn lying(home: &str, first: &[[Name; 3]], later: &[[Name; 3]], id: &str) -> Vec<Candidate> {
    let candidate = |day: &[Name; 3], file: Name| Candidate {
        directory: format!("{home}/sessions"),
        names: day.iter().cloned().chain([file]).collect(),
    };
    let mut expected = Vec::new();
    for day in first {
        for end in [".jsonl", ".jsonl.zst"] {
            let file = pattern("rollout-", &format!("-{id}{end}"));
            expected.push(candidate(day, file));
        }
    }
    for day in later {
        for end in [".jsonl", ".jsonl.zst"] {
            let file = Name::Around {
                prefix: "rollout-".to_string(),
                middle: format!("-{id}_"),
                suffix: end.to_string(),
            };
            expected.push(candidate(day, file));
        }
    }
    expected
}

fn time(text: &str) -> Moment {
    Moment::parse(text).unwrap()
}

fn on([year, month, day]: [&str; 3]) -> [Name; 3] {
    [exact(year), exact(month), exact(day)]
}

// REQ-CAPTURE-002: the ID of a thread says when it began, and its file lies in the directory of that day.
#[test]
fn a_thread_lies_in_the_directory_of_the_day_it_began() {
    // The first 48 bits are milliseconds since 1970: 2026-11-03T08:00:00Z, and the ends of a year.
    for (id, days) in [
        (
            "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e",
            [
                ["2026", "11", "03"],
                ["2026", "11", "04"],
                ["2026", "11", "02"],
            ],
        ),
        (
            "01A1A06C-1400-7C2B-9D3E-4F5A6B7C8D9E",
            [
                ["2026", "11", "03"],
                ["2026", "11", "04"],
                ["2026", "11", "02"],
            ],
        ),
        (
            "019b76da-a7ff-7000-8000-000000000000",
            [
                ["2025", "12", "31"],
                ["2026", "01", "01"],
                ["2025", "12", "30"],
            ],
        ),
        (
            "019b76da-a800-7000-8000-000000000000",
            [
                ["2026", "01", "01"],
                ["2026", "01", "02"],
                ["2025", "12", "31"],
            ],
        ),
    ] {
        let today = days[0];
        let days = days.map(on);
        // On the day it began. The days of the later files stand in order.
        let later = [2, 0, 1].map(|index: usize| days[index].clone());
        let expected = lying("/home/me/.codex", &days, &later, id);
        let [year, month, day] = today;
        let today = time(&format!("{year}-{month}-{day}T23:59:59Z"));
        for home in ["/home/me/.codex", "/home/me/.codex/"] {
            assert_eq!(codex_transcripts(id, home, today), expected, "{id}");
        }
    }
    // On the first day of all there is none before it, and none after the last.
    let first = "00000000-0000-7000-8000-000000000000";
    let days = [["1970", "01", "01"], ["1970", "01", "02"]].map(on);
    let expected = lying("/c", &days, &days, first);
    let today = time("1970-01-01T00:00:00Z");
    assert_eq!(codex_transcripts(first, "/c", today), expected);
    // 9999-12-31T00:00:00Z.
    let last = "e677ccf9-8000-7000-8000-000000000000";
    let days = [["9999", "12", "31"], ["9999", "12", "30"]].map(on);
    let expected = lying("/c", &days, &[days[1].clone(), days[0].clone()], last);
    let today = time("9999-12-31T23:59:59Z");
    assert_eq!(codex_transcripts(last, "/c", today), expected);
}

// REQ-CAPTURE-002: a thread that is taken up later goes on in a file of that day, at most the day after today in the time
// zone of the machine.
#[test]
fn a_later_file_lies_between_the_day_before_the_thread_and_the_day_after_today() {
    let id = "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e";
    let later = |today: &str| -> Vec<[Name; 3]> {
        let candidates = codex_transcripts(id, "/c", time(today));
        let (first, later) = candidates.split_at(6);
        let days: Vec<[Name; 3]> = later
            .iter()
            .step_by(2)
            .map(|candidate| std::array::from_fn(|index| candidate.names[index].clone()))
            .collect();
        let firsts = [
            ["2026", "11", "03"],
            ["2026", "11", "04"],
            ["2026", "11", "02"],
        ];
        assert_eq!(
            [first, later].concat(),
            lying("/c", &firsts.map(on), &days, id)
        );
        days
    };
    let november = |days: &[&str]| -> Vec<[Name; 3]> {
        let days = days.iter();
        days.map(|day| on(["2026", "11", day])).collect()
    };
    for (today, expected) in [
        (
            "2026-11-06T00:00:00Z",
            &["02", "03", "04", "05", "06", "07"][..],
        ),
        (
            "2026-11-06T23:59:59Z",
            &["02", "03", "04", "05", "06", "07"],
        ),
        ("2026-11-03T08:00:00Z", &["02", "03", "04"]),
        // A clock that is behind.
        ("2026-11-02T08:00:00Z", &["02", "03"]),
        ("2026-11-01T08:00:00Z", &["02"]),
        ("2026-10-31T08:00:00Z", &[]),
        ("1970-01-01T00:00:00Z", &[]),
    ] {
        assert_eq!(later(today), november(expected), "{today}");
    }
    let over_the_year = later("2027-01-01T12:00:00Z");
    assert_eq!(over_the_year.len(), 29 + 31 + 2);
    assert_eq!(over_the_year.last(), Some(&on(["2027", "01", "02"])));
    // An ID can state any time, so there is a limit. The last days stay: a thread that goes on now is there.
    let limited = later("2099-01-01T12:00:00Z");
    assert_eq!(limited.len(), 1000);
    assert_eq!(limited.last(), Some(&on(["2099", "01", "02"])));
    // 1,000 days with the first and the last: 2026-11-02 to 2029-07-28.
    let whole = later("2029-07-27T12:00:00Z");
    assert_eq!((whole.len(), &whole[0]), (1000, &november(&["02"])[0]));
    let short = later("2029-07-28T12:00:00Z");
    assert_eq!((short.len(), &short[0]), (1000, &november(&["03"])[0]));
}

// REQ-CAPTURE-002: another ID does not say when, so the file can lie on any day.
#[test]
fn an_id_without_a_time_can_lie_on_any_day() {
    let any = pattern("", "");
    for id in [
        "t",
        "01a1a06c-1400-4c2b-9d3e-4f5a6b7c8d9e",
        "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9",
        "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e0",
        "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9g",
        "01a1a06c.1400-7c2b-9d3e-4f5a6b7c8d9e",
        "01a1a06c14007c2b9d3e4f5a6b7c8d9e0000",
        // After the year 9999.
        "ffffffff-ffff-7000-8000-000000000000",
    ] {
        let days = [[(); 3].map(|()| any.clone())];
        let expected = lying("/c", &days, &days, id);
        let today = time("2026-11-03T08:00:00Z");
        assert_eq!(codex_transcripts(id, "/c", today), expected, "{id}");
    }
}

// REQ-CAPTURE-002: an ID comes from the environment of a process, so it may be anything.
#[test]
fn an_id_that_is_none_gives_nothing() {
    let long = "x".repeat(129);
    let today = time("2026-11-03T08:00:00Z");
    for id in ["", "a/b", "../../etc/passwd", "a b", "é", &long] {
        assert_eq!(codex_transcripts(id, "/c", today), [], "{id}");
    }
    assert_eq!(codex_transcripts(&long[1..], "/c", today).len(), 4);
}

// REQ-CAPTURE-002: a file fits exactly one kind of place, which says whether it is compressed and whether it goes on with the
// thread. The IDs of the files that go on are those that the program gives such a file.
#[test]
fn the_name_of_a_file_fits_one_kind_of_place() {
    let id = "01a1a06c-1400-7c2b-9d3e-4f5a6b7c8d9e";
    let other = "01a1a0d9-f100-7e33-9b44-2c3d4e5f6071";
    let today = time("2026-11-02T00:00:00Z");
    let candidates = codex_transcripts(id, "/c", today);
    assert_eq!(candidates.len(), 10);
    let first = format!("rollout-2026-11-03T08-00-00-{id}");
    let next = format!("rollout-2026-11-05T09-00-00-{id}_{other}");
    for (file, expected) in [
        (format!("{first}.jsonl"), &[0, 2, 4][..]),
        (format!("{first}.jsonl.zst"), &[1, 3, 5]),
        (format!("{next}.jsonl"), &[6, 8]),
        (format!("{next}.jsonl.zst"), &[7, 9]),
        (format!("{first}.json"), &[]),
        (format!("{next}.jsonl.gz"), &[]),
        // Another thread, and one that this one is the second ID of.
        (format!("rollout-2026-11-03T08-00-00-{other}.jsonl"), &[]),
        (
            format!("rollout-2026-11-03T08-00-00-{other}_{id}.jsonl"),
            &[],
        ),
    ] {
        let fits = |(index, candidate): (usize, &Candidate)| {
            let fits = candidate.names.last().unwrap().matches(&file);
            fits.then_some(index)
        };
        let fitting: Vec<usize> = candidates.iter().enumerate().filter_map(fits).collect();
        assert_eq!(fitting, expected, "{file}");
    }
}

#[test]
fn a_name_around_a_middle_has_its_three_parts_one_after_the_other() {
    let name = Name::Around {
        prefix: "ab".to_string(),
        middle: "bc".to_string(),
        suffix: "cd".to_string(),
    };
    for (text, expected) in [
        ("abbccd", true),
        ("ab-bc-cd", true),
        ("abbcbccd", true),
        ("abccd", false),
        ("abbcd", false),
        ("abcd", false),
        ("bbccd", false),
        ("abbcc", false),
        ("ab-cd", false),
        ("", false),
    ] {
        assert_eq!(name.matches(text), expected, "{text}");
    }
}
