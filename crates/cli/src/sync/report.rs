//! What `sync` says: the document (FORMATS section 8, `sync`) and the text form. Everything in it is an ID, a number, a fixed
//! word or a URL without its private parts, and no content of a transcript.

use register_core::ids::SessionKey;
use register_core::json::Json;
use register_core::sync::transport::shown_url;
use register_core::sync::{Held, Item, Level, Why};
use register_render::terminal::Safe;

use super::removal::Waited;
use super::sent::Sent;
use super::synced::{Published, Synced};
use super::tracking::Branch;
use super::view;
use crate::output::{Answer, integer, object};
use crate::shell;
use crate::view::text;
use crate::words::{digits, size, things};

/// The answer for all remotes.
pub fn answer(done: &[Synced], is_dry: bool, program: &str) -> Answer {
    let lines = done.iter().flat_map(|one| lines(one, is_dry, program));
    let lines = lines.map(|line| Safe::escape(&line)).collect();
    let remotes = done.iter().map(|one| Json::Object(members(one)));
    let notes = done.iter().flat_map(|one| {
        let named = |note| format!("{}: {note}", one.received.remote.as_str());
        let merged = one.received.merge.iter().flat_map(|merge| &merge.notes);
        one.notes.iter().chain(merged).map(named)
    });
    let mut answer = Answer {
        json: vec![
            ("isDryRun".to_string(), Json::Bool(is_dry)),
            ("remotes".to_string(), Json::Array(remotes.collect())),
        ],
        ..Answer::done(lines)
    };
    answer.notes.extend(notes);
    answer
}

fn number(number: usize) -> Json {
    integer(number as u64)
}

fn session(key: &SessionKey) -> Json {
    object([("key", text(key.as_str())), ("id", text(key.id().as_str()))])
}

/// Everything that the run sent: what was shared, and what the deletions that waited published and deleted there.
pub(super) fn all_sent(done: &Synced) -> Sent {
    let mut sent = done.sent.clone();
    for waited in &done.waited {
        if let Waited::Tried(removed) = waited {
            sent.add(removed.done.sent.clone());
        }
    }
    sent
}

fn members(done: &Synced) -> Vec<(String, Json)> {
    let sent = all_sent(done);
    let published = match done.published {
        // The text has a line of its own for the deletion.
        Published::NothingToSend if !sent.is_empty() => Published::Done,
        published => published,
    };
    let mut members = view::members(&done.received);
    // It is the last one.
    let error = members.iter().position(|(name, _)| name == "error");
    let error = error.map(|at| members.remove(at));
    let urls =
        |urls: &[String]| Json::Array(urls.iter().map(|url| text(&shown_url(url))).collect());
    let (fetch, push) = match &done.place {
        Some(place) => (place.fetch_urls(), place.push_urls()),
        None => (&[][..], &[][..]),
    };
    let mut more = vec![
        ("level", text(done.level.as_str())),
        (
            "urls",
            object([("fetch", urls(fetch)), ("push", urls(push))]),
        ),
        ("published", text(published.as_str())),
    ];
    if let Published::ShareAgain(changed) = done.published {
        let names = changed.names().into_iter().map(text);
        more.push(("changed", Json::Array(names.collect())));
    }
    let records = sent.records;
    let paths = sent.paths.iter().map(|path| text(path)).collect();
    let transcripts = sent.transcripts.iter().map(|one| {
        object([
            ("session", session(&one.session)),
            ("snapshot", text(one.snapshot.as_str())),
            ("bytes", integer(one.bytes)),
            ("redactions", integer(one.redactions)),
        ])
    });
    let refs = sent.refs.iter().map(|(key, action)| {
        object([("session", session(key)), ("action", text(action.as_str()))])
    });
    more.extend([
        ("tries", number(done.tries)),
        ("headsNotHere", number(done.heads_not_here)),
        ("isShallow", Json::Bool(done.is_shallow)),
        (
            "records",
            object([
                ("links", number(records.links)),
                ("sessions", number(records.sessions)),
                ("voids", number(records.voids)),
                ("tombstones", number(records.tombstones)),
                ("newerFormat", number(records.newer)),
                ("paths", Json::Array(paths)),
            ]),
        ),
        ("transcripts", Json::Array(transcripts.collect())),
        ("refs", Json::Array(refs.collect())),
        (
            "held",
            Json::Array(done.held.iter().map(|one| held(done, one)).collect()),
        ),
    ]);
    if done.is_restored_unsigned {
        more.push(("isRestoredUnsigned", Json::Bool(true)));
    }
    members.extend(
        more.into_iter()
            .map(|(name, value)| (name.to_string(), value)),
    );
    members.extend(error);
    members
}

