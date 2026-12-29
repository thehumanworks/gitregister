//! The state file `tried`: how often the handling of an event failed, which waiting commits and rewrites were handled, and since
//! when nothing reaches a commit.

use std::collections::{BTreeMap, BTreeSet};

use register_kernel::canonical::Value;

use register_kernel::sha256::{Sha256, hex_digest};
use register_kernel::{hex, names};

use super::SessionState;
use super::chains::is_over_for_pair;
use super::state::{self, Parsed, State, StateError, field, optional, text};
use crate::event::EventName;
use crate::ids::{SessionId, SessionKey, Time};

/// The failure after which an event is set aside.
const LAST_TRY: u64 = 3;

/// The most events that are counted, the most waiting ones that are named, and the most commits with a note.
const MAX_ENTRIES: usize = 10_000;

/// The most bytes of one count, one name and one note, with their commas. The longest time has 11 digits.
const COUNT_BYTES: usize = 43;
const NAME_BYTES: usize = 41;
const NOTE_BYTES: usize = 53;

/// The most bytes of all the rest of the file.
const REST_BYTES: usize = 100;

/// A watch takes 246 bytes including its comma. Limit also how many sessions the cheap look before a drain can ask about.
const WATCH_BYTES: usize = 246;
const MAX_WATCHES: usize = 64;

/// A comparison of file metadata, with nothing of the transcript and no path in the state file.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct FileStamp(String);

impl FileStamp {
    /// Files in byte order of path. Paths have no zero byte and the two numbers are of fixed width.
    pub fn of(files: &BTreeSet<(String, u64, u64)>) -> Self {
        let mut hash = Sha256::new();
        for (path, size, modified) in files {
            hash.update(path.as_bytes());
            hash.update(&[0]);
            hash.update(&size.to_be_bytes());
            hash.update(&modified.to_be_bytes());
        }
        Self(hex::encode(&hash.finish()))
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct Watch {
    state: String,
    files: FileStamp,
}

type Watches = BTreeMap<(EventName, SessionId), Watch>;

/// What one drain says to the next about the events that stay in the queue.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Tried {
    /// How often the handling of each event failed: once or twice. One that never failed is not there.
    counts: BTreeMap<EventName, u64>,
    /// The waiting commits whose latest decision took in all the news there was, and the rewrites that a round has handled
    /// and that stay on purpose.
    decided: BTreeSet<EventName>,
    /// The commits that nothing reaches and that no rewrite in the queue names, each with the time at which a drain first found
    /// it so.
    unreached: BTreeMap<EventName, Time>,
    /// What each waiting decision considered of sessions that have no hooks to say they went on.
    watch: Watches,
}

impl Tried {
    /// No event failed, and no commit waits.
    pub fn new() -> Tried {
        Tried::default()
    }

    /// How often the handling of the event failed.
    pub fn count(&self, event: &EventName) -> u64 {
        self.counts.get(event).copied().unwrap_or(0)
    }

    /// Whether the event is a commit or a rewrite that waits, and that no round needs to look at until there is news.
    pub fn is_decided(&self, event: &EventName) -> bool {
        self.decided.contains(event)
    }

    /// The commits that nothing reaches, each with the time at which a drain first found it so.
    pub fn unreached(&self) -> &BTreeMap<EventName, Time> {
        &self.unreached
    }

    /// Whether the event is a commit that nothing reached, and Git can still name what took its place, so that no round needs to
    /// look at it.
    pub fn awaits_pair(&self, event: &EventName, now: Time) -> bool {
        let found = self.unreached.get(event);
        found.is_some_and(|found| !is_over_for_pair(*found, now))
    }

    /// Whether anything is said of the event.
    pub fn names(&self, event: &EventName) -> bool {
        self.count(event) > 0 || self.is_decided(event) || self.unreached.contains_key(event)
    }

    /// An event, a session, the hash of its session state and what the files were like at that decision.
    /// These are hints of news only. A round makes its own decision about whom to consider.
    pub fn watches(&self) -> impl Iterator<Item = (&EventName, &SessionId, &str, &FileStamp)> {
        self.watch.iter().map(|((event, session), watched)| {
            (event, session, watched.state.as_str(), &watched.files)
        })
    }

