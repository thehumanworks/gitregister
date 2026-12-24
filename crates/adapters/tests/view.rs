//! The AgentSession v1 view for entries as a reader with its own IDs gives them, and how it is written.

mod support;

use std::cell::Cell;
use std::fmt::{self, Write};
use std::iter::{Empty, repeat_n};
use std::rc::Rc;

use register_adapters::{
    Entry, Format, Kind, Limits, Links, Moment, Status, Tool, facts, write_filtered_view,
    write_view,
};
use register_core::ids::CommitId;
use register_core::json::{Json, write};
use register_core::record::Manifest;
use support::{HEADER, Rng, check, difference, ensure, links, manifest, parse_json};

fn some_manifest() -> Manifest {
    manifest(&facts(Format::GenericJsonl, HEADER.as_bytes(), Limits::TRANSCRIPT).unwrap())
}

fn entry(kind: Kind) -> Entry {
    Entry {
        line: 7,
        id: None,
        kind,
        at: None,
        end: None,
        text: None,
        tool: None,
        files: Vec::new(),
        shell: false,
        cwd: None,
        tokens: None,
    }
}

fn view_of(entries: Vec<Entry>) -> Json {
    let mut out = String::new();
    write_view(
        &some_manifest(),
        &links(),
        Some(entries.into_iter()),
        &mut out,
    )
    .unwrap();
    parse_json(&out)
}

