//! Asks Git about many commits at once, some of which it cannot compare, for [`super::compare`] (ARCHITECTURE section 5.7).

use register_core::ids::CommitId;
use register_host::{Host, HostError, Repo};

use super::compare::Obstacle;
use super::printed::Reached;
use crate::advice;
use crate::code::Code;

/// How often Git can fail before no more commits are looked at. It has an end because Git can refuse thousands of them, for a
/// setting, and is started again after each. For a commit without its directories it is 2 times: Git says nothing of it, so it
/// is asked about once more alone. The words of [`Obstacle::NotReached`] have both numbers.
pub const MOST_FAILURES: usize = 500;

/// One of the two commands, and what its answer says when Git fails.
pub struct Ask<'a> {
    pub command: &'a [&'a str],
    pub reached: fn(&[u8], &[CommitId]) -> Reached,
    /// How often Git can fail. Then nothing is known of the commits that are left.
    pub most_failures: usize,
    /// Whether Git is asked after its first failure if it refuses the command, whatever the commit is.
    pub looks_for_refusal: bool,
}

/// What is done with an answer about some commits: what Git printed, or why there is nothing.
pub type Take<'t, H> =
    dyn FnMut(&mut Code<'_, H>, &[CommitId], Result<&[u8], Obstacle>) -> Result<(), String> + 't;

/// How far the commits were asked about.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Ended {
    /// `take` has had each of them.
    All,
    /// Git failed on one of the first, so the others are left: they may not matter any more, and have a limit of their own.
    WithoutTheOthers,
    /// Git refuses the command for every commit.
    Refused,
}

impl Ask<'_> {
    /// Runs the command for the first commits and the others and gives `take` its answers, each commit once. Git ends at a
    /// commit on which it fails, and is started again for those after it. An answer that is too large is asked for in parts.
    pub fn each<H: Host>(
        &self,
        code: &mut Code<'_, H>,
        first: &[CommitId],
        others: &[CommitId],
        take: &mut Take<'_, H>,
    ) -> Result<Ended, String> {
        let ids = [first, others].concat();
        let mut left = &ids[..];
        // How many at the end are not asked about.
        let mut last = 0;
        let mut failures = 0;
        // How many commits an answer has room for, as far as is known.
        let mut room = ids.len();
        // How many to ask about while the commit is looked for on which Git failed without a word about it.
        let mut looking = None;
        while left.len() > last {
            let now = &left[..left.len() - last];
            if failures == self.most_failures {
                take(code, now, Err(Obstacle::NotReached))?;
                break;
            }
            let count = looking.unwrap_or(room).clamp(1, now.len());
            let part = &now[..count];
            let after = &left[count..];
            let output = code.machine().git(Repo::Code, self.command, &lines(part));
            let printed = match output {
                Ok(output) if output.status == 0 => {
                    take(code, part, Ok(&output.stdout))?;
                    left = after;
                    // Those were commits that change nothing.
                    looking = looking.map(|_| count.saturating_mul(2));
                    if looking.is_none() {
                        room = room.saturating_mul(2);
                    }
                    continue;
                }
                Ok(output) => output.stdout,
                Err(HostError::OutputTooLarge { .. }) => {
                    looking = None;
                    room = count / 2;
                    if count == 1 {
                        take(code, part, Err(Obstacle::TooLarge))?;
                        left = after;
                        room = 1;
                    }
                    continue;
                }
                Err(error) => return Err(advice::of_host(&error, code.program())),
            };
            failures += 1;
            let may_be_refused = self.looks_for_refusal && failures == 1 && printed.is_empty();
            if may_be_refused && is_refused(code, self.command)? {
                take(code, left, Err(Obstacle::NotReached))?;
                return Ok(Ended::Refused);
            }
            let reached = (self.reached)(&printed, part);
            let (done, rest) = part.split_at(reached.done);
            if !done.is_empty() {
                take(code, done, Ok(&printed[..reached.bytes]))?;
            }
            left = &left[reached.done..];
            if left.len() > others.len() {
                last = others.len();
            }
            looking = Some(1);
            if reached.is_next && !rest.is_empty() {
                take(code, &rest[..1], Err(Obstacle::NoPatch))?;
                left = &left[1..];
                looking = None;
            }
        }
        Ok(match last {
            0 => Ended::All,
            _ => Ended::WithoutTheOthers,
        })
    }
}

/// Whether Git fails at this command without any commit, as with a setting that it refuses.
pub fn is_refused<H: Host>(code: &mut Code<'_, H>, command: &[&str]) -> Result<bool, String> {
    let output = code.machine().git(Repo::Code, command, b"");
    let output = output.map_err(|error| advice::of_host(&error, code.program()))?;
    Ok(output.status != 0)
}

/// A line for each commit, as the commands take them.
pub fn lines(ids: &[CommitId]) -> Vec<u8> {
    let lines = ids.iter().flat_map(|id| [id.as_str(), "\n"]);
    lines.collect::<String>().into_bytes()
}
