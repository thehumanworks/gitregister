//! The Markdown page, read back by cmark-gfm.

mod support;

use register_adapters::{Entry, Kind, Status, Tool};
use register_core::json::{Json, write};
use register_render::markdown::Options;
use register_render::{Kinds, markdown};
use support::{
    CWD_MARK, Case, EVERYTHING, Known, Said, argument_pairs, by_case, case, check_hostile,
    difference, entry, expected_facts, families, json_problems, kind_word, markdown_events,
    readable_time, visible, visible_json, word_for,
};

/// The part of each run of backticks after the 79th, written as cmark-gfm needs it.
fn bounded(text: &str) -> String {
    let mut out = String::new();
    let mut rest = text;
    while let Some(start) = rest.find('`') {
        let run = rest[start..].chars().take_while(|&c| c == '`').count();
        out += &rest[..start];
        out += &"`".repeat(run.min(79));
        out += &"\\u{60}".repeat(run.saturating_sub(79));
        rest = &rest[start + run..];
    }
    out + rest
}

/// The same for JSON, where `\u{60}` is no escape.
fn json_bounded(json: &str) -> String {
    // A text that says `\u{60}` itself is kept apart.
    let parts = json.split("\\u{60}").map(bounded);
    let parts = parts.map(|part| part.replace("\\u{60}", "\\u0060"));
    parts.collect::<Vec<_>>().join("\\u{60}")
}

/// The events of a page, in the words of `markdown_events`.
struct Expected(Vec<String>);

impl Expected {
    fn event(&mut self, event: &str) {
        self.0.push(event.to_string());
    }

    fn text(&mut self, text: &str) {
        match self.0.last_mut() {
            Some(last) if last.starts_with("text ") => last.push_str(text),
            _ => self.0.push(format!("text {text}")),
        }
    }

    fn span(&mut self, text: &str) {
        match word_for(text) {
            Some(word) => self.text(word),
            None => {
                let line = visible(text).replace(['\n', '\t'], " ");
                self.0.push(format!("code {}", bounded(&line)));
            }
        }
    }

    fn paragraph(&mut self, text: &str) {
        self.event("start paragraph");
        self.text(text);
        self.event("end paragraph");
    }

    fn block(&mut self, info: &str, text: &str) {
        if text.is_empty() {
            return self.paragraph("(empty)");
        }
        let mut text = bounded(&visible(text));
        if !text.ends_with('\n') {
            text.push('\n');
        }
        self.0.push(format!("code_block info=\"{info}\" {text}"));
    }

    fn item(&mut self, name: &str, write: impl FnOnce(&mut Expected)) {
        self.event("start item");
        self.event("start paragraph");
        if !name.is_empty() {
            self.text(name);
        }
        write(self);
        self.event("end paragraph");
        self.event("end item");
    }
}

const LIST: &str = "start list type=\"bullet\" tight=\"true\"";

fn expected(case: &Case, kinds: Kinds, note: Option<&str>) -> Vec<String> {
    let mut page = Expected(Vec::new());
    page.event("start heading level=\"1\"");
    page.span(
        case.manifest
            .title()
            .unwrap_or(case.manifest.body().session().as_str()),
    );
    page.event("end heading");
    page.event(LIST);
    for (name, said) in expected_facts(case) {
        page.item(&format!("{name}: "), |page| match said {
            Said::Ours(words) => page.text(&words),
            Said::Text(text) => page.span(&text),
            Said::Commits(commits) if commits.is_empty() => page.text("none"),
            Said::Commits(commits) => {
                for (index, commit) in commits.iter().enumerate() {
                    if index > 0 {
                        page.text(", ");
                    }
                    page.span(&commit[..12]);
                }
            }
        });
    }
    page.event("end list");
    let Some(entries) = &case.entries else {
        return page.0;
    };
    if let Some(note) = note {
        page.paragraph(&format!(
            "{note} The facts above are those of the whole session."
        ));
    }
    let is_shown = |entry: &&(usize, &Entry)| kinds.contains(entry.1.kind);
    let all: Vec<_> = entries.iter().enumerate().collect();
    let shown: Vec<_> = all.iter().filter(is_shown).collect();
    for (index, entry) in &shown {
        expect_entry(&mut page, index + 1, entry);
    }
    if shown.is_empty() {
        page.paragraph("No entries to show.");
    }
    page.0
}

