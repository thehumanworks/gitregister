# M1-1-hash-codec: report

Implementer: Opus 5.6. Accepted by the architect on 2026-12-22 after reading every product file and running `scripts/gate fast` (PASS, eight steps).

PACKET: M1-1-hash-codec
STATUS: done
REQS: REQ-STORE-006 (hash and encoding), REQ-NFR-008 (codec part), REQ-VER-002 (K2, K5, K7 as property tests)

## What changed (crates/kernel)
- `src/limits.rs`: the four constants and `bounded_add`.
- `src/sha256.rs`: streaming SHA-256, `digest`, `hex_digest`. Wrapping arithmetic only for the FIPS additions modulo 2^32. The bit length saturates.
- `src/canonical.rs`, `src/canonical/writer.rs`, `src/canonical/reader.rs`: `Value`, `Limits`, `encode`, `encode_with`, `write_string`, `decode`, `decode_with`, `EncodeError`, `DecodeError` (11 variants, each with the byte offset).
- `tests/limits.rs`, `tests/sha256.rs`, `tests/canonical.rs`: reference vectors (13 SHA-256, 12 accepted and 43 rejected canonical), tables and limits.
- `tests/properties.rs`, `tests/support/mod.rs`: K2, K5 and K7 over 10,000 seeded cases each.

## Evidence
- gate: `RESULT: PASS` (architect's run on the final files).
- mutation check by hand (implementer): `*last >= key` to `*last > key` in the reader was caught by two example tests; the K2 generator was extended until the property caught it too (seed 71, `{"b":0,"b":0}`).
- `cargo mutants` on the kernel (implementer's run): 177 mutants, 162 caught, 11 unviable, 4 missed.
- speed (implementer's run): 100 MB hashed in 0.21 s in a release build; digest equal to Python's `hashlib`.
- model checking: none yet (V packets).

## Decisions by the architect
1. The four surviving mutants are equivalent (checked by hand for all bit combinations) and are listed in `verification/mutants-accepted.txt`.
2. `encode_with` and `decode_with` recurse up to the caller's `max_depth`. Design review 2 asks for a hard ceiling; packet M1-2 adds it (a `max_depth` above 64 is treated as 64).
3. `encode` can hold one string past the size limit in memory before it returns `TooLarge`. Accepted: the string is already in memory in the value.
4. SHA-256 is specified for messages shorter than 2^61 bytes. Beyond that the length saturates and the digest is not SHA-256; nothing panics. No input of this product can be that long.
