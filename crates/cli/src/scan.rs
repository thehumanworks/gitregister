//! What `scan` needs of the machine to find what the hooks did not tell of (ARCHITECTURE section 5.10): how far back it looks, the
//! files of the agents, and the reflogs. Nothing here writes to the store.

pub mod files;
pub mod reflog;
pub mod since;

use register_adapters::bound as of_text;
use register_core::scan::Bound;
use register_host::{Host, Layout};

use crate::{advice, config};

/// How far back to look: as `--since` says, or else to the first `init` in this repository. When that is not known, or the value
/// says nothing, the words for it name the three forms of a value.
pub fn bound(host: &mut impl Host, layout: &Layout, asked: Option<&str>) -> Result<Bound, String> {
    match asked {
        Some(text) => of_text(text).map_err(|error| format!("{error}.")),
        None => since::read(host, layout).map(Bound::From).ok_or_else(|| {
            let forms = register_adapters::NoBound;
            format!("it is not known when 'init' made the register here, so say with --since from when on to look: {forms}.")
        }),
    }
}

/// Whether `register.strict` is set, or the words for a value that is neither true nor false.
pub fn is_strict(host: &mut impl Host, program: &str) -> Result<bool, String> {
    config::strict(host).map_err(|error| advice::of_config(&error, program))
}
