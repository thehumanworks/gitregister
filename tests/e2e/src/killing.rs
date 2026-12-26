//! A `git` that kills the program which called it at one of its calls.

use crate::transport::script;
use crate::{Sandbox, text};

/// What the stand-in for Git does at the call at which the writer is to die.
#[derive(Clone, Copy, Debug)]
pub enum Step {
    /// The writer dies, and this Git never runs.
    Before,
    /// The writer dies, and this Git runs all the same, with what it was given so far.
    While,
    /// This Git runs to its end, and then the writer dies.
    After,
}

/// Puts a `git` in front of the real one that kills the program which called it at the call number `at`.
pub fn killing_git(sandbox: &Sandbox, at: usize, step: Step) -> String {
    let dir = sandbox.path("killing");
    std::fs::create_dir_all(&dir).unwrap();
    let caller = std::env::var_os("PATH").expect("the caller has a PATH");
    let real = std::env::split_paths(&caller)
        .map(|dir| dir.join("git"))
        .find(|path| path.is_file())
        .expect("Git is on PATH");
    let calls = dir.join("calls");
    std::fs::write(&calls, "").unwrap();
    let (real, calls) = (text(&real), text(&calls));
    let at_the_call = match step {
        Step::Before => "kill -KILL $PPID; exit 1".to_string(),
        Step::While => format!("kill -KILL $PPID; exec '{real}' \"$@\""),
        Step::After => format!("'{real}' \"$@\"; kill -KILL $PPID; exit 1"),
    };
    let body = format!(
        "echo x >>'{calls}'\nn=0\nwhile read -r _; do n=$((n+1)); done <'{calls}'\nif [ $n -eq {at} ]; then {at_the_call}; fi\nexec '{real}' \"$@\"\n"
    );
    script(&dir.join("git"), &body);
    let paths = [dir].into_iter().chain(std::env::split_paths(&caller));
    std::env::join_paths(paths).unwrap().into_string().unwrap()
}
