# V-1-kani-k1-k5-k7: the first proof harnesses (hex, SHA-256, limits)

Milestone: M1    Agent: verifier    Depends on: M1-1-hash-codec (accepted)

## Goal

After this packet `scripts/qa/kani.sh` model-checks the kernel properties K1 (hex), K5 (SHA-256 padding and length arithmetic) and K7 (limits) of ARCHITECTURE §8.3, with stated bounds, and each harness has been shown to fail when the product is broken in the way the property forbids. This is what lets `scripts/gate full` pass its model-checking step, which milestone M1 needs to close.

## Requirements

- REQ-VER-003: the kernel properties are model-checked, each harness states its input bound; here K1, K5, K7.
- REQ-VER-005: a harness is not deleted and a bound is not lowered.

## What exists

The tooling is in place and works on this machine (macOS, Apple silicon):

- Kani 0.69.0 with its own Rust toolchain comes from the Nix dev shell (`nix/kani.nix`). Never run `cargo kani setup`, rustup or any installer.
- `verification/proofs` is a crate of its own (not in the product workspace) that depends on `register-kernel` by path. `src/k1_hex.rs` has one small harness, `hex_round_trip_one_byte`, that shows the chain works.
- `scripts/qa/kani.sh --harness <name>` runs one harness; `scripts/qa/kani.sh` runs all and compares with `verification/harnesses.txt`. The run with no arguments will fail for you because your new harnesses are not on that list yet: that is expected. Only the architect edits the list; give the lines to add in your report.
- `scripts/qa/perimeter.sh` fails when a harness disappears or a bound (`#[kani::unwind(N)]`, or a `const NAME: usize = N;` in the crate) goes down compared with the last commit. Choose bounds you can keep.

What was learned while setting this up, so you do not pay for it again:

- **Every harness needs `#[kani::unwind(N)]`.** Without it CBMC unwinds loops without end. A first attempt with a symbolic length, a `String` and `assert_eq!` on slices took 29 GB of memory in ten minutes and was killed. Each harness now has a time limit (default 10 minutes; `KANI_HARNESS_TIMEOUT=120s` while exploring). A harness that hits the limit is not verified: make it smaller or split it. Do not raise the limit to get a pass, and watch memory when you try a new shape of harness.
- `String`, `Vec` growth and slice comparison are expensive for the solver. Prefer fixed-size arrays for inputs, compare element by element or with `matches!`, and keep symbolic lengths small. If the kernel's public API forces an allocation (it does: `hex::encode` returns a `String`), keep the input short and say in the comment what the bound covers and why longer inputs add nothing new (for example: each byte is encoded independently of its neighbours).
- An unwinding-assertion failure means the unwind bound is too small for the loop, not that the property is false.
- Before relying on a Kani feature from memory, check it against the pinned version: `nix develop -c cargo kani --help`, and the documentation at https://model-checking.github.io/kani/ only if you have network access (you may not; then use `--help` and the `kani` crate sources under the Nix store path of the bundle, `library/kani`).

## Work

Write the harnesses in `verification/proofs/src`, one module per property (`k1_hex.rs`, `k5_sha256.rs`, `k7_limits.rs`), declared in `lib.rs` under `#[cfg(kani)]`. Against public API only. No change to any product file.

**K1, hex** (`register_kernel::hex`):
1. `encode` never panics, and `decode(encode(b)) == b`, for every byte string up to the largest length that finishes (aim for 4 bytes or more; replace or keep the one-byte harness).
2. `decode` accepts exactly lowercase hex of even length: for every string of up to N ASCII bytes (N at least 4), `decode` returns `Some` exactly when the length is even and every byte is in `0-9a-f`; and when it returns `Some(v)`, `encode(v)` is the input. Include bytes above 0x7F only if you can build the `&str` without `unsafe` (`core::str::from_utf8` on a symbolic array and return when it fails is fine).
3. `is_lower_hex(text, len)` is true exactly when `text` has `len` bytes, `len > 0`, all lowercase hex.

