//! What the tests of the two formats share: generated sessions, and the programs that read the pages.

#![allow(dead_code)] // allow: each test binary uses a part of this module

use std::cell::Cell;
use std::fmt;
use std::io::Write as _;
use std::process::{Command, Stdio};
use std::rc::Rc;
use std::thread;

use register_adapters::{
    Entry, Format, Kind, Limits, Links, Moment, Status, Times, Tool, facts, write_view,
};
use register_core::ids::{CommitId, SessionKey, Time};
use register_core::json::{Json, write};
use register_core::record::{Manifest, Provider};
use register_render::{Kinds, Session, html, markdown};

/// The generator and the builders of the crate whose values are rendered here.
#[path = "../../../adapters/tests/support/mod.rs"]
pub mod adapters;
pub use adapters::{Rng, parse_json};

/// What the page is told of the links.
#[derive(Clone, Copy)]
pub enum Known {
    Whole,
    Part,
    NotRead,
}

/// A session with everything that a page is made from.
pub struct Case {
    pub manifest: Manifest,
    pub links: Vec<CommitId>,
    pub known: Known,
    pub entries: Option<Vec<Entry>>,
}

impl Case {
    /// The AgentSession view of the session.
    pub fn view(&self) -> Json {
        let mut out = String::new();
        let entries = self.entries.clone().map(Vec::into_iter);
        write_view(&self.manifest, &self.links, entries, &mut out).unwrap();
        // The arguments of a tool call stand two levels deeper than in a line; those here are not deep.
        parse_json(&out)
    }

    pub fn session(&self) -> Session<'_> {
        Session {
            manifest: &self.manifest,
            links: match self.known {
                Known::Whole => Links::Whole(&self.links),
                Known::Part => Links::Part(&self.links),
                Known::NotRead => Links::NotRead,
            },
        }
    }

    pub fn markdown(&self, options: markdown::Options) -> String {
        let mut out = String::new();
        let entries = self.entries.clone().map(Vec::into_iter);
        markdown::write_session(&self.session(), Some(0), entries, options, &mut out).unwrap();
        out
    }

    pub fn html(&self, kinds: Kinds) -> String {
        let mut out = String::new();
        let entries = self.entries.clone().map(Vec::into_iter);
        html::write_session(&self.session(), Some(0), entries, kinds, &mut out).unwrap();
        out
    }
}

pub const EVERYTHING: markdown::Options = markdown::Options {
    kinds: Kinds::ALL,
    max_text: None,
};

