//! How a scan holds the lock: for one round at a time, and each time after a pause.

use std::time::Duration;

use register_host::{Layout, Locked};

use crate::machine::Machine;
use crate::place::take_lock;

/// How long the lock is left alone between two times that a scan has it. A drain that waits for it asks every 50 milliseconds and
/// gives no sign, so with this it gets its turn.
pub const BETWEEN: Duration = Duration::from_millis(100);

/// How often a round is tried that somebody without a lock came between.
pub const MAX_MOVED: usize = 3;

/// Does a round while it holds the lock, and does it again when it gives None: then somebody without a lock changed the store
/// meanwhile, and the round wrote nothing. A dry run writes nothing at all, so it takes no lock and gives none to the round.
pub fn hold<M: Machine, T>(
    machine: &mut M,
    layout: &Layout,
    is_dry: bool,
    program: &str,
    mut round: impl FnMut(&mut M, Option<Locked>) -> Result<Option<T>, String>,
) -> Result<T, String> {
    for _ in 0..MAX_MOVED {
        let done = match is_dry {
            true => round(machine, None),
            false => {
                machine.pause(BETWEEN);
                let lock = take_lock(machine, layout, program)?;
                let done = round(machine, Some(lock));
                // The system releases it when this program ends, if this fails.
                let _ = machine.unlock(&layout.lock());
                done
            }
        };
        if let Some(done) = done? {
            return Ok(done);
        }
    }
    Err(format!(
        "the register was changed {MAX_MOVED} times by others while the scan wrote to it, and the scan ended there. Run the command again."
    ))
}