fn expect_entry(page: &mut Expected, number: usize, entry: &Entry) {
    page.event("start heading level=\"2\"");
    page.text(&format!("{number}. {}", kind_word(entry.kind.as_str())));
    if let Some(at) = entry.at {
        page.text(&format!(", {}", readable_time(&at.to_rfc3339())));
    }
    if entry.id.is_none() {
        page.text(&format!(", line {}", entry.line));
    }
    page.event("end heading");
    let has_list = entry.id.is_some() || entry.tool.is_some() || !entry.files.is_empty();
    if has_list {
        page.event(LIST);
    }
    if let Some(id) = &entry.id {
        page.item("ID: ", |page| page.span(id));
    }
    if let Some(tool) = &entry.tool {
        if let Some(name) = &tool.name {
            page.item("Tool: ", |page| page.span(name));
        }
        page.item("Status: ", |page| page.text(tool.status.as_str()));
        if let Some(summary) = &tool.summary {
            page.item("Summary: ", |page| page.span(summary));
        }
    }
    if !entry.files.is_empty() {
        page.event("start item");
        page.paragraph("Files written:");
        page.event(LIST);
        for path in &entry.files {
            page.item("", |page| page.span(path));
        }
        page.event("end list");
        page.event("end item");
    }
    if has_list {
        page.event("end list");
    }
    match &entry.text {
        Some(text) => page.block("text", text),
        None if entry.kind == Kind::Tool => {}
        None => page.paragraph("(no text)"),
    }
    if let Some(tool) = &entry.tool {
        if let Some(args) = &tool.args {
            page.paragraph("Arguments:");
            let text = json_bounded(&visible_json(&write(args)));
            page.0.push(format!("code_block info=\"json\" {text}\n"));
        }
        if let Some(result) = &tool.result {
            page.paragraph("Result:");
            page.block("text", result);
        }
    }
}

// REQ-QUERY-005, REQ-NFR-008: whatever the strings are, cmark-gfm finds our nodes and each string once, inside code.
#[test]
fn a_hostile_string_is_code_and_nothing_else() {
    check_hostile(600, |cases| {
        let problem = |case: &Case| {
            let page = case.markdown(EVERYTHING);
            if page.contains(CWD_MARK) {
                return Some("a working directory is shown".to_string());
            }
            difference(&markdown_events(&page), &expected(case, Kinds::ALL, None))
        };
        cases.iter().map(problem).collect()
    });
}

// REQ-QUERY-005, REQ-NFR-008: a block of arguments is JSON for a program that reads it, and says what was stored.
#[test]
fn the_arguments_of_a_hostile_page_are_the_stored_ones() {
    check_hostile(600, |cases| {
        let mut pairs = Vec::new();
        let mut owners = Vec::new();
        for (index, case) in cases.iter().enumerate() {
            let events = markdown_events(&case.markdown(EVERYTHING));
            let blocks = events
                .iter()
                .filter_map(|event| event.strip_prefix("code_block info=\"json\" "));
            let of_case = argument_pairs(case, blocks.map(str::to_string).collect());
            owners.extend(of_case.iter().map(|_| index));
            pairs.extend(of_case);
        }
        by_case(cases.len(), &owners, json_problems(&pairs))
    });
}

// REQ-NFR-008: runs of backticks that the block cannot hold as they are.
#[test]
fn a_long_run_of_backticks_in_arguments_is_still_json() {
    let mut pairs = Vec::new();
    for run in [78, 79, 80, 81, 255, 5000] {
        let ticks = "`".repeat(run);
        let text = format!("{ticks}\\u{{60}}\u{200b}{ticks}");
        let mut case = call("Bash", Vec::new());
        let tool = case.entries.as_mut().unwrap()[0].tool.as_mut().unwrap();
        tool.args = Some(Json::Object(vec![(text.clone(), Json::String(text))]));
        let events = markdown_events(&case.markdown(EVERYTHING));
        let problem = difference(&events, &expected(&case, Kinds::ALL, None));
        assert_eq!(problem, None, "a run of {run}");
        let block = events
            .iter()
            .find_map(|event| event.strip_prefix("code_block info=\"json\" "));
        pairs.extend(argument_pairs(&case, vec![block.unwrap().to_string()]));
    }
    assert_eq!(json_problems(&pairs), vec![None; 6]);
}

