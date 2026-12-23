# gitregister: secret detectors

Status: version 2 (after packet M1-5 showed what version 1 let through, and a second-model attack on the first draft, `docs/plan/reviews/detectors-v2.md`). Only the architect edits this file. It is the written grammar that REQ-REDACT-002 requires. Detection is tested, not proven: it finds the shapes below and nothing else (PRODUCT §4). §6 lists what it knowingly does not find.

## 1. How detection runs

Detectors run over **text units** (ARCHITECTURE §6). For a line of a JSON Lines transcript that parses as JSON, the units are every string value and every object key, after decoding. For any other line the unit is the line itself, with invalid UTF-8 replaced by U+FFFD first.

A detector reports spans `(start, end, kind)` in bytes of the unit. All detectors run on every unit, each one independently of what the others find (row 8 alone looks at row 7), and every place where a grammar can start is tried, also inside a finding of the same or another detector. Their spans are merged by the kernel (`redact::replace`), so one stretch of text gets one marker, with the kind of the span that starts first (the longer one on a tie, then the earlier row of the table in §2, then `literal`, then `env`).

Notation: `ALNUM` = `[A-Za-z0-9]`; `URLSAFE` = `[A-Za-z0-9_-]`; a *blank* is a space or a tab; *whitespace* and `\s` are the six bytes 0x09 to 0x0D and 0x20. "In any letter case" is about the letters A to Z only. Counts are bytes. A repetition `{a,b}` is greedy: the match takes as many as there are, up to `b`; if more than `b` follow, the first `b` are still a match. A **marker** is `[REDACTED:` + a kind of this file + `]`, exactly. A **line** of a unit starts at the start of the unit or after an LF, and ends before the first CR or LF after its start, or at the end of the unit. (So a CR is never part of a value that runs to the end of its line, whatever follows the CR.)

**Left boundary** means the match starts at the start of the unit, or after a byte that is not `ALNUM`, or after an escape as JSON writes it: the letter of `\b`, `\f`, `\n`, `\r` or `\t`, or the fourth hex digit of `\uXXXX`. This looks at the bytes as they stand and does not ask whether the backslash is itself escaped. (A JSON line that is searched as text, because it is cut off or too long, still has its escapes, and so does a string that holds text which was escaped once more. There `\nghp_…` is a token at the start of a line.)

Two rules hold for every detector.

**Bounded.** Searching a unit takes time in proportion to its length, whatever it holds (sorting the findings for the kernel adds a logarithmic factor, ARCHITECTURE §8.3 K4). A token (rows 2 to 11) has a maximum length. A value (rows 1, 12, 13 and §3) has none, so that no secret is cut in two; it is read forward once, and where a detector must know how far away something is (the closing quote of its kind, the end of a run), it finds that once and remembers it.

**Stable.** Redacting a text that was redacted before must change nothing (REQ-REDACT-004). The markers of a unit are found first. Then:

1. *A marker is never part of a span.* A token (rows 2 to 11), a literal or an environment value that would share a byte with a marker is not a finding.
2. *A marker ends whatever is being read.* For rows 1, 12, 13 and §3 a marker is none of the characters that a grammar names: it is not a blank, a quote, a separator, `:` or `@`, and it ends every run (a name, a user, a password, a value) the way the end of the unit does. A value that a marker ended is called **cut**. The backslashes that stand directly before the marker are not part of a cut value: they may be what is left of a quote that the marker replaced. A cut value is reported like any other, with these exceptions, which exist because the text behind the marker might have been what made the value harmless:
   - row 12: no finding when the cut value is a scheme alone, with or without its space (`Bearer [REDACTED:authorization]` stays as it is), or when the cut credential starts with `$`, `%`, `<` or `{`;
   - row 13: no finding, because the `@` does not follow the password;
   - §3: no finding when the cut value starts with `$`, `%`, `<` or `{`, or is the beginning of one of the words of §3 in any letter case (`tr`, `Non`), in addition to the exceptions of §3.
   
   A value that begins with a marker, or with backslashes and a marker, is empty, so it is never a finding: a secret that was replaced is not reported again.
3. *A marker is not a boundary.* The position right after a marker is never a left boundary and never the start of a name (§3) or of a row 8 match. Where a grammar says "not followed by" a class (rows 7, 8 and 10), the start of a marker counts as a byte of that class.

