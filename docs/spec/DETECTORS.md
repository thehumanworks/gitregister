# gitregister: secret detectors

Status: version 1. Only the architect edits this file. It is the written grammar that REQ-REDACT-002 requires. Detection is tested, not proven: it finds the shapes below and nothing else (PRODUCT §4).

## 1. How detection runs

Detectors run over **text units** (ARCHITECTURE §6). For a line of a JSON Lines transcript that parses as JSON, the units are every string value and every object key, after decoding. For any other line the unit is the line itself, with invalid UTF-8 replaced by U+FFFD first.

A detector reports spans `(start, end, kind)` in bytes of the unit. All detectors run on every unit; their spans are merged by the kernel (`redact::replace`), so one stretch of text gets one marker, with the kind of the span that starts first (the longer one on a tie, then the earlier row of the table in §2).

Two rules hold for every detector:

- **Bounded.** A detector is a forward scan. From any start position a failed attempt reads at most 16,384 bytes. A successful match continues after its end.
- **Stable.** A match that shares any byte with a marker `[REDACTED:<kind>]` is not a finding: not inside one, and not across its edge. This holds for every detector and for user literals and environment values, and a detector that redacts a *value* (rows 11 to 13 and §3) does not report a value that is exactly one marker. This is what makes redaction give the same result when applied twice (REQ-REDACT-004).

Notation: `ALNUM` = `[A-Za-z0-9]`; `URLSAFE` = `[A-Za-z0-9_-]`. "Left boundary" means the match starts at the start of the unit or after a byte that is not `ALNUM`; the position right after a marker is never a left boundary (otherwise replacing a secret could uncover a match that was not one before, and a second pass would differ from the first). Counts are bytes. A repetition `{a,b}` is greedy: the match takes as many as there are, up to `b`; if more than `b` follow, the first `b` are still a match.

## 2. Built-in detectors

| # | Kind | Grammar | Span |
|---|---|---|---|
| 1 | `private-key` | `-----BEGIN ` `[A-Z0-9 ]{0,40}` `PRIVATE KEY-----` … up to and including the next `-----END ` `[A-Z0-9 ]{0,40}` `PRIVATE KEY-----`. If no end line follows within 16,384 bytes, the span runs to the end of the unit | the whole block |
| 2 | `github-token` | left boundary, `gh` `[pousr]` `_` `ALNUM{36,255}`; or left boundary, `github_pat_` `[A-Za-z0-9_]{22,255}` | the token |
| 3 | `gitlab-token` | left boundary, one of `glpat-`, `gldt-`, `glrt-`, `glcbt-`, `glptt-`, `glft-`, `glsoat-`, then `[A-Za-z0-9_.-]{20,300}`, with trailing `.` characters not part of the match | the token |
| 4 | `anthropic-key` | left boundary, `sk-ant-` `URLSAFE{20,300}` | the token |
| 5 | `openai-key` | left boundary, `sk-` `URLSAFE{20,300}`, when row 4 does not match there | the token |
| 6 | `stripe-key` | left boundary, `sk_live_` or `rk_live_`, then `ALNUM{16,250}` | the token |
| 7 | `aws-access-key` | left boundary, `AKIA` or `ASIA`, then `[A-Z0-9]{16}`, not followed by `[A-Z0-9]` | the 20 characters |
| 8 | `aws-secret-key` | within 200 bytes after the end of a row 7 match in the same unit: `[A-Za-z0-9+/]{40}` that is neither preceded nor followed by `[A-Za-z0-9+/=]` | the 40 characters |
| 9 | `slack-token` | left boundary, `xox` `[abeoprs]` `-` `[A-Za-z0-9-]{10,250}` | the token |
| 10 | `google-api-key` | left boundary, `AIza` `URLSAFE{35}`, not followed by `URLSAFE` | the 39 characters |
| 11 | `jwt` | left boundary, `eyJ` `URLSAFE{8,1024}` `.` `eyJ` `URLSAFE{8,8192}` `.` `URLSAFE{10,1024}` | all three parts |
| 12 | `authorization` | `authorization` in any letter case, at a left boundary; optional `"` or `'`; up to 8 spaces or tabs; `:` or `=`; up to 8 spaces or tabs; optional `"` or `'`; then the value: 1 to 4,096 bytes up to, not including, the first `"`, `'`, CR or LF, without trailing spaces. When the value is a scheme `[A-Za-z][A-Za-z0-9-]{0,19}`, one space, and more text, the span is the text after the space | the credential, not the scheme |
| 13 | `url-password` | `[A-Za-z]` `[A-Za-z0-9+.-]{1,15}` `://` user `[^\s/:@"']{0,128}` `:` password `[^\s/@"']{1,256}` `@` followed by `ALNUM` or `[` | the password |
| 14 | `assignment` | §3 | the value |

