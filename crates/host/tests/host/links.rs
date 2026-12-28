//! Nothing is created, written or removed through a symbolic link inside the register (ARCHITECTURE section 7.2).

use std::collections::BTreeMap;
use std::fs;
use std::io::ErrorKind;
use std::os::unix::fs::symlink;
use std::path::{Path, PathBuf};

use register_host::{Host, HostError, RealHost, Repo};

use crate::support::{TempDir, collect};
use crate::{host, with_repository};

/// The register's own names, and whether each is a directory. The empty one is `register` itself.
const NAMES: [(&str, bool); 11] = [
    ("", true),
    ("store.git", true),
    ("state", true),
    ("state/captured", true),
    ("events", true),
    ("events/failed", true),
    ("signing", true),
    ("lock", false),
    ("log", false),
    ("log.1", false),
    ("state/tried", false),
];

/// Where a link leads.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Leads {
    Outside,
    Nowhere,
    Inside,
}

/// Everything below a directory. No link is followed.
fn all(dir: &str) -> BTreeMap<PathBuf, Vec<u8>> {
    let mut files = BTreeMap::new();
    collect(Path::new(dir), Path::new("/nothing/left/out"), &mut files);
    files
}

/// A repository with a store in which one name is a link, and the path of that link. What was there is where the link
/// leads, so that everything would work through it.
fn linked(name: &str, is_directory: bool, leads: Leads) -> (TempDir, String, String) {
    let (dir, code) = with_repository();
    host(&code).ensure_store().unwrap();
    let register = format!("{code}/.git/register");
    fs::create_dir_all(format!("{register}/state/captured")).unwrap();
    fs::create_dir_all(format!("{register}/events/failed")).unwrap();
    fs::create_dir_all(format!("{register}/signing")).unwrap();
    let link = format!("{register}/{name}");
    let link = link.trim_end_matches('/').to_string();
    let target = match leads {
        Leads::Outside => dir.at("outside/target"),
        Leads::Nowhere => dir.at("outside/none"),
        Leads::Inside => format!("{code}/.git/elsewhere"),
    };
    fs::create_dir(dir.at("outside")).unwrap();
    fs::write(dir.at("outside/beside"), "theirs").unwrap();
    if leads == Leads::Nowhere {
        let _ = fs::remove_dir_all(&link);
    } else if is_directory {
        fs::rename(&link, &target).unwrap();
    } else {
        fs::write(&target, "theirs").unwrap();
    }
    symlink(&target, &link).unwrap();
    (dir, code, link)
}

/// A call that changes something.
type Change = fn(&mut RealHost, &str) -> Result<(), HostError>;

const CHANGES: [(&str, Change); 10] = [
    ("ensure_store", |host, _| host.ensure_store().map(drop)),
    ("git", |host, _| {
        let write = ["hash-object", "-w", "--stdin"];
        host.git(Repo::Store, &write, b"text").map(drop)
    }),
    ("write", |host, register| {
        host.write_file_atomic(&format!("{register}/state/captured/x"), b"x")
    }),
    ("create", |host, register| {
        let event = host.create_unsynced(&format!("{register}/events/x"), b"x");
        event.map(drop)
    }),
    ("set_mode", |host, register| {
        let changed = host.set_mode(&format!("{register}/log"), b"x\n", 0o600);
        changed.map(drop)
    }),
    ("append", |host, register| {
        host.append(&format!("{register}/log"), b"x\n")
    }),
    ("rename", |host, register| {
        host.rename(&format!("{register}/log"), &format!("{register}/log.1"))
    }),
    ("remove", |host, register| {
        host.remove_file(&format!("{register}/log"))
    }),
    ("remove_dir", |host, register| {
        host.remove_dir(&format!("{register}/events/failed"))
    }),
    ("try_lock", |host, register| {
        host.try_lock(&format!("{register}/lock")).map(drop)
    }),
];

// REQ-STORE-001, REQ-STORE-004: whoever forgets to look first is stopped by the host, whatever the link leads to.
#[test]
fn no_change_goes_through_a_link_in_the_register() {
    for (name, is_directory) in NAMES {
        for leads in [Leads::Outside, Leads::Nowhere, Leads::Inside] {
            let (dir, code, link) = linked(name, is_directory, leads);
            let mut host = host(&code);
            let layout = host.discover().unwrap();
            let before = all(dir.path().to_str().unwrap());
            let found = host.link_in_register(&layout);
            assert_eq!(found, Ok(Some(link.clone())), "{leads:?}");
            for (what, change) in CHANGES {
                let refused = Err(HostError::Io {
                    operation: "write through the symbolic link",
                    path: link.clone(),
                    kind: ErrorKind::Unsupported,
                    code: None,
                });
                let done = change(&mut host, &layout.register());
                assert_eq!(done, refused, "{what}, {link}, {leads:?}");
            }
            let after = all(dir.path().to_str().unwrap());
            assert_eq!(after, before, "{link}, {leads:?}");
        }
    }
}

// REQ-STORE-001: a register without a link, whole or in part, has none, and a link elsewhere is nobody's business here.
#[test]
fn a_register_without_a_link_is_used() {
    let (dir, code) = with_repository();
    let mut host = host(&code);
    let layout = host.discover().unwrap();
    assert_eq!(host.link_in_register(&layout), Ok(None));
    symlink(dir.at("none"), format!("{code}/.git/other")).unwrap();
    for (what, change) in CHANGES {
        assert_eq!(change(&mut host, &layout.register()), Ok(()), "{what}");
        assert_eq!(host.link_in_register(&layout), Ok(None), "{what}");
    }
    // A name that only starts like that of the register is not in it.
    symlink(dir.at("elsewhere"), format!("{code}/.git/register.x")).unwrap();
    let path = format!("{code}/.git/registers");
    fs::remove_dir_all(layout.register()).unwrap();
    symlink(dir.at("none"), layout.register()).unwrap();
    assert_eq!(host.write_file_atomic(&path, b"x"), Ok(()));
}

// REQ-STORE-001, REQ-NFR-004: a hook looks at the register's own names and lists nothing, so what lies in `state`, which it
// does not change, is left to the commands.
#[test]
fn a_hook_writes_through_no_link_either() {
    for (name, is_directory) in NAMES {
        let (_dir, code, link) = linked(name, is_directory, Leads::Outside);
        let mut host = host(&code);
        let layout = host.discover_for_hook(None, false).unwrap().layout;
        let found = host.link_among_own_names(&layout).unwrap();
        let event = format!("{}/events/x", layout.register());
        let created = host.create_unsynced(&event, b"x");
        if name.starts_with("state/") {
            assert_eq!((found, created), (None, Ok(true)), "{name}");
        } else {
            assert_eq!((found, created.is_err()), (Some(link), true), "{name}");
        }
    }
}
