PACKET: M6-2-serve
STATUS: done
REQS: REQ-SERVE-001, REQ-SERVE-002, REQ-SERVE-003

## What changed

- `crates/serve`: `serve` and `answer_next` answer one connection after another (new file `src/connection.rs`). There is one deadline for the request (5 s) and one for the answer (30 s). After a refusal that comes before the request was read whole, up to 1 s of what the client still sends is taken, so that it can read the refusal. All limits are parameters.
- `crates/cli/src/serve.rs` and `serve/{api,commits,session}.rs`: the command and what each route answers.
- `table.rs` (action, `--port`, one row) and `lib.rs` (one arm). `help.rs` is unchanged. In `tests/cli/table.rs`: the `STATUS_NOWHERE` row, the array size and the `serve` rows. These will meet `sync`.
- De-duplication: the words for states, evidence and unread records are now only in the new `crates/render/src/shown.rs`. cli `view.rs`, `content.rs`, `code.rs`, `show.rs` and render `session.rs` use it.
- Render pages lacked two things and got them: a commit page names sessions that only the message names, and the author is separate from "is this commit here".
- Outside the literal file list: `crates/cli/src/show/page.rs` (a submodule of `show`, two constants), and in render `shown.rs`, `lib.rs`, `html/viewer.rs` and `html/viewer/*`.

**When the store goes while it serves.** Pages, the API and readiness answer 503 ("this repository has no register yet. Run 'gitregister init'."), liveness stays 200, and nothing is made again. When the register is back, the next request shows it. `a_register_that_goes_is_not_made_again` takes the register away before every single call to the system, for each kind of request that reads the store.

**Threads and programs.** One thread accepts, reads, starts every program (one after another) and writes. The host's helper threads only move bytes through pipes. Every program is started by its absolute path.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final tree)
- e2e: `cargo build --workspace`, then `cargo test -q -p e2e --no-fail-fast`: exit 0, 20 test programs ok, no rerun needed. It ran before the last tests were added; no product source changed after it.
- tests added:
  - `crates/serve/tests/serving.rs` (12): `a_request_gets_the_answer_of_the_handler`, `the_constants_need_no_handler`, `head_gets_the_head`, `what_comes_from_elsewhere_is_refused`, `other_methods_and_paths_are_refused`, `a_request_has_one_deadline`, `what_is_too_large_is_refused`, `what_follows_a_refusal_is_taken_for_a_while`, `an_answer_has_one_deadline`, `a_large_answer_arrives_whole`, `a_client_that_goes_changes_nothing`, `the_limits_of_the_viewer`
  - `crates/cli/tests/cli/serve/pages.rs` (10): `the_commits_with_their_sessions` (SHA-1 and SHA-256), `a_long_list_has_pages`, `a_revision_that_there_is_not`, `a_repository_without_a_commit`, `the_page_of_a_commit`, `the_page_of_a_session`, `a_session_without_a_transcript`, `records_of_a_newer_version_are_mentioned`, `a_commit_that_is_missing`, `a_shallow_clone_says_so`
  - `serve/endpoints.rs` (4): `the_sessions_of_several_commits`, `a_lookup_that_is_none`, `the_document_of_a_session` (same bytes as `transcript --json`), `the_two_probes`
  - `serve/still.rs` (10): `nothing_is_written`, `nobody_waits_for_the_server`, `what_is_made_meanwhile_is_there`, `a_register_that_goes_is_not_made_again`, `a_register_that_comes_back_is_shown`, `what_keeps_it_from_starting`, `it_does_not_serve_where_nobody_knows`, `the_events_that_wait_are_counted`, `a_capture_meanwhile_is_not_taken_for_a_loss`, `a_page_comes_whatever_others_write`
  - `serve/binary.rs` (2): `the_program_serves`, `the_program_outlives_its_clients`
  - render: `sessions_that_only_the_message_names`, `every_state_has_words`
- mutation check, by hand: in `Viewer::answer` I dropped the line that turns an answer into 503 when the register is gone. `a_register_that_goes_is_not_made_again` failed. Restored.
- `cargo mutants`. The cli runs used only the `serve::` tests.