/// How many commits or how much work a thing waits for, when its reason has a number.
fn count(why: &Why) -> Option<usize> {
    match why {
        Why::Unpublished(count) | Why::PendingWork(count) | Why::PendingElsewhere(count) => {
            Some(*count)
        }
        _ => None,
    }
}

/// The branch that alone has the work for which a session is held back.
fn branch<'a>(done: &'a Synced, held: &Held) -> Option<&'a Branch> {
    match (&held.what, &held.why) {
        (Item::Session(key), Why::PendingElsewhere(_)) => done.elsewhere.get(key),
        _ => None,
    }
}

fn held(done: &Synced, held: &Held) -> Json {
    let mut members = match &held.what {
        Item::Record(path) => vec![
            ("what", text("record")),
            ("why", text(word(&held.why))),
            ("record", text(path.as_str())),
        ],
        Item::Session(key) | Item::Ref(key) => vec![
            (
                "what",
                text(match held.what {
                    Item::Ref(_) => "ref",
                    _ => "session",
                }),
            ),
            ("why", text(word(&held.why))),
            ("session", session(key)),
        ],
        Item::Snapshot(key, snapshot) => vec![
            ("what", text("snapshot")),
            ("why", text(word(&held.why))),
            ("session", session(key)),
            ("snapshot", text(snapshot.as_str())),
        ],
    };
    members.extend(count(&held.why).map(|count| ("count", number(count))));
    members.extend(branch(done, held).map(|branch| ("branch", text(&branch.name))));
    let members = members
        .into_iter()
        .map(|(name, value)| (name.to_string(), value));
    Json::Object(members.collect())
}

/// The word for a reason (FORMATS section 8, `sync`).
fn word(why: &Why) -> &'static str {
    match why {
        Why::Private => "private",
        Why::MixedScope => "mixed scope",
        Why::Unpublished(_) => "unpublished",
        Why::PendingWork(_) | Why::PendingElsewhere(_) => "pending work",
        Why::Purged => "purged",
        Why::UnknownFormat => "newer format",
        Why::Conflict => "conflict",
        Why::OverLimit => "over limit",
        Why::NoContentHere => "not here",
        Why::NewerTree => "newer tree",
        Why::InvalidTree => "invalid tree",
        Why::NoLinkShared => "no shared link",
    }
}

