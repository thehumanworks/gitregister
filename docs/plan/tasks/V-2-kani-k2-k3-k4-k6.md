# V-2-kani-k2-k3-k4-k6: proof harnesses for the canonical codec, map union, span replacement and names

Milestone: M1    Agent: verifier    Depends on: M1-1, M1-2 (accepted), V-1 (accepted)

## Goal

After this packet `scripts/qa/kani.sh` model-checks the kernel properties K2 (canonical codec), K3 (map union), K4 (span replacement and the assembler) and K6 (names) of ARCHITECTURE §8.3, with stated bounds, and each harness has been shown to fail when the product is broken in the way the property forbids. With V-1 this completes REQ-VER-003 for the kernel, which milestone M1 needs to close.

## Requirements

- REQ-VER-003: the kernel properties are model-checked, each harness states its input bound; here K2, K3, K4, K6.
- REQ-VER-005: a harness is not deleted and a bound is not lowered.

## What exists

Read first: `verification/proofs/src/lib.rs` (the rules of the crate), the three modules of V-1 and their comments, `docs/plan/reports/V-1-kani-k1-k5-k7.md` (what worked and what did not), ARCHITECTURE §8.2 to §8.4, the `verifiable-rust` skill, and the kernel modules you check: `crates/kernel/src/{canonical,union,redact,names}.rs` with their tests (the tests show the intended behaviour).

- Kani 0.69.0 with its own Rust toolchain comes from the Nix dev shell. Never run `cargo kani setup`, rustup or any installer.
- `scripts/qa/kani.sh --harness <name>` runs one harness; `scripts/qa/kani.sh` runs all and compares with `verification/harnesses.txt`. Only the architect edits that list; give the lines to add in your report.
- `scripts/qa/perimeter.sh` fails when a harness disappears or a bound goes down compared with the last commit. Choose bounds you can keep.

What V-1 learned, so you do not pay for it again:

- Every harness needs `#[kani::unwind(N)]`. Each has a time limit (default 10 minutes; `KANI_HARNESS_TIMEOUT=120s` while exploring). A harness that hits the limit is not verified: make it smaller or split it; do not raise the limit to get a pass. Watch memory (one early shape took 29 GB).
- **An arbitrary length is expensive; fixed lengths taken one after another, each with arbitrary content, cover the same inputs for a fraction of the memory.** Where many cases share one final step, let an arbitrary value choose the case (see `k5_sha256::every_length_to_two_blocks_is_padded`).
- `String::push` asks `char::len_utf8` for every character, and the solver cannot see that the answer is 1 for ASCII. V-1 replaced it by a stand-in with its own proof (`k1_hex::one_byte_long`). The rule (ARCHITECTURE §8.2, `lib.rs`): `#[kani::stub]` may replace a public function of std, never one of the product, and only with a harness that proves the stand-in equal to the original wherever it gives an answer. Reuse the existing stand-ins before you write new ones.
- Comparing two results that were computed in two ways finished only with the solver Kissat (`#[kani::solver(kissat)]`).
- No `kani::assume` unless there is no other way to state the input, and then the comment says what is assumed and why it does not narrow the property. V-1 needed none.

## Work

One module per property in `verification/proofs/src` (`k2_canonical.rs`, `k3_union.rs`, `k4_replace.rs`, `k6_names.rs`), declared in `lib.rs` under `#[cfg(kani)]`. Public API of the kernel only. No change to any product file.

The property statements are the rows of ARCHITECTURE §8.3; they are the specification of this packet. Below is what I expect to be reachable and where to cut when it is not. In every case: say exactly what you ended with.

**K2, canonical codec** (FORMATS §1, `register_kernel::canonical`):
1. `decode` never panics on any byte input: every byte string up to the largest length that finishes (aim for 8 bytes or more, with arbitrary limits passed by the caller).
2. Recursion is bounded by a fixed ceiling whatever limits the caller passes: an input of nested openings (`[[[[…` and `{"a":{"a":…`) deeper than the ceiling, with the caller's depth limit at its maximum, is refused without a panic. If the ceiling is too deep for the solver, show the mechanism at the real constant with concrete input (CBMC then executes), and say so.
3. `decode(encode(v)) = v` for every value in a small universe that you state (for example: depth up to 2, up to 2 members, keys and strings of up to 2 bytes from a small alphabet that includes a quote, a backslash, a control character and a non-ASCII character; integers at the edges of the range).
4. If `decode(b) = v` then `encode(v) = b`, for every byte string up to the length of point 1 (or shorter if it must be). This is the property that makes hashes stable; it is the one I care about most here.

