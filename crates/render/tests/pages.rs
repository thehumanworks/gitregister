//! The pages of the fixtures of `adapters`, byte for byte, and the facts of the AgentSession view in both formats.

mod support;

use std::collections::BTreeSet;
use std::fs;
use std::path::{Path, PathBuf};

use register_adapters::{Entry, Format, Kind, Limits, Moment, entries, facts};
use register_core::json::{Json, write};
use register_core::record::Manifest;
use register_render::Kinds;
use support::{
    Case, EVERYTHING, Known, Rng, adapters, grouped, hostile_case, html_events, kind_word, length,
    markdown_events, readable_time,
};

const GENERIC: Format = Format::GenericJsonl;

fn transcripts() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../adapters/tests/fixtures/generic")
}

/// The fixtures that have a view, and so a page.
fn names() -> BTreeSet<String> {
    let files = fs::read_dir(transcripts()).unwrap();
    let names = files.filter_map(|file| {
        let name = file.unwrap().file_name().into_string().unwrap();
        Some(name.strip_suffix(".view.json")?.to_string())
    });
    names.collect()
}

fn fixture(name: &str) -> Case {
    let bytes = fs::read(transcripts().join(format!("{name}.jsonl"))).unwrap();
    let facts = facts(GENERIC, &bytes, Limits::TRANSCRIPT).unwrap();
    let entries = entries(GENERIC, &bytes, Limits::TRANSCRIPT).unwrap();
    Case {
        manifest: adapters::manifest(&facts),
        links: adapters::links(),
        known: Known::Whole,
        entries: Some(entries.collect()),
    }
}

/// Compares a page with its file. One that differs is written to the target directory, to be read and copied.
fn is_same(name: &str, page: &str) -> bool {
    let expected = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("tests/pages")
        .join(name);
    if fs::read_to_string(expected).is_ok_and(|expected| expected == page) {
        return true;
    }
    let got = Path::new(env!("CARGO_TARGET_TMPDIR")).join(name);
    fs::write(&got, page).unwrap();
    println!("tests/pages/{name} differs from {}", got.display());
    false
}

