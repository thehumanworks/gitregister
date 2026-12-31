//! The state file `since`: the bytes of FORMATS section 6, and what each other content counts as.

use register_core::drain::{Parsed, Since};
use register_core::ids::Time;

use crate::support::{Rng, check};

fn since(at: u64) -> Since {
    let at = Time::new(at).unwrap();
    Since { at }
}

// REQ-CAPTURE-007 (FORMATS section 6)
#[test]
fn the_time_of_the_first_init_has_one_encoding() {
    for (at, bytes) in [
        (0, r#"{"at":0,"t":"since","v":1}"#),
        (1_766_430_000, r#"{"at":1766430000,"t":"since","v":1}"#),
        (99_999_999_999, r#"{"at":99999999999,"t":"since","v":1}"#),
    ] {
        assert_eq!(since(at).encode().unwrap(), bytes.as_bytes());
        assert_eq!(Since::parse(bytes.as_bytes()), Ok(Parsed::Known(since(at))));
    }
}

// REQ-CAPTURE-007, REQ-NFR-007 (FORMATS sections 3.0 and 6): a file of a newer version is no damage, and nothing of either is a time.
#[test]
fn a_file_that_says_no_time_is_damaged_or_newer() {
    for (bytes, is_newer) in [
        (r#"{"at":1,"t":"since","v":2}"#, true),
        (r#"{"at":"soon","t":"since","v":2}"#, true),
        (r#"{"at":1,"t":"since-when","v":1}"#, true),
        ("", false),
        ("{}", false),
        ("1766430000", false),
        (r#"{"at":1,"t":"since","v":0}"#, false),
        (r#"{"at":1,"t":"since"}"#, false),
        (r#"{"at":1,"v":1}"#, false),
        (r#"{"t":"since","v":1}"#, false),
        (r#"{"at":-1,"t":"since","v":1}"#, false),
        (r#"{"at":"1","t":"since","v":1}"#, false),
        (r#"{"at":100000000000,"t":"since","v":1}"#, false),
        // Every other type that version 1 has.
        (r#"{"at":1,"t":"tried","v":1}"#, false),
        (r#"{"at":1,"t":"sharing","v":1}"#, false),
        // One key more, another order, another way to write it, and one that was cut.
        (r#"{"at":1,"by":"me","t":"since","v":1}"#, false),
        (r#"{"t":"since","v":1,"at":1}"#, false),
        ("{\"at\":1,\"t\":\"since\",\"v\":1}\n", false),
        (r#"{"at": 1,"t":"since","v":1}"#, false),
        (r#"{"at":1,"t":"since","v":1"#, false),
    ] {
        match Since::parse(bytes.as_bytes()) {
            Ok(Parsed::Newer) => assert!(is_newer, "{bytes}"),
            Err(_) => assert!(!is_newer, "{bytes}"),
            Ok(Parsed::Known(_)) => panic!("{bytes}"),
        }
    }
    let large = format!(
        r#"{{"at":1,"t":"since","v":2,"w":"{}"}}"#,
        "x".repeat(65_536)
    );
    assert!(Since::parse(large.as_bytes()).is_err());
}

// REQ-NFR-008: whatever the bytes are, they are read without a panic, and what is read has these bytes.
#[test]
fn a_damaged_file_never_says_another_time() {
    let file = |rng: &mut Rng, size: usize| {
        let at = rng.next() % 100_000_000_000;
        let mut bytes = since(at).encode().unwrap();
        for _ in 0..rng.below(size + 1) {
            let place = rng.below(bytes.len());
            bytes[place] = (rng.next() >> 8) as u8;
        }
        bytes
    };
    check(4000, 4, file, |bytes| match Since::parse(bytes) {
        Ok(Parsed::Known(found)) => found.encode().as_ref() == Some(bytes),
        Ok(Parsed::Newer) | Err(_) => true,
    });
}
