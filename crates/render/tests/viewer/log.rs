//! The log of a session: the filter by kind and the pages.

use std::ops::Range;

use register_adapters::{Format, Kind, Limits, Tool};
use register_core::ids::CommitId;
use register_core::record::derive_prompt;
use register_render::Kinds;

use super::support::{Rng, adapters, expected_facts, hostile_case, visible};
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

// REQ-SERVE-001: the reader puts the facts for navigation first. Technical identifiers stay available in the disclosure.
#[test]
fn a_page_has_the_metadata_block() {
    let case = case(Some(vec![entry(Kind::Prompt)]));
    let page = session(&case, "");
    let block = between(
        &page,
        "<div class=\"reader\">\n<header>\n",
        "</header>\n<main>",
    );
    let (summary, details) = block
        .split_once("<details><summary>Session details</summary>")
        .unwrap();
    assert!(details.ends_with("</details>\n"));
    assert!(summary.contains("<dt>Agent</dt>"));
    assert!(summary.contains("<dt>Steps</dt><dd><span>0 total</span><ul><li>0 prompts</li><li>0 tool calls</li><li>0 responses</li></ul></dd>"));
    assert!(!summary.contains("<dt>Elapsed</dt>"));
    assert!(!page.contains("Finished"));
    assert!(details.contains("<dt>Session key</dt><dd><code dir=\"auto\">a:s</code><span>For git register commands</span>"));
    assert!(details.contains(&format!(
        "<dt>Session ID</dt><dd><code dir=\"auto\">{}</code><span>For API lookups</span>",
        case.manifest.body().session().id().as_str()
    )));
    let mut names: Vec<&str> = block
        .split("<dt>")
        .skip(1)
        .map(|rest| rest.split_once("</dt>").unwrap().0)
        .collect();
    assert_eq!(
        names,
        [
            "Agent",
            "Steps",
            "Linked commits",
            "Ended",
            "Transcript",
            "Session key",
            "Session ID",
            "Snapshot",
        ]
    );
    let mut expected: Vec<&str> = expected_facts(&case)
        .iter()
        .map(|(name, _)| {
            if *name == "Session" {
                "Session key"
            } else {
                *name
            }
        })
        .collect();
    expected.retain(|name| *name != "Status");
    expected.push("Snapshot");
    names.sort_unstable();
    expected.sort_unstable();
    assert_eq!(names, expected);
    assert!(details.contains("<div><dt>Transcript</dt><dd>here</dd></div>"));
    let snapshot = case.manifest.snapshot_id().as_str();
    assert!(details.contains(&format!(
        "<dt>Snapshot</dt><dd><code dir=\"auto\">{snapshot}</code><span>Identifies this capture</span></dd>"
    )));
    for commit in &case.links {
        let id = commit.as_str();
        let link = format!(
            "<li><a href=\"../../view/commit/{id}\"><code dir=\"auto\">{}</code></a></li>",
            &id[..12]
        );
        assert!(summary.contains(&link), "{block}");
    }
    assert!(page.contains("<title>A title</title>"));
    assert!(page.contains("<h1><bdi>A title</bdi></h1>"));
    assert!(!page.contains("--fetch"));
}

// REQ-SERVE-001: elapsed time includes a pause, active time excludes it. Filters change neither measure nor the totals.
#[test]
fn a_filtered_reader_still_describes_the_whole_session() {
    let bytes = br#"{"gitregister":"transcript","v":1,"provider":"a","agent":"Agent-A","session":"s","model":"Model-A","client":"CLI","version":"4"}
{"kind":"prompt","at":30,"text":"Make it work"}
{"kind":"tool","at":60,"end":75}
{"kind":"response","at":420,"tokens":1234}"#;
    let facts = register_adapters::facts(Format::GenericJsonl, bytes, Limits::TRANSCRIPT).unwrap();
    let entries =
        register_adapters::entries(Format::GenericJsonl, bytes, Limits::TRANSCRIPT).unwrap();
    let mut case = case(Some(entries.collect()));
    case.manifest = adapters::manifest(&facts);
    for query in ["", "kind=prompt"] {
        let page = session(&case, query);
        let summary = between(&page, "<header>\n<dl>", "</dl>");
        let details = between(
            &page,
            "<details><summary>Session details</summary>",
            "</details>",
        );
        assert!(summary.contains("<dt>Elapsed</dt><dd>6 min 30 s</dd>"));
        assert!(summary.contains("<dt>Steps</dt><dd><span>3 total</span><ul><li>1 prompt</li><li>1 tool call</li><li>1 response</li></ul></dd>"));
        assert!(summary.contains("<dt>Model</dt><dd><code dir=\"auto\">Model-A</code>"));
        assert!(details.contains("<dt>Active time</dt><dd>45 s (excludes gaps over 5 min)</dd>"));
        assert!(details.contains("<dt>Tokens</dt><dd>1,234</dd>"));
        assert!(details.contains("<dt>Client</dt><dd><code dir=\"auto\">CLI</code>"));
        assert!(details.contains("<dt>Agent version</dt><dd><code dir=\"auto\">4</code>"));
        assert!(details.contains("1970-01-01 00:00:30 UTC"));
        assert!(details.contains("1970-01-01 00:07:00 UTC"));
    }
}

