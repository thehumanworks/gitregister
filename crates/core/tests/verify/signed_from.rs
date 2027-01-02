//! The commits that need no signature, because the user says from where on the ledger of a remote has to be signed.

use std::collections::{BTreeMap, BTreeSet};
use std::convert::Infallible;

use register_core::check::{History, RemoteLedger, Signature};
use register_core::ids::CommitId;
use register_core::verify::{
    Listed, NotInLedger, Outcome, Published, Reason, Signatures, Unproven, Unsigned,
};

use crate::support::{Rng, check};

use Signature::{Accepted, CannotVerify, LeftOut, NotAccepted, NotSigned};

const REMOTES: [&str; 3] = ["a", "b.c", "origin"];

/// Commits by their numbers, a parent before its children, and the ledgers of up to three remotes.
#[derive(Debug)]
struct World {
    parents: Vec<Vec<usize>>,
    says: Vec<Signature>,
    remotes: Vec<Remote>,
    /// Those that an earlier check accepted, as far as it can have.
    earlier: BTreeSet<usize>,
    /// Git lists the commits by their dates, which any clock can have made.
    is_mixed: bool,
}

#[derive(Debug)]
struct Remote {
    head: usize,
    is_whole: bool,
    from: Option<usize>,
}

fn id(number: usize) -> CommitId {
    CommitId::new(&format!("{number:040x}")).unwrap()
}

fn world(rng: &mut Rng, size: usize) -> World {
    let mut parents: Vec<Vec<usize>> = Vec::new();
    for number in 0..size {
        let any = |rng: &mut Rng| rng.below(number);
        parents.push(match rng.below(10) {
            _ if number == 0 => vec![],
            0 => vec![],
            1 | 2 => {
                let two = BTreeSet::from([any(rng), any(rng)]);
                two.into_iter().collect()
            }
            3 => vec![any(rng)],
            _ => vec![number - 1],
        });
    }
    // Often nothing is signed up to some commit, as in the ledger of a team that began to sign.
    let begins = rng.below(size + 1);
    let says = (0..size).map(|number| match rng.below(12) {
        0 => NotSigned,
        1 => NotAccepted,
        2 => CannotVerify,
        _ if number < begins => NotSigned,
        _ => Accepted,
    });
    let says: Vec<Signature> = says.collect();
    let count = 1 + rng.below(REMOTES.len());
    let remotes = (0..count).map(|_| Remote {
        head: size - 1 - rng.below(size.min(4)),
        is_whole: rng.below(12) > 0,
        from: (rng.below(3) > 0).then(|| rng.below(size)),
    });
    let mut world = World {
        remotes: remotes.collect(),
        says,
        parents,
        earlier: BTreeSet::new(),
        is_mixed: rng.below(4) == 0,
    };
    if rng.below(2) == 0 {
        let before = world.before();
        let was_left_out = |number: usize| {
            let mut from = world.remotes.iter().filter_map(|remote| remote.from);
            from.any(|from| before[from][number])
        };
        let earlier = (0..size).filter(|number| world.says[*number] == Accepted);
        let earlier = earlier.filter(|number| !was_left_out(*number));
        world.earlier = earlier.filter(|_| rng.below(2) == 0).collect();
    }
    world
}

impl World {
    /// Whether the second commit is the first or one before it, for each two. The code under test follows the parents from one
    /// commit; this joins ways until there are no new ones.
    fn before(&self) -> Vec<Vec<bool>> {
        let size = self.parents.len();
        let mut before = vec![vec![false; size]; size];
        for (number, parents) in self.parents.iter().enumerate() {
            before[number][number] = true;
            parents
                .iter()
                .for_each(|parent| before[number][*parent] = true);
        }
        for by in 0..size {
            for late in 0..size {
                for early in 0..size {
                    before[late][early] |= before[late][by] && before[by][early];
                }
            }
        }
        before
    }

    /// The commits of a history in the order in which Git lists them.
    fn history(&self, before: &[Vec<bool>], remote: &Remote) -> Vec<usize> {
        let numbers = (0..self.parents.len()).rev();
        let mut history: Vec<usize> = numbers
            .filter(|number| before[remote.head][*number])
            .collect();
        if self.is_mixed {
            history.sort_by_key(|number| number * 7 % 5);
        }
        history
    }

