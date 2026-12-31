//! The `gitregister` command: argument parsing, command dispatch and the wiring of the other crates.
//!
//! A command never prints. It gives back an [`Answer`](output::Answer) made of text that is safe for a terminal, and
//! [`run`] prints it. Streaming commands write through [`log::Out`], and a `sync` that waits for
//! a key says so, through [`Machine::messages`].

#![forbid(unsafe_code)]
#![cfg_attr(
    not(test),
    deny(
        clippy::unwrap_used,
        clippy::expect_used,
        clippy::print_stdout,
        clippy::print_stderr
    )
)]

mod advice;
mod antigravity;
mod blame;
mod check;
mod code;
mod config;
mod content;
mod doctor;
pub mod drain;
mod export;
mod fetch;
mod forge;
pub mod help;
mod hook;
mod import;
mod init;
mod install;
mod link;
mod log;
mod machine;
mod marks;
mod mcp;
mod named;
mod nearest;
pub mod output;
pub mod parse;
mod pause;
mod place;
mod private;
mod purge;
mod real_paths;
mod redact;
mod repair;
mod resolve;
pub mod scan;
mod scrub;
pub mod serve;
pub mod sessions;
mod share;
mod shell;
mod show;
mod skills;
mod source;
mod stats;
pub mod status;
pub mod sync;
pub mod table;
mod transcript;
mod uninstall;
mod verify;
mod version;
mod view;
mod why;
mod words;
mod worktrees;

use std::ffi::{OsStr, OsString};
use std::io::Write;
use std::path::Path;

use register_adapters::Kind;
use register_core::json::Json;
use register_core::sync::State;
use register_host::{Host, HostError, Limits};
use register_render::Kinds;
use register_render::terminal::Safe;

pub use hook::end_quietly;
use link::Wish;
pub use machine::Machine;
use output::{Answer, Form, Status, print};
use parse::{Request, UsageError, Value, parse};
use table::{Action, COMMANDS, DIRECTORY, HELP, JSON};
use words::{repeated, without_login};

pub use version::VERSION;

/// How the program was started.
pub struct Start<'a> {
    /// The first of the arguments that the system gives: the name that it was called by.
    pub called: &'a OsStr,
    /// The other arguments.
    pub arguments: &'a [OsString],
    /// Whether standard output is a terminal.
    pub is_terminal: bool,
}

/// Whether the arguments of the program call a command that runs behind a user's back, where Git must not ask for
/// anything and nobody sees a message: a hook, or the drain that it starts.
pub fn runs_in_background(arguments: &[OsString]) -> bool {
    let is_drain = |request: &Request<'static>| {
        let action = request.command.map(|command| command.action);
        action == Some(Action::Drain) && !request.has(&HELP) && !request.has(&table::VERSION)
    };
    hook::call(arguments).is_some()
        || sync::auto::call(arguments).is_some()
        || parse(COMMANDS, arguments).as_ref().is_ok_and(is_drain)
}

/// Runs a command and gives the exit status. `open` gives the machine as seen from the working directory, after going
/// into each of the directories in turn. It is not called for what needs no machine.
pub fn run<M: Machine>(
    start: &Start<'_>,
    open: impl FnOnce(&[&Path]) -> Result<M, HostError>,
    out: &mut dyn Write,
    err: &mut dyn Write,
) -> u8 {
    if let Some(call) = hook::call(start.arguments) {
        hook::run(&call, open);
        return Status::Done as u8;
    }
    if let Some(call) = sync::auto::call(start.arguments) {
        if let Ok(mut machine) = open(&[]) {
            sync::auto::after_push(&mut machine, call);
        }
        return Status::Done as u8;
    }
    let program = name_of(start.called);
    let mut out = log::Out::new(out);
    let (answer, request) = match parse(COMMANDS, start.arguments) {
        Ok(request) => {
            let answer = answer(&request, program, start, open, &mut out, err);
            (answer, request)
        }
        Err(refused) => (refuse(&refused.error, program), refused.request),
    };
    // The help is text whatever else is asked for.
    let as_json = (request.has(&JSON) || is_json_page(&request)) && !request.has(&HELP);
    print(answer, as_json, &mut out, err)
}

