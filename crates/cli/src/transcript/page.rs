//! The page of `transcript`: the whole session in the form that was asked for.

use register_adapters::{AdapterError, Links};
use register_core::ids::{CommitId, SessionKey};
use register_core::query::{Current, started_sessions};
use register_core::record::Manifest;
use register_host::SessionContent;
use register_render::{Kinds, Session};

use super::missing::{Missing, damaged, newer};
use super::{Asked, Known};
use crate::content::read;
use crate::named::short;
use crate::output::{Answer, Form, Page};
use crate::view::UNKNOWN_CLASSES;

/// Which state of the session is printed.
pub(super) enum State<'a> {
    /// The one that was asked for, or that readers show.
    Current(&'a Current),
    /// An older one, because the current one is not here. The ledger was asked for it.
    Older,
}

/// The answer with the whole session, unless what is stored cannot be read.
pub(super) fn page(
    asked: &Asked<'_>,
    session: &SessionKey,
    known: &Known,
    state: &State<'_>,
    manifest: Manifest,
    content: SessionContent,
    program: &str,
) -> Result<Answer, Missing> {
    let key = session.as_str();
    if matches!(state, State::Current(current) if !current.is_described_by(&manifest)) {
        let why = format!(
            "The ledger does not describe the manifest that is stored here. Run '{program} doctor' to check the register."
        );
        return Err(damaged(session, &why));
    }
    // It is read here once, so that nothing is printed of one that cannot be read.
    match read(&manifest, content.transcript().unwrap_or_default()) {
        Ok(_) => {}
        Err(AdapterError::UnsupportedFormat | AdapterError::Newer) => return Err(newer(session)),
        Err(error) => {
            let why = format!("{error}. Run '{program} doctor' to check the register.");
            return Err(damaged(session, &why));
        }
    }
    let mut notes = Vec::new();
    let warning = matches!(state, State::Older).then(|| {
        format!(
            "this is an older state of {key}, and the current one is not here: '{program} transcript {key} --fetch' asks for it."
        )
    });
    if let State::Current(current) = state
        && current.diverged()
    {
        let others = current.others.iter();
        let others: Vec<String> = others
            .map(|id| format!("--snapshot {}", short(id.as_str())))
            .collect();
        notes.push(format!(
            "{key} has diverged: this is snapshot {}. Print the others with {}.",
            short(current.shown.as_str()),
            others.join(" or ")
        ));
    }
    let links = known.links.clone();
    let is_part = known.has_newer_links;
    // Without the links the ledger was not read whole. The JSON form does not say it, and it takes a look at every session.
    let is_counted = links.is_some() && !matches!(asked.form, Form::Json);
    let started = is_counted.then(|| {
        let started = started_sessions(&known.ledger);
        started.get(session).copied().unwrap_or_default()
    });
    // Any session can be one that this one started, so a record of a newer format about any can change the count.
    if known.may_be_incomplete || (is_counted && known.ledger.unknown_format() > 0) {
        notes.push(UNKNOWN_CLASSES.to_string());
    }
    let page = written(
        manifest,
        links,
        is_part,
        content,
        How {
            form: asked.form,
            kinds: asked.kinds,
            is_older: matches!(state, State::Older),
            started,
        },
    );
    Ok(Answer {
        page: Some(page),
        warning,
        notes,
        ..Answer::done(Vec::new())
    })
}

/// How a session is written.
struct How {
    form: Form,
    kinds: Kinds,
    /// Whether it is not the current state.
    is_older: bool,
    /// How many sessions it started, if that is known.
    started: Option<u64>,
}

/// The page. `is_part` says that `links` may not be all.
fn written(
    manifest: Manifest,
    links: Option<Vec<CommitId>>,
    is_part: bool,
    content: SessionContent,
    how: How,
) -> Page {
    Box::new(move |sheet| {
        let session = Session {
            manifest: &manifest,
            links: match &links {
                Some(links) if is_part => Links::Part(links),
                Some(links) => Links::Whole(links),
                None => Links::NotRead,
            },
        };
        // The same bytes were read before, to know that they can be.
        let entries = read(&manifest, content.transcript().unwrap_or_default());
        let entries = entries.map_err(|_| std::fmt::Error)?;
        sheet.session(
            how.form,
            &session,
            how.is_older,
            entries,
            how.kinds,
            how.started,
        )
    })
}
