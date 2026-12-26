//! The log of a session: the filter by kind and the pages.

use std::ops::Range;

use register_adapters::{Kind, Tool};
use register_render::Kinds;

use super::support::{Rng, expected_facts, hostile_case, visible};
use super::*;

fn mixed(count: usize) -> Case {
    let kinds = [Kind::Prompt, Kind::Tool, Kind::Response, Kind::Tool];
    let entries = kinds.into_iter().cycle().take(count).map(entry);
    case(Some(entries.collect()))
}

// REQ-SERVE-001: the entries are those of `transcript --format html`, byte for byte, as long as none is over 1 MiB and all
// fit on one page. Those here are far smaller; `bounds` has the others.
#[test]
fn a_page_has_the_entries_of_the_transcript() {
    let mut compared = 0;
    for seed in 0..300 {
        let case = hostile_case(&mut Rng::new(seed), 8);
        let all = case.html(Kinds::ALL);
        assert_eq!(articles(&session(&case, "")), articles(&all), "{seed}");
        compared += articles(&all).len();
    }
    assert!(compared > 100_000, "{compared}");
}

// REQ-SERVE-001: the metadata block has the facts of the transcript page, with links to the commits, and the snapshots.
#[test]
fn a_page_has_the_metadata_block() {
    let case = case(Some(vec![entry(Kind::Prompt)]));
    let page = session(&case, "");
    let block = between(&page, "</h1>\n<dl>\n", "</dl>\n</header>");
    let names: Vec<&str> = block
        .split("<dt>")
        .skip(1)
        .map(|rest| rest.split_once("</dt>").unwrap().0)
        .collect();
    let mut expected: Vec<&str> = expected_facts(&case)
        .iter()
        .map(|(name, _)| *name)
        .collect();
    expected.retain(|name| *name != "Transcript");
    expected.extend(["Transcript", "Snapshot"]);
    assert_eq!(names, expected);
    assert!(block.contains("<div><dt>Transcript</dt><dd>here</dd></div>"));
    let snapshot = case.manifest.snapshot_id().as_str();
    assert!(block.contains(&format!(
        "<dt>Snapshot</dt><dd><ul><li><code dir=\"auto\">{snapshot}</code></li></ul></dd>"
    )));
    for commit in &case.links {
        let id = commit.as_str();
        let link = format!(
            "<li><a href=\"../../view/commit/{id}\"><code dir=\"auto\">{id}</code></a></li>"
        );
        assert!(block.contains(&link), "{block}");
    }
    assert!(page.contains("<title>A title</title>"));
    assert!(page.contains("<h1><bdi>A title</bdi></h1>"));
    assert!(!page.contains("--fetch"));
}

// REQ-SERVE-001: each set of kinds shows its entries under the numbers that they have in the whole transcript, and the
// form keeps the choice.
#[test]
fn the_kinds_that_were_asked_for_are_shown() {
    // The words of the query are those of the transcript.
    for kind in [Kind::Prompt, Kind::Tool, Kind::Response].map(Kind::as_str) {
        let view = View::parse(&format!("kind={kind}")).unwrap();
        assert_eq!(view.kinds(), [kind]);
    }
    let case = mixed(8);
    let sets = [
        ("", vec![1, 2, 3, 4, 5, 6, 7, 8], None),
        ("kind=prompt", vec![1, 5], Some("Only prompts are shown.")),
        (
            "kind=tool",
            vec![2, 4, 6, 8],
            Some("Only tool calls are shown."),
        ),
        (
            "kind=response",
            vec![3, 7],
            Some("Only responses are shown."),
        ),
        (
            "kind=response&kind=prompt",
            vec![1, 3, 5, 7],
            Some("Only prompts and responses are shown."),
        ),
        (
            "kind=response&kind=prompt&kind=tool",
            vec![1, 2, 3, 4, 5, 6, 7, 8],
            None,
        ),
    ];
    for (query, expected, note) in sets {
        let page = session(&case, query);
        assert_eq!(numbers(&page), expected, "{query}");
        assert_eq!(
            page.contains(" The facts above are those of the whole session.</p>"),
            note.is_some()
        );
        assert!(note.is_none_or(|note| page.contains(&format!("<p>{note} The"))));
        for (kind, name) in [
            ("prompt", "Prompts"),
            ("tool", "Tool calls"),
            ("response", "Responses"),
        ] {
            let is_shown = !query.contains("kind") || query.contains(kind);
            let checked = if is_shown { " checked" } else { "" };
            let wanted = format!(
                "<label><input type=\"checkbox\" name=\"kind\" value=\"{kind}\"{checked}> {name}</label>\n"
            );
            assert!(page.contains(&wanted), "{query}: {wanted}");
        }
        assert!(page.contains(&format!("<form action=\"{}#match\">", address(&case))));
        assert!(!page.contains("class=\"matches\"") && !page.contains("<nav class=\"pages\">"));
    }
}

