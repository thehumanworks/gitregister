PACKET: M7-5c-naming-and-waiting
STATUS: done
REQS: REQ-QUERY-010, REQ-QUERY-001, REQ-LINK-009, REQ-NFR-007

Items 50 and 49 are built. Item 51 was taken out of the packet by the architect while it was being worked on; see "Not done".

## What changed

- **Item 50** (`crates/cli/src/named.rs`, its tests now in `crates/cli/src/named/tests.rs`). A name without a colon is read in two ways: as the first digits of a session ID (8 to 64 hexadecimal digits, capitals allowed) and as the start of the agent's own ID (at least 8 characters, compared as they are). The sessions that either reading finds are counted together. One is taken. Several are refused with their keys. When none fits, the sentences name all three ways.
- **Item 50, a register that is too large to be read whole.** The start of an agent's own ID is refused with the advice to give the key, because a session that only a link names may have the same start. Digits behave as before.
- **Item 49** (`crates/cli/src/show/page.rs`; two comments in `show.rs`). `show` prints one `link` row for a session of a commit. `--all` prints every link as before. `--json` did not change.
- **Help** (`crates/cli/src/table.rs`). The sentence that says how a session is named stands in the help of five commands, and all five name the third way.
- **Tests**: `naming.rs`, `link.rs`, `partial.rs` and `show.rs` in `crates/cli/tests/cli`, and the helper `shown` in `install/rewritten.rs`.

## What I was asked to look at

- **Does every command use the one place?** Yes: `transcript`, `link`, `unlink`, `private`, `allow` and the pages of `serve`. `serve` takes only a whole session ID or a key in its addresses, so the third way does not reach a person there. `purge` is not in this copy yet.
- **The one row of `show`.** It is the first link in the order of FORMATS §3.1 (`agent`, `assisted`, `rewritten`, `derived`, `manual`). `log`, `blame` and `sessions` only count a session once and choose no link, so there was no rule of theirs to take over; the order of FORMATS is the one that `show` had already.
- **A first decision `assisted`, a second `agent`.** The row has the kind `agent` with all evidence of the `agent` link. The `files:2` of the `assisted` link is not mixed into it. Below stands "1 more link: 'gitregister show --all' shows it". The number counts links, not records: several records of one kind and origin are one link, as before.

## Evidence

- **Gate**: `scripts/gate fast`: `RESULT: PASS`. `install::rewritten::a_squash_has_the_links_of_all` passed in this run.
- **An earlier gate run was red because of this packet**, with 16 failed tests in `install`, that test among them. It was not the known race: the helper `shown` in `install/rewritten.rs` read the text of `show` and expected every link. It asks with `--all` now, and no assertion changed.
- **End-to-end tests**, 17 targets, 386 passed and none failed: blame 16, commands 27, concurrency 13, log 12, messages 4, queries 32, reading 41, repositories 13, resolve 36, verify_repair 16, viewer 43, why 25, attribution 24, capture 25, drain_ends 1, forge 32, hooks 26. The other targets were not run.
- **Tests that failed first**, run against the code from before:
  - `named::tests::a_name_that_is_taken_fits_exactly_one_session`, the property
  - `naming::a_session_is_named_by_the_start_of_the_own_id_of_its_agent`
  - `naming::a_name_of_two_sessions_is_refused_with_their_keys`
  - `partial::an_own_id_names_nothing_in_a_register_over_the_limits`
  - `show::a_session_of_a_commit_has_one_row`
  - `show::a_commit_with_sessions_in_every_state` and `link::a_session_is_named_by_its_key_or_its_id`, whose expectations changed with the requirement. In the second, 65 hexadecimal digits were "no name" before; now they can be an agent's own ID, and the answer is that no such session is recorded.
- **The property** runs 10,000 cases in the gate, and I ran it once with 200,000: passed. Ledgers have 1 to 9 sessions, known by a link, a withdrawal or a tombstone. Many are alike in their digits, in their own IDs, or in the digits of one and the own ID of another. The test says by itself which sessions fit, and fails when one of seven kinds of case comes up in fewer than 1 of 200.
- **Mutation check.** These lines were broken together in one build, and each made a different test fail. Then they were put back. Item 51 was still in that build; the lines themselves did not change after it.
  - `named.rs`, the own ID looked at only when the name is not hexadecimal: the property and both new tests in `naming.rs` fail.
  - `named.rs`, no upper limit of 64 for digits: `partial::an_own_id_names_nothing_in_a_register_over_the_limits` fails.
  - `show/page.rs`, two links shown in place of one: both tests of `show.rs` fail.
