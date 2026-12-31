PACKET: M6-6
STATUS: partial
REQS: REQ-SERVE-001, REQ-SERVE-003, REQ-NFR-008

## What changed

- The history and commit renderers group sessions under their commit. The session heading uses a title or prompt, with the key as a fallback. Each nonzero count opens the corresponding log filter when the manifest is local and in a supported format. The history does not read transcript bodies.
- The reader separates agent, model, elapsed time, steps and linked commits from recording details. A long title has a short heading and its full text in the details. Unavailable transcripts and divergent captures remain visible. The reader still shares entry rendering with the standalone export.
- The viewer stylesheet embeds the four Blood 1.000 WOFF2 files and their OFL notice. The HTTP policy allows data URLs for fonts. The renderer and HTTP tests check the exact resources and policy.
- D113 records the design circle's two unanimous decisions.

## Evidence

- New checks include `counts_only_link_to_readable_entries`, `unknown_transcript_formats_offer_no_log_filters`, `a_filtered_reader_still_describes_the_whole_session`, `a_long_title_uses_a_short_heading` and `session_links_name_the_work_and_details_explain_the_link`.
- In isolated mutations, a zero-count link failed `counts_only_link_to_readable_entries`, changing the fold threshold from `>` to `==` failed `a_long_session_keeps_all_commit_links_in_a_disclosure` and a changed font byte failed `the_style_sheet_loads_nothing`.
- Used the tool versions from `flake.lock` through `nix shell`. The nested sandbox could not start `nix develop`. The integrated tests used an unoptimised debug build.
- All 165 viewer checks passed. These comprise 59 renderer, 36 CLI, 44 end-to-end, 10 HTTP request and 16 server tests. Two assertions about the reading order of commit subjects, hashes and session keys failed on the first CLI run. Both now check the new order and the 36 passed on rerun.
- Chromium loaded all four font faces from the compiled viewer. The synthetic Git fixture included a named session, sessions with just a prompt, several sessions under one commit, an uncaptured session, long Unicode text and an unbroken subject. Nine views fit at 15 widths from 320 to 1500 pixels. Checked both colour schemes, keyboard navigation, print layout, filtering from a count, a match inside a collapsed result and navigation to the fifth of 11 matches. No external requests or console errors.
- Formatting, workspace Clippy with warnings denied, dependency, source, perimeter, requirements, shell and repository checks passed.

## Not done / known gaps
All 36 protocol configurations passed with a longer timeout. A separate process-cleanup test failed because the container's init left an exited process listed. It passed both in isolation and during a rerun with a temporary child subreaper. The owner requested a push before the repository-wide test run finished. The checks above ran on the original checkout at `c90b674` with the viewer changes applied.

## Needs a decision
None.

## Out-of-scope observations
None.

GATE-BLOCKED: The repository-wide test run was interrupted before completion.
