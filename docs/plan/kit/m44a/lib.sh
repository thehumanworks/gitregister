# sourced: G git, BIN binary; everything in a directory of mktemp -d
D=$(mktemp -d); D=$(cd "$D" && pwd -P); trap 'rm -rf "$D"' EXIT
mkdir -p "$D/home" "$D/bin"; ln -s "$BIN" "$D/bin/gitregister"; ln -s "$G" "$D/bin/git"; ln -s "$BIN" "$D/bin/git-register"
printf '[user]\n\tname = A\n\temail = a@example.invalid\n[init]\n\tdefaultBranch = main\n[gc]\n\tauto = 0\n' > "$D/home/.gitconfig"
r() { ( cd "$1"; shift; env -i PATH="$D/bin:$PATH" HOME="$D/home" "$@" ); }
st() { r "$S" git "$@"; }
hide() { sed "s#$D#D#g;s/[0-9a-f]\{64\}/<id>/g;s/[0-9a-f]\{40\}/<id>/g;s/[0-9a-f]\{38\}/<rest>/g"; }
say() { local out s w=$1; shift; out=$(r "$w" gitregister "$@" 2>&1); s=$?; echo "\$ gitregister $*   -> $s"; echo "$out" | hide | cut -c1-${W:-700} | sed 's/^/    /'; }
tr_() { printf '{"gitregister":"transcript","v":1,"provider":"codex","session":"%s","model":"m-1","cwd":"%s"}\n{"kind":"prompt","at":1790600000,"text":"%s"}\n{"kind":"response","at":1790600060,"text":"Done."}\n' "$1" "$2" "$3" > "$D/t$1.jsonl"; }
fresh() { rm -rf "$D/a"; mkdir "$D/a"; r "$D/a" git init -q; r "$D/a" git commit -q --allow-empty -m one; r "$D/a" gitregister init >/dev/null 2>&1
  S="$D/a/.git/register/store.git"; for n in 1 7; do tr_ $n "$D/a" "text of $n"; r "$D/a" gitregister import "$D/t$n.jsonl" >/dev/null 2>&1; r "$D/a" gitregister link HEAD codex:$n >/dev/null 2>&1; done
  st repack -q -a -d; st prune-packed; P=$S/objects/pack; X=$(ls $P/*.pack); X=${X%.pack}; }
both() { fresh; mkdir -p "$D/p"; rm -f "$D/p"/*; mv $X.* "$D/p/"; st unpack-objects -q < "$D/p/$(basename $X).pack"; cp "$D/p"/* $P/; }
loose_only() { both; rm -f $X.*; }
f() { echo "$S/objects/${1:0:2}/${1:2}"; }
spoil() { python3 -I -c "
import sys,os
p,h=sys.argv[1:]; b=open(p,'rb').read(); os.remove(p)
open(p,'wb').write({'cut4':b[:-4],'half':b[:len(b)//2],'empty':b'','garbage':b'garbage'}[h])" "$1" $2; }
inpack() { python3 -I -c "
import sys,os,subprocess
p,o,g=sys.argv[1:]
at=[int(l.split()[4]) for l in subprocess.run([g,'verify-pack','-v',p+'.idx'],capture_output=True,text=True).stdout.splitlines() if l.startswith(o)][0]+5
b=bytearray(open(p+'.pack','rb').read()); os.remove(p+'.pack')
for i in range(at,at+4): b[i]^=255
open(p+'.pack','wb').write(b)" $X $1 $G; }
allinpack() { python3 -I -c "
import sys,os,subprocess
p,g=sys.argv[1:]
at=[int(w[4])+5 for w in (l.split() for l in subprocess.run([g,'verify-pack','-v',p+'.idx'],capture_output=True,text=True).stdout.splitlines()) if len(w)>4 and w[1] in ('blob','tree','commit')]
b=bytearray(open(p+'.pack','rb').read()); os.remove(p+'.pack')
for a in at:
  for i in range(a,a+4): b[i]^=255
open(p+'.pack','wb').write(b); print('   damaged in the pack:',len(at),'objects')" $X $G; }
sess() { st for-each-ref --format='%(refname)' refs/register/sessions | sed -n ${1:-1}p; }
obj() { st rev-parse "$1:$(st ls-tree -r --name-only $1 | grep "$2" | head -1)"; }
echo "=== $(r "$D" git --version)"
