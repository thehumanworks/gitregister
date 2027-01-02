//! Refs in the store that gitregister did not make (DECISIONS D101): what they lead to is never deleted, and what `repair` says of them
//! works when it is followed word by word.

use std::path::Path;

use super::*;

const IN_THE_WAY: &str = "refs/register/sessions/cd";
const STRANGE: &str = "refs/register/tmp/newer-version";
const MINE: &str = "refs/heads/mine";

const BOTH: [&[&str]; 2] = [&["repair"], &["repair", "--nothing-running"]];

/// What `repair` says of a store that a pack or a file was moved out of.
const MOVED_OUT: &str = "; if a pack or a file was moved out of this store, copy it back while no other gitregister or Git command is at work in it, and run 'gitregister repair' again, because it can have what cannot be read; or ";

const PACK_FIRST: &str = "; see first what is said about the pack that has no index";
const INDEX_FIRST: &str = "; see first what is said about the damaged index of a pack";
const COPY: &str = "refs/register/remotes/origin/ledger";

/// A commit with something of its own, that no ref leads to. Gives the commit, its tree and its blob.
fn own_work(store: &str) -> [String; 3] {
    let commit = plant::commit(store, &[file("only/here", "text of nobody else\n")]);
    let id = |of: &str| {
        let of = format!("{}{of}", commit.as_str());
        git(store, &["rev-parse", &of]).trim().to_string()
    };
    [id(""), id("^{tree}"), id(":only/here")]
}

fn all_of(store: &str, commit: &str) -> Vec<String> {
    let args = ["rev-list", "--objects", "--no-object-names", commit];
    git(store, &args).lines().map(str::to_string).collect()
}

/// Moves these objects into a pack that has no index, and gives its path.
fn into_unindexed_pack(store: &str, objects: &[String]) -> String {
    let pack = into_pack(store, objects);
    for end in ["idx", "rev"] {
        let _ = fs::remove_file(Path::new(&pack).with_extension(end));
    }
    pack
}

/// Moves these objects into a pack of their own, and gives its path.
fn into_pack(store: &str, objects: &[String]) -> String {
    let start = format!("{store}/objects/pack/pack");
    let input = objects.join("\n") + "\n";
    let name = git_with(store, &["pack-objects", "-q", &start], input.as_bytes());
    for id in objects {
        fs::remove_file(file_of(store, id)).unwrap();
    }
    format!("{start}-{}.pack", name.trim())
}

/// Runs a command with this Git, which finds no memory for an index when it is `short`.
fn run_with(planted: &Planted, program: &Path, is_short: bool, arguments: &[&str]) -> Ran {
    let mut machine = Disturbed::on(Counted::new(&planted.fixture, program).host());
    let refusal = register_host::Output {
        status: 128,
        stdout: Vec::new(),
        stderr: b"fatal: Out of memory, malloc failed\n".to_vec(),
    };
    machine.answers = is_short.then_some(("index-pack", refusal));
    run_on(arguments, &mut machine)
}

/// The line about a ref.
#[track_caller]
fn line_of<'a>(ran: &'a Ran, name: &str) -> &'a str {
    let lines = remains(ran);
    let line = lines.iter().find(|line| line.starts_with(name));
    line.unwrap_or_else(|| panic!("{name}: {}", ran.out))
}

/// Every ref with what it holds, and what the `HEAD` is.
fn refs_of(store: &str) -> (Vec<u8>, Vec<u8>) {
    let listed = std::process::Command::new("git")
        .envs([crate::support::ceiling()])
        .args(["for-each-ref", "--format=%(refname) %(objectname)"])
        .current_dir(store)
        .output();
    let head = fs::read(format!("{store}/HEAD")).unwrap();
    (listed.unwrap().stdout, head)
}

/// Where what only a ref of others leads to is, when a program comes.
#[derive(Debug, Clone, Copy)]
enum Place {
    RefusedPack,
    /// Older than the two weeks for which Git keeps what nothing reaches.
    OldPack,
    OldFiles,
}

fn make_old(path: &str) {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(0o644)).unwrap();
    let old = SystemTime::now() - Duration::from_secs(15 * 24 * 3_600);
    let opened = fs::File::options().write(true).open(path).unwrap();
    opened.set_modified(old).unwrap();
}

