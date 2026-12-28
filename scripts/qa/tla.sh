#!/usr/bin/env bash
# REQ-VER-007: check the TLA+ models of the protocols with TLC. The models are the files under
# verification/models; the product knows nothing about them.
#
#   scripts/qa/tla.sh fast                 every line of verification/models.txt that is marked `fast`
#   scripts/qa/tla.sh full                 every line
#   scripts/qa/tla.sh one <tla> <cfg>      one model with one configuration, while working on it; prints all of TLC
#
# A line of verification/models.txt:
#   <fast|full> <path of the .tla file> <name of the .cfg file beside it> <least number of distinct states> <property>...
# A line passes when TLC finds no error, reaches at least that many distinct states (so a configuration cannot be made
# small until it passes) and the configuration names every listed invariant and property. Every .cfg under
# verification/models must have a line, and no configuration may switch the deadlock check off: a model says where
# it ends with an action of its own.
#
# `fast` remembers a pass, so that the fast gate does not check again what did not change: the name of an entry under
# ${XDG_CACHE_HOME:-~/.cache}/gitregister/tla is the SHA-256 of the line, of this script, of the TLC that ran, of every
# .tla file in the model's directory and of the configuration, and the entry holds the number of states. The checks of
# the line against the configuration are made every time. `full` and `one` never use it, a build in the Nix sandbox has
# no directory for it, and TLA_NO_CACHE=1 switches it off.
#
# TLC comes from the dev shell (flake.nix). Exit 77: not available.
. "$(dirname "$0")/../lib/devshell.sh"
set -u
cd "$(dirname "$0")/../.." || exit 2
mode="${1:-fast}"
command -v tlc >/dev/null 2>&1 || { echo "tlc is not available (it comes from the Nix dev shell)"; exit 77; }
work="$(mktemp -d)" || exit 2
trap 'rm -rf "$work"' EXIT

# Where passes of `fast` are remembered; empty: nowhere.
cache=""
if [ "$mode" = fast ] && [ -z "${TLA_NO_CACHE:-}" ] && command -v sha256sum >/dev/null 2>&1; then
  cache="${XDG_CACHE_HOME:-${HOME:-/nonexistent}/.cache}/gitregister/tla"
  { mkdir -p "$cache" && [ -w "$cache" ]; } 2>/dev/null || cache=""
fi
tlc_path="$(readlink -f "$(command -v tlc)" 2>/dev/null || command -v tlc)"

# key_of <line> <tla> <cfg>: the name under which a pass of this line is remembered; nothing when it cannot be made.
key_of() {
  local dir sums
  dir="$(dirname "$2")"
  sums="$( sha256sum scripts/qa/tla.sh && cd "$dir" && LC_ALL=C sha256sum -- *.tla "$3" )" || return 0
  printf '%s\n' "$1" "$tlc_path" "$sums" | sha256sum | cut -d' ' -f1
}

# run_tlc <tla> <cfg> <seconds> <log>
#
# Java itself crashes now and then (once in more than 2,000 runs; M7-5 item 109). That says nothing about the model, so then
# there is one more try, and `tries` says so. A run in which TLC said anything of an error is never made again.
run_tlc() {
  tries=1
  try_tlc "$@"; local rc=$?
  if [ "$rc" -ne 0 ] && [ "$rc" -ne 124 ] &&
    grep -q 'fatal error has been detected by the Java Runtime Environment' "$4" &&
    ! grep -qE '^Error:|Model checking completed' "$4"; then
    tries=2
    try_tlc "$@"; rc=$?
  fi
  return "$rc"
}

# How often TLC was started, for the line about a model.
again() { [ "$tries" -eq 1 ] || echo ", second try: Java crashed in the first"; }

# try_tlc <tla> <cfg> <seconds> <log>
try_tlc() {
  local dir name
  dir="$(dirname "$1")"; name="$(basename "$1")"
  rm -rf "$work/meta"
  # TLC unpacks its standard modules into Java's temporary directory; one of its own for each run, so that two runs on a
  # machine cannot take each other's files (a run failed at parsing for that, 2026-12-26). The report of a crash goes
  # there too, and not beside the model.
  mkdir -p "$work/tmp"
  ( cd "$dir" && JAVA_TOOL_OPTIONS="-Djava.io.tmpdir=$work/tmp -XX:ErrorFile=$work/tmp/crash.log" timeout "$3" tlc -workers "${TLA_WORKERS:-2}" -metadir "$work/meta" -config "$2" "$name" ) > "$4" 2>&1
}

