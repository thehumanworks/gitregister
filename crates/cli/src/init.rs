//! `init`: creates the store and says what to do next.

use register_host::HostError;
use register_render::terminal::Safe;

use crate::advice;
use crate::machine::Machine;
use crate::output::Answer;
use crate::place::enter;

/// The answer of `gitregister init`.
pub fn run(machine: &mut impl Machine, program: &str) -> Answer {
    let layout = match enter(machine, program) {
        Ok(layout) => layout,
        Err(problem) => return Answer::failed(problem),
    };
    let what = match machine.ensure_store() {
        Ok(true) => "Created the register of this repository.",
        Ok(false) => "This repository has a register already. Nothing was changed.",
        Err(error) => {
            let mut problem = advice::of_host(&error, program);
            // Git says nothing that can be passed on, and the usual reason is the disk and not the repository.
            if matches!(error, HostError::GitFailed { .. }) {
                let register = layout.register();
                problem.push_str(&format!(
                    " Check also that {register:?} can be written and that its disk has space."
                ));
            }
            return Answer::failed(problem);
        }
    };
    let lines = [
        what.to_string(),
        format!("  path           {}", layout.store()),
        format!("  object format  {}", layout.object_format.as_str()),
        "Next:".to_string(),
        format!("  {program} import <file>             record a session from its transcript"),
        format!("  {program} link <commit> <session>   say which commit it worked on"),
        format!("  {program} show <commit>             see the sessions of a commit"),
    ];
    Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
}
