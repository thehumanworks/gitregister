//! The pages of the local viewer (ARCHITECTURE section 5.12), read back by the parser of Python's standard library where
//! what a browser makes of them matters.

#[path = "../support/mod.rs"]
mod support;

mod bounds;
mod commits;
mod family;
mod inert;
mod log;
mod search;
mod style;
mod summary;

use register_adapters::{Entry, Kind, Links};
use register_core::http::View;
use register_core::ledger::Ledger;
use register_core::query::{SessionFacts, session_facts};
use register_core::record::{Body, Manifest, Record};
use register_render::html::viewer::{Content, Register, SessionPage, session_page};
use support::{Case, case, entry, html_events};

/// What a ledger says of a session with this manifest alone.
fn facts(manifest: &Manifest) -> SessionFacts {
    let mut ledger = Ledger::new();
    let record = Record::new(Body::Session(manifest.entry().clone())).unwrap();
    assert!(ledger.insert(record));
    session_facts(&ledger, manifest.body().session())
}

/// The page of a session whose transcript is here, for this query.
fn session(case: &Case, query: &str) -> String {
    let mut out = String::new();
    let page = SessionPage {
        facts: &facts(&case.manifest),
        content: Content::Here(&case.manifest),
        links: Links::Whole(&case.links),
        started: Some(0),
        view: &View::parse(query).unwrap(),
        register: Register::default(),
    };
    let entries = case.entries.clone().map(Vec::into_iter);
    session_page(&page, entries, &mut out).unwrap();
    out
}

/// Prompts with these texts.
fn prompts(texts: &[&str]) -> Case {
    let prompt = |text: &&str| Entry {
        text: Some(text.to_string()),
        ..entry(Kind::Prompt)
    };
    case(Some(texts.iter().map(prompt).collect()))
}

/// The part of a page that has the entries.
fn articles(page: &str) -> &str {
    let start = page.find("<article").unwrap_or(page.len());
    let end = page.rfind("</article>\n").map(|at| at + 11);
    &page[start..end.unwrap_or(start)]
}

/// The numbers of the entries of a page.
fn numbers(page: &str) -> Vec<usize> {
    let entries = page.split(" id=\"e").skip(1);
    entries
        .map(|rest| rest.split('"').next().unwrap().parse().unwrap())
        .collect()
}

fn events(page: &str) -> Vec<String> {
    html_events(&[page.to_string()]).remove(0)
}

/// The text between two parts of a page that stand there once.
fn between<'p>(page: &'p str, start: &str, end: &str) -> &'p str {
    assert_eq!(page.matches(start).count(), 1, "{start} in {page}");
    let (_, rest) = page.split_once(start).unwrap();
    rest.split_once(end).unwrap().0
}

/// The address of the page of the session of `case`, as a page of a session has it.
fn address(case: &Case) -> String {
    let id = case.manifest.body().session().id();
    format!("../../view/session/{}", id.as_str())
}
