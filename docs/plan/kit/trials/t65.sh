#!/bin/sh
# Hand trial of the Antigravity hooks with a stand-in for the program.
# $1: the binary, $2: an empty scratch directory. Run with env -i PATH=<git>:/usr/bin:/bin /bin/sh t65.sh ...
B=$1; T=$2
HOME=$T/home; export HOME
mkdir -p "$HOME/.gemini/antigravity-cli" "$T/code" "$T/elsewhere"
cd "$T/code" || exit 9
git init -q -b main; git config user.name x; git config user.email x@localhost
echo one > a; git add a; git commit -q -m first
echo "== init"; "$B" init; echo "rc=$?"
echo "== hooks.json"; cat "$HOME/.gemini/config/hooks.json"; echo
echo "== doctor"; "$B" doctor; echo "rc=$?"

says() { # event, conversation, paths as JSON, transcript, extra
  cmd=$(/usr/bin/python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["gitregister"][sys.argv[2]][0]["command"])' "$HOME/.gemini/config/hooks.json" "$1")
  printf '{"conversationId":"%s","workspacePaths":%s,"transcriptPath":"%s","modelName":"auto"%s}' "$2" "$3" "$4" "$5" |
    (cd "$HOME/.gemini/config" && /bin/sh -c "$cmd"); echo " [$1 rc=$?]"
}
N=0
step() { # transcript, type, members
  printf '{"step_index":%s,"source":"MODEL","type":"%s","status":"DONE","created_at":"%s",%s}\n' "$N" "$2" "$(date -u +%Y-%m-%dT%H:%M:%SZ)" "$3" >> "$1"
  N=$((N+1))
}
conversation() { # id, paths as JSON, file to change
  tr=$HOME/.gemini/antigravity-cli/brain/$1/.system_generated/logs/transcript.jsonl
  mkdir -p "$(dirname "$tr")"; N=0
  says SessionStart "$1" "$2" "$tr" ""
  step "$tr" USER_INPUT '"content":"Change the file and commit it."'
  step "$tr" PLANNER_RESPONSE "\"tool_calls\":[{\"name\":\"run_command\",\"args\":{\"CommandLine\":\"cd $T/code && git commit -am work\"}}]"
  echo "$1" >> "$3"; git -C "$T/code" commit -q -am "work of $1"
  id=$(git -C "$T/code" rev-parse HEAD)
  step "$tr" GENERIC "\"content\":\"[main $(echo "$id" | cut -c1-7)] work\""
  sleep 2
  step "$tr" PLANNER_RESPONSE '"content":"Done."'
  says Stop "$1" "$2" "$tr" ',"executionNum":1,"terminationReason":"NO_TOOL_CALL","fullyIdle":true'
}
echo "== conversation 1: this repository only"
conversation 5f0c1d2e-3a4b-4c5d-8e6f-708192a3b4c5 "[\"$T/code\"]" a
sleep 3
echo "== status"; "$B" status; echo "rc=$?"
echo "== show HEAD"; "$B" show HEAD; echo "rc=$?"
echo "== conversation 2: this repository and a directory that is none"
conversation 6a0c1d2e-3a4b-4c5d-8e6f-708192a3b4c6 "[\"$T/code\",\"$T/elsewhere\"]" a
sleep 3
echo "== show HEAD"; "$B" show HEAD; echo "rc=$?"
echo "== sessions"; "$B" sessions; echo "rc=$?"
echo "== log"; "$B" log; echo "rc=$?"
echo "== verify"; "$B" verify; echo "rc=$?"
echo "== status"; "$B" status; echo "rc=$?"
echo "== uninstall --agents"; "$B" uninstall --agents; echo "rc=$?"
echo "== hooks.json"; cat "$HOME/.gemini/config/hooks.json"; echo
