//! The HTML page, read back by the parser of Python's standard library.

mod support;

use std::fs;

use register_adapters::{Entry, Kind};
use register_core::json::write;
use register_render::{Kinds, html};
use support::{
    CWD_MARK, Case, Known, Said, argument_pairs, by_case, case, check_hostile, difference, entry,
    expected_facts, families, html_events, json_problems, kind_word, readable_time, visible,
    visible_json, word_for,
};

fn style_sheet() -> String {
    let path = concat!(env!("CARGO_MANIFEST_DIR"), "/src/html/page.css");
    fs::read_to_string(path).unwrap()
}

/// The events of a page, in the words of `html_events`.
struct Expected(Vec<String>);

impl Expected {
    fn events(&mut self, events: &[&str]) {
        self.0.extend(events.iter().map(|event| event.to_string()));
    }

    fn text(&mut self, text: &str) {
        match self.0.last_mut() {
            Some(last) if last.starts_with("text ") => last.push_str(text),
            _ => self.0.push(format!("text {text}")),
        }
    }

    fn element(&mut self, start: &str, text: &str) {
        self.events(&[&format!("start {start}")]);
        self.text(text);
        self.events(&[&format!("end {}", start.split(' ').next().unwrap())]);
    }

    fn line(&mut self, text: &str) {
        match word_for(text) {
            Some(word) => self.text(word),
            None => self.element("code | dir=auto", &visible(text)),
        }
    }

    fn block(&mut self, text: &str) {
        if text.is_empty() {
            self.element("p", "(empty)");
        } else {
            // Python's parser keeps the first line feed, which a browser drops.
            self.element("pre | dir=auto", &format!("\n{}", visible(text)));
        }
    }
}

fn expected(case: &Case, kinds: Kinds, note: Option<&str>) -> Vec<String> {
    let title = visible(
        case.manifest
            .title()
            .unwrap_or(case.manifest.body().session().as_str()),
    );
    let mut page = Expected(Vec::new());
    let start: Vec<_> = include_str!("html_start.txt").lines().collect();
    page.events(&start);
    page.element("title", &title);
    page.element("style", &format!("\n{}", style_sheet()));
    page.events(&["end head", "start body", "start header"]);
    page.element("h1 | dir=auto", &title);
    page.events(&["start dl"]);
    for (name, said) in expected_facts(case) {
        page.events(&["start div"]);
        page.element("dt", name);
        page.events(&["start dd"]);
        match said {
            Said::Ours(words) => page.text(&words),
            Said::Text(text) => page.line(&text),
            Said::Commits(commits) if commits.is_empty() => page.text("none"),
            Said::Commits(commits) => {
                page.events(&["start ul"]);
                for commit in commits {
                    page.events(&["start li"]);
                    page.line(&commit);
                    page.events(&["end li"]);
                }
                page.events(&["end ul"]);
            }
        }
        page.events(&["end dd", "end div"]);
    }
    page.events(&["end dl", "end header"]);
    if let Some(entries) = &case.entries {
        expect_entries(&mut page, entries, kinds, note);
    }
    page.events(&["end body", "end html"]);
    page.0
}

fn expect_entries(page: &mut Expected, entries: &[Entry], kinds: Kinds, note: Option<&str>) {
    page.events(&["start main"]);
    if let Some(note) = note {
        page.element(
            "p",
            &format!("{note} The facts above are those of the whole session."),
        );
    }
    page.events(&["start div | class=filter"]);
    for (kind, name) in [
        (Kind::Prompt, "Prompts"),
        (Kind::Tool, "Tool calls"),
        (Kind::Response, "Responses"),
    ] {
        if kinds.contains(kind) {
            let id = format!("show-{}", kind.as_str());
            page.events(&[
                "start label",
                &format!("start input | type=checkbox | id={id} | checked"),
            ]);
            page.text(&format!(" {name}"));
            page.events(&["end label"]);
        }
    }
    page.events(&["end div", "start div | class=entries"]);
    let mut is_empty = true;
    for (index, entry) in entries.iter().enumerate() {
        if kinds.contains(entry.kind) {
            expect_entry(page, index + 1, entry);
            is_empty = false;
        }
    }
    if is_empty {
        page.element("p", "No entries to show.");
    }
    page.events(&["end div", "end main"]);
}

