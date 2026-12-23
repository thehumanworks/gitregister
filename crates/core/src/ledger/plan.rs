//! Which records a hook, a scan or a person adds to a ledger (FORMATS section 3.2, ARCHITECTURE section 4.3).

use super::Ledger;
use crate::ids::{CommitId, SessionKey, Time};
use crate::record::{Body, Link, LinkKind, Record, RecordError, Void};

/// The most voids that one link answers (FORMATS section 3.1).
const VOIDS_PER_LINK: usize = 16;

impl Ledger {
    /// The record that a hook or a scan writes for what it observed, or `None` when it adds nothing: the pair
    /// has a void, or one record of the same logical link has all of the evidence.
    pub fn plan_observation(&self, link: Link) -> Result<Option<Record>, RecordError> {
        let pair = self.pair_records(link.commit(), link.session());
        let has_all = |old: &&Link| {
            old.kind() == link.kind()
                && old.origin() == link.origin()
                && link
                    .evidence()
                    .iter()
                    .all(|item| old.evidence().contains(item))
        };
        if pair.has_void() || pair.links().iter().any(has_all) {
            return Ok(None);
        }
        Record::new(Body::Link(link)).map(Some)
    }

    /// The records that a person's `link` writes at `now`, in order: the manual links that answer every open
    /// void, or one manual link, or nothing when a manual link counts already.
    pub fn plan_link(
        &self,
        commit: &CommitId,
        session: &SessionKey,
        now: Time,
    ) -> Result<Vec<Record>, RecordError> {
        let pair = self.pair_records(commit, session);
        let manual = |after: &[_]| {
            Record::new(Body::Link(Link::new(
                commit.clone(),
                session.clone(),
                LinkKind::Manual,
                vec![],
                None,
                after.to_vec(),
                now,
            )?))
        };
        let open_voids = pair.open_voids();
        if !open_voids.is_empty() {
            return open_voids.chunks(VOIDS_PER_LINK).map(manual).collect();
        }
        if pair.has_manual() {
            return Ok(vec![]);
        }
        Ok(vec![manual(&[])?])
    }

    /// The void that a person's `unlink` writes at `now`, or `None` when the pair is withdrawn already.
    ///
    /// The void is the first one from `now` on that no manual link of the pair names. It is new, because a void
    /// of the pair that none of them names would have withdrawn the pair, and it is open. The error is that no
    /// such time is left, which takes links that name every second from `now` to the latest one.
    pub fn plan_unlink(
        &self,
        commit: &CommitId,
        session: &SessionKey,
        now: Time,
    ) -> Result<Option<Record>, RecordError> {
        let pair = self.pair_records(commit, session);
        if !pair.open_voids().is_empty() {
            return Ok(None);
        }
        let answered = pair.answered();
        let mut at = now;
        // Each turn passes one of the IDs that are answered, so the loop ends.
        loop {
            let void = Void::new(commit.clone(), session.clone(), at);
            let record = Record::new(Body::Void(void))?;
            if !answered.contains(record.id()) {
                return Ok(Some(record));
            }
            let next = at.seconds().checked_add(1).and_then(Time::new);
            at = next.ok_or(RecordError::BadValue("at"))?;
        }
    }
}