| Files | Mutants | Not caught at the end |
|---|---|---|
| `crates/serve/src` | 33: 18 caught, 3 timeouts, 7 unviable | 5 |
| cli `serve.rs`, `serve/` | 121: 20 unviable, the rest caught or timed out after more tests | 4 |
| render `shown.rs`, `session.rs`, `html/viewer/{commit,shown}.rs` | 76: 54 caught, 22 unviable | 0 |

  The first complete cli run missed 23. I added tests and ran the affected ones again; I did not run all 121 again. The 9 that are left:
  - Only speed: the size of a read (`connection.rs:16`), the pause between writes (`:128`), how many commits are asked for at once (`commits.rs:102`, `:103`).
  - One more round at a bound: the count of waiting events (`serve.rs:166`), restarts of a session page (`session.rs:57`).
  - After an error of the connection: `connection.rs:106` (the read of a request would go on until its deadline) and `:146`, two mutants (the taking of leftovers would end otherwise). No test covers these branches.

**Changed expectations of existing tests.** No expected output changed. `every_tag_has_words` moved from cli `view.rs` to render `shown.rs`; its expected words are the same, but one call passes `"abc"` where it passed `" abc"`. In render `tests/viewer/commits.rs` only the constructors changed.

**`show`, `sessions`, `transcript` print the same.** Besides their untouched tests, I compared the program from before the change with the new one: 16 command lines (`show`, `sessions`, `log`, `transcript`, in text, Markdown, HTML and JSON) in two repositories, byte for byte and with the exit status. All were the same.

**Hand trial** (release binary, scratch home, three sessions, a withdrawn link, a session whose content was removed):

| Asked | Answer |
|---|---|
| `/`, `?all=1`, `?rev=HEAD~2`, commit pages, session pages, style sheet | 200 |
| `?rev=nope`, unknown session, `/metrics` | 404 |
| search `find=PARSER&kind=prompt` | 200, one mark |
| session without a transcript | 200, "not here" |
| `HEAD /` | no body, `Content-Length: 2551` |
| the three JSON endpoints and both probes | 200; an unknown one 404 in JSON |
| foreign `Host`, foreign `Origin`, `Sec-Fetch-Site: cross-site` | 403 each |
| `POST /`, `DELETE` | 405, `Allow: GET, HEAD` |

Every answer had the six fixed headers: `Content-Security-Policy` (default none, no script), `X-Content-Type-Options: nosniff`, `Referrer-Policy: no-referrer`, `Cross-Origin-Resource-Policy: same-origin`, `Cache-Control: no-store`, `Connection: close`. A prompt `<script>alert(1)</script>` came out escaped. Files on disk were unchanged. A second server on the port ended with status 2 and named `--port`. I looked at the pages as HTML text; I did not open them in a browser.

**Measured** (release, this Mac at a load of about 29):

| What | Time |
|---|---|
| address printed after the start | 0.017 s |
| first answer of `/`, 1,000 commits and 201 sessions | 0.35 s (then 0.32 s) |
| page of a 29.9 MiB transcript | 0.35 s |
| search over it | 0.40 s with many matches, 0.48 s with few or none |
| `/agent_sessions/` of it (32 MB) | 0.56 s |
| request behind an idle connection | 5.00 s |

The process held 292 MB at the end.

**Security.** "Held by" names the test.

| Who | Can | Cannot |
|---|---|---|
| A web page in the user's browser | Open connections and so keep the viewer busy, up to 5 s for each | Read an answer, also under a foreign name that leads to 127.0.0.1. Held by `what_comes_from_elsewhere_is_refused` and `the_program_serves` |
| | | Change anything. Held by `other_methods_and_paths_are_refused` and `nothing_is_written` |
| | | Run a script through a transcript. Held by the header checks and by the escaping tests of the render crate |
| Another user of this machine | Read every transcript while it runs. Keep it busy. Take the port first (we then say it is taken) | Write through it. Held by the same two tests as above |
| Another machine | Nothing | Connect. It binds 127.0.0.1 only, held by `the_program_serves`. On macOS that test can only notice `::1`; on Linux also 127.0.0.2 |

**First 40 lines of `/`:**

