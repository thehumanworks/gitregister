#!/usr/bin/env python3
"""Reference vectors for docs/spec/FORMATS.md, written independently of the Rust code.

Run:  nix develop -c python3 -I scripts/dev/gen-vectors.py
Writes docs/spec/vectors/*.json. The architect runs this; the files are test inputs, never edited by hand.
A vector that disagrees with the Rust implementation is a finding for the architect, not a file to regenerate.
"""
import hashlib, json, os, sys

ROOT = os.path.join(os.path.dirname(os.path.abspath(__file__)), "..", "..", "docs", "spec", "vectors")
MAX_INT = 2**53 - 1


def canon(v):
    """Canonical encoding of FORMATS section 1, returned as bytes."""
    if v is True:
        return b"true"
    if v is False:
        return b"false"
    if isinstance(v, int):
        assert 0 <= v <= MAX_INT
        return str(v).encode()
    if isinstance(v, str):
        out = bytearray(b'"')
        for b in v.encode("utf-8"):
            if b == 0x22:
                out += b'\\"'
            elif b == 0x5C:
                out += b"\\\\"
            elif b < 0x20:
                assert b != 0
                out += b"\\u00%02x" % b
            else:
                out.append(b)
        out += b'"'
        return bytes(out)
    if isinstance(v, list):
        return b"[" + b",".join(canon(x) for x in v) + b"]"
    if isinstance(v, dict):
        keys = sorted(v, key=lambda k: k.encode("utf-8"))
        return b"{" + b",".join(canon(k) + b":" + canon(v[k]) for k in keys) + b"}"
    raise TypeError(type(v))


def sha(b):
    return hashlib.sha256(b).hexdigest()


def write_lines(name, header, lines):
    with open(os.path.join(ROOT, name), "w", encoding="utf-8") as f:
        for h in header:
            f.write("# " + h + "\n")
        for line in lines:
            f.write(line + "\n")


def hx(b):
    return b.hex() if b else "-"


def write(name, value):
    with open(os.path.join(ROOT, name), "w", encoding="utf-8") as f:
        json.dump(value, f, indent=1, ensure_ascii=True, sort_keys=False)
        f.write("\n")


# ---- sha256 -------------------------------------------------------------------------------
sha_inputs = [b"", b"abc", b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq",
              b"a" * 55, b"a" * 56, b"a" * 57, b"a" * 63, b"a" * 64, b"a" * 65, b"a" * 119, b"a" * 120, b"a" * 1000,
              bytes(range(256))]
# Every length from 0 to 200 bytes, so that each number of bytes in the last block is hashed with no, one, two
# and three blocks before it (the model checker shows that padding cannot panic, not that it is the right padding).
sha_inputs += [bytes((7 * i + 13 * n + 1) % 256 for i in range(n)) for n in range(201)]
write_lines("sha256.txt", ["<input as hex, or - for empty> <SHA-256 as hex>"], [hx(b) + " " + sha(b) for b in sha_inputs])

# ---- canonical encoding -------------------------------------------------------------------
values = [
    ("empty object", {}),
    ("empty array", []),
    ("empty string", ""),
    ("zero", 0),
    ("largest integer", MAX_INT),
    ("booleans", [True, False]),
    ("keys sorted by bytes", {"b": 1, "a": 2, "B": 3, "aa": 4, "": 5}),
    ("key order is by UTF-8 bytes, not by UTF-16 units", {"\ue000": 1, "\U00010000": 2}),
    ("escapes", "quote\" backslash\\ tab\t newline\n unit\x1f del\x7f"),
    ("slash and non-ASCII are literal", "a/b \u00e9 \u2028 \U0001f600"),
    ("nested", {"a": [{"b": []}, {"c": {"d": "e"}}], "f": [1, [2, [3]]]}),
    ("control characters", "\x01\x02\x0b\x0c\x0d\x1e"),
]
accept = []
for name, v in values:
    b = canon(v)
    accept.append({"name": name, "value": v, "canonical_hex": b.hex(), "canonical_text": b.decode("utf-8"), "sha256": sha(b)})

rejects = [
    ("empty input", b""),
    ("leading space", b" {}"),
    ("trailing newline", b"{}\n"),
    ("space after colon", b'{"a": 1}'),
    ("space after comma", b"[1, 2]"),
    ("keys not sorted", b'{"b":1,"a":2}'),
    ("duplicate key", b'{"a":1,"a":1}'),
    ("null", b"null"),
    ("null in array", b"[null]"),
    ("negative integer", b"-1"),
    ("negative zero", b"-0"),
    ("leading zero", b"01"),
    ("fraction", b"1.0"),
    ("exponent", b"1e3"),
    ("integer above 2^53-1", str(MAX_INT + 1).encode()),
    ("integer far too long", b"9" * 40),
    ("escaped slash", b'"a\\/b"'),
    ("short escape for newline", b'"\\n"'),
    ("short escape for tab", b'"\\t"'),
    ("uppercase hex in escape", b'"\\u001F"'),
    ("escape of a character that must be literal", b'"\\u0041"'),
    ("escape of U+0000", b'"\\u0000"'),
    ("raw control character", b'"a\x01b"'),
    ("raw newline in string", b'"a\nb"'),
    ("invalid UTF-8", b'"\xff"'),
    ("overlong UTF-8", b'"\xc0\xaf"'),
    ("UTF-8 surrogate", b'"\xed\xa0\x80"'),
    ("truncated UTF-8", b'"\xe2\x82"'),
    ("byte order mark", b"\xef\xbb\xbf{}"),
    ("unterminated string", b'"abc'),
    ("unterminated array", b"[1,2"),
    ("unterminated object", b'{"a":1'),
    ("trailing comma in array", b"[1,]"),
    ("trailing comma in object", b'{"a":1,}'),
    ("missing value", b'{"a":}'),
    ("key that is not a string", b"{1:2}"),
    ("two values", b"{}{}"),
    ("trailing garbage", b"truex"),
    ("capitalised literal", b"True"),
    ("single quotes", b"'a'"),
    ("lone backslash", b'"\\"'),
    ("unknown escape", b'"\\x41"'),
    ("nesting deeper than the limit", b"[" * 9 + b"]" * 9),
]
write("canonical.json", {
    "note": "accept: decode(canonical) must give value and encode(value) must give canonical. reject: decode must fail.",
    "limits": {"max_bytes": 65536, "max_depth": 8},
    "accept": accept,
    "reject": [{"name": n, "input_hex": b.hex()} for n, b in rejects],
})

write_lines("canonical.txt",
            ["accept <canonical bytes as hex> <SHA-256 of those bytes>: decode must succeed and encode(decode(x)) = x",
             "reject <bytes as hex, or - for empty>: decode must fail",
             "the same cases, with names and values, are in canonical.json"],
            ["accept %s %s" % (a["canonical_hex"], a["sha256"]) for a in accept] + ["reject " + hx(b) for _, b in rejects])

# ---- identifiers --------------------------------------------------------------------------
C1 = "3f786850e387550fdab836ed7e6dc881de23001b"                       # a SHA-1 commit ID
C2 = "89e6c98d92887913cadf06b2adb97f26cde4849b"
C256 = "9f86d081884c7d659a2feaa0c55ad015a3bf4f1b2b0b822cd15d6c15b0f00a08"   # a SHA-256 commit ID
C256B = "60303ae22b998861bce3b28f33eec1be758a213c86c93c076dbe9f558c11c752"
K1 = "claude-code:5f0c2a9e-7b1d-4c3a-9e2f-0a1b2c3d4e5f"
K2 = "codex:0198d000-0000-7000-8000-000000000001"
K3 = K1 + ".a5381778ea3dc70c7"   # a sub-session of K1 (FORMATS 3.3, DECISIONS D32)


def sid(key):
    return sha(key.encode())


ids = []
for key in [K1, K2, "my-agent:run_42.b", K3]:
    s = sid(key)
    ids.append({"session_key": key, "session_id": s,
                "session_ref": "refs/register/sessions/%s/%s" % (s[:2], s),
                "remote_session_ref": "refs/register/remotes/origin/sessions/%s/%s" % (s[:2], s)})
bad_keys = ["", "claude-code", ":abc", "claude-code:", "Claude:abc", "claude_code:abc", "a:b:c", "a:b c", "a:b/c",
            "a:" + "x" * 129, "a" * 33 + ":x", "a:b\n", "-a:b\u00e9"]
GOOD_REMOTES = ["origin", "up.stream_2", "a-b", "_x", "a" * 64, "9", "a.lock.b"]
bad_commits = ["", "3f78", C1.upper(), C1 + "0", C1[:-1] + "g", " " + C1, C256 + "00", "-" + C1[1:]]
bad_remotes = ["", "-origin", ".origin", "a/b", "a b", "..", "a..b", "a.", "x.lock", "a" * 65, "or\u00edgin", "origin\n", "a:b", "a~1", "a^", "a?", "a*", "a[", "a\\b", "a@{b"]
write("ids.json", {"sessions": ids, "invalid_session_keys": bad_keys,
                   "valid_commit_ids": [C1, C256], "invalid_commit_ids": bad_commits,
                   "valid_remote_names": GOOD_REMOTES, "invalid_remote_names": bad_remotes})

write_lines("ids.txt",
            ["session <session key as hex> <session ID> <session ref>", "bad-session <key as hex, or ->",
             "commit <id>", "bad-commit <text as hex, or ->", "remote <name>", "bad-remote <text as hex, or ->"],
            ["session %s %s %s" % (i["session_key"].encode().hex(), i["session_id"], i["session_ref"]) for i in ids]
            + ["bad-session " + hx(k.encode()) for k in bad_keys]
            + ["commit " + c for c in [C1, C256]] + ["bad-commit " + hx(c.encode()) for c in bad_commits]
            + ["remote " + r for r in GOOD_REMOTES] + ["bad-remote " + hx(r.encode()) for r in bad_remotes])

# ---- records ------------------------------------------------------------------------------
def record(kind, value, path_fmt):
    b = canon(value)
    rid = sha(b)
    return {"type": kind, "value": value, "canonical_text": b.decode(), "record_id": rid, "path": path_fmt(rid)}


def link_path(commit):
    return lambda rid: "links/%s/%s/%s" % (commit[:2], commit, rid)


def sess_path(prefix, key):
    s = sid(key)
    return lambda rid: "%s/%s/%s/%s" % (prefix, s[:2], s, rid)


