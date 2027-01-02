# usage: dead.sh <gitregister>... ; run below unshare -m
S=/home/user/gitregister/.work/_scratch/m75d
D=$(mktemp -d); mkdir $D/dead $D/one $D/two
for r in one two; do git init -q $D/$r; (cd $D/$r; HOME=$D $2 init >/dev/null); done
python3 $S/deadfuse.py $D/dead > $D/server.log 2>&1 & server=$!
until grep -q mounted $D/server.log; do sleep 0.05; kill -0 $server || { cat $D/server.log; exit 1; }; done
input() { echo "{\"conversationId\":\"5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5\",\"transcriptPath\":\"/invented/x\",\"workspacePaths\":[$1],\"executionNum\":1}"; }
for B in "$@"; do for paths in "\"$D/dead\",\"$D/one\",\"$D/two\"" "\"$D/one\",\"$D/dead\",\"$D/dead/sub\",\"$D/two\""; do
  echo "== $(basename $B) $paths"
  # The lock keeps the drain from the events.
  input "$paths" > $D/in
  s=$(date +%s%N)
  ( cd /; HOME=$D exec timeout -s KILL 12 $B hook agent antigravity < $D/in | cat; echo "status ${PIPESTATUS[0]}" ) & w=$!
  sleep 1; echo "-- after 1 s"; ps -eo pid,ppid,stat,wchan:24,args | grep -E "git -C|rev-parse|hook agent" | grep -v grep | cut -c1-150
  wait $w; e=$(date +%s%N); echo "returned after $(( (e-s)/1000000 )) ms"
  echo "-- left:"; ps -eo pid,ppid,stat,wchan:24,args | grep -E "rev-parse|hook agent" | grep -v grep | cut -c1-150
  for r in one two; do echo "$r: $(cat $D/$r/.git/register/log 2>/dev/null | tr '\n' ';')"; ls $D/$r/.git/register/state 2>/dev/null | tr '\n' ' '; grep -rl antigravity $D/$r/.git/register --include='*' 2>/dev/null | sed "s|$D||"; grep -rho '"outside":true' $D/$r/.git/register | head -2; rm -rf $D/$r/.git/register/log $D/$r/.git/register/state $D/$r/.git/register/events; done
done; done
echo "requests: $(grep request $D/server.log | sort | uniq -c | tr '\n' ' ')"
kill $server; wait $server 2>/dev/null; sleep 0.5
echo "-- after the file system is gone:"; ps -eo pid,ppid,stat,args | grep -E "rev-parse" | grep -v grep
umount -l $D/dead; rm -rf --one-file-system $D
