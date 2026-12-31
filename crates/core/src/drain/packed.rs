//! The weight of a store and the note a drain writes before and after packing (D102, FORMATS section 6).

use register_kernel::canonical::Value;
use register_kernel::limits::{MAX_CANONICAL_BYTES, MAX_INT};

use super::state::{self, Parsed, State, StateError, field};

/// A weight in KiB. The default is what a missing or unreadable note says.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Packed(u64);

impl Packed {
    /// From the four numbers of `git count-objects -v`. Even the largest sum fits in a note.
    pub fn weigh(size: u64, size_pack: u64, count: u64, packs: u64) -> Self {
        let kib = size
            .saturating_add(size_pack)
            .saturating_add(count.saturating_mul(12))
            .saturating_add(packs.saturating_mul(2_048));
        Self(kib.min(MAX_INT))
    }

    /// The number in the note.
    pub fn kib(self) -> u64 {
        self.0
    }

    /// Whether more than 100 MiB and more than a quarter of the last weight have come since.
    pub fn is_due(self, last: Self) -> bool {
        self.0.saturating_sub(last.0) > 102_400.max(last.0 / 4)
    }

    /// When someone else made the store smaller the next growth counts from here.
    pub fn is_lighter_than(self, last: Self) -> bool {
        self.0 < last.0
    }

    /// The bytes of the file.
    pub fn encode(&self) -> Option<Vec<u8>> {
        state::encode(self)
    }

    /// What the bytes of the file say.
    pub fn parse(bytes: &[u8]) -> Result<Parsed<Self>, StateError> {
        state::parse(bytes)
    }
}

impl State for Packed {
    const TYPE: &'static str = "packed";
    const MAX_BYTES: usize = MAX_CANONICAL_BYTES;

    fn fields(&self) -> Vec<(&'static str, Value)> {
        vec![("kib", Value::Int(self.0))]
    }

    fn read(value: &Value) -> Result<Self, StateError> {
        field(value, "kib", Value::as_u64).map(Self)
    }
}