provider = {"agent": "claude-code", "client": "cli", "kind": "claude-code", "model": "claude-opus-5-6", "version": "2.1.284"}
transcript = {"bytes": 48211, "format": "claude-code-jsonl", "sha256": sha(b"example transcript")}
stats = {"prompts": 4, "redactions": 1, "responses": 9, "tokens": 37043, "tools": 21}
manifest1 = {"ended": 1766430050, "provider": provider, "replaces": [], "scope": "repo", "session": K1, "started": 1766429000,
             "stats": stats, "t": "snapshot", "title": "Add a Clear completed action", "transcript": transcript, "v": 1}
snap1 = sha(canon(manifest1))
manifest2 = dict(manifest1, ended=1766431000, replaces=[snap1],
                 stats=dict(stats, prompts=5, responses=12, tools=30, tokens=51220),
                 transcript={"bytes": 70333, "format": "claude-code-jsonl", "sha256": sha(b"example transcript, longer")})
snap2 = sha(canon(manifest2))
manifest3 = dict(manifest1, session=K3, parent=K1.split(":")[1], ended=1766430040, started=1766429500, title="Find where the list is rendered",
                 stats={"prompts": 1, "redactions": 0, "responses": 3, "tools": 7},
                 transcript={"bytes": 9120, "format": "claude-code-jsonl", "sha256": sha(b"example transcript of a sub-agent")})
snap3 = sha(canon(manifest3))
# FORMATS section 4, Prompt (DECISIONS D40). The other manifests have none, which is as valid.
PROMPT4 = "Add a \"Clear completed\" action:\n  - a button under the list\n  - it removes every item that is done"
manifest4 = dict(manifest1, ended=1766432000, replaces=[snap2], prompt={"bytes": len(PROMPT4.encode()), "start": PROMPT4},
                 transcript={"bytes": 81200, "format": "claude-code-jsonl", "sha256": sha(b"example transcript, with its prompt")})
snap4 = sha(canon(manifest4))
manifest5 = dict(manifest3, ended=1766430045, replaces=[snap3], prompt={"bytes": 5000, "start": "x" * 1021 + "\u00e9"},
                 transcript={"bytes": 9500, "format": "claude-code-jsonl", "sha256": sha(b"example transcript of a sub-agent, with its prompt")})
snap5 = sha(canon(manifest5))


def prompt_of(text):
    """The derivation of FORMATS section 4, written without the product's code."""
    control = lambda c: ord(c) <= 0x1F or 0x7F <= ord(c) <= 0x9F
    white = lambda c: (0x09 <= ord(c) <= 0x0D or ord(c) in (0x20, 0x85, 0xA0, 0x1680, 0x2028, 0x2029, 0x202F, 0x205F, 0x3000)
                       or 0x2000 <= ord(c) <= 0x200A)
    out = []
    for i, c in enumerate(text):
        if c == "\r" and text[i + 1:i + 2] == "\n":
            continue
        out.append(" " if control(c) and c != "\n" else c)
    a, b = 0, len(out)
    while a < b and white(out[a]):
        a += 1
    while b > a and white(out[b - 1]):
        b -= 1
    whole = "".join(out[a:b])
    if not whole:
        return None
    raw = whole.encode()
    cut = raw[:1024]
    while True:
        try:
            start = cut.decode()
            break
        except UnicodeDecodeError:
            cut = cut[:-1]
    e = len(start)
    while e > 0 and white(start[e - 1]):
        e -= 1
    return {"bytes": len(raw), "start": start[:e]}


prompt_cases = [(n, t, prompt_of(t)) for n, t in [
    ("plain", "Add a button"),
    ("spaces and lines around it", " \n\t Add a button \n\n"),
    ("lines and indentation stay", "Do this:\n    first\n\n    then  that"),
    ("carriage returns before line feeds go", "one\r\ntwo\r\n\r\nthree"),
    ("a carriage return alone becomes a space", "one\rtwo"),
    ("a tab becomes a space", "a\tb"),
    ("other control characters become spaces", "a\x00b\x1bc\x7fd\u0085e\u009ff"),
    ("only whitespace", " \n\t\u00a0\u2003\u3000 "),
    ("only control characters", "\x00\x01\x1f"),
    ("empty", ""),
    ("whitespace of the list at the ends", "\u00a0\u1680\u2000\u200a\u2028\u2029\u202f\u205f\u3000x\u3000\u2029"),
    ("characters that are no whitespace here stay at the ends", "\u200bx\u200b"),
    ("exactly 1,024 bytes", "y" * 1024),
    ("1,025 bytes", "y" * 1025),
    ("the cut falls inside a character", "y" * 1023 + "\u00e9" + "z"),
    ("the cut falls inside a character of four bytes", "y" * 1021 + "\U0001f600" + "z"),
    ("the cut falls behind spaces", "y" * 1000 + " " * 30 + "z"),
    ("the cut falls behind a line feed", "y" * 1023 + "\n" + "z"),
    ("long, with whitespace around it", "  " + "w" * 3000 + "\n"),
]]


def entry(manifest, snap):
    e = {k: v for k, v in manifest.items() if k != "title"}
    e["t"] = "session"
    e["snapshot"] = snap
    return e


void1 = record("void", {"at": 1766436000, "commit": C2, "session": K2, "t": "void", "v": 1}, lambda rid: "voids/%s/%s/%s" % (C2[:2], C2, rid))
records = [
    record("link", {"at": 1766430000, "commit": C1, "evidence": ["env:claude-code", "files:3", "tool-commit"], "kind": "agent", "session": K1, "t": "link", "v": 1}, link_path(C1)),
    record("link", {"at": 1766430003, "commit": C1, "evidence": ["files:3", "scan", "tool-commit"], "kind": "agent", "session": K1, "t": "link", "v": 1}, link_path(C1)),
    record("link", {"at": 1766430007, "commit": C1, "evidence": ["files:3", "scan"], "kind": "assisted", "session": K1, "t": "link", "v": 1}, link_path(C1)),
    record("link", {"at": 1766430009, "commit": C1, "evidence": ["files:99999"], "kind": "assisted", "session": K2, "t": "link", "v": 1}, link_path(C1)),
    record("link", {"at": 1766433000, "commit": C2, "evidence": ["rewrite:rebase"], "kind": "rewritten", "origin": C1, "session": K1, "t": "link", "v": 1}, link_path(C2)),
    record("link", {"at": 1766434000, "commit": C256, "evidence": ["forge:github:128"], "kind": "derived", "origin": C256B, "session": K1, "t": "link", "v": 1}, link_path(C256)),
    record("link", {"at": 1766434500, "commit": C2, "evidence": ["trailer"], "kind": "derived", "session": K2, "t": "link", "v": 1}, link_path(C2)),
    record("link", {"at": 1766435000, "commit": C2, "evidence": [], "kind": "manual", "session": K2, "t": "link", "v": 1}, link_path(C2)),
    void1,
    record("link", {"after": [void1["record_id"]], "at": 1766437000, "commit": C2, "evidence": [], "kind": "manual", "session": K2, "t": "link", "v": 1}, link_path(C2)),
    record("session", entry(manifest1, snap1), sess_path("sessions", K1)),
    record("session", entry(manifest2, snap2), sess_path("sessions", K1)),
    record("session", entry(manifest3, snap3), sess_path("sessions", K3)),
    record("tombstone", {"at": 1766440000, "session": K1, "snapshot": snap1, "t": "tombstone", "v": 1}, sess_path("tombstones", K1)),
    record("tombstone", {"at": 1766441000, "session": K2, "t": "tombstone", "v": 1}, sess_path("tombstones", K2)),
]
snapshots = [
    {"manifest": manifest1, "canonical_text": canon(manifest1).decode(), "snapshot_id": snap1,
     "paths": ["snapshots/%s/manifest" % snap1, "snapshots/%s/transcript" % snap1]},
    {"manifest": manifest2, "canonical_text": canon(manifest2).decode(), "snapshot_id": snap2,
     "paths": ["snapshots/%s/manifest" % snap2, "snapshots/%s/transcript" % snap2]},
    {"manifest": manifest3, "canonical_text": canon(manifest3).decode(), "snapshot_id": snap3,
     "paths": ["snapshots/%s/manifest" % snap3, "snapshots/%s/transcript" % snap3]},
    {"manifest": manifest4, "canonical_text": canon(manifest4).decode(), "snapshot_id": snap4,
     "paths": ["snapshots/%s/manifest" % snap4, "snapshots/%s/transcript" % snap4]},
    {"manifest": manifest5, "canonical_text": canon(manifest5).decode(), "snapshot_id": snap5,
     "paths": ["snapshots/%s/manifest" % snap5, "snapshots/%s/transcript" % snap5]},
]

L = lambda **kw: dict({"at": 1766430000, "commit": C1, "evidence": ["files:1"], "kind": "assisted", "session": K1, "t": "link", "v": 1}, **kw)


def without(d, k):
    return {a: b for a, b in d.items() if a != k}


