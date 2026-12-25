//! What a capture does (ARCHITECTURE section 5.3), as functions of values: what a transcript file says once it is
//! redacted, whether there is something new to store, and which earlier snapshots it continues.
//!
//! [`prepare`] is the only way to a [`Prepared`] capture, and a [`Prepared`] is the only way to a new manifest here.
//! What the manifest says comes from a [`Reader`], which is a plain function: it is given the redacted transcript and
//! has nowhere to take the source from. This one is a reader:
//!
//! ```
//! use register_core::capture::{Facts, Reader};
//! let _: Reader = |_format, _given, _redacted| None::<Facts>;
//! ```
//!
//! and one that holds on to the source is not:
//!
//! ```compile_fail,E0308
//! use register_core::capture::{Facts, Reader};
//! let source = b"the file as it is".to_vec();
//! let _: Reader = |_format, _given, _redacted| (source.len() > 1).then(|| None::<Facts>).flatten();
//! ```

mod check;
mod decide;
mod exclude;
mod paths;
mod prefix;
mod prepare;
mod rules;
mod state;

pub use check::check;
pub use decide::{Decision, Known, MAX_REPLACED, Stored, Writing, decide, to_compare};
pub use exclude::{Exclude, ExcludeError};
pub use paths::{Neutral, scope};
pub use prepare::{Facts, Given, Limits, Prepared, Reader, Refusal, Settings, Source, prepare};
pub use rules::Rules;
pub use state::{Captured, Now, Part, settled};
