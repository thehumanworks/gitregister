//! What the link decision wants to know of a transcript, by its adapter.

use register_adapters::{Call, Edit, Format, Limits, facts};
use register_core::drain::{Stated, StatedCall, StatedEdit};
use register_kernel::redact::Redacted;

/// The reader for `SessionFacts::read`.
pub fn stated(format: &str, transcript: &Redacted) -> Option<Stated> {
    let format = Format::parse(format).ok()?;
    let facts = facts(format, transcript.as_bytes(), Limits::TRANSCRIPT).ok()?;
    let is_partial = facts.is_partial();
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