    /// Forget any decision that watched a session being removed. The next round learns who can still have made the commit.
    pub fn without_watches(&self, removed: &BTreeSet<SessionId>) -> Option<Tried> {
        let events: BTreeSet<_> = self
            .watch
            .keys()
            .filter(|(_, session)| removed.contains(session))
            .map(|(event, _)| *event)
            .collect();
        if events.is_empty() {
            return None;
        }
        let mut after = self.clone();
        after.decided.retain(|event| !events.contains(event));
        after.watch.retain(|(event, _), _| !events.contains(event));
        Some(after)
    }

    /// Remember only files considered for an actual decision. Keep the old observation for a decision left to wait.
    /// Failure counts, decisions and notes all take their places first. Beyond the limit the marker rule still applies.
    pub(super) fn observing(
        mut self,
        known: &BTreeMap<EventName, BTreeSet<SessionKey>>,
        states: &BTreeMap<SessionKey, SessionState>,
        observed: Option<&BTreeMap<SessionKey, FileStamp>>,
    ) -> Tried {
        let Some(observed) = observed else {
            self.watch.clear();
            return self;
        };
        let notes = self.unreached.len().saturating_mul(NOTE_BYTES);
        let room = self.room().saturating_sub(notes) / WATCH_BYTES;
        self.watch
            .retain(|(event, _), _| !known.contains_key(event));
        for (event, sessions) in known {
            if !self.decided.contains(event) {
                continue;
            }
            for session in sessions {
                if self.watch.len() >= room.min(MAX_WATCHES) {
                    return self;
                }
                let Some(files) = observed.get(session) else {
                    continue;
                };
                let state = states.get(session).filter(|state| state.is_silent());
                if let Some(bytes) = state.and_then(SessionState::encode) {
                    let watch = Watch {
                        state: hex_digest(&bytes),
                        files: files.clone(),
                    };
                    self.watch.insert((*event, session.id().clone()), watch);
                }
            }
        }
        self
    }

    /// The counts after a round in which the events of `failed` failed, and the events that failed for the third time:
    /// they go to `events/failed/`. `present` are the events that are in the queue after the round, with those of
    /// `failed`; the entries of others are dropped. When the file is full, the oldest events are counted first.
    pub fn after(
        &self,
        failed: &BTreeSet<EventName>,
        present: &BTreeSet<EventName>,
    ) -> (Tried, BTreeSet<EventName>) {
        let mut counts = self.counts.clone();
        counts.retain(|event, _| present.contains(event));
        let mut set_aside = BTreeSet::new();
        for event in failed {
            let count = self.count(event).saturating_add(1);
            if count >= LAST_TRY {
                counts.remove(event);
                set_aside.insert(*event);
            } else if counts.len() < MAX_ENTRIES || counts.contains_key(event) {
                counts.insert(*event, count);
            }
        }
        let mut decided = self.decided.clone();
        decided.retain(|event| present.contains(event) && !failed.contains(event));
        let mut unreached = self.unreached.clone();
        unreached.retain(|event, _| present.contains(event) && !set_aside.contains(event));
        let after = Tried {
            counts,
            decided,
            watch: self.watch.clone(),
            ..Tried::new()
        };
        (after.with_unreached(unreached), set_aside)
    }

    /// The same after something was captured that is news for the commits that wait: none of them counts as decided, so the next
    /// drain looks at each again. How often an event failed and what nothing reaches stays as it is. None when nothing changes.
    pub fn with_news(&self) -> Option<Tried> {
        let decided = BTreeSet::new();
        (!self.decided.is_empty()).then(|| Tried {
            decided,
            watch: Watches::new(),
            ..self.clone()
        })
    }

    fn room(&self) -> usize {
        let counts = self.counts.len().saturating_mul(COUNT_BYTES);
        let names = self.decided.len().saturating_mul(NAME_BYTES);
        Tried::MAX_BYTES.saturating_sub(REST_BYTES.saturating_add(counts).saturating_add(names))
    }

    /// The same with these notes about commits that nothing reaches. The file has room for all of them unless it says much else.
    /// Then the oldest events have one first. The drain keeps an event without a note as well, and the next one looks at it.
    pub fn with_unreached(mut self, unreached: BTreeMap<EventName, Time>) -> Tried {
        let room = self.room();
        let notes = (room / NOTE_BYTES).min(MAX_ENTRIES);
        self.unreached = unreached.into_iter().take(notes).collect();
        let bytes = self.unreached.len().saturating_mul(NOTE_BYTES);
        let left = room.saturating_sub(bytes) / WATCH_BYTES;
        self.watch = self
            .watch
            .into_iter()
            .filter(|((event, _), _)| self.decided.contains(event))
            .take(left.min(MAX_WATCHES))
            .collect();
        self
    }

