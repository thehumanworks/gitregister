//! One text unit, cut into the gaps between its markers: the only place where the marker rules are applied.
//!
//! A detector reads one gap at a time, so no finding can hold a byte of a marker, and whatever it reads ends where a
//! marker starts (rules 1 and 2 of "Stable", DETECTORS section 1).

use std::ops::RangeInclusive;

use super::{Finding, KINDS};

const MARKER_START: &str = "[REDACTED:";

/// A text to be searched.
pub(super) struct Unit<'t> {
    pub(super) text: &'t str,
    /// The pieces between the markers, in order. There is one more of them than there are markers; some are empty.
    pub(super) gaps: Vec<Gap<'t>>,
}

/// A piece of a unit without markers. Places in it count from its own start.
pub(super) struct Gap<'t> {
    pub(super) text: &'t str,
    /// Where it starts in the unit.
    pub(super) offset: usize,
    /// A marker stands directly before it.
    pub(super) after_marker: bool,
    /// A marker stands directly after it.
    pub(super) before_marker: bool,
    /// Where a value ends that runs to the end of the gap: before a marker, without the backslashes there.
    pub(super) value_end: usize,
}

impl<'t> Unit<'t> {
    pub(super) fn new(text: &'t str) -> Self {
        let mut gaps = Vec::new();
        let mut from = 0;
        for (start, found) in text.match_indices(MARKER_START) {
            let kind_start = start.saturating_add(found.len());
            let rest = text.get(kind_start..).unwrap_or_default();
            let kind = KINDS.iter().find(|kind| {
                let after = rest.strip_prefix(**kind);
                after.is_some_and(|after| after.starts_with(']'))
            });
            if let Some(kind) = kind {
                gaps.push(Gap::new(text, from, start, true));
                from = kind_start.saturating_add(kind.len()).saturating_add(1);
            }
        }
        gaps.push(Gap::new(text, from, text.len(), false));
        Unit { text, gaps }
    }
}

impl<'t> Gap<'t> {
    fn new(unit: &'t str, start: usize, end: usize, before_marker: bool) -> Self {
        let text = unit.get(start..end).unwrap_or_default();
        let value = if before_marker {
            text.trim_end_matches('\\')
        } else {
            text
        };
        Gap {
            text,
            offset: start,
            // No marker starts a unit without ending after its start.
            after_marker: start > 0,
            before_marker,
            value_end: value.len(),
        }
    }

    pub(super) fn bytes(&self) -> &'t [u8] {
        self.text.as_bytes()
    }

    /// The bytes from `at` on; none if that is after the end.
    pub(super) fn from(&self, at: usize) -> &'t [u8] {
        self.bytes().get(at..).unwrap_or_default()
    }

    /// The bytes before `at`.
    pub(super) fn before(&self, at: usize) -> &'t [u8] {
        self.bytes().get(..at).unwrap_or_default()
    }

    pub(super) fn byte(&self, at: usize) -> Option<u8> {
        self.bytes().get(at).copied()
    }

    /// The place after `prefix`, if that stands at `at`.
    pub(super) fn skip(&self, at: usize, prefix: &str) -> Option<usize> {
        self.from(at)
            .starts_with(prefix.as_bytes())
            .then(|| at.saturating_add(prefix.len()))
    }

    /// The first place at or after `at` whose byte `is_wanted`, or the end.
    pub(super) fn find(&self, at: usize, is_wanted: impl Fn(u8) -> bool) -> usize {
        let steps = self.from(at).iter().position(|byte| is_wanted(*byte));
        steps.map_or(self.text.len(), |steps| at.saturating_add(steps))
    }

    /// The end of the longest run of bytes of `class` that starts at `at`, of `max` bytes at most.
    pub(super) fn run(&self, at: usize, max: usize, class: impl Fn(u8) -> bool) -> usize {
        let run = self.from(at).iter().take(max);
        at.saturating_add(run.take_while(|byte| class(**byte)).count())
    }

    /// True when a byte of `class` stands at `at`, or a marker, which counts as one of any class (rule 3).
    pub(super) fn continues(&self, at: usize, class: impl Fn(u8) -> bool) -> bool {
        self.byte(at).map_or(self.before_marker, class)
    }

    /// The places at a left boundary whose byte is one of `first`, in order.
    pub(super) fn openings(&self, first: &'static [u8]) -> impl Iterator<Item = usize> {
        let mut before = None;
        self.bytes()
            .iter()
            .enumerate()
            .filter_map(move |(at, byte)| {
                let previous = before.replace(*byte);
                if !first.contains(byte) {
                    return None;
                }
                let is_boundary = match previous {
                    None => !self.after_marker,
                    Some(previous) => !previous.is_ascii_alphanumeric() || self.is_escaped(at),
                };
                is_boundary.then_some(at)
            })
    }

    /// True when the letter or digit before `at` ends an escape such as `\n` or `\u000a`. A JSON line that is
    /// searched as text, because it is cut off or too long, still has its escapes, and so has a string that was
    /// escaped twice: there `\nghp_…` is a token on a new line.
    fn is_escaped(&self, at: usize) -> bool {
        match self.before(at) {
            [.., b'\\', b'b' | b'f' | b'n' | b'r' | b't'] => true,
            [.., b'\\', b'u', a, b, c, d] => {
                [a, b, c, d].iter().all(|byte| byte.is_ascii_hexdigit())
            }
            _ => false,
        }
    }

    /// The finding from `start` up to `end`.
    pub(super) fn finding(&self, start: usize, end: usize, kind: &'static str) -> Finding {
        Finding {
            start: self.offset.saturating_add(start),
            end: self.offset.saturating_add(end),
            kind,
        }
    }
}

/// Remembers the answer to "where is the next …?". Questions whose places only grow take one pass over the text
/// together, however many there are and however far away the answers.
pub(super) struct Memo {
    /// The end of this range is the answer for every place in it.
    known: RangeInclusive<usize>,
}

impl Default for Memo {
    fn default() -> Self {
        Memo::new()
    }
}

impl Memo {
    pub(super) fn new() -> Self {
        Memo {
            known: RangeInclusive::new(1, 0),
        }
    }

    /// What `find` gives for `at`, which must be `at` or a later place.
    pub(super) fn get(&mut self, at: usize, find: impl FnOnce(usize) -> usize) -> usize {
        if !self.known.contains(&at) {
            self.known = at..=find(at);
        }
        *self.known.end()
    }
}
