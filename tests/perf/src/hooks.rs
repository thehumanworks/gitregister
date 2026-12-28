//! The hooks of Git and of an agent, as they are called: the files that `init` wrote (REQ-NFR-004).

use std::path::Path;
use std::process::Command;
use std::time::Duration;

use crate::measure::{Bench, Took, What, Whose, time, time_with};
use crate::place::{Error, Place, make_dir, output, read, write};
use crate::transcript::Claude;

const BOUND: Duration = Duration::from_millis(20);

/// Measures every hook of Git with and without an agent, a hook of an agent, and a whole commit.
pub fn run(bench: &mut Bench) -> Result<(), Error> {
    let place = bench.place.clone();
    let root = &place.root;
    let claude = Claude::new(&place.home(), &place.code, 1, 1024 * 1024)?;
    let markers = claude.markers();
    // While a rebase is under way a drain leaves every event of a commit, so it ends at once and is not at work when the
    // next hook is measured. The start of it is a part of what a hook costs.
    let rebase = place.code.join(".git/rebase-merge");
    make_dir(&rebase)?;

    let none = root.join("no-input");
    write(&none, "")?;
    let hash = place.git(&["rev-parse", "HEAD"])?.trim().to_string();
    let pushed = root.join("pushed");
    write(
        &pushed,
        format!("refs/heads/main {hash} refs/heads/main {hash}\n"),
    )?;
    let pairs = |count: usize| -> Result<_, Error> {
        let file = root.join(format!("pairs-{count}"));
        let width = hash.len();
        let line = |n| format!("{n:0width$x} {:0width$x}\n", n + (1_u64 << 40));
        write(&file, (0..count as u64).map(line).collect::<String>())?;
        Ok(file)
    };
    let (one, thousand) = (pairs(1)?, pairs(1000)?);
    let message = place.code.join(".git/COMMIT_EDITMSG");

    let nobody: &[(&str, &str)] = &[];
    let prepare: &[&str] = &["prepare-commit-msg", ".git/COMMIT_EDITMSG", "message"];
    let push: &[&str] = &["pre-push", "origin", "../shared.git"];
    // `amend` also for the thousand pairs: after `rebase` a drain waits up to ten seconds for the end of the rebase.
    let amend: &[&str] = &["post-rewrite", "amend"];
    // The name, the call, its environment, its input, the value of register.trailer, and how many events it leaves.
    let cases: [(&str, &[&str], _, &Path, _, usize); 9] = [
        (
            "post-commit, a person",
            &["post-commit"],
            nobody,
            &none,
            "false",
            1,
        ),
        (
            "post-commit, an agent",
            &["post-commit"],
            &markers,
            &none,
            "false",
            1,
        ),
        ("post-rewrite, 1 pair", amend, nobody, &one, "false", 1),
        (
            "post-rewrite, 1 pair, an agent",
            amend,
            &markers,
            &one,
            "false",
            1,
        ),
        (
            "post-rewrite, 1,000 pairs",
            amend,
            nobody,
            &thousand,
            "false",
            4,
        ),
        ("pre-push", push, nobody, &pushed, "false", 1),
        ("pre-push, an agent", push, &markers, &pushed, "false", 1),
        (
            "prepare-commit-msg, a person",
            prepare,
            nobody,
            &none,
            "true",
            0,
        ),
        (
            "prepare-commit-msg, an agent, the trailer is on",
            prepare,
            &markers,
            &none,
            "true",
            0,
        ),
    ];
    // What a hook has in memory is not asked: the process that is started here is a shell.
    for (name, call, env, input, trailer, events) in cases {
        place.git(&["config", "register.trailer", trailer])?;
        let what = What {
            name,
            bound: Some(BOUND),
            whose: Whose::Foreground,
        };
        bench.measure(what, |place, _| {
            write(&message, "one\n")?;
            let took = time_with(place, hook(place, call, env), input)?;
            let left = place.events();
            // The hook ends with status 0 whatever happens, so that is no proof that it did its work.
            if left != events {
                return Err(format!("it left {left} events and not {events}"));
            }
            let is_named = read(&message)?.contains("Agent-Session: ");
            if is_named != (events == 0 && !env.is_empty()) {
                return Err("the trailer is not as it should be".to_string());
            }
            clear(place)?;
            Ok(took.time.into())
        })?;
    }

    // What the hooks above are made of: the program without the shell text around it, and what any program and any Git take.
    let register = &place.programs.register;
    for (name, program, args) in [
        (
            "the program alone: post-commit",
            register.as_path(),
            &["hook", "post-commit"][..],
        ),
        (
            "the program alone: post-rewrite, 1 pair",
            register,
            &["hook", "post-rewrite", "amend"],
        ),
        ("gitregister --version", register, &["--version"]),
        (
            "git rev-parse HEAD",
            Path::new("git"),
            &["rev-parse", "HEAD"],
        ),
    ] {
        let what = What {
            name,
            bound: None,
            whose: Whose::Foreground,
        };
        bench.measure(what, |place, _| {
            let took = time_with(place, place.command(program, args), &one)?;
            clear(place)?;
            Ok(took.time.into())
        })?;
    }

    // Without the directory a drain works on what it finds, here a session.
    let input = root.join("stop");
    write(&input, claude.input("Stop"))?;
    let what = What {
        name: "Claude Code: Stop",
        bound: None,
        whose: Whose::Foreground,
    };
    bench.measure(what, |place, _| {
        let took = time_with(place, agent_hook(place, "Stop")?, &input)?;
        place.settle()?;
        Ok(took.time.into())
    })?;

    commits(bench)
}

