//! `private` and `allow`: whether a session may be shared (REQ-PRIV-004). They change nothing in the store.

use register_core::ids::{SessionKey, Time};
use register_core::sync::{Parsed, State, StateFile};
use register_render::terminal::Safe;

use crate::advice;
use crate::machine::Machine;
use crate::named;
use crate::output::{Answer, Status};
use crate::place::{enter_store, open, there};
use crate::words::repeated;

/// The most that is read of a state file.
const MOST_READ: u64 = 1024 * 1024;

/// The answer of `gitregister private` and of `gitregister allow`.
pub fn run(machine: &mut impl Machine, wish: State, name: &str, program: &str) -> Answer {
    match set(machine, wish, name, program) {
        Ok(Some((session, is_new))) => {
            Answer::done(vec![Safe::escape(&line(&session, wish, is_new, program))])
        }
        Ok(None) => Answer {
            notes: vec![format!(
                "no session '{}' is recorded here, and nothing was changed. '{program} sessions' lists the sessions.",
                repeated(name)
            )],
            status: Status::No,
            ..Answer::done(Vec::new())
        },
        Err(problem) => Answer::failed(problem),
    }
}

/// Writes the state of the session unless it has it. Gives the session and whether this changed something, or none when
/// nothing is recorded about such a session.
fn set(
    machine: &mut impl Machine,
    wish: State,
    name: &str,
    program: &str,
) -> Result<Option<(SessionKey, bool)>, String> {
    let layout = enter_store(machine, program)?;
    let name = named::parse(name, program)?;
    let head = open(machine, &layout).ledger_head();
    let head = head.map_err(|error| advice::of_store(&error, program))?;
    let Some(session) = named::known(machine, &layout, head.as_ref(), &name, program)? else {
        return Ok(None);
    };
    let path = format!(
        "{}/state/sharing/{}",
        layout.register(),
        session.id().as_str()
    );
    let of_host = |error| advice::of_host(&error, program);
    let old = there(machine.read_file(&path, MOST_READ)).map_err(of_host)?;
    match old.as_deref().map(StateFile::parse) {
        Some(Ok(Parsed::Known(old))) if old.state == wish => return Ok(Some((session, false))),
        // It counts as private, and what else a newer version says in it is not known.
        Some(Ok(Parsed::Newer)) if wish == State::Never => return Ok(Some((session, false))),
        Some(Ok(Parsed::Newer)) => {
            return Err(format!(
                "{path:?} was written by a newer gitregister, and nothing was changed. Update gitregister, then run the command again."
            ));
        }
        // A damaged file is replaced: the person says now what it has to be.
        Some(Ok(Parsed::Known(_)) | Err(_)) | None => {}
    }
    let at = Time::new(machine.now() / 1_000_000_000)
        .ok_or("the clock of this machine is wrong, and the time has to be noted. Set it right.")?;
    let bytes = StateFile { at, state: wish }.encode();
    let bytes = bytes.map_err(|error| error.to_string())?;
    machine.write_file_atomic(&path, &bytes).map_err(of_host)?;
    Ok(Some((session, true)))
}

/// What is now the case.
fn line(session: &SessionKey, wish: State, is_new: bool, program: &str) -> String {
    let session = session.as_str();
    let already = if is_new { "" } else { " already" };
    match wish {
        State::Never => format!(
            "{session} is private{already}: neither its transcript nor its links are shared from this clone. '{program} allow {session}' takes that back."
        ),
        State::Allow => format!(
            "{session} may be shared{already} when sharing is on, also if it would be held back by itself. '{program} private {session}' takes that back."
        ),
    }
}
