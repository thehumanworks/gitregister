# Writes the walk-through page from what capture.sh kept. python3 -I build_page.py <world> <output of capture.sh> <page dir>
import html, os, sys

world, out, page = (os.path.abspath(a) for a in sys.argv[1:4])
os.makedirs(page, exist_ok=True)
WIDTH = 132


def lines(n):
    text = open(os.path.join(out, "%02d.txt" % n)).read().replace(world, "~/gr-demo")
    return text.rstrip("\n").split("\n")


def block(*parts):
    """A terminal: each part is (file number, first line, last line) or a file number; the lines count from 1 after the command."""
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
<meta name="claude:search" content="A walk-through of gitregister, a command-line tool that records AI coding-agent sessions and links them to the Git commits they produced. The page shows what the tool prints in a scratch repository, step by step in terminal blocks: the log with sessions, why a commit is linked, a transcript with a redacted token, sharing with a remote, and a teammate's clone. It also says how the tool is built and what is not built yet.">
<link rel="preconnect" href="https://fonts.googleapis.com">
<link rel="stylesheet" href="https://fonts.googleapis.com/css2?family=IBM+Plex+Mono:wght@400;500&family=IBM+Plex+Sans:wght@400;500;600&family=IBM+Plex+Sans+Condensed:wght@600&display=swap">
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
  <p>gitregister records the sessions of AI coding agents (prompts, tool calls, answers) and links them to the Git commits they produced. The records live in Git itself: a private store inside <code>.git</code>, shared only when you say so, as <code>refs/register/*</code> on an ordinary remote. There is no server to run.</p>
  <ul class="facts">
    <li>27 of 35 commands work today</li>
    <li>Claude Code and Codex recorded in real runs</li>
    <li>Rust, standard library only</li>
    <li>macOS and Linux</li>
  </ul>
  <div class="note">
    <p>An independent project. It is modelled on what GitLab has published about its GitRegister service (merge requests, an epic, a job advertisement) and offers the same read endpoints as far as those sources show them. It is not a GitLab product, and nobody at GitLab has reviewed it.</p>
    <p>Every terminal block below is what the build of 26 December 2026 printed in a scratch repository. The two agent sessions in that repository are invented for this page, and so is the token. Paths are shortened and long lines are cut.</p>
  </div>
</header>

<section aria-labelledby="walk">
  <h2 id="walk">A walk through one small repository</h2>
  <ol class="steps">
    <li>
      <h3>Nothing to type</h3>
      <p><code>gitregister init</code> installs hooks for Git and for the agent. After that the agent works and commits as usual. The log then says which commits had a session.</p>
      __LOG__
      <p class="caption">Two commits came out of agent sessions, the second with a sub-agent. Two were typed by a person.</p>
    </li>
    <li>
      <h3>Why it says so</h3>
      <p>Each link carries its evidence. Here the session edited a file of the commit. The person then amended the commit, and the link followed the rewrite.</p>
      __SHOW__
    </li>
    <li>
      <h3>What the agent did</h3>
      <p>The transcript is kept with the commit's history. The agent printed a remote URL that held a token. The token was replaced before anything was written to disk.</p>
      __TRANSCRIPT__
    </li>
    <li>
      <h3>Line by line</h3>
      <p><code>blame</code> gives each line its commit and the sessions of that commit.</p>
      __BLAME__
    </li>
    <li>
      <h3>The same session as a page</h3>
      <p><code>gitregister transcript --format html</code> writes one file that needs nothing else: no script, no request to anywhere. This is that file. <code>gitregister serve</code> shows commits, sessions and a search in a viewer on 127.0.0.1.</p>
      <div class="frame">
        <p>transcript.html, as the tool wrote it</p>
        <iframe src="transcript.html" title="The transcript page that gitregister wrote for the second session" loading="lazy"></iframe>
      </div>
    </li>
    <li>
      <h3>Sharing is a decision for each remote</h3>
      <p>Nothing leaves the clone until a remote is shared. One session can be held back. A dry run lists what would go and what is held back, with the reason.</p>
      __SHARE__
      <p class="caption">The records of the commit from before the amend stay behind: that commit is not on the remote. On the remote the register is two kinds of ordinary refs.</p>
    </li>
    <li>
      <h3>In a teammate's clone</h3>
      <p>A clone that never saw the session gets the same answer after one <code>sync</code>.</p>
      __TEAMMATE__
      <p class="caption">The links arrive with the ledger. Fetching the text of a transcript on demand is not built yet.</p>
    </li>
    <li>
      <h3>Can it be believed</h3>
      <p>Records are named by the hash of their content, and the ledger is a chain of commits. <code>verify</code> checks all of it.</p>
      __VERIFY__
    </li>
  </ol>
</section>

<section aria-labelledby="built">
  <h2 id="built">How it is built</h2>
  <div class="grid">
    <div><h3>Plain Rust, nothing borrowed</h3><p>No third-party crates and no <code>unsafe</code>. A check refuses both on every change. JSON, SHA-256 and the HTTP of the viewer are written here.</p></div>
    <div><h3>A pure core and a thin shell</h3><p>Parsing, the ledger, link decisions and rendering do no I/O and cannot panic. One crate runs Git, reads files and the clock.</p></div>
    <div><h3>Tests against real Git</h3><p>About 3,000 unit, property and end-to-end tests, run with Git 2.34 and 2.56, on macOS and on Linux.</p></div>
    <div><h3>Proofs beside the product</h3><p>82 Kani harnesses model-check the kernel: the canonical codec, SHA-256, the union of two ledgers, redaction. Mutation testing checks the tests.</p></div>
    <div><h3>Every tool pinned</h3><p>Compiler, Git versions, model checker and linters come from one Nix flake.</p></div>
    <div><h3>Written by agents, held to a specification</h3><p>An architect session writes requirements and one-page task packets. Implementer agents work one packet each. A separate agent audits each change against the requirements, another writes black-box tests without reading the code, and a second model reviews. 73 of about 104 packets are accepted, with 65 recorded design decisions.</p></div>
  </div>
</section>

<section aria-labelledby="open">
  <h2 id="open">Not built yet</h2>
  <ul class="plain">
    <li>The comment on a merge request or pull request, and the check for CI.</li>
    <li><code>why</code>, which answers for one line of a file.</li>
    <li>Deleting a session from every copy (in review), and signed ledgers.</li>
    <li>Fetching a transcript on demand in a clone that has only the links.</li>
    <li>Sharing was tried once against a private GitLab project over https (26 December, with this demo's data): the records and the redacted transcripts went there under <code>refs/register/</code>, the private session stayed behind, and a second clone got the links. ssh, GitHub and a project that several people push to are untried; the tests use remotes on local paths.</li>
    <li>The reader for Antigravity is written and was never run against the real agent.</li>
  </ul>
</section>

<footer>As of 26 December 2026.</footer>
</main>
</body>
</html>
'''
parts = {
    "__LOG__": block(1, 2),
    "__SHOW__": block(3),
    "__TRANSCRIPT__": block((6, 1, 17), (6, 87, 111)),
    "__BLAME__": block((5, 1, 14)),
    "__SHARE__": block(7, 8, 9, 10, 12, 13),
    "__TEAMMATE__": block(15, 16),
    "__VERIFY__": block(18),
}
for key, value in parts.items():
    assert PAGE.count(key) == 1, key
    PAGE = PAGE.replace(key, value)
assert "/Users/" not in PAGE
open(os.path.join(page, "index.html"), "w").write(PAGE)
print(len(PAGE), "bytes")
