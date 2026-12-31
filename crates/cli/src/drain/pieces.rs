//! A question about many things that fails as a whole when one of them is damaged.

use register_core::drain::Fault;

/// How often such a question may fail. Each damaged thing among 10,000 costs about fourteen failures, and fewer when they lie side
/// by side. With more damage than this the store does not answer.
const MAX_FAILURES: usize = 500;

/// Asks about all of these, at most `at_once` in one question. `ask` says whether it had an answer. A piece without one is halved until
/// what is damaged is alone, so all the others have their answers. Gives the damaged ones.
///
/// A thing counts as damaged when the question about it alone fails twice and the one about nothing has an answer. When that has none
/// either, the fault is of Git, and halving does not go on.
pub fn in_pieces<T>(
    all: &[T],
    at_once: usize,
    mut ask: impl FnMut(&[T]) -> bool,
) -> Result<Vec<&T>, Fault> {
    let mut damaged = Vec::new();
    let mut failures = 0;
    let mut left: Vec<&[T]> = all.chunks(at_once.max(1)).rev().collect();
    while let Some(piece) = left.pop() {
        if ask(piece) {
            continue;
        }
        failures += 1;
        if failures > MAX_FAILURES {
            return Err(Fault::Git);
        }
        match piece {
            [one] => match ask(piece) {
                true => {}
                false if ask(&[]) => damaged.push(one),
                false => return Err(Fault::Git),
            },
            _ => {
                let (first, second) = piece.split_at(piece.len() / 2);
                left.extend([second, first]);
            }
        }
    }
    Ok(damaged)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Asks about the numbers below `count`, of which these are damaged. Gives the answer, those that were known in the end, and the
    /// size of each question.
    fn asked(
        count: usize,
        at_once: usize,
        is_damaged: impl Fn(usize) -> bool,
    ) -> (Result<Vec<usize>, Fault>, Vec<usize>, Vec<usize>) {
        let all: Vec<usize> = (0..count).collect();
        let (mut known, mut sizes) = (Vec::new(), Vec::new());
        let damaged = in_pieces(&all, at_once, |piece| {
            sizes.push(piece.len());
            let is_whole = !piece.iter().any(|one| is_damaged(*one));
            if is_whole {
                known.extend(piece);
            }
            is_whole
        });
        let damaged = damaged.map(|damaged| damaged.into_iter().copied().collect());
        (damaged, known, sizes)
    }

    // REQ-LINK-008 (ARCHITECTURE section 5.2): more sessions than one question takes are asked about in pieces, and none is left out.
    #[test]
    fn all_are_asked_about_however_many_there_are() {
        for count in [0, 1, 6, 7, 8, 14, 15, 100] {
            let (damaged, known, sizes) = asked(count, 7, |_| false);
            assert_eq!(damaged, Ok(Vec::new()));
            assert_eq!(known, (0..count).collect::<Vec<_>>());
            assert_eq!(sizes.len(), count.div_ceil(7));
            assert!(sizes.iter().all(|size| *size <= 7));
        }
    }

    // REQ-LINK-008 (ARCHITECTURE section 5.2): what is damaged hides itself and nothing else, wherever it lies.
    #[test]
    fn a_damaged_one_hides_only_itself() {
        for (count, at_once) in [(1, 1), (5, 1), (13, 13), (40, 13)] {
            for first in 0..count {
                for second in first..count {
                    let (damaged, known, _) = asked(count, at_once, |n| n == first || n == second);
                    let mut expected = vec![first, second];
                    expected.dedup();
                    assert_eq!(damaged, Ok(expected.clone()));
                    let others = (0..count).filter(|one| !expected.contains(one));
                    assert_eq!(known, others.collect::<Vec<_>>());
                }
            }
        }
        // Of the most that one question takes.
        let (damaged, known, sizes) = asked(10_000, 10_000, |n| n == 4321);
        assert_eq!((damaged, known.len()), (Ok(vec![4321]), 9_999));
        assert!(sizes.len() < 32, "{}", sizes.len());
    }

    // REQ-CAPTURE-009 (ARCHITECTURE section 5.2): Git gives no answer at all, from the start or from some question on. Nothing counts as
    // damaged then, and it is not asked without end.
    #[test]
    fn a_fault_of_git_is_no_damage() {
        let all: Vec<usize> = (0..10_000).collect();
        for last in [0, 1, 2] {
            let mut questions = 0;
            // The first one fails for something else.
            let found = in_pieces(&all, 10_000, |piece| {
                questions += 1;
                questions <= last && piece.len() < 10_000
            });
            assert_eq!(found, Err(Fault::Git), "{last}");
            assert!(questions < 40, "{questions}");
        }
        // One that fails once has its answer the next time.
        for failing in 1..4 {
            let mut questions = 0;
            let found = in_pieces(&all[..1], 7, |_| {
                questions += 1;
                questions != failing
            });
            assert_eq!(found, Ok(Vec::new()));
        }
    }

    // REQ-CAPTURE-009, REQ-NFR-004: with damage everywhere the questions have an end, and the answer is no list that lacks most of them.
    #[test]
    fn a_store_that_is_damaged_everywhere_does_not_answer() {
        let (damaged, _, sizes) = asked(10_000, 10_000, |n| n % 2 == 0);
        assert_eq!(damaged, Err(Fault::Git));
        assert!(sizes.len() < 4 * MAX_FAILURES, "{}", sizes.len());
        // A directory that about forty of them share is not everywhere.
        let (damaged, _, _) = asked(10_000, 10_000, |n| (5_000..5_040).contains(&n));
        assert_eq!(damaged.map(|damaged| damaged.len()), Ok(40));
    }
}
