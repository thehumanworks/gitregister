//! FORMATS section 8. No title, prompt, rule or replaced value goes into either form.
use super::Done;
use crate::fetch::fail;
use crate::output::{Answer, integer, object};
use crate::purge::{
    Visited,
    report::{member, members, of_remote},
};
use crate::view::text;
use crate::words::things;
use register_core::json::Json;
use register_core::sync::scrub::{Item, Outcome};
use register_render::terminal::Safe;

fn snapshot(item: &Item, lines: &mut Vec<String>) -> Json {
    let id = item.snapshot.as_str();
    let result = match item.outcome {
        Outcome::Changed(_) => "changed",
        Outcome::Unchanged => "unchanged",
        Outcome::Removed => "removed",
        Outcome::NotHere => "not here",
    };
    let mut fields = vec![("snapshot", text(id)), ("result", text(result))];
    let mut line = format!("{id}  {result}");
    if let Some(new) = item.replacement() {
        let next = new.manifest.snapshot_id().as_str();
        let count = new.manifest.body().stats().redactions();
        fields.extend([("replacedBy", text(next)), ("redactions", integer(count))]);
        line.push_str(&format!("  {next}  ({} replaced)", things(count, "value")));
    }
    if let Some(from) = item.from {
        fields.push(("from", text(from)));
        line.push_str(&format!("  from {from}"));
    }
    lines.push(line);
    members(fields)
}

pub(super) fn answer(done: &Done, is_dry: bool, program: &str) -> Answer {
    let key = done.session.as_str();
    let verb = if is_dry { "would scrub" } else { "scrub" };
    let mut lines = vec![format!("{verb}  {key}")];
    let snapshots = done
        .snapshots
        .iter()
        .map(|item| snapshot(item, &mut lines))
        .collect();
    let mut problems = done.problems.clone();
    let mut notes = Vec::new();
    let mut remotes = Vec::new();
    for one in &done.remotes {
        let row = one.row();
        let sent = match one {
            Visited::Tried(removed) => {
                let received = &removed.done.received;
                if let Some(merge) = &received.merge {
                    notes.extend(merge.notes.clone());
                }
                if !removed.ending.is_over() {
                    problems.push(format!(
                        "{}: {}",
                        received.remote.as_str(),
                        received
                            .problem
                            .as_deref()
                            .unwrap_or(removed.ending.as_str())
                    ));
                }
                !removed.done.sent.transcripts.is_empty()
            }
            _ => false,
        };
        lines.extend(of_remote(&row, is_dry));
        if sent {
            lines.push("  Sent the new transcript.".to_string());
        }
        let mut json = member(&row, is_dry);
        if let Json::Object(fields) = &mut json {
            fields.push(("sent".to_string(), Json::Bool(sent)));
        }
        remotes.push(json);
    }
    let mut fields = vec![
        (
            "session",
            object([("key", text(key)), ("id", text(done.session.id().as_str()))]),
        ),
        ("isDryRun", Json::Bool(is_dry)),
        ("snapshots", Json::Array(snapshots)),
        ("remotes", Json::Array(remotes)),
    ];
    if let Some(path) = &done.source {
        lines.push(format!("The agent's own file stays as it is at {path}."));
        fields.push(("sourceFile", text(path)));
    }
    lines.push("Use the same rules in every clone that still records this session. A clone without the rule can capture the text again.".to_string());
    let mut answer = Answer {
        json: fields
            .into_iter()
            .map(|(key, value)| (key.to_string(), value))
            .collect(),
        notes,
        ..Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
    };
    if !problems.is_empty() {
        let summary = problems.join(" ");
        problems.push(format!("Run '{program} scrub {key}' again to finish."));
        fail(&mut answer, problems, summary);
    }
    answer
}
