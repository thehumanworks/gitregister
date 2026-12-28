//! What a scan decides, as functions of values (ARCHITECTURE section 5.10).

mod captures;
mod links;
mod reflog;

pub use captures::{Notes, plan_captures};
pub use links::{at_work, can_be_of, decide_as_scan, is_inside, members, news};
pub use reflog::{Made, Origin, Reflog};

use crate::ids::Time;

/// How far back a scan goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Bound {
    /// To whatever there is.
    All,
    /// To this second, which counts too.
    From(Time),
}

impl Bound {
    /// Whether what happened at this time is within the bound.
    pub fn takes(self, at: Time) -> bool {
        match self {
            Bound::All => true,
            Bound::From(first) => at >= first,
        }
    }
}
