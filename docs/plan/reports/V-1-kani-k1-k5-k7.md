# V-1-kani-k1-k5-k7: report

PACKET: V-1-kani-k1-k5-k7
STATUS: done
REQS: REQ-VER-003 (K1, K5, K7), REQ-VER-005

Kani verifies 13 harnesses for K1, K5 and K7. Each one fails when the code it checks is broken. Kani found no counterexample. K7 holds for every value; K1 and K5 hold up to the bounds below. No harness uses `kani::assume`.

Six harnesses use `#[kani::stub]` on two public functions of std. The packet restricts stubbing, so please read "Needs a decision" before you accept this.

## What changed

- `verification/proofs/src/k1_hex.rs`: six more harnesses. The code of the first one is unchanged; its comment is updated.
- `verification/proofs/src/k5_sha256.rs`, `verification/proofs/src/k7_limits.rs`: new. Git does not track them yet.
- `verification/proofs/src/lib.rs`: declares the two modules and states the rule for stand-ins.
- `verification/proofs/Cargo.toml`: turns on Kani's unstable `stubbing` feature. Without it Kani ignores `#[kani::stub]`. With the setting here, `scripts/qa/kani.sh` needs no change.

No product file changed, and `Cargo.lock` is the same.

## Evidence

- gate: `RESULT: PASS` (`scripts/gate fast`, nine steps ok)
- tests added: the 12 new harnesses in the table
- mutation check: second table
- verification: first table. Each harness was run alone with `scripts/qa/kani.sh --harness <name>` and printed `VERIFICATION:- SUCCESSFUL`.
- whole run: `scripts/qa/kani.sh` took 12 min 3 s, with other work on the machine, and ended with `Complete - 13 successfully verified harnesses, 0 failures, 13 total.` It exits 1 for now, only because 12 names are not on the list.

### Harnesses

| Harness | Checked for | Unwind | Time | Peak memory |
|---|---|---|---|---|
| `k1_hex::hex_round_trip_one_byte` | round trip of every byte, without a stand-in | 4 | 2.4 s | 0.5 GB |
| `k1_hex::ascii_characters_take_one_byte` | the stand-in for `char::len_utf8`, every character | 1 | 0.02 s | not seen |
| `k1_hex::decode_gives_back_what_encode_wrote` | round trip, every byte string of 0 to 8 bytes | 17 | 35.7 s | 2.0 GB |
| `k1_hex::a_digest_survives_encoding` | round trip, every string of exactly 32 bytes | 65 | 25.5 s | 1.8 GB |
| `k1_hex::decode_accepts_exactly_lowercase_hex` | every text of 0 to 6 bytes, any characters | 7 | 39.9 s | 2.1 GB |
| `k1_hex::is_lower_hex_means_what_it_says` | every text of 0 to 6 bytes, every `len` | 7 | 14.6 s | 1.2 GB |
| `k1_hex::identifiers_are_told_from_other_text` | every ASCII text of 40 and of 64 bytes, every `len` | 65 | 22.2 s | 1.6 GB |
| `k5_sha256::add_by_gates_is_wrapping_add` | the stand-in for `u32::wrapping_add`, every pair | 1 | 0.05 s | not seen |
| `k5_sha256::every_length_to_two_blocks_is_padded` | no panic, any content of 0 to 128 bytes, fed byte by byte | 65 | 129.2 s | 5.7 GB |
| `k5_sha256::digest_takes_lengths_at_the_padding_edges` | no panic, any content of 0, 55, 56, 63, 64, 119, 120, 128 bytes in one piece | 65 | 106.4 s | 7.1 GB |
| `k5_sha256::a_short_message_can_be_cut_anywhere` | same digest, any content of 6 bytes, any two cuts | 65 | 86.3 s | 2.6 GB |
| `k5_sha256::a_long_message_can_be_cut_around_a_block` | same digest, any content of 194 bytes, cut 1 + 129 + 64 and 65 + 63 + 66 | 65 | 204.9 s | 7.9 GB |
| `k7_limits::bounded_add_is_the_sum_within_the_limit` | every value of `a`, `b` and `limit` | 1 | 0.05 s | not seen |

Every assertion that states a property is reachable, with one exception that is the property itself: for texts of 1, 3 and 5 bytes, `decode` never gets to "accepted". The logs name the stand-in in each of the six harnesses that use one.

The two chunking harnesses run with Kissat, which is part of the Kani bundle. The default solver did not finish the comparison of two digests in three minutes.

### Mutation check

Each change was made in a fresh `mktemp -d` copy. The product files were not touched.

