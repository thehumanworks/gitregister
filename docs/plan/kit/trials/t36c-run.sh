#!/usr/bin/env bash
# Hand trial of the installer with a shared hooks directory. $1 = the built binary, $2 = an empty scratch directory.
set -u
BIN="$1"; ROOT="$2"
unset CLAUDECODE CLAUDE_CODE_SESSION_ID CLAUDE_CONFIG_DIR CODEX_HOME GIT_DIR GIT_WORK_TREE
export HOME="$ROOT/home"; mkdir -p "$HOME" "$ROOT/bin" "$ROOT/shared"
ln -sf "$BIN" "$ROOT/bin/gitregister"; ln -sf "$BIN" "$ROOT/bin/git-register"
export PATH="$ROOT/bin:$PATH"
git config --global user.name Trial; git config --global user.email trial@example.invalid
git config --global init.defaultBranch main; git config --global maintenance.auto false; git config --global gc.auto 0
say() { printf '\n### %s\n' "$*"; }
run() { printf '$ %s\n' "$*"; "$@"; printf '[status %s]\n' "$?"; }
events() { for r in a b; do n=$(find "$ROOT/$r/.git/register/events" -maxdepth 1 -type f 2>/dev/null | wc -l | tr -d ' '); printf '%s: %s event files; ' "$r" "$n"; done; echo; }
for r in a b; do git init -q "$ROOT/$r"; git -C "$ROOT/$r" config core.hooksPath "$ROOT/shared"; (cd "$ROOT/$r" && echo x > f && git add f && git commit -q -m first); done
git --version
say "a: init with files in the shared directory"
(cd "$ROOT/a" && run gitregister init --no-agents --hooks files --shared-hooks)
ls "$ROOT/shared"
say "b: plain init (must leave the lines)"
(cd "$ROOT/b" && run gitregister init --no-agents)
git -C "$ROOT/b" config --local --get-regexp '^hook\.' ; echo "[b local hook config: status $?]"
say "pause both so that events stay, then one commit in each"
for r in a b; do (cd "$ROOT/$r" && gitregister pause >/dev/null 2>&1; echo y >> f && git commit -q -am second; echo "commit status $?"); done
sleep 2; events
for r in a b; do (cd "$ROOT/$r" && run gitregister status | head -12); done
say "doctor in both"
for r in a b; do (cd "$ROOT/$r" && run gitregister doctor); done
say "b: init --shared-hooks with the configuration (takes the lines away from every repository)"
(cd "$ROOT/b" && run gitregister init --no-agents --hooks config --shared-hooks)
ls -la "$ROOT/shared" | tail -n +2
git -C "$ROOT/b" config --local --get-regexp '^hook\.'
say "a after that: doctor"
(cd "$ROOT/a" && run gitregister doctor)
say "a foreign key in our section, then uninstall in b"
git -C "$ROOT/b" config --local hook.gitregister-post-commit.note mine 2>&1; git -C "$ROOT/b" config --local --get-regexp '^hook\.' | head -3
(cd "$ROOT/b" && run gitregister uninstall)
git -C "$ROOT/b" config --local --get-regexp '^hook\.'; echo "[left in b's config: status $?]"
say "a commit still works everywhere"
for r in a b; do (cd "$ROOT/$r" && echo z >> f && git commit -q -am third; echo "$r commit status $?"); done