fn expect_entry(page: &mut Expected, number: usize, entry: &Entry) {
    let kind = entry.kind.as_str();
    page.events(&[
        &format!("start article | class={kind} | id=e{number}"),
        "start h2",
    ]);
    page.element(
        &format!("a | href=#e{number}"),
        &format!("{number}. {}", kind_word(kind)),
    );
    let tool = entry.tool.as_ref();
    if let Some(name) = tool.and_then(|tool| tool.name.as_ref()) {
        page.text(" ");
        page.line(name);
    }
    page.events(&["end h2", "start p | class=about"]);
    if let Some(tool) = tool {
        let status = tool.status.as_str();
        page.element(&format!("span | class={status}"), status);
        page.text(", ");
    }
    if let Some(at) = entry.at.map(|at| at.to_rfc3339()) {
        page.element(&format!("time | datetime={at}"), &readable_time(&at));
        page.text(", ");
    }
    match &entry.id {
        Some(id) => {
            page.text("ID ");
            page.line(id);
        }
        None => page.text(&format!("line {}", entry.line)),
    }
    page.events(&["end p"]);
    match &entry.text {
        Some(text) => page.block(text),
        None if entry.kind == Kind::Tool => {}
        None => page.element("p", "(no text)"),
    }
    if let Some(summary) = tool.and_then(|tool| tool.summary.as_ref()) {
        page.events(&["start p"]);
        page.line(summary);
        page.events(&["end p"]);
    }
    if !entry.files.is_empty() {
        page.element("p", "Files written:");
        page.events(&["start ul"]);
        for path in &entry.files {
            page.events(&["start li"]);
            page.line(path);
            page.events(&["end li"]);
        }
        page.events(&["end ul"]);
    }
    if let Some(tool) = tool {
        let args = tool.args.as_ref().map(write);
        let args = args.map(|args| visible_json(&args));
        for (name, text) in [("Arguments", args), ("Result", tool.result.clone())] {
            if let Some(text) = text {
                page.events(&["start details"]);
                page.element("summary", name);
                page.block(&text);
                page.events(&["end details"]);
            }
        }
    }
    page.events(&["end article"]);
}

/// Everything that may follow a `<` after the fixed start of a page; `#` stands for a number of an entry and `@` for a time.
const TAGS: &str = "/html>|/head>|body>|/body>|header>|/header>|main>|/main>|\
    title>|/title>|style>|/style>|\
    h1 dir=\"auto\">|/h1>|h2>|/h2>|dl>|/dl>|div>|div class=\"filter\">|div class=\"entries\">|/div>|dt>|/dt>|dd>|/dd>|ul>|/ul>|li>|/li>|p>|\
    p class=\"about\">|/p>|input type=\"checkbox\" id=\"show-prompt\" checked>|\
    input type=\"checkbox\" id=\"show-tool\" checked>|input type=\"checkbox\" id=\"show-response\" checked>|\
    label>|/label>|\
    article class=\"prompt\" id=\"e#\">|article class=\"tool\" id=\"e#\">|article class=\"response\" id=\"e#\">|\
    /article>|a href=\"#e#\">|/a>|span class=\"pending\">|span class=\"success\">|span class=\"failure\">|\
    span class=\"cancelled\">|span class=\"unknown\">|/span>|time datetime=\"@\">|/time>|code dir=\"auto\">|/code>|\
    pre dir=\"auto\">|/pre>|details>|/details>|summary>|/summary>";

/// Why the page has a `<`, a `>` or a `&` that is not of ours, found without a parser.
fn stray(page: &str) -> Option<String> {
    let Some(page) = page.strip_prefix(include_str!("../src/html/start.html")) else {
        return Some("another start".to_string());
    };
    for part in page.split('<').skip(1) {
        let tag = part.split_inclusive('>').next().unwrap_or_default();
        let mut tag = tag.to_string();
        for (start, stand_in) in [("id=\"e", "#"), ("href=\"#e", "#"), ("datetime=\"", "@")] {
            if let Some((before, after)) = tag.split_once(start) {
                // Without a closing quote the tag stays as it is, and is stray.
                let (value, end) = after.split_once('"').unwrap_or_default();
                let is_ours = value
                    .chars()
                    .all(|c| c.is_ascii_digit() || "-:.TZ".contains(c));
                if is_ours && !value.is_empty() {
                    tag = format!("{before}{start}{stand_in}\"{end}");
                }
            }
        }
        if !TAGS.split('|').any(|ours| ours == tag) {
            return Some(format!("a stray tag: {tag:?}"));
        }
        // The style sheet is ours and has some.
        if tag != "style>" && part.matches('>').count() != 1 {
            return Some(format!("a stray > after {tag:?}"));
        }
    }
    let mut after = page.split('&').skip(1);
    let is_entity = |text: &str| {
        ["amp;", "lt;", "gt;"]
            .iter()
            .any(|name| text.starts_with(name))
    };
    after
        .find(|text| !is_entity(text))
        .map(|_| "a stray &".to_string())
}

