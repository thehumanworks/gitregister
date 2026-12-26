# Protocol models

TLA+ models of gitregister's protocols, checked with TLC (`scripts/qa/tla.sh`; REQ-VER-007, DECISIONS D66, ARCHITECTURE §8.5). How they are written: the `protocol-models` skill (`.claude/skills/protocol-models/SKILL.md`).

A model checks the design, within small bounds. It does not check the code: the property tests named below do that, for the same promises.

| Model | Covers | Invariant or property | Property test that carries it |
|---|---|---|---|
| `comment/Comment.tla` | §5.11 `forge comment` and "Pipelines" (REQ-FORGE-001, REQ-FORGE-002), with the rules R1 to R3 that `docs/plan/reports/MODEL-comment.md` proposes | `OneCommentInTheEnd`: when no run of an account is at work, the request has at most one comment of ours by it | To be written in M5-10a, all in `crates/core/tests/forge_comment_properties.rs`: `one_comment_in_the_end` |
| | | `ACommentIsThere`: runs that delete never delete the last one | `a_comment_is_there` |
| | | `TheLastRunWins`: the text there is not older than that of a run that has ended (runs at once: the header says what is left) | `the_last_run_wins` |
| | | `ANewerTextIsLeft`: a run never replaces a text of which it saw that it is newer | `a_newer_text_is_left` |
| | | `UnchangedSendsNothing`: a run with nothing new sends no write | `unchanged_sends_nothing` |
| | | `ARunCreatesOnce`: a run creates one comment at most, whatever the forge's list shows | `a_run_creates_once` |
| | | `OnlyOursIsReplaced`: a run replaces and deletes only what its account wrote under our first line | `only_ours_is_replaced` |
| | | `EveryRunEnds`: a run ends, also beside another one | `every_run_ends` |
