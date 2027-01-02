//! Generated orders of pushes, their syncs and other commands beside a run that waits for a key, against the promises of the model
//! `verification/models/sharing/AutoSync.tla`. A failing order is printed with its steps.

use super::world::{NOW, machine, mark, nested};
use super::*;
use crate::random::Rng;

/// What happens before the key answers: the actions of the model that are not of the run.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Step {
    /// A push to `origin` whose sync runs to its end.
    Pushes,
    /// The same with a commit whose event no drain has read.
    PushesAnEvent,
    /// A push to `origin` whose sync is killed at once.
    PushesAlone,
    /// A push to `origin` that ends only when the run has ended, and is followed then.
    PushesLong,
    /// A push to the other remote whose sync runs to its end.
    PushesElsewhere,
    /// A push that names no process, a moment old, whose sync runs to its end.
    PushesUnseen,
    Fetches,
    /// A person runs `sync`, with a key that signs at once.
    Syncs,
    Nothing,
}

use Step::*;

const STEPS: [Step; 9] = [
    Pushes,
    PushesAnEvent,
    PushesAlone,
    PushesLong,
    PushesElsewhere,
    PushesUnseen,
    Fetches,
    Syncs,
    Nothing,
];

/// The run that waits for the key.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Main {
    /// A person's.
    Typed,
    /// That of a push.
    Follows,
}

/// Who runs, and which steps come before each answer.
type Order = (Main, Vec<(Vec<Step>, Says)>);

fn order(rng: &mut Rng) -> Order {
    let main = *rng.pick(&[Main::Typed, Main::Follows]);
    let answers = (0..4).map(|_| {
        let steps = (0..1 + rng.below(3)).map(|_| *rng.pick(&STEPS)).collect();
        (
            steps,
            *rng.pick(&[Says::Yes, Says::Yes, Says::Yes, Says::No]),
        )
    });
    (main, answers.collect())
}

/// The pushes so far.
#[derive(Default)]
struct Pushes {
    /// Each with its remote and whether its sync was killed.
    all: Vec<(&'static str, Push, bool)>,
    /// Those of them that are under way.
    open: Vec<usize>,
    /// How many came.
    count: u64,
    /// How often a step had the key asked.
    asked: usize,
    /// Whether a person's `sync` tried again after the last no.
    is_tried_again: bool,
}

impl Pushes {
    fn next(&mut self) -> u64 {
        self.count += 1;
        self.count
    }

    /// Runs the sync of a push to `origin`. Whether it asks the key depends on whether somebody waits for it (OneAutomaticQuestion)
    /// and on what is remembered (AnAutomaticSyncDoesNotAskAgain).
    fn follows(&mut self, two: &Two, signer: &Signer, remote: &str, push: &Push, may_ask: bool) {
        let asked = nested(signer, || follow(two, remote, push));
        assert!(asked == 0 || may_ask, "asked beside another question");
        self.asked += asked;
    }

    fn act(&mut self, two: &Two, signer: &Signer, step: Step) {
        let number = match step {
            Fetches | Syncs | Nothing => 0,
            _ => self.next(),
        };
        match step {
            Pushes | PushesAlone => {
                let push = Push::is_made(two, "origin", number);
                if step == Pushes {
                    self.follows(two, signer, "origin", &push, false);
                }
                self.all.push(("origin", push, step == PushesAlone));
            }
            PushesAnEvent => {
                let mut push = Push::begins_with_an_event(two, "origin", number);
                push.sends(two, "origin");
                push.ends();
                self.follows(two, signer, "origin", &push, false);
                self.all.push(("origin", push, false));
            }
            PushesLong => {
                let push = Push::begins(two, "origin", number);
                self.open.push(self.all.len());
                self.all.push(("origin", push, false));
            }
            PushesElsewhere => {
                let push = Push::is_made(two, "other", number);
                self.follows(two, signer, "other", &push, true);
                self.all.push(("other", push, false));
            }
            PushesUnseen => {
                let push = Push::is_made(two, "origin", number);
                mark(two, "origin", number, None, NOW - 5);
                self.follows(two, signer, "origin", &push, false);
                self.all.push(("origin", push, false));
            }
            Fetches => drop(two.run(&two.a, &["fetch", "origin"])),
            Syncs => {
                self.asked += nested(signer, || drop(person(two, "origin", 0)));
                self.is_tried_again = true;
            }
            Nothing => {}
        }
    }

