//! What a shell script runs, told from what it only prints. This is no shell: it knows quotes, substitutions and what
//! begins a command, as far as that is needed to find the words of `echo` and `printf`.

/// The commands whose words are printed.
const PRINTERS: [&str; 2] = ["echo", "printf"];

/// The words after which a command still begins.
const BEFORE_A_COMMAND: [&str; 14] = [
    "if", "then", "elif", "else", "while", "until", "do", "!", "{", "time", "exec", "command",
    "builtin", "env",
];

/// What the words that are read now belong to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Command {
    /// None yet: the next word can be the name of the command.
    #[default]
    Begins,
    /// The same, and the next word is the file of a redirection.
    Redirects,
    Prints,
    Runs,
}

/// A script, or a part of it in brackets or backquotes, which has quotes and commands of its own.
#[derive(Debug, Default)]
struct Part {
    /// The character that ends it.
    end: Option<char>,
    /// Whether what it prints becomes words of the command around it.
    is_word: bool,
    /// Whether it is a sum, `((1 << 2))`, in which `<<` announces no document.
    is_sum: bool,
    quote: Option<char>,
    command: Command,
    /// The word that is read now, without its quotes.
    word: String,
}

impl Part {
    /// A word has ended.
    fn end_word(&mut self) {
        let word = std::mem::take(&mut self.word);
        self.command = match self.command {
            Command::Prints => Command::Prints,
            command if word.is_empty() => command,
            // As in `function name {`.
            _ if word == "{" => Command::Begins,
            Command::Runs => Command::Runs,
            Command::Redirects => Command::Begins,
            Command::Begins if word.contains(['<', '>']) => {
                match word.ends_with(['<', '>', '&', '|']) {
                    true => Command::Redirects,
                    false => Command::Begins,
                }
            }
            Command::Begins if BEFORE_A_COMMAND.contains(&word.as_str()) => Command::Begins,
            Command::Begins if is_assignment(&word) => Command::Begins,
            Command::Begins => {
                let name = word.rsplit('/').next().unwrap_or_default();
                match PRINTERS.contains(&name) {
                    true => Command::Prints,
                    false => Command::Runs,
                }
            }
        };
    }

    /// A command has ended.
    fn end_command(&mut self) {
        self.word.clear();
        self.command = Command::Begins;
    }
}

