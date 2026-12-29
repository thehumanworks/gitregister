//! A simulated agent: its session file, the hook commands that `init` put into its settings, and the variables that
//! its shell commands carry.
//!
//! The file has the shape of FORMATS §5.3 (Claude Code) or §5.4 (Codex) and grows as a real one does, with the times
//! of the clock, because the link decision compares them with the time of a commit (ARCHITECTURE §5.2). The hooks are
//! not imitated: each event runs the commands that stand in the agent's own settings file, as `sh -c`, with the JSON
//! of `docs/research/agent-hooks.md` on standard input. Every word in a transcript is invented.

use std::io::Write;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use crate::json::quote;
use crate::{Env, Json, Repo, Run, Sandbox, Started};

/// Which program is simulated.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Program {
    ClaudeCode,
    Codex,
}

impl Program {
    /// The provider of its sessions.
    pub fn provider(self) -> &'static str {
        match self {
            Program::ClaudeCode => "claude-code",
            Program::Codex => "codex",
        }
    }

    /// The settings file that `init` puts the hooks into (ARCHITECTURE §5.9), below the home directory.
    pub fn settings(self) -> &'static str {
        match self {
            Program::ClaudeCode => ".claude/settings.json",
            Program::Codex => ".codex/hooks.json",
        }
    }
}

/// The options with which Git runs no hook: a commit of which the register hears nothing.
pub const NO_HOOKS: [&str; 2] = ["-c", "core.hooksPath=/dev/null"];

/// A shell call that runs: it has a start, and no end yet.
#[must_use]
pub struct Call {
    id: String,
    command: String,
    cwd: PathBuf,
    start: u64,
}

/// One session of an agent.
pub struct Agent {
    pub program: Program,
    /// The session's native ID.
    pub native: String,
    /// The session's file.
    pub transcript: PathBuf,
    /// The directory that the agent was started in.
    pub cwd: PathBuf,
    env: Env,
    /// The ID of the sub-agent, and the session that started it.
    sub: Option<(String, String)>,
    count: u32,
    /// The time that this session takes for now, or none for the time of the clock.
    clock: Option<u64>,
}

/// Milliseconds since 1970.
pub fn now_ms() -> u64 {
    let since = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("a clock after 1970");
    u64::try_from(since.as_millis()).expect("a time in this age")
}

/// Waits until the clock shows a later second: records and commits take whole seconds, so two things that a test has
/// to tell apart must not happen in one.
pub fn next_second() {
    let second = now_ms() / 1000;
    while now_ms() / 1000 == second {
        std::thread::sleep(Duration::from_millis(5));
    }
}