Why this is stable: whether a byte belongs to a value depends only on the text before it, so a first pass replaces a value from its first byte and a second pass finds a marker there. A value that the first pass left alone because of an exception can change in two ways. A marker inside it makes it shorter, and the cut exceptions cover every beginning of a value that an exception covers. A marker in place of its closing quote can leave the backslashes of that quote behind it, which is why those are not part of a cut value. A marker in place of a line break leaves no CR in the value, because a line ends before its CR. And a marker can take away the start of a line, but it cannot make one, so a value to the end of the word can become an unquoted one and never the other way round; §3 ties the first to the second.

## 2. Built-in detectors

| # | Kind | Grammar | Span |
|---|---|---|---|
| 1 | `private-key` | A begin line: `-----BEGIN `, a run of `[A-Z0-9 ]` of 11 to 57 bytes that ends in `PRIVATE KEY` or `PRIVATE KEY BLOCK`, and `-----`. An end line is the same with `END`. Neither has to stand alone on a line, and the two labels need not be equal. The value is the begin line and everything up to and including the next end line that starts within 16,384 bytes after the end of the begin line. If there is none, the value is the begin line and the longest run after it of whitespace, `[A-Za-z0-9+/=]`, `\`, `-`, `:` and `,` (the body of a key that was cut off, with its headers, also when its line breaks are escaped). A marker ends the value (Stable rule 2) | the block |
| 2 | `github-token` | left boundary, `gh` `[pousr]` `_` `ALNUM{36,255}`; or left boundary, `github_pat_` `[A-Za-z0-9_]{22,255}` | the token |
| 3 | `gitlab-token` | left boundary, one of `glpat-`, `gldt-`, `glrt-`, `glcbt-`, `glptt-`, `glft-`, `glsoat-`, then `[A-Za-z0-9_.-]{20,300}`, then trailing `.` characters are taken off; what is left must still have 20 | the token |
| 4 | `anthropic-key` | left boundary, `sk-ant-` `URLSAFE{20,300}` | the token |
| 5 | `openai-key` | left boundary, `sk-` `URLSAFE{20,300}`, when row 4 does not match there | the token |
| 6 | `stripe-key` | left boundary, `sk_live_` or `rk_live_`, then `ALNUM{16,250}` | the token |
| 7 | `aws-access-key` | left boundary, `AKIA` or `ASIA`, then `[A-Z0-9]{16}`, not followed by `[A-Z0-9]` | the 20 characters |
| 8 | `aws-secret-key` | starting within 200 bytes after the end of a row 7 match in the same unit: `[A-Za-z0-9+/]{40}` that is neither preceded nor followed by `[A-Za-z0-9+/=]` | the 40 characters |
| 9 | `slack-token` | left boundary, `xox` `[abeoprs]` `-` `[A-Za-z0-9-]{10,250}` | the token |
| 10 | `google-api-key` | left boundary, `AIza` `URLSAFE{35}`, not followed by `URLSAFE` | the 39 characters |
| 11 | `jwt` | left boundary, `eyJ` `URLSAFE{8,1024}` `.` `eyJ` `URLSAFE{8,8192}` `.` `URLSAFE{10,1024}` | all three parts |
| 12 | `authorization` | `authorization` in any letter case, at a left boundary; an optional quote (§3, "Quotes": `"` or `'`); up to 8 blanks; `:` or `=`; up to 8 blanks; an optional quote; then the value: the bytes up to, not including, the first `"`, `'`, CR or LF, then without the backslashes that stand directly before that `"` or `'`, then without trailing blanks; at least 1 byte. When the value is a scheme `[A-Za-z][A-Za-z0-9-]{0,19}`, one space, and more text, the credential is the text after the space; otherwise it is the whole value. A credential that is a reference (§3) is not reported: `Authorization: Bearer $TOKEN` stays readable | the credential, not the scheme |
| 13 | `url-password` | `[A-Za-z]` `[A-Za-z0-9+.-]{1,15}` `://` user `[^\s/:@"']*` `:` password `[^\s/@"']+` `@` | the password |
| 14 | `assignment` | §3 | the value |
| 15 | `npm-token` | left boundary, `npm_` `ALNUM{36,100}` | the token |
| 16 | `pypi-token` | left boundary, `pypi-` `URLSAFE{50,2000}` | the token |
| 17 | `huggingface-token` | left boundary, `hf_` `ALNUM{30,100}` | the token |

Rows 2 to 11 and 15 to 17 are tokens with a fixed prefix (what this file says about "rows 2 to 11" holds for rows 15 to 17 too), so ordinary prose does not match them. A token that is longer than its maximum is matched up to the maximum and the rest stays; this cannot happen with a real token of the listed kinds. None of their character classes holds `[`, `:` or `]`, so a token never runs into a marker.

