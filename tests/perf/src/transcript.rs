//! Invented transcripts, with no text that has the shape of a secret.

use std::io::Write;
use std::path::{Path, PathBuf};

use e2e::json::quote;
use e2e::{now_ms, rfc3339, text};

use crate::place::{Error, make_dir, write};

/// How many words there are.
const VOCABULARY: u64 = 4096;

/// Words that are made up, always the same ones for the same seed. Few of them are frequent and many are rare, as in a
/// language, so that Git can compress them about as well as what people and programs write.
pub struct Words(u64);

impl Words {
    pub fn new(seed: u64) -> Words {
        // A multiplication by an odd number, so that seeds which follow each other begin far apart. Never zero.
        Words(seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1)
    }

    /// A text of at least so many bytes.
    pub fn text(&mut self, bytes: usize) -> String {
        let mut text = String::with_capacity(bytes + 16);
        while text.len() < bytes {
            // The product of two numbers is a small one more often than a large one.
            let (one, other) = (self.below(VOCABULARY), self.below(VOCABULARY));
            word(one * other / VOCABULARY, &mut text);
            text.push(' ');
        }
        text
    }

    fn below(&mut self, limit: u64) -> u64 {
        // xorshift
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 24) % limit
    }
}

/// Adds the word of this number: syllables, more of them for a rare word.
fn word(number: u64, text: &mut String) {
    const SYLLABLES: [&str; 16] = [
        "ba", "de", "fi", "go", "ka", "le", "mi", "no", "pa", "re", "si", "to", "ur", "ve", "in",
        "zo",
    ];
    let mut rest = number;
    loop {
        text.push_str(SYLLABLES[(rest % 16) as usize]);
        rest /= 16;
        if rest == 0 {
            return;
        }
    }
}

/// A transcript in the generic format of at least so many bytes (FORMATS section 5.1).
pub fn generic(provider: &str, session: &str, seed: u64, bytes: usize) -> String {
    let mut words = Words::new(seed);
    let mut lines = format!(
        "{{\"gitregister\":\"transcript\",\"v\":1,\"provider\":\"{provider}\",\"session\":\"{session}\"}}\n"
    );
    let mut at = 1_767_571_200;
    while lines.len() < bytes {
        let (ask, told) = (words.text(200), words.text(1800));
        lines += &format!("{{\"kind\":\"prompt\",\"at\":{at},\"text\":\"{ask}\"}}\n");
        lines += &format!("{{\"kind\":\"response\",\"at\":{at},\"text\":\"{told}\"}}\n");
        at += 10;
    }
    lines
}

/// A session of Claude Code: its file, which grows as a real one does (FORMATS section 5.3).
pub struct Claude {
    pub id: String,
    pub file: PathBuf,
    code: PathBuf,
    count: u32,
    /// How many milliseconds after now the next lines say that they were written.
    pub later: u64,
}

impl Claude {
    /// A session that works in the repository `code`, with `bytes` of talk behind it.
    pub fn new(home: &Path, code: &Path, number: u64, bytes: usize) -> Result<Claude, Error> {
        let id = format!("5f0c2a9e-7b1d-4c3a-9e2f-{number:012}");
        let folder: String = text(code)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let folder = home.join(".claude/projects").join(folder);
        make_dir(&folder)?;
        let mut session = Claude {
            file: folder.join(format!("{id}.jsonl")),
            id,
            code: code.to_path_buf(),
            count: 0,
            later: 0,
        };
        let mut words = Words::new(number);
        let mut lines = session.said("user", &quote("Please begin."));
        while lines.len() < bytes {
            lines += &session.said("user", &quote(&words.text(200)));
            lines += &session.answered(&words.text(1800));
        }
        session.add(&lines)?;
        Ok(session)
    }

