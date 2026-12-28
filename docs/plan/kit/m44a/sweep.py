#!/usr/bin/env python3
"""The sweep of point 10i. usage: sweep.py <git> <gitregister> <sha1|sha256> <sessions> [jobs]
Each object of a store is there twice: loose, and in one pack that has its index, none, or a .keep. One copy is damaged in turn,
the loose one in four ways. Then `repair` and `verify`. Everything is in a directory of mkdtemp."""
import os, sys, shutil, subprocess, tempfile, collections, concurrent.futures as cf, glob
GIT, BIN, FORMAT, SESSIONS = sys.argv[1], sys.argv[2], sys.argv[3], int(sys.argv[4])
JOBS = int(sys.argv[5]) if len(sys.argv) > 5 else 4
TOP = os.path.realpath(tempfile.mkdtemp(prefix='p10-sweep-'))
os.makedirs(TOP + '/home'); os.makedirs(TOP + '/bin')
os.symlink(GIT, TOP + '/bin/git'); os.symlink(BIN, TOP + '/bin/gitregister')
open(TOP + '/home/.gitconfig', 'w').write('[user]\n\tname = A\n\temail = a@example.invalid\n[init]\n\tdefaultBranch = main\n[gc]\n\tauto = 0\n')
ENV = {'PATH': TOP + '/bin:' + os.environ['PATH'], 'HOME': TOP + '/home', 'GIT_CEILING_DIRECTORIES': TOP}

def run(cwd, *args, stdin=None, ok=True):
    done = subprocess.run(args, cwd=cwd, env=ENV, input=stdin, capture_output=True)
    if ok and done.returncode: raise SystemExit(f'{args}: {done.stderr.decode()}')
    return done
def git(at, *args, stdin=None): return run(at, 'git', *args, stdin=stdin).stdout
def store(at): return at + '/.git/register/store.git'

def template():
    at = TOP + '/plain'; os.makedirs(at)
    git(at, 'init', '-q', '--object-format=' + FORMAT); git(at, 'commit', '-q', '--allow-empty', '-m', 'one')
    run(at, 'gitregister', 'init')
    for n in range(1, SESSIONS + 1):
        text = ('{"gitregister":"transcript","v":1,"provider":"codex","session":"s%d","model":"m-1","cwd":"%s"}\n'
                '{"kind":"prompt","at":1790600000,"text":"text of %d"}\n{"kind":"response","at":1790600060,"text":"Done."}\n') % (n, at, n)
        open(f'{TOP}/s{n}.jsonl', 'w').write(text)
        run(at, 'gitregister', 'import', f'{TOP}/s{n}.jsonl'); run(at, 'gitregister', 'link', 'HEAD', f'codex:s{n}')
    s = store(at); git(s, 'repack', '-q', '-a', '-d'); git(s, 'prune-packed')
    # What only an earlier state of the ledger or nothing at all reaches is not asked for here: every object below has a ref.
    [idx] = glob.glob(s + '/objects/pack/*.idx'); base = idx[:-4]
    objects = {}
    for line in git(s, 'verify-pack', '-v', idx).decode().splitlines():
        w = line.split()
        if len(w) > 4 and w[1] in ('blob', 'tree', 'commit'): objects[w[0]] = (w[1], int(w[4]))
    needed = set(git(s, 'rev-list', '--objects', '--no-object-names', '--all').decode().split())
    assert needed == set(objects), 'the pack has something that no ref needs'
    keep = TOP + '/pack'; os.makedirs(keep)
    for end in ('.pack', '.idx', '.rev'):
        if os.path.exists(base + end): os.rename(base + end, keep + '/' + end)
    git(s, 'unpack-objects', '-q', stdin=open(keep + '/.pack', 'rb').read())
    return at, base[len(at):], keep, objects

def put(path, data):
    if os.path.exists(path): os.remove(path)
    open(path, 'wb').write(data)