    fn listed(&self, before: &[Vec<bool>]) -> Vec<(String, Option<Vec<Listed>>)> {
        let list = |remote: &Remote| {
            let numbers = self.history(before, remote).into_iter();
            let commits = numbers.map(|number| Listed {
                commit: id(number),
                parents: self.parents[number].iter().copied().map(id).collect(),
                is_signed: self.says[number] != NotSigned,
            });
            remote.is_whole.then(|| commits.collect())
        };
        let remotes = REMOTES.iter().zip(&self.remotes);
        remotes
            .map(|(name, remote)| (name.to_string(), list(remote)))
            .collect()
    }

    /// What the check says with these settings, and the commits that Git was asked about.
    fn judge(
        &self,
        before: &[Vec<bool>],
        from: &BTreeMap<String, CommitId>,
    ) -> (Result<Published, NotInLedger>, Vec<CommitId>) {
        let mut asked = Vec::new();
        let earlier = self.earlier.iter().copied().map(id).collect();
        let judged = Published::judge(&self.listed(before), from, earlier, |commit| {
            asked.push(commit.clone());
            let number = (0..self.says.len()).find(|number| id(*number) == *commit);
            Ok::<_, Infallible>(self.says[number.unwrap()])
        });
        asked.sort();
        let Ok(judged) = judged;
        (judged, asked)
    }

    fn from(&self) -> BTreeMap<String, CommitId> {
        let remotes = REMOTES.iter().zip(&self.remotes);
        let from = remotes.filter_map(|(name, remote)| Some((name.to_string(), id(remote.from?))));
        from.collect()
    }
}

/// The remotes that are here, with their numbers of commits.
fn whole<'w>(
    world: &'w World,
    before: &[Vec<bool>],
) -> Vec<(&'static str, &'w Remote, Vec<usize>)> {
    let remotes = REMOTES.into_iter().zip(&world.remotes);
    let whole = remotes.filter(|(_, remote)| remote.is_whole);
    whole
        .map(|(name, remote)| (name, remote, world.history(before, remote)))
        .collect()
}

// REQ-LEDGER-006: a commit is left out exactly when every remote whose ledger has it names it or one after it. Git is asked once
// about each other one that has a signature, and a failure names the remotes that ask for it.
#[test]
fn a_commit_is_left_out_exactly_when_every_remote_says_so() {
    check(6_000, 12, world, |world| {
        let before = world.before();
        let whole = whole(world, &before);
        let (judged, asked) = world.judge(&before, &world.from());

        let unusable = whole.iter().find(|(_, remote, history)| {
            let from = remote.from.as_ref();
            from.is_some_and(|from| !history.contains(from))
        });
        if let Some((name, ..)) = unusable {
            assert_eq!(judged, Err(NotInLedger(name.to_string())));
            assert!(asked.is_empty());
            return true;
        }

        let leaves_out =
            |remote: &Remote, number: usize| remote.from.is_some_and(|from| before[from][number]);
        let (mut left_out, mut expected, mut failing) = (0, Vec::new(), BTreeMap::new());
        let mut counts = [0; 5];
        for number in 0..world.parents.len() {
            let here = whole.iter().filter(|(.., list)| list.contains(&number));
            let here: Vec<_> = here.collect();
            let asking = here
                .iter()
                .filter(|(_, remote, _)| !leaves_out(remote, number));
            let asking: Vec<String> = asking.map(|(name, ..)| name.to_string()).collect();
            if asking.is_empty() {
                left_out += u64::from(!here.is_empty());
                continue;
            }
            let says = world.says[number];
            let is_earlier = world.earlier.contains(&number);
            if says != NotSigned && !is_earlier {
                expected.push(id(number));
            }
            let (count, why) = match says {
                Accepted if is_earlier => (4, None),
                Accepted => (0, None),
                NotSigned => (1, Some(Unproven::NotSigned)),
                NotAccepted => (2, Some(Unproven::NotAccepted)),
                CannotVerify => (3, Some(Unproven::CannotVerify)),
                LeftOut => unreachable!(),
            };
            counts[count] += 1;
            failing.extend(why.map(|why| (id(number), (why, asking))));
        }
        let judged = judged.unwrap();
        let found = Signatures::of(&judged.ledgers, &judged.accepted_earlier);
        assert_eq!(asked, expected);
        assert_eq!(found.left_out(), left_out);
        let found_counts = [
            found.accepted(),
            found.unsigned(),
            found.refused(),
            found.unverified(),
            found.accepted_earlier(),
        ];
        assert_eq!(found_counts, counts);
        assert_eq!(found.checked(), counts[..4].iter().sum::<u64>());
        let named = found.failing().iter();
        let named = named.map(|one| (one.commit.clone(), (one.why, one.remotes.clone())));
        assert_eq!(named.collect::<BTreeMap<_, _>>(), failing);
        let is_whole = whole.len() == world.remotes.len();
        let expected = match (counts[1] + counts[2], counts[3]) {
            (0, 0) if is_whole => Outcome::Pass,
            (0, _) if is_whole => Outcome::NotChecked(Reason::NoSignatureProgram),
            _ => Outcome::Fail,
        };
        assert_eq!(found.outcome(), expected);
        true
    });
}