// REQ-CAPTURE-006: the `transcript` of GitLab's own fixture (docs/research/gitlab-gitregister.md section 7).
#[test]
fn the_entries_of_the_contract_fixture_come_out_as_they_are_there() {
    let expected = parse_json(
        r#"[
    {
      "id": "64c12d0f-4612-4099-9024-6b1f6219670a",
      "kind": "prompt",
      "at": "2026-09-29T17:38:18.655Z",
      "actor": null,
      "text": "Pick up issue #1 and open a merge request.",
      "tool": null,
      "subType": null
    },
    {
      "id": "1a8b7a71-0f43-4e6b-9d0e-2b6a3a2b0c11",
      "kind": "tool",
      "at": "2026-09-29T17:38:23.100Z",
      "actor": null,
      "text": "",
      "tool": {
        "name": "Bash",
        "args": { "command": "glab issue view 1" },
        "summary": "glab issue view 1",
        "result": "title: Add a \"Clear completed\" action",
        "status": "success"
      },
      "subType": null
    },
    {
      "id": "d7c0f3c2-6f58-4c2a-8f7a-0a7c1b9d2e33",
      "kind": "response",
      "at": "2026-09-29T17:39:12.000Z",
      "actor": null,
      "text": "Merge request opened.",
      "tool": null,
      "subType": null
    }
  ]"#,
    );
    let some = |text: &str| Some(text.to_string());
    let entries = vec![
        Entry {
            id: some("64c12d0f-4612-4099-9024-6b1f6219670a"),
            at: Moment::parse("2026-09-29T17:38:18.655Z"),
            text: some("Pick up issue #1 and open a merge request."),
            ..entry(Kind::Prompt)
        },
        Entry {
            id: some("1a8b7a71-0f43-4e6b-9d0e-2b6a3a2b0c11"),
            at: Moment::parse("2026-09-29T17:38:23.100Z"),
            tool: Some(Tool {
                name: some("Bash"),
                args: Some(parse_json(r#"{"command":"glab issue view 1"}"#)),
                summary: some("glab issue view 1"),
                result: some("title: Add a \"Clear completed\" action"),
                status: Status::Success,
            }),
            ..entry(Kind::Tool)
        },
        Entry {
            id: some("d7c0f3c2-6f58-4c2a-8f7a-0a7c1b9d2e33"),
            at: Moment::parse("2026-09-29T17:39:12.000Z"),
            text: some("Merge request opened."),
            ..entry(Kind::Response)
        },
    ];
    let view = view_of(entries);
    assert_eq!(difference(view.get("transcript").unwrap(), &expected), None);
    // From the first entry to the last. The sample says 55059, because its session starts 705 ms before its first
    // entry and ends 1009 ms after its last.
    assert_eq!(active_of(&view), Some(53_345));
}

fn active_of(view: &Json) -> Option<u64> {
    view.get("metrics")?.get("activeDurationMs")?.as_u64()
}

/// The seconds of an entry's `at` and `end`.
type Span = (Option<u64>, Option<u64>);

/// The active time of entries with these seconds as `at` and `end`.
fn active(times: &[Span]) -> Option<u64> {
    let entries = times.iter().map(|(at, end)| Entry {
        at: at.and_then(Moment::from_seconds),
        end: end.and_then(Moment::from_seconds),
        ..entry(Kind::Tool)
    });
    active_of(&view_of(entries.collect()))
}

// REQ-CAPTURE-006
#[test]
fn the_active_time_is_that_of_the_spans_and_the_short_gaps() {
    let span = |at, end| (Some(at), Some(end));
    let point = |at| (Some(at), None);
    let (end_only, untimed) = (|end| (None, Some(end)), (None, None));
    let cases: &[(&str, &[Span], Option<u64>)] = &[
        ("nothing", &[], None),
        ("no time", &[untimed, untimed], None),
        ("one entry", &[point(1000)], Some(0)),
        ("one entry with an end only", &[end_only(1000)], Some(0)),
        ("one call", &[span(1000, 1007)], Some(7)),
        ("one long call", &[span(1000, 1301)], Some(301)),
        ("a gap of 300", &[point(1000), point(1300)], Some(300)),
        ("a gap of 301", &[point(1000), point(1301)], Some(0)),
        (
            "a gap after a call",
            &[span(1000, 1100), point(1400)],
            Some(400),
        ),
        (
            "a pause and a call",
            &[point(1000), span(1400, 1410)],
            Some(10),
        ),
        (
            "the same call twice",
            &[span(1000, 1010), span(1000, 1010)],
            Some(10),
        ),
        (
            "overlapping calls",
            &[span(1000, 1010), span(1005, 1020)],
            Some(20),
        ),
        (
            "a call that starts first and ends last",
            &[span(1005, 1010), span(1000, 1020)],
            Some(15),
        ),
        (
            "an entry inside an earlier call",
            &[span(1000, 1020), point(1005), point(1021)],
            Some(21),
        ),
        (
            "a call inside an earlier call",
            &[span(1000, 1020), span(1005, 1010), point(1021)],
            Some(21),
        ),
        (
            "times that go backwards",
            &[point(1000), point(900), point(950), point(1001)],
            Some(1),
        ),
        ("an end only", &[point(1000), end_only(1005)], Some(5)),
        (
            "an end before the start",
            &[point(1000), span(1010, 1004), point(1011)],
            Some(11),
        ),
        (
            "an end before the start, last",
            &[point(1000), span(1010, 1004)],
            Some(10),
        ),
        (
            "an entry without a time between two",
            &[point(1000), untimed, point(1010)],
            Some(10),
        ),
    ];
    for (name, times, seconds) in cases {
        assert_eq!(active(times), seconds.map(|s| s * 1000), "{name}");
    }
}

// REQ-CAPTURE-006
#[test]
fn the_active_time_is_at_most_the_time_from_first_to_last() {
    check(3_000, 12, |rng, size| {
        let time = |rng: &mut Rng| {
            let time = 1000 + rng.below(1500) as u64;
            (!rng.one_in(5)).then_some(time)
        };
        let times: Vec<_> = (0..size).map(|_| (time(rng), time(rng))).collect();
        let sum = active(&times);
        let mut all: Vec<u64> = times
            .iter()
            .flat_map(|(at, end)| [*at, *end])
            .flatten()
            .collect();
        all.sort();
        let whole = all
            .last()
            .zip(all.first())
            .map(|(last, first)| (last - first) * 1000);
        ensure(sum.is_some() == whole.is_some(), "null without a time only")?;
        ensure(sum <= whole, "more than the whole time")?;

        // Of the same moments in order, all of the time counts when none is over 300 seconds after the last.
        let in_order: Vec<_> = all.iter().map(|&at| (Some(at), None)).collect();
        let is_steady = all.windows(2).all(|two| two[1] - two[0] <= 300);
        ensure(
            (active(&in_order) == whole) == is_steady,
            "the time in order",
        )?;

        // What happened during another entry, and what has no time, adds nothing.
        let mut more = Vec::new();
        for entry in &times {
            more.extend([*entry, *entry, (None, None)]);
        }
        ensure(active(&more) == sum, "a repeated entry counts twice")
    });
}

// REQ-CAPTURE-006
#[test]
fn a_commit_is_linked_once_and_in_the_order_of_the_ids() {
    let ids = [
        "b".repeat(40),
        "a".repeat(64),
        "0".repeat(40),
        "a".repeat(40),
    ];
    let commit = |index: usize| CommitId::new(&ids[index]).unwrap();
    let mut out = String::new();
    let passed = [0, 1, 0, 2, 3, 2, 1].map(commit);
    write_view(&some_manifest(), &passed, None::<Empty<Entry>>, &mut out).unwrap();
    let view = parse_json(&out);
    let links = view.get("links").and_then(Json::as_array).unwrap();
    let refs: Vec<_> = links
        .iter()
        .map(|link| link.get("ref").unwrap().as_str())
        .collect();
    assert_eq!(
        refs,
        [2, 3, 1, 0].map(|index: usize| Some(ids[index].as_str()))
    );
}

// REQ-CAPTURE-006
#[test]
fn each_status_has_its_word() {
    for (word, status) in [
        ("pending", Status::Pending),
        ("success", Status::Success),
        ("failure", Status::Failure),
        ("cancelled", Status::Cancelled),
        ("unknown", Status::Unknown),
    ] {
        assert_eq!(status.as_str(), word);
        assert_eq!(Status::parse(word), status);
    }
    assert_eq!(Status::parse("done"), Status::Unknown);
}

// REQ-CAPTURE-006
#[test]
fn a_view_without_links_or_entries_has_empty_lists() {
    let mut out = String::new();
    write_view(&some_manifest(), &[], Some(std::iter::empty()), &mut out).unwrap();
    let view = parse_json(&out);
    let empty = Json::Array(Vec::new());
    assert!(view.get("links") == Some(&empty) && view.get("transcript") == Some(&empty));
    let access = write(view.get("access").unwrap());
    assert_eq!(
        access,
        r#"{"level":"full","reason":"local","transcriptAvailable":true,"redacted":[]}"#
    );
}

// REQ-QUERY-005, REQ-NFR-007, FORMATS section 8: links that were not read, or not all, are said to be missing. Nothing else in
// the view changes, and a view with the links is the one that `write_view` gives.
#[test]
fn links_that_were_not_read_are_named() {
    let entries = [entry(Kind::Prompt)];
    let view = |links: Links<'_>, is_local: bool| {
        let mut out = String::new();
        let entries = is_local.then(|| entries.iter().cloned());
        write_filtered_view(&some_manifest(), links, entries, |_| true, &mut out).unwrap();
        out
    };
    for (is_local, before, after) in [
        (true, "\"redacted\":[]", "\"redacted\":[\"links\"]"),
        (
            false,
            "\"redacted\":[\"transcript\"]",
            "\"redacted\":[\"transcript\",\"links\"]",
        ),
    ] {
        let none = view(Links::Whole(&[]), is_local);
        assert!(none.contains(before) && none.contains("\"links\":[],"));
        assert_eq!(view(Links::NotRead, is_local), none.replace(before, after));
        // Those of a list that may lack some are there, as they are in one that lacks none.
        let whole = view(Links::Whole(&links()), is_local);
        let part = view(Links::Part(&links()), is_local);
        assert!(whole.contains(before) && !whole.contains("\"links\":[],"));
        assert_eq!(part, whole.replace(before, after));
        let mut same = String::new();
        let all = is_local.then(|| entries.iter().cloned());
        write_view(&some_manifest(), &links(), all, &mut same).unwrap();
        assert_eq!(whole, same);
    }
}

