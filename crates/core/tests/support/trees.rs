//! Which file of an invalid tree of `trees.json` is the wrong one. It is computed from the trees, because their paths
//! hold hashes that change whenever the vectors are generated again.

use register_core::ledger::Leaf;

/// The files that more than half of the trees have. The invalid trees of a section are one valid tree with a different
/// change in each, so this is that valid tree.
pub fn usual_files<'a>(trees: &[Vec<Leaf<'a>>]) -> Vec<Leaf<'a>> {
    let mut usual: Vec<Leaf<'a>> = Vec::new();
    for leaf in trees.iter().flatten() {
        let holders = trees.iter().filter(|tree| tree.contains(leaf)).count();
        if 2 * holders > trees.len() && !usual.contains(leaf) {
            usual.push(*leaf);
        }
    }
    usual
}

/// The path of the one file that `tree` has and `valid` does not, or when there is none, of the one that it lacks. Only
/// paths that start with `start` and end with `end` count.
pub fn changed_path<'a>(
    valid: &[Leaf<'a>],
    tree: &[Leaf<'a>],
    (start, end): (&str, &str),
    name: &str,
) -> &'a str {
    let only_in = |one: &[Leaf<'a>], other: &[Leaf<'a>]| -> Vec<&'a str> {
        let leaves = one.iter().filter(|leaf| !other.contains(leaf));
        leaves.map(|leaf| leaf.path).collect()
    };
    let mut changed = only_in(tree, valid);
    if changed.is_empty() {
        changed = only_in(valid, tree);
    }
    changed.retain(|path| path.starts_with(start) && path.ends_with(end));
    match *changed {
        [path] => path,
        _ => panic!("{name}: not one changed file but {changed:?}"),
    }
}