// REQ-LEDGER-006, REQ-LEDGER-003: without the setting the ledgers are judged as before there was one.
#[test]
fn without_the_setting_nothing_is_left_out() {
    check(2_000, 12, world, |world| {
        let before = world.before();
        let (judged, _) = world.judge(&before, &BTreeMap::new());
        let remotes = REMOTES.iter().zip(&world.remotes);
        let ledgers = remotes.map(|(name, remote)| {
            let commits = world.history(&before, remote).into_iter();
            let commits = commits.map(|number| (id(number), world.says[number]));
            RemoteLedger {
                remote: name.to_string(),
                history: match remote.is_whole {
                    true => History::Whole(commits.collect()),
                    false => History::NotRead,
                },
            }
        });
        let judged = judged.unwrap();
        assert_eq!(judged.ledgers, ledgers.collect::<Vec<_>>());
        let found = Signatures::of(&judged.ledgers, &judged.accepted_earlier);
        found.left_out() == 0
    });
}

// REQ-LEDGER-006: the commit that can be named for the unsigned ones is the last of them, and there is none when something signed
// does not come after it, or when the user has named one already.
#[test]
fn unsigned_commits_are_a_beginning_when_everything_signed_came_after_them() {
    check(6_000, 12, world, |world| {
        let before = world.before();
        let (Ok(judged), _) = world.judge(&before, &world.from()) else {
            return true;
        };
        let mut expected = Vec::new();
        for (name, remote, history) in whole(world, &before) {
            let is_left_out = |number: usize| remote.from.is_some_and(|from| before[from][number]);
            let unsigned: Vec<usize> = history
                .iter()
                .copied()
                .filter(|number| world.says[*number] == NotSigned && !is_left_out(*number))
                .collect();
            let is_after = |number: &&usize| {
                let mut all = 0..world.says.len();
                all.any(|other| before[**number][other] && world.says[other] != NotSigned)
            };
            let is_last = |last: &&usize| unsigned.iter().all(|number| before[**last][*number]);
            // An end has no unsigned commit after it.
            let is_end = |end: &&usize| {
                let mut unsigned = unsigned.iter();
                !unsigned.any(|number| number != *end && before[*number][**end])
            };
            let is_beside = |one: &&usize| {
                let mut signed = history.iter().filter(|n| world.says[**n] != NotSigned);
                signed.any(|signed| !before[*signed][**one])
            };
            let beside = || unsigned.iter().filter(is_end).find(is_beside);
            let how = match unsigned.iter().find(is_after) {
                Some(after) => Some(Unsigned::AmongSigned(id(*after))),
                None if remote.from.is_some() => {
                    let first = unsigned.first();
                    first.map(|first| Unsigned::NotLeftOut(id(*first)))
                }
                None => match beside() {
                    Some(beside) => Some(Unsigned::AmongSigned(id(*beside))),
                    None => {
                        let last = unsigned.iter().find(is_last);
                        last.map(|last| Unsigned::Beginning(id(*last)))
                    }
                },
            };
            expected.extend(how.map(|how| (name.to_string(), how)));
        }
        judged.unsigned == expected
    });
}