// REQ-QUERY-005, ARCHITECTURE section 7.5: a filter changes which entries are in the view and nothing else.
#[test]
fn a_filter_leaves_every_number_alone() {
    let at = |seconds, kind| Entry {
        at: Moment::from_seconds(seconds),
        ..entry(kind)
    };
    let entries = [
        at(1000, Kind::Prompt),
        at(1010, Kind::Tool),
        at(1030, Kind::Response),
        at(1100, Kind::Prompt),
    ];
    let whole = view_of(entries.to_vec());
    assert_eq!(active_of(&whole), Some(100_000));
    for shown in [
        &[Kind::Prompt][..],
        &[Kind::Tool],
        &[Kind::Tool, Kind::Response],
        &[Kind::Prompt, Kind::Tool, Kind::Response],
        &[],
    ] {
        let mut out = String::new();
        let is_shown = |entry: &Entry| shown.contains(&entry.kind);
        let all = Some(entries.iter().cloned());
        write_filtered_view(
            &some_manifest(),
            Links::Whole(&links()),
            all,
            is_shown,
            &mut out,
        )
        .unwrap();
        let kept = entries.iter().filter(|entry| is_shown(entry));
        let kept = view_of(kept.cloned().collect());
        let Json::Object(members) = parse_json(&out) else {
            panic!("{out}");
        };
        for (name, value) in &members {
            let of = if name == "transcript" { &kept } else { &whole };
            assert!(of.get(name) == Some(value), "{name} of {shown:?}: {out}");
        }
    }
}