// REQ-QUERY-005, REQ-NFR-008: whatever the strings are, the parser finds our elements with our attributes, and each
// string as text.
#[test]
fn a_hostile_string_is_text_and_nothing_else() {
    check_hostile(1500, |cases| {
        let pages: Vec<String> = cases.iter().map(|case| case.html(Kinds::ALL)).collect();
        let found = html_events(&pages);
        assert_eq!(found.len(), pages.len());
        let problem = |((case, page), found): ((&Case, &String), &Vec<String>)| {
            if page.contains(CWD_MARK) {
                return Some("a working directory is shown".to_string());
            }
            stray(page).or_else(|| difference(found, &expected(case, Kinds::ALL, None)))
        };
        cases.iter().zip(&pages).zip(&found).map(problem).collect()
    });
}

// REQ-QUERY-005, REQ-NFR-008: a block of arguments is JSON for a program that reads it, and says what was stored.
#[test]
fn the_arguments_of_a_hostile_page_are_the_stored_ones() {
    check_hostile(1500, |cases| {
        let pages: Vec<String> = cases.iter().map(|case| case.html(Kinds::ALL)).collect();
        let mut pairs = Vec::new();
        let mut owners = Vec::new();
        for (index, (case, events)) in cases.iter().zip(html_events(&pages)).enumerate() {
            // A text of the session stands in an element of its own, so only our heading of the block follows this one.
            let is_ours = |at: &usize| events[*at..].starts_with(&HEADING.map(str::to_string));
            let starts = (0..events.len()).filter(is_ours);
            let blocks =
                starts.map(|at| events[at + HEADING.len()].strip_prefix("text \n").unwrap());
            let of_case = argument_pairs(case, blocks.map(str::to_string).collect());
            owners.extend(of_case.iter().map(|_| index));
            pairs.extend(of_case);
        }
        by_case(cases.len(), &owners, json_problems(&pairs))
    });
}

/// What stands before a block of arguments.
const HEADING: [&str; 4] = [
    "start summary",
    "text Arguments",
    "end summary",
    "start pre | dir=auto",
];

// REQ-QUERY-005, REQ-NFR-007, FORMATS section 8: links that were not read are said to be that, and not to be none.
#[test]
fn links_that_were_not_read_are_a_fact_like_the_others() {
    let mut unread = case(Some(vec![entry(Kind::Prompt)]));
    unread.known = Known::NotRead;
    let page = unread.html(Kinds::ALL);
    let words = "not read, because the register is too large";
    assert_eq!(page.matches(words).count(), 1, "{page}");
    let wanted = expected(&unread, Kinds::ALL, None);
    assert_eq!(difference(&html_events(&[page])[0], &wanted), None);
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
        let page = case.html(Kinds::ALL);
        assert_eq!(
            page.matches("some records of links are of a newer format")
                .count(),
            1
        );
        assert_eq!(
            page.contains("none that this version can read"),
            lacks,
            "{page}"
        );
        let wanted = expected(case, Kinds::ALL, None);
        assert_eq!(difference(&html_events(&[page])[0], &wanted), None);
    }
}

// REQ-QUERY-005
#[test]
fn the_filter_leaves_out_entries_and_says_so() {
    let entries = [Kind::Prompt, Kind::Tool, Kind::Response, Kind::Tool].map(entry);
    let with_entries = case(Some(entries.to_vec()));
    let (p, t, r) = (Kind::Prompt, Kind::Tool, Kind::Response);
    let sets: [(&[Kind], Option<&str>); 7] = [
        (&[p, t, r], None),
        (&[p, t], Some("Only prompts and tool calls are shown.")),
        (&[r, p], Some("Only prompts and responses are shown.")),
        (&[t, r], Some("Only tool calls and responses are shown.")),
        (&[p], Some("Only prompts are shown.")),
        (&[t, t], Some("Only tool calls are shown.")),
        (&[r], Some("Only responses are shown.")),
    ];
    for (set, note) in sets {
        let kinds = Kinds::new(set).unwrap();
        for case in [&with_entries, &case(Some(Vec::new())), &case(None)] {
            let found = html_events(&[case.html(kinds)]);
            assert_eq!(
                difference(&found[0], &expected(case, kinds, note)),
                None,
                "{set:?}"
            );
        }
    }
}

// REQ-QUERY-005: the boxes hide entries with style rules alone.
#[test]
fn the_style_sheet_has_a_rule_for_each_box_and_loads_nothing() {
    let style = style_sheet();
    assert!(style.len() < 6 * 1024, "{} bytes", style.len());
    let rules = ["prompt", "tool", "response"]
        .map(|kind| format!("main:has(#show-{kind}:not(:checked)) .{kind}"));
    assert!(style.contains(&format!("\n{} {{ display: none; }}\n", rules.join(",\n"))));
    for forbidden in ["url(", "@import", "<", "http"] {
        assert!(!style.contains(forbidden), "{forbidden}");
    }
}