/// Whether `transcript` was asked for the form that is JSON, in its other spelling.
fn is_json_page(request: &Request<'_>) -> bool {
    text(request.values(&table::FORM).next()) == Some("json")
}

/// The name to use in the help and in advice: the way in which the person called the program.
fn name_of(called: &OsStr) -> &'static str {
    match Path::new(called).file_name() {
        Some(name) if name == "git-register" => "git register",
        _ => "gitregister",
    }
}

fn answer<M: Machine>(
    request: &Request<'static>,
    program: &str,
    start: &Start<'_>,
    open: impl FnOnce(&[&Path]) -> Result<M, HostError>,
    out: &mut log::Out<'_>,
    err: &mut dyn Write,
) -> Answer {
    let is_whole = request.has(&table::EVERY) || request.has(&table::EVERY_SHORT);
    if request.has(&HELP) {
        return show_help(request.command, is_whole, program);
    }
    if request.has(&table::VERSION) {
        let version = Json::String(VERSION.to_string());
        return Answer {
            json: vec![("version".to_string(), version)],
            ..Answer::done(vec![Safe::escape(&version::label())])
        };
    }
    let Some(command) = request.command else {
        return show_help(None, false, program);
    };
    let machine = || open(&directories(request));
    match command.action {
        Action::Help => explain(request.positionals.first(), is_whole, program),
        Action::Skills => skills::run(request, program, machine),
        Action::Init => with(machine(), program, |machine| {
            let asked = init::Asked {
                mechanism: text(request.values(&table::HOOKS).next()),
                shared_hooks: request.has(&table::SHARED_HOOKS),
                agents: texts(request.values(&table::AGENT)),
                no_agents: request.has(&table::NO_AGENTS),
                dry_run: request.has(&table::DRY_RUN),
            };
            init::run(machine, &asked, program)
        }),
        Action::Status => {
            with_register(machine(), program, |machine| status::run(machine, program))
        }
        Action::Doctor => with_register(machine(), program, |machine| {
            let colour = has_colour(start.is_terminal, machine);
            doctor::run(machine, program, colour)
        }),
        Action::Verify => with_register(machine(), program, |machine| {
            let asked = verify::Asked {
                is_full: request.has(&table::FULL),
                needs_signatures: request.has(&table::REQUIRE_SIGNED),
            };
            verify::run(machine, &asked, program)
        }),
        Action::Check => with_register(machine(), program, |machine| {
            let asked = check::Asked {
                range: range(request),
                policies: texts(request.values(&table::POLICY)),
                fetch: request.has(&table::FETCH),
                as_json: request.has(&JSON),
            };
            check::run(machine, &asked, program)
        }),
        Action::Repair => with_register(machine(), program, |machine| {
            repair::run(machine, request.has(&table::NOTHING_RUNNING), program)
        }),
        Action::Import => with_register(machine(), program, |machine| {
            let asked = import::Asked {
                file: file(request),
                provider: text(request.values(&table::PROVIDER).next()),
                format: text(request.values(&table::FORMAT).next()),
            };
            import::run(machine, &asked, program)
        }),
        Action::Scan => with_register(machine(), program, |machine| {
            let asked = scan::Asked {
                since: text(request.values(&table::SINCE).next()),
                is_dry: request.has(&table::DRY_SCAN),
            };
            // Whoever waits should know why.
            let tell = |line: &str| {
                let _ = writeln!(err, "{}", Safe::escape(&format!("gitregister: {line}")));
            };
            scan::run(machine, &asked, tell, program)
        }),
        Action::Link => with_register(machine(), program, |machine| {
            let (commit, session) = pair(request);
            link::run(machine, Wish::Link, commit, session, program)
        }),
        Action::Unlink => with_register(machine(), program, |machine| {
            let (commit, session) = pair(request);
            link::run(machine, Wish::Unlink, commit, session, program)
        }),
        Action::Show => with_register(machine(), program, |machine| {
            let asked = show::Asked {
                names: texts(request.positionals.iter()),
                with_withdrawn: request.has(&table::ALL),
                as_json: request.has(&JSON),
                has_colour: has_colour(start.is_terminal, machine),
            };
            up_to_date(machine, program, true, |machine, _| {
                show::run(machine, &asked, program)
            })
        }),
        Action::Log => with(machine(), program, |machine| {
            let mut asked = match log_asked(request, has_colour(start.is_terminal, machine)) {
                Ok(asked) => asked,
                Err(problem) => {
                    return Answer::failed(format!("{problem} Run '{program} help log'."));
                }
            };
            up_to_date(machine, program, false, |machine, is_read| {
                asked.is_queue_read = is_read;
                log::run(machine, &asked, out, program)
            })
        }),
        Action::Blame => with_register(machine(), program, |machine| {
            match blame_asked(request, has_colour(start.is_terminal, machine)) {
                Ok(asked) => up_to_date(machine, program, true, |machine, _| {
                    blame::run(machine, &asked, program)
                }),
                Err(problem) => Answer::failed(format!("{problem} Run '{program} help blame'.")),
            }
        }),
        Action::Why => with_register(machine(), program, |machine| {
            let names = texts(request.positionals.iter());
            match why::asked(&names, request.has(&JSON)) {
                Ok(asked) => up_to_date(machine, program, true, |machine, _| {
                    why::run(machine, &asked, program)
                }),
                Err(problem) => Answer::failed(format!("{problem} Run '{program} help why'.")),
            }
        }),
        Action::Stats => with_register(machine(), program, |machine| {
            let range = range(request);
            up_to_date(machine, program, true, |machine, _| {
                stats::run(machine, range, program)
            })
        }),
        Action::Export => with_register(machine(), program, |machine| {
            let format = text(request.values(&table::EXPORTED).next());
            match export::check_format(format) {
                Ok(()) => up_to_date(machine, program, false, |machine, _| {
                    export::run(machine, range(request), out, program)
                }),
                Err(problem) => Answer::failed(format!("{problem} Run '{program} help export'.")),
            }
        }),
        Action::Resolve => {
            with_register(machine(), program, |machine| match resolve_asked(request) {
                Ok(asked) => up_to_date(machine, program, true, |machine, _| {
                    resolve::run(machine, &asked, program)
                }),
                Err(problem) => Answer::failed(format!("{problem} Run '{program} help resolve'.")),
            })
        }
        Action::Sessions => with_register(machine(), program, |machine| {
            let asked = sessions::Asked {
                provider: text(request.values(&table::OF_PROVIDER).next()),
                range: text(request.positionals.first()),
                paths: &texts(request.values(&table::PATH)),
            };
            up_to_date(machine, program, true, |machine, _| {
                sessions::run(machine, &asked, Limits::default(), program)
            })
        }),
        Action::Transcript => with_register(machine(), program, |machine| {
            let has_colour = has_colour(start.is_terminal, machine);
            match transcript_asked(request, has_colour) {
                Ok(asked) => up_to_date(machine, program, false, |machine, _| {
                    transcript::run(machine, &asked, program)
                }),
                Err(problem) => {
                    Answer::failed(format!("{problem} Run '{program} help transcript'."))
                }
            }
        }),
        // It serves whatever becomes of the register.
        Action::Serve => with(machine(), program, |machine| {
            let port = text(request.values(&table::PORT).next());
            serve::run(machine, port, out, program)
        }),
        Action::Mcp => with(machine(), program, |machine| {
            mcp::run(machine, request, out, program)
        }),
        Action::Drain => {
            // Without a machine there is nobody to tell either.
            if let Ok(mut machine) = machine() {
                drain::run(&mut machine);
            }
            Answer::done(Vec::new())
        }
        Action::Redact if !request.has(&table::CHECK) => Answer::failed(format!(
            "'redact' never changes a file, it only reports. Run '{program} redact --check {}'.",
            without_login(file(request))
        )),
        Action::Redact => with(machine(), program, |machine| {
            redact::run(machine, file(request), program)
        }),
        Action::Pause => {
            with_register(machine(), program, |machine| pause::pause(machine, program))
        }
        Action::Resume => with_register(machine(), program, |machine| {
            pause::resume(machine, program)
        }),
        Action::Private => with_register(machine(), program, |machine| {
            private::run(machine, State::Never, file(request), program)
        }),
        Action::Allow => with_register(machine(), program, |machine| {
            private::run(machine, State::Allow, file(request), program)
        }),
        Action::Share => with(machine(), program, |machine| {
            let mut given = texts(request.positionals.iter()).into_iter();
            let asked = share::Asked {
                remote: given.next().unwrap_or_default(),
                level: given.next(),
                commits: text(request.values(&table::COMMITS).next()),
            };
            match asked.is_to_stop() {
                true => share::run(machine, &asked, program),
                false => place::with_register(machine, program, |machine| {
                    share::run(machine, &asked, program)
                }),
            }
        }),
        Action::Fetch => with_register(machine(), program, |machine| {
            let remote = text(request.positionals.first());
            fetch::run(machine, remote, Limits::default(), program)
        }),
        Action::Sync => with_register(machine(), program, |machine| {
            let asked = sync::command::Asked {
                // Before the drain, which can take a while in which the register goes.
                had_register: place::no_register(machine, program).is_none(),
                remote: text(request.positionals.first()),
                is_dry: request.has(&table::DRY_RUN),
                accept: request.has(&table::ACCEPT),
                restore: request.has(&table::RESTORE),
            };
            sync::command::run(machine, &asked, Limits::default(), program)
        }),
        Action::Forge => with_register(machine(), program, |machine| match forge_asked(request) {
            Ok(OfForge::Sync(asked)) => up_to_date(machine, program, true, |machine, _| {
                forge::sync(machine, &asked, program)
            }),
            // Its document has no place for a drain that did not end.
            Ok(OfForge::Comment(asked)) => up_to_date(machine, program, false, |machine, _| {
                forge::comment(machine, &asked, program)
            }),
            Err(problem) => Answer::failed(format!("{problem} Run '{program} help forge'.")),
        }),
        Action::Scrub => with_register(machine(), program, |machine| {
            let is_dry = request.has(&table::DRY_RUN);
            let scrub = |machine: &mut M| scrub::run(machine, file(request), is_dry, program);
            match is_dry {
                true => scrub(machine),
                false => up_to_date(machine, program, false, |machine, _| scrub(machine)),
            }
        }),
        Action::Purge => with_register(machine(), program, |machine| {
            let asked = purge::Asked {
                // As for `sync`.
                had_register: place::no_register(machine, program).is_none(),
                session: file(request),
                is_dry: request.has(&table::DRY_RUN),
                give_up: text(request.values(&table::GIVE_UP).next()),
            };
            let purge = |machine: &mut M| purge::run(machine, &asked, Limits::default(), program);
            match asked.is_dry {
                // A drain writes.
                true => purge(machine),
                false => up_to_date(machine, program, false, |machine, _| purge(machine)),
            }
        }),
        Action::Uninstall => with(machine(), program, |machine| {
            let asked = uninstall::Asked {
                agents: request.has(&table::AGENTS),
                shared_hooks: request.has(&table::SHARED_HOOKS),
                delete_data: request.has(&table::DELETE_DATA),
            };
            uninstall::run(machine, &asked, program)
        }),
        // `run` has taken every call of a hook out before.
        Action::Hook => Answer::done(Vec::new()),
    }
}