| Harness | Change in the copy | What failed |
|---|---|---|
| `hex_round_trip_one_byte` | `encode` writes the two digits in the wrong order | `matches!(back.as_deref(), Some([b]) if *b == byte)`, k1_hex.rs:36 |
| `ascii_characters_take_one_byte` | the stand-in returns 2 | `one_byte_long(ch) == ch.len_utf8()`, k1_hex.rs:52 |
| `decode_gives_back_what_encode_wrote` | `decode` keeps only the last byte | `matches!(back, Some(back) if back == bytes)`, k1_hex.rs:61 |
| the same | `digit` returns `ƒ` for 15 | `ch.is_ascii()`, k1_hex.rs:41, the check inside the stand-in |
| `a_digest_survives_encoding` | `encode` stops after 16 bytes | `text.len() == 2 * bytes.len()`, k1_hex.rs:59 |
| `decode_accepts_exactly_lowercase_hex` | `decode` accepts an odd length | `is_hex`, k1_hex.rs:110, for 1, 3 and 5 bytes |
| the same | `value` accepts `A-F` | `is_hex`, k1_hex.rs:110, for 2, 4 and 6 bytes |
| `is_lower_hex_means_what_it_says` | no test for the empty text | `!hex::is_lower_hex("", wanted)`, k1_hex.rs:157 |
| `identifiers_are_told_from_other_text` | only the first 40 digits are looked at | `hex::is_lower_hex(&text, wanted) == expected`, k1_hex.rs:178, for 64 bytes |
| `add_by_gates_is_wrapping_add` | the stand-in lacks its last step | `add_by_gates(a, b) == a.wrapping_add(b)`, k5_sha256.rs:59 |
| `every_length_to_two_blocks_is_padded` | `finish` computes `LENGTH_AT - self.filled` instead of starting another block | `attempt to subtract with overflow`, sha256.rs:73, in `finish` |
| `digest_takes_lengths_at_the_padding_edges` | `update` computes `LENGTH_AT - blocks.len() * BLOCK` | `attempt to subtract with overflow`, sha256.rs:64, in `update` |
| `a_short_message_can_be_cut_anywhere` | `push` sets `filled` to the length of the piece | `chosen.finish() == whole`, k5_sha256.rs:148 |
| `a_long_message_can_be_cut_around_a_block` | `room` ignores the bytes already in the block | `hash.finish() == whole`, k5_sha256.rs:174 |
| the same | only the first whole block of a piece is processed | the same line |
| `bounded_add_is_the_sum_within_the_limit` | `<` instead of `<=` | `sum > limit as u128`, k7_limits.rs:18 |
| the same | `wrapping_add` instead of `checked_add` | `accepted as u128 == sum`, k7_limits.rs:15 |

One change was meant to pass, and it did: with `0x01` instead of `0x80` as the first padding byte, `a_short_message_can_be_cut_anywhere` still verifies. See the first limit under K5.

### Lines for `verification/harnesses.txt`

```
K1 k1_hex::ascii_characters_take_one_byte
K1 k1_hex::decode_gives_back_what_encode_wrote
K1 k1_hex::a_digest_survives_encoding
K1 k1_hex::decode_accepts_exactly_lowercase_hex
K1 k1_hex::is_lower_hex_means_what_it_says
K1 k1_hex::identifiers_are_told_from_other_text
K5 k5_sha256::add_by_gates_is_wrapping_add
K5 k5_sha256::every_length_to_two_blocks_is_padded
K5 k5_sha256::digest_takes_lengths_at_the_padding_edges
K5 k5_sha256::a_short_message_can_be_cut_anywhere
K5 k5_sha256::a_long_message_can_be_cut_around_a_block
K7 k7_limits::bounded_add_is_the_sum_within_the_limit
```

`hex_round_trip_one_byte` is already on the list.

## Limits

What the statements of ARCHITECTURE §8.3 say and the harnesses do not show. This is meant for §8.4.

**K1, hex**

- That `decode(encode(b)) = b`, without a panic, is checked for every byte string of 0 to 8 bytes and of exactly 32 bytes. No other length is checked. The product encodes 1 and 32 bytes today.
- That `decode` accepts exactly lowercase hex of even length is checked for every text of 0 to 6 bytes. No longer text that `decode` has to refuse is checked. The product decodes 4 bytes today.
- `is_lower_hex` is checked for every text of 0 to 6 bytes and every ASCII text of 40 and 64 bytes. A text of 40 or 64 bytes with other characters is not checked.

**K5, SHA-256**

