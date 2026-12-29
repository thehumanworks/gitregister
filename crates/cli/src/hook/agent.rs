//! The hook of the agents: a session began, finished a turn or ended.

use std::ffi::OsString;
use std::io::{self, Read, sink};

use register_core::event::{self, AbsolutePath, Body, Event, Phase};
use register_core::ids::SessionKey;
use register_core::json::{Json, Limits, parse};
use register_host::log::Kind;
use register_host::{EntryKind, HookPlace};

use super::{Problem, event_of, within, work_at_time, wrong_call};
use crate::antigravity;
use crate::machine::Machine;

const OPERATION: &str = "hook-agent";

/// An agent whose hooks call this one.
struct Provider {
    name: &'static str,
    /// The keys at the top of the input, and the variables, by which another program says who it is that runs the hooks of
    /// this agent. Its sessions are none of the agent's, and a transcript of its own is read by nothing here.
    foreign_keys: &'static [&'static str],
    foreign_variables: &'static [&'static str],
}

/// Every one, with what is known of others that run its hooks (`docs/research/more-agents.md`). Grok Build, once Cursor, is
/// two programs, and the settings of Claude Code are read by both. What the one in the terminal gives a hook has keys that
/// Claude Code does not have, and none of those that it has.
const PROVIDERS: [Provider; 3] = [
    Provider {
        name: "claude-code",
        foreign_keys: &["cursor_version"],
        foreign_variables: &["CURSOR_VERSION", "GROK_HOOK_EVENT"],
    },
    Provider {
        name: "codex",
        foreign_keys: &[],
        foreign_variables: &[],
    },
    Provider {
        name: ANTIGRAVITY,
        foreign_keys: &[],
        foreign_variables: &[],
    },
];

const ANTIGRAVITY: &str = "antigravity";

/// How many of the paths are looked at that Antigravity gives. Each costs a run of Git, for which the agent waits.
const MAX_PATHS: usize = 8;

/// The most that is read of standard input. It can hold the last message of the model.
const LIMITS: Limits = Limits {
    max_bytes: 1024 * 1024,
    max_depth: Limits::TRANSCRIPT_LINE.max_depth,
};

/// What the input says.
enum Told {
    /// Something that no event is written for.
    Nothing,
    /// A conversation, in each directory that is looked at.
    Session {
        each: Vec<Session>,
        /// Whether the agent named a place that is none of these.
        has_others: bool,
    },
    /// Something else than an agent says, with the directory that it names all the same, if it does.
    Damaged(Option<AbsolutePath>),
}

/// A session at a phase, in a directory.
struct Session {
    phase: Phase,
    session: SessionKey,
    transcript: AbsolutePath,
    cwd: AbsolutePath,
    child: Option<(SessionKey, AbsolutePath)>,
}

impl Provider {
    /// Whether another program than the agent calls. Without an input that can be read, only the variables say so.
    fn is_foreign(&self, machine: &impl Machine, input: Option<&Json>) -> bool {
        let mut keys = self.foreign_keys.iter();
        let mut variables = self.foreign_variables.iter();
        keys.any(|key| input.is_some_and(|input| input.get(key).is_some()))
            || variables.any(|name| machine.env(name).is_some())
    }
}

/// Writes down what the agent says of its session.
pub fn report(machine: &mut impl Machine, arguments: &[OsString]) {
    let Some(name) = arguments.first() else {
        return wrong_call(machine, OPERATION);
    };
    let Some(provider) = PROVIDERS.iter().find(|known| name == known.name) else {
        return;
    };
    let input = read(machine.input()).ok();
    let input = input.and_then(|input| parse(&input, LIMITS).ok());
    let input = input.filter(|input| matches!(input, Json::Object(_)));
    if provider.is_foreign(machine, input.as_ref()) {
        return;
    }
    let told = match input {
        Some(input) if provider.name == ANTIGRAVITY => of_antigravity(&input),
        Some(input) => understand(provider.name, &input),
        // It runs a hook in the folder of `hooks.json`, and in no repository that this is about.
        None if provider.name == ANTIGRAVITY => Told::Nothing,
        None => Told::Damaged(None),
    };
    match told {
        Told::Nothing => {}
        Told::Session { each, has_others } => record(machine, each, has_others),
        Told::Damaged(cwd) => {
            let directory = cwd.as_ref().map(AbsolutePath::as_str);
            within(machine, OPERATION, directory, false, |_| {
                Err(Problem::Is(Kind::Input))
            });
        }
    }
}