/// Whether a word gives a variable a value.
fn is_assignment(word: &str) -> bool {
    let name = word.split_once('=').map(|(name, _)| name);
    name.is_some_and(|name| name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// A document that begins on the next line: the text up to a line that is its end.
#[derive(Debug, Clone, PartialEq, Eq)]
struct Document {
    end: String,
    /// Whether the tabs at the start of its lines do not count, as after `<<-`.
    has_tabs: bool,
}

impl Document {
    /// The one that `<<` announces, given what follows the first `<`. The quotes around its end are none of it.
    fn announced(mut after: impl Iterator<Item = char>) -> Option<Document> {
        if after.next() != Some('<') {
            return None;
        }
        let mut word = after.peekable();
        let has_tabs = word.next_if_eq(&'-').is_some();
        while word.next_if(|c| matches!(c, ' ' | '\t')).is_some() {}
        let mut end = String::new();
        let mut quote = None;
        let mut has_quotes = false;
        while let Some(c) = word.next() {
            match (quote, c) {
                (Some(open), _) if open == c => quote = None,
                (Some(_), _) => end.push(c),
                (None, '\'' | '"') => (quote, has_quotes) = (Some(c), true),
                (None, '\\') => end.extend(word.next().filter(|c| *c != '\n')),
                (None, _) if c.is_whitespace() || ";&|<>()".contains(c) => break,
                (None, _) => end.push(c),
            }
        }
        (has_quotes || !end.is_empty()).then_some(Document { end, has_tabs })
    }

    /// Passes over its lines and the one that ends it, or else the rest of the script.
    fn skip(&self, characters: &mut impl Iterator<Item = char>) {
        loop {
            let mut line = String::new();
            let is_last = loop {
                match characters.next() {
                    None => break true,
                    Some('\n') => break false,
                    Some(c) => line.push(c),
                }
            };
            let line = match self.has_tabs {
                true => line.trim_start_matches('\t'),
                false => &line,
            };
            if is_last || line == self.end {
                return;
            }
        }
    }
}

/// The parts that are open at one place of the script.
#[derive(Debug, Default)]
struct Parts {
    innermost: Part,
    around: Vec<Part>,
}

impl Parts {
    fn open(&mut self, end: char, is_word: bool, is_sum: bool) {
        let part = Part {
            end: Some(end),
            is_word,
            is_sum,
            ..Part::default()
        };
        self.around
            .push(std::mem::replace(&mut self.innermost, part));
    }

    fn close(&mut self) {
        let Some(part) = self.around.pop() else {
            return self.innermost.end_command();
        };
        let closed = std::mem::replace(&mut self.innermost, part);
        // After commands in brackets, and after those of a function's name, a command begins.
        if !closed.is_word {
            self.innermost.end_command();
        }
    }

    /// A line has ended. What is open then goes on only where it is printed: a quote that is open elsewhere is more often
    /// one in a text for another program, and it would hide what every other line is.
    fn end_line(&mut self) {
        let is_printed = |part: &Part| part.command == Command::Prints;
        let is_in_quotes = self.innermost.quote.is_some();
        if self.around.iter().any(is_printed) || (is_in_quotes && is_printed(&self.innermost)) {
            if !is_in_quotes {
                self.innermost.end_command();
            }
            return;
        }
        *self = Parts::default();
    }
}

/// The text of `script` without its comments, without the documents that it holds (`<<`), and without the words that `echo`
/// and `printf` print. The output of a command that they print stays, because the command runs.
///
/// Known limits: what a function prints looks like a call, and one in a document, as `$(...)` or for another shell, is none.
pub(super) fn run(script: &str) -> String {
    let mut run = String::new();
    let mut parts = Parts::default();
    let mut documents: Vec<Document> = Vec::new();
    let mut is_escaped = false;
    let mut is_comment = false;
    let mut before = '\n';
    let mut characters = script.chars().peekable();
    while let Some(c) = characters.next() {
        if is_comment && c != '\n' {
            continue;
        }
        is_comment = false;
        let is_plain = is_escaped;
        let part = &mut parts.innermost;
        let is_printed = part.command == Command::Prints;
        let follows = |operators: &[char]| operators.contains(&before);
        let is_operator = match c {
            // `>&2`, `&>file` and `>|file` are redirections.
            '&' => !follows(&['<', '>']) && characters.peek() != Some(&'>'),
            '|' => !follows(&['>']),
            ';' => true,
            _ => false,
        };
        let is_bare = !is_escaped && part.quote.is_none();
        if is_bare && c == '<' && !follows(&['<']) && !part.is_sum {
            documents.extend(Document::announced(characters.clone()));
        }
        match (part.quote, c) {
            _ if is_escaped => {
                is_escaped = false;
                if c != '\n' {
                    part.word.push(c);
                }
            }
            (None | Some('"'), '\\') => is_escaped = true,
            (_, '\n') => parts.end_line(),
            (Some(quote), _) if quote == c => part.quote = None,
            (None | Some('"'), '`') if part.end == Some('`') => parts.close(),
            (None | Some('"'), '`') => parts.open('`', true, false),
            (None | Some('"'), '(') if before == '$' => parts.open(')', true, false),
            (Some(_), _) => part.word.push(c),
            (None, '\'' | '"') => part.quote = Some(c),
            (None, '(') => {
                let is_sum = part.is_sum || follows(&['(']);
                parts.open(')', follows(&['<', '>']), is_sum);
            }
            (None, ')') => parts.close(),
            (None, '#') if part.word.is_empty() => {
                is_comment = true;
                continue;
            }
            (None, _) if is_operator => part.end_command(),
            (None, _) if c.is_whitespace() => part.end_word(),
            (None, _) => part.word.push(c),
        }
        // A character behind a backslash means nothing to the next one, and a line that ends with one goes on.
        before = if is_plain { ' ' } else { c };
        if !is_printed || parts.innermost.command != Command::Prints {
            run.push(if is_plain && c == '\n' { ' ' } else { c });
        }
        if is_bare && c == '\n' {
            for document in documents.drain(..) {
                document.skip(&mut characters);
            }
        }
    }
    run
}
