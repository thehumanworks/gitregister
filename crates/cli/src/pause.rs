//! `pause` and `resume`: whether the hooks record anything (REQ-PRIV-004). The file `state/paused` says so by being there.

use register_host::HostError;
use register_render::terminal::Safe;

use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::{enter_store, there};

/// The answer of `gitregister pause`.
pub fn pause(machine: &mut impl Machine, program: &str) -> Answer {
    answer(machine, program, |machine, path| {
        if there(machine.metadata(path))?.is_some() {
            return Ok(format!(
                "Capture is paused already. '{program} resume' starts it again."
            ));
        }
        machine.write_file_atomic(path, b"")?;
        Ok(format!(
            "Capture is paused: the hooks record nothing in this repository, and what waits to be processed keeps waiting. '{program} resume' starts it again."
        ))
    })
}

/// The answer of `gitregister resume`.
pub fn resume(machine: &mut impl Machine, program: &str) -> Answer {
    answer(machine, program, |machine, path| {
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
            "Capture is on again, and {waited}. What happened while it was paused was not noted; '{program} import <file>' records a session of that time."
        ))
    })
}

/// Runs `change` with the path of the file, in a repository with a store.
fn answer<M: Machine>(
    machine: &mut M,
    program: &str,
    change: impl FnOnce(&mut M, &str) -> Result<String, HostError>,
) -> Answer {
    let layout = match enter_store(machine, program) {
        Ok(layout) => layout,
        Err(problem) => return Answer::failed(problem),
    };
    match change(machine, &format!("{}/state/paused", layout.register())) {
        Ok(line) => Answer::done(vec![Safe::escape(&line)]),
        Err(error) => Answer::failed(advice::of_host(&error, program)),
    }
}
