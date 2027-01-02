//! Which Git a hook runs for, and whether a process has ended (ARCHITECTURE section 5.5, "Auto"; model `AutoSync`, rules 1 and
//! 2). Linux says both in `/proc`, without another program. Elsewhere `ps` is asked. The arguments of a process can hold
//! anything, so nothing of them leaves this module.

use register_core::event::ProcessId;

use crate::Host;

/// How far the way to the Git that pushes is followed. A hook is a few steps below it.
const MOST_ANCESTORS: usize = 64;

/// The most that is read about a process.
const MOST_READ: u64 = 64 * 1024;

/// What the arguments of a program have that runs because of a push: the name of the hook, alone or in a path or a command.
const PRE_PUSH: &[u8] = b"pre-push";

/// The error of Linux for a process that ended while its file was read.
const NO_SUCH_PROCESS: i32 = 3;

/// A process on the way up.
struct Process {
    parent: u32,
    is_git: bool,
    names_hook: bool,
}

/// The Git that pushes, for a program that its hook `pre-push` started: of the ancestors of the process `own`, the farthest that
/// is a `git` and whose child on the way names `pre-push` in its arguments. The parent is mostly the shell of the hook, which can
/// end before the push does, and a manager of hooks can be a `git` too. None when there is no such ancestor.
pub fn pushing_git(host: &mut impl Host, own: u32) -> Option<ProcessId> {
    if has_proc(host) {
        return farthest(own, |id| of_proc(host, id));
    }
    let table = host.run("ps", &["-A", "-ww", "-o", "pid=,ppid=,args="], b"");
    let table = table.ok().filter(|output| output.status == 0)?.stdout;
    farthest(own, |id| of_table(&table, id))
}

fn farthest(own: u32, mut look: impl FnMut(u32) -> Option<Process>) -> Option<ProcessId> {
    let mut found = None;
    let mut child = look(own)?;
    for _ in 0..MOST_ANCESTORS {
        let id = child.parent;
        // Above the first process of the system there is none.
        let Some(process) = ProcessId::new(id).and_then(|_| look(id)) else {
            break;
        };
        if process.is_git && child.names_hook {
            found = ProcessId::new(id);
        }
        child = process;
    }
    found
}

/// Whether a process still runs. One that has ended and that its parent has not collected yet does not. None when nobody can
/// tell.
pub fn is_running(host: &mut impl Host, id: ProcessId) -> Option<bool> {
    if has_proc(host) {
        return match host.read_file(&format!("/proc/{id}/stat"), MOST_READ) {
            Ok(stat) => fields_of_stat(&stat).map(|(state, _)| !has_ended(state)),
            Err(error) if error.is_not_found() => Some(false),
            Err(crate::HostError::Io {
                code: Some(NO_SUCH_PROCESS),
                ..
            }) => Some(false),
            Err(_) => None,
        };
    }
    let state = host.run("ps", &["-o", "stat=", "-p", &id.to_string()], b"");
    let state = state.ok()?;
    match state.stdout.trim_ascii().first() {
        Some(first) => Some(!has_ended(*first)),
        // It ends with 1 when it knows of no such process, and prints why when it was asked wrongly.
        None if state.status == 1 && state.stderr.trim_ascii().is_empty() => Some(false),
        None => None,
    }
}

/// Whether the letter of a state is that of a process that has ended.
fn has_ended(state: u8) -> bool {
    matches!(state, b'Z' | b'X' | b'x')
}

/// Whether the system has `/proc` as Linux has it.
fn has_proc(host: &mut impl Host) -> bool {
    let stat = host.read_file("/proc/self/stat", MOST_READ);
    stat.is_ok_and(|stat| fields_of_stat(&stat).is_some())
}