Row 12 also matches `Proxy-Authorization` and `X-Authorization`, because `-` is a left boundary.

## 3. Assignments

Catches `NAME=value`, `name: value`, `--name value` and the like, where the name says the value is a secret.

**Name**: a whole run of `[A-Za-z0-9_.-]` (no byte of that class stands before it, it does not start right after a marker, and it has no maximum length) that ends, in any letter case, in

- `TOKEN`, `SECRET`, `PASSWORD`, `PASSWD` or `PASSPHRASE`; or
- `PASS` or `PWD` with `_` or `-` directly before it (`DB_PASS`, `MYSQL_PWD`; not `PWD`, `OLDPWD`, `bypass`); or
- `KEY`, preceded by one of `API`, `ACCESS`, `PRIVATE`, `SECRET`, `SIGNING`, `ENCRYPTION`, `AUTH`, `MASTER`, with at most one `_` or `-` between them (`apiKey`, `X-Api-Key`, `SECRET_KEY`, `secretAccessKey`, `private-key`).

The letter of an escape (`\npassword=`) is part of the run and does no harm: the run still ends in the word.

**Quotes.** Where this section and row 12 say *a quote*, they mean `"` or `'` (for the start of a value of this section also a backtick), with `n` backslashes directly before it, `n` from 0 to 7. `n` is 0 in ordinary text and more in text that was escaped (`{\"password\": \"…\"}` inside a string). A quote with more than 7 backslashes is not a quote.

**In text**: the name; an optional quote; up to 8 blanks; a separator; up to 8 blanks; the value. "Up to 8 blanks" here and in row 12 means that what comes next must stand after at most 8 blanks; with a ninth there is no match.

The separator is the first of these that stands there: `===`, `==`, `:=`, `=>`, `=`, or `:` when no second `:` follows it (`Token::new` is a path, not an assignment). When the name starts with `-` (a command-line flag) and none of those separators stands after the name and its blanks, 1 to 8 blanks alone are the separator, if the value does not start with `-`.

The value is the first of these that applies. It has at least 1 byte; an empty quoted value (`""`) is no finding, and the other forms are not tried in its place:

- **quoted**, when it starts with a quote `q` with `n` backslashes: the bytes after it, up to the next `q` (the same character, also for a backtick) on the same line that has exactly `n` backslashes directly before it; those backslashes are not part of the value. If the line has no such closing quote, the value runs to the end of the line;
- **to the end of the word**, when the name starts its line (after optional blanks and an optional `export` with blanks), the separator is `=` and no blank stands on either side of it, as in an env file or a shell assignment: the longest run of bytes that are not whitespace. Such a value is left alone only when the unquoted value that starts at the same place is left alone too (one that is empty counts as left alone). In a text without markers that is always so; the condition is there for Stable, because a marker in place of the start of the line turns the one form into the other;
- **unquoted**: the longest run of bytes that are not whitespace and not one of ``" ' ` ; , & ) } ] < >``.

**In JSON structure** (the key and the value of a member are separate text units, so the text rules cannot see these):

- an object member whose key is a name as above (the whole key) and whose value is a string: the whole string is the value, kind `assignment`;
- an object that has a member `name` (this key exactly, in lower case) whose value is a string that is a name as above, and a member `value` (likewise) whose value is a string (an environment entry, as Kubernetes and many tools write it): that string is the value, kind `assignment`;
- an object member whose key, in any letter case, is `authorization` or ends in `-authorization`, and whose value is a string: the whole string, with its line breaks and quotes if it has any, is the value of row 12 (the scheme stays; trailing blanks are part of it here), kind `authorization`.

Numbers, `true`, `false` and `null` under such keys are not changed (REQ-REDACT-004 keeps the structure of a line). The exceptions below hold for the values of the first two rules, except the first exception; the value of the third rule is a value of row 12, which has no exceptions (the string `null` under an `authorization` key is replaced). A value of these rules is unquoted for the purposes of this file, and a marker cuts it like any other.

A value is not reported when:

