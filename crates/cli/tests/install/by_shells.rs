//! The text in each shell, without Git.

use std::ffi::OsString;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

use register_core::install::Program;
use register_core::install::agent::Agent;
use register_core::install::git::Hook;

use crate::support::TempDir;
use crate::{
    DIRECTORIES, Given, Record, bare, in_each_shell, output, path_with, program_at, with_lines,
    write_script,
};

/// Where the program is.
#[derive(Debug)]
struct Case {
    program: Program,
    path: OsString,
    is_found: bool,
}

/// A directory with stand-ins, a script of somebody and a record of each.
struct World {
    dir: TempDir,
    ours: Record,
    theirs: Record,
    temporary: PathBuf,
}

impl World {
    fn new() -> World {
        let dir = TempDir::new();
        let ours = Record::new(&dir, "ours");
        let theirs = Record::new(&dir, "theirs");
        let temporary = dir.path().join("temporary files");
        fs::create_dir(&temporary).unwrap();
        World {
            dir,
            ours,
            theirs,
            temporary,
        }
    }

    /// The program at a path with each kind of name; gone from there and on `PATH`; never anywhere but on `PATH`;
    /// a directory or a file that cannot be run in its place; and gone.
    fn cases(&self) -> Vec<Case> {
        let stand_in = self.ours.program(true);
        let mut cases = Vec::new();
        for name in DIRECTORIES {
            let file = self.dir.path().join(name).join("gitregister");
            write_script(&file, stand_in.as_bytes());
            cases.push((program_at(&file), path_with(None), true));
        }
        let on_path = path_with(Some(&self.dir.path().join("plain")));
        let gone = self.dir.path().join("it's gone/gitregister");
        let not_a_program = self.dir.path().join("record");
        fs::write(&not_a_program, "text").unwrap();
        for other in [&gone, self.dir.path(), &not_a_program] {
            cases.push((program_at(other), on_path.clone(), true));
            cases.push((program_at(other), path_with(None), false));
        }
        cases.push((Program::on_path(), on_path, true));
        cases.push((Program::on_path(), path_with(None), false));
        let cases = cases.into_iter();
        cases
            .map(|(program, path, is_found)| Case {
                program,
                path,
                is_found,
            })
            .collect()
    }

    /// A program at the path of the first case that does not read its input.
    fn deaf(&self) -> Program {
        let file = self.dir.path().join("deaf/gitregister");
        write_script(&file, self.ours.program(false).as_bytes());
        program_at(&file)
    }

    /// Runs the text, and checks that it printed nothing and that no file was left.
    fn run(&self, command: &mut Command, input: &[u8], status: i32, what: &str) {
        self.run_and_say(command, input, status, "", what);
    }

    /// The same for a text that prints this and nothing else.
    fn run_and_say(
        &self,
        command: &mut Command,
        input: &[u8],
        status: i32,
        says: &str,
        what: &str,
    ) {
        let output = output(command, input, what);
        assert_eq!(output.status.code(), Some(status), "{what}: {output:?}");
        let is_said = output.stdout == says.as_bytes() && output.stderr.is_empty();
        assert!(is_said, "{what}: {output:?}");
        assert_eq!(fs::read_dir(&self.temporary).unwrap().count(), 0, "{what}");
    }

    /// Runs a hook of somebody with our lines in it and checks that the rest of the script gets its arguments and its
    /// whole input and that its status counts. `program` is what our program has to be given, if it is found.
    fn run_script(&self, script: &Script<'_>, input: &[u8], program: Option<Given>) {
        let Script {
            shell: (name, shell),
            options,
            second,
            is_by_hand,
            hook,
            case,
        } = script;
        let theirs = format!("{second}{}exit 3\n", self.theirs.lines(true));
        let first = format!("#!{}{options}\n", shell.to_str().unwrap());
        let script = if *is_by_hand {
            format!("{first}{}\n{theirs}", hook.by_hand(&case.program)).into_bytes()
        } else {
            let script = format!("{first}{theirs}");
            with_lines(Some(script.as_bytes()), *hook, &case.program)
        };
        let file = self.dir.path().join("hook");
        fs::write(&file, script).unwrap();
        let what = format!("{name}{options} {second:?} {is_by_hand} {hook:?} {case:?}");
        let mut command = bare(shell, &case.path, &self.temporary);
        command
            .args(options.split_whitespace())
            .arg(&file)
            .args(ARGUMENTS);
        self.run(&mut command, input, 3, &what);

        assert_eq!(self.ours.take(), Vec::from_iter(program), "{what}");
        let arguments = ARGUMENTS.join("\n") + "\n";
        let input = input.to_vec();
        assert_eq!(self.theirs.take(), [Given { arguments, input }], "{what}");
    }
}