invalid = [
    ("type with an uppercase letter", {"t": "Link", "v": 1}),
    ("type longer than 16 characters", {"t": "a" * 17, "v": 1}),
    ("version as a string", L(v="1")),
    ("link of version 2 without its commit", without(L(v=2), "commit")),
    ("tombstone of version 3 with a bad session key", {"at": 1, "session": "nokey", "t": "tombstone", "v": 3}),
    ("missing version", without(L(), "v")),
    ("version zero", L(v=0)),
    ("link: unknown key", L(author="Ada <ada@example.org>")),
    ("link: missing session", without(L(), "session")),
    ("link: bad commit ID", L(commit=C1[:12])),
    ("link: uppercase commit ID", L(commit=C1.upper())),
    ("link: bad session key", L(session="Claude Code:1")),
    ("link: unknown kind", L(kind="auto")),
    ("link: evidence not sorted", L(kind="agent", evidence=["tool-commit", "env:claude-code"])),
    ("link: evidence repeated", L(evidence=["files:1", "files:1"])),
    ("link: unknown evidence", L(evidence=["vibes"])),
    ("link: files:0", L(evidence=["files:0"])),
    ("link: files with leading zero", L(evidence=["files:03"])),
    ("link: files:100000", L(evidence=["files:100000"])),
    ("link: file count with a plus sign", L(evidence=["files:+1"])),
    ("link: file count zero", L(evidence=["files:0"])),
    ("link: file count with a space", L(evidence=["files: 1"])),
    ("link: forge number with a plus sign", L(kind="derived", evidence=["forge:github:+7"], origin=C2)),
    ("link: forge number above 2^53 - 1", L(kind="derived", evidence=["forge:github:9007199254740992"], origin=C2)),
    ("link: two file counts", L(evidence=["files:1", "files:2"])),
    ("link: agent with two file counts", L(kind="agent", evidence=["files:1", "files:2", "tool-commit"])),
    ("link: agent from a scan with env evidence", L(kind="agent", evidence=["env:claude-code", "scan", "tool-commit"])),
    ("link: agent from a scan without tool-commit", L(kind="agent", evidence=["env:claude-code", "scan"])),
    ("link: agent with a trailer tag", L(kind="agent", evidence=["tool-commit", "trailer"])),
    ("link: env of another provider", L(kind="agent", evidence=["env:codex"])),
    ("link: rewritten with a second tag", L(kind="rewritten", evidence=["files:1", "rewrite:amend"], origin=C2)),
    ("link: rewritten with two rewrite tags", L(kind="rewritten", evidence=["rewrite:amend", "rewrite:rebase"], origin=C2)),
    ("link: derived with two tags", L(kind="derived", evidence=["patch-id", "range"], origin=C2)),
    ("link: derived from a trailer with an origin", L(kind="derived", evidence=["trailer"], origin=C2)),
    ("link: derived through a forge without origin", L(kind="derived", evidence=["forge:gitlab:7"])),
    ("link: forge number zero", L(kind="derived", evidence=["forge:github:0"], origin=C2)),
    ("link: forge number with leading zeros", L(kind="derived", evidence=["forge:github:001"], origin=C2)),
    ("link: unknown forge", L(kind="derived", evidence=["forge:bitbucket:1"], origin=C2)),
    ("link: origin of another length than the commit", L(kind="rewritten", evidence=["rewrite:amend"], origin=C256)),
    ("link: manual with an origin", L(kind="manual", evidence=[], origin=C2)),
    ("link: after on a link that is not manual", L(after=[sha(b"v")])),
    ("link: empty after", L(kind="manual", evidence=[], after=[])),
    ("link: after not sorted", L(kind="manual", evidence=[], after=sorted([sha(b"x"), sha(b"y")], reverse=True))),
    ("link: after with a short ID", L(kind="manual", evidence=[], after=["abcd"])),
    ("link: after with 17 IDs", L(kind="manual", evidence=[], after=sorted(sha(bytes([i])) for i in range(17)))),
    ("link: agent without env or tool-commit", L(kind="agent", evidence=["files:2"])),
    ("link: assisted with env evidence", L(kind="assisted", evidence=["env:claude-code", "files:2"])),
    ("link: assisted without files", L(kind="assisted", evidence=["scan"])),
    ("link: origin on an agent link", L(kind="agent", evidence=["tool-commit"], origin=C2)),
    ("link: rewritten without origin", L(kind="rewritten", evidence=["rewrite:amend"])),
    ("link: rewritten without rewrite evidence", L(kind="rewritten", evidence=["files:1"], origin=C2)),
    ("link: rewritten with origin equal to commit", L(kind="rewritten", evidence=["rewrite:amend"], origin=C1)),
    ("link: derived without origin and without trailer", L(kind="derived", evidence=["patch-id"])),
    ("link: manual with evidence", L(kind="manual", evidence=["files:1"])),
    ("link: time above the limit", L(at=99999999999 + 1)),
    ("void: extra key", {"at": 1, "commit": C1, "kind": "agent", "session": K1, "t": "void", "v": 1}),
    ("session: title in a ledger record", dict(entry(manifest1, snap1), title="x")),
    ("session: prompt in a ledger record", dict(entry(manifest1, snap1), prompt={"bytes": 1, "start": "x"})),
    ("session: missing snapshot", without(entry(manifest1, snap1), "snapshot")),
    ("session: bad snapshot ID", dict(entry(manifest1, snap1), snapshot=snap1[:40])),
    ("session: provider kind differs from the session key", dict(entry(manifest1, snap1), provider=dict(provider, kind="codex"))),
    ("session: unknown scope", dict(entry(manifest1, snap1), scope="public")),
    ("session: started after ended", dict(entry(manifest1, snap1), started=1766430051)),
    ("session: replaces not sorted", dict(entry(manifest1, snap1), replaces=sorted([sha(b"x"), sha(b"y")], reverse=True))),
    ("session: replaces itself", dict(entry(manifest1, snap1), replaces=[snap1])),
    ("session: model with a control character", dict(entry(manifest1, snap1), provider=dict(provider, model="m\n"))),
    ("session: agent with a space", dict(entry(manifest1, snap1), provider=dict(provider, agent="Claude Code"))),
    ("session: model with a slash", dict(entry(manifest1, snap1), provider=dict(provider, model="src/private"))),
    ("session: client starting with a dot", dict(entry(manifest1, snap1), provider=dict(provider, client=".x"))),
    ("session: version of 65 characters", dict(entry(manifest1, snap1), provider=dict(provider, version="1" * 65))),
    ("session: replaces with 17 IDs", dict(entry(manifest1, snap1), replaces=sorted(sha(bytes([i])) for i in range(17)))),
    ("session: transcript sha256 too short", dict(entry(manifest1, snap1), transcript=dict(transcript, sha256="abcd"))),
    ("session: unknown stats key", dict(entry(manifest1, snap1), stats=dict(stats, cost=3))),
    ("session: parent is the session itself", dict(entry(manifest1, snap1), parent=K1.split(":")[1])),
    ("session: parent is a session key, not a native ID", dict(entry(manifest3, snap3), parent=K1)),
    ("session: empty parent", dict(entry(manifest3, snap3), parent="")),
    ("session: parent of 129 characters", dict(entry(manifest3, snap3), parent="x" * 129)),
    ("session: parent with a space", dict(entry(manifest3, snap3), parent="a b")),
    ("session: parent that is not a string", dict(entry(manifest3, snap3), parent=7)),
    ("tombstone: reason text", {"at": 1, "reason": "leaked key", "session": K1, "t": "tombstone", "v": 1}),
]
write("records.json", {
    "note": "valid: value must validate, encode to canonical_text, hash to record_id and live at path. snapshots: manifests. prompts: the redacted text of a first prompt and the prompt object that a manifest gets for it (FORMATS 4), none where the key is absent. invalid: canonical, and a ledger record reader must refuse it. invalid_snapshots: canonical, and a manifest reader must refuse it. newer: unknown format (FORMATS 3.0), must be kept and reported, not refused.",
    "valid": records,
    "snapshots": snapshots,
    "prompts": [dict({"name": n, "text": t}, **({"prompt": p} if p else {})) for n, t, p in prompt_cases],
    "invalid": [{"name": n, "canonical_text": canon(v).decode()} for n, v in invalid],
    "invalid_snapshots": [{"name": n, "canonical_text": canon(v).decode()} for n, v in [
        ("title with a leading space", dict(manifest1, title=" x")),
        ("title with a trailing space", dict(manifest1, title="x ")),
        ("empty title", dict(manifest1, title="")),
        ("title of 201 bytes", dict(manifest1, title="x" * 201)),
        ("title with a tab", dict(manifest1, title="a\tb")),
        ("title with U+007F", dict(manifest1, title="a\x7fb")),
        ("prompt that is a string", dict(manifest1, prompt="x")),
        ("prompt without bytes", dict(manifest1, prompt={"start": "x"})),
        ("prompt without start", dict(manifest1, prompt={"bytes": 1})),
        ("prompt with another key", dict(manifest1, prompt={"bytes": 1, "lines": 1, "start": "x"})),
        ("prompt with an empty start", dict(manifest1, prompt={"bytes": 0, "start": ""})),
        ("prompt with a start of 1,025 bytes", dict(manifest1, prompt={"bytes": 1025, "start": "x" * 1025})),
        ("prompt with a leading space", dict(manifest1, prompt={"bytes": 2, "start": " x"})),
        ("prompt with a trailing line feed", dict(manifest1, prompt={"bytes": 2, "start": "x\n"})),
        ("prompt with a trailing U+3000", dict(manifest1, prompt={"bytes": 4, "start": "x\u3000"})),
        ("prompt with a tab", dict(manifest1, prompt={"bytes": 3, "start": "a\tb"})),
        ("prompt with a carriage return", dict(manifest1, prompt={"bytes": 4, "start": "a\r\nb"})),
        ("prompt with U+007F", dict(manifest1, prompt={"bytes": 3, "start": "a\x7fb"})),
        ("prompt with U+0085", dict(manifest1, prompt={"bytes": 4, "start": "a\u0085b"})),
        ("prompt whose bytes are fewer than its start", dict(manifest1, prompt={"bytes": 2, "start": "abc"})),
        ("prompt whose bytes are more than its start and not above 1,024", dict(manifest1, prompt={"bytes": 1024, "start": "abc"})),
        ("prompt whose bytes are a string", dict(manifest1, prompt={"bytes": "3", "start": "abc"})),
        ("a snapshot key in a manifest", dict(manifest1, snapshot=snap1)),
        ("a manifest whose parent is its own session", dict(manifest1, parent=K1.split(":")[1])),
        ("type session in a manifest", dict(manifest1, t="session")),
    ]],
    "newer": [{"name": n, "canonical_text": canon(v).decode()} for n, v in [
        ("link with version 2 and an unknown field", L(v=2, weight=7)),
        ("a type this version does not know", {"t": "note", "v": 1}),
        ("a type this version does not know, with fields", {"about": C1, "t": "note", "v": 4}),
        ("tombstone with version 3", {"at": 1, "session": K1, "t": "tombstone", "v": 3, "why": 2}),
    ]],
})

# ---- families -------------------------------------------------------------------------------
# FORMATS 3.3, "Sub-sessions": the root of each session, from the parents alone. A session that is
# not listed has no entry in the ledger.
def roots(parents):
    out = {}
    for key in sorted(parents):
        provider = key.split(":")[0]
        cur, passed, root = key, {key}, None
        for _ in range(16):
            p = parents[cur]
            nxt = None if p is None else provider + ":" + p
            if nxt is None or nxt not in parents:
                root = cur
                break
            if nxt in passed:
                break
            passed.add(nxt)
            cur = nxt
        else:
            p = parents[cur]
            if p is None or provider + ":" + p not in parents:
                root = cur
        out[key] = key if root is None else root
    return out


