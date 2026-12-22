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


def sid(key):
    return sha(key.encode())


ids = []
for key in [K1, K2, "my-agent:run_42.b"]:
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
    record("tombstone", {"at": 1766440000, "session": K1, "snapshot": snap1, "t": "tombstone", "v": 1}, sess_path("tombstones", K1)),
    record("tombstone", {"at": 1766441000, "session": K2, "t": "tombstone", "v": 1}, sess_path("tombstones", K2)),
]
snapshots = [
    {"manifest": manifest1, "canonical_text": canon(manifest1).decode(), "snapshot_id": snap1,
     "paths": ["snapshots/%s/manifest" % snap1, "snapshots/%s/transcript" % snap1]},
    {"manifest": manifest2, "canonical_text": canon(manifest2).decode(), "snapshot_id": snap2,
     "paths": ["snapshots/%s/manifest" % snap2, "snapshots/%s/transcript" % snap2]},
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
    ("tombstone: reason text", {"at": 1, "reason": "leaked key", "session": K1, "t": "tombstone", "v": 1}),
]
write("records.json", {
    "note": "valid: value must validate, encode to canonical_text, hash to record_id and live at path. snapshots: manifests. invalid: canonical, and a ledger record reader must refuse it. invalid_snapshots: canonical, and a manifest reader must refuse it. newer: unknown format (FORMATS 3.0), must be kept and reported, not refused.",
    "valid": records,
    "snapshots": snapshots,
    "invalid": [{"name": n, "canonical_text": canon(v).decode()} for n, v in invalid],
    "invalid_snapshots": [{"name": n, "canonical_text": canon(v).decode()} for n, v in [
        ("title with a leading space", dict(manifest1, title=" x")),
        ("title with a trailing space", dict(manifest1, title="x ")),
        ("empty title", dict(manifest1, title="")),
        ("title of 201 bytes", dict(manifest1, title="x" * 201)),
        ("title with a tab", dict(manifest1, title="a\tb")),
        ("title with U+007F", dict(manifest1, title="a\x7fb")),
        ("a snapshot key in a manifest", dict(manifest1, snapshot=snap1)),
        ("type session in a manifest", dict(manifest1, t="session")),
    ]],
    "newer": [{"name": n, "canonical_text": canon(v).decode()} for n, v in [
        ("link with version 2 and an unknown field", L(v=2, weight=7)),
        ("a type this version does not know", {"t": "note", "v": 1}),
        ("a type this version does not know, with fields", {"about": C1, "t": "note", "v": 4}),
        ("tombstone with version 3", {"at": 1, "session": K1, "t": "tombstone", "v": 3, "why": 2}),
    ]],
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