/// The state and the parent in a file `/proc/<id>/stat`. The name of the program stands before them in parentheses, and can have
/// spaces and parentheses itself.
fn fields_of_stat(stat: &[u8]) -> Option<(u8, u32)> {
    let end = stat.iter().rposition(|byte| *byte == b')')?;
    let mut fields = stat
        .get(end + 1..)?
        .trim_ascii()
        .split(|byte| *byte == b' ');
    let state = *fields.next()?.first()?;
    Some((state, number(fields.next()?)?))
}

fn of_proc(host: &mut impl Host, id: u32) -> Option<Process> {
    let stat = host
        .read_file(&format!("/proc/{id}/stat"), MOST_READ)
        .ok()?;
    let (_, parent) = fields_of_stat(&stat)?;
    // Without them it is still a step on the way.
    let args = host.read_start(&format!("/proc/{id}/cmdline"), MOST_READ);
    let args = args.unwrap_or_default();
    let program = args.split(|byte| *byte == 0).next().unwrap_or_default();
    Some(Process {
        parent,
        is_git: is_git(program),
        names_hook: names_hook(&args),
    })
}

/// The process with this ID in what `ps` prints: `<id> <parent> <arguments>` in each line, with spaces before the numbers.
fn of_table(table: &[u8], id: u32) -> Option<Process> {
    table.split(|byte| *byte == b'\n').find_map(|line| {
        let (first, rest) = word(line)?;
        let (parent, args) = word(rest).filter(|_| number(first) == Some(id))?;
        let program = word(args).map_or(&b""[..], |(program, _)| program);
        Some(Process {
            parent: number(parent)?,
            is_git: is_git(program),
            names_hook: names_hook(args),
        })
    })
}

/// The first word of a line and what follows it.
fn word(line: &[u8]) -> Option<(&[u8], &[u8])> {
    let line = line.trim_ascii_start();
    let end = line.iter().position(|byte| *byte == b' ');
    let (word, rest) = line.split_at(end.unwrap_or(line.len()));
    (!word.is_empty()).then_some((word, rest))
}

fn number(text: &[u8]) -> Option<u32> {
    std::str::from_utf8(text).ok()?.parse().ok()
}

fn is_git(program: &[u8]) -> bool {
    program.rsplit(|byte| *byte == b'/').next() == Some(b"git")
}

