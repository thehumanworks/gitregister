//! When a drain packs (D102, model Due). No Git and no clock.
use crate::support::Rng;
use register_core::drain::{Packed, Parsed};
use register_kernel::limits::MAX_INT;

fn weight(kib: u64) -> Packed {
    Packed::weigh(kib, 0, 0, 0)
}

// REQ-NFR-004, REQ-CAPTURE-008
#[test]
fn a_store_is_due_by_what_it_weighs_more() {
    for (then, extra) in [
        (0, 102400),
        (409600, 102400),
        (1_000_000, 250_000),
        (1_000_003, 250_000),
    ] {
        let last = weight(then);
        assert!(!last.is_lighter_than(last));
        assert!(!last.is_due(last));
        assert!(!weight(then + extra).is_due(last));
        assert!(weight(then + extra + 1).is_due(last));
        if then > 0 {
            assert!(weight(then - 1).is_lighter_than(last));
            assert!(!weight(then - 1).is_due(last));
        }
    }
    for (a, b, c, d) in [
        (u64::MAX, 1, 2, 3),
        (1, u64::MAX, 0, 0),
        (0, 0, 1 << 63, 0),
        (0, 0, 0, 1 << 62),
        (MAX_INT - 2, 1, 0, 1),
    ] {
        let full = Packed::weigh(a, b, c, d);
        assert_eq!(full.kib(), MAX_INT);
        assert_eq!(
            Packed::parse(&full.encode().unwrap()),
            Ok(Parsed::Known(full))
        );
    }
}

// REQ-NFR-004, REQ-CAPTURE-008
#[test]
fn small_files_weigh_more_than_their_size() {
    for (count, packs) in [(6400, 0), (0, 50)] {
        let weighed = Packed::weigh(count * 4, 0, count, packs);
        assert_eq!(weighed.kib(), 102400);
        assert!(!weighed.is_due(Packed::default()));
        assert!(Packed::weigh(count * 4, 0, count + 1, packs).is_due(Packed::default()));
        assert!(Packed::weigh(count * 4, 0, count, packs + 1).is_due(Packed::default()));
    }
    assert_eq!(
        Packed::weigh(10, 20, 30, 40).kib(),
        10 + 20 + 30 * 12 + 40 * 2048
    );
}

/// These are model variables. Each is updated by the step, never inferred
/// from the change in the note that the code makes.
#[derive(Default, Debug)]
struct Trial {
    weight: u64,
    note: Packed,
    disk: Packed,
    came: u64,
    counted: u64,
    smaller: bool,
    grown: u64,
    lost: bool,
    packed: usize,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Promise {
    Nothing,
    Enough,
    Eventually,
}

impl Trial {
    fn capture(&mut self, amount: u64) {
        self.weight += amount;
        self.came += amount;
        self.counted += amount;
    }
    fn shrinks(&mut self, amount: u64) {
        self.weight = self.weight.saturating_sub(amount);
        self.smaller = true;
    }
    fn grows(&mut self, amount: u64) {
        self.weight += amount;
        self.grown += amount;
    }
    fn forget(&mut self) {
        self.note = Packed::default();
        self.lost = true;
    }
    fn power_cut(&mut self) {
        self.lost |= self.disk.kib() < self.note.kib();
        self.smaller |= self.disk.kib() > self.note.kib();
        self.note = self.disk;
    }
    fn begins(&mut self) {
        self.came = 0;
        self.recount();
    }
    /// Which of the notes the model counts when packing ends or a lighter store is found.
    fn recount(&mut self) {
        self.counted = 0;
        self.smaller = false;
        self.grown = 0;
        self.lost = false;
    }
    fn drain(&mut self, seed: u64, promise: Promise, action: usize, change: u64) {
        // A command waits, the look fails, or no first note can be written.
        if action == 0 {
            return;
        }
        let now = weight(self.weight);
        let limit = 102_400.max(self.note.kib() / 4);
        let due = now.is_due(self.note);
        if promise == Promise::Enough && self.counted > limit && !self.smaller {
            assert!(due, "seed {seed}: {self:?}");
        }
        if !due {
            let lighter = self.weight < self.note.kib();
            if now.is_lighter_than(self.note) {
                self.note = now;
            }
            if self.smaller || lighter {
                self.counted = 0;
                self.smaller = false;
            }
            if lighter {
                self.grown = 0;
                self.lost = false;
            }
            return;
        }
        if promise == Promise::Nothing {
            assert!(
                self.lost || self.came + self.grown > limit,
                "seed {seed}: {self:?}"
            );
        }
        self.note = now;
        self.begins();
        // A kill before or during the gc, a failure, a success, or a second note that was lost.
        match action {
            1 => return,
            2 => {
                self.grows(change);
                return;
            }
            3 => {}
            4 | 5 => {
                self.shrinks(change);
                self.packed += 1;
            }
            _ => {
                self.grows(change);
                self.packed += 1;
            }
        }
        if action == 5 || action == 6 {
            self.smaller = true;
            return;
        }
        self.note = weight(self.weight);
        self.recount();
    }
}

fn runs(promise: Promise) {
    let mut both = [0, 0];
    for seed in 0..200 {
        let mut trial = Trial::default();
        let mut random = Rng::new(seed);
        for _ in 0..60 {
            let amount = 1 + random.below(175_000) as u64;
            match random.below(13) {
                0 => trial.power_cut(),
                1 => trial.forget(),
                2 => trial.disk = trial.note,
                3 => trial.shrinks(amount),
                4 => trial.grows(amount),
                5 => trial.capture(amount),
                _ => {
                    trial.capture(amount);
                    let action = random.below(8);
                    trial.drain(seed, promise, action, random.below(300_000) as u64);
                }
            }
            both[usize::from(trial.note.kib() > 409600)] += 1;
        }
        if promise == Promise::Eventually {
            // The first new capture has to be packed if hooks go on without another fault.
            let before = trial.packed;
            for _ in 0..64 {
                trial.capture(102_400);
                trial.drain(seed, promise, 4, 1);
                if trial.packed > before {
                    break;
                }
            }
            assert!(trial.packed > before, "seed {seed}: {trial:?}");
        }
    }
    assert!(both[0] > 0 && both[1] > 0, "{both:?}");
}

// REQ-CAPTURE-008, REQ-NFR-004
// model: Due.NothingIsPackedForNothing
#[test]
fn a_drain_packs_again_only_when_as_much_has_come() {
    runs(Promise::Nothing)
}

// REQ-CAPTURE-008, REQ-NFR-004
// model: Due.AsMuchAgainMakesItDue
#[test]
fn as_much_again_makes_the_store_due() {
    runs(Promise::Enough)
}

// REQ-CAPTURE-008, REQ-NFR-004
// model: Due.AStoreThatGrowsIsPacked
#[test]
fn a_store_that_grows_is_packed_at_last() {
    runs(Promise::Eventually)
}