    /// The same with these events named as those that wait. The oldest are named first, and one that finds no place is only
    /// looked at once more. Fit the notes to what the new names leave of the file, even when no name waited before.
    pub(super) fn waiting_for(
        self,
        waiting: BTreeSet<EventName>,
        unreached: BTreeMap<EventName, Time>,
    ) -> Tried {
        Tried {
            decided: waiting.into_iter().take(MAX_ENTRIES).collect(),
            ..self
        }
        .with_unreached(unreached)
    }

    /// The same without the counts of these events.
    pub(super) fn without(mut self, events: &BTreeSet<EventName>) -> Tried {
        self.counts.retain(|event, _| !events.contains(event));
        self
    }

    /// The bytes of the file. There are always some, because the notes take no more than the others leave.
    pub fn encode(&self) -> Option<Vec<u8>> {
        state::encode(self)
    }

    /// What the bytes of a file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Tried>, StateError> {
        state::parse(bytes)
    }
}

impl State for Tried {
    const TYPE: &'static str = "tried";
    const MAX_BYTES: usize = 1 << 20;

    fn version(&self) -> u64 {
        if self.watch.is_empty() { 1 } else { 2 }
    }

    fn fields(&self) -> Vec<(&'static str, Value)> {
        let counts = self.counts.iter();
        let counts = counts.map(|(event, count)| (event.to_string(), Value::Int(*count)));
        let decided = self.decided.iter().map(|event| text(&event.to_string()));
        let mut fields = vec![
            ("decided", Value::Array(decided.collect())),
            ("events", Value::Object(counts.collect())),
        ];
        if !self.unreached.is_empty() {
            let notes = self.unreached.iter();
            let notes = notes.map(|(event, at)| (event.to_string(), Value::Int(at.seconds())));
            fields.push(("unreached", Value::Object(notes.collect())));
        }
        if !self.watch.is_empty() {
            let rows = self.watches().map(|(event, session, state, files)| {
                Value::Array(vec![
                    text(&event.to_string()),
                    text(session.as_str()),
                    Value::Array(vec![text(state), text(&files.0)]),
                ])
            });
            fields.push(("watch", Value::Array(rows.collect())));
        }
        fields
    }