LOOSE = {'empty': lambda b: b'', 'garbage': lambda b: b'garbage', 'cut4': lambda b: b[:-4], 'half': lambda b: b[:len(b) // 2]}

def case(number, plain, base, keep, objects, second, how, name):
    at = f'{TOP}/case{number}'; shutil.copytree(plain, at, symlinks=True); s = store(at); base = at + base
    for end in ('.pack', '.idx', '.rev'):
        if os.path.exists(keep + '/' + end) and (end == '.pack' or second != 'no index'): shutil.copy(keep + '/' + end, base + end)
    if second == 'keep': put(base + '.keep', b'')
    if how == 'in the pack':
        data = bytearray(open(base + '.pack', 'rb').read()); start = objects[name][1] + 5
        for i in range(start, start + 4): data[i] ^= 0xff
        put(base + '.pack', bytes(data))
    else:
        path = f'{s}/objects/{name[:2]}/{name[2:]}'; put(path, LOOSE[how](open(path, 'rb').read()))
    before = run(at, 'gitregister', 'verify', ok=False).returncode
    one = run(at, 'gitregister', 'repair', ok=False); checked = run(at, 'gitregister', 'verify', ok=False)
    said = one.stdout.decode()
    # Git alone reads all that the refs need, to its end.
    ids = '\n'.join(objects).encode() + b'\n'
    read = run(s, 'git', 'cat-file', '--batch', '--buffer', stdin=ids, ok=False)
    lost = read.returncode != 0 or b' missing\n' in read.stdout
    left = [f for f in os.listdir(s + '/objects/pack') if f.startswith(('tmp_', '.tmp-'))]
    again = person = None
    if one.returncode == 0: again = run(at, 'gitregister', 'repair', ok=False).returncode
    else:
        person = run(at, 'gitregister', 'repair', '--nothing-running', ok=False).returncode
        person = (person, run(at, 'gitregister', 'verify', ok=False).returncode)
    shutil.rmtree(at)
    return second, how, objects[name][0], before, one.returncode, checked.returncode, lost, bool(left), again, person, 'update-ref' in said, said

try:
    plain, base, keep, objects = template()
    print(run(TOP, 'git', '--version').stdout.decode().strip(), FORMAT, f'{len(objects)} objects:', dict(collections.Counter(k for k, _ in objects.values())))
    todo = [(second, how, name) for second in ('index', 'no index', 'keep') for how in (*LOOSE, 'in the pack') for name in sorted(objects)]
    with cf.ThreadPoolExecutor(JOBS) as pool:
        done = list(pool.map(lambda t: case(t[0], plain, base, keep, objects, *t[1]), enumerate(todo)))
    table = collections.Counter(); odd = collections.Counter(); sample = {}
    for (second, how, kind, before, r, v, lost, left, again, person, ref, said) in done:
        good = (r, v, lost, left, again, ref) == (0, 0, False, False, 0, False)
        table[second, how, 'good' if good else 'ODD'] += 1
        table['verify failed before'] += before != 0
        if not good:
            key = (second, how, kind, f'repair {r}, verify {v}, lost {lost}, unfinished {left}, second repair {again}, then on the word of a person (repair, verify) {person}, update-ref {ref}')
            odd[key] += 1; sample.setdefault((second, how), said)
    for key in sorted(k for k in table if isinstance(k, tuple)): print('  %-9s %-12s %-5s %d' % (*key, table[key]))
    total = sum(n for k, n in table.items() if isinstance(k, tuple)); fine = sum(n for k, n in table.items() if k[2:] == ('good',))
    print(f'  {fine} of {total} good; `verify` failed before the repair in {table["verify failed before"]}')
    for key, n in odd.items(): print('  ODD', n, *key, sep=' | ')
    for key, said in sample.items(): print('--- sample', key); print(said.replace(TOP, '<top>'))
finally:
    shutil.rmtree(TOP)
