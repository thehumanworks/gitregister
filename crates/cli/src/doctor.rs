//! `doctor`: looks at the installation and the store, and says how to fix what is wrong. It changes nothing.

mod checks;
mod facts;
mod hooks;

use register_core::json::Json;
use register_render::terminal::{Colour, Safe};

use crate::machine::Machine;
use crate::output::{Answer, Status};
use checks::{Check, Outcome};

/// The answer of `gitregister doctor`.
pub fn run(machine: &mut impl Machine, program: &str, colour: bool) -> Answer {
    let facts = facts::gather(machine, program);
    let checks = facts.checks(program);
    let has_failed = |check: &Check| matches!(check.outcome, Outcome::Fail { .. });
    Answer {
        lines: checks
            .iter()
            .flat_map(|check| lines(check, colour))
            .collect(),
        json: vec![(
            "checks".to_string(),
            Json::Array(checks.iter().map(json).collect()),
        )],
        problem: None,
        status: if facts.ref_lock().is_some() {
            Status::Failed
        } else if checks.iter().any(has_failed) {
            Status::No
        } else {
            Status::Done
        },
        ..Answer::done(Vec::new())
    }
}

/// The word for an outcome, its colour, what was found and the fix.
fn parts(outcome: &Outcome) -> (&'static str, Option<Colour>, &str, Option<&str>) {
    match outcome {
        Outcome::Ok(found) => ("ok", Some(Colour::Green), found, None),
        Outcome::Warn { found, fix } => ("warn", Some(Colour::Yellow), found, Some(fix)),
        Outcome::Fail { found, fix } => ("fail", Some(Colour::Red), found, Some(fix)),
        Outcome::Skip(why) => ("skip", None, why, None),
    }
}

fn lines(check: &Check, colour: bool) -> Vec<Safe> {
    let (word, paint, found, fix) = parts(&check.outcome);
    let mut line = Safe::escape(word);
    if let Some(paint) = paint.filter(|_| colour) {
        line = line.painted(paint);
    }
    let gap = 6usize.saturating_sub(word.len());
    line.push(&Safe::escape(&format!(
        "{:gap$}{:<12} {found}",
        "", check.name
    )));
    let mut lines = vec![line];
    lines.extend(fix.map(|fix| Safe::escape(&format!("      fix: {fix}"))));
    lines
}

fn json(check: &Check) -> Json {
    let (word, _, found, fix) = parts(&check.outcome);
    let text = |text: &str| Json::String(text.to_string());
    let member = |name: &str, value| (name.to_string(), value);
    let mut members = vec![
        member("check", text(check.name)),
        member("result", text(word)),
        member("found", text(found)),
    ];
    members.extend(fix.map(|fix| member("fix", text(fix))));
    Json::Object(members)
}