pub fn entry(kind: Kind) -> Entry {
    Entry {
        line: 2,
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

/// A session with these entries, and with a title and counts of its own.
pub fn case(entries: Option<Vec<Entry>>) -> Case {
    let header = facts(
        Format::GenericJsonl,
        adapters::HEADER.as_bytes(),
        Limits::TRANSCRIPT,
    );
    let body = adapters::manifest(&header.unwrap()).body().clone();
    Case {
        manifest: Manifest::new(body, Some("A title".to_string())).unwrap(),
        links: adapters::links(),
        known: Known::Whole,
        entries,
    }
}

/// What a hostile string is made of.
const PARTS: &[&str] = &[
    "~~~",
    "~~~~~",
    "|",
    "| a | b |\n|---|---|\n",
    "---",
    "\n---\n",
    "===",
    "# ",
    "\n# x\n",
    "- ",
    "> ",
    "1. ",
    "    ",
    "\n    ",
    "<script>alert(1)</script>",
    "<script",
    "</pre>",
    "</code>",
    "</style>",
    "</title>",
    "</details>",
    "<style>",
    "-->",
    "<!-- x -->",
    "<!--",
    "<![CDATA[x]]>",
    "<?php ?>",
    "<b>",
    "<",
    ">",
    "&",
    "&amp;",
    "&#x3c;",
    "&lt;b&gt;",
    "&copy",
    "\"",
    "'",
    "\" onload=\"x",
    "@name",
    "@a/b",
    "#1",
    "!1",
    "$1",
    "https://evil.example/a?b=c&d",
    "www.evil.example",
    "a@evil.example",
    ":smile:",
    "[x](https://evil.example)",
    "![x](y)",
    "[x]: /y",
    "**b**",
    "~~s~~",
    "_e_",
    "\\",
    "\\`",
    "\\u{1b}",
    "[x] ",
    "\r",
    "\n",
    "\r\n",
    "\n\r",
    "\n\n",
    "\t",
    "\n\t",
    " ",
    "  ",
    "       ",
    "\u{200c}",
    "\u{200d}",
    "\u{ad}",
    "\u{180e}",
    "\u{200b}",
    "\u{2060}",
    "\u{fffb}",
    "\u{fe0f}",
    "\u{e0001}",
    "\u{1f3f4}\u{e0067}\u{e007f}",
    "\u{2028}",
    "\u{2029}",
    "\u{feff}",
    "\u{61c}",
    "\u{200e}",
    "\u{200f}",
    "\u{202a}",
    "\u{202e}",
    "\u{2066}",
    "\u{2069}",
    "\u{2027}",
    "\u{202f}",
    "\u{2065}",
    "\u{206a}",
    "\u{a0}",
    "\u{301}",
    "\u{5d0}\u{5d1}",
    "\u{1f600}",
    "\u{1f468}\u{200d}\u{1f4bb}",
    "\u{fffe}",
    "\u{10ffff}",
    "\u{ff40}",
    "word",
    "a",
    "é",
];

/// The lengths of runs of backticks: the usual ones, and those around the limits of cmark-gfm.
const RUNS: &[usize] = &[
    1, 2, 3, 4, 5, 6, 7, 8, 1, 2, 3, 4, 5, 6, 7, 8, 78, 79, 80, 81, 160, 254, 255, 256, 300,
];

/// A string that tries to get out of the place where it is shown, made of up to `size` parts.
pub fn hostile(rng: &mut Rng, size: usize) -> String {
    match rng.below(12) {
        0 => return String::new(),
        1 => return " ".repeat(1 + rng.below(4)),
        2 => return (*rng.pick(&["\n", "\t \r\n", "\r", "`", " `", "` ", "\n\n"])).to_string(),
        _ => {}
    }
    let mut text = String::new();
    for _ in 0..=rng.below(size) {
        match rng.below(8) {
            0 | 1 => text.push_str(&"`".repeat(*rng.pick(RUNS))),
            // A line that closes a fence, if it is long enough.
            2 => text.push_str(&format!("\n{}\n", "`".repeat(*rng.pick(RUNS)))),
            3 => text.push(char::from_u32(rng.below(0xa0) as u32).unwrap()),
            _ => text.push_str(rng.pick(PARTS)),
        }
    }
    text
}

fn maybe<T>(rng: &mut Rng, make: impl FnOnce(&mut Rng) -> T) -> Option<T> {
    (!rng.one_in(4)).then(|| make(rng))
}

fn hostile_json(rng: &mut Rng, size: usize, depth: usize) -> Json {
    match rng.below(if depth == 0 { 4 } else { 7 }) {
        0 => Json::Null,
        1 => Json::Bool(rng.one_in(2)),
        2 => Json::Number("-1.50e3".to_string()),
        3 => Json::String(hostile(rng, size)),
        4 => Json::Array(
            (0..rng.below(3))
                .map(|_| hostile_json(rng, size, depth - 1))
                .collect(),
        ),
        _ => {
            let members = 0..1 + rng.below(3);
            let member = |_| (hostile(rng, size), hostile_json(rng, size, depth - 1));
            Json::Object(members.map(member).collect())
        }
    }
}

fn moment(rng: &mut Rng) -> Moment {
    let text = format!(
        "20{:02}-09-29T17:{:02}:18{}Z",
        rng.below(100),
        rng.below(60),
        rng.pick(&["", ".5", ".007"])
    );
    Moment::parse(&text).unwrap()
}

/// An entry with a hostile string in every position, or nothing there.
pub fn hostile_entry(rng: &mut Rng, size: usize) -> Entry {
    let kind = *rng.pick(&[Kind::Prompt, Kind::Tool, Kind::Tool, Kind::Response]);
    let statuses = [
        Status::Pending,
        Status::Success,
        Status::Failure,
        Status::Cancelled,
        Status::Unknown,
    ];
    let has_tool = kind == Kind::Tool && !rng.one_in(8);
    Entry {
        line: 1 + rng.below(5000) as u64,
        id: maybe(rng, |rng| hostile(rng, size)),
        kind,
        at: maybe(rng, moment),
        end: maybe(rng, moment),
        text: maybe(rng, |rng| hostile(rng, size)),
        tool: has_tool.then(|| Tool {
            name: maybe(rng, |rng| hostile(rng, size)),
            args: maybe(rng, |rng| hostile_json(rng, size, 3)),
            summary: maybe(rng, |rng| hostile(rng, size)),
            result: maybe(rng, |rng| hostile(rng, size)),
            status: *rng.pick(&statuses),
        }),
        files: (0..rng.below(4)).map(|_| hostile(rng, size)).collect(),
        shell: rng.one_in(2),
        // No page shows it. The mark is looked for.
        cwd: Some(format!("{CWD_MARK}{}", hostile(rng, size)).into()),
        tokens: maybe(rng, |rng| rng.next() >> 20),
    }
}

/// Stands in the working directory of every generated entry and nowhere else.
pub const CWD_MARK: &str = "/working/directory/";

/// A title that a manifest takes, as hostile as it can be.
fn hostile_title(rng: &mut Rng, size: usize) -> Option<String> {
    let mut title = hostile(rng, size);
    title.retain(|c| !matches!(c, '\0'..='\u{1f}' | '\u{7f}'));
    let start = title.trim_start_matches(' ');
    let end = start.floor_char_boundary(200);
    let title = start[..end].trim_end_matches(' ');
    (!title.is_empty()).then(|| title.to_string())
}

/// A session with hostile strings of up to `size` parts, and up to `size` entries.
pub fn hostile_case(rng: &mut Rng, size: usize) -> Case {
    let header = facts(
        Format::GenericJsonl,
        adapters::HEADER.as_bytes(),
        Limits::TRANSCRIPT,
    );
    let mut facts = header.unwrap();
    let native = *rng.pick(&["s", "--._-", "_a_", "...", "www.evil.example", "__proto__"]);
    facts.session = SessionKey::new(&format!("a:{native}")).unwrap();
    let field = |rng: &mut Rng| {
        let text = hostile(rng, size);
        Provider::clean(&format!(
            "{}{text}",
            rng.pick(&["", "a@name:", "www.evil.example"])
        ))
    };
    let fields = [(); 4].map(|()| field(rng));
    let [agent, client, model, version] = fields.each_ref().map(Option::as_deref);
    facts.provider = Provider::new("a", agent, client, model, version).unwrap();
    let time = |seconds| Time::new(seconds).unwrap();
    let ended = 1 + rng.next() % 99_999_999_999;
    facts.times = maybe(rng, |rng| Times {
        started: time(rng.next() % ended),
        ended: time(ended),
    });
    let count = |rng: &mut Rng| {
        let bits = rng.below(53);
        rng.next() >> 11 >> bits
    };
    facts.prompts = count(rng);
    facts.tools = count(rng);
    facts.responses = rng.below(3) as u64;
    facts.tokens = maybe(rng, count);
    let body = adapters::manifest(&facts).body().clone();
    let title = hostile_title(rng, size);
    let mut links = adapters::links();
    links.truncate(rng.below(3));
    links.extend(links.first().cloned());
    Case {
        manifest: Manifest::new(body, title).unwrap(),
        links,
        known: Known::Whole,
        entries: maybe(rng, |rng| {
            (0..rng.below(size + 1))
                .map(|_| hostile_entry(rng, size))
                .collect()
        }),
    }
}

/// Makes `count` hostile sessions and asks `problems` what is wrong with each. The smallest size that fails, found by
/// halving, is reported with its seed.
pub fn check_hostile(count: u64, problems: impl Fn(&[Case]) -> Vec<Option<String>>) {
    let size_of = |seed: u64| 1 + seed as usize % 12;
    let make = |seed, size| hostile_case(&mut Rng::new(seed), size);
    let cases: Vec<Case> = (0..count).map(|seed| make(seed, size_of(seed))).collect();
    let found = problems(&cases);
    assert_eq!(found.len(), cases.len());
    let Some(seed) = found.iter().position(Option::is_some) else {
        return;
    };
    let (mut size, mut problem) = (size_of(seed as u64), found[seed].clone().unwrap());
    let mut half = size / 2;
    while half > 0 {
        if let Some(smaller) = problems(&[make(seed as u64, half)]).remove(0) {
            (size, problem) = (half, smaller);
        }
        half /= 2;
    }
    panic!("seed {seed}, size {size}: {problem}");
}

/// The first place where two lists differ.
pub fn difference(got: &[String], expected: &[String]) -> Option<String> {
    let at = (0..got.len().max(expected.len())).find(|&at| got.get(at) != expected.get(at))?;
    Some(format!(
        "item {at} is {:?}, expected {:?}",
        got.get(at),
        expected.get(at)
    ))
}

/// Runs a program of the dev shell on `input`. It is an error when it is missing: a check that did not run is not one
/// that passed.
fn run(program: &str, args: &[&str], input: &[u8]) -> String {
    let mut child = Command::new(program)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap_or_else(|error| panic!("cannot run {program}, which the dev shell has: {error}"));
    let mut stdin = child.stdin.take().unwrap();
    let output = thread::scope(|scope| {
        scope.spawn(move || stdin.write_all(input).unwrap());
        child.wait_with_output().unwrap()
    });
    assert!(output.status.success(), "{program}: {}", output.status);
    String::from_utf8(output.stdout).unwrap()
}

/// What cmark-gfm finds in a Markdown text, with its extensions on and raw HTML allowed: `start <node>`,
/// `end <node>`, `text <text>`, `code <text>`, `block <info> <text>`.
pub fn markdown_events(markdown: &str) -> Vec<String> {
    let args = include_str!("../cmark-gfm.args").split_whitespace();
    let args: Vec<&str> = args.collect();
    let xml = run("cmark-gfm", &args, markdown.as_bytes());
    let mut events: Vec<String> = Vec::new();
    let mut is_after_text = false;
    let mut rest = xml.as_str();
    while let Some(start) = rest.find('<') {
        let end = rest.find('>').unwrap();
        let tag = &rest[start + 1..end];
        rest = &rest[end + 1..];
        let (name, attributes) = tag.split_once(' ').unwrap_or((tag, ""));
        let Some(attributes) = attributes.strip_suffix("xml:space=\"preserve\"") else {
            is_after_text = false;
            match tag.strip_prefix('/') {
                Some(name) => events.push(format!("end {name}")),
                None => events.push(format!("start {tag}")),
            }
            continue;
        };
        let (text, after) = rest.split_once(&format!("</{name}>")).unwrap();
        rest = after;
        let text = text
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&quot;", "\"")
            .replace("&amp;", "&");
        // cmark cuts a text into several nodes.
        if name == "text" && is_after_text {
            events.last_mut().unwrap().push_str(&text);
        } else {
            let name = [name, attributes.trim_end()].join(" ");
            events.push(format!("{} {text}", name.trim_end()));
        }
        is_after_text = name == "text";
    }
    assert!(events.len() > 4, "no document");
    // The XML declaration, the document type, the document and its end.
    events.drain(..3);
    assert_eq!(events.pop().as_deref(), Some("end document"));
    events
}

/// What Python's parser finds in each HTML document (`tests/html_events.py`). Line feeds of ours between two tags are
/// left out.
pub fn html_events(documents: &[String]) -> Vec<Vec<String>> {
    let mut input = Vec::new();
    for document in documents {
        assert!(!document.contains('\0'));
        input.extend(document.bytes());
        input.push(0);
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/html_events.py");
    let output = run("python3", &["-I", script], &input);
    let events = |line: &str| {
        let events = parse_json(line);
        let events = events.as_array().unwrap().iter();
        events
            .map(|event| event.as_str().unwrap().to_string())
            .filter(|event| event != "text \n")
            .collect()
    };
    output.lines().map(events).collect()
}

/// The first and the last of each range of characters that ARCHITECTURE section 7.6 has written as `\u{…}`, but for the
/// line feed and the tab among the first.
pub const HIDDEN: &[(u32, u32)] = &[
    (0, 0x1f),
    (0x7f, 0x9f),
    (0xad, 0xad),
    (0x61c, 0x61c),
    (0x180e, 0x180e),
    (0x200b, 0x200b),
    (0x200e, 0x200f),
    (0x2028, 0x202e),
    (0x2060, 0x2064),
    (0x2066, 0x2069),
    (0xfeff, 0xfeff),
    (0xfff9, 0xfffb),
    (0xe0000, 0xe007f),
];

/// A text for each end of each range and for the characters just outside, with what the pages show for it.
pub fn edges() -> Vec<(String, String)> {
    let mut edges = Vec::new();
    for &(first, last) in HIDDEN {
        let is_control = |code: u32| (9..=13).contains(&code);
        for (code, is_hidden) in [
            (first.wrapping_sub(1), false),
            (first, true),
            (last, true),
            (last + 1, false),
        ] {
            // Before the first one there is none, and before U+2066 stands U+2065, which nothing is assigned to.
            let Some(c) = char::from_u32(code).filter(|_| !is_control(code)) else {
                continue;
            };
            let shown = if is_hidden {
                format!("\\u{{{code:x}}}")
            } else {
                c.to_string()
            };
            edges.push((format!("a{c}b"), format!("a{shown}b")));
        }
    }
    // What scripts and emoji need: joiners, variation selectors.
    for c in [
        '\u{200c}',
        '\u{200d}',
        '\u{fe00}',
        '\u{fe0f}',
        '\u{e0100}',
        '\u{e01ef}',
        '\u{180b}',
        '\u{180d}',
    ] {
        edges.push((format!("a{c}b"), format!("a{c}b")));
    }
    edges
}

/// `text` with the characters of ARCHITECTURE section 7.6 made visible, one at a time.
pub fn visible(text: &str) -> String {
    let text = text.replace("\r\n", "\n").replace('\r', "\n");
    let mut out = String::new();
    for c in text.chars() {
        let code = c as u32;
        let is_hidden = !matches!(c, '\n' | '\t')
            && HIDDEN
                .iter()
                .any(|&(first, last)| (first..=last).contains(&code));
        if is_hidden {
            out.push_str(&format!("\\u{{{code:x}}}"));
        } else {
            out.push(c);
        }
    }
    out
}

/// `json`, which `write` made, with the characters of ARCHITECTURE section 7.6 as JSON escapes.
pub fn visible_json(json: &str) -> String {
    let mut out = String::new();
    for c in json.chars() {
        let code = c as u32;
        let is_hidden = HIDDEN
            .iter()
            .any(|&(first, last)| (first..=last).contains(&code));
        match code {
            _ if !is_hidden => out.push(c),
            0..=0xffff => out.push_str(&format!("\\u{code:04x}")),
            _ => {
                let (high, low) = ((code - 0x1_0000) >> 10, (code - 0x1_0000) & 0x3ff);
                out.push_str(&format!("\\u{:04x}\\u{:04x}", 0xd800 + high, 0xdc00 + low));
            }
        }
    }
    out
}

/// For each pair of a block as a reader finds it and the arguments that were stored: why Python's JSON parser does not
/// find the same value in both, or why the block has a character that is not shown (`tests/same_json.py`).
pub fn json_problems(pairs: &[(String, String)]) -> Vec<Option<String>> {
    let mut input = Vec::new();
    for text in pairs.iter().flat_map(|(shown, stored)| [shown, stored]) {
        assert!(!text.contains('\0'));
        input.extend(text.bytes());
        input.push(0);
    }
    let script = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/same_json.py");
    let output = run("python3", &["-I", script], &input);
    let problems = output
        .lines()
        .map(|line| (line != "same").then(|| line.to_string()));
    let problems: Vec<_> = problems.collect();
    assert_eq!(problems.len(), pairs.len());
    problems
}

/// Each block of arguments of the case, as a reader finds them, with the arguments that were stored.
pub fn argument_pairs(case: &Case, blocks: Vec<String>) -> Vec<(String, String)> {
    let entries = case.entries.iter().flatten();
    let stored: Vec<String> = entries
        .filter_map(|entry| entry.tool.as_ref()?.args.as_ref().map(write))
        .collect();
    assert_eq!(blocks.len(), stored.len(), "one block for each");
    blocks.into_iter().zip(stored).collect()
}

/// The first problem of each of `count` cases, when `owners` says to which case each problem belongs.
pub fn by_case(
    count: usize,
    owners: &[usize],
    problems: Vec<Option<String>>,
) -> Vec<Option<String>> {
    let mut found = vec![None; count];
    for (&owner, problem) in owners.iter().zip(problems) {
        found[owner] = found[owner].take().or(problem);
    }
    found
}

/// A text of ours for a text that shows nothing on a line.
pub fn word_for(text: &str) -> Option<&'static str> {
    if text.is_empty() {
        Some("(empty)")
    } else if text.trim_matches([' ', '\t', '\r', '\n']).is_empty() {
        Some("(only spaces)")
    } else {
        None
    }
}

/// `2026-09-29T17:38:18Z` as the pages write it.
pub fn readable_time(rfc3339: &str) -> String {
    let (date, time) = rfc3339.trim_end_matches('Z').split_once('T').unwrap();
    format!("{date} {time} UTC")
}

/// A number with a comma between each three digits, counted from the end.
pub fn grouped(number: u64) -> String {
    let digits = number.to_string().into_bytes();
    let groups: Vec<_> = digits
        .rchunks(3)
        .rev()
        .map(|group| String::from_utf8(group.to_vec()).unwrap())
        .collect();
    groups.join(",")
}

/// What a page says of a fact.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Said {
    Ours(String),
    Text(String),
    Commits(Vec<String>),
}