/// The directories to go into before the command runs.
fn directories<'r>(request: &'r Request<'_>) -> Vec<&'r Path> {
    let directories = request.values(&DIRECTORY).filter_map(|value| match value {
        Value::Path(path) => Some(Path::new(path)),
        Value::Text(_) => None,
    });
    directories.collect()
}

/// The two arguments of a command, such as a commit and a session.
fn pair<'r>(request: &'r Request<'_>) -> (&'r str, &'r str) {
    let mut names = request
        .positionals
        .iter()
        .map(|value| text(Some(value)).unwrap_or_default());
    (
        names.next().unwrap_or_default(),
        names.next().unwrap_or_default(),
    )
}

/// The range of a command that takes one and nothing else: all of `HEAD` when none is named.
fn range<'r>(request: &'r Request<'_>) -> &'r str {
    text(request.positionals.first()).unwrap_or(log::DEFAULT)
}

fn log_asked<'r>(request: &'r Request<'_>, has_colour: bool) -> Result<log::Asked<'r>, String> {
    let keep = match (
        request.has(&table::AGENT_ONLY),
        request.has(&table::NO_AGENT),
    ) {
        (true, true) => return Err("--agent-only and --no-agent were both given.".to_string()),
        (true, false) => log::Keep::WithSessions,
        (false, true) => log::Keep::WithoutSessions,
        (false, false) => log::Keep::All,
    };
    let short = text(request.values(&table::COUNT).next());
    let long = text(request.values(&table::MAX_COUNT).next());
    Ok(log::Asked {
        range: range(request),
        most: log::count(short, long)?,
        keep,
        as_json: request.has(&JSON),
        has_colour,
        is_queue_read: false,
    })
}

