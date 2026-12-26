//! A session as text for a terminal, and a JSON document that is written piece by piece.

mod support;

use std::fmt::Write as _;

use register_adapters::{Kind, Moment, Status, Tool, write_view};
use register_core::json::{Json, write};
use register_render::Kinds;
use register_render::terminal::{JsonText, Safe, write_session};
use support::{
    Case, HIDDEN, Known, Said, case, check_errors, check_hostile, check_lazy, edges, entry,
    expected_facts, families, kind_word, parse_json, readable_time, visible, visible_json,
    word_for,
};

fn text(case: &Case, kinds: Kinds, has_colour: bool) -> String {
    let mut out = String::new();
    let entries = case.entries.clone().map(Vec::into_iter);
    write_session(
        &case.session(),
        Some(0),
        entries,
        kinds,
        has_colour,
        &mut out,
    )
    .unwrap();
    out
}

fn is_hidden(c: char) -> bool {
    let is_in = |&(first, last): &(u32, u32)| (first..=last).contains(&u32::from(c));
    HIDDEN.iter().any(is_in)
}

/// An untrusted text on one line, with a word of ours when it would show nothing.
fn on_one_line(text: &str) -> String {
    if let Some(word) = word_for(text) {
        return word.to_string();
    }
    let show = |c: char| match is_hidden(c) {
        true => format!("\\u{{{:x}}}", u32::from(c)),
        false => c.to_string(),
    };
    text.chars().map(show).collect()
}

/// An untrusted text line by line, each deeper than everything of ours.
fn lines(text: &str) -> String {
    if let Some(word) = word_for(text) {
        return format!("    {word}\n");
    }
    let text = visible(text);
    let text = text.strip_suffix('\n').unwrap_or(&text);
    let indented = |line: &str| match line {
        "" => "\n".to_string(),
        line => format!("    {line}\n"),
    };
    text.split('\n').map(indented).collect()
}

/// The page of a session, made here from the AgentSession view, so that the two agree.
fn expected(case: &Case) -> String {
    let title = case.manifest.title();
    let title = title.unwrap_or(case.manifest.body().session().as_str());
    let mut out = format!("{}\n\n", on_one_line(title));
    for (name, said) in expected_facts(case) {
        let said = match said {
            Said::Ours(words) => words,
            Said::Text(text) => on_one_line(&text),
            Said::Commits(commits) if commits.is_empty() => "none".to_string(),
            Said::Commits(commits) => {
                let short: Vec<&str> = commits.iter().map(|id| &id[..12]).collect();
                short.join(", ")
            }
        };
        out += &format!("  {name:14}  {said}\n");
    }
    let Some(entries) = &case.entries else {
        return out;
    };
    let view = case.view();
    let shown = view.get("transcript").unwrap().as_array().unwrap();
    if shown.is_empty() {
        out += "\nNo entries to show.\n";
    }
    for (index, (item, entry)) in shown.iter().zip(entries).enumerate() {
        let of = |value: &Json, key: &str| value.get(key).unwrap().as_str().map(str::to_string);
        out += &format!("\n{}. {}", index + 1, kind_word(&of(item, "kind").unwrap()));
        if let Some(at) = entry.at {
            out += &format!(", {}", readable_time(&at.to_rfc3339()));
        }
        match &entry.id {
            Some(id) => out += &format!("\n  ID       {}\n", on_one_line(id)),
            None => out += &format!(", line {}\n", entry.line),
        }
        if let Some(tool) = &entry.tool {
            if let Some(name) = &tool.name {
                out += &format!("  Tool     {}\n", on_one_line(name));
            }
            out += &format!("  Status   {}\n", tool.status.as_str());
            if let Some(summary) = &tool.summary {
                out += &format!("  Summary  {}\n", on_one_line(summary));
            }
        }
        if !entry.files.is_empty() {
            out += "  Files written\n";
            for path in &entry.files {
                out += &format!("    {}\n", on_one_line(path));
            }
        }
        match &entry.text {
            Some(text) => out += &lines(text),
            None if entry.kind == Kind::Tool => {}
            None => out += "    (no text)\n",
        }
        if let Some(args) = entry.tool.as_ref().and_then(|tool| tool.args.as_ref()) {
            out += &format!("  Arguments\n    {}\n", visible_json(&write(args)));
        }
        if let Some(result) = entry.tool.as_ref().and_then(|tool| tool.result.as_ref()) {
            out += &format!("  Result\n{}", lines(result));
        }
    }
    out
}

