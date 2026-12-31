//! What the tests of this crate share. A transcript is private, so a failure names lines, keys, seeds and lengths,
//! and never a value.

#![allow(dead_code)] // allow: each test binary uses a part of this module

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::Arc;

use register_adapters::{Bounded, Facts};
use register_core::ids::{CommitId, Time};
use register_core::json::{self, Json};
use register_core::link::HexWords;
use register_core::record::{
    Manifest, Scope, SessionBody, SessionParts, Stats, StatsParts, TranscriptInfo, derive_title,
};

/// The header with nothing but what it must have.
pub const HEADER: &str = r#"{"gitregister":"transcript","v":1,"provider":"a","session":"s"}"#;

/// A seeded xorshift generator.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        // The state must not be zero; the multiplication spreads neighbouring seeds.
        Rng(seed.wrapping_add(1).wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    pub fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }

    /// A number below `bound`, which must not be zero.
    pub fn below(&mut self, bound: usize) -> usize {
        ((self.next() >> 16) % bound as u64) as usize
    }

    pub fn pick<'a, T>(&mut self, choices: &'a [T]) -> &'a T {
        &choices[self.below(choices.len())]
    }

    pub fn one_in(&mut self, bound: usize) -> bool {
        self.below(bound) == 0
    }
}

/// Runs `holds` for `cases` seeds with a size of up to `max_size`. The smallest size that fails, found by halving,
/// is reported with the seed and what `holds` says, which must not quote the input. A panic counts as a failure.
pub fn check(
    cases: u64,
    max_size: usize,
    holds: impl Fn(&mut Rng, usize) -> Result<(), &'static str>,
) {
    let run = |seed, size| {
        catch_unwind(AssertUnwindSafe(|| holds(&mut Rng::new(seed), size)))
            .unwrap_or(Err("it panicked"))
    };
    for seed in 0..cases {
        let mut size = 1 + seed as usize % max_size;
        let Err(mut problem) = run(seed, size) else {
            continue;
        };
        let mut half = size / 2;
        while half > 0 {
            if let Err(smaller) = run(seed, half) {
                (size, problem) = (half, smaller);
            }
            half /= 2;
        }
        panic!("the property fails for seed {seed}, size {size}: {problem}");
    }
}

