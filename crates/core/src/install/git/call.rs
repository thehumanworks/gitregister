//! Whether a script calls the program at a hook in words of its own, as somebody who followed the advice of `init` wrote
//! them. The script can be of any language, so this looks for the command and not for the text that `init` printed.

use super::Hook;
use super::file::is_shell;
use super::shell::run;

/// The names of the program, and of the variable that has its path in the line that `init` prints.
const NAMES: [&str; 3] = ["gitregister", "git-register", "gitregister_bin"];

/// What begins a line that is all comment, in the languages that hooks are written in.
const COMMENTS: [&str; 3] = ["#", "//", "--"];

/// Whether `file` has a call of the program for `hook` outside of a comment: its name or path, a variable in a script that
/// names it, or `git register`, and right after that `hook` and the name of the hook.
///
/// In a shell script, which its first line tells, the words that `echo` and `printf` print and the lines of a here-document are no call.
///
/// Known limits: in a script of another language the words of a message that is printed look like a call, and so does a
/// comment of another form.
pub fn calls(file: &[u8], hook: Hook) -> bool {
    let text = String::from_utf8_lossy(file);
    let mut lines: Vec<Vec<&str>> = text.lines().map(|line| words(code(line))).collect();
    let has_name = lines.iter().flatten().any(|word| is_program(word));
    let is_program = |word: &str| is_program(word) || (has_name && word.starts_with('$'));
    let run =
        is_shell(file.split(|byte| *byte == b'\n').next().unwrap_or_default()).then(|| run(&text));
    if let Some(run) = &run {
        lines = run.lines().map(words).collect();
    }
    lines.iter().any(|words| {
        let by_git = ["git", "register", "hook", hook.name()];
        words.windows(4).any(|four| four == by_git)
            || words.windows(3).any(|three| {
                matches!(three, [program, "hook", name] if *name == hook.name() && is_program(program))
            })
    })
}

/// Whether a word is the program: its name, a path that ends with it, or the variable.
fn is_program(word: &str) -> bool {
    let word = word.trim_matches(['$', '{', '}']);
    let name = word.rsplit('/').next().unwrap_or(word);
    NAMES.contains(&name)
}

/// The words of a line. The quotes and brackets around them do not matter: the call can stand in a string or in a list.
fn words(line: &str) -> Vec<&str> {
    let is_between = |c: char| c.is_whitespace() || "'\"`\\()[],;&|<>=".contains(c);
    let words = line.split(is_between);
    words.filter(|word| !word.is_empty()).collect()
}

/// A line without the comment at its end: a `#` that begins a word and is in no quotes.
fn code(line: &str) -> &str {
    let is_comment = |mark: &&str| line.trim_start().starts_with(*mark);
    if COMMENTS.iter().any(is_comment) {
        return "";
    }
    let mut quote = None;
    let mut before = ' ';
    let mut is_escaped = false;
    for (at, c) in line.char_indices() {
        match (quote, c) {
            _ if is_escaped => is_escaped = false,
            (None | Some('"'), '\\') => is_escaped = true,
            (None, '\'' | '"') => quote = Some(c),
            (Some(open), _) if open == c => quote = None,
            (None, '#') if before.is_whitespace() || before == ';' => {
                return line.get(..at).unwrap_or_default();
            }
            _ => {}
        }
        before = c;
    }
    line
}
