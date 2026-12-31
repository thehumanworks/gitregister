//! What `scan` says.

use register_core::json::Json;
use register_core::scan::Bound;
use register_render::terminal::Safe;

use super::Done;
use crate::advice;
use crate::drain::scan_captures::What;
use crate::output::{Answer, Status, integer, object};
use crate::view::time;
use crate::words::{day, digits, minute, things};

/// The answer. `rows` are the sessions that were captured, as `sessions` prints them and as its document has them.
pub fn answer(done: &Done, rows: (Vec<Safe>, Json), is_strict: bool, program: &str) -> Answer {
    let (mut lines, captured) = rows;
    lines.extend(numbers(done, program).iter().map(|line| Safe::escape(line)));
    let mut answer = Answer {
        json: json(done, captured),
        ..Answer::done(lines)
    };
    if done.is_unread {
        answer.notes.push(crate::not_read(program));
    }
    let refused = refused(done);
    let strictly = refused.compressed + refused.unreadable + refused.newer;
    let (failed, unread) = (done.decisions.failed, done.unread);
    let failure = match (failed, unread) {
        (0, 0) => None,
        (0, _) => Some(format!(
            "Git could not read the reflog of {}, so the commits that were made there were not looked at",
            things(unread, "worktree")
        )),
        _ => Some(format!(
            "Git could not say what {} changed, so nothing was linked to them",
            things(failed, "commit")
        )),
    };
    answer.problem = done.problem.clone().or_else(|| {
        let failure = failure?;
        Some(format!(
            "{failure}. Run 'git fsck' to check the repository, then run '{program} scan' again."
        ))
    });
    if answer.problem.is_none() && is_strict && strictly > 0 {
        answer.problem = Some(format!(
            "{} could not be read, and register.strict is set. The lines above say why.",
            things(strictly, "transcript")
        ));
    }
    if answer.problem.is_some() {
        answer.status = Status::Failed;
    }
    answer
}

/// How many files and sessions were refused, by reason.
struct Refused {
    too_large: u64,
    excluded: u64,
    compressed: u64,
    unreadable: u64,
    newer: u64,
}

fn refused(done: &Done) -> Refused {
    let (files, sessions) = (&done.looked.refused, &done.captures);
    Refused {
        too_large: files.too_large + sessions.count(What::TooLarge),
        excluded: sessions.count(What::Excluded),
        compressed: files.compressed,
        unreadable: files.unreadable + sessions.count(What::Unreadable),
        newer: files.newer + sessions.count(What::Newer),
    }
}

fn numbers(done: &Done, program: &str) -> Vec<String> {
    let (looked, captures, decisions) = (&done.looked, &done.captures, &done.decisions);
    let mut lines = Vec::new();
    if done.is_dry {
        lines.push("Nothing was changed: these are the numbers of a dry run.".to_string());
    }
    let from = match done.bound {
        Bound::All => "of any age".to_string(),
        Bound::From(at) => format!("from {} on", minute(at)),
    };
    let opened = things(looked.opened, "transcript");
    let older = match looked.not_opened {
        0 => String::new(),
        older => format!("; {} last changed before that", digits(older)),
    };
    lines.push(format!("Read {opened} {from}{older}."));
    let mut parts = vec![
        format!("{} captured", digits(captures.count(What::Captured))),
        format!("{} grown", digits(captures.count(What::Grown))),
        format!("{} unchanged", digits(captures.count(What::Unchanged))),
        format!("{} of elsewhere", digits(looked.elsewhere)),
    ];
    let purged = captures.count(What::Purged);
    if purged > 0 {
        parts.push(format!("{} purged and left alone", digits(purged)));
    }
    lines.push(format!("Sessions: {}.", parts.join(", ")));
    if captures.is_paused {
        lines.push(format!(
            "Capture is paused, so nothing was captured. Run '{program} resume', then '{program} scan' again."
        ));
    }
    if let Some(earliest) = looked.before.iter().min() {
        let count = looked.before.len() as u64;
        lines.push(format!(
            "{} of this repository began before that and {} not taken. To take them too: --since {}, or --since all.",
            things(count, "session"),
            if count == 1 { "was" } else { "were" },
            day(*earliest),
        ));
    } else if done.bound != Bound::All && (looked.not_opened > 0 || looked.wanted.is_empty()) {
        lines.push("Older sessions were not looked at. To take them too: --since all.".to_string());
    }
    lines.extend(not_taken(&refused(done)));
    lines.extend(of_commits(done));
    if decisions.waiting > 0 {
        let (commits, wait) = match decisions.waiting {
            1 => ("1 commit".to_string(), "waits"),
            more => (things(more, "commit"), "wait"),
        };
        lines.push(format!(
            "{commits} {wait} for a session that is still open or that could not be read yet. Run '{program} scan' again later."
        ));
    }
    if done.is_cut {
        lines.push(
            "The newest 10,000 entries of the reflog do not go back that far, so older commits were not looked at."
                .to_string(),
        );
    }
    if done.has_antigravity {
        lines.push(format!(
            "No sessions are found for Antigravity: its files do not say where they worked. '{program} import <file>' takes one."
        ));
    }
    lines.extend(advice::of_skipped(&done.skipped_env));
    lines
}

