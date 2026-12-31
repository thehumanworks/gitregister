#!/bin/sh
# Build the verified offline page in a new directory. Both inputs are paths.
set -eu
if [ "$#" -ne 2 ]; then
  echo "usage: $0 <directory with both binaries> <new page directory>" >&2
  exit 2
fi
exec "$(dirname "$0")/../../../../scripts/demo" "$1" --page "$2"
