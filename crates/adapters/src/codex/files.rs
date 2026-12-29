//! Where Codex keeps the file of a thread.

use register_kernel::names;

use crate::{Candidate, Moment, Name};

pub(crate) const DAY: u64 = 86_400;
/// How the name of a file ends, as it is written and as it is compressed.
pub(crate) const ENDINGS: [&str; 2] = [".jsonl", ".jsonl.zst"];
/// The most days that later files are looked for in. The ID of a thread can state any time since 1970.
const MAX_DAYS: usize = 1000;

/// Where the files of the thread `native_id` can lie. `codex_home` is the program's own directory, `~/.codex` unless
/// `CODEX_HOME` names another. Of `today` only the day counts, in UTC. Nothing when the ID is not one of a session.
///
/// The program puts a file into a directory for the day on which it begins, in the time zone of the machine, which can be a
/// day before or after that of UTC. A thread has:
///
/// - A first file, `rollout-<time>-<thread>.jsonl`. The ID says when the thread began, so there are three days that it can
///   be, the most likely one first.
/// - Files that go on with it, `rollout-<time>-<thread>_<other ID>.jsonl`, of any day from then until today. They are the
///   last candidates, with a `Name::Around`, by the day; of more than 1,000 days those are left out that are longest ago.
///   Each file has its own part of the thread: `codex_order` and `codex_join` make one transcript of them.
///
/// The ID of a thread that says no time gives candidates that fit any day. Each candidate comes twice: for the file as it
/// is written, and with the ending `.jsonl.zst` as the program compresses it after some days. A caller that cannot unpack
/// leaves out the candidates with that ending.
pub fn codex_transcripts(native_id: &str, codex_home: &str, today: Moment) -> Vec<Candidate> {
    if !names::is_native_id(native_id) {
        return Vec::new();
    }
    let (first, later) = match began(native_id) {
        None => {
            let any_day = [(); 3].map(|()| pattern("", ""));
            (vec![any_day.clone()], vec![any_day])
        }
        Some(began) => days(began, today.seconds()),
    };
    let directory = [codex_home.trim_end_matches('/'), "/sessions"].concat();
    let candidate = |day: &[Name; 3], file: Name| Candidate {
        directory: directory.clone(),
        names: day.iter().cloned().chain([file]).collect(),
    };
    let first = first.iter().flat_map(|day| {
        ENDINGS.map(|end| {
            let file = pattern("rollout-", &["-", native_id, end].concat());
            candidate(day, file)
        })
    });
    let later = later.iter().flat_map(|day| {
        ENDINGS.map(|end| {
            let file = Name::Around {
                prefix: "rollout-".to_string(),
                middle: ["-", native_id, "_"].concat(),
                suffix: end.to_string(),
            };
            candidate(day, file)
        })
    });
    first.chain(later).collect()
}

/// The directories for the first file of a thread that began at a time, and for the later ones.
fn days(began: u64, today: u64) -> (Vec<[Name; 3]>, Vec<[Name; 3]>) {
    let (began, today) = (began / DAY, today / DAY);
    let (before, after) = (began.checked_sub(1), began.checked_add(1));
    let first = [Some(began), after, before].into_iter().flatten();
    let last = today.saturating_add(1);
    let later = (before.unwrap_or(began)..=last).rev().take(MAX_DAYS);
    let mut later: Vec<[Name; 3]> = later.filter_map(names_of_day).collect();
    later.reverse();
    (first.filter_map(names_of_day).collect(), later)
}

/// When the thread with this ID began, in seconds since 1970.
fn began(id: &str) -> Option<u64> {
    Some(Moment::from_millis(time_of_id(id)?)?.seconds())
}

/// The time in an ID of the program, which is a UUID of version 7: its first 48 bits are the milliseconds since 1970.
pub(super) fn time_of_id(id: &str) -> Option<u64> {
    let mut parts = id.split('-');
    for (index, length) in [8, 4, 4, 4, 12].into_iter().enumerate() {
        let part = parts.next()?;
        let is_version = index != 2 || part.starts_with('7');
        let is_hex = part.bytes().all(|byte| byte.is_ascii_hexdigit());
        (part.len() == length && is_hex && is_version).then_some(())?;
    }
    parts.next().is_none().then_some(())?;
    let (high, low) = (id.get(..8)?, id.get(9..13)?);
    u64::from_str_radix(&[high, low].concat(), 16).ok()
}

/// The names of the directories for a day, which is a number of days since 1970: year, month, day.
pub(crate) fn names_of_day(day: u64) -> Option<[Name; 3]> {
    let date = Moment::from_seconds(day.checked_mul(DAY)?)?.to_rfc3339();
    let part = |start, end| Some(Name::Exact(date.get(start..end)?.to_string()));
    Some([part(0, 4)?, part(5, 7)?, part(8, 10)?])
}

fn pattern(prefix: &str, suffix: &str) -> Name {
    Name::Pattern {
        prefix: prefix.to_string(),
        suffix: suffix.to_string(),
    }
}