fn names_hook(args: &[u8]) -> bool {
    args.windows(PRE_PUSH.len()).any(|part| part == PRE_PUSH)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::fake::{Call, FakeHost};
    use crate::{HostError, Output};

    /// A process: its ID, that of its parent, and its arguments.
    type Row = (u32, u32, &'static str);

    const OWN: u32 = 90;
    const GIT: Option<u32> = Some(20);

    fn with_proc(rows: &[Row]) -> FakeHost {
        let mut host = FakeHost::new();
        let rows = rows.iter().chain(&[(0, 0, "self")]);
        for (id, parent, args) in rows {
            let place = if *id == 0 {
                "self".into()
            } else {
                id.to_string()
            };
            // A name can have what the file is split at.
            let stat = format!("{id} (a) S 7 (b) S {parent} 5 5 0 -1\n");
            let args = args.replace(' ', "\0") + "\0";
            for (name, text) in [("stat", stat), ("cmdline", args)] {
                let path = format!("/proc/{place}/{name}");
                host.write_file_atomic(&path, text.as_bytes()).unwrap();
            }
        }
        host
    }

    fn with_ps(rows: &[Row]) -> FakeHost {
        let mut host = FakeHost::new();
        let table = rows.iter();
        let table = table.map(|(id, parent, args)| format!("{id:>5} {parent:>5} {args}\n"));
        let call = Call::run("ps", &["-A", "-ww", "-o", "pid=,ppid=,args="], b"");
        host.expect(call, printed(0, &table.collect::<String>()));
        host
    }

    fn printed(status: i32, text: &str) -> Result<Output, HostError> {
        Ok(Output {
            status,
            stdout: text.into(),
            stderr: Vec::new(),
        })
    }

    #[track_caller]
    fn finds(rows: &[Row], expected: Option<u32>) {
        for mut host in [with_proc(rows), with_ps(rows)] {
            let found = pushing_git(&mut host, OWN);
            assert_eq!(found.map(ProcessId::get), expected, "{rows:?}");
        }
    }

    // REQ-SYNC-008, model: AutoSync.ShownAsDoneIsDone
    #[test]
    fn the_git_that_pushes_is_the_farthest_that_runs_the_hook() {
        const SHELL: Row = (10, 1, "-bash");
        const PUSH: Row = (20, 10, "git push origin main");
        const HOOK: Row = (30, 20, "/bin/sh .git/hooks/pre-push origin ../bare");
        finds(
            &[
                SHELL,
                PUSH,
                HOOK,
                (OWN, 30, "/x/gitregister hook pre-push origin ../bare"),
            ],
            GIT,
        );
        // The hook is this program, or stands in the configuration.
        finds(
            &[
                SHELL,
                PUSH,
                (OWN, 20, "gitregister hook pre-push origin ../bare"),
            ],
            GIT,
        );
        // A hook that starts another script, and one that starts a manager which is a `git` too.
        finds(
            &[
                SHELL,
                PUSH,
                HOOK,
                (40, 30, "sh other.sh"),
                (OWN, 40, "gitregister hook x"),
            ],
            GIT,
        );
        let managed = [
            (40, 30, "git mgr run pre-push"),
            (50, 40, "/bin/sh /x/git-mgr run pre-push"),
            (OWN, 50, "gitregister hook pre-push origin ../bare"),
        ];
        finds(&[&[SHELL, PUSH, HOOK][..], &managed].concat(), GIT);
        // An alias that is a command of the shell.
        let alias = [SHELL, (12, 10, "git p"), (13, 12, "sh -c git push")];
        let push = [
            (20, 13, "/usr/bin/git push"),
            HOOK,
            (OWN, 30, "gitregister hook pre-push"),
        ];
        finds(&[&alias[..], &push].concat(), GIT);
    }

    // REQ-NFR-008
    #[test]
    fn without_a_push_no_git_is_named() {
        finds(
            &[
                (10, 1, "-bash"),
                (OWN, 10, "gitregister hook pre-push origin x"),
            ],
            None,
        );
        finds(
            &[
                (20, 1, "git commit"),
                (30, 20, "sh post-commit"),
                (OWN, 30, "x"),
            ],
            None,
        );
        finds(&[(20, 1, "digit push"), (OWN, 20, "x pre-push")], None);
        finds(&[], None);
        // Two that are each other's parent.
        finds(&[(OWN, 91, "a pre-push"), (91, OWN, "b")], None);
        let mut host = FakeHost::new();
        assert_eq!(pushing_git(&mut host, OWN), None);
    }

    // REQ-SYNC-008
    #[test]
    fn a_process_that_nobody_has_collected_has_ended() {
        let id = ProcessId::new(20).unwrap();
        let mut host = with_proc(&[]);
        assert_eq!(is_running(&mut host, id), Some(false));
        for (state, runs) in [
            ("R", true),
            ("S", true),
            ("T", true),
            ("Z", false),
            ("X", false),
        ] {
            let stat = format!("20 (git) {state} 10 5");
            host.write_file_atomic("/proc/20/stat", stat.as_bytes())
                .unwrap();
            assert_eq!(is_running(&mut host, id), Some(runs), "{state}");
        }
        let call = || Call::run("ps", &["-o", "stat=", "-p", "20"], b"");
        for (status, text, runs) in [
            (0, "S+\n", Some(true)),
            (0, "  Ss  \n", Some(true)),
            (0, "Z+\n", Some(false)),
            (1, "", Some(false)),
            (1, "\n", Some(false)),
            (0, "", None),
            (2, "", None),
        ] {
            let mut host = FakeHost::new();
            host.expect(call(), printed(status, text));
            assert_eq!(is_running(&mut host, id), runs, "{status} {text:?}");
        }
        assert_eq!(is_running(&mut FakeHost::new(), id), None);
    }
}