Rows 2 to 11 are tokens with a fixed prefix, so ordinary prose does not match them. A token that is longer than its maximum is matched up to the maximum and the rest stays; this cannot happen with a real token of the listed kinds.

## 3. Assignments

Catches `NAME=value` and `name: value` where the name says the value is a secret.

**Name**: `[A-Za-z0-9_.-]{1,64}` at a left boundary (also not preceded by `_`, `.` or `-`), ending, in any letter case, in one of `TOKEN`, `SECRET`, `PASSWORD`, `PASSWD`, `API_KEY`, `APIKEY`, `ACCESS_KEY`, `PRIVATE_KEY`.

**In text**: the name; an optional `"` or `'`; up to 8 spaces or tabs; `=` or `:`; up to 8 spaces or tabs; then the value:

- quoted, when it starts with `"`, `'` or a backtick: the 1 to 1,024 bytes up to the same quote character on the same line. Without a closing quote there is no match;
- otherwise the longest run, 1 to 1,024 bytes, of bytes that are not whitespace and not one of ``" ' ` ; , & ) } ] < >``.

**In JSON structure**: an object member whose key is a name as above and whose value is a string. The whole value is the span. (The key and the value are separate text units, so the text rule cannot see this case.)

A value is not reported when:

- the separator is `:` and the unquoted value is shorter than 6 bytes;
- it is, in any letter case, one of `true`, `false`, `null`, `none`, `nil`, `undefined`, `required`, `optional`, `string`;
- it is a reference, not a secret: `$NAME`, `${…}`, `$(…`, `%NAME%`, `{{…`, `<…>` (the whole value has that shape);
- it is exactly one marker.

These exceptions keep ordinary prose and templates readable. They do not apply to rows 1 to 13: a token inside such a value is still found by its own detector.

## 4. User-defined

| Kind | Source | Match |
|---|---|---|
| `literal` | `register.redact.literal` (multi-valued) | every occurrence of the exact bytes |
| `env` | the values of the environment variables named in `register.redact.env`, read when a capture starts | every occurrence of the exact bytes |

A literal must be 4 to 1,024 bytes of valid UTF-8 and must not occur inside any marker of a kind in this file (for example `REDACTED` and `token]` are refused); otherwise reading the configuration fails with a message that names the key, not the value. An environment value shorter than 4 bytes, longer than 1,024, or that occurs inside a marker is skipped, and `doctor` says so. At most 256 literals and 256 environment names.

## 5. Fixtures

Each row has fixtures under `crates/core/tests/fixtures/detect/`: strings that must match (with the expected span), and strings that must not. Fixture secrets are synthetic: built from the grammar, never copied from a real system. The "must not match" lists include, at least: a prefix alone; one character short of the minimum; the token glued to a preceding letter; a marker of the same kind; ordinary prose that uses the words *token*, *secret* and *password*; a Git commit ID; a UUID; a Base64 image fragment; a URL with a user and no password.
