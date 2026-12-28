//! `init`: creates the store, puts the hooks of Git and of the agents in place, and says what it did to which file.

use register_core::install::Program;
use register_core::install::agent::Agent;
use register_core::install::git::{Asked as Choice, Mechanism, Refusal, Way, choose};
use register_core::json::Json;
use register_host::{HostError, Layout};
use register_render::terminal::Safe;

use crate::advice;
use crate::install::agents::{self, REVIEW};
use crate::install::git_hooks::State;
use crate::install::step::{Done, Step};
use crate::install::{File, Manner, own_program, take_lock_to_install};
use crate::machine::Machine;
use crate::output::{Answer, Status, object};
use crate::place::{StoreState, enter, store_state};
use crate::scan::since;
use crate::view::text;
use crate::words::repeated;

/// What a person asked for, as it was typed.
pub struct Asked<'a> {
    /// `--hooks`.
    pub mechanism: Option<&'a str>,
    pub shared_hooks: bool,
    /// `--agent`, each time that it was given.
    pub agents: Vec<&'a str>,
    pub no_agents: bool,
    pub dry_run: bool,
}

/// The same, understood.
struct Wishes {
    choice: Choice,
    agents: Agents,
}

/// Which agents get hooks.
enum Agents {
    None,
    /// Those whose directory is there.
    Found,
    /// These, whether their directory is there or not.
    Named(Vec<Agent>),
}

/// What there is to say, as it grows.
#[derive(Default)]
struct Report {
    lines: Vec<String>,
    json: Vec<(String, Json)>,
    /// Whether something that was asked for is not in place.
    has_failed: bool,
}

/// The answer of `gitregister init`.
pub fn run(machine: &mut impl Machine, asked: &Asked<'_>, program: &str) -> Answer {
    let wishes = match understand(asked) {
        Ok(wishes) => wishes,
        Err(problem) => return Answer::failed(format!("{problem} Run '{program} help init'.")),
    };
    let layout = match enter(machine, program) {
        Ok(layout) => layout,
        Err(problem) => return Answer::failed(problem),
    };
    let mut report = Report::default();
    let is_plan = asked.dry_run;
    report.member("dryRun", Json::Bool(is_plan));
    if let Err(problem) = store(machine, &layout, is_plan, &mut report, program) {
        return Answer::failed(problem);
    }
    let done = match layout.is_bare {
        true => {
            in_bare(machine, &layout, &wishes, is_plan, &mut report, program);
            Ok(())
        }
        // A plan changes nothing, so it waits for nobody.
        false if is_plan => hooks(machine, &layout, &wishes, is_plan, &mut report, program),
        false => match take_lock_to_install(machine, &layout, program) {
            Ok(Some(_)) => {
                let done = hooks(machine, &layout, &wishes, is_plan, &mut report, program);
                let _ = machine.unlock(&layout.lock());
                done
            }
            Ok(None) => Err(format!(
                "somebody deleted the register at this moment, so no hook was installed. Run '{program} init' again."
            )),
            Err(problem) => Err(problem),
        },
    };
    match (&done, is_plan) {
        (Err(_), _) => {}
        (Ok(()), true) => report.line("This was a plan. Nothing was changed."),
        (Ok(()), false) => report.lines.extend([
            "Next:".to_string(),
            format!("  {program} scan --since <day>        record the sessions that ran here since that day"),
            format!("  {program} import <file>             record a session from its transcript"),
            format!("  {program} link <commit> <session>   say which commit it worked on"),
            format!("  {program} show <commit>             see the sessions of a commit"),
        ]),
    }
    let status = match (&done, report.has_failed) {
        (Err(_), _) => Status::Failed,
        (Ok(()), true) => Status::No,
        (Ok(()), false) => Status::Done,
    };
    let lines = report.lines.iter().map(|line| Safe::escape(line));
    Answer {
        json: report.json,
        problem: done.err(),
        status,
        ..Answer::done(lines.collect())
    }
}

impl Report {
    fn line(&mut self, line: impl Into<String>) {
        self.lines.push(line.into());
    }

    fn member(&mut self, name: &str, value: Json) {
        self.json.push((name.to_string(), value));
    }

    /// The path of the program that the hooks run. There is none when they run whatever is on `PATH`.
    fn program(&mut self, own: &Program) {
        if let Some(path) = own.path() {
            self.member("program", text(path));
        }
    }

    /// Takes the steps in, and gives them as data.
    fn steps(&mut self, steps: &[Step], kind: &str, is_plan: bool) -> Json {
        self.lines
            .extend(steps.iter().flat_map(|step| step.lines(is_plan)));
        self.has_failed |= steps.iter().any(Step::has_failed);
        Json::Array(steps.iter().map(|step| step.json(kind)).collect())
    }
}