// REQ-NFR-008: each range of characters that are made visible ends where it should.
#[test]
fn a_character_that_shows_nothing_is_written_as_its_number() {
    for (text, shown) in support::edges() {
        let page = case(Some(vec![Entry {
            id: Some(text.clone()),
            text: Some(text.clone()),
            ..entry(Kind::Prompt)
        }]));
        let found = &html_events(&[page.html(Kinds::ALL)])[0];
        for event in [format!("text {shown}"), format!("text \n{shown}")] {
            assert!(found.contains(&event), "{event:?} for {text:?}");
        }
    }
}

/// The relative luminance of `#rrggbb` (WCAG 2.2).
fn luminance(colour: &str) -> f64 {
    let part = |at: usize| {
        let value = u8::from_str_radix(&colour[at..at + 2], 16).unwrap();
        let value = f64::from(value) / 255.0;
        if value <= 0.04045 {
            value / 12.92
        } else {
            ((value + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * part(1) + 0.7152 * part(3) + 0.0722 * part(5)
}

// REQ-QUERY-005: text can be read in the light and in the dark setting (WCAG AA: 4.5 to 1; 3 to 1 for the focus).
#[test]
fn the_colours_have_enough_contrast() {
    let style = style_sheet();
    let (light, dark) = style
        .split_once("@media (prefers-color-scheme: dark)")
        .unwrap();
    // Which pairs the pills of the filter use: `muted` on `page`, and `page` on `accent` when the box is checked.
    assert!(
        style.contains(
            "  color: var(--muted);\n  background: var(--page);\n  cursor: pointer;\n}\n"
        )
    );
    assert!(style.contains(
        "\nlabel:has(:checked) { border-color: var(--accent); color: var(--page); background: var(--accent); }\n"
    ));
    for (setting, colours) in [("light", light), ("dark", dark)] {
        let colour = |name: &str| {
            let start = colours.find(&format!("--{name}: #")).unwrap() + name.len() + 4;
            luminance(&colours[start..start + 7])
        };
        for (text, background, least) in [
            ("text", "page", 4.5),
            ("text", "prompt", 4.5),
            ("text", "code", 4.5),
            ("muted", "page", 4.5),
            ("muted", "prompt", 4.5),
            ("accent", "page", 4.5),
            ("accent", "prompt", 4.5),
            ("page", "accent", 4.5),
            ("good", "page", 4.5),
            ("bad", "page", 4.5),
        ] {
            let (a, b) = (colour(text), colour(background));
            let ratio = (a.max(b) + 0.05) / (a.min(b) + 0.05);
            println!("{setting}: {text} on {background} {ratio:.2}");
            assert!(
                ratio >= least,
                "{setting}: {text} on {background} is {ratio:.2}"
            );
        }
    }
}

// REQ-CAPTURE-010, REQ-QUERY-005, FORMATS section 8: who started the session and how many it started stand under the facts, and
// a session that stands alone has neither line.
#[test]
fn a_session_shows_who_started_it_and_how_many_it_started() {
    for (case, started, said) in families() {
        let lines = said.iter().map(|(name, said)| {
            let said = match said {
                Said::Ours(words) => words.clone(),
                Said::Text(text) => format!("<code dir=\"auto\">{text}</code>"),
                Said::Commits(_) => unreachable!(),
            };
            format!("<div><dt>{name}</dt><dd>{said}</dd></div>\n")
        });
        let lines: String = lines.collect();
        let id = case.manifest.body().session().id().as_str();
        let mut page = String::new();
        let entries = case.entries.clone().map(Vec::into_iter);
        html::write_session(&case.session(), started, entries, Kinds::ALL, &mut page).unwrap();
        let expected = format!("{id}</code></dd></div>\n{lines}</dl>\n</header>\n");
        assert!(page.contains(&expected), "{page}");
    }
}

#[test]
fn an_error_of_the_output_ends_the_writing() {
    support::check_errors(|case, out| {
        let entries = case.entries.clone().map(Vec::into_iter);
        html::write_session(&case.session(), Some(0), entries, Kinds::ALL, out)
    });
}

// REQ-QUERY-005: a transcript of 32 MiB is not held in memory as entries or as text.
#[test]
fn entries_are_written_one_by_one() {
    support::check_lazy(|case, entries, out| {
        html::write_session(&case.session(), Some(0), Some(entries), Kinds::ALL, out)
    });
}
