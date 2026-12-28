PACKET: M7-5c-naming-and-waiting
STATUS: done
REQS: REQ-QUERY-010, REQ-QUERY-001, REQ-LINK-009, REQ-NFR-007, REQ-SERVE-001, REQ-SERVE-002, REQ-INST-005, REQ-NFR-004

The packet was worked in two steps. Step 1 has items 50 and 49 and is committed (`dd00923`). Step 2 has the page addresses of `serve`, two names, and item 51. Where step 1 says that item 51 is not built, step 2 holds.

# Step 2

## What changed

- **`serve` finds a session by its session ID alone** (`crates/cli/src/serve/session.rs`, `crates/cli/src/named.rs`). An ID in an address is now a name of its own kind, `Name::Id`, which is compared with session IDs only. Another session whose agent calls it by the same digits changes nothing. If only such another session has the digits, the answer is 404; before, that other session was shown.
- **Names.** `Name::Digits` is `Name::Start`, in `link.rs` too. The help of `show --all` says "Show every link, withdrawn ones too".
- **Item 51: a command says that it waits.** After one second it writes this line, once, to standard error through `Machine::messages`:
  `gitregister: waiting for another gitregister command to finish, for at most 10 seconds at a time.`
  If the wait ends without the lock, today's refusal follows.
- **Where the time is counted.** `Waits` (`crates/host/src/host.rs`) has the time that one command has waited so far and whether its person was told. `RealHost` keeps one for a command that a person typed and none for one in the background (`Mode::Background`). So a hook and `drain` are silent whatever functions they call, and a background `sync` will be too once `runs_in_background` names it; there is none in the code yet.
- **Tests**: a new file `crates/cli/tests/cli/waiting.rs`, two tests in `install/serial.rs`, one each in `serve/endpoints.rs`, `files/tests.rs` and `real.rs` (both in `crates/host/src`), and one assertion more in `serve/pages.rs`. `install/asked.rs` expects the line before the refusal. Two helpers take the line out of standard error before a test compares it, because it depends on how busy the machine is: `in_the_end` in `main.rs` and `Run::err` in `tests/e2e/src/run.rs`.

## Which waits a person meets

- **The lock of the store**, up to 10 seconds. It is taken in `crates/cli/src/place.rs`, which asks 200 times, and not by `lock_within` of the host. Every command that waits for this lock goes through it: `link`, `unlink`, `import`, `repair`, `init`, `uninstall`, `pause`, `sync`, `fetch`, and each command that drains before it answers (`show`, `log` and others). It tells now.
- **The lock on the directory of the store**, up to 10 seconds, while a store is made or deleted (`crates/host/src/store.rs`). It tells now, with the same line.
- **The lock on a temporary file**, up to 250 milliseconds. It tells nothing and is not counted.
- **Loops above them.** They need nothing of their own: `sync` can take the lock several times, and `repair` twice. All waits of one command are added up, so three waits of 0.4 seconds are told in the third.
- **`drain`, `purge`, `scan` and `fetch`** need no line of their own. None of them was changed.

## Evidence

- **Gate**: `scripts/gate fast`: `RESULT: PASS`, every step ok. The known unsteady test `install::rewritten::a_squash_has_the_links_of_all` did not fail.
- **End-to-end tests**: 23 targets, 475 passed and none failed: apart, attribution, blame, capture, commands, commit_during_uninstall, concurrency, drain_ends, forge, forge_comment, harness, hooks, log, messages, queries, reading, repositories, resolve, transport_spike, verify_repair, version, viewer and why. There is no target named `sync`; `forge`, `forge_comment` and `harness` call that command. `footprint` and `monitor` were not run.
- **Tests that failed first.** `serve::endpoints::an_id_is_not_taken_for_the_own_id_of_another_session` failed on the code from before: the page answered 503 with the keys of three sessions. For item 51 I wrote the tests together with the code and then ran them with the line switched off. These failed: `waiting::a_person_is_told_after_a_second`, `waiting::several_waits_of_a_command_count_together`, `install::serial::a_command_says_once_that_it_waits`, `install::serial::a_command_that_makes_or_deletes_the_store_says_that_it_waits` and `install::asked::the_data_is_deleted_only_when_asked`.
- **Mutation check.** Ten changes, one at a time, and each makes a test fail: `drain` tells too; the time starts again at each wait; the line comes twice; it comes only after more than a second; a command in the background tells; making a store is silent; deleting one is silent; the time of a wait is counted twice; an ID is looked up as a start; an ID finds nothing in a register that is too large. The first and the last were not caught in the first round. For the first I removed a check that was there twice; for the last I added the assertion in `serve/pages.rs`.
- **Trial by hand** with the built binary under `mktemp -d`, where another process had the lock:
  - Held for 3 seconds: `log`, `link`, `link --json` and `show --json` each wrote the line once and then answered with status 0. Nothing had been said after 0.9 seconds, and the JSON on standard output was whole.
  - Beside them `git commit` with our hooks took 16 ms and the hook itself 9 ms, both silent. `drain` waited 3.4 seconds and was silent.
  - `status` does not wait for the lock: it answered in 38 ms and said nothing.
  - Held for 0.6 seconds: `link` said nothing. Held for 12 seconds: `link` wrote the line, then today's refusal, with status 2 after 10 seconds.

## Known gaps

- **`pause` on a file system without locks** has a loop of its own in `crates/cli/src/pause.rs`, which waits up to 10 seconds for a drain to end. It still says nothing, because that file is not in my list. It needs the two steps that `ask` in `place.rs` has: add the pause to `machine.waits()`, and call `say_wait` when it is due.
- **Not tried**: a `sync` with several remotes whose waits add up. The adding is tested with `link` on a machine of the tests that is used for several waits.

## Needs a decision

1. **"At a time" in the line.** The packet asks for how long at most. One wait ends after 10 seconds, but `repair` or a `sync` can wait more than once, so "for at most 10 seconds" alone would not always be true. I recommend to keep "at a time".
2. **What the second counts.** You wrote that the time counts from the first wait of the command. I add up the time spent waiting and leave out the work between two waits. Otherwise a `sync` that waited for a moment, then worked for five seconds, would speak at the next short wait. I recommend to keep it.

## Texts for the architect

- **ARCHITECTURE §7.5**, after the paragraph about a `sync` that waits for a key:
  "A command that a person typed and that waits for another gitregister command says so once, when it has waited for one second in all, with one line on standard error: `gitregister: waiting for another gitregister command to finish, for at most 10 seconds at a time.` This holds for the lock of the store and for the lock on its directory while a store is made or deleted. The command's output, its status and the refusal after a wait in vain do not change, and `--json` is as for the line about a key. A hook, `drain` and every command in the background write nothing."
- **ARCHITECTURE §7.5, how a session is named**, beside the texts of step 1: "An address of `serve` has a whole session ID or a key. Such an ID is compared with session IDs only, never with an agent's own ID."

# Step 1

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
