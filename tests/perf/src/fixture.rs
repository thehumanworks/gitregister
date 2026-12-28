//! The reference fixture: repositories with a register, made by plain Git and by the commands of the product.

use std::fs::File;
use std::io::{BufWriter, Write};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::Instant;

use e2e::Json;

use crate::measure::{print, say};
use crate::place::{Error, Place, Programs, absolute, make_dir, output, read, write};
use crate::size::{AGENT, Kind, Size, key, session};
use crate::transcript::generic;

/// How often the two clones exchange what they have, each time with a merge.
const EXCHANGES: usize = 20;

/// The size of a transcript.
const TRANSCRIPT: usize = 1024 * 1024;

/// The file that says that a fixture is whole, and what is in it.
fn built(root: &Path) -> PathBuf {
    root.join("built")
}

/// What stands in the fixture `kind` below `dir`, or an error that says how to make it.
pub fn counts(dir: &Path, kind: Kind) -> Result<String, Error> {
    let file = built(&dir.join(kind.name()));
    if !file.is_file() {
        let name = kind.name();
        return Err(format!(
            "there is no fixture '{name}' in {}: make it with 'fixture {} --format {name}'",
            dir.display(),
            dir.display()
        ));
    }
    Ok(read(&file)?.trim().to_string())
}

/// Makes the fixture, or leaves it if it is there.
pub fn build(dir: &Path, kind: Kind, part: usize, programs: &Programs) -> Result<(), Error> {
    let root = dir.join(kind.name());
    if built(&root).is_file() {
        print(&format!(
            "{}: there already: {}",
            kind.name(),
            counts(dir, kind)?
        ));
        return Ok(());
    }
    if root.exists() {
        return Err(format!(
            "{} was begun and is not whole: remove it and try again",
            root.display()
        ));
    }
    let size = Size::of(kind, part);
    let mut clock = Clock::new(kind.name());
    make_dir(&root.join("home/.claude"))?;
    let code = Place::new(&root, "code", programs);
    let other = Place::new(&root, "other", programs);
    make_dir(&code.code)?;
    make_dir(&other.code)?;
    history(&code, kind.format(), &size)?;
    clock.done("the commits, by plain Git");
    let shared = root.join("shared.git");
    let at_root = Place {
        code: root.clone(),
        ..code.clone()
    };
    at_root.git(&["clone", "-q", "--bare", "code", "shared.git"])?;
    code.git(&["remote", "add", "origin", "../shared.git"])?;
    code.git(&["fetch", "-q", "origin"])?;
    match kind {
        Kind::Reference(_) => {
            at_root.git(&["clone", "-q", "shared.git", "other"])?;
            // Relative, so that a copy of the fixture shares with its own remote.
            other.git(&["remote", "set-url", "origin", "../shared.git"])?;
            for clone in [&code, &other] {
                clone.ask(&["init", "--no-agents"])?;
                clone.ask(&["share", "origin", "ledger"])?;
            }
            links(&code, &other, &size, &mut clock)?;
            transcripts(&code, &size)?;
            clock.done("the transcripts ('import')");
        }
        Kind::Absent => {
            // The clone without the commits takes the place of `code`, which is where the measurements look.
            other.git(&["init", "-q", "-b", "main", "."])?;
            other.git(&["commit", "-q", "--allow-empty", "-m", "Another history"])?;
            other.git(&["remote", "add", "origin", "../shared.git"])?;
            for clone in [&code, &other] {
                clone.ask(&["init", "--no-agents"])?;
            }
            code.ask(&["share", "origin", "ledger"])?;
            let ids = ids(&code)?;
            for first in (0..ids.len()).step_by(size.batch) {
                resolve(&code, &ids, first, &size)?;
            }
            clock.done("the links ('resolve --write')");
            code.ask(&["sync", "origin"])?;
            other.ask(&["fetch", "origin"])?;
            clock.done("the exchange ('sync', 'fetch')");
        }
    }
    let kept = if kind == Kind::Absent { &other } else { &code };
    kept.ask(&["repair"])?;
    kept.git(&["gc", "-q"])?;
    clock.done("the packing ('repair', 'git gc')");
    kept.ask(&["verify"])?;
    clock.done("the first 'verify'");
    let gone = if kind == Kind::Absent { &code } else { &other };
    remove(&gone.code)?;
    if kind == Kind::Absent {
        let moved = std::fs::rename(&other.code, &code.code);
        moved.map_err(|why| format!("cannot move {}: {why}", other.code.display()))?;
        remove(&shared)?;
    }
    let counts = described(&code, &size)?;
    write(&built(&root), format!("{counts}\n"))?;
    print(&format!("{}: {counts}", kind.name()));
    Ok(())
}

