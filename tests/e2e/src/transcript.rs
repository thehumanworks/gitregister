//! Transcripts in the generic format (FORMATS §5.1). Every one is invented.

use std::path::Path;

use crate::json::quote;

/// The time of the first entry: 2026-01-05 00:00:00 UTC. Each later entry is ten seconds later.
const FIRST_ENTRY: u64 = 1_767_571_200;

/// A transcript that is put together line by line.
#[derive(Clone, Debug)]
pub struct Transcript {
    provider: String,
    session: String,
    header: Vec<(String, String)>,
    lines: Vec<String>,
    at: u64,
}

impl Transcript {
    /// A transcript of one session, without any entry yet.
    pub fn new(provider: &str, session: &str) -> Transcript {
        Transcript {
            provider: provider.to_string(),
            session: session.to_string(),
            header: Vec::new(),
            lines: Vec::new(),
            at: FIRST_ENTRY,
        }
    }

    /// The session's key.
    pub fn key(&self) -> String {
        format!("{}:{}", self.provider, self.session)
    }

    /// Adds an optional key to the header: `agent`, `model`, `client`, `version`, `parent`.
    pub fn header(mut self, key: &str, value: &str) -> Transcript {
        self.header.push((key.to_string(), value.to_string()));
        self
    }

    /// The directory that the session worked in.
    pub fn cwd(self, dir: &Path) -> Transcript {
        self.header("cwd", crate::text(dir))
    }

    /// Something a person typed.
    pub fn prompt(self, text: &str) -> Transcript {
        let line = format!(
            r#"{{"kind":"prompt","at":{},"text":{}}}"#,
            self.at,
            quote(text)
        );
        self.entry(line)
    }

    /// An answer of the agent.
    pub fn response(self, text: &str) -> Transcript {
        let line = format!(
            r#"{{"kind":"response","at":{},"text":{}}}"#,
            self.at,
            quote(text)
        );
        self.entry(line)
    }

    /// A shell command with what it printed.
    pub fn shell(self, command: &str, result: &str) -> Transcript {
        let line = format!(
            r#"{{"kind":"tool","at":{},"end":{},"tool":{{"name":"Bash","args":{{"command":{}}},"result":{},"status":"success"}},"shell":true}}"#,
            self.at,
            self.at + 1,
            quote(command),
            quote(result)
        );
        self.entry(line)
    }

    /// An edit of a file, by its absolute path.
    pub fn edit(self, path: &Path) -> Transcript {
        let path = quote(crate::text(path));
        let line = format!(
            r#"{{"kind":"tool","at":{},"tool":{{"name":"Edit","args":{{"path":{path}}},"status":"success"}},"files":[{path}]}}"#,
            self.at
        );
        self.entry(line)
    }

    /// Any line, as it is.
    pub fn line(mut self, line: &str) -> Transcript {
        self.lines.push(line.to_string());
        self
    }

    /// Adds answers until the transcript has at least `bytes` bytes.
    pub fn grow_to(mut self, bytes: usize) -> Transcript {
        let mut size = self.text().len();
        let mut n = 0u64;
        while size < bytes {
            // Different words on each line, so that the size is not only a matter of compression.
            let words: Vec<String> = (0..200)
                .map(|i| format!("word{}", (n * 7919 + i) % 100_003))
                .collect();
            let line = format!(
                r#"{{"kind":"response","at":{},"text":"{}"}}"#,
                self.at,
                words.join(" ")
            );
            size += line.len() + 1;
            self.lines.push(line);
            self.at += 1;
            n += 1;
        }
        self
    }

    fn entry(mut self, line: String) -> Transcript {
        self.at += 10;
        self.lines.push(line);
        self
    }

    /// The bytes of the file.
    pub fn text(&self) -> String {
        let mut text = format!(
            r#"{{"gitregister":"transcript","v":1,"provider":{},"session":{}"#,
            quote(&self.provider),
            quote(&self.session)
        );
        for (key, value) in &self.header {
            text.push_str(&format!(",{}:{}", quote(key), quote(value)));
        }
        text.push_str("}\n");
        for line in &self.lines {
            text.push_str(line);
            text.push('\n');
        }
        text
    }

    /// Writes the file and returns its path as an argument for a command.
    pub fn save(&self, path: &Path) -> String {
        std::fs::write(path, self.text()).expect("a transcript can be written");
        crate::text(path).to_string()
    }
}