fn blame_asked<'r>(request: &'r Request<'_>, has_colour: bool) -> Result<blame::Asked<'r>, String> {
    let lines = texts(request.values(&table::LINES));
    if let Some(wrong) = lines.iter().find(|lines| !blame::is_range(lines)) {
        return Err(format!(
            "'{}' names no lines: -L takes the numbers of the first and the last one, such as 10,20.",
            repeated(wrong)
        ));
    }
    let names = texts(request.positionals.iter());
    // The commit is the one that can be missing, and stands before the file.
    let (rev, file) = match names[..] {
        [rev, file] => (Some(rev), file),
        _ => (None, file(request)),
    };
    Ok(blame::Asked {
        rev,
        file,
        lines,
        as_json: request.has(&JSON),
        has_colour,
    })
}

fn resolve_asked<'r>(request: &'r Request<'_>) -> Result<resolve::Asked<'r>, String> {
    let asked = resolve::Asked {
        names: texts(request.positionals.iter()),
        from: text(request.values(&table::FROM).next()),
        write: request.has(&table::WRITE),
        accept: request.has(&table::ACCEPT_CANDIDATES),
    };
    let problem = if asked.accept && asked.from.is_some() {
        "--accept-candidates and --from were both given: with --from no candidate is looked for."
    } else if asked.accept && !asked.write {
        "--accept-candidates says what --write records, and --write was not given."
    } else {
        return Ok(asked);
    };
    Err(problem.to_string())
}