```html
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="/-/assets/viewer.css">
<title>Commits with sessions</title>
</head>
<body>
<nav><a href="/">Commits with sessions</a></nav>
<header>
<h1>Commits with sessions</h1>
<p><a href="/?all=1">Show the commits without sessions too</a></p>
</header>
<main>
<article class="commit">
<h2><a href="/view/commit/a54f3b944d5032cce58aa1f2b52c372e716a119d">a54f3b944d50</a> <bdi>Change &lt;four&gt; &amp; go on</bdi></h2>
<section>
<h3><a href="/view/session/0b3b78e786075b98b4ea8be0ab1dedf00d68225e3ead04baeb80f7891963f785">codex:first</a></h3>
<p class="about"><code dir="auto">codex</code> <code dir="auto">m-1</code>, ended <time datetime="2026-09-28T12:54:20Z">2026-09-28 12:54:20 UTC</time>, steps: 3 (1 prompt, 1 tool call, 1 response) in 1 min</p>
<dl>
<div><dt>Link</dt><dd>manual: linked by hand</dd></div>
<div><dt>Transcript</dt><dd>here</dd></div>
<div><dt>Prompt</dt><dd><pre dir="auto">
Fix the parser &lt;script&gt;alert(1)&lt;/script&gt;</pre>
</dd></div>
</dl>
</section>
</article>
<article class="commit">
<h2><a href="/view/commit/28dab352c355cd9c6461a5c3666b0fe0b2f2e3d9">28dab352c355</a> <bdi>Change &lt;three&gt; &amp; go on</bdi></h2>
<section>
<h3><a href="/view/session/526412c5d6114b102942b29db004aaa16014bd93272d6d38e8fa95a1707942a0">codex:second</a></h3>
<p class="about"><code dir="auto">codex</code> <code dir="auto">m-1</code>, ended <time datetime="2026-09-28T12:54:20Z">2026-09-28 12:54:20 UTC</time>, steps: 3 (1 prompt, 1 tool call, 1 response) in 1 min</p>
<dl>
<div><dt>Link</dt><dd>manual: linked by hand</dd></div>
<div><dt>Transcript</dt><dd>here</dd></div>
<div><dt>Prompt</dt><dd><pre dir="auto">
Write the docs</pre>
</dd></div>
```

**First 40 lines of a session page:**

```html
<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<link rel="stylesheet" href="/-/assets/viewer.css">
<title>Fix the parser &lt;script&gt;alert(1)&lt;/script&gt;</title>
</head>
<body>
<nav><a href="/">Commits with sessions</a></nav>
<header>
<h1><bdi>Fix the parser &lt;script&gt;alert(1)&lt;/script&gt;</bdi></h1>
<dl>
<div><dt>Agent</dt><dd><code dir="auto">codex</code></dd></div>
<div><dt>Model</dt><dd><code dir="auto">m-1</code></dd></div>
<div><dt>Status</dt><dd>Finished</dd></div>
<div><dt>Started</dt><dd>2026-09-28 12:53:20 UTC</dd></div>
<div><dt>Ended</dt><dd>2026-09-28 12:54:20 UTC</dd></div>
<div><dt>Active time</dt><dd>1 min</dd></div>
<div><dt>Steps</dt><dd>3 (1 prompt, 1 tool call, 1 response)</dd></div>
<div><dt>Linked commits</dt><dd><ul><li><a href="/view/commit/a54f3b944d5032cce58aa1f2b52c372e716a119d"><code dir="auto">a54f3b944d5032cce58aa1f2b52c372e716a119d</code></a></li></ul></dd></div>
<div><dt>Session</dt><dd><code dir="auto">codex:first</code></dd></div>
<div><dt>Session ID</dt><dd><code dir="auto">0b3b78e786075b98b4ea8be0ab1dedf00d68225e3ead04baeb80f7891963f785</code></dd></div>
<div><dt>Transcript</dt><dd>here</dd></div>
<div><dt>Snapshot</dt><dd><ul><li><code dir="auto">61c26908e1d3f6512e6389fd15eae657553b0dafb1f87cc9a89c77b756774099</code></li></ul></dd></div>
</dl>
</header>
<main>
<div class="bar">
<form action="/view/session/0b3b78e786075b98b4ea8be0ab1dedf00d68225e3ead04baeb80f7891963f785#match">
<label><input type="checkbox" name="kind" value="prompt" checked> Prompts</label>
<label><input type="checkbox" name="kind" value="tool" checked> Tool calls</label>
<label><input type="checkbox" name="kind" value="response" checked> Responses</label>
<label>Find <input type="search" name="find" maxlength="200" value=""></label>
<button>Show</button>
</form>
</div>
<article class="prompt" id="e1">
<h2><a href="#e1">1. Prompt</a></h2>
<p class="about"><time datetime="2026-09-28T12:53:20Z">2026-09-28 12:53:20 UTC</time>, line 2</p>
```

## Not done / known gaps

- No Linux run (yours), and no look in a real browser.
- cli `view.rs`, `content.rs`, `show.rs`, `code.rs` and render `html/viewer/session.rs` changed and were not mutated.
- `serve/session.rs` repeats a little of `transcript.rs` (`known`, `has_newer_links`, the mapping of errors), because that file is not in the packet's list.
- A ledger too large to be read whole gives 503 for a session ID that was never captured.
- Two of my mutation runs overlapped for about six minutes, against the rule of one cargo at a time. Each works in its own copy of the tree, so the results stand.