**K3, map union** (`register_kernel::union`): inputs are slices of (key, value) pairs. With keys and values from a small domain (for example `u8` keys, `u8` values) and every pair of inputs of up to N entries each (aim for 3 or 4):
1. never panics; an input that is not strictly sorted by key is an error;
2. a conflict is reported exactly when a key has different values in the two inputs;
3. otherwise the output is strictly sorted, holds every entry of both inputs and no other;
4. commutative and idempotent at that bound; associative for three inputs at the largest bound that finishes (it may be smaller; say which).

**K4, span replacement and the assembler** (`register_kernel::redact`): text of up to N bytes (aim for 6 or more, including multi-byte characters: build the `&str` with `core::str::from_utf8` on an arbitrary array and return when it fails), up to 2 spans with arbitrary bounds, kinds from the fixed list:
1. never panics; a span that is empty, reversed, out of range or not on character boundaries is an error and nothing is produced;
2. with no spans the output equals the input;
3. bytes outside the merged spans appear unchanged and in order, and each merged span becomes exactly one marker (state how you compare: by rebuilding the expected output in the harness, or by walking both texts);
4. the output is valid UTF-8 (it is a `Redacted`, whose only way out is as `&str`; say what this property means given that, and check what is left to check);
5. the assembler refuses a structural byte outside its alphabet, for every byte.
The step bound ("one pass after sorting") is a statement about the code's shape. Do not try to prove it; say in "Limits" that it is by inspection and by the worst-case test.

**K6, names** (`register_kernel::names`, FORMATS §2 to §4): for each builder and its parser, and each validator:
1. never panics, for every input string up to the largest length that finishes (the interesting inputs are short: aim for the shortest length that can hold `..`, an empty component, a leading `-` and one valid name of each kind; hex IDs are 40 and 64 characters, so use fixed lengths for those as `k1_hex::identifiers_are_told_from_other_text` does);
2. a builder returns a name only for valid parts; a built name has no `..`, no empty component and no component starting with `-`;
3. parsing a built name gives back its parts; a parser accepts only what its builder can build (for every input up to the bound: if the parser accepts, building from the parsed parts gives the input);
4. a validator accepts exactly its grammar: write the grammar a second time in the harness, as plainly as possible (a loop over bytes), and compare.
There are many builders. If the total time does not allow all of them at a useful bound, take first the ones that take text from outside (remote names, session keys, provider names), then the ones built from hex IDs only, and list what is left.

**For every harness** (the verifier role's rules):
- A comment that states the bound and why that bound means something.
- Check that it bites: copy `crates/kernel` and `verification/proofs` into a `mktemp -d` directory, break the function there in a way the property forbids, run the harness there, and see it fail. Never break the real product files, even briefly: another agent is working in `crates/core`, which builds on the kernel. Record the mutation and the failing line for each harness.
- Record the run time and peak memory of each harness.

**Time.** V-1's harnesses take 12 minutes together. The whole `scripts/qa/kani.sh` run, V-1 and V-2 together, should stay under about 45 minutes on this machine, and no single harness over 5 minutes unless you say why it is worth it. The step runs only in `scripts/gate full`.

If Kani finds a real counterexample, that is a product bug: do not adjust the harness to hide it. Describe it in the report with the concrete values (`--concrete-playback=print`) and stop work on that property. If a property statement of §8.3 turns out to be false as written although the code does what FORMATS says (the statement is mine and may be loose), report the exact difference; do not bend the harness to the statement or the statement to the code.

## Files

May create or change: `verification/proofs/src/**`, `verification/proofs/Cargo.toml` only if a harness needs a setting there (say why), `verification/proofs/Cargo.lock` if cargo changes it. Do not change the harnesses of V-1 (their bounds are committed).
Must not change: everything else. In particular no product crate, `verification/harnesses.txt`, `verification/perimeter.toml`, `scripts/**`, `nix/**`, `flake.nix`.

## Acceptance

1. `scripts/qa/kani.sh --harness <name>` reports `VERIFICATION:- SUCCESSFUL` for each harness you list, within the time limit. Give the summary line of each.
2. `scripts/gate fast` prints `RESULT: PASS`. (Another agent has unfinished files in `crates/core`; if the gate fails there and nowhere else, say so with the failing step and do not touch those files.)
3. For each harness: bound, run time, peak memory, the mutation used to check it and the failing line.
4. The lines to add to `verification/harnesses.txt`, in its format (`K2 k2_canonical::<name>`).
5. "Limits": what each property statement of ARCHITECTURE §8.3 says that your harnesses do not show, in plain words, exact rather than flattering. This text goes into ARCHITECTURE §8.4.
6. The total time of `scripts/qa/kani.sh` with all harnesses.

## Out of scope

Changes to the product. The properties of `core` (ledger, records, detectors): they are tested, not model-checked (ARCHITECTURE §8.1). Proving step bounds or memory use.