/// What `forge` is asked to do.
enum OfForge<'a> {
    Sync(forge::Asked<'a>),
    Comment(forge::comment::Asked<'a>),
}

fn forge_asked<'r>(request: &'r Request<'_>) -> Result<OfForge<'r>, String> {
    let remote = text(request.values(&table::REMOTE).next());
    let is_dry = request.has(&table::DRY_FORGE);
    // What stands second depends on the first.
    let (what, second) = (request.positionals.first(), request.positionals.get(1));
    match (text(what).unwrap_or_default(), text(second)) {
        ("sync", Some(range)) => Ok(OfForge::Sync(forge::Asked {
            range,
            remote,
            is_dry,
        })),
        ("sync", None) => Err("'forge sync' needs the range of the commits.".to_string()),
        ("comment", number) => Ok(OfForge::Comment(forge::comment::Asked {
            number,
            remote,
            is_dry,
        })),
        (what, _) => Err(format!(
            "'{}' is nothing that 'forge' does: it knows 'sync' and 'comment'.",
            repeated(what)
        )),
    }
}

fn transcript_asked<'r>(
    request: &'r Request<'_>,
    has_colour: bool,
) -> Result<transcript::Asked<'r>, String> {
    let form = match text(request.values(&table::FORM).next()) {
        None if request.has(&JSON) => Form::Json,
        None | Some("text") => Form::Text { has_colour },
        Some("markdown") => Form::Markdown,
        Some("html") => Form::Html,
        Some("json") => Form::Json,
        Some(other) => {
            return Err(format!(
                "'{}' is no format of a transcript: text, markdown, json or html.",
                repeated(other)
            ));
        }
    };
    if request.has(&JSON) && form != Form::Json {
        return Err("--json and another --format were both given.".to_string());
    }
    let mut kinds = Vec::new();
    for name in texts(request.values(&table::KIND)) {
        let kind = Kind::parse(name);
        kinds.push(kind.ok_or_else(|| {
            format!(
                "'{}' is no kind of entry: prompt, tool or response.",
                repeated(name)
            )
        })?);
    }
    Ok(transcript::Asked {
        session: text(request.positionals.first()).unwrap_or_default(),
        form,
        kinds: Kinds::new(&kinds).unwrap_or(Kinds::ALL),
        snapshot: text(request.values(&table::SNAPSHOT).next()),
        fetch: request.has(&table::FETCH),
    })
}

