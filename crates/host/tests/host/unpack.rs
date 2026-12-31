//! Unpacking with the real `zstd`, and with programs of its name that do other things.

use std::fs;
use std::io::Write;
use std::process::{Command, Stdio};

use register_host::fake::{Call, FakeHost};
use register_host::unpack::{Unpacked, unpack};
use register_host::{Host, HostError, Output};

use crate::support::{TempDir, put_program};
use crate::{host, host_with};

const MIB: usize = 1024 * 1024;

/// What `zstd` makes of these bytes.
fn packed(bytes: &[u8]) -> Vec<u8> {
    let mut child = Command::new("zstd")
        .args(["-qc", "-1"])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    let mut input = child.stdin.take().unwrap();
    let bytes = bytes.to_vec();
    let writer = std::thread::spawn(move || input.write_all(&bytes).unwrap());
    let output = child.wait_with_output().unwrap();
    writer.join().unwrap();
    assert!(output.status.success());
    output.stdout
}

/// Bytes that do not become smaller, the same each time.
fn noise(size: usize) -> Vec<u8> {
    let mut state = 0x9e37_79b9_7f4a_7c15_u64;
    let mut next = || {
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 32) as u8
    };
    (0..size).map(|_| next()).collect()
}

// REQ-CAPTURE-007, REQ-NFR-008 (DECISIONS D36): every byte comes back, whatever the bytes are. More goes in and comes out at once than
// a pipe holds.
#[test]
fn what_was_packed_comes_back() {
    let mut host = host("/");
    let two = [packed(b"one\n"), packed(b"two\n")].concat();
    assert_eq!(
        unpack(&mut host, &two, 8),
        Unpacked::Bytes(b"one\ntwo\n".to_vec())
    );
    for bytes in [
        Vec::new(),
        b"{\"a\":1}\n".to_vec(),
        b"\xff\0\n\r".to_vec(),
        noise(5 * MIB),
        vec![b'x'; 40 * MIB],
    ] {
        let limit = bytes.len() as u64;
        let found = unpack(&mut host, &packed(&bytes), limit);
        assert!(found == Unpacked::Bytes(bytes), "{limit}");
    }
}

// REQ-STORE-005, REQ-NFR-008: one byte more than the limit is too much. A small file can hold a very large one, and the program is not
// left to write all of it.
#[test]
fn what_is_larger_than_the_limit_is_refused() {
    let mut host = host("/");
    for (bytes, limit) in [
        (&b"12345678"[..], 7),
        (b"1", 0),
        (&noise(3 * MIB), MIB as u64),
    ] {
        assert_eq!(unpack(&mut host, &packed(bytes), limit), Unpacked::TooLarge);
    }
    let dir = TempDir::new();
    // It would never come to an end by itself.
    let body = format!("#!/bin/sh\necho $$ >'{}'\nexec yes\n", dir.at("pid"));
    put_program(dir.at("bin/zstd"), body, 0o755);
    let path = format!("{}:{}", dir.at("bin"), std::env::var("PATH").unwrap());
    let mut host = host_with("/", &[("PATH", &path)]);
    assert_eq!(unpack(&mut host, b"x", 1000), Unpacked::TooLarge);
    let pid = fs::read_to_string(dir.at("pid")).unwrap();
    let check = ["-c", "kill -s 0 \"$0\" 2>/dev/null", pid.trim_end()];
    assert_ne!(host.run("/bin/sh", &check, b"").unwrap().status, 0);
}

// REQ-CAPTURE-007, REQ-NFR-008: a part of a file is never taken for the whole.
#[test]
fn a_damaged_file_gives_nothing() {
    let mut host = host("/");
    let bytes = noise(MIB);
    let whole = packed(&bytes);
    let mut changed = whole.clone();
    changed[MIB / 2] ^= 1;
    let more = [&whole[..], b"more"].concat();
    for (what, damaged) in [
        ("cut", &whole[..whole.len() - 1]),
        ("cut in the middle", &whole[..MIB / 2]),
        ("cut in the mark", &whole[..3]),
        ("the mark alone", &whole[..4]),
        ("changed", &changed),
        ("something after it", &more),
        ("not packed", b"{\"a\":1}\n"),
    ] {
        let found = unpack(&mut host, damaged, 2 * MIB as u64);
        assert!(found == Unpacked::Failed, "{what}");
    }
}

// REQ-CAPTURE-007, REQ-NFR-006: each answer of the machine has one meaning. What a program says as it fails is lost.
#[test]
fn each_end_of_the_program_is_told_apart() {
    let answer = |status| {
        let (stdout, stderr) = (b"a part".to_vec(), b"a secret".to_vec());
        Ok(Output {
            status,
            stdout,
            stderr,
        })
    };
    let program = || "zstd".to_string();
    let io = |kind| HostError::Io {
        operation: "wait for",
        path: program(),
        kind,
        code: None,
    };
    for (answer, expected) in [
        (answer(0), Unpacked::Bytes(b"a part".to_vec())),
        (answer(1), Unpacked::Failed),
        (answer(-1), Unpacked::Failed),
        (
            Err(HostError::ProgramNotFound { program: program() }),
            Unpacked::NoProgram,
        ),
        (
            Err(HostError::OutputTooLarge {
                program: program(),
                limit: 9,
            }),
            Unpacked::TooLarge,
        ),
        (
            Err(HostError::Killed {
                program: program(),
                signal: 9,
            }),
            Unpacked::Failed,
        ),
        (Err(io(std::io::ErrorKind::TimedOut)), Unpacked::Failed),
        (
            Err(io(std::io::ErrorKind::PermissionDenied)),
            Unpacked::Failed,
        ),
    ] {
        let mut host = FakeHost::new();
        host.expect(Call::run("zstd", &["-dc"], b"packed"), answer);
        assert_eq!(unpack(&mut host, b"packed", 9), expected);
        assert_eq!((host.unexpected(), host.missing()), (&[][..], 0));
    }
    let dir = TempDir::new();
    let mut host = host_with("/", &[("PATH", dir.path().to_str().unwrap())]);
    assert_eq!(unpack(&mut host, &packed(b"x"), 9), Unpacked::NoProgram);
}

// ARCHITECTURE section 7.1: a program that is not Git gets the environment of the user, without what ties Git to a repository, and it is
// told nothing about the file.
#[test]
fn the_program_gets_no_repository_and_no_name() {
    let dir = TempDir::new();
    let body = "#!/bin/sh\ncat >/dev/null\necho \"$*\"\nenv | cut -d= -f1 | grep -E '^(GIT|USER_)' | sort\necho more >&2\n";
    put_program(dir.at("bin/zstd"), body, 0o755);
    let path = format!("{}:{}", dir.at("bin"), std::env::var("PATH").unwrap());
    let given = [
        ("PATH", path.as_str()),
        ("USER_OWN", "x"),
        ("GIT_DIR", "/x"),
        ("GIT_INDEX_FILE", "/x"),
        ("GIT_NO_REPLACE_OBJECTS", "1"),
        ("GITREGISTER_OWN_GIT", "1"),
    ];
    let mut host = host_with("/", &given);
    let expected = "-dc\nGIT_CEILING_DIRECTORIES\nGIT_CONFIG_NOSYSTEM\nUSER_OWN\n";
    let found = unpack(&mut host, b"packed", 1000);
    assert_eq!(found, Unpacked::Bytes(expected.into()));
}
