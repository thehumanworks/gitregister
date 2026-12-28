#!/bin/bash
# the test process is killed while a hook waits; how long does the hook live on?
T=$1; W=$(cd "$(mktemp -d)" && pwd -P); export TMPDIR=$W
"$T" --exact purge::senders::two_senders_and_a_purge_do_not_lose_the_remote > "$W/out" 2>&1 & p=$!
for i in $(seq 600); do f=$(find "$W" -name at-work-1 2>/dev/null | head -1); [ -n "$f" ] && break; sleep 0.05; done
echo "waiting hook: ${f:+yes}"; kill -9 $p; wait $p 2>/dev/null; s=$(date +%s); sleep 2
left() { ps -Ao pid,etime,command | grep -F "$W" | grep -v grep; }
echo "after the kill:"; left | sed "s#$W#W#g" | cut -c1-150
while [ -n "$(left)" ] && [ $(( $(date +%s) - s )) -lt 560 ]; do sleep 5; done
echo "gone after $(( $(date +%s) - s )) s; left: $(left | wc -l)"; left | awk '{print $1}'; rm -rf "$W"