/// Says how long each step of the building took.
struct Clock {
    of: &'static str,
    since: Instant,
}

impl Clock {
    fn new(of: &'static str) -> Clock {
        Clock {
            of,
            since: Instant::now(),
        }
    }

    fn done(&mut self, what: &str) {
        let took = self.since.elapsed().as_secs_f64();
        say(&format!("{}: {took:.1} s for {what}", self.of));
        self.since = Instant::now();
    }
}

/// The commits, each with a file of its own and the names of its sessions in its message.
fn history(place: &Place, format: &str, size: &Size) -> Result<(), Error> {
    let file = place.root.join("stream");
    let failed = |why: std::io::Error| format!("cannot write {}: {why}", file.display());
    let mut stream = BufWriter::new(File::create(&file).map_err(failed)?);
    for commit in 0..size.commits {
        let mut message = format!("Change {commit}\n\n");
        for number in size.sessions_of(commit) {
            message += &format!("Agent-Session: {}\n", key(number));
        }
        let at = 1_767_571_200 + commit * 60;
        let content = format!("The text of change {commit}.\n").repeat(20);
        let from = match commit {
            0 => String::new(),
            _ => format!("from :{commit}\n"),
        };
        // The files of ten thousand commits lie in a hundred directories.
        let path = format!("part-{:03}/file-{:05}.txt", commit % 100, commit % 10_000);
        write!(
            stream,
            "commit refs/heads/main\nmark :{}\ncommitter Ada Example <ada@example.com> {at} +0000\ndata {}\n{message}\n{from}M 100644 inline {path}\ndata {}\n{content}\n",
            commit + 1,
            message.len(),
            content.len(),
        )
        .map_err(failed)?;
    }
    stream.flush().map_err(failed)?;
    drop(stream);
    place.git(&[
        "init",
        "-q",
        "-b",
        "main",
        &format!("--object-format={format}"),
        ".",
    ])?;
    place.git_with(&["fast-import", "--quiet"], &file)?;
    place.git(&["reset", "-q", "--hard"])?;
    std::fs::remove_file(&file).map_err(|why| why.to_string())
}

/// The commits of `main`, the oldest first.
pub fn ids(place: &Place) -> Result<Vec<String>, Error> {
    let listed = place.git(&["rev-list", "--reverse", "main"])?;
    Ok(listed.lines().map(String::from).collect())
}

/// Records the sessions that the messages of some commits name, as one commit of the ledger: of those from the number
/// `first`, as many as a batch has.
fn resolve(place: &Place, ids: &[String], first: usize, size: &Size) -> Result<(), Error> {
    let last = (first + size.batch).min(ids.len()) - 1;
    let mut args = vec!["resolve", "--write"];
    // A range, because the program starts Git twice for each commit that is named by itself.
    let range = match first {
        0 => {
            args.push(&ids[0]);
            format!("{}..{}", ids[0], ids[last])
        }
        _ => format!("{}..{}", ids[first - 1], ids[last]),
    };
    args.push(&range);
    place.ask(&args).map(drop)
}

