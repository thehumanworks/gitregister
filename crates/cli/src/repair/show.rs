//! The words and the JSON of `repair`.

use register_core::json::Json;
use register_render::terminal::Safe;

use super::{Remaining, Step};
use crate::output::{Answer, Status, object};
use crate::words::things;

pub fn answer(steps: &[Step]) -> Answer {
    let remaining: usize = steps.iter().map(|step| step.remaining.len()).sum();
    let remaining = u64::try_from(remaining).unwrap_or(u64::MAX);
    let verb = if remaining == 1 { "remains" } else { "remain" };
    Answer {
        lines: steps.iter().flat_map(lines).collect(),
        json: vec![(
            "steps".to_string(),
            Json::Array(steps.iter().map(json).collect()),
        )],
        page: None,
        warning: None,
        notes: Vec::new(),
        git: Vec::new(),
        problem: (remaining > 0).then(|| {
            format!(
                "{} {verb} that 'repair' cannot put right. The output says what to do about each.",
                things(remaining, "thing")
            )
        }),
        status: match remaining {
            0 => Status::Done,
            _ => Status::Failed,
        },
    }
}

fn lines(step: &Step) -> Vec<Safe> {
    let first = format!("{:<10}  {}", step.name, step.done);
    let remaining = step.remaining.iter().map(|Remaining { what, advice }| {
        format!("  remains: {}; {advice}", what.trim_end_matches('.'))
    });
    let lines = [first].into_iter().chain(remaining);
    lines.map(|line| Safe::escape(&line)).collect()
}

fn json(step: &Step) -> Json {
    let text = |text: &str| Json::String(text.to_string());
    let remaining = step
        .remaining
        .iter()
        .map(|Remaining { what, advice }| object([("what", text(what)), ("advice", text(advice))]));
    object([
        ("step", text(step.name)),
        ("done", text(&step.done)),
        ("remaining", Json::Array(remaining.collect())),
    ])
}