## Needs a decision

1. **An idle connection holds the next request for up to 5 s.** Browsers such as Chrome can open one ahead, so a user may see a page hang. The code does what ARCHITECTURE 5.12 says. I recommend a shorter wait for the first byte (for example 0.5 s) and the 5 s from there. The other way is to look at several connections in one thread, which is more code.
2. **`sync` and `serve` together break `every_help_fits_on_a_screen`.** It wants fewer than 40 lines; the list has 39 with `serve`, and `sync` makes 40. I recommend one line less in the text above the list, not a weaker test.
3. **Another user of the machine can read everything while it runs.** D59 has no token, and the help says so. Please confirm that this is still wanted.

## Out-of-scope observations

- The page of a session without a transcript names `git register transcript --fetch`, which only M4-5a brings.
- The list also shows commits that carry only a record of a newer format. Leaving them out silently seemed worse.
- `localhost` can lead to `::1`, where nothing listens; the printed address uses 127.0.0.1.

# Round 2

STATUS: done

**Round 2b** (on `75ac56a`; only `tests/e2e/tests/commands.rs` and this report changed):
- `every_command_has_help` looks for the names in `help --all`. The new `the_short_list_is_for_people` holds that the short list has `init`, `show`, `serve` and not `hook`, `drain`; with `drain` put in the short list it failed (restored).
- A parent that was never recorded keeps its link, because telling costs another look at the ledger on the pages of commits, and on the page of a session when the register is too large. Those pages learn the parent only from the part that they read, and a parent known by a link alone is filed under its commit, so only the whole ledger would tell. The page of a session in a register within the limit could tell for nothing; I left it too, so that the pages do not differ.
- Gate `RESULT: PASS`; `cargo build --workspace`, then the whole end-to-end package: exit 0, 20 test programs ok.

**Around the restart.** All five items (join, parent, key, first byte, two tiers), the mutation runs and the hand trial were finished before the machine restarted, and the source was byte for byte the one that was mutated. The gate had not ended, so I ran it again. It then found one mistake in item 5 (the last lines of the short list, below), which I corrected in `help.rs`; the other four items were not touched after the restart.

Requirements covered now: REQ-SERVE-001, REQ-SERVE-002, REQ-SERVE-003, REQ-CAPTURE-010, REQ-INST-005.

What this section replaces in round 1: another user of the machine can no longer read the viewer; an idle connection holds the next request for 0.5 s, not 5 s; the three questions under "Needs a decision" are answered by D62 and D63.

## What changed

**1. The join.** One thing kept it from building: `STATUS_NOWHERE` in `tests/cli/table.rs` counted 26 commands, and `sync` and `serve` together make 27. After that every test of the workspace passed except `every_help_fits_on_a_screen` (40 lines), which D63 settles.

**2. The parent (REQ-CAPTURE-010).** The list of commits, the page of a commit and the page of a session say "Started by" with a link to the page of the parent. The page of a session also says how many it started, or that they were not counted because the register is too large. A record of a newer format gives the "may be incomplete" note, under the condition of FORMATS 8. The words come from the same place as those of `transcript` (`render/src/session.rs`, `shown.rs`), whose output is unchanged.

**3. The key (D62).**
- `host/src/random.rs` reads 16 bytes from `/dev/urandom`. Without them `serve` ends with status 2 and prints no address.
- `serve/src/key.rs` is new and does no I/O: the key, its address, its cookie, the comparison and `admitted`. The order is: the three refusals, then the key, then the path.
- `core/src/http` reads `Cookie` and `Authorization`, and has the 401, the two new refusals and the enter path. Two `Cookie` or two `Authorization` headers in one request give 400.
- Readiness is asked without a key, so for a damaged register it now only says "The register cannot be read. Run 'gitregister doctor' to see why." Before, it named the path of what was damaged.

**4. The first byte.** `Limits` has `first_byte` (0.5 s for the viewer). A connection that sent nothing by then is closed without an answer. The 5 s count from the accept.

**5. Two tiers (D63).** A row of `table.rs` has `purpose` and `is_daily`. The headings are "Setting up", "Reading", "Recording", "Sharing", "Checking" and "Called by hooks only".
- `help --all`, `help -a`, `--help --all` and `--all --help` print the same full list.
- `--all` starts with a dash, so it is an option and never a name. `help --all show` is refused, and the sentence names both commands that may have been meant. `gitregister --all` without `help` stays an unknown option.
- The short list ends with one line for each of the two commands. I first had both in one sentence, which was broken in the middle of `git register help --all`, so it could not be copied. The existing test `it_works_under_both_names_and_through_git` found it at the gate; my test filters had left it out.
- The property test of the parser found a mistake of mine here: `--all` before another command stayed in the request next to `--help`. Fixed.