/// Whether the store has the object, or the pack that Git refuses has it.
fn has(planted: &Planted, pack: Option<&str>, id: &str) -> bool {
    let read = std::process::Command::new("git")
        .envs([crate::support::ceiling()])
        .args([
            &format!("--git-dir={}", planted.store),
            "cat-file",
            "-e",
            id,
        ])
        .status();
    if read.unwrap().success() {
        return true;
    }
    let Some(pack) = pack.filter(|pack| fs::exists(pack).unwrap()) else {
        return false;
    };
    let other = planted.fixture.dir.at("refused.git");
    let _ = fs::remove_dir_all(&other);
    git("/", &["init", "-q", "--bare", &other]);
    git_with(&other, &["unpack-objects", "-q"], &fs::read(pack).unwrap());
    fs::exists(file_of(&other, id)).unwrap()
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D101: whatever ref somebody made in the store, no command of gitregister takes it away, nor
// what it leads to: not `repair`, on the word of a person either, and not the removal of a session.
// model: Store.WhatOthersNamedIsNeverDeleted
#[test]
fn what_a_ref_of_others_leads_to_is_never_deleted() {
    let worlds = [IN_THE_WAY, STRANGE, MINE].into_iter().flat_map(|name| {
        let places = [Place::RefusedPack, Place::OldPack, Place::OldFiles];
        places.map(|place| (name, place))
    });
    for program in gits() {
        for (name, place) in worlds.clone() {
            for has_locks in [true, false] {
                let what = format!("{name} {place:?} {has_locks}");
                let planted = Planted::new("sha1");
                let store = &planted.store;
                let [commit, ..] = own_work(store);
                let objects = all_of(store, &commit);
                plant::point(store, name, &commit);
                let pack = match place {
                    Place::RefusedPack => Some(into_unindexed_pack(store, &objects)),
                    Place::OldPack => {
                        make_old(&into_pack(store, &objects));
                        None
                    }
                    Place::OldFiles => {
                        objects.iter().for_each(|id| make_old(&file_of(store, id)));
                        None
                    }
                };
                let of_others = |store: &str| {
                    let (refs, head) = refs_of(store);
                    let lines = refs.split(|byte| *byte == b'\n');
                    let end = format!("{name} {commit}");
                    let own: Vec<Vec<u8>> = lines
                        .filter(|line| *line == end.as_bytes())
                        .map(<[u8]>::to_vec)
                        .collect();
                    (own, head)
                };
                let before = of_others(store);
                assert_eq!(before.0.len(), 1);
                let key = session(1);
                let person = &["repair", "--nothing-running"][..];
                let purge = &["purge", key.as_str()][..];
                for arguments in [&["repair"], person, person, purge, person] {
                    let mut machine =
                        Disturbed::on(Counted::new(&planted.fixture, &program).host());
                    machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
                    machine.without_locks = !has_locks;
                    let refusal = register_host::Output {
                        status: 128,
                        stdout: Vec::new(),
                        stderr: b"fatal: Out of memory, malloc failed\n".to_vec(),
                    };
                    machine.answers = pack.is_some().then_some(("index-pack", refusal));
                    let ran = run_on(arguments, &mut machine);
                    assert_eq!(
                        of_others(store),
                        before,
                        "{what} {arguments:?}: {}",
                        ran.out
                    );
                    for id in &objects {
                        assert!(
                            has(&planted, pack.as_deref(), id),
                            "{what} {arguments:?} {id}: {}{}",
                            ran.out,
                            ran.err
                        );
                    }
                }
            }
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D101: whatever somebody made that Git takes for a ref, or only warns about, stays as it is with
// every command that writes to the store.
// model: Store.ARefOfOthersIsLeftToThem
#[test]
fn a_ref_of_others_is_left_to_them() {
    let planted = Planted::new("sha1");
    let fixture = &planted.fixture;
    let (register, start) = (fixture.register(), fixture.dir.at("start"));
    copy(&register, &start);
    let transcript = fixture.place("p/s.jsonl", CLAUDE);
    let key = session(1);
    let zeros = format!("{}\n", "0".repeat(40));
    for (name, content) in [
        (IN_THE_WAY, None),
        (STRANGE, None),
        (MINE, None),
        (IN_THE_WAY, Some("")),
        (STRANGE, Some("garbage")),
        (MINE, Some(&zeros[..])),
        ("refs/heads/a b", Some("x")),
        (IN_THE_WAY, Some("ref: refs/heads/nowhere\n")),
    ] {
        for program in gits() {
            copy(&start, &register);
            let store = &planted.store;
            let place = format!("{store}/{name}");
            match content {
                Some(content) => write(&place, content.as_bytes()),
                None => plant::point(store, name, &own_work(store)[0]),
            }
            // A ref with an ID goes on in `packed-refs`.
            let now = || match content {
                Some(_) => fs::read(&place).unwrap(),
                None => git(store, &["rev-parse", "--verify", name]).into_bytes(),
            };
            let before = now();
            for arguments in [
                &["repair"][..],
                &["repair", "--nothing-running"],
                &["import", &transcript],
                &["link", "HEAD", key.as_str()],
                &["purge", key.as_str()],
                &["repair", "--nothing-running"],
            ] {
                let ran = run_with(&planted, &program, false, arguments);
                assert_eq!(
                    now(),
                    before,
                    "{name} {content:?} {arguments:?}: {}",
                    ran.out
                );
            }
        }
    }
}

// REQ-INST-006, DECISIONS D101: Git allows a lot in the name of a ref. The command goes into a shell as it is printed, deletes that ref
// alone, and only while it holds what it held.
#[test]
fn the_command_for_a_ref_works_as_it_is_printed() {
    let odd: [&[u8]; 6] = [
        b"$(id>pwned)",
        b"a;id>pwned;b",
        b"`id>pwned`",
        b"it's",
        b"a\xff\xfe1",
        "\u{202e}\u{e9}".as_bytes(),
    ];
    let own = session_ref(crate::import::key().id().as_str()).unwrap();
    for odd in odd {
        let planted = Planted::new("sha1");
        let store = &planted.store;
        let blob = plant::object(store, "blob", b"x");
        let other = plant::object(store, "blob", b"y");
        let before = refs_of(store);
        let name = [own.as_bytes(), b"/", odd].concat();
        plant::point_packed(store, &name, &blob);
        let with_it = refs_of(store);
        assert_ne!(with_it, before);

        // What a person hears first who only wants to record something.
        planted.fixture.put(EXAMPLE);
        let import = ["import", &planted.fixture.transcript()];
        let ran = planted.fixture.run(&import);
        assert_eq!(ran.status, 2, "{}", ran.out);
        assert!(ran.err.contains("Run 'gitregister repair'"), "{}", ran.err);

        let ran = planted.fixture.run(&["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let [line] = remains(&ran)[..] else {
            panic!("{}", ran.out)
        };
        // Nothing that a terminal obeys reaches it, wherever the name stands.
        assert!(ran.out.is_ascii(), "{line}");
        let shown = format!(
            "refs/register/sessions/{}/",
            own.rsplit_once("sessions/").unwrap().1
        );
        assert!(line.contains(&shown), "{line}");
        let command = command_for_ref(line).to_string();
        let place = planted.fixture.dir.at("shell");
        fs::create_dir_all(&place).unwrap();
        let run = |command: &str| {
            let shell = std::process::Command::new("/bin/sh")
                .envs([crate::support::ceiling()])
                .args(["-c", command])
                .current_dir(&place)
                .output()
                .unwrap();
            assert_eq!(fs::read_dir(&place).unwrap().count(), 0, "{command}");
            shell.status.success()
        };
        // Somebody moved it since.
        let packed = format!("{store}/packed-refs");
        let was = fs::read(&packed).unwrap();
        let moved: Vec<u8> = was
            .split_inclusive(|byte| *byte == b'\n')
            .map(|line| match line.starts_with(blob.as_bytes()) {
                true => [other.as_bytes(), &line[blob.len()..]].concat(),
                false => line.to_vec(),
            })
            .collect::<Vec<_>>()
            .concat();
        fs::write(&packed, &moved).unwrap();
        let there = refs_of(store);
        assert!(!run(&command), "{command}");
        assert_eq!(refs_of(store), there);
        fs::write(&packed, &was).unwrap();
        assert_eq!(refs_of(store), with_it);

        // How to keep it.
        let (_, keeps) = line.split_once("run first: ").unwrap();
        let keeps = keeps
            .strip_suffix(')')
            .unwrap()
            .replace("<file>", "../kept");
        // A blob goes into no bundle, and nothing else of the line is wrong.
        run(&keeps);

        if !can_be_a_file(&planted, odd) {
            assert!(!run(&command), "{command}");
            assert_eq!(refs_of(store), with_it);
            continue;
        }
        assert!(run(&command), "{command}");
        assert_eq!(refs_of(store), before);
        let ran = planted.fixture.run(&import);
        assert_eq!(ran.status, 0, "{}", ran.err);
        repairs(&planted.fixture, &["repair"]);
    }
}

// REQ-INST-006, DECISIONS D101: the command that keeps what a ref leads to, before the one that deletes it.
#[test]
fn what_a_ref_leads_to_can_be_kept_in_a_file() {
    let planted = Planted::new("sha1");
    let [commit, _, blob] = own_work(&planted.store);
    plant::point(&planted.store, IN_THE_WAY, &commit);
    let ran = planted.fixture.run(&["repair"]);
    let line = line_of(&ran, IN_THE_WAY);
    let (_, keeps) = line.split_once("run first: ").unwrap();
    let kept = planted.fixture.dir.at("kept");
    assert!(in_a_shell(
        &keeps.strip_suffix(')').unwrap().replace("<file>", &kept)
    ));
    assert!(in_a_shell(command_for_ref(line)));
    let other = planted.fixture.dir.at("other.git");
    git("/", &["init", "-q", "--bare", &other]);
    git(
        &other,
        &["fetch", "-q", &kept, &format!("{IN_THE_WAY}:refs/heads/x")],
    );
    assert_eq!(
        git(&other, &["cat-file", "blob", &blob]),
        "text of nobody else\n"
    );
}

/// Whether a file here can have this name. Git deletes no ref whose name cannot be that of its lock file, and the file system of
/// macOS takes only UTF-8.
fn can_be_a_file(planted: &Planted, name: &[u8]) -> bool {
    use std::os::unix::ffi::OsStrExt;

    let name = name.rsplit(|byte| *byte == b'/').next().unwrap();
    let path = Path::new(&planted.fixture.dir.at("")).join(std::ffi::OsStr::from_bytes(name));
    fs::write(&path, b"").is_ok_and(|()| fs::remove_file(&path).is_ok())
}

/// Does what the line about a ref says, as far as it gives a command or a file.
fn follow(planted: &Planted, line: &str) {
    if let Some((_, rest)) = line.split_once(", move the file '") {
        let (path, _) = rest.split_once("' out of it and keep it").unwrap();
        fs::rename(path, planted.fixture.dir.at("moved")).unwrap();
    } else {
        let (_, rest) = line.split_once(" with: ").unwrap();
        let command = rest.split("; what ").next().unwrap();
        assert!(in_a_shell(command), "{command}");
    }
}

// REQ-INST-006, DECISIONS D101: beside a ref that Git cannot walk no `git gc` gets through, wherever the ref is and whoever made it. It
// is named each time, also when there is nothing to pack, and what is said of it helps.
// model: Store.NoLeftoverStays, Store.RepairSaysInOrderOnlyWhenItIs
#[test]
fn a_ref_that_git_cannot_walk_is_named_wherever_it_is() {
    for program in gits() {
        for name in [MINE, STRANGE, IN_THE_WAY, COPY, "HEAD"] {
            for lost in ["commit", "tree", "blob", "", "garbage"] {
                let has_no_id = ["", "garbage"].contains(&lost);
                if name == "HEAD" && has_no_id {
                    // To Git that is no repository.
                    continue;
                }
                let planted = Planted::new("sha1");
                let store = &planted.store;
                is_whole_after_one(&planted, &program, "before");
                let [commit, tree, blob] = own_work(store);
                let place = format!("{store}/{name}");
                if has_no_id {
                    write(&place, lost.as_bytes());
                } else {
                    write(&place, format!("{commit}\n").as_bytes());
                    let id = [("commit", &commit), ("tree", &tree), ("blob", &blob)];
                    let id = id.into_iter().find(|(kind, _)| *kind == lost).unwrap().1;
                    fs::remove_file(file_of(store, id)).unwrap();
                }
                let held = fs::read(&place).unwrap();
                let mut line = String::new();
                for arguments in BOTH {
                    let (ran, commands) = with_git(&planted, &program, arguments);
                    assert_eq!(ran.status, 2, "{name} {lost}: {}", ran.out);
                    let [only] = remains(&ran)[..] else {
                        panic!("{name} {lost}: {}", ran.out)
                    };
                    line = only.to_string();
                    let its = match name {
                        IN_THE_WAY => format!(
                            "{name} is in the way of a ref of the register, which Git cannot write, and it"
                        ),
                        "HEAD" => "the HEAD of the store".into(),
                        _ => name.to_string(),
                    };
                    let start = match has_no_id {
                        true => {
                            format!("{its} holds no object ID, so nobody can say what it led to, ")
                        }
                        false => {
                            format!("{its} leads to an object that is missing or damaged, so ")
                        }
                    };
                    assert!(line.starts_with(&start), "{line}");
                    let is_of_others = !["HEAD", COPY].contains(&name);
                    let stays = "; gitregister does not remove it; ";
                    assert_eq!(line.contains(stays), is_of_others, "{line}");
                    let again = "; as long as the remote has it, the next command that needs it fetches it again";
                    assert_eq!(line.ends_with(again), name == COPY, "{line}");
                    assert!(line.contains("no `git gc` gets through"), "{line}");
                    assert_eq!(line.contains(MOVED_OUT), !has_no_id, "{line}");
                    assert!(!line.contains("bundle"), "{line}");
                    assert!(!commands.iter().any(|command| command.contains(" gc ")));
                    // Nothing is said to do no harm that stops Git.
                    assert_eq!(says(&ran, "leftovers"), "none to remove");
                    assert_eq!(says(&ran, "sessions"), "all valid");
                    assert_eq!(fs::read(&place).unwrap(), held);
                }
                // `doctor` has the same ref.
                let machine = Counted::new(&planted.fixture, &program).host();
                let doctor = run_on(&["doctor"], machine);
                let (result, found, fix) = crate::doctor::check(&doctor, "leftovers");
                let expected = match (name, has_no_id) {
                    (IN_THE_WAY, _) => {
                        format!("the ref {name} is in the way of one of the register")
                    }
                    (_, true) => format!("the ref {name} holds no object ID, so no `git gc`"),
                    ("HEAD", _) => {
                        "the HEAD of the store leads to an object that is missing".into()
                    }
                    _ => {
                        format!("the ref {name} leads to an object that is missing or damaged, so")
                    }
                };
                assert!(result == "fail" && found.starts_with(&expected), "{found}");
                assert_eq!(fix.as_deref(), Some("gitregister repair"));
                follow(&planted, &line);
                let ran = is_whole_after_one(&planted, &program, &line);
                assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
            }
        }
    }
}

// REQ-INST-006, DECISIONS D101: a ref of zeros, and names that Git takes for none, in the file that has many refs and in one of their own.
// One that a killed writer of ours left empty goes by itself.
#[test]
fn a_ref_that_git_only_warns_about_goes_as_it_is_said() {
    let zeros = "0".repeat(40);
    for program in gits() {
        for (name, id, is_packed) in [
            (&b"refs/heads/zeros"[..], Some(&*zeros), true),
            (b"refs/heads/zeros", Some(&zeros), false),
            (b"refs/heads/a..b", None, true),
            (b"refs/heads/a..b", None, false),
            (b"refs/heads/a b", None, false),
            (b"refs/heads/a..\xff", None, true),
        ] {
            let planted = Planted::new("sha1");
            let id = id.unwrap_or(planted.head.as_str());
            let shown = String::from_utf8_lossy(name);
            match is_packed {
                true => plant::point_packed(&planted.store, name, id),
                false => write(&format!("{}/{shown}", planted.store), id.as_bytes()),
            }
            let (ran, _) = with_git(&planted, &program, &["repair"]);
            assert_eq!(ran.status, 2, "{shown}: {}", ran.out);
            let [line] = remains(&ran)[..] else {
                panic!("{shown}: {}", ran.out)
            };
            let start = shown.trim_end_matches('\u{fffd}');
            assert!(line.contains(start), "{line}");
            let is_name = shown.ends_with("zeros");
            assert_eq!(line.contains("does not take for a ref"), !is_name, "{line}");
            assert_eq!(line.contains(", move the file "), !is_packed, "{line}");
            if !can_be_a_file(&planted, name) {
                let refs = refs_of(&planted.store);
                assert!(!in_a_shell(command_for_ref(line)), "{line}");
                assert_eq!(refs_of(&planted.store), refs);
                continue;
            }
            follow(&planted, line);
            is_whole_after_one(&planted, &program, &shown);
        }
        let planted = Planted::new("sha1");
        let ours = "refs/register/tmp/1766430000000000000-2-3/ledger";
        write(&format!("{}/{ours}", planted.store), b"");
        let ran = is_whole_after_one(&planted, &program, ours);
        assert_eq!(says(&ran, "leftovers"), "removed 1 temporary ref");
    }
}

// REQ-INST-006, DECISIONS D101: a symbolic ref that leads nowhere holds no ID. Git passes over it, and it is still in the way.
#[test]
fn a_symbolic_ref_that_leads_nowhere_matters_only_in_the_way() {
    let planted = Planted::new("sha1");
    let point = |name: &str| {
        git(
            &planted.store,
            &["symbolic-ref", name, "refs/heads/nowhere"],
        )
    };
    point(MINE);
    repairs(&planted.fixture, &["repair"]);
    point(IN_THE_WAY);
    let ran = planted.fixture.run(&["repair"]);
    let line = line_of(&ran, IN_THE_WAY);
    assert_eq!(ran.status, 2);
    let command = command_for_ref(line);
    assert!(command.ends_with(&format!(" -d '{IN_THE_WAY}'")), "{line}");
    // There is nothing to keep, and nothing that goes with it.
    assert!(line.ends_with(command), "{line}");
    assert!(in_a_shell(command));
    repairs(&planted.fixture, &["repair"]);
    assert!(fs::exists(format!("{}/{MINE}", planted.store)).unwrap());
}

// REQ-INST-006, DECISIONS D101 and D96 point 8: a damaged file can still have what the ref leads to. That
// comes first, and no command is given for the ref. A ref that is only in the way beside it has its command.
// model: Store.WhatOthersNamedIsNeverDeleted
#[test]
fn beside_a_damaged_file_no_ref_of_others_is_to_be_deleted() {
    for program in gits() {
        for name in [MINE, STRANGE, IN_THE_WAY, "HEAD"] {
            for way in [Harm::Half, Harm::Other] {
                let planted = Planted::new("sha1");
                let store = &planted.store;
                let [commit, _, blob] = own_work(store);
                write(&format!("{store}/{name}"), format!("{commit}\n").as_bytes());
                let file = file_of(store, &blob);
                let whole = fs::read(&file).unwrap();
                harm(&file, way);
                for arguments in BOTH {
                    let (ran, _) = with_git(&planted, &program, arguments);
                    assert_eq!(ran.status, 2, "{}", ran.out);
                    let start = match name {
                        "HEAD" => "the HEAD of the store leads to",
                        name => name,
                    };
                    let line = line_of(&ran, start);
                    // Both halves of what is wrong with that one.
                    let halves = " which Git cannot write, and it leads to an object";
                    assert_eq!(line.contains(halves), name == IN_THE_WAY, "{line}");
                    let first = "; see first what is said about the damaged file";
                    assert!(line.ends_with(first), "{way:?} {line}");
                    for word in ["update-ref", "symbolic-ref"] {
                        assert!(!ran.out.contains(word), "{way:?} {}", ran.out);
                    }
                    let path = format!("{file:?}");
                    let damaged = format!("move {path} out of the store, keep it");
                    assert_eq!(ran.out.matches(&damaged).count(), 1, "{}", ran.out);
                }
                // Moved out, it is as lost as anything else. Put back whole, all is good.
                fs::rename(&file, planted.fixture.dir.at("moved")).unwrap();
                let (ran, _) = with_git(&planted, &program, &["repair"]);
                assert_eq!(ran.status, 2);
                assert!(ran.out.contains(MOVED_OUT), "{}", ran.out);
                put(&file, &whole);
                let (ran, _) = with_git(&planted, &program, &["repair"]);
                let status = 2 * u8::from(name == IN_THE_WAY);
                assert_eq!(ran.status, status, "{name}: {}", ran.out);
            }
        }
    }
}

/// Puts other bytes into a file that Git lets nobody write, and gives those that were there.
fn change(path: &str, how: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let whole = fs::read(path).unwrap();
    let mut bytes = whole.clone();
    how(&mut bytes);
    assert_ne!(bytes, whole);
    put(path, &bytes);
    whole
}

/// Damages the copy of an object in a pack that has its index, and gives the bytes of the pack.
fn harm_copy(store: &str, pack: &str, id: &str) -> Vec<u8> {
    let index = pack.replace(".pack", ".idx");
    let listed = git(store, &["verify-pack", "-v", &index]);
    let line = listed.lines().find(|line| line.starts_with(id)).unwrap();
    let at: usize = line.split_whitespace().nth(4).unwrap().parse().unwrap();
    change(pack, |bytes| {
        bytes[at + 5..at + 9]
            .iter_mut()
            .for_each(|byte| *byte ^= 0xff);
    })
}

// REQ-INST-003, DECISIONS D101 and D96 point 7: the file of an object is damaged and a pack has it whole. A `git gc` gets through there, so the
// ref that leads to it is no disorder, not for `doctor` either.
#[test]
fn a_ref_whose_damaged_object_is_whole_in_a_pack_is_no_disorder() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let store = &planted.store;
        let [commit, _, blob] = own_work(store);
        plant::point(store, MINE, &commit);
        let file = file_of(store, &blob);
        let whole = fs::read(&file).unwrap();
        into_pack(store, &all_of(store, &commit));
        write(&file, &whole);
        harm(&file, Harm::Half);
        let doctor = || {
            let machine = Counted::new(&planted.fixture, &program).host();
            crate::doctor::check(&run_on(&["doctor"], machine), "leftovers")
        };
        assert_eq!(doctor().0, "ok", "{:?}", doctor());
        is_whole_after_one(&planted, &program, MINE);
        assert_eq!(doctor(), ("ok".into(), "none".into(), None));
    }
}

// REQ-INST-006, REQ-PRIV-002, DECISIONS D101 point 4: the only copy is damaged in a pack that has its index. Nothing in the store can still
// have it whole, so what is said of the pack comes first, and then the command. With it a purge ends, and with a whole copy of the pack
// everything is there again.
// model: Store.NoLeftoverStays
#[test]
fn a_ref_whose_only_copy_is_damaged_in_a_pack_has_its_command() {
    for program in gits() {
        for name in [MINE, IN_THE_WAY] {
            for deletes in [true, false] {
                let planted = Planted::new("sha1");
                let store = &planted.store;
                let [commit, _, blob] = own_work(store);
                plant::point(store, name, &commit);
                let objects = all_of(store, &commit);
                let pack = into_pack(store, &objects);
                let whole = harm_copy(store, &pack, &blob);
                let mut line = String::new();
                for arguments in BOTH {
                    let (ran, _) = with_git(&planted, &program, arguments);
                    assert_eq!(ran.status, 2, "{}", ran.out);
                    line = line_of(&ran, name).to_string();
                    let of_pack = line_of(&ran, &format!("the pack {pack:?} is damaged: "));
                    assert!(of_pack.contains(
                        "; keep that pack, and delete no ref of a session because of it: "
                    ));
                    assert!(of_pack.contains("from a backup of the store"), "{of_pack}");
                    // The one sentence is about sessions, and this about the ref.
                    let first = format!(
                        "; see first what is said about the damaged pack{MOVED_OUT}delete the ref with: "
                    );
                    assert!(line.contains(&first), "{line}");
                    assert!(line.contains(&format!(" -d '{name}' {commit}; ")), "{line}");
                }
                let key = session(1);
                let purge = ["purge", key.as_str()];
                if !deletes {
                    put(&pack, &whole);
                    let (ran, _) = with_git(&planted, &program, &["repair"]);
                    assert_eq!(ran.status, 2 * u8::from(name == IN_THE_WAY), "{}", ran.out);
                    for id in &objects {
                        assert!(has(&planted, None, id), "{id}");
                    }
                    continue;
                }
                let (ran, _) = with_git(&planted, &program, &purge);
                assert_eq!(ran.status, 2, "{}", ran.out);
                assert!(in_a_shell(command_for_ref(&line)), "{line}");
                let (ran, _) = with_git(&planted, &program, &purge);
                assert_eq!(ran.status, 0, "{}{}", ran.out, ran.err);
                is_whole_after_one(&planted, &program, name);
            }
        }
    }
}

// REQ-INST-006, DECISIONS D101 point 4: Git cannot read the index of the pack that the ref leads into, or finds the wrong place in it. The
// pack can be whole, so there is no command until the index is out of the way and made anew. The same while nobody knows which of the
// two is damaged.
// model: Store.WhatOthersNamedIsNeverDeleted
#[test]
fn beside_an_index_that_git_cannot_read_no_ref_of_others_is_to_be_deleted() {
    for program in gits() {
        for harm in ["cut", "without its end", "a wrong place", "not known"] {
            let planted = Planted::new("sha1");
            let store = &planted.store;
            let [commit, _, blob] = own_work(store);
            plant::point(store, MINE, &commit);
            let objects = all_of(store, &commit);
            let pack = into_pack(store, &objects);
            let index = pack.replace(".pack", ".idx");
            match harm {
                "cut" => drop(change(&index, |bytes| bytes.truncate(100))),
                "without its end" => drop(change(&index, |bytes| bytes.truncate(bytes.len() - 40))),
                // The places are the last thing before two sums of 20 bytes.
                "a wrong place" => drop(change(&index, |bytes| {
                    let from = bytes.len() - 40 - 4 * objects.len();
                    bytes[from..from + 4 * objects.len()].fill(0);
                })),
                _ => drop(harm_copy(store, &pack, &blob)),
            }
            // One that is in the way and whole has nothing to do with it.
            let other = plant::object(store, "blob", b"other");
            plant::point(store, IN_THE_WAY, &other);
            for arguments in BOTH {
                let ran = run_with(&planted, &program, harm == "not known", arguments);
                assert_eq!(ran.status, 2, "{}", ran.out);
                let line = line_of(&ran, MINE);
                assert!(line.starts_with(&format!("{MINE} leads to an object")));
                assert!(line.ends_with(INDEX_FIRST), "{harm}: {line}");
                let says = match harm {
                    "not known" => format!(
                        "it was not found out whether {index:?}, the index of a pack, or the pack is damaged (Git ended with: Out of memory, malloc failed), and "
                    ),
                    _ => format!("{index:?}, the index of a pack, is damaged: "),
                };
                let of_index = line_of(&ran, &says);
                assert!(
                    of_index.contains("; delete no ref because of it; "),
                    "{of_index}"
                );
                assert!(of_index.contains(&format!(
                    "move {index:?} out of the store, keep it, and run"
                )));
                let is_undone =
                    of_index.ends_with("; when it cannot make one, copy that index back");
                assert_eq!(is_undone, harm == "not known", "{of_index}");
                assert!(command_for_ref(line_of(&ran, IN_THE_WAY)).ends_with(&other));
                assert_eq!(ran.out.matches("update-ref").count(), 1, "{}", ran.out);
            }
            fs::rename(&index, planted.fixture.dir.at("moved")).unwrap();
            git(store, &["update-ref", "-d", IN_THE_WAY]);
            if harm == "not known" {
                // Then Git refuses the pack, and that is said as of any other.
                let (ran, _) = with_git(&planted, &program, &["repair"]);
                assert!(line_of(&ran, MINE).ends_with(PACK_FIRST), "{}", ran.out);
                continue;
            }
            is_whole_after_one(&planted, &program, harm);
            for id in &objects {
                assert!(has(&planted, None, id), "{id}");
            }
        }
    }
}

// REQ-INST-006, DECISIONS D101 point 4: a look that failed is no "none". A ref of others leads into a pack that Git refuses, into one whose
// index is damaged, or to a damaged file, and one call after the other of `repair` fails. Nobody hears a command for that ref.
// model: Store.WhatOthersNamedIsNeverDeleted
#[test]
fn a_look_that_failed_gives_no_command() {
    for (name, place) in [
        (MINE, "refused"),
        (IN_THE_WAY, "refused"),
        (MINE, "index"),
        (MINE, "file"),
    ] {
        let planted = Planted::new("sha1");
        let store = &planted.store;
        let [commit, _, blob] = own_work(store);
        plant::point(store, name, &commit);
        match place {
            "refused" => drop(into_unindexed_pack(store, &all_of(store, &commit))),
            "index" => {
                let pack = into_pack(store, &all_of(store, &commit));
                let index = pack.replace(".pack", ".idx");
                change(&index, |bytes| bytes.truncate(bytes.len() - 40));
            }
            _ => drop(harm(&file_of(store, &blob), Harm::Half)),
        }
        let (register, start) = (planted.fixture.register(), planted.fixture.dir.at("start"));
        copy(&register, &start);
        let run = |fault: Option<usize>| {
            copy(&start, &register);
            let mut machine = Disturbed::new(&planted.fixture.code);
            let refusal = register_host::Output {
                status: 128,
                stdout: Vec::new(),
                stderr: b"fatal: Out of memory, malloc failed\n".to_vec(),
            };
            machine.answers = (place == "refused").then_some(("index-pack", refusal));
            machine.fault = fault.map(|at| (at, Fault::Fails));
            let ran = run_on(&["repair"], &mut machine);
            (ran, machine.calls)
        };
        let (ran, calls) = run(None);
        assert!(line_of(&ran, name).contains("; see first "), "{}", ran.out);
        let mut unknown = 0;
        for at in 1..=calls {
            let (ran, _) = run(Some(at));
            assert_eq!(ran.status, 2, "{name} {place} {at}: {}", ran.out);
            for word in ["update-ref", "the damaged pack"] {
                assert!(!ran.out.contains(word), "{name} {place} {at}: {}", ran.out);
            }
            unknown += usize::from(ran.out.contains("; see first why "));
        }
        assert!(unknown > 0, "{name} {place}");
    }
}

// REQ-INST-006, DECISIONS D101: only a ref of others leads into the pack that Git refuses. A person moves the pack out by the path that is
// printed. Then the command for the ref is there, and first what was moved out. Copied back, everything can be read.
// model: Store.WhatOthersNamedIsNeverDeleted, Store.NoLeftoverStays
#[test]
fn what_was_moved_out_can_come_back_before_a_ref_is_deleted() {
    for program in gits() {
        for name in [MINE, IN_THE_WAY] {
            for deletes in [false, true] {
                let planted = Planted::new("sha1");
                let store = &planted.store;
                let [commit, ..] = own_work(store);
                let objects = all_of(store, &commit);
                plant::point(store, name, &commit);
                let pack = into_unindexed_pack(store, &objects);
                for arguments in BOTH {
                    let ran = run_with(&planted, &program, true, arguments);
                    assert_eq!(ran.status, 2, "{}", ran.out);
                    assert!(line_of(&ran, name).ends_with(PACK_FIRST), "{}", ran.out);
                    assert!(!ran.out.contains("update-ref"), "{}", ran.out);
                    assert!(fs::exists(&pack).unwrap());
                }
                let ran = run_with(&planted, &program, true, BOTH[1]);
                let (_, moved) = ran
                    .out
                    .split_once("; if you know that the pack is bad, move \"")
                    .unwrap();
                let (moved, _) = moved
                    .split_once("\" out of the store before anything else runs in it, keep it")
                    .unwrap();
                assert_eq!(moved, pack);
                let outside = planted.fixture.dir.at("outside.pack");
                fs::rename(moved, &outside).unwrap();

                let ran = with_git(&planted, &program, &["repair"]).0;
                assert_eq!(ran.status, 2, "{}", ran.out);
                let line = line_of(&ran, name);
                assert!(line.contains(MOVED_OUT), "{line}");
                assert!(line.contains(&format!("-d '{name}' {commit}; ")), "{line}");
                if deletes {
                    assert!(in_a_shell(command_for_ref(line)));
                    is_whole_after_one(&planted, &program, name);
                    let other = planted.fixture.dir.at("again.git");
                    git("/", &["init", "-q", "--bare", &other]);
                    let bytes = fs::read(&outside).unwrap();
                    git_with(&other, &["unpack-objects", "-q"], &bytes);
                    assert_eq!(all_of(&other, &commit), objects);
                    continue;
                }
                fs::copy(&outside, &pack).unwrap();
                let ran = with_git(&planted, &program, &["repair"]).0;
                assert!(ran.out.contains("made the index of 1 pack"), "{}", ran.out);
                for id in &objects {
                    assert!(has(&planted, None, id), "{id}");
                }
                if name == IN_THE_WAY {
                    assert_eq!(ran.status, 2, "{}", ran.out);
                    assert!(in_a_shell(command_for_ref(line_of(&ran, name))));
                }
                is_whole_after_one(&planted, &program, name);
            }
        }
    }
}

// REQ-INST-006, DECISIONS D101: the refs are named whatever ended the run: a Git that does not pack, the file of another `git gc`, and a
// Git that says nothing about the single objects, after which nothing else is looked at.
#[test]
fn a_ref_in_the_way_is_named_whatever_ended_the_run() {
    let run = |planted: &Planted, refuses: Option<&'static str>| {
        let mut machine = Disturbed::new(&planted.fixture.code);
        machine.now = register_host::Host::now(&crate::real(&planted.fixture.code));
        machine.refuses = refuses;
        run_on(&["repair"], &mut machine)
    };
    for (refuses, has_gc) in [
        (Some(" gc "), false),
        (Some("Loose: "), false),
        (None, true),
    ] {
        let planted = Planted::new("sha1");
        let blob = plant::object(&planted.store, "blob", b"x");
        plant::point(&planted.store, IN_THE_WAY, &blob);
        if has_gc {
            write(&format!("{}/{GC_LOCK}", planted.store), b"");
        }
        let ran = run(&planted, refuses);
        assert_eq!((ran.status, remains(&ran).len()), (2, 2), "{}", ran.out);
        assert!(command_for_ref(line_of(&ran, IN_THE_WAY)).ends_with(&blob));
    }
}
