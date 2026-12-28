//! The content of the snapshot that a reader shows, wherever this store has it: in the ref of the session of this clone, or in one
//! that is kept of a remote (ARCHITECTURE section 5.5, "A transcript that is not here").

use register_core::ids::{SessionKey, SnapshotId};
use register_core::sync::demand::places;

use super::{SessionContent, Store, StoreError};
use crate::Host;

impl<H: Host> Store<'_, H> {
    /// The session with the transcript of this snapshot, from the first place that has it whole, or none when no place has the
    /// snapshot. Every transcript there is read and compared with its manifest. What is wrong with a place counts only when no
    /// other one has the snapshot, and then the first problem does.
    pub fn read_shown_content(
        &mut self,
        session: &SessionKey,
        snapshot: &SnapshotId,
    ) -> Result<Option<SessionContent>, StoreError> {
        let has_it = |content: &SessionContent| content.transcript().is_some();
        let own = self.read_session_content(session, Some(snapshot));
        let mut problem = match own {
            Ok(content) => match content.filter(has_it) {
                Some(content) => return Ok(Some(content)),
                None => None,
            },
            Err(error) if error.is_about_content() => Some(error),
            Err(error) => return Err(error),
        };
        let remotes = self.remotes()?;
        let kept = remotes.iter().filter_map(|(name, of_remote)| {
            let commit = of_remote.sessions.get(session.id())?;
            Some((name.as_str(), commit))
        });
        for commit in places(None, kept) {
            let read = self.read_session_at(session, commit).and_then(|manifests| {
                self.check_transcript_sizes(&manifests)?;
                self.read_content(manifests, Some(snapshot))
            });
            match read {
                Ok(content) if has_it(&content) => return Ok(Some(content)),
                Ok(_) => {}
                Err(error) if error.is_about_content() => {
                    problem.get_or_insert(error);
                }
                Err(error) => return Err(error),
            }
        }
        problem.map_or(Ok(None), Err)
    }
}