/// A whole `git commit` with the hooks and without them: what a person notices.
fn commits(bench: &mut Bench) -> Result<(), Error> {
    for (name, options) in [
        (
            "git commit, without the hooks",
            &["-c", "core.hooksPath=/dev/null"][..],
        ),
        ("git commit, with the hooks", &[][..]),
    ] {
        let args = [options, &["commit", "-q", "-m", "Another change"]].concat();
        let what = What {
            name,
            bound: None,
            whose: Whose::Foreground,
        };
        bench.measure(what, |place, number| {
            write(
                &place.code.join("changed.txt"),
                format!("{name} {number}\n"),
            )?;
            place.quietly().git(&["add", "changed.txt"])?;
            let took = time(place, place.command("git", &args))?;
            clear(place)?;
            Ok(took.time.into())
        })?;
    }
    Ok(())
}

/// Removes what a hook left in the queue, once the drain that it started has ended.
fn clear(place: &Place) -> Result<(), Error> {
    place.settle()?;
    let listed = std::fs::read_dir(place.register("events"));
    for event in listed.into_iter().flatten().flatten() {
        let _ = std::fs::remove_file(event.path());
    }
    Ok(())
}

/// The file of a hook with the arguments and the variables that Git gives.
pub fn hook(place: &Place, call: &[&str], env: &[(&str, &str)]) -> Command {
    let file = place.code.join(".git/hooks").join(call[0]);
    let mut command = place.command(file, &call[1..]);
    command
        .env("GIT_EDITOR", ":")
        .env("GIT_INDEX_FILE", ".git/index")
        .envs(env.iter().copied());
    command
}

/// What the settings of Claude Code, as `init` wrote them, have for an event.
pub fn agent_hook(place: &Place, event: &str) -> Result<Command, Error> {
    let commands = e2e::hook_commands(&place.home().join(".claude/settings.json"), event);
    let [command] = commands.as_slice() else {
        return Err(format!(
            "the settings of Claude Code have not one hook for {event}"
        ));
    };
    Ok(place.command("sh", &["-c", command]))
}

/// Runs such a hook with its input.
pub fn call_agent_hook(place: &Place, claude: &Claude, event: &str) -> Result<Took, Error> {
    let input = place.root.join("input");
    write(&input, claude.input(event))?;
    time_with(place, agent_hook(place, event)?, &input)
}

/// Commits a file without the hooks, as the agent would, and gives the commit's ID and what Git printed.
pub fn commit(
    place: &Place,
    path: &str,
    content: &str,
    message: &str,
) -> Result<(String, String), Error> {
    write(&place.code.join(path), content)?;
    place.git(&["add", path])?;
    let args = ["-c", "core.hooksPath=/dev/null", "commit", "-m", message];
    let printed = output(place.command("git", &args))?;
    Ok((
        place.git(&["rev-parse", "HEAD"])?.trim().to_string(),
        printed,
    ))
}
