#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
fresh; alone q; mkdir -p $S/refs/heads; echo $C > $S/refs/heads/mine; st for-each-ref --format='%(refname)' | sed 's/[0-9a-f]\{40,64\}/<id>/g'; st for-each-ref --format='%(refname)' >/dev/null; echo "status $?"