/// The line about what was refused, if anything was.
fn not_taken(refused: &Refused) -> Option<String> {
    let reasons = [
        (
            refused.too_large,
            "over a limit such as register.maxTranscriptBytes",
        ),
        (refused.excluded, "excluded by register.exclude"),
        (
            refused.compressed,
            "compressed, and there is no zstd to unpack them",
        ),
        (refused.unreadable, "that could not be read"),
        (refused.newer, "of a newer version of gitregister"),
    ];
    let reasons = reasons.into_iter().filter(|(count, _)| *count > 0);
    let reasons: Vec<String> = reasons
        .map(|(count, reason)| format!("{} {reason}", digits(count)))
        .collect();
    (!reasons.is_empty()).then(|| format!("Not taken: {}.", reasons.join("; ")))
}

fn of_commits(done: &Done) -> Option<String> {
    let decisions = &done.decisions;
    if done.problem.is_some() {
        return None;
    }
    if decisions.is_partial {
        return Some("No commit was looked at: this clone lacks objects, and this Git would fetch them to answer. Git 2.45 or newer does not.".to_string());
    }
    let links = things(decisions.links, "link");
    let mut parts = vec![
        format!("{} looked at", digits(decisions.looked)),
        match done.is_dry {
            true => format!("{links} would be added"),
            false => format!("{links} added"),
        },
    ];
    if decisions.rewritten > 0 {
        parts.push(things(decisions.rewritten, "amend") + " followed");
    }
    if decisions.unreachable > 0 {
        let gone = digits(decisions.unreachable);
        parts.push(format!("{gone} that nothing reaches any more left out"));
    }
    Some(format!("Commits: {}.", parts.join(", ")))
}

fn json(done: &Done, captured: Json) -> Vec<(String, Json)> {
    let (looked, captures, decisions) = (&done.looked, &done.captures, &done.decisions);
    let refused = refused(done);
    let refused = object([
        ("tooLarge", integer(refused.too_large)),
        ("excluded", integer(refused.excluded)),
        ("compressed", integer(refused.compressed)),
        ("unreadable", integer(refused.unreadable)),
        ("newer", integer(refused.newer)),
    ]);
    let count = |what| integer(captures.count(what));
    let members = [
        (
            "since",
            match done.bound {
                Bound::All => Json::Null,
                Bound::From(at) => time(at),
            },
        ),
        ("isDryRun", Json::Bool(done.is_dry)),
        (
            "files",
            object([
                ("opened", integer(looked.opened)),
                ("notOpened", integer(looked.not_opened)),
                ("refused", refused),
            ]),
        ),
        (
            "sessions",
            object([
                ("captured", count(What::Captured)),
                ("grown", count(What::Grown)),
                ("unchanged", count(What::Unchanged)),
                ("elsewhere", integer(looked.elsewhere)),
                ("before", integer(looked.before.len() as u64)),
                ("purged", count(What::Purged)),
                ("isPaused", Json::Bool(captures.is_paused)),
            ]),
        ),
        (
            "commits",
            object([
                ("looked", integer(decisions.looked)),
                ("unreachable", integer(decisions.unreachable)),
                ("rewritten", integer(decisions.rewritten)),
            ]),
        ),
        ("links", integer(decisions.links)),
        ("captured", captured),
    ];
    let members = members.into_iter();
    members
        .map(|(name, value)| (name.to_string(), value))
        .collect()
}