/// `Err(problem)` unless `holds`.
pub fn ensure(holds: bool, problem: &'static str) -> Result<(), &'static str> {
    if holds { Ok(()) } else { Err(problem) }
}

/// The JSON value of a text of any length.
pub fn parse_json(text: &str) -> Json {
    let limits = json::Limits {
        max_bytes: usize::MAX,
        max_depth: 64,
    };
    json::parse(text.as_bytes(), limits).expect("valid JSON")
}

/// The path of the first place where two values differ: keys and positions, no values.
pub fn difference(got: &Json, expected: &Json) -> Option<String> {
    let at = |step: String, inner: String| format!("/{step}{inner}");
    match (got, expected) {
        (Json::Object(got), Json::Object(expected)) => {
            for ((key, value), (expected_key, expected_value)) in got.iter().zip(expected) {
                if key != expected_key {
                    return Some(format!("/{expected_key} (another key is here)"));
                }
                if let Some(inner) = difference(value, expected_value) {
                    return Some(at(key.clone(), inner));
                }
            }
            (got.len() != expected.len())
                .then(|| format!(" ({} keys for {})", got.len(), expected.len()))
        }
        (Json::Array(got), Json::Array(expected)) => {
            for (index, (item, expected_item)) in got.iter().zip(expected).enumerate() {
                if let Some(inner) = difference(item, expected_item) {
                    return Some(at(index.to_string(), inner));
                }
            }
            (got.len() != expected.len())
                .then(|| format!(" ({} items for {})", got.len(), expected.len()))
        }
        _ => (got != expected).then(String::new),
    }
}

/// The two commits that every expected view links.
pub fn links() -> Vec<CommitId> {
    [
        "3f786850e387550fdab836ed7e6dc881de23001b",
        "89e6c98d92887913cadf06b2adb97f26cde4849b89e6c98d92887913cadf06b2",
    ]
    .into_iter()
    .map(|id| CommitId::new(id).unwrap())
    .collect()
}

/// The manifest that a capture makes from the facts. A session without a time ended at 1766430000.
pub fn manifest(facts: &Facts) -> Manifest {
    let body = SessionBody::new(SessionParts {
        session: facts.session.clone(),
        parent: facts.parent.clone(),
        provider: facts.provider.clone(),
        started: facts.times.map(|times| times.started),
        ended: facts
            .times
            .map_or(Time::new(1_766_430_000).unwrap(), |times| times.ended),
        stats: Stats::new(StatsParts {
            prompts: facts.prompts,
            responses: facts.responses,
            tools: facts.tools,
            redactions: 0,
            tokens: facts.tokens,
        })
        .unwrap(),
        transcript: TranscriptInfo::new(0, "generic-jsonl", &"0".repeat(64)).unwrap(),
        replaces: Vec::new(),
        scope: Scope::Repo,
    })
    .unwrap();
    let title = facts.title.as_deref().and_then(derive_title);
    Manifest::with_prompt(body, title, facts.prompt.clone()).unwrap()
}

fn text_or_null(text: Option<&str>) -> Json {
    text.map_or(Json::Null, |text| Json::String(text.to_string()))
}

fn number(value: u64) -> Json {
    Json::Number(value.to_string())
}

fn words(output: &HexWords) -> Json {
    let words = output.iter().map(|word| Json::String(word.to_string()));
    Json::Array(words.collect())
}

fn time_or_null(time: Option<Time>) -> Json {
    time.map_or(Json::Null, |time| number(time.seconds()))
}

fn object(members: Vec<(&str, Json)>) -> Json {
    let members = members.into_iter();
    Json::Object(
        members
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
    )
}

fn list<T>(bounded: &Bounded<T>, item: impl Fn(&T) -> Json) -> Json {
    Json::Array(bounded.items.iter().map(item).collect())
}

/// Every fact, in the form of the files `*.facts.json`. It names each field, so a new one does not compile here
/// before the fixtures have it.
pub fn facts_json(facts: &Facts) -> Json {
    let Facts {
        session,
        parent,
        provider,
        cwd,
        times,
        prompts,
        responses,
        tools,
        tokens,
        other_lines,
        edits,
        calls,
        directories,
        // Shown by `partial`.
        unpaired: _,
        incomplete_tools: _,
        title,
        prompt,
    } = facts;
    let provider = object(vec![
        ("kind", text_or_null(Some(provider.kind()))),
        ("agent", text_or_null(provider.agent())),
        ("client", text_or_null(provider.client())),
        ("model", text_or_null(provider.model())),
        ("version", text_or_null(provider.version())),
    ]);
    object(vec![
        ("session", text_or_null(Some(session.as_str()))),
        (
            "parent",
            text_or_null(parent.as_ref().map(|key| key.as_str())),
        ),
        ("provider", provider),
        ("cwd", text_or_null(cwd.as_deref())),
        ("started", time_or_null(times.map(|times| times.started))),
        ("ended", time_or_null(times.map(|times| times.ended))),
        ("prompts", number(*prompts)),
        ("responses", number(*responses)),
        ("tools", number(*tools)),
        ("tokens", tokens.map_or(Json::Null, number)),
        ("otherLines", number(*other_lines)),
        (
            "edits",
            list(edits, |edit| {
                object(vec![
                    ("at", time_or_null(edit.at)),
                    ("path", text_or_null(Some(&edit.path))),
                ])
            }),
        ),
        (
            "calls",
            list(calls, |call| {
                object(vec![
                    ("start", time_or_null(call.start)),
                    ("end", time_or_null(call.end)),
                    ("cwd", text_or_null(call.cwd.as_deref())),
                    ("command", text_or_null(call.command.as_deref())),
                    ("output", call.output.as_ref().map_or(Json::Null, words)),
                ])
            }),
        ),
        (
            "directories",
            list(directories, |path: &Arc<str>| text_or_null(Some(path))),
        ),
        ("partial", Json::Bool(facts.is_partial())),
        ("title", text_or_null(title.as_deref())),
        (
            "prompt",
            prompt.as_ref().map_or(Json::Null, |prompt| {
                object(vec![
                    ("start", text_or_null(Some(prompt.start()))),
                    ("bytes", number(prompt.bytes())),
                ])
            }),
        ),
    ])
}