- the separator is `:` or blanks alone, the value is unquoted, and it is shorter than 6 bytes;
- it is, in any letter case, one of `true`, `false`, `null`, `none`, `nil`, `undefined`, `required`, `optional`, `string`, `await`, `new`;
- it is a reference, not a secret:
  - `$NAME`: the whole value is `$` and `[A-Za-z_][A-Za-z0-9_]*`;
  - `%NAME%`: the whole value is `%`, such a name, and `%`;
  - `<…>`: it starts with `<` and ends with `>` (a value of the unquoted form cannot start with `<`, so `token=<your-token>` is no finding either);
  - `$(…` and `{{…`: it starts with `$(` or `{{`, whatever follows;
  - `${…`: it starts with `${`. It is **not** a reference, and is reported, when it gives a default that is not empty: after `${` come `[A-Za-z0-9_]{0,64}`, an optional `:`, one of `-`, `=`, `+`, and a byte that is not `}` (`${DB_PASSWORD:-hunter2}`).

Whether an unquoted value is shorter than 6 bytes is asked after the backslashes before a cutting marker are taken off.

These exceptions keep ordinary prose and templates readable. They do not apply to rows 1 to 13: a token inside such a value is still found by its own detector. For a cut value, Stable rule 2 adds its own exceptions.

## 4. User-defined

| Kind | Source | Match |
|---|---|---|
| `literal` | `register.redact.literal` (multi-valued) | every occurrence of the exact bytes |
| `env` | the values of the environment variables named in `register.redact.env`, read when a capture starts | every occurrence of the exact bytes |

What the detector reports for these two kinds are spans that together cover every occurrence and no byte outside one. It need not report each occurrence by itself: in a run of one repeated byte an occurrence starts at every place, and occurrences that overlap or touch may be told as one span. Of two searched texts that end at the same place the longer one is told, and it gives the span its kind; of equal ones `literal` comes before `env`. A span that stands for several occurrences has the kind of the first of them.

A literal must be 4 to 1,024 bytes of valid UTF-8 and must not occur inside any marker of a kind in this file (for example `REDACTED` and `token]` are refused); otherwise reading the configuration fails with a message that names the key, not the value. An environment value that is shorter than 4 bytes, longer than 1,024, not valid UTF-8, or that occurs inside a marker is skipped, and `doctor` says so. At most 256 literals and 256 environment names; more is a configuration error. The same text given twice is one literal.

## 5. Fixtures

Each row has fixtures under `crates/core/tests/fixtures/detect/`: strings that must match (with the expected span), and strings that must not. Fixture secrets are synthetic: built from the grammar, never copied from a real system. The "must not match" lists include, where the row has such a case, at least: a prefix alone; one character short of the minimum; the token glued to a preceding letter; a marker of the same kind; ordinary prose that uses the words *token*, *secret* and *password*; a Git commit ID; a UUID; a Base64 image fragment; a URL with a user and no password.

For the Stable rules, every value row (1, 12, 13, 14 and the two JSON member rules) has fixtures with a marker before the name or scheme, at the start of the value, in its middle and right after it, and each cut exception has one.

## 6. Known limits

Stated so that nobody assumes more (the README repeats them in plain words):

- A secret with no shape of §2, under no name of §3, and not listed as a literal or an environment value is not found. Examples: a password in prose ("the password is hunter2"), `curl -u user:pass`, a cookie value, a flag and its value as two elements of a JSON array (`["--password", "hunter2"]`), a number under a secret name.
- A value of the form `$name` is taken for a variable, also when it is a password that looks like one. The same holds for a value that starts with `$(`, `{{`, `${` or stands in `<…>`.
- An unquoted value in the middle of a line ends at the first of ``" ' ` ; , & ) } ] < >``. A password that holds one of these and is written there without quotes is redacted up to that character.
- A quoted value ends at the end of its line, and a CR ends a line. A password in quotes that holds a CR or an LF is redacted up to there (`password="abc`, CR, `def"` keeps `def`).
- In a text that already holds markers, what stands after a marker inside a value stays, and so does a password in a URL when a marker stands inside it. A text that was never redacted has no markers except those that somebody typed.
- After `:` or a flag, an unquoted value shorter than 6 bytes stays (`password: admin`), so that prose such as "token: none yet" stays readable.
- Source code is redacted where it looks like an assignment to a secret name: `token = getToken()` loses `getToken(`. This is noise, not a leak; how much of it real transcripts hold is measured with the adapters (M3) before the rule is touched.
- A line of a transcript that is not valid JSON, or is over a limit of the reader, is redacted as text, and the result is read once more as JSON. When a user literal or an environment value took the secret name of an environment entry in the first pass (`{"name":"…PASSWORD","value":"…"}` in a line that only then fits the limits), the second pass sees a marker where the name was and leaves the value. The name must itself be configured as a secret for this to happen.
- A token glued to a following secret with no separator (`AKIA…` directly followed by a user literal that starts with a capital letter) is not a token by its grammar, and stays.