def fam(name, pairs):
    parents = {k: p for k, p in pairs}
    return {"name": name, "sessions": [{"session": k, "parent": p} for k, p in pairs], "roots": roots(parents)}


chain = lambda n: [("p:s0", None)] + [("p:s%d" % i, "s%d" % (i - 1)) for i in range(1, n + 1)]
families = [
    fam("one session", [("p:a", None)]),
    fam("a session and two it started", [("p:a", None), ("p:a.1", "a"), ("p:a.2", "a")]),
    fam("three levels", [("p:a", None), ("p:b", "a"), ("p:c", "b")]),
    fam("a parent that the ledger has no entry for", [("p:b", "a"), ("p:c", "b")]),
    fam("the same native ID under two providers is two sessions", [("p:a", None), ("q:a", None), ("q:b", "a"), ("p:b", "a")]),
    fam("a cycle of two: each is its own root", [("p:a", "b"), ("p:b", "a")]),
    fam("a session under a cycle is its own root", [("p:a", "b"), ("p:b", "a"), ("p:c", "a")]),
    fam("a chain of 16 steps reaches the root", chain(16)),
    fam("a chain of 17 steps: the last session is its own root", chain(17)),
    fam("two families", [("p:a", None), ("p:a.1", "a"), ("p:x", None), ("p:x.1", "x")]),
]
write("families.json", {
    "note": "FORMATS 3.3, sub-sessions. sessions: the sessions that have an entry, each with the parent its entries state (a native ID, or null). roots: for each of them, the session key of its root.",
    "cases": families,
})

# ---- ledger trees ---------------------------------------------------------------------------
# A second, independent statement of FORMATS 3.0 to 3.4 as they apply to a whole ledger: which
# links count for a pair, which snapshots of a session are current. The product's code is
# tested against the answers computed here; nothing is shared.
LEDGER_FORMAT = "gitregister-ledger 1\n"
KNOWN = {"link": "links", "void": "voids", "session": "sessions", "tombstone": "tombstones"}
KIND_ORDER = ["agent", "assisted", "rewritten", "derived", "manual"]


def rec_path(value, cls=None):
    b = canon(value)
    key = value["commit"] if value["t"] in ("link", "void") else sid(value["session"])
    return "%s/%s/%s/%s" % (cls or KNOWN[value["t"]], key[:2], key, sha(b))


def tree_of(values, extra=()):
    """The entries of a ledger tree holding these records: path, text, sorted by path."""
    entries = {"format": LEDGER_FORMAT}
    for v in values:
        if isinstance(v, tuple):          # (path, text): a record this model does not read
            entries[v[0]] = v[1]
        else:
            entries[rec_path(v)] = canon(v).decode()
    for path, text in extra:
        entries[path] = text
    return [{"path": p, "text": entries[p]} for p in sorted(entries)]


def expect(values, unknown=()):
    known = [v for v in values if not isinstance(v, tuple) and v["v"] == 1 and v["t"] in KNOWN]
    pairs = {}
    for v in known:
        if v["t"] in ("link", "void"):
            pairs.setdefault((v["commit"], v["session"]), {"links": [], "voids": []})["links" if v["t"] == "link" else "voids"].append(v)
    out_pairs = []
    for (commit, session) in sorted(pairs):
        p = pairs[(commit, session)]
        void_ids = {sha(canon(v)) for v in p["voids"]}
        manual = [l for l in p["links"] if l["kind"] == "manual"]
        answered = {i for l in manual for i in l.get("after", []) if i in void_ids}
        if not void_ids:
            counting, withdrawn = p["links"], False
        elif void_ids - answered:
            counting, withdrawn = [], True
        else:
            counting, withdrawn = manual, False
        logical = {}
        for l in counting:
            g = logical.setdefault((KIND_ORDER.index(l["kind"]), l.get("origin", "")), {"kind": l["kind"], "evidence": set(), "at": l["at"]})
            g["evidence"] |= set(l["evidence"])
            g["at"] = min(g["at"], l["at"])
            if "origin" in l:
                g["origin"] = l["origin"]
        links = []
        for k in sorted(logical):
            g = logical[k]
            g["evidence"] = sorted(g["evidence"])
            links.append(g)
        out_pairs.append({"commit": commit, "session": session, "withdrawn": withdrawn, "links": links})

    sessions = {}
    for v in known:
        if v["t"] in ("session", "tombstone"):
            sessions.setdefault(v["session"], {"entries": [], "tombstones": []})["entries" if v["t"] == "session" else "tombstones"].append(v)
    out_sessions = []
    for key in sorted(sessions, key=sid):
        s = sessions[key]
        purged = any("snapshot" not in t for t in s["tombstones"])
        scrubbed = sorted({t["snapshot"] for t in s["tombstones"] if "snapshot" in t})
        by_snap = {}
        for e in s["entries"]:
            by_snap.setdefault(e["snapshot"], []).append(e)
        replaced = {r for e in s["entries"] for r in e["replaces"]}
        conflicts = sorted(i for i, es in by_snap.items() if len(es) > 1)
        current = [] if purged else sorted(i for i in by_snap if i not in replaced and i not in scrubbed)
        # The snapshot a reader shows: most transcript bytes, then smallest ID; one with conflicting entries after all others.
        order = sorted(current, key=lambda i: (True, 0, i) if i in conflicts else (False, -by_snap[i][0]["transcript"]["bytes"], i))
        out_sessions.append({"session": key, "session_id": sid(key), "purged": purged, "scrubbed": scrubbed,
                             "current": current, "shown": order[0] if order else None,
                             "diverged": len(current) > 1, "conflicts": conflicts})
    return {"pairs": out_pairs, "sessions": out_sessions, "unknown_format": len(values) - len(known) + len(unknown)}


T0 = 1766430000
lk = lambda kind, commit, session, at, ev, **kw: dict({"at": at, "commit": commit, "evidence": ev, "kind": kind, "session": session, "t": "link", "v": 1}, **kw)
vd = lambda commit, session, at: {"at": at, "commit": commit, "session": session, "t": "void", "v": 1}
vid = lambda v: sha(canon(v))
agent1 = lk("agent", C1, K1, T0, ["env:claude-code", "tool-commit"])
agent2 = lk("agent", C1, K1, T0 + 5, ["files:2", "scan", "tool-commit"])
assisted1 = lk("assisted", C1, K1, T0 + 5, ["files:2", "scan"])
manual0 = lk("manual", C1, K1, T0 + 9, [])
void_a = vd(C1, K1, T0 + 100)
void_b = vd(C1, K1, T0 + 101)
late_obs = lk("assisted", C1, K1, T0 + 500, ["files:1"])
answer_a = lk("manual", C1, K1, T0 + 200, [], after=[vid(void_a)])
answer_b = lk("manual", C1, K1, T0 + 201, [], after=[vid(void_b)])
many_voids = [vd(C2, K2, T0 + i) for i in range(17)]
many_ids = sorted(vid(v) for v in many_voids)
answer_16 = lk("manual", C2, K2, T0 + 300, [], after=many_ids[:16])
answer_17th = lk("manual", C2, K2, T0 + 301, [], after=many_ids[16:])
other_pair_void = vd(C2, K1, T0 + 100)
wrong_answer = lk("manual", C1, K1, T0 + 200, [], after=sorted([vid(other_pair_void), sha(b"no such record")]))
copied = lk("rewritten", C2, K1, T0 + 50, ["rewrite:amend"], origin=C1)
copied2 = lk("rewritten", C2, K1, T0 + 60, ["rewrite:rebase"], origin=C1)


def snap(session, n_bytes, replaces, ended, tag):
    m = {"ended": ended, "provider": {"kind": session.split(":")[0]}, "replaces": sorted(replaces), "scope": "repo", "session": session,
         "stats": {"prompts": 1, "redactions": 0, "responses": 1, "tokens": 0, "tools": 0}, "t": "snapshot",
         "transcript": {"bytes": n_bytes, "format": "claude-code-jsonl", "sha256": sha(tag.encode())}, "v": 1}
    i = sha(canon(m))
    return i, entry(m, i), m


sa, ea, ma = snap(K1, 100, [], T0, "a")
sb, eb, mb = snap(K1, 200, [sa], T0 + 10, "b")
sc, ec, mc = snap(K1, 300, [sb], T0 + 20, "c")
sd, ed, md = snap(K1, 250, [sa], T0 + 15, "d")          # a second continuation of a: diverges from b
se, ee, me = snap(K1, 250, [sa], T0 + 16, "e")          # same size as d
sx, ex, mx = snap(K1, 400, [sha(b"never seen")], T0 + 30, "x")
tomb = lambda session, at, snapshot=None: dict({"at": at, "session": session, "t": "tombstone", "v": 1}, **({"snapshot": snapshot} if snapshot else {}))
false_c = dict(ec, replaces=sorted([sb, sd]))          # a second, different entry for snapshot c
s2a, e2a, m2a = snap(K2, 50, [], T0, "k2 a")
s2b, e2b, m2b = snap(K2, 60, [sa], T0 + 1, "k2 b")     # names a snapshot of another session: no effect there
newer_link = {"at": T0, "commit": C1, "session": K1, "t": "link", "v": 2, "weight": 7}
note = {"about": C1, "t": "note", "v": 1}
newer_entry = {"session": K1, "t": "session", "v": 2}
note_path = "note/%s/%s/%s" % (C1[:2], C1, sha(canon(note)))

