# M6-7. Reading commits and sessions
Milestone M6 · Implementation and acceptance

## Goal
A reviewer can choose the right session from the history and read its first entry without scrolling past a list of identifiers.

## Requirements
- REQ-SERVE-001. Read-only history, session facts, filters and search.
- REQ-SERVE-003 and REQ-NFR-008. Keep untrusted content inert and legible. No external resources.

## Design
ARCHITECTURE §5.12 and D115. Use a borderless, responsive light and dark design. Show intent once, starting with a recorded title or opening prompt if available. Group sessions by commit, retain the evidence and key under a disclosure and keep unavailable or divergent states visible. Separate useful session facts from technical detail and distinguish active and elapsed time. Preserve standalone exports, relative links, history order, filters, search and pagination.

## Model
None. Rendering changes no stored state or protocol steps.

## Files and acceptance
1. List and commit. Viewer commit rendering and its render tests. Verify the purpose, counts, evidence, hierarchy and fallbacks for multiple and missing sessions.
2. Reader. Viewer session rendering, its render tests and related CLI presentation tests. Check facts, disclosures, transcript parity and navigation.
3. Type and presentation. Shared viewer markup, CSS, Blood assets and licence, HTTP policy and corresponding tests. Allow only the bundled font payloads in the stylesheet. Check both palettes and keyboard focus.
4. Integration. Viewer test allowlists, CLI and end-to-end viewer tests. Check the running viewer with real Git and synthetic transcripts at desktop and phone widths. Run scripts/gate fast and viewer tests.

## Out of scope
Changing the read API, fetching transcript data, new commands, script, or new dependencies.