if [ "$mode" = one ]; then
  [ "$#" -eq 3 ] || { echo "usage: scripts/qa/tla.sh one <tla> <cfg>" >&2; exit 2; }
  run_tlc "$2" "$3" "${TLA_TIMEOUT:-1800}" "$work/log"; rc=$?
  cat "$work/log"
  [ "$tries" -eq 1 ] || echo "tla.sh: this was the second try, because Java crashed in the first" >&2
  exit "$rc"
fi
case "$mode" in fast|full) ;; *) echo "usage: scripts/qa/tla.sh fast|full|one <tla> <cfg>" >&2; exit 2 ;; esac

list=verification/models.txt
[ -f "$list" ] || { echo "$list is missing"; exit 1; }
fail=0

# Every configuration has a line.
listed="$(grep -vE '^[[:space:]]*(#|$)' "$list" | awk '{ n = split($2, p, "/"); d = $2; sub("/" p[n] "$", "", d); print d "/" $3 }' | sort -u)"
found="$(find verification/models -type f -name '*.cfg' 2>/dev/null | sort -u)"
unlisted="$(comm -13 <(printf '%s\n' "$listed") <(printf '%s\n' "$found") | grep -v '^$')"
if [ -n "$unlisted" ]; then
  echo "configurations without a line in $list (the architect adds it):"
  printf '  %s\n' $unlisted
  fail=1
fi

while read -r when tla cfg least props; do
  case "$when" in ''|'#'*) continue ;; esac
  [ "$mode" = full ] || [ "$when" = fast ] || continue
  dir="$(dirname "$tla")"
  if [ ! -f "$tla" ] || [ ! -f "$dir/$cfg" ]; then echo "FAIL $tla $cfg: the file is missing"; fail=1; continue; fi
  # What the configuration says, without its comments.
  said="$(sed -e 's/\\\*.*$//' "$dir/$cfg")"
  if grep -qE 'CHECK_DEADLOCK[[:space:]]+FALSE' <<<"$said"; then
    echo "FAIL $tla $cfg: the deadlock check is switched off"; fail=1; continue
  fi
  missing=""
  for prop in $props; do
    grep -qE "(^|[^A-Za-z0-9_])${prop}([^A-Za-z0-9_]|\$)" <<<"$said" || missing="$missing $prop"
  done
  if [ -n "$missing" ]; then echo "FAIL $tla $cfg: the configuration does not check:$missing"; fail=1; continue; fi
  key=""
  [ -z "$cache" ] || key="$(key_of "$when $tla $cfg $least $props" "$tla" "$cfg" 2>/dev/null)"
  if [ -n "$key" ] && [ -f "$cache/$key" ]; then
    states="$(cat "$cache/$key" 2>/dev/null)"
    case "$states" in
      ''|*[!0-9]*) ;;
      *) if [ "$states" -ge "$least" ]; then echo "ok   $tla $cfg: $states distinct states, remembered"; continue; fi ;;
    esac
  fi
  if [ "$when" = fast ]; then limit="${TLA_FAST_TIMEOUT:-180}"; else limit="${TLA_TIMEOUT:-3600}"; fi
  log="$work/log"
  start="$(date +%s)"
  run_tlc "$tla" "$cfg" "$limit" "$log"; rc=$?
  took="$(( $(date +%s) - start ))"
  states="$(sed -nE 's/.* ([0-9]+) distinct states found.*/\1/p' "$log" | tail -1)"
  if [ "$rc" -eq 124 ]; then
    echo "FAIL $tla $cfg: not finished after ${limit}s$(again) (make the configuration smaller with a reason, or mark it full)"; fail=1
  elif ! grep -q 'Model checking completed. No error has been found.' "$log"; then
    echo "FAIL $tla $cfg: TLC found an error or did not run$(again)"; tail -n 40 "$log"; fail=1
  elif [ -z "$states" ] || [ "$states" -lt "$least" ]; then
    echo "FAIL $tla $cfg: ${states:-no} distinct states, the list asks for at least $least$(again)"; fail=1
  else
    echo "ok   $tla $cfg: $states distinct states, ${took}s$(again)"
    if [ -n "$key" ]; then
      { printf '%s\n' "$states" > "$cache/.$key.$$" && mv -f "$cache/.$key.$$" "$cache/$key"; } 2>/dev/null
    fi
  fi
done < "$list"
exit "$fail"
