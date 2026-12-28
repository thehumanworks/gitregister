//! What Git is asked for a blame. The host allows `blame` in this form alone, and the list of missing objects too.

use register_core::ids::CommitId;
use register_host::transport::is_partial_clone;
use register_host::{Host, HostError, Repo};
use register_render::terminal::Safe;

use super::Question;
use crate::advice;
use crate::code::{Code, not_understood};
use crate::named::short;
use crate::words::{digits, repeated, things, without_login};

/// How a blame starts. Without the settings Git could start its file-system daemon or a program, or wait for a pipe, and
/// without the last option it could write (ARCHITECTURE section 5.7).
const BLAME: [&str; 9] = [
    "-c",
    "core.fsmonitor=false",
    "-c",
    "mailmap.file=",
    "-c",
    "mailmap.blob=",
    "blame",
    "--porcelain",
    "--no-textconv",
];

/// How many of the versions that are missing are named.
const MOST_NAMED: usize = 3;

/// The most bytes of Git's words that are passed on, as they are printed.
const MAX_WORDS: usize = 300;

/// What `git blame --porcelain` prints of a file, whose path is from the top of the repository.
pub fn blame(
    code: &mut Code<'_, impl Host>,
    asked: &Question<'_>,
    rev: Option<&CommitId>,
    path: &str,
) -> Result<Vec<u8>, String> {
    let mut args = BLAME.to_vec();
    args.extend(asked.lines.iter().flat_map(|lines| ["-L", lines]));
    args.extend(rev.map(CommitId::as_str));
    args.extend(["--", path]);
    match code.machine().git(Repo::Code, &args, b"") {
        Ok(output) if output.status == 0 => Ok(output.stdout),
        Ok(output) => {
            let ours = why_not(code, asked, rev, path)?;
            // Git names the file as it stands in the tree, with one `/` less, and no login can be told from a name there.
            let has_login = without_login(asked.file) != asked.file;
            let cause = cause(&output.stderr).filter(|_| !has_login);
            Err(match cause {
                Some(line) => format!("{ours} Git says: {line}"),
                None => format!("{ours} Run {} to see why.", asked.words.by_hand),
            })
        }
        Err(HostError::OutputTooLarge { .. }) => Err(format!(
            "the blame of '{}' is too large to be read at once. {}",
            repeated(asked.file),
            asked.words.too_large
        )),
        Err(error) => Err(advice::of_host(&error, code.program())),
    }
}

/// The line of Git's words that says why it failed, as far as it goes: the first one that begins with `fatal: `, because a
/// warning can stand before it, or the first that says something. It is not escaped yet, but it is cut where what is printed
/// has its most bytes, and no escape is cut apart.
fn cause(words: &[u8]) -> Option<String> {
    let words = String::from_utf8_lossy(words);
    let mut lines = words.lines().map(str::trim);
    let line = lines
        .clone()
        .find(|line| line.starts_with("fatal: "))
        .or_else(|| lines.find(|line| !line.is_empty()))?;
    let mut length = 0;
    for (at, c) in line.char_indices() {
        length += Safe::escape(c.encode_utf8(&mut [0; 4])).as_str().len();
        if length > MAX_WORDS {
            return Some(format!("{}…", &line[..at]));
        }
    }
    Some(line.to_string())
}

/// That Git did not blame a file, with what this clone lacks. Only Git knows the cause, but in a partial clone its words
/// mislead (ARCHITECTURE section 5.7).
fn why_not(
    code: &mut Code<'_, impl Host>,
    asked: &Question<'_>,
    rev: Option<&CommitId>,
    path: &str,
) -> Result<String, String> {
    let commit = match rev {
        Some(commit) => commit.clone(),
        None => match head(code)? {
            Some(commit) => commit,
            None => {
                return Ok("there is no commit on this branch yet, so there is nobody to blame for a line. Commit the file first.".to_string());
            }
        },
    };
    let file = repeated(asked.file);
    let by_hand = asked.words.by_hand;
    let why = format!("Git cannot blame '{file}'.");
    let is_partial = is_partial_clone(code.machine());
    if !is_partial.map_err(|error| advice::of_host(&error, code.program()))? {
        return Ok(why);
    }
    let Some(missing) = missing(code, &commit, path)? else {
        return Ok(format!(
            "this partial clone lacks directories of the history, so '{file}' cannot be blamed. {by_hand} fetches them. Then run the command again."
        ));
    };
    if missing.is_empty() {
        // It can still lack one that had another name then. Git's words for that sound as if somebody had tried to fetch it.
        return Ok(format!(
            "{why} This is a partial clone: if it lacks a version of the file, {by_hand} fetches it."
        ));
    }
    let count = missing.len();
    let mut ids: Vec<String> = missing.into_iter().take(MOST_NAMED).collect();
    if count > MOST_NAMED {
        ids.push(format!("and {} more", digits((count - MOST_NAMED) as u64)));
    }
    let them = if count == 1 { "it" } else { "them" };
    Ok(format!(
        "this partial clone lacks {} of '{file}', without which it cannot be blamed: {}. {by_hand} fetches {them}. Then run the command again.",
        things(count as u64, "version"),
        ids.join(", ")
    ))
}

/// The commit of `HEAD`, or none on a branch without a commit.
pub fn head(code: &mut Code<'_, impl Host>) -> Result<Option<CommitId>, String> {
    let args = ["rev-parse", "--verify", "--quiet", "HEAD"];
    let (status, printed) = code.ask(&args, b"")?;
    if status != 0 {
        return Ok(None);
    }
    let printed = String::from_utf8_lossy(&printed);
    let id = CommitId::new(printed.trim_end());
    id.map(Some).ok_or_else(|| not_understood("rev-parse"))
}

/// The first digits of the versions of a file in the history of a commit that are not here. None when Git cannot tell, because
/// it lacks directories too.
fn missing(
    code: &mut Code<'_, impl Host>,
    commit: &CommitId,
    path: &str,
) -> Result<Option<Vec<String>>, String> {
    // Here a path is a pattern unless it says that it is none.
    let path = format!(":(literal){path}");
    let list = ["rev-list", "--objects", "--missing=print"];
    let (status, printed) =
        code.ask(&[&list[..], &[commit.as_str(), "--", &path]].concat(), b"")?;
    let printed = String::from_utf8_lossy(&printed);
    let missing = printed.lines().filter_map(|line| line.strip_prefix('?'));
    Ok((status == 0).then(|| missing.map(|id| short(id).to_string()).collect()))
}

/// Whether the history that this clone has ends at one of these commits, although it goes on elsewhere. Git's own mark for
/// such a commit is not there when the user has set `blame.showRoot`.
pub fn ends_at(code: &mut Code<'_, impl Host>, ids: &[CommitId]) -> Result<bool, String> {
    if ids.is_empty() || !code.is_shallow()? {
        return Ok(false);
    }
    let asked: String = ids.iter().map(|id| format!("{}\n", id.as_str())).collect();
    let without_parents = ["--no-walk", "--max-parents=0", "--stdin"];
    let printed = code.answer("rev-list", &without_parents, asked.as_bytes())?;
    Ok(!printed.is_empty())
}
