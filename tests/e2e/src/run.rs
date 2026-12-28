//! Running a program with a bound on its time, and what it gave back.

use std::io::{Read, Write};
use std::process::{Child, Command, Stdio};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use crate::Json;

/// No single command of a test may take longer. It is far beyond what any needs, also on a slow machine: a test
/// that reaches it found a program that hangs.
const LIMIT: Duration = Duration::from_secs(120);

/// What a finished program gave back.
#[derive(Debug)]
pub struct Run {
    /// The program and its arguments, for messages.
    pub command: String,
    /// The exit status, or none when a signal ended the program.
    pub status: Option<i32>,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
}

impl Run {
    /// Standard output as text.
    pub fn out(&self) -> String {
        String::from_utf8_lossy(&self.stdout).into_owned()
    }

    /// Standard error as text, without the sentence that the command waited for another one, such as the drain of a hook: how
    /// long that takes depends on what else the machine does.
    pub fn err(&self) -> String {
        const WAITS: &str = "gitregister: waiting for another gitregister command to finish, for at most 10 seconds at a time.\n";
        String::from_utf8_lossy(&self.stderr).replacen(WAITS, "", 1)
    }

    /// Both outputs, for a text that may stand in neither.
    pub fn all(&self) -> String {
        format!("{}{}", self.out(), self.err())
    }

    /// Checks the exit status, and that the program did not panic.
    #[track_caller]
    pub fn status(&self, expected: i32) -> &Run {
        self.assert_no_panic();
        assert_eq!(
            self.status,
            Some(expected),
            "the wrong exit status\n{}",
            self.describe()
        );
        self
    }

    /// Checks for status 0.
    #[track_caller]
    pub fn ok(&self) -> &Run {
        self.status(0)
    }

    /// Checks that the program refused with `status`, that it said why on standard error, and that it printed no
    /// result.
    #[track_caller]
    pub fn refused(&self, status: i32) -> &Run {
        self.status(status);
        assert!(
            !self.err().trim().is_empty(),
            "no message on standard error\n{}",
            self.describe()
        );
        assert!(
            self.stdout.is_empty(),
            "a refusal printed a result\n{}",
            self.describe()
        );
        self
    }

    /// Checks that one of the outputs holds `text`.
    #[track_caller]
    pub fn says(&self, text: &str) -> &Run {
        assert!(
            self.all().contains(text),
            "the output does not say {text:?}\n{}",
            self.describe()
        );
        self
    }

    /// Checks that neither output holds `text`.
    #[track_caller]
    pub fn hides(&self, text: &str) -> &Run {
        assert!(
            !self.all().contains(text),
            "the output says {text:?}\n{}",
            self.describe()
        );
        self
    }

    /// Checks that nothing in the outputs would steer a terminal or hide text in it (ARCHITECTURE §7.5, §7.6).
    #[track_caller]
    pub fn is_safe_for_a_terminal(&self) -> &Run {
        for c in self.all().chars() {
            let hidden = matches!(c, '\u{0}'..='\u{9}' | '\u{b}'..='\u{1f}' | '\u{7f}'..='\u{9f}' | '\u{ad}' | '\u{61c}'
                | '\u{180e}' | '\u{200b}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2060}'..='\u{2064}'
                | '\u{2066}'..='\u{2069}' | '\u{feff}' | '\u{fff9}'..='\u{fffb}' | '\u{e0000}'..='\u{e007f}');
            assert!(
                !hidden,
                "the output holds U+{:04X}\n{}",
                c as u32,
                self.describe()
            );
        }
        self
    }

    /// The one JSON document on standard output. Anything else there is an error.
    #[track_caller]
    pub fn json(&self) -> Json {
        match Json::parse(&self.out()) {
            Ok(value) => value,
            Err(why) => panic!(
                "standard output is not one JSON document: {why}\n{}",
                self.describe()
            ),
        }
    }

    /// Checks that the program did not end by a panic. The product aborts on one, so the status is a signal and
    /// standard error has the message of the standard library.
    #[track_caller]
    pub fn assert_no_panic(&self) -> &Run {
        let err = self.err();
        assert!(
            !err.contains("panicked at") && !err.contains("RUST_BACKTRACE"),
            "the program panicked\n{}",
            self.describe()
        );
        self
    }