- **Trial by hand** with the built binary, in a repository under `mktemp -d`:
  - `link`, `transcript` and `private` took the first characters of a Claude Code ID.
  - With a second session `my-agent:3f9a0c1d-other`, `private 3f9a0c1d` was refused with both keys, and `private 3f9a0c1d-77` took the right one.
  - A commit that was amended and then linked by hand showed one row, `rewritten`, and "1 more link"; `--all` showed both rows.

## Not done / known gaps

- **Item 51 is not in this packet**, by the architect's decision: it waits until signing is on `main`, which brings `Machine::messages`. I had built it, and it is out of the product code and the tests again. The patch is `/home/user/gitregister/.work/_scratch/m75c/item-51.patch`.
- **Records of a newer format.** A link that a newer gitregister wrote is not read, so a session that only such a link names is not counted, and a name can be taken that fits it too. That was so for digits before.

## Needs a decision

1. **A whole session ID in a register that is too large.** The packet says that a name which could mean an unseen session is refused. ARCHITECTURE §7.5 says that the whole ID of a captured or purged session names it. I kept what §7.5 says. An unseen session could fit too only if its agent's own ID began with those same 64 digits. I recommend to keep it.
2. **A whole session ID when another session's own ID begins with it.** In a register of ordinary size this is refused, as REQ-QUERY-010 says. The pages of `serve` name a session by its whole ID and use the same place, so somebody who shares a link with such an own ID could make the page of a session answer with the refusal. I recommend that `serve` looks by session ID alone; that needs a change in `crates/cli/src/serve/session.rs`, which is not in my list.

3. **The one row after a squash.** A commit that was squashed from three has three `rewritten` links with three origins. `show` now names one origin and says "2 more links". That follows D100 to the letter, but D100 was decided for a commit that was decided twice. I recommend to keep it, because `--all` and `--json` have the others. The other way is to show all links of the strongest kind.

## Texts for the architect

- **ARCHITECTURE §7.5, how a session is named.** In place of "A session is named by its key (`<provider>:<native id>`) or by at least 8 leading digits of its session ID.":
  "A session is named by its key (`<provider>:<native id>`), by at least 8 leading digits of its session ID, or by at least 8 leading characters of the agent's own ID, compared as they are (REQ-QUERY-010). A name without a colon is read in both ways, and the sessions that either reading finds are counted together: one is taken, several are refused with their keys."
- **ARCHITECTURE §7.5, the sentences after it.** "Digits are looked up" and "Digits that fit more than one session" hold for both kinds of start and could say "A start". The same holds for "looks the digits up in the ledger that its plan is made for".
- **ARCHITECTURE §7.5, a large register.** In place of "shorter digits are refused": "shorter digits and every start of an agent's own ID are refused".
- **ARCHITECTURE §5.5, `purge`.** "by its key or by at least 8 digits of its session ID, as everywhere" becomes "as §7.5 says", and "Digits name a session once" becomes "A name is looked up once".
- **ARCHITECTURE §5.7, `show`.** "The text of `show` has one row for a session of a commit: the first link that counts in the order of FORMATS §3.1, with all its evidence. When there are more, a line says how many, and `--all` prints every one."
- **ARCHITECTURE §7.5, `show --all`.** "`show --all` also shows the history of a pair" could go on: "and every link of a session, not only the first".
- **FORMATS §8, `links`.** Add: "The text form shows the first one and says how many more there are; with `--all` it shows all." The document itself did not change.
- **`crates/cli/src/table.rs`, the option `--all` of `show`.** It says "Show withdrawn links too", which is not all any more. I left it, because the packet allows one other sentence there. Proposed: "Show every link, withdrawn ones too".
- Nothing for item 51.

## Out-of-scope observations

- The variant `Name::Digits` holds both kinds of start now, so `Name::Start` would be the better name. `link.rs` and `serve/session.rs` use it and are not in my list, so I kept it and said it in its comment.
- The commit page of `serve` still lists every link of a session. It has no `--all` and shows answered withdrawals too, so it is like `show --all`.
- README says "by its key or by at least 8 digits of its session ID"; the `readme-keeper` will find that.
