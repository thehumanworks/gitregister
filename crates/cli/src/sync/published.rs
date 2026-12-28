//! Which commits are published for a remote (ARCHITECTURE section 5.5, "Published commits"). However many are asked about,
//! Git is started four times at most, and once more for an old Git: for what is here, what the heads of the remote reach,
//! what local work reaches, and whether the clone is shallow. For a commit that neither of the two reaches it is started three
//! times more, whatever their number: for the refspecs, the tracking branches of other remotes, and what these reach.

use std::collections::{BTreeMap, BTreeSet};

use register_core::event::RemoteName;
use register_core::ids::CommitId;
use register_core::sync::commits::Standing;
use register_host::{EntryKind, Host, Layout, Repo};

use super::tracking::Away;
use crate::advice;
use crate::code::can_fetch;
use crate::place::list;

/// What Git says about the commits of the records.
#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct Standings {
    pub commits: BTreeMap<CommitId, Standing>,
    /// How many branches and tags of the remote stand for something that this repository does not have.
    pub heads_not_here: usize,
    /// Whether this clone lacks older commits, so that one can be published and not be known as such.
    pub is_shallow: bool,
    /// The tracking branches of other remotes, when one of them may have a commit that nothing else has.
    pub away: Away,
}

/// Asks about `asked`, given the remote that says what is published and what each branch and tag of it stands for. The error says
/// what to do. Nothing may be sent after one.
pub fn find(
    host: &mut impl Host,
    layout: &Layout,
    asked: &BTreeSet<CommitId>,
    (of, heads): (&RemoteName, &[CommitId]),
    program: &str,
) -> Result<Standings, String> {
    let of_host = |error| advice::of_host(&error, program);
    if can_fetch(host, layout).map_err(of_host)? {
        return Err(format!(
            "which commits are published cannot be told here, so nothing goes to a remote: this is a partial clone, and Git {} would fetch what it lacks. Install Git 2.45 or later, then run the command again.",
            layout.git_version
        ));
    }
    let is_shallow = ask(host, &["rev-parse", "--is-shallow-repository"], "", program)?;
    let mut found = Standings {
        is_shallow: is_shallow.trim_end() == "true",
        ..Standings::default()
    };

    // What each head is, whether it is a commit, and where the worktrees are.
    let distinct: BTreeSet<&CommitId> = heads.iter().collect();
    let mut names: Vec<String> = distinct.iter().map(|id| id.as_str().to_string()).collect();
    let commit = |name: &str| format!("{name}^{{commit}}");
    names.extend(distinct.iter().map(|id| commit(id.as_str())));
    names.extend(asked.iter().map(|id| commit(id.as_str())));
    names.extend(
        worktree_heads(host, layout, program)?
            .iter()
            .map(|name| commit(name)),
    );
    let objects = objects(host, &names, program)?;
    let (all, rest) = objects.split_at(distinct.len().min(objects.len()));
    let (tips, rest) = rest.split_at(distinct.len().min(rest.len()));
    let (here, worktrees) = rest.split_at(asked.len().min(rest.len()));
    let absent: BTreeSet<&CommitId> = distinct
        .iter()
        .zip(all)
        .filter(|(_, object)| object.is_none())
        .map(|(id, _)| *id)
        .collect();
    found.heads_not_here = heads.iter().filter(|id| absent.contains(id)).count();

    // An ID of the other object format can be the start of one here.
    let is_here = |(id, object): &(&CommitId, &Option<CommitId>)| object.as_ref() == Some(*id);
    let mut rest: Vec<&CommitId> = asked
        .iter()
        .zip(here)
        .filter(is_here)
        .map(|(id, _)| id)
        .collect();
    found.commits = asked
        .iter()
        .map(|id| (id.clone(), Standing::Other))
        .collect();
    let tips: Vec<&CommitId> = tips.iter().flatten().collect();
    let worktrees: Vec<&CommitId> = worktrees.iter().flatten().collect();
    let mut stand = |rest: &mut Vec<&CommitId>, reached: Vec<&CommitId>, standing| {
        let reached: BTreeSet<&CommitId> = reached.into_iter().collect();
        rest.retain(|id| !reached.contains(id));
        let reached = reached.into_iter().map(|id| (id.clone(), standing));
        found.commits.extend(reached);
    };
    let published = reached(host, &rest, &tips, &[], program)?;
    stand(&mut rest, published, Standing::Published);
    let branches = ["--not", "--branches"];
    let local = reached(host, &rest, &worktrees, &branches, program)?;
    stand(&mut rest, local, Standing::Local);
    if !rest.is_empty() {
        let published = tips.into_iter().cloned().collect();
        let away = Away::find(host, of, published, program)?;
        let elsewhere = reached(host, &rest, &away.tips(), &[], program)?;
        stand(&mut rest, elsewhere, Standing::Elsewhere);
        found.away = away;
    }
    Ok(found)
}