/// Asks again until there is an answer, at most for two minutes: the machine may be busy, and what is waited for
/// happens in the background. `describe` says what is there when the time is over.
#[track_caller]
pub fn eventually<T>(
    what: &str,
    mut ask: impl FnMut() -> Option<T>,
    describe: impl Fn() -> String,
) -> T {
    let start = Instant::now();
    loop {
        if let Some(answer) = ask() {
            return answer;
        }
        assert!(
            start.elapsed() < Duration::from_secs(120),
            "it never came to this: {what}\n{}",
            describe()
        );
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// Year, month and day of a time in seconds since 1970 (UTC).
fn day(seconds: u64) -> (u64, u64, u64) {
    let mut days = seconds / 86_400;
    let leap = |year: u64| {
        (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400)
    };
    let mut year = 1970;
    while days >= 365 + u64::from(leap(year)) {
        days -= 365 + u64::from(leap(year));
        year += 1;
    }
    let february = 28 + u64::from(leap(year));
    let mut month = 1;
    for length in [31, february, 31, 30, 31, 30, 31, 31, 30, 31, 30, 31] {
        if days < length {
            break;
        }
        days -= length;
        month += 1;
    }
    (year, month, days + 1)
}

/// A time as the agents write it: `2026-12-24T01:02:03.456Z`.
pub fn rfc3339(ms: u64) -> String {
    let (year, month, date) = day(ms / 1000);
    let second = ms / 1000 % 86_400;
    format!(
        "{year:04}-{month:02}-{date:02}T{:02}:{:02}:{:02}.{:03}Z",
        second / 3600,
        second / 60 % 60,
        second % 60,
        ms % 1000
    )
}

impl Agent {
    /// A session of Claude Code that was started in `cwd`; `n` tells the sessions of one test apart. Its file lies
    /// where Claude Code puts it, and does not exist before the first entry.
    pub fn claude(sandbox: &Sandbox, cwd: &Path, n: u32) -> Agent {
        let native = format!("5f0c2a9e-7b1d-4c3a-9e2f-{n:012}");
        let project: String = crate::text(cwd)
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '-' })
            .collect();
        let transcript = sandbox
            .path("home/.claude/projects")
            .join(project)
            .join(format!("{native}.jsonl"));
        Agent {
            program: Program::ClaudeCode,
            native,
            transcript,
            cwd: cwd.to_path_buf(),
            env: sandbox.env.clone(),
            sub: None,
            count: 0,
            clock: None,
        }
    }

    /// A session of Codex. Its thread ID is a UUID of version 7, which states the time, and its file lies in the
    /// directory of that day.
    pub fn codex(sandbox: &Sandbox, cwd: &Path, n: u32) -> Agent {
        Agent::codex_from(sandbox, cwd, n, now_ms())
    }

    /// A session of `program` that began at `seconds`, for one that is older than the register. Its clock stands there
    /// until [`Agent::at`] sets it to a later time.
    pub fn past(sandbox: &Sandbox, program: Program, cwd: &Path, n: u32, seconds: u64) -> Agent {
        let mut agent = match program {
            Program::ClaudeCode => Agent::claude(sandbox, cwd, n),
            Program::Codex => Agent::codex_from(sandbox, cwd, n, seconds * 1000),
        };
        agent.at(seconds);
        agent
    }

    /// Sets the clock of this session: what it does next happens at `seconds`.
    pub fn at(&mut self, seconds: u64) {
        self.clock = Some(seconds * 1000);
    }

    /// The time for this session in milliseconds.
    fn now(&self) -> u64 {
        self.clock.unwrap_or_else(now_ms)
    }

    /// Sets when the session's file was last changed: by the last entry of a session that is over.
    pub fn set_modified(&self, seconds: u64) {
        let time = UNIX_EPOCH + Duration::from_secs(seconds);
        let file = std::fs::File::options()
            .append(true)
            .open(&self.transcript)
            .expect("the session's file");
        file.set_modified(time).expect("a time can be set");
    }

    fn codex_from(sandbox: &Sandbox, cwd: &Path, n: u32, at: u64) -> Agent {
        let native = format!("{:08x}-{:04x}-7a3b-8c1d-{n:012}", at >> 16, at & 0xffff);
        let (year, month, date) = day(at / 1000);
        let time = rfc3339(at)[..19].replace(':', "-");
        let transcript = sandbox.path(&format!(
            "home/.codex/sessions/{year:04}/{month:02}/{date:02}/rollout-{time}-{native}.jsonl"
        ));
        let mut agent = Agent {
            program: Program::Codex,
            native: native.clone(),
            transcript,
            cwd: cwd.to_path_buf(),
            env: sandbox.env.clone(),
            sub: None,
            count: 0,
            clock: None,
        };
        agent.line(&format!(
            r#"{{"timestamp":"{0}","type":"session_meta","payload":{{"id":"{native}","timestamp":"{0}","cwd":{1},"originator":"codex_cli_rs","cli_version":"0.160.0","source":"cli"}}}}"#,
            rfc3339(at),
            quote(crate::text(cwd))
        ));
        agent.line(&format!(
            r#"{{"timestamp":"{}","type":"turn_context","payload":{{"cwd":{},"model":"example-model-2"}}}}"#,
            rfc3339(at),
            quote(crate::text(cwd))
        ));
        agent
    }

    /// A session of `program`.
    pub fn new(sandbox: &Sandbox, program: Program, cwd: &Path, n: u32) -> Agent {
        match program {
            Program::ClaudeCode => Agent::claude(sandbox, cwd, n),
            Program::Codex => Agent::codex(sandbox, cwd, n),
        }
    }

    /// A sub-agent that this session of Claude Code starts. Its file lies in `subagents/` (FORMATS §5.3).
    pub fn sub_agent(&self, id: &str) -> Agent {
        assert_eq!(self.program, Program::ClaudeCode);
        Agent {
            program: self.program,
            native: format!("{}.{id}", self.native),
            transcript: self
                .transcript
                .with_extension("")
                .join("subagents")
                .join(format!("agent-{id}.jsonl")),
            cwd: self.cwd.clone(),
            env: self.env.clone(),
            sub: Some((id.to_string(), self.native.clone())),
            count: 0,
            clock: self.clock,
        }
    }

    /// The session's key.
    pub fn key(&self) -> String {
        format!("{}:{}", self.program.provider(), self.native)
    }

    /// The variables that the shell commands of this session carry (DECISIONS D33). A sub-agent's commands name the
    /// session that started it.
    pub fn variables(&self) -> Vec<(&'static str, String)> {
        let named = self
            .sub
            .as_ref()
            .map_or(&self.native, |(_, parent)| parent)
            .clone();
        match self.program {
            Program::ClaudeCode => vec![
                ("CLAUDECODE", "1".to_string()),
                ("CLAUDE_CODE_ENTRYPOINT", "cli".to_string()),
                ("CLAUDE_CODE_SESSION_ID", named),
            ],
            Program::Codex => vec![("CODEX_THREAD_ID", named)],
        }
    }

    // ---- the session's file ----

    fn line(&mut self, line: &str) {
        let dir = self.transcript.parent().expect("a parent");
        std::fs::create_dir_all(dir).expect("the agent's directory");
        let mut file = std::fs::File::options()
            .create(true)
            .append(true)
            .open(&self.transcript)
            .expect("the session's file");
        file.write_all(format!("{line}\n").as_bytes())
            .expect("a line can be written");
    }

    fn next_id(&mut self, kind: &str) -> String {
        self.count += 1;
        format!("{kind}_{:04}", self.count)
    }

    /// A line of Claude Code with what stands on every one of them.
    fn claude_line(&mut self, kind: &str, at: u64, cwd: &Path, members: &str) {
        let uuid = self.next_id("line");
        let (session, sub) = match &self.sub {
            Some((id, parent)) => (
                parent.clone(),
                format!(r#""isSidechain":true,"agentId":"{id}""#),
            ),
            None => (self.native.clone(), r#""isSidechain":false"#.to_string()),
        };
        self.line(&format!(
            r#"{{"parentUuid":null,{sub},"userType":"external","cwd":{},"sessionId":"{session}","version":"2.1.35","entrypoint":"cli","type":"{kind}",{members},"uuid":"{uuid}","timestamp":"{}"}}"#,
            quote(crate::text(cwd)),
            rfc3339(at)
        ));
    }

    /// An event of Codex that says that an item is complete.
    fn codex_item(&mut self, start: u64, end: u64, item: &str) {
        self.line(&format!(
            r#"{{"timestamp":"{}","type":"event_msg","payload":{{"type":"item_completed","started_at_ms":{start},"completed_at_ms":{end},"item":{item}}}}}"#,
            rfc3339(end)
        ));
    }

    /// Something a person typed.
    pub fn prompt(&mut self, text: &str) {
        self.said("user", text);
    }

    /// An answer of the agent.
    pub fn response(&mut self, text: &str) {
        self.said("assistant", text);
    }

    fn said(&mut self, who: &str, text: &str) {
        let (now, cwd, id) = (self.now(), self.cwd.clone(), self.next_id("said"));
        match (self.program, who) {
            (Program::ClaudeCode, "user") => self.claude_line(
                who,
                now,
                &cwd,
                &format!(
                    r#""message":{{"role":"user","content":{}}}"#,
                    quote(text)
                ),
            ),
            (Program::ClaudeCode, _) => self.claude_line(
                who,
                now,
                &cwd,
                &format!(
                    r#""message":{{"id":"{id}","type":"message","role":"assistant","model":"example-model-1","content":[{{"type":"text","text":{}}}],"usage":{{"input_tokens":3,"output_tokens":5}}}}"#,
                    quote(text)
                ),
            ),
            (Program::Codex, _) => {
                let (kind, part) = if who == "user" {
                    ("UserMessage", "text")
                } else {
                    ("AgentMessage", "Text")
                };
                self.codex_item(
                    now,
                    now,
                    &format!(
                        r#"{{"type":"{kind}","id":"{id}","content":[{{"type":"{part}","text":{}}}]}}"#,
                        quote(text)
                    ),
                );
            }
        }
    }

    /// Writes `content` to a file of a working tree with the edit tool, so that the file and the transcript agree.
    pub fn edit(&mut self, path: &Path, content: &str) {
        let (start, id, cwd) = (self.now(), self.next_id("edit"), self.cwd.clone());
        std::fs::create_dir_all(path.parent().expect("a parent")).expect("a directory");
        let name = quote(crate::text(path));
        match self.program {
            Program::ClaudeCode => {
                self.claude_line(
                    "assistant",
                    start,
                    &cwd,
                    &format!(
                        r#""message":{{"id":"m{id}","type":"message","role":"assistant","model":"example-model-1","content":[{{"type":"tool_use","id":"{id}","name":"Write","input":{{"file_path":{name},"content":{}}}}}],"usage":{{"input_tokens":3,"output_tokens":5}}}}"#,
                        quote(content)
                    ),
                );
                std::fs::write(path, content).expect("a file can be written");
                self.claude_line(
                    "user",
                    self.now(),
                    &cwd,
                    &format!(
                        r#""message":{{"role":"user","content":[{{"tool_use_id":"{id}","type":"tool_result","content":"File written."}}]}},"toolUseResult":{{"type":"update","filePath":{name}}}"#
                    ),
                );
            }
            Program::Codex => {
                std::fs::write(path, content).expect("a file can be written");
                self.codex_item(
                    start,
                    self.now(),
                    &format!(
                        r#"{{"type":"FileChange","id":"{id}","status":"completed","changes":{{{name}:{{"type":"update","unified_diff":"","move_path":null}}}},"stdout":"Done.","stderr":""}}"#
                    ),
                );
            }
        }
    }

    /// Starts a shell call in `cwd`. Claude Code writes the call at once, Codex only when it is over.
    pub fn open_call(&mut self, cwd: &Path, command: &str) -> Call {
        let call = Call {
            id: self.next_id("call"),
            command: command.to_string(),
            cwd: cwd.to_path_buf(),
            start: self.now(),
        };
        if self.program == Program::ClaudeCode {
            self.claude_line(
                "assistant",
                call.start,
                cwd,
                &format!(
                    r#""message":{{"id":"m{0}","type":"message","role":"assistant","model":"example-model-1","content":[{{"type":"tool_use","id":"{0}","name":"Bash","input":{{"command":{1},"description":"A step"}}}}],"usage":{{"input_tokens":3,"output_tokens":5}}}}"#,
                    call.id,
                    quote(command)
                ),
            );
        }
        call
    }

    /// Ends a shell call with what it printed.
    pub fn close_call(&mut self, call: Call, output: &str) {
        let end = self.now();
        match self.program {
            Program::ClaudeCode => self.claude_line(
                "user",
                end,
                &call.cwd,
                &format!(
                    r#""message":{{"role":"user","content":[{{"tool_use_id":"{0}","type":"tool_result","content":{1},"is_error":false}}]}},"toolUseResult":{{"stdout":{1},"stderr":"","interrupted":false}}"#,
                    call.id,
                    quote(output)
                ),
            ),
            Program::Codex => self.codex_item(
                call.start,
                end,
                &format!(
                    r#"{{"type":"CommandExecution","id":"{}","command":["bash","-lc",{}],"cwd":{},"status":"completed","exit_code":0,"aggregated_output":{}}}"#,
                    call.id,
                    quote(&call.command),
                    quote(&format!("file://{}", crate::text(&call.cwd))),
                    quote(output)
                ),
            ),
        }
    }

    /// Commits what is staged in `repo` as the agent does it: with its shell tool, whose command carries its marker,
    /// and whose output is what Git printed. Returns the commit's ID.
    #[track_caller]
    pub fn commit(&mut self, repo: &Repo, message: &str) -> String {
        self.git(repo, &["commit", "-m", message]);
        repo.head()
    }

    /// Runs Git in `repo` with the session's shell tool. Git must succeed.
    #[track_caller]
    pub fn git(&mut self, repo: &Repo, args: &[&str]) {
        self.git_with(repo, &[], args);
    }

    /// [`Agent::git`] where no hook of Git runs, so that nobody tells the register.
    #[track_caller]
    pub fn git_unseen(&mut self, repo: &Repo, args: &[&str]) {
        self.git_with(repo, &NO_HOOKS, args);
    }

    #[track_caller]
    fn git_with(&mut self, repo: &Repo, options: &[&str], args: &[&str]) {
        let words: Vec<String> = args
            .iter()
            .map(|word| match word.contains(' ') {
                true => format!("'{word}'"),
                false => word.to_string(),
            })
            .collect();
        let call = self.open_call(&repo.dir, &format!("git {}", words.join(" ")));
        let mut variables = self.variables();
        // With a clock of its own, the call takes two seconds and a commit is made in the middle.
        if let Some(start) = self.clock.map(|clock| clock / 1000) {
            for name in ["GIT_AUTHOR_DATE", "GIT_COMMITTER_DATE"] {
                variables.push((name, format!("{} +0000", start + 1)));
            }
            self.at(start + 2);
        }
        let run = repo.git_as(&variables, &[options, args].concat());
        run.ok();
        self.close_call(call, &run.out());
    }

    // ---- the hooks ----

    /// The settings file of the program in the scratch home.
    pub fn settings_file(&self) -> PathBuf {
        self.env.home().join(self.program.settings())
    }

    /// Runs what the agent's settings file has for `event`, as the agent does. Every handler must end with status 0
    /// and print nothing (`docs/research/agent-hooks.md`, "What this means", point 4).
    #[track_caller]
    pub fn event(&self, event: &str) {
        let settings = self.settings_file();
        let commands = hook_commands(&settings, event);
        assert!(
            !commands.is_empty(),
            "{} has no hook for {event}",
            settings.display()
        );
        for command in commands {
            let run = self.run_hook(&command, event);
            run.ok();
            assert_eq!(run.all(), "", "an agent's hook printed\n{}", run.describe());
        }
    }

    /// Runs one handler of a hook with the input that the agent gives for `event`.
    #[track_caller]
    pub fn run_hook(&self, command: &str, event: &str) -> Run {
        self.run_hook_with(command, self.hook_input(event).as_bytes())
    }

    /// Runs one handler of a hook with any input.
    #[track_caller]
    pub fn run_hook_with(&self, command: &str, input: &[u8]) -> Run {
        let mut shell = self.env.command("sh", &self.cwd);
        shell.args(["-c", command]);
        if self.program == Program::ClaudeCode {
            shell.envs(self.variables());
        }
        Started::new(shell, input).wait()
    }

    fn hook_input(&self, event: &str) -> String {
        let more = match event {
            "SessionStart" => r#","source":"startup""#.to_string(),
            "SessionEnd" => r#","reason":"other""#.to_string(),
            "SubagentStop" => {
                let (id, _) = self.sub.as_ref().expect("the hook of a sub-agent");
                format!(
                    r#","stop_hook_active":false,"agent_id":"{id}","agent_type":"general-purpose","agent_transcript_path":{}"#,
                    quote(crate::text(&self.transcript))
                )
            }
            _ => r#","stop_hook_active":false"#.to_string(),
        };
        let model = match self.program {
            Program::ClaudeCode => "",
            Program::Codex => r#","model":"example-model-2""#,
        };
        // The hook of a sub-agent names the session that started it and that session's file.
        let (session, file) = match &self.sub {
            None => (&self.native, self.transcript.clone()),
            Some((_, parent)) => {
                let dir = self.transcript.parent().and_then(Path::parent);
                let dir = dir.expect("the session's directory");
                (parent, dir.with_extension("jsonl"))
            }
        };
        format!(
            r#"{{"session_id":"{session}","transcript_path":{},"cwd":{},"hook_event_name":"{event}"{model}{more}}}"#,
            quote(crate::text(&file)),
            quote(crate::text(&self.cwd))
        )
    }

    /// The agent answers and stops, and the session ends: the agent is done and closed.
    #[track_caller]
    pub fn end(&mut self) {
        self.response("Done.");
        self.event("Stop");
        self.event("SessionEnd");
    }
}

/// The commands that a settings file has for an event, in their order. None when the file is not there.
pub fn hook_commands(settings: &Path, event: &str) -> Vec<String> {
    let Ok(text) = std::fs::read_to_string(settings) else {
        return Vec::new();
    };
    let document = Json::parse(&text).unwrap_or_else(|why| panic!("{}: {why}", settings.display()));
    let groups = document.get("hooks").and_then(|hooks| hooks.get(event));
    groups
        .map_or(&[][..], Json::items)
        .iter()
        .flat_map(|group| group.at("hooks").items())
        .map(|handler| handler.at("command").text().to_string())
        .collect()
}
