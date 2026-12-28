//! One text unit, cut into the gaps between its markers: the only place where the marker rules are applied.
//!
//! A detector reads one gap at a time, so no finding can hold a byte of a marker, and whatever it reads ends where a
//! marker starts (rules 1 and 2 of "Stable", DETECTORS section 1).

use std::iter;
use std::ops::RangeInclusive;

use super::places::Places;
use super::{Finding, KINDS};

const MARKER_START: &str = "[REDACTED:";

/// A text to be searched.
pub(super) struct Unit<'t> {
    pub(super) text: &'t str,
    /// The piece before the first marker, or all of it. It may be empty.
    pub(super) first: Gap<'t>,
    /// The pieces after each of the markers, in order; some are empty.
    others: Vec<Gap<'t>>,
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
    /// Where the detectors look.
    pub(super) places: Places,
}

impl<'t> Unit<'t> {
    pub(super) fn new(text: &'t str) -> Self {
        let mut first = None;
        let mut others = Vec::new();
        let mut from = 0;
        for (start, _) in text.match_indices(MARKER_START) {
            if let Some(end) = marker_end(text, start) {
                let gap = Gap::new(text, from, start, true);
                match first {
                    None => first = Some(gap),
                    Some(_) => others.push(gap),
                }
                from = end;
            }
        }
        let last = Gap::new(text, from, text.len(), false);
        let first = match first {
            None => last,
            Some(first) => {
                others.push(last);
                first
            }
        };
        Unit {
            text,
            first,
            others,
        }
    }

    /// The pieces between the markers, in order. There is one more of them than there are markers.
    pub(super) fn gaps(&self) -> impl Iterator<Item = &Gap<'t>> {
        iter::once(&self.first).chain(&self.others)
    }

    /// True when no detector has a place to look at.
    pub(super) fn is_plain(&self) -> bool {
        self.gaps().all(|gap| gap.places.is_empty())
    }
}

/// The end of the marker whose first part stands at `start`, if it is one.
fn marker_end(text: &str, start: usize) -> Option<usize> {
    let kind_start = start.saturating_add(MARKER_START.len());
    let rest = text.get(kind_start..)?;
    let mut ends = KINDS.iter().filter_map(|kind| {
        let after = rest.strip_prefix(*kind)?.strip_prefix(']')?;
        Some(text.len().saturating_sub(after.len()))
    });
    ends.next()
}

impl<'t> Gap<'t> {
    fn new(unit: &'t str, start: usize, end: usize, before_marker: bool) -> Self {
        let text = unit.get(start..end).unwrap_or_default();
        let value = if before_marker {
            text.trim_end_matches('\\')
        } else {
            text
        };
        // No marker starts a unit without ending after its start.
        let after_marker = start > 0;
        Gap {
            text,
            offset: start,
            after_marker,
            before_marker,
            value_end: value.len(),
            places: Places::of(text.as_bytes(), after_marker),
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

    /// The places at a left boundary where something can start whose first byte is one of `first`, in order.
    pub(super) fn openings(&self, first: &'static [u8]) -> impl Iterator<Item = usize> {
        let places = self.places.openings.iter().copied();
        places.filter(|at| self.byte(*at).is_some_and(|byte| first.contains(&byte)))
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
