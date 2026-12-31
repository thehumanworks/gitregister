//! Manual pages from the same descriptions, usages and options as the executable's help.

/// The words for a command after expanding the name of the program.
pub struct Command<'a> {
    pub name: &'a str,
    pub summary: &'a str,
    pub usage: String,
    pub description: Vec<String>,
    pub options: Vec<(String, &'a str)>,
    pub exit_status: &'a str,
}

/// The words of the overview.
pub struct Overview<'a> {
    pub version: &'a str,
    pub about: &'a str,
    pub usage: &'a str,
    pub options: Vec<(String, &'a str)>,
    pub files: &'a [(&'a str, &'a str)],
    pub settings: &'a [(&'a str, &'a str)],
    pub exit_status: &'a str,
}

/// Quotes one line of data for roff. A control character cannot start another request on a new line.
pub fn escape(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars().filter(|c| !c.is_control()) {
        match ch {
            '.' | '\'' if out.is_empty() => {
                out.push_str(r"\&");
                out.push(ch);
            }
            '\\' => out.push_str(r"\e"),
            '-' => out.push_str(r"\-"),
            _ => out.push(ch),
        }
    }
    out
}

/// Each name (including the section suffix) and the complete text of the manual it names.
pub fn pages(overview: &Overview<'_>, commands: &[Command<'_>]) -> Vec<(String, String)> {
    let mut list = begin(
        "git-register",
        overview.version,
        overview.about,
        overview.usage,
    );
    list.push_str(".SH COMMANDS\n");
    for command in commands {
        term(&mut list, command.name, command.summary);
    }
    options(&mut list, &overview.options);
    list.push_str(".SH FILES\n");
    for (path, meaning) in overview.files {
        term(&mut list, path, meaning);
    }
    list.push_str(".SH CONFIGURATION\n");
    for (key, meaning) in overview.settings {
        term(&mut list, key, meaning);
    }
    exit(&mut list, overview.exit_status);
    list.push_str(".SH SEE ALSO\n.BR git (1),\n.BR git\\-config (1)\n");
    let mut pages = vec![("git-register.1".to_string(), list)];
    for command in commands {
        let name = format!("git-register-{}", command.name);
        let mut page = begin(&name, overview.version, command.summary, &command.usage);
        page.push_str(".SH DESCRIPTION\n");
        let mut examples = Vec::new();
        let mut first = true;
        for paragraph in &command.description {
            if let Some(example) = paragraph.strip_prefix("Example: ") {
                examples.push(example);
                continue;
            }
            if !first {
                page.push_str(".PP\n");
            }
            first = false;
            page.push_str(&prose(paragraph));
            page.push('\n');
        }
        options(&mut page, &command.options);
        exit(&mut page, command.exit_status);
        if !examples.is_empty() {
            page.push_str(".SH EXAMPLES\n");
            for example in examples {
                page.push_str(&prose(example));
                page.push('\n');
            }
        }
        page.push_str(".SH SEE ALSO\n.BR git\\-register (1)\n");
        pages.push((format!("{name}.1"), page));
    }
    pages
}

/// Leave room below 80 bytes for mandoc to expand UTF-8 characters. A word moved to the beginning of a line must be escaped there too.
fn prose(text: &str) -> String {
    let mut result = String::new();
    let mut width: usize = 0;
    for word in text.split_whitespace().map(escape) {
        if width > 0 {
            if width.saturating_add(word.len()) >= 72 {
                result.push('\n');
                width = 0;
            } else {
                result.push(' ');
                width = width.saturating_add(1);
            }
        }
        result.push_str(&word);
        width = width.saturating_add(word.len());
    }
    result
}

fn begin(name: &str, version: &str, summary: &str, usage: &str) -> String {
    let title = escape(&name.to_ascii_uppercase());
    let version = escape(version);
    let summary = prose(&format!("{name} - {summary}"));
    let usage = escape(usage);
    format!(
        ".TH {title} 1 \"2026-12-29\" \"gitregister {version}\" \"Git Manual\"\n.SH NAME\n{summary}\n.SH SYNOPSIS\n.B {usage}\n"
    )
}

fn term(page: &mut String, name: &str, words: &str) {
    page.push_str(".TP\n.B ");
    page.push_str(&escape(name));
    page.push('\n');
    page.push_str(&prose(words));
    page.push('\n');
}

fn options(page: &mut String, options: &[(String, &str)]) {
    page.push_str(".SH OPTIONS\n");
    for (option, words) in options {
        term(page, option, words);
    }
}

fn exit(page: &mut String, words: &str) {
    page.push_str(".SH EXIT STATUS\n");
    page.push_str(&prose(words));
    page.push('\n');
}
