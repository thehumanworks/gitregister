---
name: verifiable-rust
description: How to write the pure crates of gitregister (kernel, core, adapters, render) so they cannot panic, do no I/O and stay easy to model-check, and how the separate verification layer (Kani harnesses in verification/proofs, mutation testing) relates to them. Use before writing or reviewing code in those crates, when clippy rejects indexing or arithmetic, and when writing or fixing a proof harness.
---

# Pure crates and the verification layer

The product is ordinary Rust. Verification is a separate layer (DECISIONS D8): product crates carry no verifier annotations, features or dependencies. What the pure crates owe the layer is a style that makes checking cheap.

## Rules for `kernel`, `core`, `adapters`, `render`

These are enforced by clippy (`unwrap_used`, `expect_used`, `panic`, `unreachable`, `indexing_slicing`, `arithmetic_side_effects` denied outside tests) and by `scripts/qa/forbidden.sh`. Do not add `allow`s; write the code the other way.

| Instead of | Write | Why |
|---|---|---|
| `v[i]`, `&s[a..b]` | `v.get(i)`, `s.get(a..b)`, iterators, `split_at_checked`, `first()`/`last()`, pattern matching on slices (`[a, b, rest @ ..]`) | An index can panic; the tool runs inside someone's commit |
| `a + b`, `a * b`, `a - b` on integers | `checked_add` and friends with the `None` case handled, or `saturating_*`/`wrapping_*` where that is the intended meaning | Overflow is a panic in our builds |
| `x as u8` on a wider value | `u8::try_from(x)` | `as` truncates silently |
| `.unwrap()`, `.expect()` | `?` with a typed error enum, or `match` | |
| `unreachable!()` in an impossible arm | Restructure so the arm does not exist (carry the data in the enum), or return an error | "Impossible" arms are where bugs hide |
| Recursion on input depth | An explicit stack with a depth limit from `kernel::limits` | Hostile input must not overflow the stack |
| `HashMap`/`HashSet` where order can reach output | `BTreeMap`/`BTreeSet` or a sorted `Vec` | Deterministic output and IDs |
| Reading the clock, environment, files; printing | A parameter. `host` supplies the value | Purity (REQ-VER-001) |

Also:

- Functions are small and total: every input gives a value or a typed error. Parsers take `&[u8]` or `&str` and return `Result<(T, rest), Error>` or a cursor type; they never assume well-formed input.
- Sizes come from parameters or named constants in `kernel::limits`, so a proof harness can call the same function with a small bound.
- No hidden state: no `static mut`, no interior mutability in public kernel types.
- Loops have an obvious bound (a slice length, a counter with a limit). If you cannot say why a loop ends, restructure it.
- Errors are enums with data, `Debug + Clone + PartialEq + Eq`, and a `Display` that tells a user what to do. No `String` errors in the kernel.
- Tests may index, unwrap and panic freely.

## Property tests

Every property in ARCHITECTURE §8.3 has a property test under cargo, run by `cargo test`: a small deterministic generator (a seeded xorshift in the crate's test support, no external crates), a few thousand cases, and on failure the seed and the smallest failing input found by halving. These run on every gate; the model checker runs at the milestone gate.

## The verification layer (packets named `V-*`)

`verification/proofs` is its own crate (`register-proofs`). It depends on the pure crates and holds one Kani harness per property, written against public API only:

```rust
#[cfg(kani)]
#[kani::proof]
#[kani::unwind(10)]
fn k1_hex_round_trip() {
    let bytes: [u8; 8] = kani::any();
    let len: usize = kani::any_where(|n| *n <= 8);
    let input = &bytes[..len];
    let text = register_kernel::hex::encode(input);
    assert_eq!(register_kernel::hex::decode(&text).as_deref(), Some(input));
}
```

Rules for harnesses:

- State the bound in a comment and say why it is enough. A bound of zero or one element proves nothing about loops.
- Assert the property from ARCHITECTURE §8.3 in full. A harness that only calls the function checks panic freedom, which is worth having but is not the property.
- Never constrain inputs with `kani::assume` beyond what the property's statement allows; every assumption is listed in the harness comment.
- After a harness passes, break the implementation and confirm it fails. Say what you changed in the report.
- If a property cannot be checked without changing product code, do not add verifier attributes to the product. Report it; the usual fix is a smaller public function or a size parameter.
- Kani's version and options are pinned in `flake.nix`. Check its documentation for the pinned version before relying on a feature from memory.

`scripts/qa/kani.sh` runs the harnesses; `scripts/qa/mutants.sh` runs mutation testing of `kernel` and `core`. Both are part of `scripts/gate full`.