    /// The promises that hold at every moment: ShownAsDoneIsDone.
    fn hold(&self, two: &Two, other: &str) {
        for (remote, push, _) in &self.all {
            let place = if *remote == "origin" {
                &two.remote
            } else {
                other
            };
            assert!(
                push.is_marked(two) || links_to(place, &push.commit),
                "{} is not there and not shown",
                push.commit
            );
        }
    }
}

/// Runs the first sync beside this order and checks the promises. Without `signs` nobody is asked, and the steps come before it.
fn holds(git_program: &std::path::Path, (main, answers): &Order) {
    let (two, signer) = Two::signing("ledger", git_program);
    let other = two.a.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(&two.a.code, &["remote", "add", "other", &other]);
    two.a.ok(&["share", "other", "ledger"]);
    sets_auto(&two, "origin", "true");
    sets_auto(&two, "other", "true");
    let mut pushes = Pushes::default();
    let number = pushes.next();
    let first = Push::is_made(&two, "origin", number);
    let id = first.id().to_string();
    pushes.all.push(("origin", first, false));
    let arguments = match main {
        Main::Typed => vec!["sync", "origin"],
        Main::Follows => vec!["sync", "--after-push", "origin", "--pid", &id],
    };
    let mut said_no = false;
    let mut round = 0;
    let mut skips = 0;
    signer.run_beside(&mut machine(&two), &arguments, |_| {
        if skips > 0 {
            skips -= 1;
            return Says::Yes;
        }
        // ANoIsKept, AnAutomaticSyncDoesNotAskAgain: but for a person's `sync` nobody asks after a no.
        assert!(!said_no, "asked again after a no");
        let (steps, says) = answers.get(round).cloned().unwrap_or((vec![], Says::Yes));
        round += 1;
        let before = pushes.asked;
        pushes.is_tried_again = false;
        for step in steps {
            pushes.act(&two, &signer, step);
            pushes.hold(&two, &other);
        }
        skips = pushes.asked - before;
        said_no = says == Says::No;
        says
    });
    pushes.hold(&two, &other);
    // EveryRunEnds, and what it leaves.
    assert!(no_directory(&two.a));
    assert_eq!(two.a.error(), said_no.then_some("unsigned"));
    for at in std::mem::take(&mut pushes.open) {
        let push = &mut pushes.all[at].1;
        push.sends(&two, "origin");
        push.ends();
        follow(&two, "origin", &pushes.all[at].1);
    }
    pushes.hold(&two, &other);
    // EveryPushIsFollowed, NothingWaitsWithoutAReason: with nothing remembered only a push whose own sync was killed can wait, or one
    // whose marker names no process.
    let error = two.a.error();
    assert_eq!(error, said_no.then_some("unsigned"));
    for (remote, push, is_killed) in &pushes.all {
        let place = if *remote == "origin" {
            &two.remote
        } else {
            &other
        };
        let is_there = links_to(place, &push.commit);
        let has_reason = *remote == "origin" && (error.is_some() || *is_killed);
        assert!(is_there || has_reason, "{remote} lacks {}", push.commit);
    }
    // And a person's `sync` ends every wait but that of a push that nobody can look at.
    let _ = person(&two, "origin", 0);
    let unseen = pushes
        .all
        .iter()
        .filter(|(_, push, _)| push.is_marked(&two));
    for (_, push, _) in unseen {
        assert!(push.has_no_process(&two), "{} waits", push.commit);
    }
    let all = pushes.all.iter().filter(|(remote, ..)| *remote == "origin");
    all.for_each(|(_, push, _)| assert!(links_to(&two.remote, &push.commit)));
    assert_eq!(two.a.error(), None);
    for commit in two.published() {
        two.is_signed_well(&signer, &commit);
    }
}

// REQ-SYNC-008, model: AutoSync (EveryPushIsFollowed, EveryPushIsDecided, NothingWaitsWithoutAReason, ShownAsDoneIsDone,
// OneAutomaticQuestion, ANoIsKept, AnAutomaticSyncDoesNotAskAgain, NoFailureIsStale, EveryRunEnds): each step alone before a
// signature, beside a sync that was typed and one that was not, and generated orders of several.
#[test]
fn every_push_is_followed_while_a_key_waits() {
    let mains = [Main::Typed, Main::Follows];
    let alone = mains
        .into_iter()
        .flat_map(|main| STEPS.map(|step| -> Order { (main, vec![(vec![step], Says::Yes)]) }));
    let generated = (0..15).map(|seed| order(&mut Rng::new(seed)));
    let all: Vec<Order> = alone.chain(generated).collect();
    for (at, order) in all.iter().enumerate() {
        // The Gits take turns, so that each has half of them.
        let gits = gits();
        println!("{at}: {order:?}");
        holds(&gits[at % gits.len()], order);
    }
}

// REQ-SYNC-008, model: AutoSync.EveryPushIsFollowed for a clone that does not sign: two pushes in every order of what makes them up,
// one of them with an event that no drain has read.
#[test]
fn every_push_is_followed_without_a_key() {
    /// What can be left of a push: its end, and its sync.
    #[derive(Debug, Clone, Copy, PartialEq, Eq)]
    enum Part {
        Ends(usize),
        Follows(usize),
        Typed,
    }
    use Part::*;
    let orders: [&[Part]; 6] = [
        &[Ends(0), Follows(0), Ends(1), Follows(1)],
        &[Ends(0), Ends(1), Follows(0), Follows(1)],
        &[Ends(0), Ends(1), Follows(1), Follows(0)],
        &[Ends(1), Follows(1), Ends(0), Follows(0)],
        &[Ends(0), Typed, Follows(0), Ends(1), Typed, Follows(1)],
        &[Typed, Ends(1), Ends(0), Typed],
    ];
    for order in orders {
        for with_event in 0..2 {
            let two = without_key("ledger", gits()[0].clone());
            let mut pushes: Vec<Push> = (0..2)
                .map(|at| match at == with_event {
                    true => Push::begins_with_an_event(&two, "origin", at + 1),
                    false => Push::begins(&two, "origin", at + 1),
                })
                .collect();
            for part in order {
                match part {
                    Ends(at) => {
                        pushes[*at].sends(&two, "origin");
                        pushes[*at].ends();
                    }
                    Follows(at) => follow(&two, "origin", &pushes[*at]),
                    Typed => drop(person(&two, "origin", 0)),
                }
                for push in &pushes {
                    assert!(push.is_marked(&two) || links_to(&two.remote, &push.commit));
                }
            }
            for push in &pushes {
                assert!(
                    links_to(&two.remote, &push.commit),
                    "{order:?} {with_event}"
                );
                assert!(!push.is_marked(&two), "{order:?} {with_event}");
            }
        }
    }
}

// REQ-SYNC-008, REQ-QUERY-009, model: AutoSync.NothingWaitsWithoutAReason: when every program has ended, a push that still waits is
// shown with its reason and with the command that follows it, and one without a reason does not wait.
#[test]
fn nothing_waits_without_a_reason_when_every_program_has_ended() {
    let row = |two: &Two| {
        let ran = run_on(&["status"], &mut machine(two));
        let rows = ran.out.lines().filter(|line| line.contains("a push waits"));
        rows.map(|row| row.trim().to_string()).collect::<Vec<_>>()
    };
    let shown = |why: &str| {
        vec![format!(
            "a push waits for a sync{why}: 'gitregister sync origin' follows it"
        )]
    };
    // Followed.
    let two = without_key("ledger", gits()[0].clone());
    let push = Push::is_made(&two, "origin", 1);
    // Its own sync was killed before it did anything.
    assert_eq!(row(&two), shown(""));
    follow(&two, "origin", &push);
    assert_eq!(row(&two), [""; 0]);
    // The remote is away, so nothing is remembered and the push waits.
    let away = two.a.dir.at("away.git");
    let push = Push::is_made(&two, "origin", 2);
    fs::rename(&two.remote, &away).unwrap();
    follow(&two, "origin", &push);
    assert_eq!(row(&two), shown(""));
    fs::rename(&away, &two.remote).unwrap();
    // It refuses.
    two.hook("pre-receive", "exit 1");
    follow(&two, "origin", &push);
    assert_eq!(row(&two), shown(", which failed"));
    fs::remove_file(format!("{}/hooks/pre-receive", two.remote)).unwrap();
    let _ = person(&two, "origin", 0);
    assert_eq!(row(&two), [""; 0]);
    // A `fetch` takes a failure of the look away and sends nothing.
    let push = Push::is_made(&two, "origin", 3);
    follow(&two, "origin", &push);
    let runs = Push::begins(&two, "origin", 4);
    assert_eq!(row(&two), shown(", and may still be under way"));
    drop(runs);
    follow(&two, "origin", &push);
    assert_eq!(row(&two), [""; 0]);
}