**K5, SHA-256** (`register_kernel::sha256`): agreement with FIPS 180-4 is by test vectors in the product's tests and is not your job. Yours is "padding and length arithmetic checked for all lengths up to two blocks", and "never panics":
1. For every message length from 0 to 128 bytes (two blocks) with symbolic content, `digest` returns without panic. A full symbolic compression function is far too heavy for the solver to reason about bit-precisely as a relation, but it does not need to: the property here is absence of panics, overflow and out-of-bounds in the buffering and padding. If even that is too heavy at 128 bytes with symbolic content, split it: lengths as separate harnesses or ranges (0 to 55, 56 to 64, 65 to 119, 120 to 128 are the interesting classes: the padding fits in the block or needs another), or concrete content with a symbolic length. State exactly what you ended with. Kani's function stubbing (`#[kani::stub]`) cannot replace a private function of another crate from outside in a way that is allowed here (no change to the product); do not go that way.
2. Chunking: for a message of up to N bytes (as large as finishes) split at every position into two `update` calls, `finish` gives the same digest as one `update`. This is the property where a buffering mistake shows. If comparing two symbolic digests is out of reach, do it with concrete content for all lengths 0 to 128 and all split points, as a harness (CBMC then just executes) — and say so.
3. Do not try to prove the 2^61 limit; it is a stated domain, not a checked one.

**K7, limits** (`register_kernel::limits`): for all `a`, `b`, `limit`: `bounded_add(a, b, limit)` never panics; it is `Some(s)` exactly when `a + b` does not overflow and is at most `limit`, and then `s == a + b`. Full `usize` range, no assumption.

**For every harness** (the verifier role's rules, repeated because they are the point):
- A comment that states the bound, every `kani::assume` and why the bound means something. No assumption that narrows the property.
- Check that it bites: make a copy of the product in a temporary directory (`mktemp -d`; copy `crates/kernel` and `verification/proofs`, fix the path in the copy's `Cargo.toml`), break the function there in a way the property forbids, run the harness there with `cargo kani --manifest-path <copy>/verification/proofs/Cargo.toml --harness <name> -Z unstable-options --harness-timeout 10m` inside `nix develop -c`, and see it fail. Do not break the real product files, even briefly: another agent is working in `crates/kernel`. Record the mutation and the result for each harness.
- Record the run time of each harness. The whole `scripts/qa/kani.sh` run should stay under about 15 minutes; if one harness dominates, say which.

If Kani finds a real counterexample, that is a product bug: do not adjust the harness to hide it. Describe it in the report with the concrete values (Kani's `--concrete-playback=print` gives them) and stop work on that property.

## Files

May create or change: `verification/proofs/src/**`, `verification/proofs/Cargo.toml` only if a harness needs a setting there (say why), `verification/proofs/Cargo.lock` if cargo changes it.
Must not change: everything else. In particular no product crate, `verification/harnesses.txt`, `verification/perimeter.toml`, `scripts/**`, `nix/**`, `flake.nix`.

## Acceptance

1. `scripts/qa/kani.sh --harness <name>` reports `VERIFICATION:- SUCCESSFUL` for each harness you list, within the time limit. Paste the summary line of each.
2. `scripts/gate fast` prints `RESULT: PASS` (it checks the format of the harness files and the perimeter).
3. For each harness: bound, run time, the mutation used to check it and the failing output line.
4. The lines to add to `verification/harnesses.txt`, in its format (`K1 k1_hex::<name>`).
5. A short list under "Limits": what each property statement of ARCHITECTURE §8.3 says that your harnesses do not show, in plain words. This text goes into the product's documentation (ARCHITECTURE §8.4), so it must be exact rather than flattering.

## Out of scope

K2, K3, K4, K6 (their modules are being written or revised now; packet V-2). Changes to the product. Performance tuning of CBMC beyond picking a solver option if one is needed (say which and why).
