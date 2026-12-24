//! The shell text that calls the program. It is for `sh`, `bash`, `dash`, `zsh` and `ksh`, prints nothing, always ends
//! with status 0, and stands before a script that may set `-e` and `-u` in its first line. Every name that it defines
//! begins with `gitregister_`.
//!
//! Every command goes through `command`, which passes over the functions and aliases that a startup file of the shell
//! (`.zshenv`) may define.

use std::fmt;

/// The words before the path in the statement that looks for the program.
const LOOKS_AT: &str = "if [ -f ";

/// Where the shell text looks for the program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Program(Option<String>);

/// Why a path cannot stand in the shell text. `Program::on_path` works without one.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadPath {
    /// A hook runs in a directory that is not known here.
    NotAbsolute,
    /// The path has a line feed or a zero byte in it.
    ForbiddenByte,
}

impl fmt::Display for BadPath {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            BadPath::NotAbsolute => "the path of the program is not absolute",
            BadPath::ForbiddenByte => {
                "the path of the program has a line break in it; install it in another directory"
            }
        })
    }
}

impl std::error::Error for BadPath {}

impl Program {
    /// The program at `path`, or if it is no longer there, the `gitregister` on `PATH`.
    pub fn at(path: &str) -> Result<Program, BadPath> {
        if !path.starts_with('/') {
            return Err(BadPath::NotAbsolute);
        }
        if path.contains(['\n', '\0']) {
            return Err(BadPath::ForbiddenByte);
        }
        Ok(Program(Some(path.to_string())))
    }

    /// The `gitregister` on `PATH`.
    pub fn on_path() -> Program {
        Program(None)
    }

    /// The path that is looked at first, if there is one.
    pub fn path(&self) -> Option<&str> {
        self.0.as_deref()
    }

    /// The statement that puts what to run into `gitregister_bin`.
    fn find(&self) -> String {
        let Some(path) = &self.0 else {
            return "gitregister_bin=gitregister".to_string();
        };
        let path = quote(path);
        format!(
            "{LOOKS_AT}{path} ] && [ -x {path} ]; then gitregister_bin={path}; \
             else gitregister_bin=gitregister; fi"
        )
    }

    /// The program that `statements`, which begin with those of `find`, look for.
    pub(super) fn read(statements: &str) -> Option<Program> {
        match statements.strip_prefix(LOOKS_AT) {
            Some(rest) => Program::at(&unquote(rest)?).ok(),
            None => Some(Program::on_path()),
        }
    }

    /// The statements that run the program, if there is one, with `arguments`, which are shell text. `input` is a
    /// redirection of its standard input, or nothing.
    pub(super) fn run(&self, arguments: &str, input: &str) -> Vec<String> {
        let run = format!(
            "if command -v \"$gitregister_bin\" >/dev/null 2>&1; \
             then command \"$gitregister_bin\" {arguments} {input}>/dev/null 2>&1 || :; fi"
        );
        vec![self.find(), run]
    }

    /// The statements that run the program, if there is one, with `arguments`, and give it and the script after them the
    /// same standard input.
    ///
    /// The input goes through a file, because that keeps every byte: a shell variable loses a zero byte. Without a
    /// program, or without a place for the file, nothing is read.
    ///
    /// Once it is read, the script must get all of it. So `tee`, which goes on when it cannot write the file, gives the
    /// shell a copy too (with an `x` at the end, because the shell takes the last line feeds away). When the file is not
    /// complete, the program does not run, and the script gets that copy through a named pipe, which needs no room on
    /// the disk. In `ksh` that is no help: it keeps the output of a command in a file of its own.
    ///
    /// Nothing here can wait for ever, and nothing stays behind:
    ///
    /// - To open a named pipe for reading or for writing waits until somebody has the other end. So the shell first opens
    ///   it for both (`9<>`), which does not wait, then its two ends, and closes the first descriptor again.
    /// - The writer is started with the end for writing and opens nothing. If it dies, the script reads to the end of
    ///   what is there. It has no end for reading (`</dev/null`), so it ends when the script ends without reading.
    /// - The writer is not a child of the script, whose `wait` would wait for it.
    ///
    /// Known reliance: POSIX leaves open what happens when a named pipe is opened for reading and writing. Linux
    /// (fifo(7)) and macOS open it without waiting. macOS is tested here; Linux in milestone M7. A system that waits or
    /// refuses would do so only after the copy of the input broke off.
    ///
    /// `exec` is followed by `|| :`, because in `zsh` it has the status of the last command substitution. `printf` is
    /// without `command`, which in `zsh` would start a program with the input as an argument, and the length of an
    /// argument has a limit.
    pub(super) fn run_and_repeat_input(&self, arguments: &str) -> Vec<String> {
        let file = "gitregister_input=$(command -v \"$gitregister_bin\" >/dev/null 2>&1 \
             && command -v tee >/dev/null 2>&1 \
             && command mktemp \"${TMPDIR:-/tmp}/gitregister.XXXXXX\" 2>/dev/null) \
             || gitregister_input=";
        let run = format!(
            "if [ -n \"$gitregister_input\" ]; then \
             if {{ gitregister_copy=$(if command tee \"$gitregister_input\"; then echo x; \
             else echo x; exit 1; fi); }} 2>/dev/null; then \
             command \"$gitregister_bin\" {arguments} <\"$gitregister_input\" >/dev/null 2>&1 || :; \
             exec <\"$gitregister_input\" || :; \
             elif {{ command rm -f \"$gitregister_input\" \
             && command mkfifo -m 600 \"$gitregister_input\"; }} 2>/dev/null; then \
             exec 9<>\"$gitregister_input\" || :; \
             exec 8>|\"$gitregister_input\" || :; exec <\"$gitregister_input\" || :; exec 9>&- || :; \
             (printf '%s' \"${{gitregister_copy%x}}\" >&8 </dev/null &) >/dev/null 2>&1; \
             exec 8>&- || :; fi; \
             command rm -f \"$gitregister_input\" >/dev/null 2>&1 || :; gitregister_copy=; fi"
        );
        vec![self.find(), file.to_string(), run]
    }
}

/// `text` as one word of a shell. Between single quotes every byte but the single quote stands for itself.
fn quote(text: &str) -> String {
    format!("'{}'", text.replace('\'', r"'\''"))
}

/// The text of the word that `quote` made, at the start of `shell`.
fn unquote(shell: &str) -> Option<String> {
    let mut text = String::new();
    let mut rest = shell;
    // Every turn reads at least the two quotes.
    loop {
        let (part, after) = rest.strip_prefix('\'')?.split_once('\'')?;
        text.push_str(part);
        match after.strip_prefix(r"\'") {
            Some(after) => {
                text.push('\'');
                rest = after;
            }
            None => return Some(text),
        }
    }
}
