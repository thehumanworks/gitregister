//! One read of the register. Nothing from a call, including its privacy decisions, survives it.

use register_adapters::{Entry, Kind};
use register_core::ids::{CommitId, SnapshotId};
use register_core::json::Json;
use register_core::ledger::Ledger;
use register_core::mcp::{Page, Tool};
use register_core::query::{self, Filter, SessionFacts, Standing};
use register_core::sync::{self, States};
use register_host::{Layout, Limits, Store};

use crate::code::Code;
use crate::machine::Machine;
use crate::place::enter_store;
use crate::{blame, content, marks};

const REGISTER: &str =
    "Cannot read the complete register. Check the repository and run git register doctor.";
const CHANGED: &str = "Cannot confirm the register is unchanged. Retry the call.";
const HEAD: &str = "Cannot resolve HEAD. Give a full commit ID.";
const UNAVAILABLE: &str =
    "Transcript unavailable. Check list_sessions for the current session and snapshot.";

type Fields = Vec<(String, Json)>;

/// Sample the same three things at both ends of a read. This does not take a lock.
fn observe(
    machine: &mut impl Machine,
    program: &str,
) -> Result<(Layout, Option<CommitId>, States), &'static str> {
    let layout = enter_store(machine, program).map_err(|_| REGISTER)?;
    let head = Store::new(machine, &layout, Limits::default())
        .ledger_head()
        .map_err(|_| REGISTER)?;
    let states = marks::states(machine, &layout).map_err(|_| REGISTER)?;
    Ok((layout, head, states))
}

/// Execute one admitted tool call and release its result only after a successful recheck.
pub(super) fn call(
    machine: &mut impl Machine,
    program: &str,
    tool: Tool,
) -> Result<Json, &'static str> {
    let before = observe(machine, program)?;
    let (layout, head, states) = &before;
    let mut store = Store::new(machine, layout, Limits::default());
    let ledger = match head {
        Some(head) => store.read_ledger(head).map_err(|_| REGISTER)?,
        None => Ledger::new(),
    };
    // Even a newer record about another session could change the inherited sharing decision.
    if ledger.unknown_format() != 0 {
        return Err("A newer format prevents a complete read. Update gitregister.");
    }
    let barred = sync::barred(&ledger, &ledger, states);
    let eligible = |facts: &SessionFacts| {
        matches!(
            facts.standing,
            Standing::Current(_) | Standing::NeverCaptured
        ) && barred.sessions.binary_search(&facts.key).is_err()
    };
    let result = match tool {
        Tool::ListSessions { page } => {
            let rows = query::session_list(&ledger, &Filter::default());
            let rows = rows.into_iter().filter(|row| eligible(&row.facts));
            let sessions = rows
                .map(|row| summary(&row.facts, "commits", Json::Number(row.commits.to_string())));
            paged(vec![], "sessions", sessions, page)
        }
        Tool::CommitSessions { commit, page } => {
            let commit = match commit {
                Some(id) => id,
                None => {
                    let mut code = Code::new(machine, layout, program).map_err(|_| HEAD)?;
                    blame::head(&mut code).map_err(|_| HEAD)?.ok_or(HEAD)?
                }
            };
            let rows = query::commit_sessions(&ledger, &commit, false).sessions;
            let rows = rows.into_iter().filter(|row| eligible(&row.facts));
            let sessions = rows.map(|mut row| {
                // Links already come in kind order, then by origin.
                row.links.dedup_by_key(|link| link.kind());
                let kinds = row
                    .links
                    .iter()
                    .map(|link| string(link.kind().as_str()))
                    .collect();
                summary(&row.facts, "linkKinds", Json::Array(kinds))
            });
            paged(
                vec![("commit".into(), string(commit.as_str()))],
                "sessions",
                sessions,
                page,
            )
        }
        Tool::ReadTranscript {
            session_id,
            snapshot,
            page,
        } => {
            let session = ledger
                .sessions()
                .into_iter()
                .find(|s| s.session().id() == &session_id)
                .ok_or(UNAVAILABLE)?;
            let facts = query::session_facts(&ledger, session.session());
            if !eligible(&facts) {
                return Err(UNAVAILABLE);
            }
            transcript(&mut store, &facts, snapshot, page).ok_or(UNAVAILABLE)?
        }
    };
    if observe(machine, program)? != before {
        return Err(CHANGED);
    }
    Ok(result)
}

fn string(text: &str) -> Json {
    Json::String(text.into())
}

fn summary(facts: &SessionFacts, name: &str, value: Json) -> Json {
    let mut fields = vec![
        ("sessionId".into(), string(facts.key.id().as_str())),
        ("provider".into(), string(facts.key.provider())),
        (name.into(), value),
    ];
    if let Standing::Current(current) = &facts.standing {
        fields.push(("snapshot".into(), string(current.shown.as_str())));
        fields.push(("diverged".into(), Json::Bool(current.diverged())));
        if let Some(entry) = current.entry() {
            let seconds = entry.body().ended().seconds();
            fields.push(("ended".into(), Json::Number(seconds.to_string())));
        }
    }
    Json::Object(fields)
}

fn transcript(
    store: &mut Store<'_, impl Machine>,
    facts: &SessionFacts,
    snapshot: Option<SnapshotId>,
    page: Page,
) -> Option<Json> {
    let Standing::Current(current) = &facts.standing else {
        return None;
    };
    let shown = &current.shown;
    if snapshot.as_ref().is_some_and(|id| id != shown) {
        return None;
    }
    let held = store.read_shown_content(&facts.key, shown).ok()??;
    let manifest = held.tree().manifest(shown)?;
    if !current.is_described_by(manifest) {
        return None;
    }
    let entries = content::read(manifest, held.transcript()?).ok()?;
    let fields = vec![
        ("sessionId".into(), string(facts.key.id().as_str())),
        ("snapshot".into(), string(shown.as_str())),
    ];
    Some(paged(fields, "entries", entries.map(excerpt), page))
}

fn excerpt(entry: Entry) -> Json {
    const BYTES: usize = 4096;
    let mut fields = vec![("kind".into(), string(entry.kind.as_str()))];
    // A tool record may have a text field even if its tool object is missing.
    let (key, value) = match entry.kind {
        Kind::Tool => {
            let name = entry.tool.and_then(|tool| {
                fields.push(("status".into(), string(tool.status.as_str())));
                tool.name
            });
            ("tool", name)
        }
        Kind::Prompt | Kind::Response => ("text", entry.text),
    };
    if let Some(value) = value {
        let end = value.floor_char_boundary(BYTES);
        fields.push((key.into(), string(&value[..end])));
        if end < value.len() {
            fields.push(("truncated".into(), Json::Bool(true)));
        }
    }
    Json::Object(fields)
}

fn paged(mut fields: Fields, name: &str, rows: impl Iterator<Item = Json>, page: Page) -> Json {
    let mut rows = rows.skip(page.offset);
    let items = rows.by_ref().take(page.limit).collect();
    fields.push((name.into(), Json::Array(items)));
    if rows.next().is_some() {
        fields.push((
            "nextOffset".into(),
            Json::Number((page.offset + page.limit).to_string()),
        ));
    }
    Json::Object(fields)
}