/// Facts of a page by name, in their order.
pub type Facts = Vec<(&'static str, Said)>;

/// The parent of a session, with every kind of character that a native ID can have.
pub const PARENT: &str = "a:-p_1_.x-";

/// Every way in which a session belongs to others, and the facts that a page has to show of it below `Session ID`: who started
/// it, and how many it started (`None` is not counted).
pub fn families() -> Vec<(Case, Option<u64>, Facts)> {
    let native = PARENT.trim_start_matches("a:");
    let with_parent = format!("\"parent\":\"{native}\",\"session\"");
    let with_parent = adapters::HEADER.replace("\"session\"", &with_parent);
    let mut all = Vec::new();
    for (header, parent) in [(adapters::HEADER, None), (&*with_parent, Some(PARENT))] {
        for (started, words) in [
            (Some(0), None),
            (Some(1), Some("started 1 session")),
            (Some(1_234), Some("started 1,234 sessions")),
            (None, Some("not counted, because the register is too large")),
        ] {
            let header = facts(Format::GenericJsonl, header.as_bytes(), Limits::TRANSCRIPT);
            let mut one = case(Some(vec![entry(Kind::Prompt)]));
            one.manifest = adapters::manifest(&header.unwrap());
            let parent = parent.map(|key| ("Started by", Said::Text(key.to_string())));
            let words = words.map(|words| ("Sub-sessions", Said::Ours(words.to_string())));
            all.push((one, started, parent.into_iter().chain(words).collect()));
        }
    }
    all
}

/// The facts that a page has to show, read from the AgentSession view of the session, so that the two agree.
pub fn expected_facts(case: &Case) -> Facts {
    let view = case.view();
    let text = |value: &Json| value.as_str().map(|text| Said::Text(text.to_string()));
    let at = |path: &[&str]| {
        path.iter()
            .fold(&view, |value, key| value.get(key).unwrap())
            .clone()
    };
    let time = |key: &str| {
        let time = at(&[key]);
        Some(Said::Ours(readable_time(time.as_str()?)))
    };
    let number = |key: &str| at(&["metrics", key]).as_u64();
    let commits = at(&["links"]);
    let commits = commits.as_array().unwrap().iter();
    let commits = commits.map(|link| link.get("ref").unwrap().as_str().unwrap().to_string());
    let linked = match case.known {
        Known::Part if case.links.is_empty() => {
            Said::Ours("none that this version can read".to_string())
        }
        Known::Whole | Known::Part => Said::Commits(commits.collect()),
        Known::NotRead => Said::Ours("not read, because the register is too large".to_string()),
    };
    let unread = matches!(case.known, Known::Part).then(|| {
        Said::Ours("some records of links are of a newer format and may be about this session: update gitregister to read them".to_string())
    });
    let stats = case.manifest.body().stats();
    let plural = |count: u64, noun: &str| {
        let end = if count == 1 { "" } else { "s" };
        format!("{} {noun}{end}", grouped(count))
    };
    let steps = format!(
        "{} ({}, {}, {})",
        grouped(number("steps").unwrap()),
        plural(stats.prompts(), "prompt"),
        plural(stats.tools(), "tool call"),
        plural(stats.responses(), "response"),
    );
    let transcript = match at(&["access", "transcriptAvailable"]) {
        Json::Bool(true) => "included",
        _ => "not available here, so this is a summary",
    };
    let session = format!(
        "{}:{}",
        at(&["provider", "kind"]).as_str().unwrap(),
        at(&["origin", "nativeId"]).as_str().unwrap()
    );
    let status = at(&["statusLabel"]).as_str().unwrap().to_string();
    [
        ("Agent", text(&at(&["provider", "label"]))),
        ("Model", text(&at(&["provider", "model"]))),
        ("Client", text(&at(&["provider", "client"]))),
        ("Version", text(&at(&["provider", "version"]))),
        ("Status", Some(Said::Ours(status))),
        ("Started", time("startedAt")),
        ("Ended", time("endedAt")),
        (
            "Active time",
            number("activeDurationMs").map(|ms| Said::Ours(length(ms))),
        ),
        ("Steps", Some(Said::Ours(steps))),
        (
            "Tokens",
            number("tokens").map(|tokens| Said::Ours(grouped(tokens))),
        ),
        ("Linked commits", Some(linked)),
        ("Unread links", unread),
        ("Transcript", Some(Said::Ours(transcript.to_string()))),
        ("Session", Some(Said::Text(session))),
        ("Session ID", text(&at(&["id"]))),
    ]
    .into_iter()
    .filter_map(|(name, said)| Some((name, said?)))
    .collect()
}

/// A length of time as the pages write it.
pub fn length(millis: u64) -> String {
    let mut words = String::new();
    let mut left = millis;
    for (unit, size) in [(" h ", 3_600_000), (" min ", 60_000)] {
        if left >= size {
            words += &format!("{}{unit}", grouped(left / size));
            left %= size;
        }
    }
    match (left / 1000, left % 1000) {
        (0, 0) if !words.is_empty() => {}
        (seconds, 0) => words += &format!("{seconds} s"),
        (seconds, millis) => words += &format!("{seconds}.{millis:03} s"),
    }
    words.trim_end().to_string()
}

/// The word in the heading of an entry.
pub fn kind_word(kind: &str) -> &'static str {
    match kind {
        "prompt" => "Prompt",
        "tool" => "Tool call",
        "response" => "Response",
        _ => panic!("another kind"),
    }
}

