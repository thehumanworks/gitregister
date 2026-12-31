//! `pause` and `resume`: whether the hooks record anything (REQ-PRIV-004). The file `state/paused` says so by being there.

use std::time::Duration;

use register_host::{HostError, Layout, Locked};
use register_render::terminal::Safe;

use crate::advice;
use crate::drain;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{enter_store, there, wait_for_lock_of_store};

/// How often it is asked whether a drain runs where there are no locks: for about as long as a lock is waited for.
const TRIES: usize = 200;
const PAUSE: Duration = Duration::from_millis(50);

/// The answer of `gitregister pause`.
pub fn pause(machine: &mut impl Machine, program: &str) -> Answer {
    answer(machine, program, |machine, layout, path| {
        let is_paused = there(machine.metadata(path))?.is_some();
        if !is_paused {
            machine.write_file_atomic(path, b"")?;
        }
        // A drain that begins from here on finds the file. One that ran before can be within a capture.
        let rest = match quiet(machine, layout) {
            Ok(()) => "",
            Err(Uncertain::Lock) => {
                " A drain may still be finishing one capture that it began before; it takes no other."
            }
            Err(Uncertain::Announcement) => {
                " A drain or another gitregister command may still be finishing one capture that it began before; it takes no other."
            }
        };
        Ok(match is_paused {
            true => {
                format!("Capture is paused already. '{program} resume' starts it again.{rest}")
            }
            false => format!(
                "Capture is paused: the hooks record nothing in this repository, and what waits to be processed keeps waiting. '{program} resume' starts it again.{rest}"
            ),
        })
    })
}

enum Uncertain {
    Lock,
    Announcement,
}

/// Waits until no drain runs that began before now. Without locks another command may have announced itself.
fn quiet(machine: &mut impl Machine, layout: &Layout) -> Result<(), Uncertain> {
    let path = layout.lock();
    match wait_for_lock_of_store(machine, layout) {
        // The system releases it when this program ends, if this fails.
        Ok(Some(Locked::Held)) => {
            let _ = machine.unlock(&path);
            Ok(())
        }
        // Then the drains announce themselves.
        Ok(Some(Locked::Unsupported)) => {
            for attempt in 0..TRIES {
                if attempt > 0 {
                    machine.pause(PAUSE);
                }
                match drain::running(machine, layout) {
                    Ok(None) => return Ok(()),
                    Ok(Some(_)) => {}
                    Err(_) => return Err(Uncertain::Announcement),
                }
            }
            Err(Uncertain::Announcement)
        }
        Ok(Some(Locked::Busy) | None) | Err(_) => Err(Uncertain::Lock),
    }
}

/// The answer of `gitregister resume`.
pub fn resume(machine: &mut impl Machine, program: &str) -> Answer {
    answer(machine, program, |machine, _, path| {
        if there(machine.metadata(path))?.is_none() {
            return Ok("Capture is on. It was not paused.".to_string());
        }
        machine.remove_file(path)?;
        // As a hook does it, for the events that waited. If it cannot be started, the next hook starts one.
        let waited = match machine.spawn_detached(&["drain"]) {
            Ok(()) => "anything that waited is being processed",
            Err(_) => "anything that waited is processed at the next commit or turn of an agent",
        };
        Ok(format!(
            "Capture is on again, and {waited}. What happened while it was paused was not noted; '{program} scan' finds the sessions and commits of that time."
        ))
    })
}

/// Runs `change` with the layout and the path of the file, in a repository with a store.
fn answer<M: Machine>(
    machine: &mut M,
    program: &str,
    change: impl FnOnce(&mut M, &Layout, &str) -> Result<String, HostError>,
) -> Answer {
    let layout = match enter_store(machine, program) {
        Ok(layout) => layout,
        Err(problem) => return Answer::failed(problem),
    };
    let path = format!("{}/state/paused", layout.register());
    match change(machine, &layout, &path) {
        Ok(line) => Answer::done(vec![Safe::escape(&line)]),
        Err(error) => Answer::failed(advice::of_host(&error, program)),
    }
}
