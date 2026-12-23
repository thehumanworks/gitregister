//! The hook of the agents: a session began, finished a turn or ended.

use std::ffi::OsString;
use std::io::{self, Read, sink};

use register_core::event::{AbsolutePath, Body, Phase, Session};
use register_core::ids::SessionKey;
use register_core::json::{Json, Limits, parse};
use register_host::log::Kind;

use super::{Problem, within, wrong_call};
use crate::machine::Machine;

const OPERATION: &str = "hook-agent";

/// The agents whose hooks call this one.
const PROVIDERS: [&str; 2] = ["claude-code", "codex"];

/// The most that is read of standard input. It can hold the last message of the model.
const LIMITS: Limits = Limits {
    max_bytes: 1024 * 1024,
    max_depth: Limits::TRANSCRIPT_LINE.max_depth,
};

/// What the input says.
enum Told {
    /// Something that no event is written for.
    Nothing,
    Session {
        phase: Phase,
        session: SessionKey,
        transcript: AbsolutePath,
        cwd: AbsolutePath,
    },
    /// Something else than an agent says, with the directory that it names all the same, if it does.
    Damaged(Option<AbsolutePath>),
}

/// Writes down what the agent says of its session.
pub fn report(machine: &mut impl Machine, arguments: &[OsString]) {
    let Some(provider) = arguments.first() else {
        return wrong_call(machine, OPERATION);
    };
    let Some(provider) = PROVIDERS.into_iter().find(|known| provider == known) else {
        return;
    };
    let told = match read(machine.input()) {
        Ok(input) => understand(provider, &input),
        Err(_) => Told::Damaged(None),
    };
    match told {
        Told::Nothing => {}
        Told::Session {
            phase,
            session,
            transcript,
            cwd,
        } => {
            let directory = cwd.clone();
            within(
                machine,
                OPERATION,
                Some(directory.as_str()),
                false,
                |hook| {
                    let at = hook.at()?;
                    hook.record(Body::Session(Session {
                        at,
                        session,
                        phase,
                        transcript,
                        cwd,
                    }))?;
                    match phase {
                        Phase::Start => Ok(()),
                        Phase::Stop | Phase::End => hook.start_drain(),
                    }
                },
            );
        }
        Told::Damaged(cwd) => {
            let directory = cwd.as_ref().map(AbsolutePath::as_str);
            within(machine, OPERATION, directory, false, |_| {
                Err(Problem::Is(Kind::Input))
            });
        }
    }
}

/// The input, up to one byte more than is accepted. The rest is read and dropped, so that the agent can write all of it.
fn read(mut input: impl Read) -> io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let most = LIMITS.max_bytes as u64 + 1;
    input.by_ref().take(most).read_to_end(&mut bytes)?;
    io::copy(&mut input, &mut sink())?;
    Ok(bytes)
}

/// Reads four members of the object and no others.
fn understand(provider: &str, input: &[u8]) -> Told {
    let input = match parse(input, LIMITS) {
        Ok(input @ Json::Object(_)) => input,
        _ => return Told::Damaged(None),
    };
    let text = |name| input.get(name).and_then(Json::as_str);
    let phase = match text("hook_event_name") {
        Some("SessionStart") => Phase::Start,
        // The session in `session_id` is the one that started the sub-agent.
        Some("Stop" | "SubagentStop") => Phase::Stop,
        Some("SessionEnd") => Phase::End,
        _ => return Told::Nothing,
    };
    // Codex documents that it can be null. For `SubagentStop` it is taken to be the file of the session that started the
    // sub-agent, as `session_id` is that session. Claude Code documents both; of Codex's `transcript_path` nothing says it,
    // and no real call was looked at yet (docs/research/agent-hooks.md; packet M3-8 does).
    if matches!(input.get("transcript_path"), None | Some(Json::Null)) {
        return Told::Nothing;
    }
    let path = |name| text(name).and_then(AbsolutePath::new);
    let session = text("session_id");
    let session = session.and_then(|native| SessionKey::new(&format!("{provider}:{native}")));
    match (session, path("transcript_path"), path("cwd")) {
        (Some(session), Some(transcript), Some(cwd)) => Told::Session {
            phase,
            session,
            transcript,
            cwd,
        },
        (_, _, cwd) => Told::Damaged(cwd),
    }
}
