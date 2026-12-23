# M2-5a-render-pages: a session as Markdown and as an HTML page

Milestone: M2    Agent: implementer    Depends on: M2-4-adapter-generic (accepted). Runs beside M2-3-cli, in a copy of the repository of its own.

## Goal

Two pure functions in `render` that write one session, with or without its transcript, as Markdown and as a self-contained HTML page. `transcript --format markdown|html` (M2-5b), the forge comments (M6) and the local viewer (M6) call them. A person who opens the HTML page of a three-hour session should find their way in it; a transcript written by an attacker must not be able to do anything in either format.

## Requirements

- REQ-QUERY-005 (the Markdown and HTML forms, and the kind filter).
- REQ-NFR-008: text is escaped for the place it is printed.
- REQ-NFR-006: nothing here logs or prints content on its own; errors name lines and sizes, never text.

Read: ARCHITECTURE §7.6 (new; this packet is that section), §7.2; FORMATS §5.2 (the view: these pages show the same facts); `crates/adapters/src/view.rs`, `entry.rs` and `facts.rs` (the types you render, and `write_view` as the model for a writer that reads entries lazily); the report of M2-4-adapter-generic.

## Design

### Interface

In `crates/render`: `markdown::write_session` and `html::write_session` (names are yours to improve), each taking the manifest, the linked commits, the entries or none, options, and a `fmt::Write`. Options: the kinds to show; for Markdown the largest size of one block (none = no cut). `render` gains a dependency on `register-adapters` (allowed: ARCHITECTURE §2: dependencies point downwards in the list, and `adapters` stands above `render`, so `render` may use it).

The active time must be the one the view shows. `adapters::view::active_millis` is private today: do not copy it. List under "Needs a decision" what you need made public, and until then take the value as an argument.

What is shared by the two formats (the replacement of invisible characters, the order and wording of the facts, the labels of kinds and statuses) is one module that both use, so that the two cannot drift apart.

### Markdown

As §7.6 says. Details to settle and test:

- The code span: CommonMark strips one space on each side when both are there and the content is not all spaces; so content that starts or ends with a backtick or a space gets one space on each side. Content of spaces only, or empty, is shown by a word of ours.
- The fenced block: content that ends without a line feed gets one; the closing fence is on a line of its own. A line of the content that is only backticks, as many as the fence or more, must not exist: that is what "longer than the longest run" gives. Check also tildes (no effect inside a backtick fence) and indentation (a fence indented by four spaces inside a list item is not a fence: do not put blocks inside list items).
- The arguments of a tool call: compact JSON as the view writes it, in a `json` block. They are untrusted like everything else.
- Structure: a title line (the title in a code span, or the session key), the facts as a list, the linked commits (abbreviated to 12 digits, in code spans), then one section per entry with a heading of ours (`Prompt`, `Tool call`, `Response`, a number, and the time when there is one), then the text. A tool call: name and summary in spans, status as a word, files written as a list of spans, arguments and result as blocks.
- With a size per block, the cut is at a character boundary, the fence is still right for the part that is shown, and the line of ours gives the number of bytes left out.

### HTML

As §7.6 says. Details:

- The document starts with `<!doctype html>`, has `lang="en"` on `html` (our words are English), `<meta charset="utf-8">` first in `head`, the CSP `meta`, `<meta name="referrer" content="no-referrer">`, a `title` (the session title or key, escaped), one `style`.
- Texts in `pre` with `dir="auto"`, wrapped by style, not by changing the text.
- Each entry is an `article` with a class of ours for its kind and `id="e<n>"`, and a link of ours to itself (`href="#e<n>"`), so a person can point at an entry. These are the only links.
- The filter: three checkboxes before the entries and rules of the form `#show-tool:not(:checked) ~ … .tool { display: none }`. Without styles everything is shown.
- Colours pass WCAG AA contrast in both settings (state the pairs and ratios in the report); focus is visible; nothing depends on colour alone (status is also a word).
- The style sheet is ours and fixed: no untrusted string reaches it. Keep it small (under 6 KiB) and readable in the source.

### Tests

1. **Hostile strings, by reference programs.** A generator of strings made from the pieces that matter (backtick runs of every length up to 8, fences, tildes, `|`, `<script>`, `</pre>`, `</style>`, `-->`, `&amp;`, `&#x3c;`, quotes, `@name`, `#1`, `!1`, `https://…`, `www.…`, `:emoji:`, HTML comments, CR, LF, tabs, runs of spaces, every C0 and C1 control, the direction controls, U+2028, U+FEFF, NUL, unpaired combining marks, 4-byte characters, strings of only spaces, empty strings) puts one in every position (title, provider fields, model, each text, tool name, summary, each argument key and value, result, file path, working directory, entry ID).
   - Markdown: run `cmark-gfm --unsafe -e autolink -e table -e strikethrough -e tagfilter -e tasklist -t xml` on the output (it is in the dev shell; run it from the test with a path found on `PATH`, input on standard input) and check on its XML: no `link`, `image`, `html_block`, `html_inline`, `table` node; every `code` and `code_block` node's text is exactly the expected string (after the replacement rule and, for spans, the line rule); headings and list items hold only our words and code spans; the number of nodes is the expected one.
   - HTML: run `python3 -I` with a script of yours kept in `crates/render/tests/` (standard library only, `html.parser`), which prints the events; check that the tags are exactly our structure with our attributes, that no tag, attribute or comment comes from a string, and that the text events between them are exactly the expected strings. Check also by a scanner in the test itself that `<` appears only where one of our tags starts.
2. **Fixed pages.** For each fixture of `crates/adapters/tests/fixtures/` that has a view, the Markdown and the HTML are files beside the test, compared byte for byte (so a change of the pages is seen in review). The summary form (no entries) has its own two files.
3. **Same facts as the view.** For generated sessions, every fact that `write_view` gives (parse its JSON with `core::json`) is in the Markdown and in the HTML, and the number of entries is the same.
4. **The filter.** Each of the seven non-empty sets of kinds; the line that says a filter is on.
5. **Size.** A generated transcript of 30 MiB: time and peak memory of each format (release build), in the report. Writing must not hold the output: test with a `fmt::Write` that counts and drops.
6. No panic: the lints of the pure crates are on; a property test feeds arbitrary entries (any strings, any times, absent fields).

Mutation testing of the new modules leaves no surviving mutant, or each is listed with its reason.

## Files

May create or change: `crates/render/**` (not `src/terminal.rs` and not `tests/terminal*`, which belong to M2-3; in `src/lib.rs` only add your module lines), `Cargo.lock` if the new dependency changes it.
Must not change: every other crate, specification, scripts, flake.

## Acceptance

1. `scripts/gate fast` prints `RESULT: PASS` in your copy.
2. The report shows the Markdown and the HTML of the example of FORMATS §5.1 (the files of test 2 are enough: name them), the contrast ratios, the measurements, and the survivors of mutation testing.
3. The report lists every place where an untrusted string enters the output and which function writes it, so that a reviewer can check the list against the code.

## Out of scope

The text form for the terminal and the `transcript` command (M2-5b). Lists of sessions and of a commit's links (M2-5b). Forge comments and the viewer (M6). Syntax colouring, rendering Markdown that a response contains, images, links made from addresses in text.