/// The file that a command reads, or the session that it is about.
fn file<'r>(request: &'r Request<'_>) -> &'r str {
    text(request.positionals.first()).unwrap_or_default()
}

fn text(value: Option<&Value>) -> Option<&str> {
    match value? {
        Value::Text(text) => Some(text),
        Value::Path(_) => None,
    }
}

fn texts<'r>(values: impl Iterator<Item = &'r Value>) -> Vec<&'r str> {
    values.filter_map(|value| text(Some(value))).collect()
}

/// Runs a command on the machine, if there is one.
fn with<M: Machine>(
    machine: Result<M, HostError>,
    program: &str,
    command: impl FnOnce(&mut M) -> Answer,
) -> Answer {
    match machine {
        Ok(mut machine) => command(&mut machine),
        Err(error) => Answer::failed(advice::of_host(&error, program)),
    }
}

/// The same for a command that uses the register, which can go while it works.
fn with_register<M: Machine>(
    machine: Result<M, HostError>,
    program: &str,
    command: impl FnOnce(&mut M) -> Answer,
) -> Answer {
    with(machine, program, |machine| {
        place::with_register(machine, program, command)
    })
}

/// Runs a command that answers from the store after a drain, so that the answer has what the hooks queued a moment ago
/// (ARCHITECTURE section 5.1). When that drain cannot come to its end the answer is the one that the store has, and says so.
/// `has_document` is for a command whose document has a place for it (FORMATS section 8). The command is told whether the
/// drain came to its end.
fn up_to_date<M: Machine>(
    machine: &mut M,
    program: &str,
    has_document: bool,
    command: impl FnOnce(&mut M, bool) -> Answer,
) -> Answer {
    let is_read = drain::before_reading(machine);
    let mut answer = command(machine, is_read);
    // Where the register went meanwhile nothing waits.
    if !is_read && place::no_register(machine, program).is_none() {
        answer.notes.push(not_read(program));
    }
    // A command that failed has no document of its own, only an error.
    if has_document && !answer.json.is_empty() {
        let member = ("queueNotRead".to_string(), Json::Bool(!is_read));
        answer.json.push(member);
    }
    answer
}

/// The words beside an answer that lacks what waits in the queue.
fn not_read(program: &str) -> String {
    format!(
        "the events that wait could not be handled now, so what they tell of is not in this answer. Run '{program} status' to see what waits."
    )
}

/// The answer of `gitregister help`.
fn explain(topic: Option<&Value>, is_whole: bool, program: &str) -> Answer {
    let Some(Value::Text(topic)) = topic else {
        return show_help(None, is_whole, program);
    };
    match table::find(COMMANDS, topic) {
        Some(command) if is_whole => Answer::failed(format!(
            "'help --all' lists every command, so it takes no name. Run '{program} help --all' or '{program} help {}'.",
            command.name
        )),
        Some(command) => show_help(Some(command), false, program),
        None => refuse(&UsageError::unknown_command(COMMANDS, topic), program),
    }
}

/// The help of a command, or a list: `is_whole` asks for that of every command.
fn show_help(command: Option<&'static table::Command>, is_whole: bool, program: &str) -> Answer {
    let lines = match command {
        Some(command) => help::command(command, program),
        None if is_whole => help::whole_list(COMMANDS, program),
        None => help::list(COMMANDS, program),
    };
    Answer::done(lines.iter().map(|line| Safe::escape(line)).collect())
}

/// The answer to arguments that the table does not allow.
fn refuse(error: &UsageError, program: &str) -> Answer {
    let topic = match error {
        UsageError::UnknownOption {
            command: Some(command),
            ..
        } => format!(" {command}"),
        _ => String::new(),
    };
    // A person who asks for JSON is not to look for it in the help.
    let error = match error {
        UsageError::UnknownOption {
            given,
            command: Some("export"),
            ..
        } if given == JSON.name => {
            "'export' has no --json: what it prints is JSON already, one document a line."
                .to_string()
        }
        error => error.to_string(),
    };
    Answer::failed(format!("{error} Run '{program} help{topic}'."))
}

/// Whether the output may have colours (ARCHITECTURE section 7.5).
fn has_colour(is_terminal: bool, host: &impl Host) -> bool {
    is_terminal && host.env("NO_COLOR").is_none() && host.env("TERM").as_deref() != Some("dumb")
}
