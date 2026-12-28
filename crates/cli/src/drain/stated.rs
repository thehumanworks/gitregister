//! What the link decision wants to know of a transcript, by its adapter.

use register_adapters::{Call, Edit, Format, Limits, facts_known};
use register_core::capture::Given;
use register_core::drain::{Stated, StatedCall, StatedEdit};
use register_kernel::redact::Redacted;

use crate::import::read::known;

/// The reader for `SessionFacts::read`.
pub fn stated(format: &str, given: Given<'_>, transcript: &Redacted) -> Option<Stated> {
    let format = Format::parse(format).ok()?;
    let facts = facts_known(
        format,
        transcript.as_bytes(),
        Limits::TRANSCRIPT,
        known(given),
    )
    .ok()?;
    // The facts have no place for a name that is not absolute, and `register.exclude` looks at it too.
    let is_absolute = |edit: &Edit| edit.path.starts_with('/');
    let is_partial = facts.is_partial() || !facts.edits.items.iter().all(is_absolute);
    let edit = |Edit { at, path }| StatedEdit { at, path };
    let call = |call: Call| StatedCall {
        start: call.start,
        end: call.end,
        cwd: call.cwd,
        command: call.command,
        words: call.output,
    };
    Some(Stated {
        parent: facts.parent,
        times: facts.times.map(|times| (times.started, times.ended)),
        edits: facts.edits.items.into_iter().map(edit).collect(),
        calls: facts.calls.items.into_iter().map(call).collect(),
        is_partial,
    })
}
