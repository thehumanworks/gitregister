#!/usr/bin/env bash
# SessionStart: orient a new or compacted session.
. "$(dirname "$0")/lib.sh"
cd "$root" || exit 0
echo "gitregister project. Read AGENTS.md first. Scope: docs/spec/PRODUCT.md. Design: docs/spec/ARCHITECTURE.md."
if [ -f docs/plan/STATUS.md ]; then echo "--- docs/plan/STATUS.md"; sed -n '1,40p' docs/plan/STATUS.md; fi
echo "If you are the orchestrating session, load the 'orchestrate' skill. If you were given a task packet, load 'gitregister-dev'."
exit 0