// REQ-SERVE-001, REQ-NFR-008: a missing title falls back to the opening prompt, escaped and bounded like a recorded title.
#[test]
fn a_prompt_can_name_the_reader() {
    let mut case = mixed(1);
    for title in [None, Some("\u{3000}".to_string())] {
        let body = case.manifest.body().clone();
        case.manifest = Manifest::with_prompt(body, title, derive_prompt("Read\n<a> & b")).unwrap();
        let page = session(&case, "");
        assert!(page.contains("<h1><bdi>Read &lt;a&gt; &amp; b</bdi></h1>"));
        assert!(page.contains("<title>Read &lt;a&gt; &amp; b</title>"));
    }
}

// REQ-SERVE-001: a long heading leaves room for the log. The reader can recover the full title in Session details.
#[test]
fn a_long_title_uses_a_short_heading() {
    let mut case = mixed(1);
    for (title, heading) in [
        ("é".repeat(73), format!("{}…", "é".repeat(72))),
        (
            format!("{} lastword", "y".repeat(68)),
            format!("{}…", "y".repeat(68)),
        ),
    ] {
        case.manifest = Manifest::new(case.manifest.body().clone(), Some(title.clone())).unwrap();
        let page = session(&case, "");
        assert!(page.contains(&format!("<h1><bdi>{heading}</bdi></h1>")));
        assert!(page.contains(&format!("<title>{title}</title>")));
        let details = between(&page, "<summary>Session details</summary>", "</details>");
        assert!(details.contains(&format!(
            "<dt>Full title</dt><dd><code dir=\"auto\">{title}</code>"
        )));
    }
}

// REQ-SERVE-001: a long list of links is folded so that even on a phone the reader starts with the transcript.
#[test]
fn a_long_session_keeps_all_commit_links_in_a_disclosure() {
    let mut case = mixed(1);
    case.links = ["a", "b", "c", "d"]
        .map(|digit| CommitId::new(&digit.repeat(40)).unwrap())
        .to_vec();
    case.links.push(case.links[0].clone());
    let page = session(&case, "");
    let links = between(&page, "<dt>Linked commits</dt><dd><ul>", "</ul>");
    assert_eq!(links.matches("<a href=").count(), 4);
    case.links.push(CommitId::new(&"e".repeat(40)).unwrap());
    let page = session(&case, "");
    let links = between(
        &page,
        "<dt>Linked commits</dt><dd><details><summary>5 commits</summary>",
        "</details>",
    );
    assert_eq!(links.matches("<a href=").count(), 5);
    for commit in case.links {
        assert!(links.contains(&format!("href=\"../../view/commit/{}\"", commit.as_str())));
    }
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
            page.contains(" Totals cover the whole session.</p>"),
            note.is_some()
        );
        assert!(note.is_none_or(|note| page.contains(&format!("<p>{note} Totals"))));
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
        assert!(page.contains("<label>Find <input type=\"search\""));
        assert!(page.contains("<button>Apply</button>"));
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
    assert_eq!(articles(&page).matches("<details><summary>").count(), 2);
    // Only the part that has a match is open.
    let page = session(&case, "find=LS");
    assert!(page.contains("<details open><summary>Arguments</summary>\n<pre dir=\"auto\">\n{\"command\":\"<mark class=\"active\" id=\"match\">ls</mark>\"}</pre>"));
    assert!(page.contains("<details><summary>Result</summary>\n<pre dir=\"auto\">\na file</pre>"));
}