/// Has room for a number of bytes.
pub struct Full(usize);

impl fmt::Write for Full {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.0 = self.0.checked_sub(text.len()).ok_or(fmt::Error)?;
        Ok(())
    }
}

/// Checks that `write` fails whenever the page does not fit, wherever its end is.
pub fn check_errors(write: impl Fn(&Case, &mut Full) -> fmt::Result) {
    let mut rng = Rng::new(1);
    let mut case = case(Some(Vec::new()));
    for kind in [Kind::Prompt, Kind::Tool, Kind::Response] {
        case.entries.as_mut().unwrap().push(Entry {
            id: Some("`".repeat(90)),
            text: Some("a\u{1b}<b>\tc\n".to_string()),
            files: vec!["/x".to_string()],
            ..entry(kind)
        });
    }
    let entries = case.entries.as_mut().unwrap();
    entries[1].tool = Some(Tool {
        name: Some(" ".to_string()),
        args: Some(hostile_json(&mut rng, 3, 2)),
        summary: Some("&".to_string()),
        result: Some(String::new()),
        status: Status::Failure,
    });
    let has_room = |room| write(&case, &mut Full(room)).is_ok();
    let size = (0..100_000).find(|&room| has_room(room)).unwrap();
    assert!(size > 500, "the page is only {size} bytes long");
    assert!((0..100).all(|more| has_room(size + more)));
}