/// A hook of somebody that has our lines.
struct Script<'a> {
    shell: &'a (&'static str, PathBuf),
    /// On the first line, where they are in force for our lines too.
    options: &'a str,
    /// The second line.
    second: &'a str,
    /// Whether the line to add by hand is in it, and not the lines of `init`.
    is_by_hand: bool,
    hook: Hook,
    case: &'a Case,
}

fn pairs(count: usize) -> Vec<u8> {
    let lines = (0..count).map(|number| format!("{number:040x} {:040x}\n", number + 1));
    lines.collect::<String>().into_bytes()
}

/// Inputs for a hook, with one that is longer than a pipe holds and some that no Git writes.
fn inputs() -> Vec<Vec<u8>> {
    vec![
        pairs(0),
        pairs(1),
        pairs(5000),
        b"no line end".to_vec(),
        b"\n\n\xff\0 x\n\n".to_vec(),
    ]
}

const ARGUMENTS: [&str; 4] = ["a b", "", "$x '\"*", "-n"];

/// What the program is given when the hook has these arguments.
fn given(hook: &str, input: &[u8]) -> Given {
    let mut arguments = vec!["hook", hook];
    arguments.extend(ARGUMENTS);
    Given {
        arguments: arguments.join("\n") + "\n",
        input: input.to_vec(),
    }
}

/// What our program is given of the input in a hook file.
fn passed_on(hook: Hook, input: &[u8]) -> &[u8] {
    match hook {
        Hook::PostRewrite | Hook::PrePush => input,
        _ => b"",
    }
}

// REQ-INST-001
#[test]
fn a_script_runs_the_program_wherever_it_is_and_goes_on_without_it() {
    in_each_shell(|shell| {
        let world = World::new();
        let cases = world.cases();
        let input = pairs(3);
        for case in &cases {
            for hook in Hook::ALL {
                let script = Script {
                    shell,
                    options: "",
                    second: "set -eu\n",
                    is_by_hand: false,
                    hook,
                    case,
                };
                let ours = given(hook.name(), passed_on(hook, &input));
                world.run_script(&script, &input, case.is_found.then_some(ours));
            }
        }
    });
}

// REQ-INST-001
#[test]
fn a_script_gets_every_byte_of_its_input_after_the_program() {
    in_each_shell(|shell| {
        let world = World::new();
        let cases = world.cases();
        for (options, second, is_by_hand) in [
            ("", "", false),
            (" -eu", "", false),
            (" -C", "", false),
            (" -eu", "", true),
        ] {
            for hook in Hook::ALL {
                for input in inputs() {
                    let script = Script {
                        shell,
                        options,
                        second,
                        is_by_hand,
                        hook,
                        case: &cases[1],
                    };
                    let ours = given(hook.name(), passed_on(hook, &input));
                    world.run_script(&script, &input, Some(ours));
                }
            }
        }
    });
}

// REQ-INST-001
#[test]
fn a_program_that_reads_nothing_takes_nothing_from_the_script() {
    in_each_shell(|shell| {
        let world = World::new();
        let case = Case {
            program: world.deaf(),
            path: path_with(None),
            is_found: true,
        };
        for hook in Hook::ALL {
            let script = Script {
                shell,
                options: " -eu",
                second: "",
                is_by_hand: false,
                hook,
                case: &case,
            };
            world.run_script(&script, &pairs(5000), Some(given(hook.name(), b"")));
        }
    });
}

