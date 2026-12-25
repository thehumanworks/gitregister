//! Laws of the readers over any output, and over output that is nearly right.

use std::cell::Cell;

use register_core::sync::transport::{
    Answer, Ask, At, Change, Command, Ending, HookName, Offer, RemoteRef, Seen, Settings, What,
    ending, is_taken, read_push,
};

use super::{LEDGER, commit, remote, session};
use crate::support::{Rng, check};

const CASES: u64 = 3_000;
const MAX_SIZE: usize = 40;

/// Pieces of all the outputs and configurations, right and wrong.
const PIECES: [&[u8]; 44] = [
    b"\t",
    b"\t",
    b"\t",
    b"\n",
    b"\n",
    b"\0",
    b"\0",
    b":",
    b" ",
    b"*",
    b"+",
    b"-",
    b"=",
    b"!",
    b"^{}",
    b"\xff",
    b"\r",
    b"To ",
    b"To x\n",
    b"Done\n",
    b"refs/",
    b"refs/heads/",
    b"refs/tags/v",
    b"refs/register/",
    b"refs/register/ledger",
    b"refs/register/ledger",
    b"ref: ",
    b"aaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaaa",
    b"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    b"bbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbbb",
    b"remote.origin.url\n",
    b"remote.origin.pushurl\n",
    b"remote.origin.fetch\n",
    b"remote.origin.mirror",
    b"remote.origin.vcs\n",
    b"ext::",
    b"/x",
    b"url./y/.insteadof\n",
    b"url.",
    b".pushinsteadof\n",
    b"hook.",
    b".command\n",
    b".",
    b"[ok]",
];

fn output(rng: &mut Rng, size: usize) -> Vec<u8> {
    (0..size)
        .flat_map(|_| *rng.pick(&PIECES))
        .copied()
        .collect()
}

/// The changes that the reports are about: the ledger goes from `a` to `b`, and a session is new.
fn asked() -> [Change; 2] {
    let session = Change::write(session('7'), commit('b'), None);
    [super::ledger(Some('a'), 'b'), session]
}

/// A listing with the ledger, a report whose lines about the ledger mostly say yes, or pieces: each about as often. In
/// between the lines of the first two are others, right and wrong.
fn answer(rng: &mut Rng, size: usize) -> Vec<u8> {
    let kind = rng.below(5);
    if kind == 4 {
        return output(rng, size);
    }
    let id = |rng: &mut Rng| rng.pick(&["a", "b", "c"]).repeat(40);
    let session = session('7').as_str().to_string();
    let mut lines = Vec::new();
    for _ in 0..rng.below(1 + size.min(6)) {
        let id = id(rng);
        lines.push(match (kind < 2, rng.below(4)) {
            (true, 0) => format!("{id}\trefs/heads/x"),
            (true, 1) => format!("{id}\trefs/tags/v^{{}}"),
            (true, 2) => format!("{id}\t{session}"),
            (true, _) => format!("{id}\trefs/heads/{LEDGER}"),
            (false, 0) => format!("!\t{id}^0:{session}\t[rejected] (x)"),
            (false, 1) => "Done\nTo y".to_string(),
            (false, 2) => format!("*\t{id}^0:refs/heads/{LEDGER}\t[new branch]"),
            (false, _) => format!("*\t{id}^0:{session}\t[new reference]"),
        });
    }
    if kind < 2 {
        let id = id(rng);
        lines.insert(rng.below(lines.len() + 1), format!("{id}\t{LEDGER}"));
    } else {
        lines.insert(0, "To x".to_string());
        // One in ten does not fit the change that is asked for, by its flag or by its source.
        let mut flag = *rng.pick(&[" ", "+", "="]);
        let mut source = format!("{}^0", "b".repeat(40));
        match rng.below(20) {
            0 => flag = *rng.pick(&["-", "*"]),
            1 => source = rng.pick(&["", "(delete)", "aaaa^0"]).to_string(),
            _ => {}
        }
        lines.push(format!("{flag}\t{source}:{LEDGER}\t[x]"));
        // Half of them say it for each URL.
        if rng.below(2) == 0 {
            lines.retain(|line| !line.contains("To y"));
        }
    }
    let text: Vec<String> = lines.iter().map(|line| format!("{line}\n")).collect();
    text.concat().into_bytes()
}

/// Runs `holds` over answers, and fails when fewer than a third of them are a listing with the ledger, or fewer than a third
/// a report that says yes about it: then the law was not looked at where it matters.
fn check_answers(holds: impl Fn(&[u8]) -> bool) {
    let (listings, yes) = (Cell::new(0u64), Cell::new(0u64));
    check(CASES, MAX_SIZE, answer, |output| {
        let ledger = RemoteRef::ledger();
        let seen = Seen::read(output, &everything());
        listings.set(listings.get() + u64::from(seen.at(&ledger).is_some()));
        let says_yes = |at: &At| matches!(at.refs.get(&ledger), Some(Answer::Taken(_)));
        yes.set(yes.get() + u64::from(read_push(output, &asked(), &[]).iter().any(says_yes)));
        holds(output)
    });
    let (listings, yes) = (listings.get(), yes.get());
    assert!(
        listings * 3 >= CASES && yes * 3 >= CASES,
        "of {CASES} answers {listings} list the ledger and {yes} say yes about it"
    );
}