// REQ-LEDGER-006: who has said from where on has to be signed is not told to say it again for a commit that somebody published
// without a key since then, be it on top of the named one or beside it.
#[test]
fn an_unsigned_commit_that_the_named_one_does_not_leave_out_is_no_beginning() {
    let how = |parents: &[&[usize]], says: &[Signature], from: Option<usize>| {
        let world = World {
            parents: parents.iter().map(|parents| parents.to_vec()).collect(),
            says: says.to_vec(),
            remotes: vec![Remote {
                head: says.len() - 1,
                is_whole: true,
                from,
            }],
            earlier: BTreeSet::new(),
            is_mixed: false,
        };
        let (judged, _) = world.judge(&world.before(), &world.from());
        let unsigned = judged.unwrap().unsigned.into_iter();
        unsigned.map(|(_, how)| how).collect::<Vec<_>>()
    };
    let line: [&[usize]; 3] = [&[], &[0], &[1]];
    let nothing = [NotSigned; 3];
    assert_eq!(how(&line, &nothing, None), [Unsigned::Beginning(id(2))]);
    assert_eq!(how(&line, &nothing, Some(1)), [Unsigned::NotLeftOut(id(2))]);
    assert_eq!(how(&line, &nothing, Some(2)), []);
    // The signature can be left out itself.
    let first = [Accepted, NotSigned, NotSigned];
    assert_eq!(how(&line, &first, Some(1)), [Unsigned::AmongSigned(id(2))]);
    // The third commit forks below the named one, and a signed merge brings it in.
    let side: [&[usize]; 4] = [&[], &[0], &[0], &[1, 2]];
    let says = [NotSigned, NotSigned, NotSigned, Accepted];
    assert_eq!(how(&side, &says, Some(1)), [Unsigned::NotLeftOut(id(2))]);
}

// REQ-LEDGER-006: a start that nobody signed, joined with a ledger that has something signed, is no beginning.
#[test]
fn an_unsigned_start_beside_something_signed_is_no_beginning() {
    let how = |parents: &[&[usize]], says: &[Signature]| {
        let world = World {
            parents: parents.iter().map(|parents| parents.to_vec()).collect(),
            says: says.to_vec(),
            remotes: vec![Remote {
                head: says.len() - 1,
                is_whole: true,
                from: None,
            }],
            earlier: BTreeSet::new(),
            is_mixed: false,
        };
        let (judged, _) = world.judge(&world.before(), &BTreeMap::new());
        let unsigned = judged.unwrap().unsigned.into_iter();
        unsigned.map(|(_, how)| how).collect::<Vec<_>>()
    };
    // Two commits of before, a new start, and the join.
    let joined: [&[usize]; 4] = [&[], &[0], &[], &[2, 1]];
    let among = [Unsigned::AmongSigned(id(2))];
    for old in [Accepted, NotAccepted, CannotVerify] {
        assert_eq!(how(&joined, &[old, old, NotSigned, Accepted]), among);
        // The old ledger had a beginning of its own.
        assert_eq!(how(&joined, &[NotSigned, old, NotSigned, Accepted]), among);
    }
    // A signed commit that forks below the last unsigned one.
    let fork: [&[usize]; 4] = [&[], &[0], &[0], &[1, 2]];
    let says = [NotSigned, Accepted, NotSigned, Accepted];
    assert_eq!(how(&fork, &says), among);
    // Only the join is signed, and it follows both ends: nothing signed is beside them, and no one commit has both before it.
    let says = [NotSigned, NotSigned, NotSigned, Accepted];
    assert_eq!(how(&joined, &says), []);
    // The join is unsigned too, so it can be named.
    assert_eq!(how(&joined, &[NotSigned; 4]), [Unsigned::Beginning(id(3))]);
}

// REQ-LEDGER-003: what Git could not say is no verdict of a commit.
#[test]
fn a_question_that_fails_ends_the_check() {
    let listed = Listed {
        commit: id(1),
        parents: vec![],
        is_signed: true,
    };
    let listed = [("origin".to_string(), Some(vec![listed]))];
    let judged = Published::judge(&listed, &BTreeMap::new(), BTreeSet::new(), |_| Err("no"));
    assert_eq!(judged, Err("no"));
}
