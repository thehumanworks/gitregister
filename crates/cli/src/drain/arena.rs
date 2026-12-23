//! A list that grows while what is in it is borrowed. What a round holds on to is kept in two of them: the files, and the
//! prepared captures, which borrow from the files.

use std::cell::{Cell, OnceCell};

/// Each slab has twice the room of the one before it, so this is more than any memory has.
const SLABS: usize = 40;

/// Values that stay where they are until all of them go.
pub struct Arena<T> {
    slabs: [OnceCell<Box<[OnceCell<T>]>>; SLABS],
    count: Cell<usize>,
}

impl<T> Arena<T> {
    pub fn new() -> Arena<T> {
        Arena {
            slabs: [const { OnceCell::new() }; SLABS],
            count: Cell::new(0),
        }
    }

    /// Takes in a value and lends it. None when there is no room for one more.
    pub fn add(&self, value: T) -> Option<&T> {
        let number = self.count.get().checked_add(1)?;
        self.count.set(number);
        // Number 1 is alone in the first slab, 2 and 3 are in the second, 4 to 7 in the third.
        let slab = number.ilog2();
        let size = 1usize.checked_shl(slab)?;
        let of_size = || (0..size).map(|_| OnceCell::new()).collect();
        let slab = self.slabs.get(usize::try_from(slab).ok()?)?;
        let place = slab.get_or_init(of_size).get(number.checked_sub(size)?)?;
        Some(place.get_or_init(|| value))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-NFR-004: what was lent stays while more is added.
    #[test]
    fn values_stay_where_they_are() {
        let arena = Arena::new();
        let lent: Vec<&String> = (0..100)
            .map(|number| arena.add(number.to_string()).unwrap())
            .collect();
        for (number, value) in lent.into_iter().enumerate() {
            assert_eq!(*value, number.to_string());
        }
    }
}