/// What a reason means and what can be done.
fn meaning(why: &Why, branch: Option<&Branch>, program: &str) -> String {
    match why {
        Why::Private => format!(
            "private in this clone. '{program} allow <session>' permits sharing on a later sync"
        ),
        Why::MixedScope => format!(
            "the session also worked outside this repository. '{program} allow <session>' permits sharing on a later sync"
        ),
        Why::Unpublished(_) => {
            "its commits are not on a branch or tag of the remote yet; push them, then sync again"
                .to_string()
        }
        Why::PendingWork(_) => format!(
            "the session has commits that are not pushed; push them, or permit sharing on a later sync with '{program} allow <session>'"
        ),
        Why::PendingElsewhere(_) => {
            let share = format!("permit sharing on a later sync with '{program} allow <session>'");
            let Some(Branch { name, remote }) = branch else {
                return format!(
                    "only a branch of another remote has commits of the session; {share}"
                );
            };
            let drop = match remote {
                Some(remote) => format!(
                    "when that branch is gone there, 'git fetch --prune {remote}' drops it here"
                ),
                // Then it is below `refs/remotes/`, where this command looks for it.
                None => format!(
                    "no remote here fetches that branch any more, and git branch -d -r {} drops it",
                    shell::quoted(name.as_bytes())
                ),
            };
            format!("only '{name}' has commits of the session; {drop}, or {share}")
        }
        Why::Purged => "it was purged".to_string(),
        Why::UnknownFormat => {
            "a newer gitregister wrote it, or something about it; update gitregister".to_string()
        }
        Why::Conflict => {
            format!("there are different entries for it; run '{program} verify'")
        }
        Why::OverLimit => "the session has more states at once than a remote may hold".to_string(),
        Why::NoContentHere => "this clone does not have the content".to_string(),
        Why::NewerTree => {
            "a newer gitregister wrote what the remote has of the session; update gitregister"
                .to_string()
        }
        Why::InvalidTree => "what the remote has of the session is not valid".to_string(),
        Why::NoLinkShared => "none of its commits is linked on the remote".to_string(),
    }
}

/// What is held back, as one for a line about several.
fn kind(what: &Item) -> &'static str {
    match what {
        Item::Record(_) => "record",
        Item::Session(_) => "session",
        Item::Snapshot(..) => "transcript",
        Item::Ref(_) => "change of what the remote has",
    }
}

fn kinds(numbers: &[(usize, &str)]) -> String {
    let numbers = numbers.iter().filter(|(number, _)| *number > 0);
    let numbers: Vec<String> = numbers
        .map(|(number, thing)| things(*number as u64, thing))
        .collect();
    numbers.join(", ")
}

/// The lines about a remote. They are not escaped yet.
fn lines(done: &Synced, is_dry: bool, program: &str) -> Vec<String> {
    let mut lines = view::lines(&done.received, program);
    if let Some(place) = &done.place {
        let shown = |urls: &[String]| {
            let urls: Vec<String> = urls.iter().map(|url| shown_url(url)).collect();
            urls.join(" and ")
        };
        let (fetch, push) = (shown(place.fetch_urls()), shown(place.push_urls()));
        match fetch == push {
            true => lines.push(format!("  at: {fetch}")),
            false => lines.extend([format!("  fetch: {fetch}"), format!("  push: {push}")]),
        }
    }
    lines.extend(done.waited.iter().map(of_waited));
    let level = match done.level {
        Level::None => String::new(),
        level => format!(" (level {})", level.as_str()),
    };
    lines.push(format!("  sharing: {}{level}", done.published.as_str()));
    if done.published == Published::NotShared {
        let more = if done.sent.is_empty() { "" } else { " more" };
        lines.push(format!(
            "  nothing{more} is sent to it; '{program} share {}' shows what sharing means",
            done.received.remote.as_str()
        ));
    }
    let sent = &done.sent;
    let verb = if is_dry { "would send" } else { "sent" };
    let records = kinds(&[
        (sent.records.links, "link"),
        (sent.records.sessions, "session record"),
        (sent.records.voids, "withdrawal"),
        (sent.records.tombstones, "tombstone"),
        (sent.records.newer, "record"),
    ]);
    if !records.is_empty() {
        lines.push(format!("  {verb}: {records}"));
    }
    if is_dry {
        lines.extend(sent.paths.iter().map(|path| format!("    {path}")));
    }
    if !sent.transcripts.is_empty() {
        let sizes = sent.transcripts.iter().map(|one| one.bytes);
        let redacted = sent.transcripts.iter().map(|one| one.redactions);
        lines.push(format!(
            "  {verb}: {}, {}, {}",
            things(sent.transcripts.len() as u64, "transcript"),
            size(sizes.fold(0, u64::saturating_add)),
            things(redacted.fold(0, u64::saturating_add), "redaction")
        ));
    }
    if is_dry {
        lines.extend(sent.transcripts.iter().map(|one| {
            format!(
                "    {}  {}  {}  {}",
                one.session.as_str(),
                short(one.snapshot.as_str()),
                size(one.bytes),
                things(one.redactions, "redaction")
            )
        }));
    }
    for (session, action) in &sent.refs {
        let would = if is_dry { "would be " } else { "" };
        lines.push(format!(
            "  transcripts of {} on the remote: {would}{}, without what is no longer current",
            session.as_str(),
            action.as_str()
        ));
    }
    lines.extend(of_held(done, is_dry, program));
    lines
}