/// Gives prompts whose text is `MARK`, and counts them.
#[derive(Clone)]
pub struct Source {
    left: usize,
    given: Rc<Cell<usize>>,
}

const MARK: &str = "the text of an entry";

impl Iterator for Source {
    type Item = Entry;

    fn next(&mut self) -> Option<Entry> {
        self.left = self.left.checked_sub(1)?;
        self.given.set(self.given.get() + 1);
        Some(Entry {
            text: Some(MARK.to_string()),
            ..entry(Kind::Prompt)
        })
    }
}

/// Counts the entries written, and the most that had been read and not written.
pub struct Sink {
    given: Rc<Cell<usize>>,
    before: usize,
    written: usize,
    waiting: usize,
}

impl fmt::Write for Sink {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.written += text.matches(MARK).count();
        let read = self.given.get().saturating_sub(self.before);
        self.waiting = self.waiting.max(read.saturating_sub(self.written));
        Ok(())
    }
}

/// Checks that `write` has written each entry before it reads the next, and reads each twice: first for the active
/// time, which stands before the entries.
pub fn check_lazy(write: impl Fn(&Case, Source, &mut Sink) -> fmt::Result) {
    let given = Rc::new(Cell::new(0));
    let source = Source {
        left: 1000,
        given: Rc::clone(&given),
    };
    let mut sink = Sink {
        given: Rc::clone(&given),
        before: 1000,
        written: 0,
        waiting: 0,
    };
    write(&case(None), source, &mut sink).unwrap();
    assert_eq!((given.get(), sink.written), (2000, 1000));
    assert!(sink.waiting <= 1, "{} entries waited", sink.waiting);
}