fn prompt(text: &str) -> Case {
    case(Some(vec![Entry {
        text: Some(text.to_string()),
        ..entry(Kind::Prompt)
    }]))
}

fn call(name: &str, files: Vec<String>) -> Case {
    case(Some(vec![Entry {
        tool: Some(Tool {
            name: Some(name.to_string()),
            args: None,
            summary: None,
            result: None,
            status: Status::Success,
        }),
        files,
        ..entry(Kind::Tool)
    }]))
}

// REQ-NFR-008: cmark-gfm reads no delimiter of more than 80 backticks, and lets 255 of them close any longer fence.
#[test]
fn a_run_of_backticks_of_any_length_stays_code() {
    for run in (1..=90)
        .chain(250..=260)
        .chain([510, 511, 512, 5000, 70_000])
    {
        let run_of = "`".repeat(run);
        for text in [
            run_of.clone(),
            format!("a\n{run_of}\n<b>x</b> https://evil.example @name"),
            format!("{run_of} https://evil.example <b> {run_of}"),
        ] {
            for case in [prompt(&text), call(&text, vec![text.clone()])] {
                let got = markdown_events(&case.markdown(EVERYTHING));
                let problem = difference(&got, &expected(&case, Kinds::ALL, None));
                assert_eq!(problem, None, "a run of {run}");
            }
        }
    }
}

// REQ-QUERY-005
#[test]
fn the_filter_leaves_out_entries_and_says_so() {
    let entries = [Kind::Prompt, Kind::Tool, Kind::Response, Kind::Tool].map(entry);
    let case = case(Some(entries.to_vec()));
    let (p, t, r) = (Kind::Prompt, Kind::Tool, Kind::Response);
    let sets: [(&[Kind], Option<&str>); 7] = [
        (&[p, t, r], None),
        (&[t, p], Some("Only prompts and tool calls are shown.")),
        (&[p, r, r], Some("Only prompts and responses are shown.")),
        (&[r, t], Some("Only tool calls and responses are shown.")),
        (&[p], Some("Only prompts are shown.")),
        (&[t], Some("Only tool calls are shown.")),
        (&[r], Some("Only responses are shown.")),
    ];
    for (set, note) in sets {
        let kinds = Kinds::new(set).unwrap();
        let options = Options {
            kinds,
            ..EVERYTHING
        };
        let got = markdown_events(&case.markdown(options));
        assert_eq!(
            difference(&got, &expected(&case, kinds, note)),
            None,
            "{set:?}"
        );
        let headings = got.iter().filter(|event| event.contains("level=\"2\""));
        let shown = entries.iter().filter(|entry| set.contains(&entry.kind));
        assert_eq!(headings.count(), shown.count());
    }
    assert_eq!(Kinds::new(&[]), None);
}

// REQ-QUERY-005, REQ-NFR-007, FORMATS section 8: links that were not read are said to be that, and not to be none.
#[test]
fn links_that_were_not_read_are_a_fact_like_the_others() {
    let mut unread = case(Some(vec![entry(Kind::Prompt)]));
    unread.known = Known::NotRead;
    let page = unread.markdown(EVERYTHING);
    let line = "- Linked commits: not read, because the register is too large\n";
    assert!(page.contains(line), "{page}");
    let wanted = expected(&unread, Kinds::ALL, None);
    assert_eq!(difference(&markdown_events(&page), &wanted), None);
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
        let page = case.markdown(EVERYTHING);
        assert!(page.contains("\n- Unread links: some records of links are of a newer format"));
        let none = "\n- Linked commits: none that this version can read\n";
        assert_eq!(page.contains(none), lacks, "{page}");
        let wanted = expected(case, Kinds::ALL, None);
        assert_eq!(difference(&markdown_events(&page), &wanted), None);
    }
}

// REQ-QUERY-005
#[test]
fn a_page_without_entries_says_so() {
    let only_tools = Options {
        kinds: Kinds::new(&[Kind::Tool]).unwrap(),
        ..EVERYTHING
    };
    let note = Some("Only tool calls are shown.");
    let empty = case(Some(Vec::new()));
    let got = markdown_events(&empty.markdown(EVERYTHING));
    assert_eq!(difference(&got, &expected(&empty, Kinds::ALL, None)), None);
    let got = markdown_events(&prompt("x").markdown(only_tools));
    let wanted = expected(&prompt("x"), only_tools.kinds, note);
    assert_eq!(difference(&got, &wanted), None);
    // Without a transcript there is nothing to filter.
    let summary = case(None);
    assert_eq!(summary.markdown(only_tools), summary.markdown(EVERYTHING));
}