/// What became of a deletion that waited for the remote.
fn of_waited(waited: &Waited) -> String {
    match waited {
        Waited::Left(session) => format!(
            "  deletion of {}: waits, and a run would finish it first",
            session.as_str()
        ),
        Waited::Tried(removed) => format!(
            "  deletion of {}: {}",
            removed.session.as_str(),
            removed.ending.as_str()
        ),
        Waited::Not(_) => "  a deletion that waits: not tried".to_string(),
    }
}

fn short(id: &str) -> &str {
    id.get(..10).unwrap_or(id)
}

fn of_held(done: &Synced, is_dry: bool, program: &str) -> Vec<String> {
    let mut lines = Vec::new();
    // Work that another remote has asks for something else than work that is only here.
    let reason = |held: &Held| {
        let is_elsewhere = matches!(held.why, Why::PendingElsewhere(_));
        (word(&held.why), is_elsewhere)
    };
    let mut reasons: Vec<(&'static str, bool)> = Vec::new();
    for held in &done.held {
        if !reasons.contains(&reason(held)) {
            reasons.push(reason(held));
        }
    }
    for of in reasons {
        let of_reason = || done.held.iter().filter(|held| reason(held) == of);
        let count = |name: &str| of_reason().filter(|held| kind(&held.what) == name).count();
        let names = [
            "record",
            "session",
            "transcript",
            "change of what the remote has",
        ];
        let numbers = names.map(|name| (count(name), name));
        let first = of_reason().next();
        let meaning = first.map(|held| meaning(&held.why, branch(done, held), program));
        lines.push(format!(
            "  held back, {}: {} ({})",
            of.0,
            kinds(&numbers),
            meaning.unwrap_or_default()
        ));
        if is_dry {
            lines.extend(of_reason().map(|held| {
                let what = match &held.what {
                    Item::Record(path) => path.as_str().to_string(),
                    Item::Session(key) | Item::Ref(key) => key.as_str().to_string(),
                    Item::Snapshot(key, id) => format!("{}  {}", key.as_str(), short(id.as_str())),
                };
                let count = count_of(held);
                let branch = branch(done, held);
                let branch = branch.map_or(String::new(), |one| format!(" on {}", one.name));
                format!("    {what}{count}{branch}")
            }));
        }
    }
    let is_unpublished = |held: &Held| matches!(held.why, Why::Unpublished(_));
    if done.heads_not_here > 0 && done.held.iter().any(is_unpublished) {
        let of = done.commits.as_ref().unwrap_or(&done.received.remote);
        lines.push(format!(
            "  {} of '{}' not known in this repository, so more may be published than is known here: run 'git fetch {}' first",
            match done.heads_not_here {
                1 => "1 branch or tag is".to_string(),
                more => format!("{} branches or tags are", digits(more as u64)),
            },
            of.as_str(),
            of.as_str()
        ));
    }
    if done.is_shallow {
        lines.push(
            "  this clone is shallow, so a commit can be published and not be known as such: 'git fetch --unshallow' gets the rest"
                .to_string(),
        );
    }
    lines
}

fn count_of(held: &Held) -> String {
    match count(&held.why) {
        Some(count) => format!("  {}", things(count as u64, "commit")),
        None => String::new(),
    }
}