ledger_cases = [
    ("observations of one link are grouped", [agent1, agent2, assisted1]),
    ("an open void withdraws the pair, also for an observation recorded later", [agent1, assisted1, void_a, late_obs]),
    ("an answered void: only the manual links count", [agent1, assisted1, manual0, void_a, answer_a, late_obs]),
    ("two voids, one answered: withdrawn", [agent1, void_a, void_b, answer_a]),
    ("two voids answered by two links", [agent1, void_a, void_b, answer_a, answer_b]),
    ("seventeen voids answered by two links", many_voids + [answer_16, answer_17th]),
    ("seventeen voids, sixteen answered: withdrawn", many_voids + [answer_16]),
    ("after that names another pair's void and a missing record has no effect", [agent1, void_a, other_pair_void, wrong_answer]),
    ("a void without any link", [void_a]),
    ("a void does not reach the copies on a rewritten commit", [agent1, void_a, copied, copied2]),
    ("a chain of three snapshots", [ea, eb, ec]),
    ("two continuations of one snapshot: diverged, the longer is shown", [ea, eb, ed]),
    ("diverged with equal size: the smaller ID is shown", [ea, ed, ee]),
    ("the newest snapshot is scrubbed: nothing older comes back", [ea, eb, ec, tomb(K1, T0 + 99, sc)]),
    ("a purged session", [ea, eb, tomb(K1, T0 + 99)]),
    ("a snapshot that replaces one this ledger never had", [ex]),
    ("two entries for one snapshot: both replace, the snapshot is in conflict", [ea, eb, ed, ec, false_c]),
    ("replaces across sessions has no effect", [ea, e2a, e2b]),
    ("a tombstone for a snapshot without an entry", [ea, tomb(K1, T0 + 99, sha(b"elsewhere"))]),
    ("links and sessions together", [agent1, assisted1, copied, ea, eb, e2a]),
]
C256C = sha(b"another commit")
void_k2 = vd(C1, K2, T0 + 100)


def search(make, ok):
    """The first of a numbered family of snapshots that has the wanted relation of IDs."""
    for n in range(10000):
        x = make("search %d" % n)
        if ok(x[0]):
            return x
    raise SystemExit("no snapshot found")


s_long, e_long, _ = search(lambda tag: snap(K1, 500, [sa], T0 + 17, tag), lambda i: i > sd)            # longer than d, and a larger ID
s_cf, e_cf, _ = search(lambda tag: snap(K1, 900, [sa], T0 + 18, tag), lambda i: i < sd)                # larger than d, a smaller ID, in conflict below
false_cf = dict(e_cf, stats=dict(e_cf["stats"], prompts=7))
s_cg, e_cg, _ = search(lambda tag: snap(K1, 950, [sa], T0 + 19, tag), lambda i: i > s_cf)              # in conflict too: more bytes, larger ID
false_cg = dict(e_cg, stats=dict(e_cg["stats"], prompts=7))
s_ind, e_ind, _ = snap(K1, 120, [], T0 + 2, "independent")
s_dj, e_dj, _ = snap(K1, 600, [sa], T0 + 25, "disjoint")
false_dj = dict(e_dj, replaces=[s_ind])
ledger_cases += [
    ("every kind for one pair, two origins of one kind, a SHA-256 commit", [
        lk("manual", C256, K1, T0 + 9, []),
        lk("derived", C256, K1, T0 + 8, ["forge:gitlab:5"], origin=C256B),
        lk("derived", C256, K1, T0 + 7, ["trailer"]),
        lk("rewritten", C256, K1, T0 + 6, ["rewrite:rebase"], origin=C256C),
        lk("rewritten", C256, K1, T0 + 5, ["rewrite:amend"], origin=C256B),
        lk("rewritten", C256, K1, T0 + 4, ["rewrite:rebase"], origin=C256B),
        lk("assisted", C256, K1, T0 + 3, ["files:1"]),
        lk("agent", C256, K1, T0 + 2, ["env:claude-code"]),
    ]),
    ("a manual link that names the void of another session of the same commit answers nothing",
     [lk("assisted", C1, K2, T0, ["files:1"]), void_k2, lk("assisted", C1, K1, T0, ["files:1"]), lk("manual", C1, K1, T0 + 200, [], after=[vid(void_k2)])]),
    ("diverged: the longer snapshot is shown although its ID is larger", [ea, ed, e_long]),
    ("diverged: a snapshot in conflict comes last although it is longer and its ID smaller", [ea, ed, e_cf, false_cf]),
    ("diverged: two snapshots in conflict are ranked by ID alone", [ea, e_cf, false_cf, e_cg, false_cg]),
    ("the replaces lists of both conflicting entries count", [ea, e_ind, e_dj, false_dj]),
]
ledgers = [{"name": n, "entries": tree_of(vs), "expect": expect(vs)} for n, vs in ledger_cases]
ledgers.append({"name": "records of unknown format are kept and counted", "entries": tree_of([agent1, newer_link], [(note_path, canon(note).decode())]),
                "expect": expect([agent1, newer_link], unknown=[note])})

merge_cases = [
    ("a replacement chain arrives in pieces", [[ea], [eb], [ec]]),
    ("a clone that still holds the first snapshot meets one that holds only the last", [[ea], [ea, eb, ec]]),
    ("link, void and answer from three clones", [[agent1], [agent1, void_a], [agent1, void_a, answer_a]]),
    ("a void that the answering clone never saw", [[agent1, void_a, answer_a], [agent1, void_b]]),
    ("two clones answer different voids", [[void_a, void_b, answer_a], [void_a, void_b, answer_b]]),
    ("two clones withdraw in the same second, and one of them links again", [[agent1, void_a, answer_a], [agent1, void_a]]),
    ("a scrub and a continuation made apart", [[ea, eb, tomb(K1, T0 + 99, sb)], [ea, eb, ec]]),
    ("a purge and a later capture made apart", [[ea, tomb(K1, T0 + 99)], [ea, eb]]),
    ("conflicting entries from two clones", [[ea, eb, ec], [ea, eb, ed, false_c]]),
    ("observations of one link from two clones", [[agent1], [agent2, assisted1], []]),
    ("records of unknown format survive a merge byte for byte", [[agent1, newer_link], [agent1, (note_path, canon(note).decode())], [void_a]]),
]
merges = []
for n, parts in merge_cases:
    seen, allv = set(), []
    for part in parts:
        for v in part:
            k = v if isinstance(v, tuple) else canon(v)
            if k not in seen:
                seen.add(k); allv.append(v)
    merges.append({"name": n, "parts": [tree_of(p) for p in parts], "union": tree_of(allv), "expect": expect(allv)})

good = tree_of([agent1, ea])
def broken(change):
    entries = {e["path"]: e["text"] for e in good}
    change(entries)
    return [{"path": p, "text": entries[p]} for p in sorted(entries)]
def put(path, text):
    return lambda e: e.__setitem__(path, text)
def move(old_prefix, new_path):
    def f(e):
        old = next(p for p in e if p.startswith(old_prefix))
        e[new_path(old)] = e.pop(old)
    return f
a1 = canon(agent1).decode()
invalid_trees = [{"name": n, "entries": broken(c)} for n, c in [
    ("no format file", lambda e: e.pop("format")),
    ("another format version", put("format", "gitregister-ledger 2\n")),
    ("format without its newline", put("format", "gitregister-ledger 1")),
    ("a file at the top that is not a class", put("README", "hello\n")),
    ("a record directly under its class", put("links/" + sha(a1.encode()), a1)),
    ("a path of five parts", move("links/", lambda p: p + "/x")),
    ("the wrong fan-out directory", move("links/", lambda p: "links/00/" + p.split("/", 2)[2])),
    ("a link under voids", move("links/", lambda p: "voids/" + p.split("/", 1)[1])),
    ("a link under another commit", move("links/", lambda p: "links/%s/%s/%s" % (C2[:2], C2, p.rsplit("/", 1)[1]))),
    ("a name that is not the hash of the blob", move("links/", lambda p: p.rsplit("/", 1)[0] + "/" + sha(b"other"))),
    ("a blob that is not a valid record", put(rec_path(agent1).rsplit("/", 1)[0] + "/" + sha(canon(without(agent1, "evidence"))), canon(without(agent1, "evidence")).decode())),
    ("a newer session entry under another session", put("sessions/%s/%s/%s" % (sid(K2)[:2], sid(K2), sha(canon(newer_entry))), canon(newer_entry).decode())),
    ("a blob that is not canonical", put(rec_path(agent1).rsplit("/", 1)[0] + "/" + sha((a1 + "\n").encode()), a1 + "\n")),
    ("an unknown type in a known class", put("links/%s/%s/%s" % (C1[:2], C1, sha(canon(note))), canon(note).decode())),
    ("a known type in a class of its own invention", put("note/%s/%s/%s" % (C1[:2], C1, sha(a1.encode())), a1)),
    ("a class name with an uppercase letter", put("Note/%s/%s/%s" % (C1[:2], C1, sha(canon(note))), canon(note).decode())),
    ("a newer link whose commit is not the one of its path", put("links/%s/%s/%s" % (C2[:2], C2, sha(canon(newer_link))), canon(newer_link).decode())),
    ("a session entry under another session", move("sessions/", lambda p: "sessions/%s/%s/%s" % (sid(K2)[:2], sid(K2), p.rsplit("/", 1)[1]))),
    ("a key that is neither a commit ID nor a session ID", put("note/ab/abcdef/%s" % sha(canon(note)), canon(note).decode())),
    ("a class named like the format file", put("format/%s/%s/%s" % (C1[:2], C1, sha(canon(note))), canon(note).decode())),
]]
invalid_trees.append({"name": "a record with the executable bit", "entries": [dict(e, mode="100755") if e["path"].startswith("links/") else e for e in good]})
invalid_trees.append({"name": "a symbolic link", "entries": [dict(e, mode="120000") if e["path"].startswith("links/") else e for e in good]})

# ---- what a command writes --------------------------------------------------------------------
def pair_of(values, commit, session):
    links = [v for v in values if v["t"] == "link" and v["v"] == 1 and v["commit"] == commit and v["session"] == session]
    voids = [v for v in values if v["t"] == "void" and v["v"] == 1 and v["commit"] == commit and v["session"] == session]
    ids = {vid(v) for v in voids}
    manual = [l for l in links if l["kind"] == "manual"]
    answered = {i for l in manual for i in l.get("after", []) if i in ids}
    return links, voids, sorted(ids - answered), manual


def do_link(values, commit, session, now):
    links, voids, open_ids, manual = pair_of(values, commit, session)
    if open_ids:
        return [lk("manual", commit, session, now, [], after=open_ids[i:i + 16]) for i in range(0, len(open_ids), 16)]
    if manual:
        return []
    return [lk("manual", commit, session, now, [])]


def do_unlink(values, commit, session, now):
    links, voids, open_ids, manual = pair_of(values, commit, session)
    if open_ids:
        return []
    at = now
    named = {i for l in manual for i in l.get("after", [])}
    while vid(vd(commit, session, at)) in named:
        at += 1
    return [vd(commit, session, at)]


def do_observe(values, link):
    links, voids, open_ids, manual = pair_of(values, link["commit"], link["session"])
    if voids:
        return []
    same = [l for l in links if l["kind"] == link["kind"] and l.get("origin") == link.get("origin")]
    if any(set(link["evidence"]) <= set(l["evidence"]) for l in same):
        return []
    return [link]