- "Padding and length arithmetic checked" means that the code does not panic, overflow or leave its buffers, for any content of 0 to 128 bytes. It does not mean that the padding is the one the standard asks for. No harness compares a digest with FIPS 180-4, so a padding that is always wrong in the same way passes them all. Only the reference vectors rule that out, and they cover 10 of these 129 lengths (0, 3, 55, 56, 57, 63, 64, 65, 119 and 120 bytes), besides 256, 1000 and a million bytes.
- In that check the message arrives one byte at a time; above 64 bytes, its first block comes in one piece. In one piece, as `digest` takes it, only messages of 0, 6, 55, 56, 63, 64, 119, 120, 128 and 194 bytes are checked.
- That the digest does not depend on the cuts is checked for messages of exactly 6 bytes (any two cuts) and of exactly 194 bytes (two ways to cut). Other lengths and cuts are not checked.
- No message longer than 194 bytes is checked. The domain of 2^61 bytes is stated, not checked.

**K7, limits**

- `bounded_add` is checked completely. The statement speaks of all size and count checks, but only those that use `bounded_add` are covered. Today that is one, the size limit of redacted output in `crates/kernel/src/redact.rs`, and no harness checks that it acts on the answer. The limits of the canonical codec, the names and the JSON reader compare numbers directly and are not covered.

**All three**

- `usize` has 64 bits, and every memory allocation is assumed to succeed. The harnesses ran on macOS (Apple silicon) only.
- Kani compiles the kernel with its own Rust, 1.102.0-beta.1, and the std of that version. The product is built with 1.99.1. A difference between the two is not covered.
- Six harnesses run with a stand-in for a function of std: four of K1 for `char::len_utf8`, two of K5 for `u32::wrapping_add`. Two more harnesses prove the stand-ins equal to the originals. That Kani puts them in the right place is trusted.

## Not done / known gaps

- **`digest` at every length from 0 to 128 in one call (K5, item 1).** With an arbitrary length the solver does not know how many blocks there are and tries 64. I stopped it after two minutes, at the seventh. Fixed content did not help. The two padding harnesses are the split that the packet allows.
- **Every cut of longer messages (K5, item 2).** Arbitrary content works, but only for the cuts above. With fixed content, all 8,385 pairs of length and cut up to 128 bytes would take hours (an estimate, not a run). The unit test `every_cut_of_two_blocks_gives_the_same_digest` runs all of them natively for one content.
- **Larger text and message bounds.** `decode` with texts of up to 8 bytes (88 s) and the short message with 8 bytes (135 s) also verified in my copy. I kept 6 for both, because it takes the same paths in less time and a bound can only go up later.

## Needs a decision

1. **Are stand-ins for std functions allowed?** The packet rules out stubbing a private function of the product. I read that as not covering this case: both functions are public functions of std, the product is unchanged, and each stand-in has its own proof. My recommendation is to accept them.
   - What they buy: without them, a round trip of 3 bytes passed 12 GB and was stopped, and two digests of arbitrary content could not be compared at all.
   - If you refuse: the setting, the six harnesses and the two proofs go. K7, both padding harnesses, `is_lower_hex` up to 6 bytes and the one-byte round trip stay. Without stand-ins I can add a round trip of 2 bytes and a check of `decode`; in my copy these passed, the second for texts of exactly 4 and of exactly 8 bytes. Chunking would rest on the unit and property tests.
2. **How long may the model-checking step take?** This packet uses 12 of the 15 minutes, and V-2 still has K2, K3, K4 and K6. I recommend a larger budget, since the step runs only in `scripts/gate full`. The alternative is to cut before you commit, because bounds cannot go down afterwards. The largest are `a_long_message_can_be_cut_around_a_block` (205 s) and `every_length_to_two_blocks_is_padded` (129 s).
3. **Reference vectors for every length from 0 to 128?** I recommend it. It is a small change to `scripts/dev/gen-vectors.py` and closes the largest gap above. There is no sign of a bug: I compared the kernel with Python's `hashlib` for 8,822 messages, at every length from 0 to 400 bytes, and all digests were equal. No test in the repository repeats that.

## Out-of-scope observations

- ARCHITECTURE §8.2 says that Kani compiles "the same MIR rustc does". The compiler and std differ, as above. Its last paragraph, on Kani not being packaged yet, is out of date.
- The example harness in §8.2 and in the `verifiable-rust` skill has an arbitrary length and compares slices with `assert_eq!`. That is the shape that took 29 GB.
- `scripts/qa/perimeter.sh` sees unwind numbers and constants. The lengths and cuts written inside a harness, such as 0, 55, 56 and so on, can shrink without it noticing.
- For V-2: `--harness NAME` also matches part of a name. No name here is part of another.
- For V-2: fixed lengths in a loop, each with arbitrary content, cost far less than an arbitrary length and cover the same inputs.