/// Writes the event of each session in the repository of its directory. Each says whether the conversation was outside of that
/// repository, so all are looked for before the first is written. One that Git did not find in time is outside, like one that
/// is no repository.
fn record(machine: &mut impl Machine, each: Vec<Session>, has_others: bool) {
    let directories: Vec<&str> = each.iter().map(|told| told.cwd.as_str()).collect();
    let places = machine.discover_each_for_hook(&directories);
    let places = places.into_iter().map(Result::ok);
    let each: Vec<(Session, Option<HookPlace>)> = each.into_iter().zip(places).collect();
    let common_dirs = each.iter().map(|(_, place)| {
        let place = place.as_ref();
        place.map(|place| place.layout.common_dir.clone())
    });
    let common_dirs: Vec<Option<String>> = common_dirs.collect();
    let mut repositories: Vec<Repository> = Vec::new();
    let mut is_work = false;
    let now = machine.now();
    for (told, place) in each {
        // Without a repository nothing is written. The machine is where it looked last.
        let Some(place) = place.filter(|_| machine.return_to(told.cwd.as_str())) else {
            continue;
        };
        let own = &place.layout.common_dir;
        let is_elsewhere = |other: &Option<String>| other.as_ref() != Some(own);
        let is_outside = has_others || common_dirs.iter().any(is_elsewhere);
        is_work |= told.phase != Phase::Start;
        let (directory, here) = (told.cwd.clone(), place.clone());
        let mut made = Vec::new();
        work_at_time(machine, OPERATION, now, place, |hook| {
            let at = hook.at()?;
            made.push(event_of(Body::Session(event::Session {
                at,
                session: told.session,
                phase: told.phase,
                transcript: told.transcript,
                cwd: told.cwd.clone(),
                is_outside,
            }))?);
            // Always retain the parent. Only a known child can also end. The drain checks the contents,
            // including the child's transcript and time, under the lock.
            if let Some((session, transcript)) = told.child {
                let register = hook.place.layout.register();
                let path = format!("{register}/state/sessions/{}", session.id().as_str());
                if hook
                    .machine
                    .metadata(&path)
                    .is_ok_and(|file| file.kind == EntryKind::File)
                {
                    let end = event::Session {
                        at,
                        session,
                        transcript,
                        cwd: told.cwd,
                        phase: Phase::ChildEnd,
                        is_outside: false,
                    };
                    if let Ok(event) = Event::new(Body::Session(end)) {
                        made.push(event);
                    }
                }
            }
            Ok(())
        });
        if made.is_empty() {
            continue;
        }
        let is_it =
            |known: &&mut Repository| known.place.layout.common_dir == here.layout.common_dir;
        match repositories.iter_mut().find(is_it) {
            Some(known) => known.events.extend(made),
            None => repositories.push(Repository {
                directory,
                place: here,
                events: made,
            }),
        }
    }
    // The events of a repository get their names together, and one drain is started after that: one that sees one directory of
    // two does not know that a file in the other one is excluded.
    for Repository {
        directory,
        place,
        events,
    } in repositories
    {
        if machine.return_to(directory.as_str()) {
            work_at_time(machine, OPERATION, now, place, |hook| {
                hook.queue(events)?;
                match is_work {
                    true => hook.start_drain(),
                    false => Ok(()),
                }
            });
        }
    }
}

/// A repository that the agent works in, with what is written there.
struct Repository {
    /// The first of its directories that the agent named.
    directory: AbsolutePath,
    place: HookPlace,
    events: Vec<Event>,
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
fn understand(provider: &str, input: &Json) -> Told {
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
    let child = || {
        if text("hook_event_name")? != "SubagentStop" {
            return None;
        }
        let parent = session.as_ref()?;
        let id = text("agent_id")?;
        if !register_kernel::names::is_native_id(id) {
            return None;
        }
        let key = match provider {
            "claude-code" if !id.contains('.') => format!("{}.{id}", parent.as_str()),
            "codex" if id != parent.native() => format!("codex:{id}"),
            _ => return None,
        };
        Some((SessionKey::new(&key)?, path("agent_transcript_path")?))
    };
    let child = child();
    match (session, path("transcript_path"), path("cwd")) {
        (Some(session), Some(transcript), Some(cwd)) => Told::Session {
            each: vec![Session {
                phase,
                session,
                transcript,
                cwd,
                child,
            }],
            has_others: false,
        },
        (_, _, cwd) => Told::Damaged(cwd),
    }
}

/// The same for Antigravity, whose conversation can be about several directories: it is a session of each.
fn of_antigravity(input: &Json) -> Told {
    let mut paths = Vec::new();
    // Of a path that is not looked at, and of what is none, nobody knows where it is.
    let mut has_others = false;
    let given = input.get("workspacePaths").and_then(Json::as_array);
    for (at, path) in given.unwrap_or_default().iter().enumerate() {
        match path.as_str().and_then(AbsolutePath::new) {
            Some(path) if paths.contains(&path) => {}
            Some(path) if at < MAX_PATHS => paths.push(path),
            _ => has_others = true,
        }
    }
    // As for the others, and there is no place to note anything without a path.
    let transcript = input.get("transcriptPath");
    if paths.is_empty() || matches!(transcript, None | Some(Json::Null)) {
        return Told::Nothing;
    }
    // No key says which event it is. These come with the end of a turn only.
    let mut of_stop = ["executionNum", "terminationReason", "fullyIdle"].into_iter();
    let phase = match of_stop.any(|key| input.get(key).is_some()) {
        true => Phase::Stop,
        false => Phase::Start,
    };
    let session = input.get("conversationId").and_then(Json::as_str);
    let session = session.and_then(antigravity::conversation);
    let session = session.and_then(|id| SessionKey::new(&format!("{ANTIGRAVITY}:{id}")));
    let transcript = transcript
        .and_then(Json::as_str)
        .and_then(AbsolutePath::new);
    let (Some(session), Some(transcript)) = (session, transcript) else {
        return Told::Damaged(paths.into_iter().next());
    };
    let of = |cwd| Session {
        phase,
        session: session.clone(),
        transcript: transcript.clone(),
        cwd,
        child: None,
    };
    Told::Session {
        each: paths.into_iter().map(of).collect(),
        has_others,
    }
}