NOW = T0 + 1000
C3 = "2fd4e1c67a2d28fced849ee1bb76e7391b93eb12"
plan_cases = [
    ("link: a pair with no record", [], "link", C1, K1, NOW),
    ("link: a pair with an observed link", [agent1], "link", C1, K1, NOW),
    ("link: a pair that has a manual link", [agent1, manual0], "link", C1, K1, NOW),
    ("link: another pair has the manual link", [manual0], "link", C2, K1, NOW),
    ("link: one open void", [agent1, void_a], "link", C1, K1, NOW),
    ("link: two voids, one answered", [agent1, void_a, void_b, answer_a], "link", C1, K1, NOW),
    ("link: every void answered", [agent1, void_a, answer_a], "link", C1, K1, NOW),
    ("link: seventeen open voids take two records", many_voids, "link", C2, K2, NOW),
    ("link: seventeen voids, sixteen answered", many_voids + [answer_16], "link", C2, K2, NOW),
    ("unlink: a pair with an observed link", [agent1], "unlink", C1, K1, NOW),
    ("unlink: a pair with no record", [], "unlink", C1, K1, NOW),
    ("unlink: already withdrawn", [agent1, void_a], "unlink", C1, K1, NOW),
    ("unlink: after an answered void, later", [agent1, void_a, answer_a], "unlink", C1, K1, NOW),
    ("unlink: after an answered void, within the same second", [agent1, void_a, answer_a], "unlink", C1, K1, void_a["at"]),
    ("unlink: after an answered void, with a clock that is behind", [agent1, void_a, void_b, answer_a, answer_b], "unlink", C1, K1, T0),
    ("unlink: a void at the latest time there is, answered",
     [agent1, vd(C1, K1, 99999999999), lk("manual", C1, K1, T0 + 9, [], after=[vid(vd(C1, K1, 99999999999))])], "unlink", C1, K1, NOW),
    ("unlink: a manual link already names the void that this second and the next would give",
     [agent1, lk("manual", C1, K1, T0 + 9, [], after=sorted([vid(vd(C1, K1, NOW)), vid(vd(C1, K1, NOW + 1))]))], "unlink", C1, K1, NOW),
]
plans = [{"name": n, "ledger": tree_of(vs), "op": op, "commit": c, "session": k, "now": now,
          "writes": [canon(v).decode() for v in (do_link if op == "link" else do_unlink)(vs, c, k, now)]}
         for n, vs, op, c, k, now in plan_cases]
observe_cases = [
    ("observe: a pair with no record", [], agent1),
    ("observe: the same record again", [agent1], agent1),
    ("observe: less evidence than a record has", [agent1], lk("agent", C1, K1, NOW, ["tool-commit"])),
    ("observe: evidence that no single record has", [agent1], agent2),
    ("observe: evidence that two records have between them, and none alone", [agent1, agent2], lk("agent", C1, K1, NOW, ["env:claude-code", "files:2", "tool-commit"])),
    ("observe: another kind for the same pair", [agent1], assisted1),
    ("observe: the same kind with another origin", [copied], lk("rewritten", C2, K1, NOW, ["rewrite:amend"], origin=C3)),
    ("observe: the same kind and origin", [copied], lk("rewritten", C2, K1, NOW, ["rewrite:amend"], origin=C1)),
    ("observe: the pair has an open void", [agent1, void_a], late_obs),
    ("observe: the pair has an answered void", [agent1, void_a, answer_a], late_obs),
    ("observe: another pair has the void", [other_pair_void], late_obs),
]
plans += [{"name": n, "ledger": tree_of(vs), "op": "observe", "link": canon(l).decode(), "writes": [canon(v).decode() for v in do_observe(vs, l)]}
          for n, vs, l in observe_cases]

# ---- session trees --------------------------------------------------------------------------
SESSION_FORMAT = "gitregister-session 1\n"


def real_snap(session, text, replaces, ended, title=None):
    m = {"ended": ended, "provider": {"kind": session.split(":")[0]}, "replaces": sorted(replaces), "scope": "repo", "session": session,
         "stats": {"prompts": text.count('"type":"user"'), "redactions": 0, "responses": text.count('"type":"assistant"'), "tokens": 0, "tools": 0}, "t": "snapshot",
         "transcript": {"bytes": len(text.encode()), "format": "claude-code-jsonl", "sha256": sha(text.encode())}, "v": 1}
    if title:
        m["title"] = title
    i = sha(canon(m))
    return {"id": i, "entry": entry(m, i), "manifest": m, "text": text}


def stree(snaps, extra=(), drop=()):
    entries = {"format": SESSION_FORMAT}
    for x in snaps:
        entries["snapshots/%s/manifest" % x["id"]] = canon(x["manifest"]).decode()
        entries["snapshots/%s/transcript" % x["id"]] = x["text"]
    for path, text in extra:
        entries[path] = text
    for path in drop:
        entries.pop(path)
    return [{"path": q, "text": entries[q]} for q in sorted(entries)]


def use(snaps, ledger):
    """Which snapshots of a tree a reader uses, given the ledger: current, and described by an entry that is the manifest's projection."""
    exp = expect(ledger)
    current = {i for se in exp["sessions"] for i in se["current"]}
    texts = {canon(v) for v in ledger}
    used = sorted(x["id"] for x in snaps if x["id"] in current and canon(x["entry"]) in texts)
    mismatched = sorted(x["id"] for x in snaps if x["id"] in current and canon(x["entry"]) not in texts)
    return {"used": used, "mismatched": mismatched, "ignored": sorted(x["id"] for x in snaps if x["id"] not in current)}


def session_commit(tree_id, session_key, snaps):
    who = "gitregister <gitregister@localhost> %d +0000" % max(x["manifest"]["ended"] for x in snaps)
    return "tree %s\nauthor %s\ncommitter %s\n\nsession %s\n" % (tree_id, who, who, sid(session_key))


r1 = real_snap(K1, '{"type":"user","text":"hello"}\n', [], T0, title="hello")
r2 = real_snap(K1, r1["text"] + '{"type":"assistant","text":"hi"}\n', [r1["id"]], T0 + 10, title="hello")
r3 = real_snap(K1, r1["text"] + '{"type":"assistant","text":"good day"}\n', [r1["id"]], T0 + 12, title="hello")
other = real_snap(K2, '{"type":"user","text":"elsewhere"}\n', [], T0)
false_r2 = dict(r2["entry"], stats=dict(r2["entry"]["stats"], prompts=2))
session_trees = [
    {"name": n, "session": K1, "entries": stree(snaps), "ledger": tree_of(led), "expect": use(snaps, led)}
    for n, snaps, led in [
        ("one current snapshot", [r2], [r1["entry"], r2["entry"]]),
        ("a replaced snapshot still in the tree is ignored", [r1, r2], [r1["entry"], r2["entry"]]),
        ("two current snapshots", [r2, r3], [r1["entry"], r2["entry"], r3["entry"]]),
        ("a snapshot the ledger has no entry for is ignored", [r1, r2], [r1["entry"]]),
        ("a scrubbed snapshot is ignored", [r2], [r1["entry"], r2["entry"], tomb(K1, T0 + 99, r2["id"])]),
        ("a purged session: nothing is used", [r2], [r1["entry"], r2["entry"], tomb(K1, T0 + 99)]),
        ("the only entry is not the projection of the manifest", [r2], [r1["entry"], false_r2]),
        ("two entries, one is the projection of the manifest", [r2], [r1["entry"], r2["entry"], false_r2]),
    ]
]
good_s = stree([r1, r2])
def sbroken(change):
    entries = {e["path"]: e["text"] for e in good_s}
    change(entries)
    return [{"path": q, "text": entries[q]} for q in sorted(entries)]
wrong_size = dict(r2["manifest"], transcript=dict(r2["manifest"]["transcript"], bytes=len(r2["text"].encode()) + 1))
wrong_size_id = sha(canon(wrong_size))


def as_manifest(text):
    """Snapshot r2 with `text` as its manifest, in the directory that text hashes to."""
    d = sha(text.encode())
    return lambda e: (e.pop(m2), e.pop(t2), e.__setitem__("snapshots/%s/manifest" % d, text), e.__setitem__("snapshots/%s/transcript" % d, r2["text"]))


m2 = "snapshots/%s/manifest" % r2["id"]
t2 = "snapshots/%s/transcript" % r2["id"]
invalid_session_trees = [{"name": n, "session": K1, "entries": sbroken(c)} for n, c in [
    ("no format file", lambda e: e.pop("format")),
    ("the ledger's format", put("format", LEDGER_FORMAT)),
    ("a manifest without its transcript", lambda e: e.pop(t2)),
    ("a transcript without its manifest", lambda e: e.pop(m2)),
    ("a transcript one byte shorter than its manifest says", lambda e: (e.pop(m2), e.pop(t2), e.__setitem__("snapshots/%s/manifest" % wrong_size_id, canon(wrong_size).decode()), e.__setitem__("snapshots/%s/transcript" % wrong_size_id, r2["text"]))),
    ("a transcript of the same size and other content", put(t2, r2["text"].replace("hi", "ho"))),
    ("a manifest under another snapshot ID", lambda e: (e.__setitem__("snapshots/%s/manifest" % sha(b"x"), e.pop(m2)), e.__setitem__("snapshots/%s/transcript" % sha(b"x"), e.pop(t2)))),
    ("a manifest that is not canonical", as_manifest(canon(r2["manifest"]).decode() + "\n")),
    ("a manifest that is a session entry", as_manifest(canon(r2["entry"]).decode())),
    ("a third file in a snapshot", put("snapshots/%s/notes" % r2["id"], "x")),
    ("a file beside the snapshots", put("snapshots/readme", "x")),
    ("a file at the top", put("extra", "x")),
    ("a directory level too many", put("snapshots/%s/transcript/part" % sha(b"y"), "x")),
    ("a snapshot of another session", lambda e: (e.__setitem__("snapshots/%s/manifest" % other["id"], canon(other["manifest"]).decode()), e.__setitem__("snapshots/%s/transcript" % other["id"], other["text"]))),
]]
invalid_session_trees.append({"name": "an executable transcript", "session": K1, "entries": [dict(e, mode="100755") if e["path"] == t2 else e for e in good_s]})

