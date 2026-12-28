//! What `fetch` and `sync` say about what came from a remote.

use register_core::json::Json;

use super::receive::{Merge, Received};
use crate::output::{integer, object};
use crate::view::text;
use crate::words::{digits, things};

/// The most conflicts that have a line of their own.
const MOST_CONFLICTS: usize = 5;

/// The members about it in the document (FORMATS section 8, `fetch`).
pub fn members(received: &Received) -> Vec<(String, Json)> {
    let mut members = vec![
        ("remote", text(received.remote.as_str())),
        ("fetched", text(received.outcome.as_str())),
    ];
    if let Some(ledger) = received.ledger_now() {
        members.push(("ledger", text(ledger.as_str())));
    }
    if let Some(merge) = &received.merge {
        let arrived = merge.arrived;
        let number = |number: usize| integer(number as u64);
        let arrived = object([
            ("links", number(arrived.links)),
            ("sessions", number(arrived.sessions)),
            ("voids", number(arrived.voids)),
            ("tombstones", number(arrived.tombstones)),
            ("newerFormat", number(arrived.newer)),
            ("removedHere", number(merge.removed_here)),
            ("keptOlder", number(merge.kept_older)),
        ]);
        members.push(("arrived", arrived));
    }
    if let Some(problem) = &received.problem {
        members.push(("error", text(problem)));
    }
    let named = |(name, value): (&str, Json)| (name.to_string(), value);
    members.into_iter().map(named).collect()
}

/// The lines about it in the text form. They are not escaped yet.
pub fn lines(received: &Received, program: &str) -> Vec<String> {
    // What stopped after a push has that commit all the same.
    let is_said = received.is_done() || received.pushed.is_some();
    let commit = received.ledger_now().filter(|_| is_said);
    let commit = commit.map_or(String::new(), |id| {
        let id = id.as_str();
        format!("  ({})", id.get(..10).unwrap_or(id))
    });
    let mut lines = vec![format!(
        "{}  {}{commit}",
        received.remote.as_str(),
        received.outcome.as_str()
    )];
    lines.extend(
        received
            .merge
            .iter()
            .flat_map(|merge| of_merge(merge, program)),
    );
    if let Some(words) = &received.words {
        let words = words.lines().filter(|line| !line.trim().is_empty());
        lines.extend(words.map(|line| format!("  Git: {line}")));
    }
    lines
}

/// The lines about what a merge brought.
pub fn of_merge(merge: &Merge, program: &str) -> Vec<String> {
    let mut lines = Vec::new();
    let arrived = merge.arrived;
    let kinds = [
        (arrived.links, "link"),
        (arrived.sessions, "session record"),
        (arrived.voids, "withdrawal"),
        (arrived.tombstones, "tombstone"),
        (arrived.newer, "record"),
    ];
    let kinds = kinds.iter().filter(|(number, _)| *number > 0);
    let kinds: Vec<String> = kinds
        .map(|(number, kind)| {
            let of_newer = match *kind {
                "record" => " of a newer format (update gitregister to see them)",
                _ => "",
            };
            format!("{}{of_newer}", things(*number as u64, kind))
        })
        .collect();
    if !kinds.is_empty() {
        lines.push(format!("  arrived: {}", kinds.join(", ")));
    }
    if merge.removed_here > 0 {
        lines.push(format!(
            "  removed here: {}, purged or scrubbed by others",
            things(merge.removed_here as u64, "transcript")
        ));
    }
    if merge.kept_older > 0 {
        lines.push(format!(
            "  kept here: {} of an older state than what arrived; '{program} transcript <session> --fetch' asks for the newer state",
            things(merge.kept_older as u64, "transcript")
        ));
    }
    for (session, snapshot) in merge.conflicts.iter().take(MOST_CONFLICTS) {
        lines.push(format!(
            "  different entries for one state of {} ({}): run '{program} verify'",
            session.as_str(),
            snapshot.as_str().get(..10).unwrap_or(snapshot.as_str())
        ));
    }
    let more = merge.conflicts.len().saturating_sub(MOST_CONFLICTS);
    if more > 0 {
        lines.push(format!("  and {} more like that", digits(more as u64)));
    }
    lines
}

#[cfg(test)]
mod tests {
    use register_core::ids::{SessionKey, SnapshotId};
    use register_core::ledger::Ledger;
    use register_core::sync::Arrived;

    use super::*;

    fn merge(conflicts: usize, arrived: Arrived) -> Merge {
        let session = SessionKey::new("codex:1").unwrap();
        let snapshot = SnapshotId::new(&"ab".repeat(32)).unwrap();
        Merge {
            theirs: Ledger::new(),
            merged: Ledger::new(),
            head: None,
            arrived,
            removed_here: 0,
            kept_older: 0,
            conflicts: vec![(session, snapshot); conflicts],
            notes: Vec::new(),
        }
    }

    fn lines_of(conflicts: usize, arrived: Arrived) -> Vec<String> {
        of_merge(&merge(conflicts, arrived), "x")
    }

    // REQ-SYNC-006, REQ-SYNC-007: what went and what stayed are said apart.
    #[test]
    fn what_was_removed_and_what_is_kept_have_a_line_each() {
        let mut merge = merge(0, Arrived::default());
        merge.removed_here = 1;
        merge.kept_older = 2;
        let expected = [
            "  removed here: 1 transcript, purged or scrubbed by others",
            "  kept here: 2 transcripts of an older state than what arrived; 'x transcript <session> --fetch' asks for the newer state",
        ];
        assert_eq!(of_merge(&merge, "x"), expected);
    }

    // REQ-SYNC-007, REQ-LEDGER-002: what a person should know has a line, and a flood of it does not bury the rest.
    #[test]
    fn what_arrived_is_said_in_few_lines() {
        assert!(lines_of(0, Arrived::default()).is_empty());
        let arrived = Arrived {
            links: 1,
            voids: 2,
            newer: 1,
            ..Arrived::default()
        };
        let expected = "  arrived: 1 link, 2 withdrawals, 1 record of a newer format (update gitregister to see them)";
        assert_eq!(lines_of(0, arrived), [expected]);
        let one = "  different entries for one state of codex:1 (ababababab): run 'x verify'";
        assert_eq!(lines_of(5, Arrived::default()), [one; 5]);
        let more = "  and 2 more like that";
        assert_eq!(
            lines_of(7, Arrived::default()),
            [&[one; 5][..], &[more]].concat()
        );
    }
}
