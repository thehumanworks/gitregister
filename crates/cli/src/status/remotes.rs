//! What `status` says of each remote (FORMATS section 8). All of it is known here: no remote is asked.

use register_adapters::Moment;
use register_core::json::Json;
use register_core::sync::pushes::UserPush;
use register_core::sync::{Level, Reason};

use super::{Count, Facts};
use crate::output::{integer, object};
use crate::sync::gate::Agreed;
use crate::sync::known::{File, Known};
use crate::words::things;

/// The rows about the remotes, with the word that stands before the first of each.
pub fn rows(facts: &Facts, program: &str) -> Vec<(&'static str, String)> {
    let remotes = facts.remotes.iter();
    let rows = remotes.flat_map(|known| {
        let names = std::iter::once("remote").chain(std::iter::repeat(""));
        names.zip(lines(known, facts, program))
    });
    rows.collect()
}

fn lines(known: &Known, facts: &Facts, program: &str) -> Vec<String> {
    let remote = known.remote.as_str();
    let fetched = match &known.fetched {
        File::Known(at) => format!("last fetched {}", time(at.seconds())),
        File::Absent => "never fetched".to_string(),
        File::Unreadable => {
            format!("the note of the last fetch is damaged: run '{program} doctor'")
        }
    };
    let mut lines = vec![format!("{remote}: {}; {fetched}", shared(known))];
    if let Some(refusal) = &known.refusal {
        lines.push(format!("nothing can be sent there: {refusal}."));
    } else if let Agreed::Again(_, what) = &known.agreed {
        lines.push(format!(
            "{what}, so nothing goes there: '{program} share {remote}' shows what would, and agrees to it"
        ));
    }
    if known.agreed != Agreed::Never {
        lines.push(match known.lacks {
            Some(0) => "it had every record of this clone at the last sync".to_string(),
            Some(lacks) => format!(
                "it lacks {} of this clone, as of the last sync",
                things(lacks as u64, "record")
            ),
            None => "what it lacks cannot be told".to_string(),
        });
    }
    if let Some(remembered) = remembered(known, facts.now) {
        lines.push(format!(
            "{remembered}: '{program} sync {remote}' tries again"
        ));
    }
    if facts.pushes.at_remote(&known.remote).next().is_some() {
        let why = why(known, facts);
        lines.push(format!(
            "a push waits for a sync{why}: '{program} sync {remote}' follows it"
        ));
    }
    if known.purging > 0 {
        lines.push(format!(
            "{} not finished there: '{program} sync {remote}' tries again",
            things(known.purging as u64, "deletion")
        ));
    }
    lines
}

/// What goes to the remote.
fn shared(known: &Known) -> &'static str {
    match (&known.agreed, known.level) {
        (Agreed::Never, _) => "nothing is shared with it",
        (Agreed::Stands { .. }, _) if known.refusal.is_some() => "sharing is agreed to",
        (Agreed::Stands { .. }, Level::All) => "ledger and transcripts are shared with it",
        (Agreed::Stands { .. }, _) => "the ledger is shared with it",
        (Agreed::Again(..), _) => "sharing with it waits for you",
    }
}

/// The failure that keeps the automatic sync away, or kept it from its end, and how long ago it was.
fn remembered(known: &Known, now: u64) -> Option<String> {
    let error = match &known.error {
        File::Absent => return None,
        File::Unreadable => {
            return Some(
                "what is remembered of the last sync cannot be read and counts as a refusal"
                    .to_string(),
            );
        }
        File::Known(error) => error,
    };
    let what = match error.reason() {
        Reason::Refused => "the remote refused a push",
        Reason::Unsigned => "the ledger commit was not signed",
        Reason::Invalid => "its ledger is not valid",
        Reason::Replaced => "its history was replaced",
        Reason::Missing => "its ledger is gone",
        Reason::Incomplete => "its ledger did not arrive whole",
    };
    let age = ago((now / 1_000_000_000).saturating_sub(error.at().seconds()));
    Some(format!("{what} {age} ({})", error.reason().as_str()))
}

/// Why no sync has followed the push, where that can be told (model `AutoSync`, rule 13).
fn why(known: &Known, facts: &Facts) -> &'static str {
    let is_under_way = |push: UserPush| push == UserPush::UnderWay;
    let is_there = |count: Count| count.number > 0;
    let waiting = &facts.waiting;
    if !matches!(known.error, File::Absent) {
        ", which failed"
    } else if known.is_key_awaited {
        ", and one waits for your key"
    } else if facts.pushes.at_remote(&known.remote).all(is_under_way) {
        ", and may still be under way"
    } else if [waiting.sessions, waiting.commits, waiting.rewrites]
        .into_iter()
        .any(is_there)
    {
        ", and events wait too"
    } else {
        ""
    }
}

/// How long ago something was, in the largest unit that it has.
fn ago(seconds: u64) -> String {
    let units = [(86_400, "day"), (3_600, "hour"), (60, "minute")];
    let unit = units.into_iter().find(|(size, _)| seconds >= *size);
    unit.map_or("less than a minute ago".to_string(), |(size, name)| {
        format!("{} ago", things(seconds / size, name))
    })
}

fn time(seconds: u64) -> String {
    Moment::from_seconds(seconds).map_or(String::new(), |moment| moment.to_rfc3339())
}

/// The array of the document.
pub fn json(facts: &Facts) -> Json {
    let text = |text: &str| Json::String(text.to_string());
    let remotes = facts.remotes.iter().map(|known| {
        let (consent, changed) = match &known.agreed {
            Agreed::Never => ("none", None),
            Agreed::Stands { .. } => ("stands", None),
            Agreed::Again(changed, _) => ("share again", Some(changed.names())),
        };
        let has_push = facts.pushes.at_remote(&known.remote).next().is_some();
        let error = match &known.error {
            File::Absent => None,
            File::Known(error) => Some((error.reason(), text(&time(error.at().seconds())))),
            // It counts as one, and nobody knows since when.
            File::Unreadable => Some((Reason::Refused, Json::Null)),
        };
        let fetched = match &known.fetched {
            File::Known(at) => Some(text(&time(at.seconds()))),
            File::Absent | File::Unreadable => None,
        };
        let changed = changed.map(|names| Json::Array(names.into_iter().map(text).collect()));
        let lacks = known
            .lacks
            .map_or(Json::Null, |lacks| integer(lacks as u64));
        let error = error.map(|(reason, at)| object([("kind", text(reason.as_str())), ("at", at)]));
        let members = [
            ("remote", Some(text(known.remote.as_str()))),
            ("level", Some(text(known.level.as_str()))),
            ("consent", Some(text(consent))),
            ("changed", changed),
            ("fetchedAt", fetched),
            ("notThere", Some(lacks)),
            ("hasPushWaiting", Some(Json::Bool(has_push))),
            ("error", error),
            ("purging", Some(integer(known.purging as u64))),
        ];
        let members = members.into_iter();
        let members = members.filter_map(|(name, value)| Some((name.to_string(), value?)));
        Json::Object(members.collect())
    });
    Json::Array(remotes.collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-009
    #[test]
    fn an_age_is_told_in_its_largest_unit() {
        let cases = [
            (0, "less than a minute ago"),
            (59, "less than a minute ago"),
            (60, "1 minute ago"),
            (3_599, "59 minutes ago"),
            (3_600, "1 hour ago"),
            (86_399, "23 hours ago"),
            (86_400, "1 day ago"),
            (1_000_000, "11 days ago"),
        ];
        for (seconds, shown) in cases {
            assert_eq!(ago(seconds), shown);
        }
    }
}