/// Gives entries and counts them.
#[derive(Clone)]
struct Source {
    left: usize,
    given: Rc<Cell<usize>>,
}

impl Iterator for Source {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        self.left = self.left.checked_sub(1)?;
        self.given.set(self.given.get() + 1);
        Some(entry(Kind::Prompt))
    }
}

/// Counts the entries written, and the most that had been read and not written.
struct Sink {
    given: Rc<Cell<usize>>,
    before: usize,
    written: usize,
    waiting: usize,
}

impl Write for Sink {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.written += text.matches(r#""kind":"prompt""#).count();
        let read = self.given.get().saturating_sub(self.before);
        self.waiting = self.waiting.max(read.saturating_sub(self.written));
        Ok(())
    }
}

// REQ-NFR-008: a transcript of a million lines is not held in memory as entries or as text.
#[test]
fn entries_are_written_one_by_one() {
    let given = Rc::new(Cell::new(0));
    let source = Source {
        left: 1000,
        given: Rc::clone(&given),
    };
    // The first pass adds up the active time, which stands before the transcript.
    let mut sink = Sink {
        given: Rc::clone(&given),
        before: 1000,
        written: 0,
        waiting: 0,
    };
    write_view(&some_manifest(), &[], Some(source), &mut sink).unwrap();
    assert_eq!((given.get(), sink.written), (2000, 1000));
    assert!(sink.waiting <= 1, "{} entries waited", sink.waiting);
}

/// Has room for a number of bytes.
struct Full(usize);

impl Write for Full {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.checked_sub(text.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}

#[test]
fn an_error_of_the_output_ends_the_writing() {
    let entries = || Some(repeat_n(entry(Kind::Tool), 2));
    let manifest = some_manifest();
    let mut whole = String::new();
    write_view(&manifest, &links(), entries(), &mut whole).unwrap();
    for room in 0..whole.len() {
        assert!(write_view(&manifest, &links(), entries(), &mut Full(room)).is_err());
    }
    assert!(write_view(&manifest, &links(), entries(), &mut Full(whole.len())).is_ok());
}