// REQ-INST-001: without a place for the file `post-rewrite` leaves the input to the script, and the program does not run.
#[test]
fn a_script_keeps_its_input_when_there_is_no_place_for_a_file() {
    in_each_shell(|shell| {
        let (name, shell) = shell;
        let world = World::new();
        let case = &world.cases()[0];
        let nowhere = world.dir.path().join("record/none");
        let theirs = format!("#!/bin/sh\n{}exit 3\n", world.theirs.lines(true));
        let script = with_lines(Some(theirs.as_bytes()), Hook::PostRewrite, &case.program);
        let file = world.dir.path().join("hook");
        fs::write(&file, script).unwrap();
        let mut command = bare(shell, &case.path, &nowhere);
        world.run(command.arg("-eu").arg(&file), &pairs(5), 3, name);
        assert!(world.ours.take().is_empty());
        assert_eq!(world.theirs.take()[0].input, pairs(5));
    });
}

/// A `post-rewrite` hook of somebody with our lines in it, whose copy of the input breaks off as on a full disk. A limit
/// on the size of a file, for every program and for the shell itself, makes that happen. Where its signal is ignored a
/// write beyond the limit fails, as it does on a full disk. Where it is not, `tee` dies.
struct FullDisk {
    world: World,
    path: OsString,
    script: PathBuf,
}

impl FullDisk {
    /// `reads` says whether the rest of the script reads its input.
    fn new(reads: bool) -> FullDisk {
        let world = World::new();
        let case = &world.cases()[0];
        // It waits for its children first, and the writer of the pipe must not be one.
        let theirs = format!(
            "#!/bin/sh\nwait\nulimit -S -f unlimited\n{}exit 3\n",
            world.theirs.lines(reads)
        );
        let lines = with_lines(Some(theirs.as_bytes()), Hook::PostRewrite, &case.program);
        let script = world.dir.path().join("hook");
        fs::write(&script, lines).unwrap();
        let path = path_with(Some(&world.dir.path().join("tools")));
        FullDisk {
            world,
            path,
            script,
        }
    }

    /// Runs the script and gives the input that the rest of it read. Our program must not have run.
    fn run(
        &self,
        shell: &Path,
        options: &str,
        input: &[u8],
        is_ignored: bool,
        what: &str,
    ) -> Vec<u8> {
        // `zsh` does not hand on that a signal is ignored, so `tee` is told by a script.
        let trap = if is_ignored { "trap '' XFSZ" } else { ":" };
        let mut dirs = std::env::split_paths(&self.path).skip(1);
        let tee = dirs.find_map(|dir| Some(dir.join("tee")).filter(|file| file.is_file()));
        let tee = format!(
            "#!/bin/sh\n{trap}\nexec '{}' \"$@\"\n",
            tee.unwrap().display()
        );
        write_script(&self.world.dir.path().join("tools/tee"), tee.as_bytes());

        let what = format!("{what}{options}, the copy breaks off, signal ignored: {is_ignored}");
        let limited = format!("{trap}; ulimit -S -f 8; exec \"$@\"");
        let mut command = bare("sh", &self.path, &self.world.temporary);
        command.args(["-c", &limited, "sh"]).arg(shell);
        command.arg(options).arg(&self.script);
        self.world.run(&mut command, input, 3, &what);
        assert!(self.world.ours.take().is_empty(), "{what}");
        let [theirs] = self.world.theirs.take().try_into().unwrap();
        theirs.input
    }
}

// REQ-INST-001
#[test]
fn a_script_gets_its_whole_input_when_the_copy_breaks_off() {
    // More than 1 MiB, and so far more than a pipe holds.
    let all = pairs(13_000);
    in_each_shell(|(name, shell)| {
        let disk = FullDisk::new(true);
        for options in ["-eu", "-C"] {
            let input = disk.run(shell, options, &all, true, name);
            // `ksh` keeps the output of a command in a file of its own, so there the second copy breaks off too.
            assert_eq!(input == all, *name != "ksh", "{name}: {}", input.len());
            assert!(all.starts_with(&input), "{name}");
        }
        // When `tee` dies the script gets a part and goes on. The signal ends `ksh` itself, at its own file.
        if *name != "ksh" {
            let input = disk.run(shell, "-eu", &all, false, name);
            assert!(all.starts_with(&input) && input != all, "{name}");
        }
    });
}