    /// Everything about the run, for a message.
    pub fn describe(&self) -> String {
        let cut = |text: String| match text.char_indices().nth(3000) {
            Some((end, _)) => format!("{}… ({} bytes)", &text[..end], text.len()),
            None => text,
        };
        format!(
            "$ {}\nstatus: {:?}\nstdout: {}\nstderr: {}",
            self.command,
            self.status,
            cut(self.out()),
            cut(self.err())
        )
    }
}

/// A program that was started and not yet waited for.
pub struct Started {
    command: String,
    child: Child,
    out: Option<JoinHandle<Vec<u8>>>,
    err: Option<JoinHandle<Vec<u8>>>,
}

impl Started {
    /// Starts `command` with `input` as its standard input. The outputs are read all the time, so a program that
    /// prints much does not wait for the test.
    pub fn new(mut command: Command, input: &[u8]) -> Started {
        let name = shown(&command);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|why| panic!("cannot start {name}: {why}"));
        let mut stdin = child.stdin.take().expect("standard input is a pipe");
        let input = input.to_vec();
        // A program that does not read its input closes the pipe; that is its right.
        std::thread::spawn(move || drop(stdin.write_all(&input)));
        let out = child.stdout.take().map(read_all);
        let err = child.stderr.take().map(read_all);
        Started {
            command: name,
            child,
            out,
            err,
        }
    }

    /// Starts `command` with a standard output that nobody reads any more: the reading end is closed before the
    /// program starts, so its first write fails, whatever the timing.
    pub fn with_closed_stdout(mut command: Command) -> Started {
        let name = shown(&command);
        let (reader, writer) = std::io::pipe().expect("a pipe");
        drop(reader);
        let mut child = command
            .stdin(Stdio::null())
            .stdout(writer)
            .stderr(Stdio::piped())
            .spawn()
            .unwrap_or_else(|why| panic!("cannot start {name}: {why}"));
        let err = child.stderr.take().map(read_all);
        Started {
            command: name,
            child,
            out: None,
            err,
        }
    }

    /// The process ID, which is also the ID of the process group when the command asked for one of its own.
    pub fn id(&self) -> u32 {
        self.child.id()
    }

    /// Kills the program (`SIGKILL`). The programs that it started live on. A program that has ended is left.
    pub fn kill(&mut self) {
        // The one error is that the program has ended already.
        drop(self.child.kill());
    }

    /// True when the program has ended.
    pub fn has_ended(&mut self) -> bool {
        self.child
            .try_wait()
            .expect("the state of a child")
            .is_some()
    }

    /// Waits for the program and returns what it gave back.
    #[track_caller]
    pub fn wait(mut self) -> Run {
        let start = Instant::now();
        let status = loop {
            if let Some(status) = self.child.try_wait().expect("the state of a child") {
                break status;
            }
            if start.elapsed() > LIMIT {
                self.kill();
                panic!("{} did not end within {LIMIT:?}", self.command);
            }
            std::thread::sleep(Duration::from_millis(1));
        };
        let read = |handle: Option<JoinHandle<Vec<u8>>>| {
            handle
                .map(|h| h.join().expect("a reader"))
                .unwrap_or_default()
        };
        Run {
            status: status.code(),
            stdout: read(self.out.take()),
            stderr: read(self.err.take()),
            command: self.command,
        }
    }
}

fn read_all(mut from: impl Read + Send + 'static) -> JoinHandle<Vec<u8>> {
    std::thread::spawn(move || {
        let mut bytes = Vec::new();
        // Bytes that arrived before an error are still the output.
        drop(from.read_to_end(&mut bytes));
        bytes
    })
}

/// A command as a person would type it, with the directory that it runs in.
fn shown(command: &Command) -> String {
    let program = std::path::Path::new(command.get_program());
    let mut text = program
        .file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned();
    for arg in command.get_args() {
        text.push_str(&format!(" {:?}", arg.to_string_lossy()));
    }
    match command.get_current_dir() {
        Some(dir) => format!("{text}    (in {})", dir.display()),
        None => text,
    }
}