fn everything() -> [Ask; 3] {
    [Ask::Ref(RemoteRef::ledger()), Ask::Sessions, Ask::Heads]
}

/// The lines that end.
fn whole(output: &[u8]) -> Vec<&[u8]> {
    let mut lines: Vec<&[u8]> = output.split(|byte| *byte == b'\n').collect();
    lines.pop();
    lines
}

// REQ-NFR-008: no input makes a reader panic, and what it finds is in a whole line of its own.
#[test]
fn what_is_found_stands_in_a_whole_line() {
    check_answers(|output| {
        let lines = whole(output);
        let seen = Seen::read(output, &everything());
        // The other way round: a line about the ledger is found.
        let is_there = ["a", "b", "c"].iter().any(|digit| {
            let line = format!("{}\t{LEDGER}", digit.repeat(40));
            lines.contains(&line.as_bytes())
        });
        let is_found = seen.at(&RemoteRef::ledger()).is_some() == is_there;
        let is_listed = seen.refs().iter().all(|(name, id)| {
            let line = format!("{}\t{}", id.as_str(), name.as_str());
            lines.contains(&line.as_bytes())
        });
        let heads = seen.heads().iter().all(|id| {
            let start = |place: &str| format!("{}\t{place}", id.as_str()).into_bytes();
            let (branch, tag) = (start("refs/heads/"), start("refs/tags/"));
            lines
                .iter()
                .any(|line| line.starts_with(&branch) || line.starts_with(&tag))
        });
        let read = read_push(output, &asked(), &[]);
        let urls = lines.iter().filter(|line| line.starts_with(b"To "));
        let is_reported = read.iter().flat_map(|at| &at.refs).all(|(name, answer)| {
            let to = format!(":{}\t", name.as_str()).into_bytes();
            // Both changes are to `b`.
            let source = format!("{}^0", "b".repeat(40)).into_bytes();
            let starts = [&b" \t"[..], b"*\t", b"+\t", b"=\t"].map(|flag| [flag, &source].concat());
            lines.iter().any(|line| {
                let is_yes = starts.iter().any(|start| line.starts_with(start));
                line.windows(to.len()).any(|part| part == to)
                    && (is_yes || !matches!(answer, Answer::Taken(_)))
            })
        });
        is_found && is_listed && heads && read.len() == urls.count() && is_reported
    });
}

// REQ-NFR-008
#[test]
fn no_configuration_makes_the_reader_panic() {
    check(CASES, MAX_SIZE, output, |output| {
        let settings = Settings::read(output);
        let hooks = settings.hooks();
        let is_named =
            hooks.is_ok_and(|names| names.iter().all(|name| !name.as_str().contains('=')));
        let has_equals = output.contains(&b'=') || output.contains(&0xff);
        let is_right = match settings.remote(&remote("origin")) {
            Ok(remote) => {
                let all = [remote.fetch_urls(), remote.push_urls()];
                all.iter().all(|urls| {
                    !urls.is_empty() && urls.iter().all(|url| !url.starts_with("ext::"))
                })
            }
            Err(refusal) => refusal.setting().starts_with("remote.origin."),
        };
        (is_named || has_equals) && is_right
    });
}

// REQ-SYNC-009: whatever stands before the name of the ledger, it is not the ledger.
#[test]
fn a_longer_name_never_matches() {
    let name = |rng: &mut Rng, size: usize| {
        let letters = b"ab/refs.^{}* \t:\xff";
        let start: Vec<u8> = (0..size).map(|_| *rng.pick(letters)).collect();
        [&start, LEDGER.as_bytes()].concat()
    };
    check(CASES, 12, name, |name| {
        let id = "a".repeat(40);
        let listed = [id.as_bytes(), b"\t", name, b"\n"].concat();
        let pushed = [b"To x\n*\t", id.as_bytes(), b":", name, b"\tx\n"].concat();
        let ledger = RemoteRef::ledger();
        Seen::read(&listed, &everything()).at(&ledger).is_none()
            && read_push(&pushed, &asked(), &[])
                .iter()
                .all(|at| at.refs.is_empty())
    });
}

