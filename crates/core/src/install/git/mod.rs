//! The hooks of Git: what calls the program from each, in a hook file or in the configuration.

mod call;
mod file;
mod shell;
mod way;

use super::Program;

pub use super::Removal;
pub use call::calls;
pub use file::{Holds, Reason, add, holds, program, remove};
pub use way::{Asked, Found, Mechanism, Refusal, Way, choose};

/// A hook of Git that `init` installs.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Hook {
    PrepareCommitMsg,
    PostCommit,
    PostRewrite,
    PrePush,
}

/// What the command in the configuration begins with. Git appends the arguments of the hook to the command, so this is a
/// function that is called at its end.
const OPENS: &str = "gitregister_hook() { ";

impl Hook {
    /// Every hook that `init` installs.
    pub const ALL: [Hook; 4] = [
        Hook::PrepareCommitMsg,
        Hook::PostCommit,
        Hook::PostRewrite,
        Hook::PrePush,
    ];

    /// The name that Git gives the hook, which is also the name of its file.
    pub fn name(self) -> &'static str {
        match self {
            Hook::PrepareCommitMsg => "prepare-commit-msg",
            Hook::PostCommit => "post-commit",
            Hook::PostRewrite => "post-rewrite",
            Hook::PrePush => "pre-push",
        }
    }

    /// The section of the configuration that holds the hook, for `git config --remove-section`.
    pub fn section(self) -> String {
        format!("hook.gitregister-{}", self.name())
    }

    /// The keys of the configuration and their values that make Git run `program` at this hook, in the order in which
    /// they are to be set.
    ///
    /// Git appends the arguments of the hook to the command, so the command ends with the name of a function. It gives
    /// the command an input of its own, so `post-rewrite` and `pre-push` each see it without replay. The event
    /// comes last: Git stops at an event whose command is missing.
    pub fn configuration(self, program: &Program) -> [(String, String); 2] {
        let input = match self {
            Hook::PostRewrite | Hook::PrePush => "",
            _ => "</dev/null ",
        };
        self.with_input(program, input)
    }

    fn with_input(self, program: &Program, input: &str) -> [(String, String); 2] {
        let statements = program.run(&self.arguments(), input).join("; ");
        let command = format!("{OPENS}{statements}; }}; gitregister_hook");
        let section = self.section();
        [
            (format!("{section}.command"), command),
            (format!("{section}.event"), self.name().to_string()),
        ]
    }

    /// The program that `command`, a value of the configuration, looks for, if it is a command that `init` writes or wrote.
    pub fn configured(self, command: &str) -> Option<Program> {
        let program = Program::read(command.strip_prefix(OPENS)?)?;
        let [(_, ours), _] = self.configuration(&program);
        let previous = self == Hook::PrePush
            && self
                .with_input(&program, "</dev/null ")
                .first()
                .is_some_and(|(_, old)| old == command);
        (ours == command || previous).then_some(program)
    }

    /// One line of shell that does the same as the lines of a hook file, for a hook that `init` cannot change. It goes
    /// before anything that reads the standard input of the hook.
    pub fn by_hand(self, program: &Program) -> String {
        self.statements(program).join("; ")
    }

    /// The statements for a hook file.
    fn statements(self, program: &Program) -> Vec<String> {
        match self {
            Hook::PostRewrite | Hook::PrePush => program.run_and_repeat_input(&self.arguments()),
            _ => program.run(&self.arguments(), "</dev/null "),
        }
    }

    fn arguments(self) -> String {
        format!("hook {} \"$@\"", self.name())
    }
}