/// The texts of the blocks and the paragraphs after the first heading of level 2, for a cut at `max` bytes.
fn cut_block(text: &str, max: usize) -> Vec<String> {
    let options = Options {
        max_text: Some(max),
        ..EVERYTHING
    };
    let events = markdown_events(&prompt(text).markdown(options));
    let start = events
        .iter()
        .position(|event| event.contains("level=\"2\""))
        .unwrap();
    let texts = events[start + 3..].iter();
    texts
        .filter(|event| !event.ends_with(" paragraph"))
        .cloned()
        .collect()
}

fn cut_name(text: &str, max: usize) -> Vec<String> {
    let options = Options {
        max_text: Some(max),
        ..EVERYTHING
    };
    let events = markdown_events(&call(text, Vec::new()).markdown(options));
    let start = events.iter().position(|event| event == "text Tool: ");
    let start = start.unwrap_or_else(|| {
        let is_name = |event: &String| event.starts_with("text Tool: ");
        events.iter().position(is_name).unwrap()
    });
    let end = events[start..]
        .iter()
        .position(|event| event == "end paragraph")
        .unwrap();
    events[start..start + end].to_vec()
}

// REQ-QUERY-005
#[test]
fn a_long_text_is_cut_and_the_page_says_how_much_is_missing() {
    let block = |shown: &str, note: &str| {
        let mut events = vec![format!("code_block info=\"text\" {shown}")];
        events.extend((!note.is_empty()).then(|| format!("text {note}")));
        events
    };
    // What fits is whole.
    assert_eq!(cut_block("abcdef", 6), block("abcdef\n", ""));
    assert_eq!(
        cut_block("abcdef", 5),
        block("abcde\n", "(1 byte left out)")
    );
    // Never inside a character.
    assert_eq!(cut_block("aé€", 5), block("aé\n", "(3 bytes left out)"));
    assert_eq!(cut_block("aé€", 2), block("a\n", "(5 bytes left out)"));
    // The fence is right for what is shown.
    assert_eq!(
        cut_block("a\n````\n<b>", 6),
        block("a\n````\n", "(4 bytes left out)")
    );
    assert_eq!(cut_block("ab\n<b>", 3), block("ab\n", "(3 bytes left out)"));
    assert_eq!(
        cut_block("ab\r\ncd", 3),
        block("ab\n", "(3 bytes left out)")
    );
    // The size is that of the page: `\u{1b}` takes six bytes.
    assert_eq!(
        cut_block("a\u{1b}b", 7),
        block("a\\u{1b}\n", "(1 byte left out)")
    );
    assert_eq!(cut_block("a\u{1b}b", 6), block("a\n", "(2 bytes left out)"));
    assert_eq!(cut_block("\t\n\t\n", 4), block("\t\n\t\n", ""));
    let run = "`".repeat(81);
    let shown = format!("{}\\u{{60}}\n", "`".repeat(79));
    assert_eq!(cut_block(&run, 85), block(&shown, "(1 byte left out)"));
    // Nothing of it is shown.
    assert_eq!(cut_block("abc", 0), ["text (3 bytes left out)"]);
    assert_eq!(cut_block("", 0), ["text (empty)"]);
    let long = "x".repeat(1_234_567 + 10);
    let shown = "x".repeat(10) + "\n";
    assert_eq!(
        cut_block(&long, 10),
        block(&shown, "(1,234,567 bytes left out)")
    );

    let left_out = |events: &[&str]| {
        events
            .iter()
            .map(|event| event.to_string())
            .collect::<Vec<_>>()
    };
    assert_eq!(
        cut_name("abc", 2),
        left_out(&["text Tool: ", "code ab", "text  (1 byte left out)"])
    );
    assert_eq!(cut_name("abc", 3), left_out(&["text Tool: ", "code abc"]));
    assert_eq!(
        cut_name("abc", 0),
        left_out(&["text Tool:  (3 bytes left out)"])
    );
    assert_eq!(
        cut_name("  abc", 2),
        left_out(&["text Tool: (only spaces) (3 bytes left out)"])
    );
    assert_eq!(cut_name("", 0), left_out(&["text Tool: (empty)"]));
}