/// Those of the commits that one of the tips reaches, or one of the refs that the arguments name.
fn reached<'a>(
    host: &mut impl Host,
    commits: &[&'a CommitId],
    tips: &[&CommitId],
    refs: &[&str],
    program: &str,
) -> Result<Vec<&'a CommitId>, String> {
    if commits.is_empty() || (tips.is_empty() && refs.is_empty()) {
        return Ok(Vec::new());
    }
    let args = [&["rev-list", "--stdin"], refs].concat();
    let mut input: String = commits.iter().flat_map(|id| [id.as_str(), "\n"]).collect();
    input.extend(tips.iter().flat_map(|id| ["^", id.as_str(), "\n"]));
    // Everything that the commits reach and the tips do not, so also each commit that they do not reach.
    let printed = ask(host, &args, &input, program)?;
    let lost: BTreeSet<&str> = printed.lines().collect();
    let reached = commits.iter().filter(|id| !lost.contains(id.as_str()));
    Ok(reached.copied().collect())
}

/// The names under which Git knows the `HEAD` of each worktree.
fn worktree_heads(
    host: &mut impl Host,
    layout: &Layout,
    program: &str,
) -> Result<Vec<String>, String> {
    let linked = list(host, &format!("{}/worktrees", layout.common_dir));
    let linked = linked.map_err(|error| advice::of_host(&error, program))?;
    let entries = linked.map_or(Vec::new(), |listing| listing.entries);
    let entries = entries.iter().filter(|entry| entry.kind == EntryKind::Dir);
    // Git gives a worktree no name with white space in it, and one with a line feed would be two questions.
    let entries = entries.filter(|entry| !entry.name.contains(char::is_whitespace));
    let linked = entries.map(|entry| format!("worktrees/{}/HEAD", entry.name));
    let main = ["HEAD", "main-worktree/HEAD"].map(str::to_string);
    Ok(main.into_iter().chain(linked).collect())
}

/// The ID of each of these objects, or none for one that is not here or is something else than its name asks for.
fn objects(
    host: &mut impl Host,
    names: &[String],
    program: &str,
) -> Result<Vec<Option<CommitId>>, String> {
    let asked: String = names.iter().flat_map(|name| [name, "\n"]).collect();
    let printed = ask(host, &["cat-file", "--batch-check"], &asked, program)?;
    let found: Vec<Option<CommitId>> = printed
        .lines()
        .map(
            |line| match line.ends_with(" missing") || line.ends_with(" ambiguous") {
                true => None,
                false => CommitId::new(line.split(' ').next()?),
            },
        )
        .collect();
    match found.len() == names.len() {
        true => Ok(found),
        false => Err(not_understood("cat-file")),
    }
}

pub(super) fn ask(
    host: &mut impl Host,
    args: &[&str],
    input: &str,
    program: &str,
) -> Result<String, String> {
    let printed = ask_with(host, args, input, &[0], program)?;
    let operation = args.first().copied().unwrap_or_default();
    String::from_utf8(printed).map_err(|_| not_understood(operation))
}

/// The same for a question whose answer has one of these statuses, and may have names that are no UTF-8.
pub(super) fn ask_with(
    host: &mut impl Host,
    args: &[&str],
    input: &str,
    good: &[i32],
    program: &str,
) -> Result<Vec<u8>, String> {
    let output = host.git(Repo::Code, args, input.as_bytes());
    let output = output.map_err(|error| advice::of_host(&error, program))?;
    let operation = args.first().copied().unwrap_or_default();
    if !good.contains(&output.status) {
        return Err(format!(
            "'git {operation}' failed with status {} in this repository, so it is not known which commits are published, and what waits for that did not go. Run 'git fsck' to look for damage, then run the command again.",
            output.status
        ));
    }
    Ok(output.stdout)
}

fn not_understood(operation: &str) -> String {
    format!(
        "'git {operation}' gave an answer that is not understood, so it is not known which commits are published, and what waits for that did not go. This is a bug of gitregister; please report it."
    )
}
