# Called by check_demo.py with the temporary world, captures and destination.
import html, os, sys
from pathlib import Path

world, out, page = (os.path.abspath(a) for a in sys.argv[1:4])
os.makedirs(page, exist_ok=False)
WIDTH = 132


def lines(n):
    text = open(os.path.join(out, n + ".txt")).read().replace(world, "~/gr-demo")
    return text.rstrip("\n").split("\n")


def block(*parts):
    """A terminal: each part is (capture name, first line, last line) or a capture name; the lines count from 1 after the command."""
    rows = []
    for part in parts:
        n, first, last = part if isinstance(part, tuple) else (part, 1, None)
        all_lines = lines(n)
        command, body = all_lines[0], all_lines[1:]
        status = body.pop() if body and body[-1].startswith("[status ") else "[status 0]"
        if rows:
            rows.append("")
        if first == 1:
            rows.append('<span class="cmd">%s</span>' % html.escape(command))
        else:
            rows.append('<span class="cmd">%s</span>' % html.escape(command))
            rows.append('<span class="dim">⋮</span>')
        chosen = body[first - 1:last]
        for row in chosen:
            row = row.replace("\t", "  ")
            if len(row) > WIDTH:
                row = row[:WIDTH - 1] + "…"
            row = html.escape(row).replace("[REDACTED:gitlab-token]", "<mark>[REDACTED:gitlab-token]</mark>")
            rows.append(row)
        if last is not None and last < len(body):
            rows.append('<span class="dim">⋮</span>')
        if status != "[status 0]":
            rows.append('<span class="dim">exit status %s</span>' % html.escape(status[8:-1]))
    return '<pre class="term" tabindex="0"><code>%s</code></pre>' % "\n".join(rows)


transcript = open(os.path.join(out, "transcript.html")).read().replace(world, "~/gr-demo")
assert "/Users/" not in transcript
open(os.path.join(page, "transcript.html"), "w").write(transcript)