    fn read(value: &Value) -> Result<Tried, StateError> {
        let counts = field(value, "events", |events| {
            let events = events.as_object()?;
            let entry = |(event, count): (&String, &Value)| {
                let count = count.as_u64().filter(|count| (1..LAST_TRY).contains(count));
                Some((EventName::parse(event)?, count?))
            };
            let is_small = events.len() <= MAX_ENTRIES;
            is_small.then(|| events.iter().map(entry).collect::<Option<_>>())?
        })?;
        let decided: BTreeSet<EventName> = field(value, "decided", |names| {
            let names = names
                .as_array()
                .filter(|names| names.len() <= MAX_ENTRIES)?;
            let names = names.iter().map(|name| EventName::parse(name.as_str()?));
            let names: Vec<EventName> = names.collect::<Option<_>>()?;
            // A name has a fixed width, so the names are in the order of their bytes.
            let is_sorted = names.is_sorted_by(|one, next| one < next);
            is_sorted.then(|| names.into_iter().collect())
        })?;
        let unreached = optional(value, "unreached", |notes| {
            let notes = notes.as_object()?;
            let entry = |(event, at): (&String, &Value)| {
                Some((EventName::parse(event)?, Time::new(at.as_u64()?)?))
            };
            let is_possible = !notes.is_empty() && notes.len() <= MAX_ENTRIES;
            is_possible.then(|| notes.iter().map(entry).collect::<Option<_>>())?
        })?;
        let watch = optional(value, "watch", |rows| {
            let rows = rows
                .as_array()
                .filter(|rows| (1..=MAX_WATCHES).contains(&rows.len()))?;
            let mut watches = Watches::new();
            for row in rows {
                let [event, session, stamps] = row.as_array()? else {
                    return None;
                };
                let event =
                    EventName::parse(event.as_str()?).filter(|name| decided.contains(name))?;
                let session = SessionId::new(session.as_str()?)?;
                let [state, files] = stamps.as_array()? else {
                    return None;
                };
                let tag = |value: &Value| {
                    value
                        .as_str()
                        .filter(|s| names::is_hash_id(s))
                        .map(str::to_owned)
                };
                let watch = Watch {
                    state: tag(state)?,
                    files: FileStamp(tag(files)?),
                };
                if watches.insert((event, session), watch).is_some() {
                    return None;
                }
            }
            Some(watches)
        })?;
        Ok(Tried {
            counts,
            decided,
            watch: watch.unwrap_or_default(),
            unreached: unreached.unwrap_or_default(),
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use register_kernel::limits::MAX_TIME;

    // REQ-CAPTURE-008, REQ-LINEAGE-001 (FORMATS section 6): the *new* waiting list must have its place before
    // the notes are fitted to the file. Nothing waited before, and both lists grow in the very same round.
    #[test]
    fn new_waiters_take_their_places_before_new_notes() {
        let names = |start: u64| {
            (0_u64..10_000)
                .map(move |n| EventName::new(u64::MAX - start - n, u32::MAX, 999_999).unwrap())
        };
        let before = Tried {
            counts: names(0).map(|event| (event, 2)).collect(),
            ..Tried::new()
        };
        let waiting: BTreeSet<_> = names(10_000).collect();
        let latest = Time::new(MAX_TIME).unwrap();
        let notes = names(20_000).map(|event| (event, latest)).collect();
        let after = before.waiting_for(waiting.clone(), notes);
        assert_eq!(after.decided, waiting);
        assert!((3_000..10_000).contains(&after.unreached.len()));
        assert_eq!(
            Tried::parse(&after.encode().unwrap()),
            Ok(Parsed::Known(after))
        );
    }

    // REQ-NFR-004, REQ-NFR-008. An observation records the files at the decision, including a change of path.
    // model: Watching.TypeOK, Watching.OnlyConsidered, Watching.NoLostMarker
    #[test]
    fn sixty_four_observations_neither_disclose_paths_nor_displace_counts() {
        use crate::event::{AbsolutePath, Phase, Session};
        let session = SessionKey::new("codex:123").unwrap();
        let at = Time::new(42).unwrap();
        let event = Session {
            at,
            session: session.clone(),
            phase: Phase::Start,
            cwd: AbsolutePath::new("/work").unwrap(),
            also: Vec::new(),
            is_outside: false,
            transcript: AbsolutePath::new("/private").unwrap(),
        };
        let state = SessionState::fold(None, [&event]).unwrap();
        let states = BTreeMap::from([(session.clone(), state.clone())]);
        let files = BTreeSet::from([
            ("/z".to_string(), 12, 7),
            ("/private".to_string(), 0, u64::MAX),
        ]);
        let stamp = FileStamp::of(&files);
        assert_eq!(
            stamp.0,
            "324c8e0d534d95b15d615def1d2ad56047e08bc57cdc05d08361ab9cc38fe242"
        );
        let observed = BTreeMap::from([(session.clone(), stamp.clone())]);
        let name = |n| EventName::new(n, 7, 0).unwrap();
        let known: BTreeMap<_, _> = (1..=65)
            .map(|n| (name(n), BTreeSet::from([session.clone()])))
            .collect();
        let tried = Tried {
            counts: BTreeMap::from([(name(100), 2)]),
            decided: known.keys().copied().collect(),
            ..Tried::new()
        };
        let watched = tried.clone().observing(&known, &states, Some(&observed));
        let text = String::from_utf8(watched.encode().unwrap()).unwrap();
        assert!(!text.contains("/private") && !text.contains("codex"));
        assert_eq!(watched.watches().count(), 64);
        assert_eq!(watched.count(&name(100)), 2);
        assert!(watched.is_decided(&name(65)));
        assert!(watched.watches().all(|(n, id, tag, files)| *n != name(65)
            && id == session.id()
            && tag == hex_digest(&state.encode().unwrap())
            && files == &stamp));
        assert_eq!(
            watched
                .clone()
                .observing(&BTreeMap::new(), &states, Some(&BTreeMap::new())),
            watched
        );
        assert_eq!(watched.clone().observing(&known, &states, None), tried);
        assert_eq!(
            watched.observing(&known, &BTreeMap::new(), Some(&observed)),
            tried
        );
    }
}