fn understand(asked: &Asked<'_>) -> Result<Wishes, String> {
    let mechanism = match asked.mechanism {
        None => None,
        Some("files") => Some(Mechanism::Files),
        Some("config") => Some(Mechanism::Configuration),
        Some(other) => {
            return Err(format!(
                "'{}' is no way to install Git hooks: files or config.",
                repeated(other)
            ));
        }
    };
    let mut named = Vec::new();
    for name in &asked.agents {
        let agent = Agent::ALL.into_iter().find(|agent| agent.name() == *name);
        let Some(agent) = agent else {
            return Err(format!(
                "'{}' is no agent that hooks are installed for: {}.",
                repeated(name),
                Agent::ALL.map(Agent::name).join(", ")
            ));
        };
        if !named.contains(&agent) {
            named.push(agent);
        }
    }
    let agents = match (asked.no_agents, named.is_empty()) {
        (true, false) => return Err("--agent and --no-agents were both given.".to_string()),
        (true, true) => Agents::None,
        (false, true) => Agents::Found,
        (false, false) => Agents::Named(named),
    };
    let shared_hooks = asked.shared_hooks;
    Ok(Wishes {
        choice: Choice {
            mechanism,
            shared_hooks,
        },
        agents,
    })
}

/// The words for it when the place of the store has pieces of a deleted register, which the Git of a drain made again. They
/// can be of records, so `init` leaves them (ARCHITECTURE section 5.9).
fn in_the_way(machine: &mut impl Machine, layout: &Layout, program: &str) -> Option<String> {
    let store = layout.store();
    let mut has_pieces = false;
    let seen = machine.visit_dir(&store, &mut |_, _| {
        has_pieces = true;
        false
    });
    let is_so = seen.is_ok() && has_pieces && machine.has_no_store(layout) == Ok(true);
    is_so.then(|| format!(
        "what is left of a deleted register is in the way, in {store:?}, so nothing was changed. '{program} uninstall --delete-data' removes it; then run '{program} init' again."
    ))
}

/// Creates the store unless it is there.
fn store(
    machine: &mut impl Machine,
    layout: &Layout,
    is_plan: bool,
    report: &mut Report,
    program: &str,
) -> Result<(), String> {
    if let Some(problem) = in_the_way(machine, layout, program) {
        return Err(problem);
    }
    // Both are asked for before the store is there: from then on a hook can write into the register.
    let first = since::is_first(machine, layout).then(|| machine.now());
    let is_new = match is_plan {
        true => store_state(machine, layout).map(|state| state != StoreState::Present),
        false => machine.ensure_store(),
    };
    let is_new = is_new.map_err(|error| {
        // They can also come after the first look.
        if let Some(problem) = in_the_way(machine, layout, program) {
            return problem;
        }
        let mut problem = advice::of_host(&error, program);
        // Git says nothing that can be passed on, and the usual reason is the disk and not the repository.
        if matches!(error, HostError::GitFailed { .. }) {
            let register = layout.register();
            problem.push_str(&format!(
                " Check also that {register:?} can be written and that its disk has space."
            ));
        }
        problem
    })?;
    let (path, format) = (layout.store(), layout.object_format.as_str());
    report.line(match (is_new, is_plan) {
        (true, false) => "Created the register of this repository.",
        (true, true) => "Would create the register of this repository.",
        (false, _) => "This repository has a register already.",
    });
    report.line(format!("  path           {path}"));
    report.line(format!("  object format  {format}"));
    if let Some(now) = first.filter(|_| !is_plan)
        && let Err(error) = since::write(machine, layout, now)
    {
        // Everything else works without it.
        report.line(format!(
            "It could not be noted when this was. What is recorded from now on does not need it. {error}"
        ));
    }
    let result = if is_new { "created" } else { "unchanged" };
    let store = object([
        ("path", text(&path)),
        ("objectFormat", text(format)),
        ("result", text(result)),
    ]);
    report.member("store", store);
    Ok(())
}

/// Says that a bare repository gets no hooks (ARCHITECTURE section 7.3): nobody commits there, and a hook that runs there
/// records nothing. An agent that was named gets its own all the same, because they serve every repository of the user.
fn in_bare(
    machine: &mut impl Machine,
    layout: &Layout,
    wishes: &Wishes,
    is_plan: bool,
    report: &mut Report,
    program: &str,
) {
    report.line(format!(
        "Hooks: none. Nobody commits in a bare repository; run '{program} init' in a worktree of it to record what happens there."
    ));
    report.has_failed |= wishes.choice.mechanism.is_some() || wishes.choice.shared_hooks;
    let Agents::Named(_) = &wishes.agents else {
        return;
    };
    let own = own_program(machine);
    report.program(&own);
    let manner = Manner {
        is_plan,
        command: &format!("{program} init"),
        options: &again(&wishes.choice),
    };
    agents(
        machine,
        layout,
        &wishes.agents,
        &own,
        &manner,
        report,
        program,
    );
}

/// The options that say which way the hooks take. Without them another run can move the hooks to another way.
fn again(choice: &Choice) -> String {
    let way = match choice.mechanism {
        None => "",
        Some(Mechanism::Files) => " --hooks files",
        Some(Mechanism::Configuration) => " --hooks config",
    };
    let shared = if choice.shared_hooks {
        " --shared-hooks"
    } else {
        ""
    };
    format!("{way}{shared}")
}