// REQ-INST-001: `run` checks that nothing is left behind, which here would be the writer of the pipe.
#[test]
fn a_script_that_does_not_read_ends_and_the_writer_with_it_when_the_copy_breaks_off() {
    in_each_shell(|(name, shell)| {
        let disk = FullDisk::new(false);
        for options in ["-eu", "-C"] {
            assert!(
                disk.run(shell, options, &pairs(13_000), true, name)
                    .is_empty()
            );
        }
    });
}

// REQ-INST-001: the command of a configuration hook, called as Git calls it: with the arguments appended.
#[test]
fn the_command_of_the_configuration_gets_the_arguments_that_are_appended() {
    in_each_shell(|shell| {
        let (name, shell) = shell;
        let world = World::new();
        let cases = world.cases();
        for (number, case) in cases.iter().enumerate() {
            for hook in Hook::ALL {
                let [(_, text), _] = hook.configuration(&case.program);
                // The options make no difference to where the program is, so one case has them.
                for options in ["-c", "-euc"]
                    .into_iter()
                    .take(if number == 0 { 2 } else { 1 })
                {
                    let what = format!("{name} {options} {hook:?} {case:?}");
                    let mut command = bare(shell, &case.path, &world.temporary);
                    let appended = format!("{text} \"$@\"");
                    command.args([options, &appended, &text]).args(ARGUMENTS);
                    let input = pairs(2);
                    world.run(&mut command, &input, 0, &what);
                    let ours = given(hook.name(), passed_on(hook, &input));
                    let expected = Vec::from_iter(case.is_found.then_some(ours));
                    assert_eq!(world.ours.take(), expected, "{what}");
                }
            }
        }
    });
}

// REQ-INST-002, REQ-CAPTURE-004, REQ-CAPTURE-008: the stand-in for the program prints to both streams and fails, and in some
// cases there is none. Only Antigravity is told something, and always the same.
#[test]
fn the_command_of_an_agent_hands_on_what_the_agent_says() {
    in_each_shell(|shell| {
        let (name, shell) = shell;
        let world = World::new();
        let mut cases = world.cases();
        cases.push(Case {
            program: world.deaf(),
            path: path_with(None),
            is_found: true,
        });
        let deaf = cases.len() - 1;
        // Longer than a pipe holds.
        let input = format!(
            "{{\"hook_event_name\": \"Stop\", \"x\": \"{}\"}}",
            "é".repeat(50_000)
        );
        for (number, case) in cases.iter().enumerate() {
            for agent in Agent::ALL {
                let what = format!("{name} {agent:?} {case:?}");
                let mut command = bare(shell, &case.path, &world.temporary);
                command.args(["-c", &agent.command(&case.program)]);
                let says = match agent {
                    Agent::Antigravity => "{}\n",
                    Agent::ClaudeCode | Agent::Codex | Agent::Pi => "",
                };
                world.run_and_say(&mut command, input.as_bytes(), 0, says, &what);
                let ours = case.is_found.then(|| Given {
                    arguments: format!("hook\nagent\n{}\n", agent.name()),
                    input: if number == deaf {
                        Vec::new()
                    } else {
                        input.clone().into_bytes()
                    },
                });
                assert_eq!(world.ours.take(), Vec::from_iter(ours), "{what}");
            }
        }
    });
}

// REQ-CAPTURE-004, REQ-CAPTURE-008: options that end a script at
// the first failure, and an agent that does not listen. The command has five seconds. A machine that runs several gates at
// once can hold a program up for longer, so one of a few tries has to be in time.
#[test]
fn the_command_of_antigravity_ends_well_and_in_time() {
    in_each_shell(|(name, shell)| {
        let world = World::new();
        let cases = world.cases();
        for case in &cases {
            let text = Agent::Antigravity.command(&case.program);
            for before in ["set -eu; ", "exec >&-; "] {
                let what = format!("{name} {before} {case:?}");
                let is_in_time = (0..5).any(|_| {
                    let mut command = bare(shell, &case.path, &world.temporary);
                    command.args(["-c", &format!("{before}{text}")]);
                    let says = if before.starts_with("set") {
                        "{}\n"
                    } else {
                        ""
                    };
                    let start = Instant::now();
                    world.run_and_say(&mut command, b"{}", 0, says, &what);
                    start.elapsed() < Duration::from_secs(5)
                });
                assert!(is_in_time, "{what}");
            }
        }
    });
}