**Outside the packet's file list:** `crates/host/src/{random,lib}.rs`, `crates/cli/src/{machine,parse,help,lib}.rs` and `crates/core/src/http/*`, which your round-2 message needs.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, on the final tree)
- e2e: one test was red at the end of round 2 (`every_command_has_help`, which held the rule that D63 changes). All pass since round 2b.
- tests added:
  - core: `the_page_to_enter_by_sets_a_cookie`, `few_paths_are_open`, and cases in the existing tables
  - host: `nobody_can_guess_them`
  - serve, `tests/key.rs`: `the_key_is_in_a_cookie_or_a_token`, `a_key_that_is_nearly_right_is_wrong`, `the_refusals_have_an_order`, `what_is_open_needs_no_header`, `the_address_has_the_key`
  - serve, `tests/serving.rs`: `a_silent_connection_is_closed`, `nothing_is_learned_without_the_key`, `the_address_gives_the_key`
  - serve, `src/connection.rs`: `a_broken_connection_is_given_up`, `a_silent_client_is_no_error`
  - render: `the_page_of_a_session_says_who_started_it`, `the_pages_of_commits_say_who_started_a_session`
  - cli: `the_pages_say_who_started_a_session`, `each_run_has_its_own_key`, `it_does_not_serve_without_a_key`, `the_commands_are_listed_in_two_tiers`, `the_whole_list_can_be_asked_for`, `every_word_of_the_help_is_printed`
- mutation check, by hand: in `admitted` (`serve/src/key.rs`) I let a request without the key have the answer of its path when that is an error. `the_refusals_have_an_order` and `nothing_is_learned_without_the_key` failed. Restored.
- `cargo mutants`, one run after the other:

| What | Mutants | Not caught |
|---|---|---|
| `crates/serve/src`, all | 62: 50 caught, 2 timeouts, 8 unviable | 2 |
| `host/src/random.rs`, all | 4: 4 caught | 0 |
| `core/src/http`, this round's lines | 40: 35 caught, 5 unviable | 0 |
| render `html/viewer.rs` and `html/viewer/session.rs`, all | 41: 38 caught, 3 unviable | 0 |
| render, this round's lines | 11: 6 caught, 5 unviable | 0 |
| cli, this round's lines (tests `serve::`, `table::`, `parsing::`, `family::`) | 45: 35 caught, 1 timeout, 9 unviable | 0 |
| cli `help.rs`, all, after its correction (tests `table::`, `parsing::`, `binary::`) | 39: 36 caught; the other 3 (`wrap`) caught after `every_word_of_the_help_is_printed` | 0 |

The two that are left change only speed: the size of a read (`connection.rs:16`) and the pause between writes (`:144`). The three mutants after a connection error, open in round 1, are caught now: a listening socket used as a connection gives the same error to every read.

**Changed expectations of existing tests**

| Test | Before | Now | Why |
|---|---|---|---|
| `table.rs`, `STATUS_NOWHERE` | 26 rows | 27 | the join |
| `table.rs`, `a_command_is_known_everywhere_or_nowhere` | the short list has every command | `help --all` has; the short list is checked by name in `the_commands_are_listed_in_two_tiers` | D63 |
| `table.rs`, `every_help_fits_on_a_screen` | fewer than 40 lines, 80 columns | the same, plus 80 columns for the full list | D63 |
| `table.rs`, `the_usage_line_shows_the_arguments` | `Usage: x help [<command>]` | `Usage: x help [<command>] [<options>]` | `help` has options now |
| `parsing.rs` | rows without `purpose`, `is_daily` | with them | new fields |
| core `http_route.rs` | `Sec-Fetch-Site: cross-site` is refused for every path | not for `/-/enter/` | D62 |
| `serving.rs`, `a_request_has_one_deadline` | a client that sends nothing gets 408 | the case sends one letter; silence has its own test | the first byte |
| `serve/endpoints.rs`, `the_two_probes` | readiness says the sentence of the page | the general sentence | asked without a key |
| `serve/binary.rs` | the printed address is `/` | it is `/-/enter/<key>` | D62 |
| e2e `commands.rs`, `every_command_has_help` | `--help` names every command of its table | `help --all` does | D63 |
| tests of `serve` and of the pages | requests without a key; `SessionPage` without `started` | with them | D62, REQ-CAPTURE-010 |