/// Puts the hooks in place. From the first look at what is there to the last change the caller has the lock.
fn hooks(
    machine: &mut impl Machine,
    layout: &Layout,
    wishes: &Wishes,
    is_plan: bool,
    report: &mut Report,
    program: &str,
) -> Result<(), String> {
    let state = State::look(machine, layout).map_err(|error| advice::of_host(&error, program))?;
    let way = choose(&state.found(), &wishes.choice)
        .map_err(|refusal| refused(refusal, &state, program))?;
    if way == Way::Lines && state.in_use().is_none() {
        return Err(format!(
            "no hook was installed: core.hooksPath is {:?}, which leads nowhere from here. Run the command in a worktree, or correct the setting.",
            state.hooks_path.map(|path| path.value).unwrap_or_default()
        ));
    }
    let own = own_program(machine);
    let manner = Manner {
        is_plan,
        command: &format!("{program} init"),
        options: &again(&wishes.choice),
    };
    let steps = state.install(machine, way, &own, wishes.choice.shared_hooks, &manner);
    // Where the lines in a directory of somebody else serve this repository too, they stay its way.
    let is_set = |step: &Step| step.setting.is_some() && step.done != Done::Removed;
    let (way, hooks) = match way {
        Way::Configuration if !steps.iter().any(is_set) => (Way::Lines, "Hooks that init writes"),
        way => (way, "The hooks"),
    };
    report.line(match own.path() {
        Some(path) => format!("{hooks} run {path}, or if it is gone the gitregister on PATH."),
        None => format!("{hooks} run the gitregister on PATH."),
    });
    report.program(&own);

    let (heading, name) = match way {
        Way::OwnFiles => ("Git hooks, in files of their own:", "files"),
        Way::Configuration => (
            "Git hooks, in the configuration of this repository, where a Git client older than 2.54 does not run them:",
            "config",
        ),
        Way::Lines => (
            "Git hooks, as files and as lines in the hooks that are there:",
            "lines",
        ),
    };
    report.line(heading);
    let steps = report.steps(&steps, "hook", is_plan);
    let git_hooks = object([("way", text(name)), ("hooks", steps)]);
    report.member("gitHooks", git_hooks);

    agents(
        machine,
        layout,
        &wishes.agents,
        &own,
        &manner,
        report,
        program,
    );
    Ok(())
}

/// Puts the handlers into the files of the agents.
fn agents(
    machine: &mut impl Machine,
    layout: &Layout,
    wanted: &Agents,
    own: &Program,
    manner: &Manner<'_>,
    report: &mut Report,
    program: &str,
) {
    let (wanted, are_named) = match wanted {
        Agents::None => {
            return report.line("Agent hooks: none, as asked.");
        }
        Agents::Found => (Agent::ALL.to_vec(), false),
        Agents::Named(named) => (named.clone(), true),
    };
    report.line("Agent hooks, in your own files, which serve every repository of yours:");
    let mut steps = Vec::new();
    for agent in wanted {
        let name = agent.name();
        steps.push(match agents::place_to_change(machine, layout, agent) {
            Err(why) if are_named => Step::without_path(name, Done::NotPossible(why)),
            Err(why) => Step::without_path(name, Done::Left(why)),
            Ok(place) if place.is_found || are_named => place.install(machine, own, manner),
            // Its name would not help either.
            Ok(place) if place.why_not.is_some() => {
                let why = place.is_absent.clone();
                place.step(Done::Left(why))
            }
            Ok(place) => {
                // Without the agent there can be a file all the same.
                let does = match place.file {
                    File::Nothing => "creates it",
                    _ => "changes it all the same",
                };
                let why = format!(
                    "{}; '{program} init --agent {name}' {does}",
                    place.is_absent
                );
                place.step(Done::Left(why))
            }
        });
    }
    let list = report.steps(&steps, "agent", manner.is_plan);
    report.member("agentHooks", list);
    let is_written = |step: &Step| matches!(step.done, Done::Created | Done::Added | Done::Updated);
    let mut codex = steps.iter().filter(|step| step.of == Agent::Codex.name());
    if codex.any(is_written) {
        report.line(format!("  {REVIEW}"));
    }
}

/// The words for a refusal, after which no hook is installed.
fn refused(refusal: Refusal, state: &State, program: &str) -> String {
    let mut more = match (&refusal, &state.hooks_path) {
        (Refusal::SharedDirectory, Some(path)) => format!(
            " It is {:?}; 'git config --show-origin core.hooksPath' says where it is set.",
            path.value
        ),
        _ => String::new(),
    };
    let taken = state.taken();
    if !taken.is_empty() && refusal != Refusal::ConfigurationNotRun {
        more.push_str(&format!(
            " In {} a command of somebody else is in {}.",
            state.config,
            taken.join(" and ")
        ));
    }
    format!("no hook was installed: {refusal} (with '{program} init').{more}")
}
