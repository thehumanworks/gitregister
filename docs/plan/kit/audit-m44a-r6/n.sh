#!/bin/bash
G=$1; BIN=$2; . "$(dirname "$0")/common.sh"
for file in gc.pid gc.pid.lock; do echo "## only pack waits for $file, a person's word"; lone; printf '1 another-machine' > "$S/$file"; W=400 say repair --nothing-running; end; F='pass|fail' W=90 say verify; ls $S | grep gc.pid; rm -f $S/$file; done
echo "## a cut ledger blob, memory short"; loose_too; o=$(st rev-parse refs/register/ledger:format); f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f; python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4])" $f; touch "$D/oom"; W=420 F='remains|packing|leftovers|things' say repair --nothing-running
