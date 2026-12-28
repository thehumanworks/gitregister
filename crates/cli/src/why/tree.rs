//! What the trees of the commits have, as far as the paths of the calls need it (ARCHITECTURE sections 5.7 and 7.1).

use register_core::ids::CommitId;
use register_core::written::{Ends, InTree, Tree};
use register_host::Host;

use crate::code::{Code, not_understood};

/// Asks Git what the blamed commit has of the ends of paths, and what the commit has that the blame started from (`HEAD` when
/// none was named), if it is another one (DECISIONS D84). When Git cannot tell for one of them, as in a clone that lacks a
/// directory of the commit, there is no answer.
///
/// `ls-tree` reads directories alone. `cat-file` would say of a file whose content a partial clone lacks what it says of one that
/// the commit does not have.
pub fn answer(
    code: &mut Code<'_, impl Host>,
    blamed: &CommitId,
    from: Option<&CommitId>,
    ends: &mut Ends,
) -> Result<(), String> {
    if ends.asked().next().is_none() {
        return Ok(());
    }
    let from = match from {
        Some(from) => Some(from.clone()),
        None => {
            let head = ["HEAD".to_string()].into_iter();
            code.objects(head)?.into_iter().next().flatten()
        }
    };
    let Some(from) = from else {
        return Ok(());
    };
    let mut commits = vec![blamed, &from];
    commits.dedup();
    ask(code, &commits, &mut [ends])
}

/// Asks what each of these commits has of the names that these questions need, all of them at once.
pub fn ask(
    code: &mut Code<'_, impl Host>,
    commits: &[&CommitId],
    questions: &mut [&mut Ends],
) -> Result<(), String> {
    // Behind `./` a name is taken as it is, also one that begins like an option or like a pattern of Git.
    let names = questions.iter().flat_map(|ends| ends.asked());
    let mut names: Vec<String> = names.map(|name| format!("./{name}")).collect();
    names.sort_unstable();
    names.dedup();
    let mut printed = Vec::new();
    for commit in commits {
        let mut args = vec!["ls-tree", "-z", "--full-tree", commit.as_str(), "--"];
        args.extend(names.iter().map(String::as_str));
        match code.ask(&args, b"")? {
            (0, tree) => printed.push(tree),
            _ => return Ok(()),
        }
    }
    let trees: Option<Vec<Tree<'_>>> = printed.iter().map(|printed| tree(printed)).collect();
    let trees = trees.ok_or_else(|| not_understood("ls-tree"))?;
    questions.iter_mut().for_each(|ends| ends.answer(&trees));
    Ok(())
}

/// Reads what Git printed: `<mode> <kind> <id>`, a tab and the path for each. A directory is left out, and so is a path that is
/// not UTF-8, which nobody asked for.
fn tree(printed: &[u8]) -> Option<Tree<'_>> {
    let mut tree = Tree::new();
    let ends_well = printed.last().is_none_or(|last| *last == 0);
    for line in printed.split(|byte| *byte == 0) {
        if line.is_empty() {
            continue;
        }
        let tab = line.iter().position(|byte| *byte == b'\t')?;
        let (facts, path) = line.split_at(tab);
        let mut facts = facts.split(|byte| *byte == b' ');
        let what = match (facts.next()?, facts.next()?) {
            (b"120000", _) => InTree::Link,
            (_, b"commit") => InTree::Submodule,
            (_, b"blob") => InTree::File,
            _ => continue,
        };
        if let Ok(path) = std::str::from_utf8(path.get(1..)?) {
            tree.insert(path, what);
        }
    }
    ends_well.then_some(tree)
}

#[cfg(test)]
mod tests {
    use super::*;

    // REQ-QUERY-004, DECISIONS D84
    #[test]
    fn what_git_prints_of_a_tree() {
        let printed = [
            &b"100644 blob 1\ta/f"[..],
            b"120000 blob 2\tb\tc\n",
            b"040000 tree 3\td",
            b"160000 commit 4\te",
            b"100755 blob 5\t\xff",
            b"",
        ]
        .join(&0);
        let expected = [
            ("a/f", InTree::File),
            ("b\tc\n", InTree::Link),
            ("e", InTree::Submodule),
        ];
        assert_eq!(tree(&printed), Some(Tree::from(expected)));
        assert_eq!(tree(b""), Some(Tree::new()));
        for wrong in [&b"100644 blob 1\ta/f"[..], b"100644 blob 1 a\0", b"x\ta\0"] {
            assert_eq!(tree(wrong), None);
        }
    }
}
