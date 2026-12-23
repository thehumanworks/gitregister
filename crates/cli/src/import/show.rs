//! The words and the JSON of `import`.

use register_core::ids::SnapshotId;
use register_core::json::Json;
use register_core::record::Scope;
use register_render::terminal::Safe;

use super::{Content, Outcome, Report};
use crate::advice;
use crate::output::{Answer, Status, integer, object};
use crate::words::{digits, size, things};

pub fn answer(report: &Report) -> Answer {
    Answer {
        lines: lines(report)
            .iter()
            .map(|line| Safe::escape(line))
            .collect(),
        json: json(report),
        problem: report.problem.clone(),
        status: match report.problem {
            Some(_) => Status::Failed,
            None => Status::Done,
        },
        ..Answer::done(Vec::new())
    }
}

fn lines(report: &Report) -> Vec<String> {
    let mut first = format!("{}  {}", words(report.outcome), report.session);
    let mut lines = Vec::new();
    if let Some(content) = &report.content {
        first.push_str(&format!("  snapshot {}", short(&content.snapshot)));
        lines.push(about(content, &report.replaces));
    }
    lines.insert(0, first);
    match report.outcome {
        Outcome::Shorter => lines.push(
            "  The file is a beginning of this snapshot, so everything in it is recorded."
                .to_string(),
        ),
        Outcome::Known => lines.push(
            "  This state of the file was recorded before, and then replaced or scrubbed."
                .to_string(),
        ),
        Outcome::Excluded => lines.push(
            "  The session changed a file that register.exclude names. Nothing new is recorded."
                .to_string(),
        ),
        _ => {}
    }
    if report.current > 1 {
        lines.push(format!(
            "  The session has {} current snapshots: the file was rewritten, or read with other rules of redaction, and all are kept.",
            report.current
        ));
    }
    if report.may_be_incomplete {
        lines.push(
            "  The register has records of a newer format, so this may be incomplete. Update gitregister."
                .to_string(),
        );
    }
    lines.extend(advice::of_skipped(&report.skipped_env).map(|line| format!("  {line}")));
    lines
}

fn words(outcome: Outcome) -> &'static str {
    match outcome {
        Outcome::Captured => "captured",
        Outcome::Completed => "completed",
        Outcome::Unchanged | Outcome::Shorter => "unchanged",
        Outcome::Known => "already recorded",
        Outcome::Purged => "purged: not captured",
        Outcome::Excluded => "excluded: not captured",
    }
}

/// The second line: how large, how many redactions, whether the session worked elsewhere too, and what it replaced.
fn about(content: &Content, replaces: &[SnapshotId]) -> String {
    let redactions = match content.redactions {
        0 => "nothing redacted".to_string(),
        number => things(number, "redaction"),
    };
    let mut line = format!("  {}, {redactions}", size(content.bytes));
    let kinds = content.kinds.iter().flatten();
    let kinds: Vec<String> = kinds
        .map(|(kind, number)| format!("{} {kind}", digits(*number)))
        .collect();
    if !kinds.is_empty() {
        line.push_str(&format!(" ({})", kinds.join(", ")));
    }
    if content.scope == Scope::Mixed {
        line.push_str(", mixed scope");
    }
    if !replaces.is_empty() {
        let replaces: Vec<&str> = replaces.iter().map(short).collect();
        line.push_str(&format!(", replaces {}", replaces.join(", ")));
    }
    line
}

/// The start of an ID, as Git shows its own.
fn short(snapshot: &SnapshotId) -> &str {
    snapshot.as_str().get(..12).unwrap_or(snapshot.as_str())
}

fn json(report: &Report) -> Vec<(String, Json)> {
    let text = |text: &str| Json::String(text.to_string());
    let content = report.content.as_ref();
    let kinds = |content: &Content| {
        let Some(kinds) = &content.kinds else {
            return Json::Null;
        };
        let members = kinds
            .iter()
            .map(|(kind, number)| (kind.to_string(), integer(*number)));
        Json::Object(members.collect())
    };
    let member = |of: &dyn Fn(&Content) -> Json| content.map_or(Json::Null, of);
    let names = |names: &mut dyn Iterator<Item = &str>| Json::Array(names.map(text).collect());
    let members = [
        (
            "result",
            text(words(report.outcome).split(':').next().unwrap_or_default()),
        ),
        ("session", text(&report.session)),
        (
            "snapshot",
            member(&|content| text(content.snapshot.as_str())),
        ),
        ("bytes", member(&|content| integer(content.bytes))),
        (
            "redactions",
            member(&|content| {
                object([
                    ("total", integer(content.redactions)),
                    ("byKind", kinds(content)),
                ])
            }),
        ),
        (
            "scope",
            member(&|content| {
                text(match content.scope {
                    Scope::Repo => "repo",
                    Scope::Mixed => "mixed",
                })
            }),
        ),
        (
            "replaces",
            names(&mut report.replaces.iter().map(SnapshotId::as_str)),
        ),
        ("currentSnapshots", integer(report.current as u64)),
        ("mayBeIncomplete", Json::Bool(report.may_be_incomplete)),
        (
            "skippedEnv",
            names(&mut report.skipped_env.iter().map(String::as_str)),
        ),
    ];
    members
        .map(|(name, value)| (name.to_string(), value))
        .into()
}
