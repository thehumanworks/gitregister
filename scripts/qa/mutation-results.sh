#!/usr/bin/env bash
# Check the verdict of mutants.sh on small, invented cargo-mutants reports (REQ-VER-004).
. "$(dirname "$0")/../lib/devshell.sh"
set -eu
cd "$(dirname "$0")/../.."
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
mkdir -p "$work"/{scripts/qa,scripts/lib,verification,results/mutants.out}
cp scripts/qa/mutants.sh "$work/scripts/qa/"
cp scripts/lib/devshell.sh "$work/scripts/lib/"
cd "$work"
known='src/a.rs:1:2: delete ! in step'
printf '%s # always false here\n%s # \n' "$known" other > verification/mutants-accepted.txt

check() {
  local name=$1 expected=$2 status=$3 numbers=$4 lines=$5 actual=0
  local result=results/mutants.out
  printf '%s' "$lines" > "$result/missed.txt"
  printf '%s\n' "$numbers" > "$result/outcomes.json"
  # The runner only supplies an exit status. All inputs, even the list of
  # accepted equivalents, are in this trial's temporary directory.
  MUTANTS_OUT=results STATUS="$status" bash -c '
    cargo() { return "$STATUS"; }
    . "$0"
  ' scripts/qa/mutants.sh > answer 2>&1 || actual=$?
  if [ "$actual" != "$expected" ]; then
    cat answer
    echo "$name gave $actual, expected $expected"
    exit 1
  fi
}

pass='{"end_time":"done","total_mutants":2,"caught":1,"unviable":1,"missed":0,"timeout":0}'
miss='{"end_time":"done","total_mutants":2,"caught":1,"unviable":0,"missed":1,"timeout":0}'
slow='{"end_time":"done","total_mutants":2,"caught":1,"unviable":0,"missed":0,"timeout":1}'
check caught             0 0 "$pass" ""
check equivalent         0 2 "$miss" "$known"$'\n'
check different          1 2 "$miss" "${known}_elsewhere"$'\n'
check no-reason          1 2 "$miss" $'other\n'
check missing-line       1 2 "$miss" ""
check unexpected-line    1 0 "$pass" "$known"$'\n'
check status             1 2 "$pass" ""
check empty              1 0 '{"end_time":"done","total_mutants":0,"caught":0,"unviable":0,"missed":0,"timeout":0}' ""
check unfinished         1 0 "${pass/\"done\"/null}" ""
check timeout            1 3 "$slow" ""
check timeout-in-report  1 0 "$slow" ""
check failed-baseline    1 4 "$pass" ""
echo "12 mutation results checked."
