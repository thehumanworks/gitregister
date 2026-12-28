//! What `forge comment` prints. Nothing of an answer is among it but numbers.

use register_core::forge::keeping::{Action, Found};
use register_core::forge::name;
use register_core::forge::way::Way;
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
    lines.extend(beside(done, program));
    // They belong to the last of the two, which says how many comments stay.
    if let Some(line) = lines.last_mut() {
        for more in [shown_held(done), created(done), unread(done)] {
            line.extend(more.map(|more| format!(" {more}")));
        }
    }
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
        let would_write = match done.end.action {
            Action::Created | Action::Replaced => true,
            Action::Unchanged | Action::Left => done.end.deleted > 0,
        };
        let more = match would_write {
            true => " The same command without --dry-run writes.",
            false => "",
        };
        lines.push(format!("Nothing was written.{more}"));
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
            let found = done.end.found.as_ref();
            let whose = match found.is_some_and(|found| is_of_this_run(done, found)) {
                true => ", which this run created,",
                false => "",
            };
            let Some(newest) = done.end.newest_left() else {
                return format!(
                    "The comment on {place}{whose} was left as it is: a newer gitregister wrote it. Update gitregister to replace it."
                );
            };
            let numbers = numbers(newest.1, own);
            format!(
                "The comment on {place}{whose} was left as it is: {numbers}. {}",
                way_past(done, newest, program)
            )
        }
    }
}

/// Whether the run created a comment that it then had to leave as it is.
fn is_of_this_run(done: &Done, found: &Found) -> bool {
    done.end.action == Action::Left && done.end.created == Some(found.id)
}

/// The sentence about the links and captures of sessions that this clone holds back, in the comments that keep their text. What
/// only this clone has is not among them: the run took it off.
fn shown_held(done: &Done) -> Option<String> {
    let ids = &done.end.showing_held;
    let who = match (done.end.stay.is_empty(), ids.len()) {
        (_, 0) => return None,
        (true, _) => "It shows".to_string(),
        (false, 1) => "One of them shows".to_string(),
        (false, count) => format!("{} of them show", digits(count as u64)),
    };
    let them = if ids.len() == 1 { "it" } else { "them" };
    Some(format!(
        "{who} a link or a capture of a session that this clone holds back, which this clone cannot take off: a remote has it, or another clone wrote the text from a record that this clone does not have. {} to take {them} off; others can show it again.",
        delete(done, ids)
    ))
}

/// `Delete comment 4711 on merge request 7 and run this command again`.
fn delete(done: &Done, ids: &[u64]) -> String {
    format!(
        "Delete {} on {} {} and run this command again",
        comments(ids),
        kind(done.project.forge()),
        done.request
    )
}

/// The comment that the run created, when it stays and `found` is not about it.
fn created_id(done: &Done) -> Option<u64> {
    let end = &done.end;
    let stays = |id: &u64| end.stay.iter().any(|one| one.id == *id);
    end.created
        .filter(|id| end.action == Action::Created || stays(id))
}

/// The sentence about a comment that the run created and that stays beside the one that it is about.
fn created(done: &Done) -> Option<String> {
    let mut stay = done.end.stay.iter();
    let id = stay.find(|one| done.end.created == Some(one.id))?.id;
    Some(format!("This run created {}.", comments(&[id])))
}

/// The sentence about the comments of a newer format that stay. Nobody can say here what they show.
fn unread(done: &Done) -> Option<String> {
    let left = done.end.found.iter();
    let left = left.filter(|_| done.end.action == Action::Left);
    let unread = left.chain(&done.end.stay);
    let unread = unread.filter(|one| one.mark.is_of_newer_format());
    let mut ids: Vec<u64> = unread.map(|one| one.id).collect();
    ids.sort_unstable();
    let (what, shows) = match (done.end.stay.is_empty(), ids.len()) {
        (_, 0) => return None,
        (true, _) => ("it".to_string(), "it shows"),
        (false, 1) => (comments(&ids), "that one shows"),
        (false, _) => (comments(&ids), "they show"),
    };
    Some(format!(
        "This version cannot read {what}, so it cannot say whether {shows} a link or a capture of a session that this clone holds back."
    ))
}