PAGE = r'''<!DOCTYPE html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>gitregister walk-through</title>
<meta name="description" content="Follow one agent-assisted commit through a rewrite, a private Git store, a second clone and a purge.">
<style>
/* Layout: one reading column; terminal blocks are the evidence and run a little wider than the prose. */
:root {
  --paper: #f4f6f3;
  --panel: #ffffff;
  --ink: #16201c;
  --muted: #586760;
  --accent: #0b6b5d;
  --rule: #cfd8d3;
  --term: #111c18;
  --term-ink: #d9e5df;
  --term-dim: #86998f;
  --term-cmd: #8fe3cf;
  --mark: #f2c66b;
  --display: "IBM Plex Sans Condensed", "IBM Plex Sans", "Helvetica Neue", Arial, sans-serif;
  --body: "IBM Plex Sans", "Helvetica Neue", Arial, sans-serif;
  --mono: "IBM Plex Mono", ui-monospace, SFMono-Regular, Menlo, Consolas, monospace;
}
@media (prefers-color-scheme: dark) {
  :root:not([data-theme="light"]) {
    color-scheme: dark;
    --paper: #0f1513; --panel: #161e1b; --ink: #e1e9e5; --muted: #98a79f; --accent: #62d2ba; --rule: #2b3732; --term: #090d0c;
  }
}
:root[data-theme="dark"] {
  color-scheme: dark;
  --paper: #0f1513; --panel: #161e1b; --ink: #e1e9e5; --muted: #98a79f; --accent: #62d2ba; --rule: #2b3732; --term: #090d0c;
}
* { box-sizing: border-box; }
html { -webkit-text-size-adjust: 100%; }
body { margin: 0; background: var(--paper); color: var(--ink); font: 400 1.0625rem/1.6 var(--body); }
main { max-width: 62rem; margin: 0 auto; padding: 3rem 1.25rem 4rem; display: flex; flex-direction: column; gap: 3.25rem; }
p, li { max-width: 66ch; }
p { margin: 0; }
a { color: var(--accent); }
:focus-visible { outline: 3px solid var(--accent); outline-offset: 2px; }
code { font: 0.92em var(--mono); }
h1, h2, h3 { font-family: var(--display); font-weight: 600; text-wrap: balance; margin: 0; }
h1 { font-size: 2.6rem; line-height: 1.05; letter-spacing: -0.01em; }
h2 { font-size: 1.55rem; line-height: 1.2; }
h3 { font-size: 1.2rem; line-height: 1.25; }
header { display: flex; flex-direction: column; gap: 1.1rem; }
.lede { font-size: 1.3rem; line-height: 1.45; max-width: 44ch; }
.facts { display: flex; flex-wrap: wrap; gap: 0.5rem 0.6rem; margin: 0; padding: 0; list-style: none; }
.facts li { border: 1px solid var(--rule); border-radius: 999px; padding: 0.15rem 0.75rem; font-size: 0.9rem; color: var(--muted); background: var(--panel); }
.note { border-left: 3px solid var(--accent); padding: 0.1rem 0 0.1rem 1rem; color: var(--muted); font-size: 0.97rem; display: flex; flex-direction: column; gap: 0.5rem; }
section { display: flex; flex-direction: column; gap: 1.25rem; }
.steps { display: flex; flex-direction: column; gap: 2.75rem; margin: 0; padding: 0; list-style: none; counter-reset: step; }
.steps > li { max-width: none; display: flex; flex-direction: column; gap: 0.8rem; counter-increment: step; min-width: 0; }
.steps h3::before { content: counter(step) "  "; color: var(--accent); font-variant-numeric: tabular-nums; white-space: pre; }
.term { margin: 0; background: var(--term); color: var(--term-ink); border-radius: 8px; padding: 1rem 1.1rem; overflow-x: auto; font: 400 0.8rem/1.55 var(--mono); tab-size: 2; }
.term code { font: inherit; }
.term .cmd { color: var(--term-cmd); font-weight: 500; }
.term .dim { color: var(--term-dim); }
.term mark { background: var(--mark); color: #1d1500; border-radius: 3px; padding: 0 0.2em; }
.caption { color: var(--muted); font-size: 0.97rem; }
.frame { border: 1px solid var(--rule); border-radius: 8px; overflow: hidden; background: var(--panel); }
.frame p { max-width: none; margin: 0; padding: 0.4rem 0.9rem; border-bottom: 1px solid var(--rule); font: 0.8rem var(--mono); color: var(--muted); }
.frame iframe { display: block; width: 100%; height: 34rem; border: 0; background: #fff; }
.grid { display: grid; grid-template-columns: repeat(auto-fit, minmax(17rem, 1fr)); gap: 1.5rem 2.5rem; }
.grid div { display: flex; flex-direction: column; gap: 0.35rem; min-width: 0; }
.grid h3 { font-size: 1.05rem; }
.grid p { font-size: 0.99rem; }
ul.plain { margin: 0; padding-left: 1.2rem; display: flex; flex-direction: column; gap: 0.45rem; }
footer { color: var(--muted); font-size: 0.9rem; border-top: 1px solid var(--rule); padding-top: 1rem; }
@media (max-width: 30rem) { h1 { font-size: 2.1rem; } .lede { font-size: 1.15rem; } }
</style>
</head>
<body>
<main>
<header>
  <h1>gitregister</h1>
  <p class="lede">Which agent session produced this commit, and what did it do there?</p>
  <p>Git hooks and agent hooks record work in a private store inside <code>.git</code>. You choose which remotes, if any, receive links or transcripts. A plain Git server can store both under <code>refs/register/</code>.</p>
  <ul class="facts">
    <li>Two local clones</li>
    <li>One bare Git remote</li>
    <li>Two synthetic sessions and a sub-agent</li>
  </ul>
  <div class="note">
    <p>This independent project uses public information about GitLab’s GitRegister. The example runs offline. The forge client reads a local fixture and has no permission to post.</p>
    <p>These terminal excerpts come from one checked run. The sessions and token are invented. Paths are shortened and long lines are cut.</p>
    __VERSION__
  </div>
</header>
<section aria-labelledby="walk">
  <h2 id="walk">A change to a small cache</h2>
  <ol class="steps">
    <li>
      <h3>From the commit to the session</h3>
      <p>The author installed the hooks with <code>git register init</code>. An agent fixed an eviction bug. A second session added expiry and asked a sub-agent to write tests. A person amended the expiry commit and then updated the README by hand.</p>
      __LOG__
    </li>
    <li>
      <h3>What survived the amend?</h3>
      <p>The link says which files the session edited and how the rewrite led to this commit.</p>
      __SHOW__
      <p><code>blame</code> gives each line its commit and sessions. <code>why</code> looks for the editing call behind one line.</p>
      __BLAME__
    </li>
    <li>
      <h3>Read what the agent did</h3>
      <p>A command in the transcript printed a URL containing a token. Gitregister replaced the token before writing its snapshot. The page below comes from <code>git register transcript --format html</code>.</p>
      __TRANSCRIPT__
      <div class="frame">
        <p><a href="transcript.html">Open the full redacted transcript</a></p>
        <iframe src="transcript.html" title="Redacted transcript of the expiry change" loading="lazy"></iframe>
      </div>
    </li>
    <li>
      <h3>Share the expiry link and keep other sessions private</h3>
      <p>The author marks the bug fix and sub-agent private, pushes the code and shares the ledger. The ledger carries link evidence for the expiry commit. No transcript goes to the remote.</p>
      __SHARE__
    </li>
    <li>
      <h3>What can a teammate see?</h3>
      <p>The second clone can see the link. Both attempts to fetch text fail, as expected.</p>
      __TEAMMATE__
      <p>The author now allows the expiry session and enables transcript sharing on this remote. This setting applies to <em>all</em> eligible sessions.</p>
      __ALLOW__
      <p>Back in the second clone the private session is still unavailable. The other transcript arrives on demand. The example compares every byte of the two redacted snapshots.</p>
      __RECEIVED__
    </li>
    <li>
      <h3>Check the evidence</h3>
      <p>The teammate checks the expiry commit against two policies. The transcript policy reads the fetched copy. Store verification checks local session heads, so its content row says “not checked” in this clone. The author previews one merge request comment with a read-only GitLab fixture. No transcript text goes into that comment.</p>
      __VERIFY__
      __COMMENT__
    </li>
    <li>
      <h3>Remove the shared session</h3>
      <p>The author previews deletion and runs <code>git register purge</code> on the expiry session. The teammate then picks up the deletion and cannot fetch that transcript again.</p>
      __PURGE__
      <p>This removes Gitregister’s references. The agent’s original log, copies made elsewhere and objects a server retains can still exist.</p>
    </li>
  </ol>
</section>
<footer>Generated locally by <code>scripts/demo</code>. The demo makes no live forge requests.</footer>
</main>
</body>
</html>
'''
token_line = next(i for i, row in enumerate(lines("text")) if "[REDACTED:gitlab-token]" in row)
parts = {
    "__VERSION__": block("version", "git-version") + '<p class="caption">gitregister binary SHA-256 <code>' +
                   html.escape((Path(out) / "binary.sha256").read_text()) + '</code></p>',
    "__LOG__": block("commits", "log"),
    "__SHOW__": block("show"),
    "__TRANSCRIPT__": block(("text", 1, 17), ("text", token_line - 2, token_line + 3)),
    "__BLAME__": block(("blame", 1, 12), "why"),
    "__SHARE__": block("private", "child", "push", "ledger", "sync"),
    "__TEAMMATE__": block("clone", "init", "fetch", "peer", "refused", "metadata"),
    "__ALLOW__": block("allow", "all", "send", "refs"),
    "__RECEIVED__": block("still-private", ("received", 1, 7)) + '<p class="caption">' +
                    html.escape((Path(out) / "matched.txt").read_text()) + '</p>',
    "__VERIFY__": block("check", "verify"),
    "__COMMENT__": block("comment"),
    "__PURGE__": block("preview", "purged", "tombstone", "gone"),
}
for key, value in parts.items():
    assert PAGE.count(key) == 1, key
    PAGE = PAGE.replace(key, value)
assert "/Users/" not in PAGE and world not in PAGE
assert "glpat-" not in PAGE + transcript
open(os.path.join(page, "index.html"), "w").write(PAGE)
print("Walk-through written to", os.path.join(page, "index.html"), flush=True)
