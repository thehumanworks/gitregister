//! K6: the names of temporary refs, compared with the code that built and read them before the kernel did.

use register_kernel::names::{TempRef, is_hash_id, parse_temp_ref, temp_ref};

use crate::CASES;
use crate::support::{Rng, check, smaller_bytes};

/// The three numbers of a run, and a session ID.
type Parts = (u64, u32, u32, Option<String>);

const PREFIX: &str = "refs/register/tmp/";

/// The builder that `register_core::plan` had.
fn old_name((nanoseconds, process, number, session): &Parts) -> String {
    let of = session.as_deref().unwrap_or("ledger");
    format!("{PREFIX}{nanoseconds}-{process}-{number}/{of}")
}

/// The parser that `register_core::plan` had.
fn old_parse(name: &str) -> Option<Parts> {
    let (run, of) = name.strip_prefix(PREFIX)?.split_once('/')?;
    let (nanoseconds, rest) = run.split_once('-')?;
    let (process, number) = rest.split_once('-')?;
    let found = (
        nanoseconds.parse().ok()?,
        process.parse().ok()?,
        number.parse().ok()?,
        is_hash_id(of).then(|| of.to_string()),
    );
    (old_name(&found) == name).then_some(found)
}

fn name((nanoseconds, process, number, session): &Parts) -> Option<String> {
    temp_ref(TempRef {
        nanoseconds: *nanoseconds,
        process: *process,
        number: *number,
        session: session.as_deref(),
    })
}

fn parse(name: &str) -> Option<Parts> {
    let TempRef {
        nanoseconds,
        process,
        number,
        session,
    } = parse_temp_ref(name)?;
    Some((nanoseconds, process, number, session.map(str::to_string)))
}

/// Numbers of every length, and those at the ends.
fn random_number(rng: &mut Rng, max: u64) -> u64 {
    match rng.below(4) {
        0 => rng.next() % 3,
        1 => max - rng.next() % 3,
        _ => (rng.next() >> rng.below(64)).min(max),
    }
}

fn random_parts(rng: &mut Rng) -> Parts {
    let mut small = || u32::try_from(random_number(rng, u32::MAX.into())).unwrap();
    let (process, number) = (small(), small());
    let digits: String = (0..64)
        .map(|_| char::from(rng.pick(b"0123456789abcdef")))
        .collect();
    let session = (rng.below(2) == 0).then_some(digits);
    (random_number(rng, u64::MAX), process, number, session)
}

/// `text` with a piece put in or a byte taken out after the prefix, or as it is.
fn change(rng: &mut Rng, text: &str) -> String {
    let at = PREFIX.len() - 1 + rng.below(text.len() - PREFIX.len() + 2);
    let (before, after) = text.split_at(at);
    let pieces = [
        "0", "9", "-", "/", "+", " ", "a", "é", "00", "-1", "ledger", "\n",
    ];
    match rng.below(4) {
        0 => text.to_string(),
        1 => format!("{before}{}", after.get(1..).unwrap_or_default()),
        2 => format!(
            "{before}{}{}",
            rng.pick(&pieces),
            after.get(1..).unwrap_or_default()
        ),
        _ => format!("{before}{}{after}", rng.pick(&pieces)),
    }
}

// REQ-STORE-007, REQ-NFR-008, REQ-VER-002
#[test]
fn k6_the_names_of_temporary_refs_are_what_they_were() {
    let (mut taken, mut refused) = (0, 0);
    for seed in 0..CASES {
        let rng = &mut Rng::new(seed);
        let parts = random_parts(rng);
        let built = old_name(&parts);
        check(
            seed,
            parts,
            |_| vec![],
            |parts| name(parts).as_ref() == Some(&built) && parse(&built).as_ref() == Some(parts),
        );
        let other = change(rng, &built);
        let smaller = |text: &String| {
            let variants = smaller_bytes(text.as_bytes()).into_iter();
            variants.filter_map(|v| String::from_utf8(v).ok()).collect()
        };
        check(seed, other.clone(), smaller, |text| {
            let parsed = parse(text);
            // What is accepted is what the builder gives.
            parsed == old_parse(text)
                && parsed.is_none_or(|parts| name(&parts).as_ref() == Some(text))
        });
        if old_parse(&other).is_some() {
            taken += 1;
        } else {
            refused += 1;
        }
    }
    assert!(
        taken > 1_000 && refused > 1_000,
        "{taken} names and {refused} other texts"
    );
}