/// The links: two clones record them in turns, and exchange them now and then.
fn links(code: &Place, other: &Place, size: &Size, clock: &mut Clock) -> Result<(), Error> {
    let ids = ids(code)?;
    let batches: Vec<_> = (0..ids.len()).step_by(size.batch).collect();
    let (mut recording, mut exchanging) = (0.0, 0.0);
    for turn in batches.chunks(batches.len().div_ceil(EXCHANGES).max(2)) {
        let start = Instant::now();
        for (number, first) in turn.iter().enumerate() {
            resolve(
                if number % 2 == 0 { code } else { other },
                &ids,
                *first,
                size,
            )?;
        }
        recording += start.elapsed().as_secs_f64();
        let start = Instant::now();
        for clone in [code, other] {
            clone.ask(&["sync", "origin"])?;
        }
        exchanging += start.elapsed().as_secs_f64();
    }
    code.ask(&["sync", "origin"])?;
    clock.done(&format!(
        "the links: {recording:.0} s in {} runs of 'resolve --write', and {exchanging:.0} s in the runs of 'sync'",
        batches.len()
    ));
    Ok(())
}

fn transcripts(code: &Place, size: &Size) -> Result<(), Error> {
    let file = code.root.join("transcript.jsonl");
    for transcript in 0..size.transcripts {
        let number = size.session_with(transcript);
        write(
            &file,
            generic(AGENT, &session(number), number as u64 + 1, TRANSCRIPT),
        )?;
        code.ask(&["import", e2e::text(&file)])?;
    }
    std::fs::remove_file(&file).map_err(|why| why.to_string())
}

/// What the product and Git say is there. An error if it is not what was asked for.
fn described(code: &Place, size: &Size) -> Result<String, Error> {
    let status = code.ask(&["status", "--json"])?;
    let status = Json::parse(&status)?;
    let recorded = status.at("recorded");
    let store = format!("--git-dir={}", code.register("store.git").display());
    let count = |more: &[&str]| -> Result<String, Error> {
        let args = [
            &[&store, "rev-list", "--count"],
            more,
            &["refs/register/ledger"],
        ]
        .concat();
        Ok(code.git(&args)?.trim().to_string())
    };
    // `status` counts a large register by the names of its records, and then calls the numbers by other names.
    let number = |by_name: &str, opened: &str| {
        let found = recorded.get(by_name).or(recorded.get(opened));
        found.map_or(0, Json::number)
    };
    let links = number("linkRecords", "links");
    let sessions = number("sessionsWithContentHere", "sessions");
    if (links, sessions) != (size.links() as u64, size.transcripts as u64) {
        return Err(format!(
            "the register is not as it was planned ({size:?}): {recorded:?}"
        ));
    }
    Ok(format!(
        "{} commits; {links} links of {} sessions; {sessions} transcripts; {} ledger commits, {} of them merges",
        code.git(&["rev-list", "--count", "main"])?.trim(),
        size.sessions,
        count(&[])?,
        count(&["--merges"])?,
    ))
}

/// Removes a directory of the fixture.
pub fn remove(dir: &Path) -> Result<(), Error> {
    let removed = std::fs::remove_dir_all(dir);
    removed.map_err(|why| format!("cannot remove {}: {why}", dir.display()))
}

/// The copy of a fixture that a command measures in, so that the fixture stays as it is. It is removed at the end.
pub struct Copy {
    pub place: Place,
}

impl Copy {
    pub fn new(dir: &Path, kind: Kind, programs: &Programs) -> Result<Copy, Error> {
        counts(dir, kind)?;
        // `cp` would copy a link to a fixture as a link, and the measurements would change the fixture.
        let from = absolute(&dir.join(kind.name()))?;
        let root = dir.join(format!("copy-{}-{}", kind.name(), std::process::id()));
        let mut command = Command::new("cp");
        command.args(["-R", "-p"]).arg(&from).arg(&root);
        let copy = Copy {
            place: Place::new(&root, "code", programs),
        };
        output(command)?;
        let place = &copy.place;
        // The hooks name the program that made the fixture, which can be another one than is to be measured.
        remove(&place.code.join(".git/hooks"))?;
        place.git(&["update-index", "-q", "--refresh"])?;
        place.ask(&["init"])?;
        Ok(copy)
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        // A drain can still be at work here.
        let _ = self.place.settle();
        if let Err(why) = remove(&self.place.root) {
            say(&why);
        }
    }
}