/// `comment 4711`, or `comments 4711, 4712 and 4720`.
fn comments(ids: &[u64]) -> String {
    let ids: Vec<String> = ids.iter().map(u64::to_string).collect();
    match &ids[..] {
        [others @ .., last] if !others.is_empty() => {
            format!("comments {} and {last}", others.join(", "))
        }
        _ => format!("comment {}", ids.concat()),
    }
}

/// The numbers of records of a text that is there and of this clone.
fn numbers(there: u64, own: u64) -> String {
    format!(
        "it was made from {}, and this clone has {}",
        things(there, "record"),
        digits(own)
    )
}

/// What there is to do about the newest text that stays although this clone has another one.
fn way_past(done: &Done, (newest, records): (&Found, u64), program: &str) -> String {
    let fetch = format!("'{program} fetch {}'", done.remote);
    // The sentence about what it shows asks for the same deletion.
    let is_to_go = done.end.showing_held.contains(&newest.id);
    match done.end.way_past(records) {
        Way::Fetch => format!("Run {fetch} to get the others, and then this command again."),
        Way::Delete => {
            let own = "It can be this clone's own text, from before it held back a session of these commits.";
            match is_to_go {
                true => own.to_string(),
                false => format!("{own} {}.", delete(done, &[newest.id])),
            }
        }
        Way::PerhapsFetch => {
            let more = format!(
                "That need not mean that this clone lacks one. {fetch} can bring more, and then this command replaces the text."
            );
            match is_to_go {
                true => more,
                false => format!(
                    "{more} {} to put this clone's text there now.",
                    delete(done, &[newest.id])
                ),
            }
        }
    }
}

/// The line about the comments of its own that stay beside each other, because one of them has a newer text than this run
/// could write.
fn beside(done: &Done, program: &str) -> Option<String> {
    let count = done
        .end
        .stay
        .len()
        .checked_add(1)
        .filter(|count| *count > 1)?;
    let start = format!("{count} comments of its own stay there");
    Some(match done.end.action {
        // The line before has the numbers and says what to do.
        Action::Left => format!("{start}, so that the newest text is not lost."),
        Action::Created | Action::Replaced | Action::Unchanged => match done.end.newest_left() {
            Some(newest) => format!(
                "{start}. Another one has a newer text: {}. {}",
                numbers(newest.1, done.end.made.stamp.records()),
                way_past(done, newest, program)
            ),
            None => format!(
                "{start}. A newer gitregister wrote another one: update gitregister to replace it."
            ),
        },
    })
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
    let showing_held = done.end.showing_held.iter().map(|id| integer(*id));
    present([
        ("forge", Some(text(forge))),
        ("project", Some(text(done.project.path()))),
        ("request", Some(integer(done.request))),
        ("isDryRun", Some(Json::Bool(asked.is_dry))),
        ("action", Some(text(action))),
        ("body", Some(text(&made.body))),
        ("records", Some(integer(made.stamp.records()))),
        ("deleted", Some(integer(done.end.deleted))),
        ("found", done.end.found.as_ref().map(|one| found(done, one))),
        ("createdId", created_id(done).map(integer)),
        ("showingHeld", Some(Json::Array(showing_held.collect()))),
    ])
}

/// The comment that was there. What its second line does not say is left out.
fn found(done: &Done, found: &Found) -> Json {
    let records = found.mark.stamp.as_ref().map(|stamp| stamp.records());
    Json::Object(present([
        ("id", Some(integer(found.id))),
        ("format", found.mark.format.map(integer)),
        ("records", records.map(integer)),
        (
            "isOfThisRun",
            is_of_this_run(done, found).then_some(Json::Bool(true)),
        ),
    ]))
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-FORGE-001: a person looks for the number as the forge shows it, so it has no commas in it.
    #[test]
    fn comments_are_named_by_their_ids() {
        for (ids, said) in [
            (&[4711][..], "comment 4711"),
            (&[4711, 4720], "comments 4711 and 4720"),
            (&[1, 2, 30_000], "comments 1, 2 and 30000"),
        ] {
            assert_eq!(comments(ids), said);
        }
    }
}