// REQ-NFR-008: a cut changes how much is shown, and nothing about where it stands.
#[test]
fn a_cut_page_has_no_node_that_a_whole_one_does_not_have() {
    check_hostile(300, |cases| {
        let problem = |case: &Case| {
            let max = case.manifest.encode().len() % 100;
            let options = Options {
                max_text: Some(max),
                ..EVERYTHING
            };
            let events = markdown_events(&case.markdown(options));
            for event in &events {
                let (kind, text) = event.split_once(' ').unwrap();
                let is_known = match kind {
                    "start" | "end" => {
                        let name = text.split(' ').next().unwrap();
                        ["heading", "list", "item", "paragraph"].contains(&name)
                    }
                    "code" => text.len() <= max,
                    "code_block" => {
                        let text = text.split_once(' ').unwrap().1;
                        text.strip_suffix('\n').unwrap().len() <= max
                    }
                    "text" => !text.contains(['<', '`', '@', '&', '|', '/', '#']),
                    _ => false,
                };
                if !is_known {
                    return Some(format!("with at most {max} bytes: {event:?}"));
                }
            }
            None
        };
        cases.iter().map(problem).collect()
    });
}

// REQ-QUERY-005: arguments are the JSON that the view has, for a reader that copies them.
#[test]
fn arguments_are_compact_json() {
    let args = r#"{"command":"git commit -m \"x\"","n":[1,-2.50,null,true]}"#;
    let mut case = call("Bash", Vec::new());
    let tool = case.entries.as_mut().unwrap()[0].tool.as_mut().unwrap();
    tool.args = Some(support::parse_json(args));
    let page = case.markdown(EVERYTHING);
    assert!(page.contains(&format!("\nArguments:\n\n```json\n{args}\n```\n")));
    let tool = case.entries.as_mut().unwrap()[0].tool.as_mut().unwrap();
    tool.args = Some(Json::Null);
    assert!(case.markdown(EVERYTHING).contains("```json\nnull\n```\n"));
}

// REQ-NFR-008: each range of characters that are made visible ends where it should.
#[test]
fn a_character_that_shows_nothing_is_written_as_its_number() {
    for (text, shown) in support::edges() {
        let found = markdown_events(&prompt(&text).markdown(EVERYTHING));
        let block = format!("code_block info=\"text\" {shown}\n");
        assert!(found.contains(&block), "{shown:?} for {text:?}");
        let found = markdown_events(&call(&text, Vec::new()).markdown(EVERYTHING));
        let span = format!("code {shown}");
        assert!(found.contains(&span), "{shown:?} for {text:?}");
    }
}

// REQ-CAPTURE-010, REQ-QUERY-005, FORMATS section 8: who started the session and how many it started stand under the facts, and
// a session that stands alone has neither line.
#[test]
fn a_session_shows_who_started_it_and_how_many_it_started() {
    for (case, started, said) in families() {
        let lines = said.iter().map(|(name, said)| match said {
            Said::Ours(words) => format!("- {name}: {words}\n"),
            Said::Text(text) => format!("- {name}: `{text}`\n"),
            Said::Commits(_) => unreachable!(),
        });
        let lines: String = lines.collect();
        let id = case.manifest.body().session().id().as_str();
        let mut page = String::new();
        let entries = case.entries.clone().map(Vec::into_iter);
        markdown::write_session(&case.session(), started, entries, EVERYTHING, &mut page).unwrap();
        let expected = format!("- Session ID: `{id}`\n{lines}\n## 1. Prompt");
        assert!(page.contains(&expected), "{page}");
        let read = |name: &str| format!("text {name}: ");
        let events = markdown_events(&page);
        for (name, _) in &said {
            let is_its = |event: &&String| event.starts_with(&read(name));
            assert_eq!(events.iter().filter(is_its).count(), 1, "{events:?}");
        }
    }
}

#[test]
fn an_error_of_the_output_ends_the_writing() {
    support::check_errors(|case, out| {
        let entries = case.entries.clone().map(Vec::into_iter);
        markdown::write_session(&case.session(), Some(0), entries, EVERYTHING, out)
    });
}

// REQ-QUERY-005: a transcript of 32 MiB is not held in memory as entries or as text.
#[test]
fn entries_are_written_one_by_one() {
    support::check_lazy(|case, entries, out| {
        markdown::write_session(&case.session(), Some(0), Some(entries), EVERYTHING, out)
    });
}
