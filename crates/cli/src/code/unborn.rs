//! A branch that has no commit yet. There `HEAD` names none, which is no mistake of the person.

use register_host::Host;

use super::{Code, Walk};
use crate::blame::head;
use crate::log::DEFAULT;

/// What is said on such a branch.
pub const NO_COMMIT: &str = "There is no commit on this branch yet";

impl<H: Host> Code<'_, H> {
    /// The walk of a range as [`Code::walk`] gives it. On a branch without a commit there is none for the range that a
    /// command has when none is named.
    pub fn walk_unless_unborn(&mut self, range: &str) -> Result<Option<Walk>, String> {
        match self.walk(range) {
            Err(_) if range == DEFAULT && self.is_unborn()? => Ok(None),
            walked => walked.map(Some),
        }
    }

    /// Why a name or a range is refused: `problem`, and that the branch has no commit yet where that is so.
    pub(super) fn refused(&mut self, problem: String) -> String {
        match self.is_unborn() {
            Ok(true) => format!("{problem} {NO_COMMIT}."),
            Ok(false) => problem,
            Err(error) => error,
        }
    }

    /// Whether `HEAD` names a branch that has no commit yet. One whose ref is damaged leads to none either, and then Git
    /// refuses to go through all refs.
    fn is_unborn(&mut self) -> Result<bool, String> {
        if head(self)?.is_some() {
            return Ok(false);
        }
        let any = ["rev-list", "--max-count=1", "--all"];
        let (status, _) = self.ask(&any, b"")?;
        Ok(status == 0)
    }
}
