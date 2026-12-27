//! What `forge comment` prints. Nothing of an answer is among it but numbers.

use register_core::forge::keeping::{Action, Found};
use register_core::forge::name;
use register_core::json::Json;
use register_core::record::Forge;
use register_render::terminal::Safe;

use super::{Asked, Done, kind};
use crate::output::integer;
use crate::view::{UNKNOWN_CLASSES, present, text};
use crate::words::{digits, things};

pub fn lines(done: &Done, asked: &Asked<'_>, program: &str) -> Vec<Safe> {
    let mut lines: Vec<String> = Vec::new();
    if asked.is_dry {
        lines.extend(done.end.made.body.split('\n').map(str::to_string));
        lines.push(String::new());
    }
    let place = format!(
        "{} {} of {}",
        kind(done.project.forge()),
        done.request,
        done.project
    );
    lines.push(outcome(done, asked, &place, program));
    if done.end.deleted > 0 {
        let further = things(done.end.deleted, "further comment");
        lines.push(match asked.is_dry {
            true => format!("It would delete {further} of its own there."),
            false => format!("It deleted {further} of its own there."),
        });
    }
    if done.end.not_there > 0 {
        let further = things(done.end.not_there, "further comment");
        let (were, them) = match done.end.not_there {
            1 => ("was", "it"),
            _ => ("were", "them"),
        };
        lines.push(format!(
            "{further} of its own {were} not deleted: {} says that there is no such comment. Somebody else deleted {them}, or this login or token may not.",
            name(done.project.forge())
        ));
    }
    if asked.is_dry {
        lines.push("Nothing was written. The same command without --dry-run writes.".to_string());
    }
    if done.has_unknown_classes {
        lines.push(UNKNOWN_CLASSES.to_string());
    }
    lines.iter().map(|line| Safe::escape(line)).collect()
}

/// What became of the comment.
fn outcome(done: &Done, asked: &Asked<'_>, place: &str, program: &str) -> String {
    let own = done.end.made.stamp.records();
    let records = things(own, "record");
    match (done.end.action, asked.is_dry) {
        (Action::Created, false) if !done.end.is_listed => format!(
            "Created the comment on {place}, from {records}, but {} does not list it: somebody deleted it at once, or the list is not up to date yet. The same command again shows which.",
            name(done.project.forge())
        ),
        (Action::Created, false) => format!("Created the comment on {place}, from {records}."),
        (Action::Created, true) => format!("This would be a new comment on {place}."),
        (Action::Replaced, false) => {
            format!("Replaced the text of the comment on {place}, from {records}.")
        }
        (Action::Replaced, true) => {
            format!("This would replace the text of the comment on {place}.")
        }
        (Action::Unchanged, _) => format!("The comment on {place} has this text already."),
        (Action::Left, _) => {
            let mark = done.end.found.as_ref().map(|found| &found.mark);
            let there = mark.and_then(|mark| mark.stamp.as_ref());
            match there {
                Some(there) => {
                    let way_out = match done.held {
                        0 => format!(
                            "Run '{program} fetch {}' to get the others, and then this command again.",
                            done.remote
                        ),
                        held => held_back(held, name(done.project.forge())),
                    };
                    format!(
                        "The comment on {place} was left as it is: it was made from {}, and this clone has {}. {way_out}",
                        things(there.records(), "record"),
                        digits(own)
                    )
                }
                None => format!(
                    "The comment on {place} was left as it is: a newer gitregister wrote it. Update gitregister to replace it."
                ),
            }
        }
    }
}

/// What to do about a comment that was made from more records than count here, when this clone holds back sessions of its
/// commits. It can be of this clone, from before they were held back, so nobody else need have those records.
fn held_back(sessions: usize, forge: &str) -> String {
    let (its, it, was, digits) = match sessions {
        1 => ("its", "it", "it was", "its digits"),
        _ => ("their", "them", "they were", "their digits"),
    };
    format!(
        "This clone holds back {} of these commits, and {its} records do not count. The comment may still show {it} as {was} before: delete the comment on {forge} and run this command again to get one with {digits} only.",
        things(sessions as u64, "session")
    )
}

pub fn json(done: &Done, asked: &Asked<'_>) -> Vec<(String, Json)> {
    let forge = match done.project.forge() {
        Forge::GitHub => "github",
        Forge::GitLab => "gitlab",
    };
    let action = match done.end.action {
        Action::Created => "created",
        Action::Replaced => "replaced",
        Action::Unchanged => "unchanged",
        Action::Left => "left",
    };
    let made = &done.end.made;
    present([
        ("forge", Some(text(forge))),
        ("project", Some(text(done.project.path()))),
        ("request", Some(integer(done.request))),
        ("isDryRun", Some(Json::Bool(asked.is_dry))),
        ("action", Some(text(action))),
        ("body", Some(text(&made.body))),
        ("records", Some(integer(made.stamp.records()))),
        ("deleted", Some(integer(done.end.deleted))),
        ("found", done.end.found.as_ref().map(found)),
    ])
}

/// The comment that was there. What its second line does not say is left out.
fn found(found: &Found) -> Json {
    let records = found.mark.stamp.as_ref().map(|stamp| stamp.records());
    Json::Object(present([
        ("id", Some(integer(found.id))),
        ("format", found.mark.format.map(integer)),
        ("records", records.map(integer)),
    ]))
}