fn a_command(rng: &mut Rng, size: usize) -> Command {
    let ids = ['a', 'b', 'c'];
    let hooks = (0..rng.below(3)).map(|_| *rng.pick(&["x", "a.b", "-c", "", "hook.y"]));
    let hooks = hooks
        .map(|name| HookName::new(name.as_bytes()).unwrap())
        .collect();
    let name = |rng: &mut Rng| match rng.below(3) {
        0 => RemoteRef::ledger(),
        _ => session(*rng.pick(&ids)),
    };
    let what = match rng.below(3) {
        0 => {
            let one = |rng: &mut Rng| match rng.below(3) {
                0 => Ask::Heads,
                1 => Ask::Sessions,
                _ => Ask::Ref(name(rng)),
            };
            What::Look((0..size).map(|_| one(rng)).collect())
        }
        1 => {
            let tip = commit(*rng.pick(&ids));
            let offers = [Offer::Nothing, Offer::Alone, Offer::Tip(tip)];
            What::Fetch(name(rng), rng.pick(&offers).clone())
        }
        _ => {
            let one = |rng: &mut Rng| {
                let (name, new) = (name(rng), commit(*rng.pick(&ids)));
                let expected = [None, Some(commit(*rng.pick(&ids)))];
                let gone = Change::delete(name.clone(), new.clone()).filter(|_| rng.below(4) == 0);
                gone.unwrap_or_else(|| Change::write(name, new, rng.pick(&expected).clone()))
            };
            What::Push((0..size).map(|_| one(rng)).collect())
        }
    };
    Command {
        hooks,
        remote: remote(rng.pick(&["origin", "a.b", "x_y"])),
        what,
    }
}

// REQ-NFR-008: the arguments are read as the command that made them, and everything after `--` is a name.
#[test]
fn a_command_is_read_as_it_was_written() {
    check(CASES, 6, a_command, |command| {
        let args = command.args();
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        let end = args.iter().position(|arg| *arg == "--").unwrap();
        let is_no_option = |arg: &&str| !arg.starts_with('-') && !arg.starts_with('+');
        Command::parse(&args).as_ref() == Some(command) && args[end + 1..].iter().all(is_no_option)
    });
}

// REQ-NFR-008
#[test]
fn any_arguments_are_a_command_only_when_it_would_make_them() {
    let changed = |rng: &mut Rng, size: usize| {
        let mut args = a_command(rng, 1 + size % 5).args();
        for _ in 0..1 + rng.below(3) {
            let at = rng.below(args.len());
            let other = args[rng.below(args.len())].clone();
            match rng.below(4) {
                0 => drop(args.remove(at)),
                1 => args.insert(at, other),
                2 => args[at] = other,
                _ => args[at].push(*rng.pick(&['a', '=', ':', ' ', '\0'])),
            }
        }
        args
    };
    check(CASES, MAX_SIZE, changed, |args| {
        let args: Vec<&str> = args.iter().map(String::as_str).collect();
        Command::parse(&args).is_none_or(|command| command.args() == args)
    });
}

// REQ-SYNC-005: only a flag at every URL says yes, and of the others the look decides.
#[test]
fn any_report_is_judged_by_its_flags_and_the_look() {
    let judged = [Cell::new(0u64), Cell::new(0u64)];
    check_answers(|output| {
        let report = read_push(output, &asked(), &[]);
        let [change, _] = asked();
        // What stands in the blocks, read once more in another way: from each line `To` to the next.
        let text = String::from_utf8_lossy(output);
        let whole = text.rfind('\n').map_or("", |end| &text[..=end]);
        let blocks = blocks_of(whole);
        let says_yes = |block: &&str| {
            let about = format!(":{LEDGER}\t");
            let lines = block.lines().filter(|line| {
                let refs = line.split('\t').nth(1).unwrap_or_default();
                line.contains(&about) && refs.matches(':').count() == 1
            });
            let own = format!("{}^0:{LEDGER}", "b".repeat(40));
            let fits = |line: &&str| {
                let mut parts = line.split('\t');
                let flag = parts.next().unwrap_or_default();
                [" ", "+", "="].contains(&flag) && parts.next() == Some(&own)
            };
            let lines: Vec<&str> = lines.collect();
            !lines.is_empty() && lines.iter().all(fits)
        };
        let expected = !blocks.is_empty() && blocks.iter().all(says_yes);
        let taken = is_taken(&change, &report, report.len());
        let one = &judged[usize::from(taken)];
        one.set(one.get() + 1);
        let other = commit('c');
        taken == expected
            && ending(&change, &report, change.expected()) == Ending::Refused
            && ending(&change, &report, Some(&other)) == Ending::Moved
    });
    let [no, yes] = judged.map(|count| count.get());
    assert!(
        no * 5 >= CASES && yes * 5 >= CASES,
        "{no} not taken, {yes} taken"
    );
}

/// The blocks of a report, each without its line `To`.
fn blocks_of(report: &str) -> Vec<&str> {
    let mut blocks = Vec::new();
    let mut start = None;
    let mut at = 0;
    for line in report.split_inclusive('\n') {
        if line.starts_with("To ") {
            blocks.extend(start.map(|start| &report[start..at]));
            start = Some(at + line.len());
        }
        at += line.len();
    }
    blocks.extend(start.map(|start| &report[start..]));
    blocks
}