led_all = [r1["entry"], r2["entry"], r3["entry"]]
session_merges = [
    {"name": n, "session": K1, "ours": stree(a), "theirs": stree(b), "ledger": tree_of(led), "result": stree(res) if res else None}
    for n, a, b, led, res in [
        ("the same snapshot on both sides", [r2], [r2], [r1["entry"], r2["entry"]], [r2]),
        ("a clone with the old snapshot meets one with the new", [r1], [r2], [r1["entry"], r2["entry"]], [r2]),
        ("two continuations are both kept", [r2], [r3], led_all, [r2, r3]),
        ("the other side has nothing current", [r2], [r1], [r1["entry"], r2["entry"]], [r2]),
        ("a scrub leaves the other continuation", [r2], [r3], led_all + [tomb(K1, T0 + 99, r2["id"])], [r3]),
        ("nothing is left: the ref is deleted", [r1], [r1], [r1["entry"], r2["entry"]], None),
        ("purged: the ref is deleted", [r2], [r3], led_all + [tomb(K1, T0 + 99)], None),
        ("only a false entry describes the snapshot: nothing is kept", [r2], [r2], [r1["entry"], false_r2], None),
        ("a true and a false entry describe the snapshot: it is kept", [r2], [r2], [r1["entry"], r2["entry"], false_r2], [r2]),
    ]
]
def git_tree(entries, algo):
    """The object ID Git gives a tree with these files (path -> bytes), all of mode 100644."""
    def obj(kind, body):
        return hashlib.new(algo, kind + b" %d\0" % len(body) + body).digest()

    def build(node):
        items = []
        for name, v in node.items():
            if isinstance(v, dict):
                items.append(((name + "/").encode(), b"40000 " + name.encode() + b"\0" + build(v)))
            else:
                items.append((name.encode(), b"100644 " + name.encode() + b"\0" + obj(b"blob", v)))
        return obj(b"tree", b"".join(body for _, body in sorted(items)))

    root = {}
    for e in entries:
        node = root
        *dirs, name = e["path"].split("/")
        for d in dirs:
            node = node.setdefault(d, {})
        node[name] = e["text"].encode()
    return build(root).hex()


r4 = None
for n in range(10000):
    r4 = real_snap(K1, r1["text"] + '{"type":"assistant","text":"take %d"}\n' % n, [r1["id"]], T0 + 50, title="hello")
    if r4["id"] > r2["id"]:
        break
session_commits = []
for name, snaps, algo in [("one snapshot, SHA-1", [r2], "sha1"), ("two snapshots, the first by ID ended last, SHA-256", [r2, r3], "sha256"),
                          ("two snapshots, the last by ID ended last, SHA-1", [r2, r4], "sha1")]:
    tree = git_tree(stree(snaps), algo)
    session_commits.append({"name": name, "tree": tree, "session": K1, "entries": stree(snaps), "commit": session_commit(tree, K1, snaps)})

write("trees.json", {
    "note": "ledgers: the entries of a valid ledger tree (path and blob text; mode 100644 unless stated) and what a reader must conclude. "
            "merges: the union of the parts, taken in any order and grouping, is `union` and gives `expect`. invalid_trees: a reader must refuse the tree. "
            "pairs are sorted by commit then session key; links by kind (agent, assisted, rewritten, derived, manual) then origin; sessions by session ID.",
    "session_note": "session_trees: a valid session tree of `session` and, given the ledger, the snapshots a reader uses (current, and the ledger has the entry that is the manifest's projection), "
                    "those that are current but have no such entry (mismatched), and those it ignores. invalid_session_trees: a reader must refuse the tree. "
                    "session_merges: the tree to write after merging two valid trees under the ledger; null means there is nothing to hold and the ref is deleted. "
                    "session_commits: the exact bytes of the commit for a tree; `tree` is the object ID that Git gives `entries` in the object format the case names.",
    "ledgers": ledgers, "merges": merges, "invalid_trees": invalid_trees,
    "plans_note": "plans: what a command adds to the ledger, as canonical record texts in the order written. op link and unlink are a person's commands at time `now`; "
                  "op observe is a hook or scan about to record `link`. An empty list means nothing is written and the command succeeds.",
    "plans": plans,
    "session_trees": session_trees, "invalid_session_trees": invalid_session_trees, "session_merges": session_merges, "session_commits": session_commits,
})

# ---- local files (FORMATS section 6) --------------------------------------------------------
C1 = "1f" * 20
C2 = "2e" * 20
C3 = "3d" * 32
C4 = "4c" * 32
T0 = 1766430000


def ev(note, value):
    return {"note": note, "value": value, "hex": hx(canon(value))}


def bad(note, data):
    return {"note": note, "hex": hx(data if isinstance(data, bytes) else canon(data))}


commit_ev = {"t": "commit", "v": 1, "at": T0, "commit": C1, "worktree": "/home/u/w", "markers": []}
rewrite_ev = {"t": "rewrite", "v": 1, "at": T0, "worktree": "/home/u/w", "how": "amend", "pairs": [[C1, C2]]}
session_ev = {"t": "session", "v": 1, "at": T0, "provider": "claude-code", "native": "0a1b2c3d-0000-4000-8000-00000000000a",
              "phase": "stop", "transcript": "/home/u/.claude/projects/-home-u-w/0a1b2c3d-0000-4000-8000-00000000000a.jsonl", "cwd": "/home/u/w"}
pushed_ev = {"t": "pushed", "v": 1, "at": T0, "remote": "origin"}
change = lambda d, **kw: {**d, **kw}

events_ok = [
    ev("a commit without a marker", commit_ev),
    ev("a commit with two markers, one of which names its session; a SHA-256 repository",
       change(commit_ev, commit=C3, markers=[{"provider": "claude-code", "session": "0a1b2c3d-0000-4000-8000-00000000000a"}, {"provider": "codex"}])),
    ev("a path with a space, a quote and a letter outside ASCII", change(commit_ev, worktree="/home/u/my \"w\" \u00e9")),
    ev("an amend", rewrite_ev),
    ev("a rebase of two commits", change(rewrite_ev, how="rebase", pairs=[[C1, C2], [C2, "5b" * 20]])),
    ev("256 pairs", change(rewrite_ev, how="rebase", pairs=[["%040x" % i, "%040x" % (i + 1000)] for i in range(256)])),
    ev("a session starts", change(session_ev, phase="start")),
    ev("a turn of a session stops", session_ev),
    ev("a session ends", change(session_ev, phase="end")),
    ev("a session whose hook named, for the same conversation, a directory outside this repository", change(session_ev, provider="antigravity", outside=True)),
    ev("a push was attempted", pushed_ev),
]
events_newer = [
    ev("a version above 1", change(commit_ev, v=2, more="x")),
    ev("a type this version does not know", {"t": "future-thing", "v": 1, "at": T0}),
    ev("a type of 32 letters", {"t": "a" * 32, "v": 1}),
    ev("a known type in a later version, with other keys", {"t": "pushed", "v": 7, "where": [1, 2]}),
]
events_bad = [
    bad("nothing", b""),
    bad("not canonical: a line feed at the end", canon(pushed_ev) + b"\n"),
    bad("not canonical: keys not in order", b'{"t":"pushed","at":1766430000,"remote":"origin","v":1}'),
    bad("a key the type does not have", change(pushed_ev, extra=1)),
    bad("no time", without(pushed_ev, "at")),
    bad("the time as a string", change(pushed_ev, at="1766430000")),
    bad("version 0", change(pushed_ev, v=0)),
    bad("a remote that is not a remote name", change(pushed_ev, remote="https://example.invalid/r.git")),
    bad("a worktree that is not an absolute path", change(commit_ev, worktree="w")),
    bad("a commit ID of 39 digits", change(commit_ev, commit=C1[:-1])),
    bad("a commit ID in upper case", change(commit_ev, commit=C1.upper())),
    bad("markers not sorted by provider", change(commit_ev, markers=[{"provider": "codex"}, {"provider": "claude-code"}])),
    bad("a provider twice", change(commit_ev, markers=[{"provider": "codex"}, {"provider": "codex", "session": "a"}])),
    bad("a marker with a key it does not have", change(commit_ev, markers=[{"provider": "codex", "pid": 1}])),
    bad("a marker that names a session with an ID that is not a native ID", change(commit_ev, markers=[{"provider": "codex", "session": "a b"}])),
    bad("no pairs", change(rewrite_ev, pairs=[])),
    bad("257 pairs", change(rewrite_ev, pairs=[["%040x" % i, "%040x" % (i + 1000)] for i in range(257)])),
    bad("a pair of three", change(rewrite_ev, pairs=[[C1, C2, C1]])),
    bad("a pair of two object formats", change(rewrite_ev, pairs=[[C1, C3]])),
    bad("a way of rewriting that is not known", change(rewrite_ev, how="merge")),
    bad("a phase that is not known", change(session_ev, phase="pause")),
    bad("a transcript that is not an absolute path", change(session_ev, transcript="t.jsonl")),
    bad("a directory that is not an absolute path", change(session_ev, cwd="w")),
    bad("outside: false (the key is absent or true)", change(session_ev, outside=False)),
    bad("outside: a string", change(session_ev, outside="true")),
    bad("outside: a number", change(session_ev, outside=1)),
    bad("outside in an event that is no session event", change(commit_ev, outside=True)),
    bad("no type", without(pushed_ev, "t")),
    bad("an empty type", change(pushed_ev, t="")),
    bad("a type with a capital letter", change(pushed_ev, t="Pushed")),
    bad("a type with a blank", change(pushed_ev, t="pushed 2")),
    bad("a type that ends with a hyphen", change(pushed_ev, t="pushed-")),
    bad("a type that begins with a hyphen", change(pushed_ev, t="-pushed")),
    bad("a type of 33 letters", change(pushed_ev, t="a" * 33)),
    bad("a type that is a number", change(pushed_ev, t=1)),
    bad("a type with a digit", change(pushed_ev, t="pushed2")),
    bad("a provider that is not a provider name", change(session_ev, provider="Claude Code")),
]


def ename(ns, pid, n):
    return "%020d-%010d-%06d" % (ns, pid, n)


