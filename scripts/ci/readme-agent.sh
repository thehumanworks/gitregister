#!/usr/bin/env bash
# Runs the readme-keeper agent (.claude/agents/readme-keeper.md) on the commits of
# one push, checks what it did, and, when asked, commits README.md and pushes it.
#
#   scripts/ci/readme-agent.sh [<before>]   run the agent on <before>..HEAD (without
#                                           <before>: on the whole README), then check
#   scripts/ci/readme-agent.sh --check      only check the README.md that is there
#
# The agent is trusted with nothing: whatever it did, this script refuses a result
# that touches another file, names a command the program does not have, or links
# to a file that is not there. Nothing is committed unless README_AGENT_PUSH=1,
# which only the CI job sets (.gitlab-ci.yml). GitLab CI gives CI_COMMIT_BEFORE_SHA,
# CI_COMMIT_SHA and CI_COMMIT_BRANCH; the push uses the clone's own remote, that is
# the job's token, and a push with that token starts no pipeline.
set -euo pipefail

root="$(cd "$(dirname "$0")/../.." && pwd)"
cd "$root"

fail() {
  printf 'readme-agent: %s\n' "$*" >&2
  exit 1
}

# Everything but README.md that differs from HEAD, one path a line.
others() {
  git status --porcelain --untracked-files=all | cut -c4- | grep -v -x 'README.md' || true
}

# The commands of the program, from its table.
commands() {
  awk '
    /^pub const COMMANDS/ { on = 1 }
    on && /^        name: "[a-z-]+",$/ { gsub(/[",]/, "", $2); print $2 }
  ' crates/cli/src/table.rs
}

check() {
  [ -f README.md ] || fail "there is no README.md"
  local size lines bad=0 target path known
  size="$(wc -c <README.md | tr -d ' ')"
  lines="$(wc -l <README.md | tr -d ' ')"
  [ "$size" -le 40000 ] || fail "README.md has $size bytes; the bound is 40000"
  [ "$lines" -le 250 ] || fail "README.md has $lines lines; the bound is 250"
  grep -q -x '## Roadmap' README.md || fail "README.md has no section '## Roadmap'"

  # A link to a file names a file that is there.
  while IFS= read -r target; do
    path="${target%%#*}"
    [ -n "$path" ] || continue
    if [ ! -e "$path" ]; then
      printf 'readme-agent: README.md links to %s, which is not there\n' "$path" >&2
      bad=1
    fi
  done < <(grep -o -E '\]\([^)[:space:]]+\)' README.md | sed -E 's/^\]\(//; s/\)$//' | grep -v -E '^([a-z]+:|#)' || true)

  # Outside "## Roadmap", a command shown in code is a command of the table.
  known="$(commands | tr '\n' ' ')"
  [ -n "$known" ] || fail "found no commands in crates/cli/src/table.rs; this check needs a new rule"
  if ! awk -v known="$known" '
    BEGIN { n = split(known, names, " "); for (i = 1; i <= n; i++) is[names[i]] = 1; bad = 0 }
    /^```/ { fenced = !fenced; next }
    !fenced && /^## / { planned = ($0 == "## Roadmap") }
    planned { next }
    {
      text = ""
      if (fenced) {
        text = $0
      } else {
        rest = $0
        while (match(rest, /`[^`]*`/)) {
          text = text " ; " substr(rest, RSTART + 1, RLENGTH - 2)
          rest = substr(rest, RSTART + RLENGTH)
        }
      }
      while (match(text, /(^|[^a-z-])git(register|-register| register) +[a-z][a-z-]*/)) {
        found = substr(text, RSTART, RLENGTH)
        text = substr(text, RSTART + RLENGTH)
        count = split(found, words, " ")
        word = words[count]
        if (!(word in is)) {
          printf "readme-agent: README.md line %d shows the command %s, which the program does not have\n", NR, word > "/dev/stderr"
          bad = 1
        }
      }
    }
    END { exit bad }
  ' README.md; then
    bad=1
  fi
  [ "$bad" -eq 0 ] || fail "README.md was refused"
  echo "readme-agent: README.md passes the checks ($lines lines)"
}

run_agent() {
  local before="$1" after prompt out subject
  command -v claude >/dev/null 2>&1 || fail "claude is not on PATH"
  [ -z "$(others)" ] || fail "the worktree has changes besides README.md; run this in a clean clone"
  after="${CI_COMMIT_SHA:-$(git rev-parse HEAD)}"
  if [ -n "$before" ] && [ -z "${before//0/}" ]; then before=""; fi
  if [ -n "$before" ] && ! git cat-file -e "$before^{commit}" 2>/dev/null; then before=""; fi
  if [ -n "$before" ] && [ -f README.md ]; then
    prompt="The branch gained the commits $before..$after. Bring README.md up to date with them, as your instructions say."
  else
    prompt="There is no range of commits this time. Check the whole of README.md against the branch, or write it if it is not there, as your instructions say."
  fi
  out="$(mktemp)"
  claude -p "$prompt" \
    --agent readme-keeper \
    --permission-mode dontAsk \
    --allowedTools "Read,Grep,Glob,Edit,Write,Bash(git log *),Bash(git diff *),Bash(git show *)" \
    --max-budget-usd "${README_AGENT_BUDGET_USD:-5}" </dev/null >"$out" || {
    cat "$out"
    fail "the agent ended with an error"
  }
  cat "$out"
  subject="$(grep -E '^README: [ -~]{1,66}$' "$out" | tail -n 1 || true)"
  rm -f "$out"
  [ -z "$(others)" ] || fail "the agent changed more than README.md: $(others | tr '\n' ' ')"
  check
  case "$subject" in "" | "README: unchanged") subject="README: kept up to date" ;; esac
  publish "$subject" "$after"
}

publish() {
  local subject="$1" after="$2" try
  if [ -z "$(git status --porcelain --untracked-files=all -- README.md)" ]; then
    echo "readme-agent: README.md is unchanged"
    return 0
  fi
  if [ "${README_AGENT_PUSH:-}" != 1 ]; then
    echo "readme-agent: README.md changed; it is left in the worktree (README_AGENT_PUSH is not 1)"
    return 0
  fi
  [ -n "${CI_COMMIT_BRANCH:-}" ] || fail "CI_COMMIT_BRANCH is not set; nothing is pushed"
  git add -- README.md
  git -c user.name=readme-keeper -c user.email=readme-keeper@localhost \
    commit -q -m "$subject" -m "By the readme-keeper agent, after $after." -- README.md
  for try in 1 2 3; do
    if git push -q origin "HEAD:refs/heads/$CI_COMMIT_BRANCH"; then
      echo "readme-agent: pushed '$subject' to $CI_COMMIT_BRANCH (try $try)"
      return 0
    fi
    # The branch moved. A commit that changes only README.md goes on top of it.
    git fetch -q origin "refs/heads/$CI_COMMIT_BRANCH" || fail "could not fetch $CI_COMMIT_BRANCH"
    if ! git -c user.name=readme-keeper -c user.email=readme-keeper@localhost rebase -q FETCH_HEAD; then
      git rebase --abort || true
      fail "README.md changed on $CI_COMMIT_BRANCH meanwhile; the run after the next push brings it up to date"
    fi
  done
  fail "could not push to $CI_COMMIT_BRANCH"
}

case "${1:-}" in
  --check) check ;;
  -*) fail "unknown option $1" ;;
  *) run_agent "${CI_COMMIT_BEFORE_SHA:-${1:-}}" ;;
esac