// REQ-QUERY-005
#[test]
fn each_fixture_has_its_pages() {
    let mut summary = fixture("example");
    summary.entries = None;
    let mut pages = vec![("example.summary".to_string(), summary)];
    pages.extend(
        names()
            .into_iter()
            .map(|name| (name.clone(), fixture(&name))),
    );
    assert_eq!(pages.len(), 14);
    let mut is_every_page_same = true;
    for (name, case) in &pages {
        is_every_page_same &= is_same(&format!("{name}.md"), &case.markdown(EVERYTHING));
        is_every_page_same &= is_same(&format!("{name}.html"), &case.html(Kinds::ALL));
    }
    assert!(
        is_every_page_same,
        "see the output for the pages that differ"
    );
    // No file is left over.
    assert_eq!(
        fs::read_dir(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/pages"))
            .unwrap()
            .count(),
        2 * pages.len() + 1
    );
}

/// Places in a view, each with the words that the pages have for it.
type Leaves = Vec<(String, String)>;

/// Every value of the view that says something: those of the session, and those of each entry.
fn said_by_view(view: &Json) -> (Leaves, Vec<Leaves>) {
    let mut top = Vec::new();
    for (key, value) in view.as_object().unwrap() {
        match key.as_str() {
            // Says which contract the JSON follows, and which program wrote it.
            "contractVersion" => assert_eq!(value.as_u64(), Some(1)),
            "status" => assert_eq!(value.as_str(), Some("finished")),
            "links" => {
                for link in value.as_array().unwrap() {
                    let id = link.get("ref").unwrap().as_str().unwrap();
                    top.push((key.clone(), id.to_string()));
                }
            }
            "transcript" => {}
            "access" => {
                let words = match value.get("level").unwrap().as_str().unwrap() {
                    "full" => "included",
                    _ => "not available here, so this is a summary",
                };
                top.push((key.clone(), words.to_string()));
            }
            _ => leaves(key, value, &mut top),
        }
    }
    let entries = view.get("transcript").unwrap().as_array().unwrap().iter();
    let entries = entries.map(|entry| {
        let mut said = Vec::new();
        leaves("", entry, &mut said);
        said
    });
    (top, entries.collect())
}

fn leaves(place: &str, value: &Json, said: &mut Leaves) {
    if place.ends_with("args") {
        // Absent arguments are `null` in a view too.
        if *value != Json::Null {
            said.push((place.to_string(), write(value)));
        }
        return;
    }
    let words = match value {
        Json::Null => return,
        Json::Object(members) => {
            for (key, value) in members {
                leaves(&format!("{place}/{key}"), value, said);
            }
            return;
        }
        Json::Number(_) if place.ends_with("activeDurationMs") => length(value.as_u64().unwrap()),
        Json::Number(_) => grouped(value.as_u64().unwrap()),
        Json::String(text) if place.ends_with("/at") || place.ends_with("edAt") => {
            readable_time(text)
        }
        Json::String(text) if place == "/kind" => kind_word(text).to_string(),
        // An empty text of an entry is an absent one or an empty one.
        Json::String(text) if text.is_empty() => return,
        Json::String(text) if place == "origin/adapter" && text == "gitregister" => return,
        Json::String(text) => text.clone(),
        Json::Bool(_) | Json::Array(_) => panic!("{place} is not expected"),
    };
    said.push((place.to_string(), words));
}

/// Takes the events of a page apart: those before the first entry, and those of each entry.
fn sections(events: &[String], starts_entry: impl Fn(&str) -> bool) -> (String, Vec<String>) {
    let mut sections = vec![String::new()];
    for event in events {
        if starts_entry(event) {
            sections.push(String::new());
        }
        let last = sections.last_mut().unwrap();
        last.push_str(event);
        last.push('\n');
    }
    (sections.remove(0), sections)
}

// REQ-QUERY-005, REQ-CAPTURE-006: the pages show what the view shows, entry by entry.
#[test]
fn every_fact_of_the_view_is_in_both_pages() {
    let generated = (0..150).map(|seed| {
        let mut case = hostile_case(&mut Rng::new(seed), 6);
        make_plain(&mut case);
        case
    });
    let cases: Vec<Case> = names()
        .iter()
        .map(|name| fixture(name))
        .chain(generated)
        .collect();
    let html: Vec<String> = cases.iter().map(|case| case.html(Kinds::ALL)).collect();
    let html = html_events(&html);
    let mut facts = 0;
    for (case, html) in cases.iter().zip(&html) {
        let (top, entries) = said_by_view(&case.view());
        let markdown = markdown_events(&case.markdown(EVERYTHING));
        let markdown = sections(&markdown, |event| event == "start heading level=\"2\"");
        let html = sections(html, |event| event.starts_with("start article"));
        for (format, (facts_shown, entries_shown)) in [("Markdown", markdown), ("HTML", html)] {
            for (place, words) in &top {
                let digits = if format == "Markdown" && place == "links" {
                    12
                } else {
                    words.len()
                };
                assert!(
                    facts_shown.contains(&words[..digits]),
                    "{format}: no {place}"
                );
                facts += 1;
            }
            assert_eq!(entries_shown.len(), entries.len(), "{format}");
            for (shown, said) in entries_shown.iter().zip(&entries) {
                for (place, words) in said {
                    let words = support::visible(words);
                    assert!(shown.contains(&words), "{format}: no {place}");
                    facts += 1;
                }
            }
        }
    }
    assert!(facts > 5000, "only {facts} facts were compared");
}

/// Puts a text of its own in every place, so that one cannot stand for another.
fn make_plain(case: &mut Case) {
    let mut count = 0;
    let mut name = |text: &mut Option<String>| {
        count += 1;
        if text.is_some() {
            *text = Some(format!("text <{count}>"));
        }
    };
    let mut title = case.manifest.title().map(str::to_string);
    name(&mut title);
    case.manifest = Manifest::new(case.manifest.body().clone(), title).unwrap();
    for entry in case.entries.iter_mut().flatten() {
        name(&mut entry.id);
        name(&mut entry.text);
        if let Some(tool) = &mut entry.tool {
            name(&mut tool.name);
            name(&mut tool.summary);
            name(&mut tool.result);
            if let Some(args) = &mut tool.args {
                let mut text = Some(String::new());
                name(&mut text);
                *args = Json::Array(vec![Json::String(text.unwrap())]);
            }
        }
    }
}

// REQ-QUERY-005
#[test]
fn lengths_of_time_and_large_numbers_are_easy_to_read() {
    for (millis, words) in [
        (0, "0 s"),
        (999, "0.999 s"),
        (1000, "1 s"),
        (54_000, "54 s"),
        (60_000, "1 min"),
        (739_999, "12 min 19.999 s"),
        (3_600_000, "1 h"),
        (3_605_250, "1 h 5.250 s"),
        (10_925_000, "3 h 2 min 5 s"),
        (3_600_000 * 1_234_567, "1,234,567 h"),
    ] {
        // One tool call that takes this long.
        let start = 1000;
        let end = Moment::from_seconds(start + millis / 1000).unwrap();
        let end = format!(
            "{}.{:03}Z",
            end.to_rfc3339().trim_end_matches('Z'),
            millis % 1000
        );
        let mut case = support::case(Some(vec![Entry {
            at: Moment::from_seconds(start),
            end: Moment::parse(&end),
            ..support::entry(Kind::Tool)
        }]));
        let line = format!("- Active time: {words}\n");
        assert!(
            case.markdown(EVERYTHING).contains(&line),
            "{millis}: {words}"
        );
        case.entries = None;
        assert!(!case.markdown(EVERYTHING).contains("Active time"));
    }
}