names = {
    "valid": [
        {"name": ename(0, 0, 0), "time": "0", "pid": 0, "n": 0},
        {"name": ename(T0 * 10**9 + 123456789, 4242, 1), "time": str(T0 * 10**9 + 123456789), "pid": 4242, "n": 1},
        {"name": ename(2**64 - 1, 2**32 - 1, 999999), "time": str(2**64 - 1), "pid": 2**32 - 1, "n": 999999},
    ],
    "invalid": [
        "", "failed", ename(0, 0, 0)[1:], "0" + ename(0, 0, 0), ename(0, 0, 0) + "0", ename(0, 0, 0).replace("-", "_"),
        ename(0, 0, 0).replace("0-", "a-", 1), ename(0, 0, 0) + ".tmp", "%020d-%010d-%06d" % (2**64, 0, 0), "%020d-%010d-%06d" % (0, 2**32, 0),
        " " + ename(0, 0, 0)[1:], "+" + ename(0, 0, 0)[1:],
    ],
    "sorted": [ename(5, 9, 9), ename(6, 0, 0), ename(6, 0, 1), ename(6, 1, 0), ename(10, 0, 0)],
}

# The state of a session, folded from its events (any order gives the same state).
RANK = {"start": 0, "stop": 1, "end": 2}


def fold(events):
    latest = max(events, key=lambda e: (e["at"], RANK[e["phase"]]))
    path_at = max(e["at"] for e in events)
    path = min(e["transcript"] for e in events if e["at"] == path_at)
    dirs = sorted({e["cwd"] for e in events}, key=lambda d: d.encode("utf-8"))
    return {"t": "session-state", "v": 1, "provider": events[0]["provider"], "native": events[0]["native"],
            "first": min(e["at"] for e in events), "last": max(e["at"] for e in events), "phase": latest["phase"],
            "transcript": path, "transcript_at": path_at, "dirs": dirs[:64], "more": len(dirs) > 64,
            **({"outside": True} if any(e.get("outside") for e in events) else {})}


def sev(at, phase, cwd="/home/u/w", transcript=None, outside=False):
    return change(session_ev, at=at, phase=phase, cwd=cwd, transcript=transcript or session_ev["transcript"], **({"outside": True} if outside else {}))


def folded(note, events):
    state = fold(events)
    return {"note": note, "events": [{"value": e, "hex": hx(canon(e))} for e in events], "state": state, "state_hex": hx(canon(state))}


folds = [
    folded("one start", [sev(T0, "start")]),
    folded("start, stop, stop: open", [sev(T0, "start"), sev(T0 + 60, "stop"), sev(T0 + 120, "stop", cwd="/home/u/w/sub")]),
    folded("ended", [sev(T0, "start"), sev(T0 + 60, "stop"), sev(T0 + 61, "end")]),
    folded("a start after the end opens the session again", [sev(T0, "start"), sev(T0 + 61, "end"), sev(T0 + 900, "start")]),
    folded("stop and end in one second: ended", [sev(T0, "end"), sev(T0, "stop"), sev(T0, "start")]),
    folded("events read in another order than they happened", [sev(T0 + 61, "end"), sev(T0, "start"), sev(T0 + 60, "stop")]),
    folded("the transcript moved: the path of the latest event", [sev(T0, "start", transcript="/a/old.jsonl"), sev(T0 + 5, "stop", transcript="/a/new.jsonl")]),
    folded("two paths in one second: the smaller", [sev(T0, "start", transcript="/a/b.jsonl"), sev(T0, "stop", transcript="/a/a.jsonl")]),
    folded("65 directories: the greatest is left out", [sev(T0 + i, "stop", cwd="/home/u/w/d%02d" % i) for i in range(65)]),
    folded("one event of three named a directory outside this repository: the state keeps it", [sev(T0, "start", outside=True), sev(T0 + 60, "stop"), sev(T0 + 61, "end")]),
    folded("the latest event alone named one", [sev(T0, "start"), sev(T0 + 60, "stop", outside=True)]),
]

SNAP = "9a" * 32
facts_state = {"t": "facts", "v": 1, "snapshot": SNAP, "parent": "claude-code:0a1b2c3d-0000-4000-8000-00000000000a", "first": T0, "last": T0 + 300, "partial": False,
               "edits": [{"path": "/home/u/w/src/a.rs", "at": T0 + 10}, {"path": "/home/u/w/src/b.rs"}],
               "calls": [{"cwd": "/home/u/w", "start": T0 + 20, "end": T0 + 21, "commits": True, "words": ["1f1f1f1", "abcdef0123"]},
                         {"commits": False, "words": []}]}
DECIDED = [ename(T0 * 10**9 + 5, 4242, 2), ename(T0 * 10**9 + 7, 4141, 3)]
UNREACHED = ename(T0 * 10**9 + 9, 4343, 4)
tried_state = {"t": "tried", "v": 1, "events": {ename(T0 * 10**9, 4242, 0): 1, ename(T0 * 10**9, 4242, 1): 2}, "decided": sorted(DECIDED)}
states_ok = [
    ev("the facts of a transcript: an edit with and one without a time, a call that names a commit, a call of which nothing is known", facts_state),
    ev("the facts of an empty transcript", {"t": "facts", "v": 1, "snapshot": SNAP, "partial": False, "edits": [], "calls": []}),
    ev("two events whose handling failed, and two waiting commits that were decided", tried_state),
    ev("no event failed and no commit waits", {"t": "tried", "v": 1, "events": {}, "decided": []}),
    ev("a waiting commit that was decided, and no failure", {"t": "tried", "v": 1, "events": {}, "decided": DECIDED[:1]}),
    ev("an event that failed once and is a decided commit too", {"t": "tried", "v": 1, "events": {DECIDED[0]: 1}, "decided": DECIDED[:1]}),
    ev("a commit that nothing reaches, with the time at which a drain first found it so", change(tried_state, unreached={UNREACHED: T0 + 3})),
    ev("two such commits and nothing else", {"t": "tried", "v": 1, "events": {}, "decided": [], "unreached": {UNREACHED: T0 + 3, ename(T0 * 10**9 + 11, 4343, 5): T0 + 64}}),
]
call = lambda **kw: change(facts_state, calls=[{"commits": False, "words": [], **kw}])
states_bad = [
    bad("a word in upper case", call(words=["ABCDEF0"])),
    bad("a word of 6 digits", call(words=["abcdef"])),
    bad("a word of 65 digits", call(words=["a" * 65])),
    bad("words not sorted", call(words=["bbbbbbb", "aaaaaaa"])),
    bad("a word twice", call(words=["aaaaaaa", "aaaaaaa"])),
    bad("a call with a key it does not have", call(command="git commit")),
    bad("an edit without a path", change(facts_state, edits=[{"at": T0}])),
    bad("an edit whose path is not absolute", change(facts_state, edits=[{"path": "src/a.rs"}])),
    bad("no snapshot", without(facts_state, "snapshot")),
    bad("a parent that is not a session key", change(facts_state, parent="no colon")),
    bad("a failure count of 0", change(tried_state, events={ename(0, 0, 0): 0})),
    bad("a failure count of 3", change(tried_state, events={ename(0, 0, 0): 3})),
    bad("a key that is not the name of an event", change(tried_state, events={"x": 1})),
    bad("no list of decided commits", without(tried_state, "decided")),
    bad("decided commits not sorted", change(tried_state, decided=sorted(DECIDED, reverse=True))),
    bad("a decided commit twice", change(tried_state, decided=[DECIDED[0], DECIDED[0]])),
    bad("a decided commit that is not the name of an event", change(tried_state, decided=["x"])),
    bad("decided commits that are no list", change(tried_state, decided={})),
    bad("unreached commits that are there and empty", change(tried_state, unreached={})),
    bad("an unreached commit whose key is not the name of an event", change(tried_state, unreached={"x": T0})),
    bad("an unreached commit with a time that is a text", change(tried_state, unreached={UNREACHED: "5"})),
    bad("unreached commits that are a list", change(tried_state, unreached=[UNREACHED])),
    bad("a session state with directories not sorted", change(fold([sev(T0, "start")]), dirs=["/b", "/a"])),
    bad("a session state with a directory twice", change(fold([sev(T0, "start")]), dirs=["/a", "/a"])),
    bad("a session state with 65 directories", change(fold([sev(T0, "start")]), dirs=["/d%02d" % i for i in range(65)])),
    bad("a session state with outside: false", change(fold([sev(T0, "start")]), outside=False)),
    bad("a session state whose first time is after its last", change(fold([sev(T0, "start")]), first=T0 + 1)),
    bad("a session state whose transcript time is after its last time", change(fold([sev(T0, "start")]), transcript_at=T0 + 1)),
]
write("local.json", {
    "note": "FORMATS section 6. hex is the bytes of a file. events.accepted and states.accepted: the bytes decode to value, and value encodes to the bytes. newer: the file is of a newer version: not read, not damaged. refused: damaged. names: file names of events; sorted is in the order of reading. folds: the session events of one session, in the order given, and the state they fold to; every other order gives the same state.",
    "names": names,
    "events": {"accepted": events_ok, "newer": events_newer, "refused": events_bad},
    "folds": folds,
    "states": {"accepted": states_ok, "refused": states_bad},
})

# ---- map union ----------------------------------------------------------------------------
union_cases = {
    "cases": [
        {"a": [], "b": [], "result": []},
        {"a": [["k1", "v1"]], "b": [], "result": [["k1", "v1"]]},
        {"a": [["k1", "v1"], ["k3", "v3"]], "b": [["k2", "v2"], ["k3", "v3"]], "result": [["k1", "v1"], ["k2", "v2"], ["k3", "v3"]]},
        {"a": [["k1", "v1"]], "b": [["k1", "v2"]], "conflict": "k1"},
        {"a": [["a", "1"], ["b", "2"], ["c", "3"]], "b": [["b", "2"], ["c", "4"], ["d", "5"]], "conflict": "c"},
    ],
}
fmt = lambda m: ",".join("%s=%s" % (k, v) for k, v in m) or "-"
write_lines("union.txt", ["<map a> <map b> ok <union> | <map a> <map b> conflict <key>; a map is k=v,k=v sorted by key, or - when empty"],
            ["%s %s %s" % (fmt(c["a"]), fmt(c["b"]), ("ok " + fmt(c["result"])) if "result" in c else ("conflict " + c["conflict"])) for c in union_cases["cases"]])
print("wrote", ", ".join(sorted(os.listdir(ROOT))))
for r in records[:1] + records[7:8]:
    print(r["path"]); print(r["canonical_text"])
print("snapshot", snap1)