// REQ-SERVE-001
#[test]
fn a_log_without_entries_says_so() {
    let nothing = "<p>No entries to show.</p>\n";
    for (case, query) in [
        (case(Some(Vec::new())), ""),
        (case(Some(vec![entry(Kind::Prompt)])), "kind=tool"),
    ] {
        let page = session(&case, query);
        assert_eq!(page.matches(nothing).count(), 1);
        assert_eq!(numbers(&page), [0; 0]);
        let found = session(&case, &format!("{query}&find=x&at=3&page=2"));
        assert!(found.contains(nothing));
        assert!(found.contains("<p class=\"matches\">no match</p>"));
    }
    assert!(!session(&mixed(1), "").contains(nothing));
}

/// The navigation of pages, which stands above and below the entries.
fn navigation(page: &str) -> Option<String> {
    let parts: Vec<&str> = page
        .split("<nav class=\"pages\">\n")
        .skip(1)
        .map(|rest| rest.split_once("</nav>").unwrap().0)
        .collect();
    match parts.as_slice() {
        [] => None,
        [above, below] => {
            assert_eq!(above, below);
            Some(above.to_string())
        }
        _ => panic!("{} navigations", parts.len()),
    }
}

/// The number of a page and how many there are, if there is more than one.
type Place = Option<(usize, usize)>;

// REQ-SERVE-001: 200 entries a page.
#[test]
fn a_long_log_has_pages() {
    let cases: [(usize, &str, Range<usize>, Place); 13] = [
        (1, "", 0..1, None),
        (200, "", 0..200, None),
        (200, "page=2", 0..200, None),
        (201, "", 0..200, Some((1, 2))),
        (201, "page=1", 0..200, Some((1, 2))),
        (201, "page=2", 200..201, Some((2, 2))),
        (400, "page=2", 200..400, Some((2, 2))),
        (401, "page=2", 200..400, Some((2, 3))),
        (401, "page=3", 400..401, Some((3, 3))),
        // The log became shorter, or somebody typed the number.
        (401, "page=4", 400..401, Some((3, 3))),
        (401, "page=18446744073709551615", 400..401, Some((3, 3))),
        // Without a search there is no match to choose.
        (401, "at=300", 0..200, Some((1, 3))),
        (1401, "page=6", 1000..1200, Some((6, 8))),
    ];
    for (count, query, shown, place) in cases {
        let case = mixed(count);
        let page = session(&case, query);
        let expected: Vec<usize> = shown.clone().map(|at| at + 1).collect();
        assert_eq!(numbers(&page), expected, "{count} {query}");
        let expected = place.map(|(number, of)| {
            let link = |number: usize, words: &str| {
                format!("<a href=\"{}?page={number}\">{words}</a>\n", address(&case))
            };
            let grouped = |number| super::support::grouped(number as u64);
            let mut nav = String::new();
            if number > 1 {
                nav += &link(number - 1, "Page before");
            }
            nav += &format!(
                "<span>Page {number} of {of}: entries {} to {} of {}</span>\n",
                grouped(shown.start + 1),
                grouped(shown.end),
                grouped(count)
            );
            if number < of {
                nav += &link(number + 1, "Page after");
            }
            nav
        });
        assert_eq!(navigation(&page), expected, "{count} {query}");
    }
}

// REQ-SERVE-001: the pages are those of the entries that the kinds leave, and the links keep the kinds.
#[test]
fn the_kinds_make_the_pages() {
    let case = mixed(1000);
    let page = session(&case, "kind=tool&page=3");
    let expected: Vec<usize> = (0..100).map(|at| 802 + 2 * at).collect();
    assert_eq!(numbers(&page), expected);
    let nav = navigation(&page).unwrap();
    assert!(nav.contains("Page 3 of 3: entries 401 to 500 of 500"));
    assert!(nav.contains(&format!("{}?kind=tool&amp;page=2\"", address(&case))));
}

// REQ-SERVE-001, REQ-NFR-008: the title and the key stand where they are text.
#[test]
fn a_hostile_title_is_text() {
    let title = "</title><script>\"&\u{202e}";
    let mut one = case(None);
    one.manifest = Manifest::new(one.manifest.body().clone(), Some(title.to_string())).unwrap();
    let events = events(&session(&one, ""));
    let shown = format!("text {}", visible(title));
    assert_eq!(events.iter().filter(|event| **event == shown).count(), 2);
}

// REQ-SERVE-001: what a tool call has is there, folded.
#[test]
fn a_tool_call_is_folded() {
    let mut call = entry(Kind::Tool);
    call.tool = Some(Tool {
        name: Some("Bash".to_string()),
        args: Some(super::support::parse_json(r#"{"command":"ls"}"#)),
        summary: None,
        result: Some("a file".to_string()),
        status: register_adapters::Status::Success,
    });
    let case = case(Some(vec![call]));
    let page = session(&case, "");
    assert_eq!(page.matches("<details><summary>").count(), 2);
    // Only the part that has a match is open.
    let page = session(&case, "find=LS");
    assert!(page.contains("<details open><summary>Arguments</summary>\n<pre dir=\"auto\">\n{\"command\":\"<mark class=\"active\" id=\"match\">ls</mark>\"}</pre>"));
    assert!(page.contains("<details><summary>Result</summary>\n<pre dir=\"auto\">\na file</pre>"));
}