// REQ-QUERY-005
#[test]
fn the_example_as_text() {
    let mut prompt = entry(Kind::Prompt);
    prompt.at = Moment::parse("2026-09-29T17:38:18Z");
    prompt.text = Some("Pick up issue 1.\n\n\tThen stop.\n".to_string());
    let mut call = entry(Kind::Tool);
    call.line = 3;
    call.tool = Some(Tool {
        name: Some("Bash".to_string()),
        args: Some(parse_json(r#"{"command":"git commit -m x"}"#)),
        summary: None,
        result: Some("[main 3f78685] x".to_string()),
        status: Status::Failure,
    });
    call.files = vec!["/work/a b.rs".to_string()];
    let mut response = entry(Kind::Response);
    response.id = Some("r1".to_string());
    let case = case(Some(vec![prompt, call, response]));
    let page = text(&case, Kinds::ALL, false);
    let (facts, entries) = page.split_once("\n\n1. ").unwrap();
    assert!(
        facts.starts_with("A title\n\n  Agent           "),
        "{facts}"
    );
    assert!(facts.contains("\n  Transcript      included\n"), "{facts}");
    let shown = "Prompt, 2026-09-29 17:38:18 UTC, line 2
    Pick up issue 1.

    \tThen stop.

2. Tool call, line 3
  Tool     Bash
  Status   failure
  Files written
    /work/a b.rs
  Arguments
    {\"command\":\"git commit -m x\"}
  Result
    [main 3f78685] x

3. Response
  ID       r1
    (no text)
";
    assert_eq!(entries, shown);

    // Colour goes around our own words and changes nothing else.
    let coloured = text(&case, Kinds::ALL, true);
    for word in [
        "\n\u{1b}[32m1. Prompt\u{1b}[0m, 2026",
        "\n\u{1b}[32m2. Tool call\u{1b}[0m, line",
        "  Status   \u{1b}[31mfailure\u{1b}[0m\n",
    ] {
        assert!(coloured.contains(word), "{coloured:?}");
    }
    let mut plain = coloured;
    for code in ["\u{1b}[31m", "\u{1b}[32m", "\u{1b}[33m", "\u{1b}[0m"] {
        plain = plain.replace(code, "");
    }
    assert_eq!(plain, page);
}

// REQ-QUERY-005: only what is no success has a colour of its own.
#[test]
fn the_colour_of_a_status() {
    let around = |status: Status| {
        let mut call = entry(Kind::Tool);
        call.tool = Some(Tool {
            name: None,
            args: None,
            summary: None,
            result: None,
            status,
        });
        let page = text(&case(Some(vec![call])), Kinds::ALL, true);
        let line = page.lines().last().unwrap().to_string();
        line.replace(status.as_str(), "*")
    };
    assert_eq!(around(Status::Success), "  Status   *");
    assert_eq!(around(Status::Unknown), "  Status   *");
    assert_eq!(around(Status::Pending), "  Status   \u{1b}[33m*\u{1b}[0m");
    assert_eq!(around(Status::Cancelled), "  Status   \u{1b}[33m*\u{1b}[0m");
    assert_eq!(around(Status::Failure), "  Status   \u{1b}[31m*\u{1b}[0m");
}

// REQ-QUERY-005
#[test]
fn a_filter_leaves_entries_out_and_keeps_their_numbers() {
    let entries = [Kind::Prompt, Kind::Tool, Kind::Response].map(entry);
    let case = case(Some(entries.to_vec()));
    let page = text(&case, Kinds::new(&[Kind::Response]).unwrap(), false);
    let end = "\n\nOnly responses are shown. The facts above are those of the whole session.\n\n3. Response, line 2\n    (no text)\n";
    assert!(page.ends_with(end), "{page}");
    let whole = text(&case, Kinds::ALL, false);
    assert!(!whole.contains("shown"), "{whole}");
    assert_eq!(
        page.split(" are shown")
            .next()
            .unwrap()
            .split("\n\nOnly")
            .next(),
        whole.split("\n\n1.").next()
    );
}

// REQ-QUERY-005, REQ-NFR-007, FORMATS section 8: links that were not read are said to be that, and not to be none.
#[test]
fn links_that_were_not_read_are_a_fact_like_the_others() {
    let mut unread = case(Some(vec![entry(Kind::Prompt)]));
    unread.known = Known::NotRead;
    let page = text(&unread, Kinds::ALL, false);
    let line = "  Linked commits  not read, because the register is too large\n";
    assert!(page.contains(line), "{page}");
    assert_eq!(page, expected(&unread));
}

// REQ-QUERY-005, REQ-NFR-007, FORMATS section 8: links that may not be all are shown, with a fact that says so. None of them
// is not "none".
#[test]
fn links_that_may_not_be_all_have_a_fact_beside_them() {
    let mut part = case(Some(vec![entry(Kind::Prompt)]));
    part.known = Known::Part;
    let mut empty = case(Some(vec![entry(Kind::Prompt)]));
    empty.known = Known::Part;
    empty.links.clear();
    for (case, lacks) in [(&part, false), (&empty, true)] {
        let page = text(case, Kinds::ALL, false);
        assert!(page.contains("\n  Unread links    some records of links are of a newer format"));
        let none = "\n  Linked commits  none that this version can read\n";
        assert_eq!(page.contains(none), lacks, "{page}");
        assert_eq!(page, expected(case));
    }
}

// REQ-QUERY-005, REQ-NFR-009
#[test]
fn without_a_transcript_there_is_a_summary() {
    let page = text(&case(None), Kinds::ALL, false);
    assert_eq!(page, expected(&case(None)));
    let last = "  Transcript      not available here, so this is a summary\n";
    assert!(page.contains(last), "{page}");
    // A filter has nothing to say about it.
    let filtered = text(&case(None), Kinds::new(&[Kind::Tool]).unwrap(), false);
    assert_eq!(filtered, page);
    let empty = text(&case(Some(vec![])), Kinds::ALL, false);
    assert!(empty.ends_with("\n\nNo entries to show.\n"), "{empty}");
}

// REQ-CAPTURE-010, REQ-QUERY-005, FORMATS section 8: who started the session and how many it started stand under the facts, and
// a session that stands alone has neither line.
#[test]
fn a_session_shows_who_started_it_and_how_many_it_started() {
    for (case, started, said) in families() {
        let lines = said.iter().map(|(name, said)| match said {
            Said::Ours(text) | Said::Text(text) => format!("  {name:14}  {text}\n"),
            Said::Commits(_) => unreachable!(),
        });
        let lines: String = lines.collect();
        let id = case.manifest.body().session().id().as_str();
        let mut page = String::new();
        let entries = case.entries.clone().map(Vec::into_iter);
        let session = case.session();
        write_session(&session, started, entries, Kinds::ALL, false, &mut page).unwrap();
        let expected = format!("  Session ID      {id}\n{lines}\n1. Prompt");
        assert!(page.contains(&expected), "{page}");
    }
}

// REQ-NFR-008: whatever a text says, it stays in its place and nothing of it acts on the terminal.
#[test]
fn no_text_gets_out_of_its_place() {
    check_hostile(2_000, |cases| {
        let problem = |case: &Case| {
            let page = text(case, Kinds::ALL, false);
            // That a tab is only in the body of an entry is a matter of the comparison below.
            let may_be_there = |c: char| matches!(c, '\n' | '\t') || !is_hidden(c);
            if let Some(c) = page.chars().find(|c| !may_be_there(*c)) {
                return Some(format!("{c:?} is in the page"));
            }
            let expected = expected(case);
            (page != expected).then(|| format!("got {page:?}, expected {expected:?}"))
        };
        cases.iter().map(problem).collect()
    });
}

// REQ-NFR-008, ARCHITECTURE section 7.5: code in the body of an entry keeps its tabs, and what stands on one line of ours
// has none.
#[test]
fn a_tab_stays_only_in_the_body_of_an_entry() {
    let mut prompt = entry(Kind::Prompt);
    prompt.id = Some("i\td".to_string());
    prompt.text = Some("Fix\tthis:\r\n\tif x\n".to_string());
    let mut call = entry(Kind::Tool);
    call.tool = Some(Tool {
        name: Some("Re\tad".to_string()),
        args: Some(parse_json(r#"{"old":"\tif x"}"#)),
        summary: Some("a\tb".to_string()),
        result: Some("fn main() {\n\tif x {\n\t\ty();\u{1b}[2J\n\t}\n}\n".to_string()),
        status: Status::Success,
    });
    call.files = vec!["/work/a\tb.rs".to_string()];
    let case = case(Some(vec![prompt, call]));
    let page = text(&case, Kinds::ALL, false);
    let (_, entries) = page.split_once("\n\n1. ").unwrap();
    let shown = "Prompt
  ID       i\\u{9}d
    Fix\tthis:
    \tif x

2. Tool call, line 2
  Tool     Re\\u{9}ad
  Status   success
  Summary  a\\u{9}b
  Files written
    /work/a\\u{9}b.rs
  Arguments
    {\"old\":\"\\tif x\"}
  Result
    fn main() {
    \tif x {
    \t\ty();\\u{1b}[2J
    \t}
    }
";
    assert_eq!(entries, shown);
    // A manifest takes no title with a tab, so a page has it from nowhere; what stands on a line is escaped all the same.
    assert_eq!(Safe::escape("a\tb\nc").as_str(), "a\\u{9}b\\u{a}c");
}

// REQ-NFR-008: every end of every range of the list.
#[test]
fn the_edges_of_the_list() {
    for (given, shown) in edges() {
        let mut one = entry(Kind::Prompt);
        one.text = Some(given);
        let page = text(&case(Some(vec![one])), Kinds::ALL, false);
        assert!(page.ends_with(&format!("line 2\n    {shown}\n")), "{page}");
    }
}

// REQ-QUERY-005, REQ-NFR-006: each entry is written before the next is read, and an error of the output ends it.
#[test]
fn it_is_written_piece_by_piece() {
    check_lazy(|case, entries, out| {
        write_session(
            &case.session(),
            Some(0),
            Some(entries),
            Kinds::ALL,
            false,
            out,
        )
    });
    check_errors(|case, out| {
        let entries = case.entries.clone().map(Vec::into_iter);
        write_session(&case.session(), Some(0), entries, Kinds::ALL, true, out)
    });
}

// REQ-NFR-008, REQ-QUERY-006: the same value, and no character that acts.
#[test]
fn a_json_document_is_escaped_on_the_way() {
    check_hostile(300, |cases| {
        let problem = |case: &Case| {
            let (mut raw, mut shown) = (String::new(), String::new());
            let entries = || case.entries.clone().map(Vec::into_iter);
            write_view(&case.manifest, &case.links, entries(), &mut raw).unwrap();
            let mut out = JsonText::new(&mut shown);
            write_view(&case.manifest, &case.links, entries(), &mut out).unwrap();
            if shown != visible_json(&raw) {
                return Some(format!("{shown:?}"));
            }
            (parse_json(&shown) != parse_json(&raw)).then(|| "another value".to_string())
        };
        cases.iter().map(problem).collect()
    });
    let mut shown = String::new();
    JsonText::new(&mut shown)
        .write_str("\"\u{9b}\u{e0001}é\"")
        .unwrap();
    assert_eq!(shown, "\"\\u009b\\udb40\\udc01é\"");
}
