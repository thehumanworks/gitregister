//! What a scan cannot link (ARCHITECTURE section 5.4, known limits).

use register_core::json::{Limits, parse};

use super::number;
use crate::drain::commits::links_in;
use crate::install::squashed::{gits, goes_on, tells_the_rest, with_waiting};

// REQ-CAPTURE-007, REQ-LINEAGE-001: an agent makes one commit of three by a rebase, a drain runs, and a person goes back to the state
// before the last fixup. The reflog says only that a rebase made that commit, and never of what, so a scan does not take it for one that
// was made here, also not when everything is looked at.
#[test]
fn a_commit_from_within_a_rebase_is_not_linked() {
    for git in gits() {
        let (mut world, made) = with_waiting(&git, 3);
        goes_on(&mut world, true);
        world.rebases("2,$s/^pick/fixup/", &["HEAD~3"]);
        world.env.clear();
        tells_the_rest(&world);
        goes_on(&mut world, false);
        world.git(&["reset", "-q", "--hard", "HEAD@{2}"]);
        let back = world.id("HEAD");
        assert_eq!(world.entries(&back), ["reset", "rebase (fixup)"]);
        assert!(!made.contains(&back));
        let links = || {
            let out = world.ok(&["show", &back, "--json"]);
            links_in(&parse(out.trim_end().as_bytes(), Limits::TRANSCRIPT_LINE).unwrap())
        };
        assert_eq!(links(), []);
        let out = world.ok(&["scan", "--since", "all", "--json"]);
        let document = parse(out.trim_end().as_bytes(), Limits::TRANSCRIPT_LINE).unwrap();
        assert_eq!(number(&document, "links"), 0);
        assert_eq!(links(), []);
    }
}
