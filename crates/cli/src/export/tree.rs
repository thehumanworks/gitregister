//! What the trees of the commits have, as far as the paths of the calls need it: the question of `why` (ARCHITECTURE section 5.7),
//! for many files at once.

use register_core::agent_trace::Questions;
use register_core::ids::CommitId;
use register_core::written::Ends;
use register_host::Host;

use crate::code::Code;
use crate::why::tree::ask;

/// The most bytes of the names of one question, so that they fit on a command line. Those for one file and one session are never
/// more.
const MOST_NAMES: usize = 64 * 1024;

/// How many questions are asked for a commit. Each is asked of two commits. A commit of a thousand files needs ten.
const MOST_QUESTIONS: usize = 64;

/// Asks Git what the commit and the one that the range begins with have of the ends of the paths, and says whether every question
/// was asked. Where Git cannot tell, as in a clone that lacks a directory of a commit, there is no answer, and nobody is named
/// for the file.
pub fn answer(
    code: &mut Code<'_, impl Host>,
    commit: &CommitId,
    tip: Option<&CommitId>,
    questions: &mut Questions,
) -> Result<bool, String> {
    let mut commits = vec![commit];
    commits.extend(tip.filter(|tip| *tip != commit));
    // A path that nothing longer can stand for needs no answer.
    let mut waiting: Vec<&mut Ends> = questions
        .values_mut()
        .filter(|ends| ends.asked().next().is_some())
        .collect();
    let mut left = waiting.as_mut_slice();
    for _ in 0..MOST_QUESTIONS {
        if left.is_empty() {
            break;
        }
        let mut bytes = 0;
        let fit = left.iter().take_while(|ends| {
            bytes += ends.asked().map(str::len).sum::<usize>();
            bytes <= MOST_NAMES
        });
        let count = fit.count().max(1);
        let (some, after) = std::mem::take(&mut left).split_at_mut(count);
        ask(code, &commits, some)?;
        left = after;
    }
    Ok(left.is_empty())
}