    /// The variables that the shell commands of this session have.
    pub fn markers(&self) -> [(&'static str, &str); 3] {
        [
            ("CLAUDECODE", "1"),
            ("CLAUDE_CODE_ENTRYPOINT", "cli"),
            ("CLAUDE_CODE_SESSION_ID", &self.id),
        ]
    }

    /// One more turn: a prompt and an answer.
    pub fn turn(&mut self) -> Result<(), Error> {
        let text = format!("Step {} is done.", self.count);
        let lines = self.said("user", &quote("Go on.")) + &self.answered(&text);
        self.add(&lines)
    }

    /// The edit of a file, by the edit tool. The file gets the content between the call and its result.
    pub fn edit(&mut self, file: &Path, content: &str) -> Result<(), Error> {
        let input = format!(
            r#"{{"file_path":{},"content":{}}}"#,
            quote(text(file)),
            quote(content)
        );
        let call = self.begin("Write", &input)?;
        write(file, content)?;
        self.end(&call, "File written.")
    }

    /// The start of a shell call. The time of a commit has to lie between its start and its end.
    pub fn begin_shell(&mut self, command: &str) -> Result<String, Error> {
        let input = format!(r#"{{"command":{},"description":"A step"}}"#, quote(command));
        self.begin("Bash", &input)
    }

    /// The end of a call with what it printed.
    pub fn end(&mut self, call: &str, printed: &str) -> Result<(), Error> {
        let result = format!(
            r#"[{{"tool_use_id":"{call}","type":"tool_result","content":{},"is_error":false}}]"#,
            quote(printed)
        );
        let line = self.said("user", &result);
        self.add(&line)
    }

    /// What an agent gives to its hook.
    pub fn input(&self, event: &str) -> String {
        format!(
            r#"{{"session_id":"{}","transcript_path":{},"cwd":{},"hook_event_name":"{event}","stop_hook_active":false}}"#,
            self.id,
            quote(text(&self.file)),
            quote(text(&self.code))
        )
    }

    fn begin(&mut self, tool: &str, input: &str) -> Result<String, Error> {
        let id = format!("call_{}", self.count);
        let part = format!(r#"{{"type":"tool_use","id":"{id}","name":"{tool}","input":{input}}}"#);
        let line = self.answer(&part);
        self.add(&line)?;
        Ok(id)
    }

    fn answered(&mut self, said: &str) -> String {
        self.answer(&format!(r#"{{"type":"text","text":{}}}"#, quote(said)))
    }

    fn answer(&mut self, part: &str) -> String {
        let message = format!(
            r#"{{"id":"m{}","type":"message","role":"assistant","model":"example-model-1","content":[{part}],"usage":{{"input_tokens":3,"output_tokens":5}}}}"#,
            self.count
        );
        self.line("assistant", &message)
    }

    fn said(&mut self, who: &str, content: &str) -> String {
        self.line(who, &format!(r#"{{"role":"{who}","content":{content}}}"#))
    }

    fn line(&mut self, kind: &str, message: &str) -> String {
        self.count += 1;
        format!(
            r#"{{"parentUuid":null,"isSidechain":false,"userType":"external","cwd":{},"sessionId":"{}","version":"2.1.35","entrypoint":"cli","type":"{kind}","message":{message},"uuid":"line_{}","timestamp":"{}"}}"#,
            quote(text(&self.code)),
            self.id,
            self.count,
            rfc3339(now_ms() + self.later)
        ) + "\n"
    }

    fn add(&self, lines: &str) -> Result<(), Error> {
        let file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(&self.file);
        let added = file.and_then(|mut file| file.write_all(lines.as_bytes()));
        added.map_err(|why| format!("cannot write {}: {why}", self.file.display()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_text_is_the_same_for_the_same_seed_and_has_only_letters_and_spaces() {
        let text = Words::new(7).text(10_000);
        assert_eq!(text, Words::new(7).text(10_000));
        assert_ne!(text, Words::new(8).text(10_000));
        assert!(text.len() >= 10_000 && text.len() < 10_016);
        assert!(text.chars().all(|c| c.is_ascii_lowercase() || c == ' '));
        let longest = text.split(' ').map(str::len).max();
        assert!(longest <= Some(8), "nothing that looks like a token");
    }

    #[test]
    fn a_generic_transcript_has_the_size_that_is_asked_for() {
        let text = generic("an-agent", "run-1", 1, 100_000);
        assert!(text.len() >= 100_000 && text.len() < 103_000);
        for line in text.lines() {
            assert!(e2e::Json::parse(line).is_ok(), "{line}");
        }
    }
}