**The refresh and our `Content-Security-Policy`.** The text is `default-src 'none'; style-src 'self'; form-action 'self'; base-uri 'none'; frame-ancestors 'none'`. None of these directives governs where a page navigates: `default-src` is only for what a page loads, and `form-action` only for forms. A `sandbox` directive could stop a refresh, and we have none. So the policy allows it. This is from the text of the policy, not from a browser. The link on the page works without the refresh.

**Hand trial** (before the restart; debug build, scratch home, four sessions, two servers at once, Python's `http.client` and `urllib` with a cookie jar):

| Asked | Answer |
|---|---|
| the printed address | 200, 292 bytes, `Set-Cookie: gitregister-<port>=<key>; Path=/; HttpOnly; SameSite=Strict` |
| `/` with that cookie, then every link on it | 200 each |
| without the key: `/`, a session, one that does not exist, `/nowhere`, the style sheet, two JSON paths | 401 each, `WWW-Authenticate: Bearer`, the same body for all |
| `POST` lookup without the key | 401 |
| a wrong key in the path; the key of the other run | 403 each |
| the key of the other run as a token; the right key under the other port's cookie name | 401 each |
| the printed address with `Sec-Fetch-Site: cross-site` | 200 |
| the printed address with a foreign `Host`; with a foreign `Origin` | 403 each |
| both probes without a key | 200 |
| with the cookie: `/nowhere`; `DELETE /`; foreign `Host`, `Origin`, `Sec-Fetch-Site` | 404; 405; 403 each |
| `Authorization: Bearer <key>` on the three JSON paths | 200 each |
| page of the parent; of the child; of the commit | "started 1 session"; link to `codex:first`; the same link |
| the key in any body, or in a header other than `Set-Cookie` | nowhere |
| a request behind an idle connection | 0.50 s; the idle one was closed with no answer |
| the register moved away: with the key; without; readiness | 503; 401; 503. Nothing was made again |

Files on disk were unchanged, and nothing was written on standard error. I stopped both servers.

## Not done / known gaps

- **Only a browser can show:** that the refresh runs; that the `SameSite=Strict` cookie is kept and sent on it, also when the address was opened from another program or site; that the browser does not keep the address with the key in its history. I expect the first two. A history entry with the key is possible; the key ends with the run.
- The comparison in constant time is by construction (every byte is looked at, `black_box` keeps the compiler from stopping early). No test measures it.
- The address stands in the terminal, and in its scrollback.
- No Linux run (yours).
- `localhost` instead of `127.0.0.1` has its own cookies, so it answers 401 until one enters there too.
- A ledger too large to be read whole still gives 503 for a session ID that was never captured. It is not one sentence to fix: with only a part read, the truth is "cannot be told", and that needs a kind of error that `named.rs` does not have.
- `serve/session.rs` still repeats a little of `transcript.rs`, which I left alone; now also the count of started sessions.
- The link to a parent that was never recorded leads to a 404 page.

## Needs a decision

none. The question about `tests/e2e/tests/commands.rs` was answered: it follows D63.

## Out-of-scope observations

- The refusals of round 1 say "git register serve" and those of this round "gitregister serve". Both work. One name in all of them would be better.
- `status` stands under "Checking". The specification names the headings but not which command goes where; the other placements are mine too.

# Round 3

STATUS: done

The key of the run moves from the cookie into the path of the pages (DECISIONS D64), and four test gaps of the security audit are closed.

What this section replaces in round 2: there is no cookie, no `/-/enter/` path, no enter page and no refresh. A wrong key is 401, never 403. `localhost` needs no entering of its own: the printed address works under both names.

## What changed

- **Address.** `serve` prints `http://127.0.0.1:<port>/<key>/ (read-only; Ctrl-C stops it)`. The pages and the style sheet are below `/<key>/`, the JSON endpoints and the probes stay at the root.
- **`core/src/http/route.rs`.** The paths are now one table, `PATHS`: place (below the key, endpoint, probe), words, methods, and what makes the route. `route` gets a function that knows the key and looks a path up only among the places that this request may see. The key is therefore checked in one place for all pages and in one for all endpoints, not per path.
- **Order.** Form and size, `Host`, `Origin`. Then, with the key as first segment, the rest of the path (404, 405, 400), and `Sec-Fetch-Site` is not looked at. For every other path 401, except a probe or an endpoint with the right Bearer key; for these two `Sec-Fetch-Site` is judged last.
- **Comparison** (`serve/src/key.rs`). It always looks at all 32 digits of the own key, whatever is given; a missing byte counts as 0, and the difference in length goes into the same result. `black_box` keeps the compiler from stopping early. What still depends on the length given is work before it that knows nothing of the key: reading the request and finding the first `/`.
- **Pages.** `html/page.rs` knows how deep a page lies: the list writes `./`, the pages of a commit and of a session `../../`. All links, the form and the style sheet go through that. Render never sees the key.
- **Removed:** `enter.html`, `ENTER`, `entering_head`, `Open`, `Route::Enter`, `Refusal::WrongKey`, the `cookie` field of a request.
- **Sentences.** Every refusal that can only be helped by the first page ends with "Open the address that 'gitregister serve' printed." This replaces "git register serve" in the refusals, and "Start at '/'", which would lead to a 401 now. `help serve` says that the next run has another key, and that a program takes the key from the address.

New file, not tracked by Git yet: `crates/cli/tests/cli/serve/links.rs`. Deleted: `crates/render/src/html/viewer/enter.html`.

## Evidence

- `scripts/gate fast`: `RESULT: PASS`.
- `cargo build --workspace`, then the whole end-to-end package: exit 0, 20 test programs ok.
- `cargo mutants` on this round's lines: `serve/src/key.rs` 12 (11 caught, 1 unviable), core 38 (32 caught, 6 unviable), render 17 (13 caught, 4 unviable). None missed. Not run on the lines of `crates/cli/src`, where only sentences and one match arm changed.

**Tests for the audit's findings**

| Asked | Test |
|---|---|
| B1, every path and method without the key | `serving.rs`, `nothing_is_learned_without_the_key`: every row of `PATHS`, 8 methods; no key, a key wrong in one digit, a part of it, in upper case, one digit too long; for the header a wrong one, upper case, a part, `Bearer` alone, `Basic`, a cookie. The same 401 bytes each time (to `HEAD` the same head), and a handler that panics when asked. `every_path_is_answered_with_the_key` shows that the same paths are answered with it |
| B2, no cookie | `no_answer_sets_a_cookie_or_holds_the_key`: 200, 400, 401, 403, 404, 405, 408, 413, 431, 503. The cookie with the right key is a case of B1 |
| B3, the key is nowhere, and links work | `serve/links.rs`: a crawl from the printed address by every link and form, with 51 commits, and once more from `/<key>/view/session/my-agent:..run.4`. In addition every answer that any test of `serve` in the cli reads is checked for the key and for a cookie |
| B4, nothing on standard error | `binary.rs`, `the_program_serves`: both streams are read to their end after the requests |
| B5, no hanging | `binary.rs`, `a_port_that_is_taken_is_refused`: the built program on a taken port. The test waits for a first line or for the end, whichever comes, so a server on every address fails it at once. It has no time limit of its own: a program that neither prints nor ends would still hang it |
| B6, `Sec-Fetch-Site` | `key.rs`, `a_link_from_elsewhere_leads_to_a_page`; also `the_program_serves` and `what_comes_from_elsewhere_is_refused` |

A native session ID cannot have a colon, so the one that every key has is the only one there can be; the dots stand right after it.

**Mutation check by hand** (each put back; the diff was the same bytes afterwards)

| Broken | Failed |
|---|---|
| check off for `/view/commit/<id>` below a wrong first segment (`route.rs`) | `nothing_is_learned_without_the_key` and 2 more |
| that path served from the root without a key | the same and 4 more |
| check off for `GET /commits/<id>`; the same row made a probe | the same and 4 more, each |
| `Sec-Fetch-Site` not judged at an endpoint | 4 tests, `a_link_from_elsewhere_leads_to_a_page` among them |
| the search form with an absolute address | the crawl and 4 tests of render |
| `../` instead of `../../` | the crawl |
| `Set-Cookie` put back into every answer | `no_answer_sets_a_cookie_or_holds_the_key` and 3 more |
| the key printed into each body | 30 tests, the crawl and `no_answer_…` among them |
| listening on every address | `a_port_that_is_taken_is_refused`, without hanging |
| a word on standard error | `the_program_serves` |

**Changed expectations of existing tests**

| Test | Before | Now | Why |
|---|---|---|---|
| core `http_route.rs`, rows of pages | at the root | below the key | D64 |
| core `a_path_that_is_not_in_the_table_is_not_found` | 404 at the root | 404 below the key; at the root 401, but 404 for a wrong name at an endpoint, asked with the key | the order in 5.12 |
| core `a_request_from_elsewhere_is_refused` | `Sec-Fetch-Site` refused on every path | not below the key; without the key the 401 comes first | the same |
| core `http_request.rs` | `Cookie` is read; the enter page sets one | neither exists; the test of the enter page is removed | D64 |
| `key.rs`, `serving.rs` | cookie or Bearer, for any path | path for pages, Bearer for endpoints; `the_address_gives_the_key` is removed, a wrong key is 401 | D64 |
| render tests, `inert.rs` | addresses begin with `/` | with `./` or `../../`; one from the root is now a problem that the check has to find | A3 |
| `serve/pages.rs` | "start at '/'"; `/view/…` | "Open the address that …"; relative | A3, A6 |
| `serve/still.rs`, `what_keeps_it_from_starting` | also has the taken port | that part is in `binary.rs` | B5 |
| `serve/binary.rs` | enters and keeps a cookie | opens the printed address | D64 |

**Hand trial** (debug build, scratch home, four sessions of which one is elsewhere, two viewers and one plain server of mine, all on 127.0.0.1)

| Asked | Answer |
|---|---|
| the printed address, then every link from there with `urllib` | 11 addresses, 200 each, all below the printed one |
| the plain server on another port, with the same cookie jar after the visit | got `Accept-Encoding`, `Host`, `User-Agent`, `Connection`; nothing of the key; the jar was empty. As a control, a cookie that the plain server set did come back to it |
| `/`, pages, assets and `/-/enter/<key>` at the root, endpoints without a header, `DELETE /`, the lookup | 401, the same bytes |
| the same path below the other run's key; that key as Bearer; `Basic`; upper case; 31 digits; the old cookie | 401, the same bytes |
| the right key with `cross-site`; `/nowhere`; `DELETE`; foreign `Host`, `Origin` | 200; 404; 405; 403 each |
| the three endpoints with Bearer; one with `cross-site` too | 200; 403 |
| the key in any body or header; `Set-Cookie` | nowhere; none |
| a second viewer on the taken port | status 2 and one sentence |

Files on disk were unchanged. Both viewers wrote nothing after their line and nothing on standard error. I stopped them by their process IDs.

## Not done / known gaps

- Not looked at in a real browser this round. The links were resolved by my own reading of RFC 3986 in the test and by Python's `urljoin` in the trial.
- No test measures the time of the comparison; it holds by construction.
- `/<key>` without the slash at its end is 404, with the sentence that says to open the printed address. A redirect would need a header that holds the key.
- No Linux run.
- On a Mac the check of other addresses in `the_program_serves` cannot see a server on every IPv4 address, because 127.0.0.2 does not exist there. The taken port shows it.
- The page of a session whose parent was never recorded still links to a 404 (decided earlier).

## Needs a decision

- **A probe with `Sec-Fetch-Site: cross-site`** is 403, as before. Your message says "the two probes need nothing", 5.12 says that the endpoints at the root keep the refusal and counts the probes among them. I followed 5.12. If the probes should answer, it is one condition in `route.rs` and its tests.

## Out-of-scope observations

- 5.12 lists `Sec-Fetch-Site` among the refusals that come before the key. Your order gives 401 first when an endpoint is asked without the key, and the code does that. The bullet could say so.

# Round 3b

STATUS: done

On `b201f40`: `crates/cli/src/table.rs`, `crates/cli/tests/cli/table.rs` and this report. No behaviour changed.

`help serve` has one more paragraph (27 lines in all, each under 80 columns): "Open the address as it is printed, with 127.0.0.1 and not localhost: that name can also lead to a server of another user. To read from another machine, forward the port to 127.0.0.1 too: 'ssh -L 7788:127.0.0.1:7788 <host>'."

The new test `the_help_of_serve_names_the_address` holds the first sentence, that "localhost" stands there once and only in it, and that the `ssh` command is on one line and so can be copied. It failed before the paragraph was there, and again with `localhost` as the far end in the command (put back).

Decided by the architect: a probe with `Sec-Fetch-Site` of another site stays 403, and `/<key>` without the slash stays 404. That answers the question of round 3.

Evidence: `scripts/gate fast` `RESULT: PASS`; the cli tests `serve::`, `table::`, `parsing::`, `binary::` and `family::`, 69 passed; e2e `commands`, 27 passed. The rest of the end-to-end tests was not run again. The `ssh` command itself was not tried.

Seen on the way: the two ports of a forward have to be the same number, as in the example, because the viewer compares the port in `Host` with its own. With another one the answer is 403, and its sentence names the port of the viewer.
