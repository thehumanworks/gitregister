# sourced: G git, BIN binary. Everything is in a directory of mktemp -d.
D=$(mktemp -d); D=$(cd "$D" && pwd -P); trap 'rm -rf "$D"' EXIT
mkdir -p "$D/home" "$D/bin"; ln -s "$BIN" "$D/bin/gitregister"
printf '[user]\n\tname = A\n\temail = a@example.com\n[init]\n\tdefaultBranch = main\n[gc]\n\tauto = 0\n' > "$D/home/.gitconfig"
cat > "$D/bin/git" <<X
#!/bin/sh
for a in "\$@"; do if [ "\$a" = index-pack ]; then echo "\$*" >> "$D/calls"; if [ -e "$D/oom" ]; then echo "fatal: Out of memory, malloc failed" >&2; exit 128; fi; fi; done
exec "$G" "\$@"
X
chmod +x "$D/bin/git"
r() { ( cd "$1"; shift; env -i PATH="$D/bin:/usr/bin:/bin" HOME="$D/home" "$@" ); }
st() { r "$S" git "$@"; }
say() { local out s; out=$(r "$D/a" gitregister "$@" 2>&1); s=$?; echo "   \$ $* -> $s"; echo "$out" | sed "s#$D#D#g;s/[0-9a-f]\{40,64\}/<id>/g" | grep -E "${F:-.}" | cut -c1-${W:-420} | sed 's/^/       /'; }
tr_() { printf '{"gitregister":"transcript","v":1,"provider":"codex","session":"%s","model":"m-1","cwd":"%s"}\n{"kind":"prompt","at":1790600000,"text":"%s"}\n{"kind":"response","at":1790600060,"text":"Done."}\n' "$1" "$2" "$3" > "$D/t$1.jsonl"; }
fresh() { rm -rf "$D/a" "$D/oom" "$D/calls"; mkdir "$D/a"; r "$D/a" git init -q; r "$D/a" git commit -q --allow-empty -m one; r "$D/a" gitregister init >/dev/null 2>&1
  S="$D/a/.git/register/store.git"; for n in 1 7; do tr_ $n "$D/a" "text of $n"; r "$D/a" gitregister import "$D/t$n.jsonl" >/dev/null 2>&1; r "$D/a" gitregister link HEAD codex:$n >/dev/null 2>&1; done
  st repack -q -a -d; st prune-packed; P=$S/objects/pack; }
alone() { B=$(echo "only here $1" | st hash-object -w --stdin); T=$(printf '100644 blob %s\tf\n' $B | st mktree); C=$(st commit-tree $T -m x </dev/null)
  X=$(printf '%s\n' $B $T $C | st pack-objects -q "$P/pack"); X=$P/pack-$X; for o in $B $T $C; do rm -f "$S/objects/${o:0:2}/${o:2}"; done; rm -f $X.idx $X.rev; }
lone() { fresh; X=$(ls $P/*.pack); X=${X%.pack}; rm -f $X.idx $X.rev; }
loose_too() { fresh; X=$(ls $P/*.pack); X=${X%.pack}; rm -f "$D/p"; cp $X.pack "$D/p"; rm -f $X.*; st unpack-objects -q < "$D/p"; cp "$D/p" $X.pack; }
pick() { local c; c=$(st for-each-ref --format='%(objectname)' refs/register/sessions | head -1); st rev-list --objects --no-object-names $c | while read x; do [ "$(st cat-file -t $x)" = "$1" ] && echo $x; done | tail -1; }
spoil() { local o f; o=$(pick $2); f=$S/objects/${o:0:2}/${o:2}; chmod u+w $f; case $1 in empty) : > $f;; garbage) printf garbage > $f;; cut) python3 -c "import sys;p=sys.argv[1];b=open(p,'rb').read();open(p,'wb').write(b[:-4])" $f;; esac; L=$f; }
end() { echo "   pack: $([ -e "$X.pack" ] && echo there || echo REMOVED), index $([ -e "$X.idx" ] && echo there || echo none), packs $(ls $P/*.pack 2>/dev/null | wc -l | tr -d ' '), tmp files $(ls $P | grep -c '^tmp_')"; }
r "$D" "$G" --version
