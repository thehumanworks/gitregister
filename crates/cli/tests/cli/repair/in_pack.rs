//! `repair` and `doctor` when the damaged copy of an object is in a pack, or its index is damaged: what is lost is named, nothing is
//! given up for it, and the advice that is given works when it is followed word by word.

use register_core::ids::SessionKey;

use super::*;
use crate::doctor::check;

/// What keeps a person from giving up what an import cannot bring back.
const FIRST: &str = "; see first what is said about the damaged pack";
const FOR_NOTHING: [&str; 3] = ["update-ref", "import the file", "git fsck"];

/// A register with three sessions in one pack, which has an index, and nothing of it anywhere else. Beside it is an object that waits to be packed, or Git
/// would not be asked.
fn packed(format: &str) -> Twice {
    let planted = Planted::new(format);
    // Each object is whole or damaged by itself.
    git(&planted.store, &["config", "pack.depth", "0"]);
    // A session that has nothing in common with the others.
    planted.fixture.imported(EXAMPLE);
    let twice = Twice::new(planted, Second::Pack);
    let store = &twice.planted.store;
    git(store, &["prune-packed"]);
    git_with(store, &["hash-object", "-w", "--stdin"], b"one more");
    twice
}

/// The ID of an object of a session.
fn of_session(store: &str, session: &SessionKey, file: &str) -> String {
    let name = session_ref(session.id().as_str()).unwrap();
    let inside = git(store, &["ls-tree", "-r", &name]);
    let line = inside.lines().find(|line| line.ends_with(file));
    let id = line.unwrap().split_whitespace().nth(2);
    id.unwrap().to_string()
}

impl Twice {
    fn place_of(&self, id: &str) -> usize {
        let is_it = |object: &(String, usize)| object.0 == id;
        self.objects.iter().position(is_it).unwrap()
    }

    /// What is there to be said of the damaged pack.
    fn is_damaged(&self, objects: &str) -> String {
        let path = format!("{}.pack", self.pack);
        format!("the pack {path:?} is damaged: Git finds {objects} in it that a ref")
    }
}

/// The commands that the lines advise, each of which is about a ref.
fn advised(ran: &Ran) -> Vec<String> {
    let lines = remains(ran).into_iter();
    let about_ref = lines.filter(|line| line.contains("' and import the file again"));
    about_ref.map(|line| for_import(line).to_string()).collect()
}

// REQ-INST-006, REQ-INST-003, REQ-STORE-007, DECISIONS D96 point 7: the only copy is damaged and lies in a pack that has its index. Git takes it for the
// object, so no import writes it again, and a deleted ref would be lost for nothing. The pack is named, stays, and is put right by a
// whole copy of it.
#[test]
fn a_damaged_pack_is_named_and_nothing_is_given_up() {
    let cases = [
        // The second session has the same one.
        ("sha1", "/transcript", true),
        // The entry of the ledger is the same object.
        ("sha1", "/manifest", true),
        ("sha256", "/manifest", true),
        // Every session is read by way of it.
        ("sha1", "the ledger", false),
    ];
    for program in gits() {
        for (format, name, is_read) in cases {
            let twice = packed(format);
            let planted = &twice.planted;
            let path = format!("{}.pack", twice.pack);
            let whole = fs::read(&path).unwrap();
            let id = match name {
                "the ledger" => git(
                    &planted.store,
                    &["rev-parse", &format!("{LEDGER_REF}:format")],
                ),
                file => of_session(&planted.store, &session(1), file),
            };
            twice.harm_in_pack(twice.place_of(id.trim()));
            let harmed = fs::read(&path).unwrap();
            let (ran, commands) = with_git(planted, &program, &["repair"]);
            assert_eq!(ran.status, 2, "{name}: {}", ran.out);
            let json = with_git(planted, &program, &["repair", "--json"]).0;
            assert_eq!(json.status, 2, "{name}: {}", json.out);
            for word in FOR_NOTHING {
                let said = [&ran.out, &json.out, &ran.err, &json.err];
                assert!(!said.iter().any(|out| out.contains(word)), "{}", ran.out);
            }
            let left = remains(&ran);
            let (of_pack, others): (Vec<&str>, _) = left
                .iter()
                .partition(|line| line.starts_with(&twice.is_damaged("1 object")));
            let [of_pack] = of_pack[..] else {
                panic!("{name}: {}", ran.out)
            };
            for word in [
                "; keep that pack, and delete no ref of a session because of it: ",
                "from a backup",
            ] {
                assert!(of_pack.contains(word), "{of_pack}");
            }
            // The packing says it in its own line.
            assert!(!others.is_empty(), "{name}: {}", ran.out);
            for line in others {
                assert!(line.ends_with(FIRST), "{name}: {line}");
            }
            let packing = "not done, because Git stops at a damaged pack";
            let missing = "not done, because objects are missing or a ref is damaged";
            assert!(
                [packing, missing].contains(&says(&ran, "packing")),
                "{name}: {}",
                ran.out
            );
            // The document has the same words.
            let document = &json.out;
            assert!(document.contains("keep that pack, and delete no ref of a session"));
            assert!(document.contains(twice.pack.rsplit_once('/').unwrap().1));
            assert!(!commands.iter().any(|command| command.contains(" -d ")));

            // The rest is read as before, and no pack was touched.
            let key = crate::import::key();
            let ran = planted.fixture.run(&["transcript", key.as_str()]);
            assert_eq!(ran.status == 0, is_read, "{name}: {}", ran.err);
            assert!(fs::read(&path).unwrap() == harmed);

            // `doctor` says the same, and it is no failure of the installation.
            let machine = Counted::new(&planted.fixture, &program).host();
            let doctor = run_on(&["doctor"], machine);
            let (result, found, fix) = check(&doctor, "objects");
            let (what, advice) = of_pack.split_once("; ").unwrap();
            assert_eq!((result.as_str(), found.as_str()), ("warn", what));
            assert_eq!(fix.as_deref(), Some(advice));

            put(&path, &whole);
            is_whole_after_one(planted, &program, name);
        }
    }
}

// REQ-INST-006, DECISIONS D96 point 7: one session lost an object that is nowhere, and another one's is damaged in a pack. Only the first is to
// be given up, and only what was said of it.
#[test]
fn each_session_hears_what_helps_it() {
    for program in gits() {
        let twice = packed("sha1");
        let planted = &twice.planted;
        // All single, but for one object, which is in a pack of its own.
        let pack = format!("{}.pack", twice.pack);
        let bytes = fs::read(&pack).unwrap();
        let in_pack = of_session(&planted.store, &session(2), "/manifest");
        for end in [".pack", ".idx", ".rev"] {
            let _ = fs::remove_file(format!("{}{end}", twice.pack));
        }
        git_with(&planted.store, &["unpack-objects", "-q"], &bytes);
        plant::pack(&planted.store, &in_pack);
        let entries = fs::read_dir(format!("{}/objects/pack", planted.store)).unwrap();
        let paths = entries.map(|entry| entry.unwrap().path());
        let mut paths = paths.filter(|path| path.extension().unwrap() == "pack");
        let path = paths.next().unwrap().to_str().unwrap().to_string();
        let whole = fs::read(&path).unwrap();
        let mut harmed = whole.clone();
        // After the header of the pack and that of the object.
        harmed[20..24].iter_mut().for_each(|byte| *byte ^= 0xff);
        put(&path, &harmed);
        let name = session_ref(session(1).id().as_str()).unwrap();
        fs::remove_file(single(planted, &format!("{name}^{{tree}}"))).unwrap();

        let (ran, _) = with_git(planted, &program, &["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let [command] = &advised(&ran)[..] else {
            panic!("{}", ran.out)
        };
        assert!(command.ends_with(&name), "{command}");
        let other = session_ref(session(2).id().as_str()).unwrap();
        let left = remains(&ran);
        let of = left.iter().find(|line| line.starts_with(&other)).unwrap();
        assert!(of.ends_with(FIRST), "{of}");
        assert!(
            left.iter()
                .any(|line| line.starts_with(&format!("the pack {path:?} is damaged")))
        );
        assert!(in_a_shell(command), "{command}");
        let (ran, _) = with_git(planted, &program, &["repair"]);
        assert!(ran.status == 2 && advised(&ran).is_empty(), "{}", ran.out);
        put(&path, &whole);
        is_whole_after_one(planted, &program, "both");
    }
}

// REQ-INST-006, DECISIONS D96 point 7: the object is nowhere, in no pack either. Then giving up the ref and importing the file again helps, and that is
// what is advised.
#[test]
fn what_is_gone_altogether_comes_back_with_an_import() {
    for program in gits() {
        for part in ["/transcript", "/manifest", "^{tree}", "^{commit}"] {
            let planted = Planted::new("sha1");
            let fixture = &planted.fixture;
            fixture.imported(EXAMPLE);
            let key = crate::import::key();
            let id = match part.strip_prefix('/') {
                Some(_) => of_session(&planted.store, &key, part),
                None => session_ref(key.id().as_str()).unwrap() + part,
            };
            fs::remove_file(single(&planted, &id)).unwrap();
            let (ran, _) = with_git(&planted, &program, &["repair"]);
            assert_eq!(ran.status, 2, "{part}: {}", ran.out);
            assert!(!ran.out.contains("damaged pack"), "{part}: {}", ran.out);
            let [command] = &advised(&ran)[..] else {
                panic!("{part}: {}", ran.out)
            };
            assert!(in_a_shell(command), "{command}");
            let file = fixture.transcript();
            let (ran, _) = with_git(&planted, &program, &["import", &file]);
            assert_eq!(ran.status, 0, "{part}: {}", ran.err);
            is_whole_after_one(&planted, &program, part);
            let (ran, _) = with_git(&planted, &program, &["transcript", key.as_str()]);
            assert!(ran.status == 0 && ran.out.contains("Pick up"), "{part}");
        }
    }
}

/// Moves the index out that `repair` names, by the path that it prints.
fn move_index_out(planted: &Planted, ran: &Ran, index: &str) {
    let (_, moved) = ran.out.split_once("; move \"").unwrap();
    let (moved, _) = moved.split_once("\" out of the store, keep it").unwrap();
    assert_eq!(moved, index);
    fs::rename(moved, planted.fixture.dir.at("moved")).unwrap();
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D90, D96 and D101: the index of a pack that is whole is damaged, also where Git alone does not
// see it. No ref is to be given up for that: without the damaged index a repair makes a new one.
#[test]
fn a_damaged_index_costs_no_session() {
    type Damage = fn(&[u8], usize) -> Vec<u8>;
    let cases: [(&str, &str, Damage); 6] = [
        ("sha1", "other bytes", |index, _| harmed(index, Harm::Other)),
        ("sha256", "half", |index, _| harmed(index, Harm::Half)),
        ("sha1", "empty", |index, _| harmed(index, Harm::Empty)),
        // `git show-index` takes these for good.
        ("sha256", "without its end", |index, _| {
            index[..index.len() - 40].to_vec()
        }),
        ("sha1", "wrong IDs", |index, count| {
            // The last two bytes of each. After the tables of 1032 bytes come the IDs.
            let mut index = index.to_vec();
            (1..=count).for_each(|end| index[1032 + 20 * end - 2..][..2].fill(0));
            index
        }),
        ("sha1", "wrong places", |index, count| {
            let mut index = index.to_vec();
            let from = index.len() - 40 - 4 * count;
            index[from..from + 4 * count].fill(0);
            index
        }),
    ];
    for program in gits() {
        for (format, what, damage) in cases {
            let twice = packed(format);
            let planted = &twice.planted;
            let index = format!("{}.idx", twice.pack);
            let bytes = damage(&fs::read(&index).unwrap(), twice.objects.len());
            put(&index, &bytes);
            for json in [false, true] {
                let arguments = &["repair", "--json"][..if json { 2 } else { 1 }];
                let (ran, _) = with_git(planted, &program, arguments);
                assert_eq!(ran.status, 2, "{what}: {}", ran.out);
                assert!(
                    ran.out.contains(", the index of a pack, is damaged"),
                    "{what}: {}",
                    ran.out
                );
                for word in FOR_NOTHING {
                    assert!(!ran.out.contains(word), "{what}: {}", ran.out);
                }
            }
            let (ran, _) = with_git(planted, &program, &["repair"]);
            move_index_out(planted, &ran, &index);
            is_whole_after_one(planted, &program, what);
        }
    }
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D101 point 4: no ref needs what is in the pack, and it is older than the two weeks for which Git
// keeps that. Git stops at the damaged index all the same, and would do so for ever.
// model: Store.NoLeftoverStays
#[test]
fn a_damaged_index_of_a_pack_that_nothing_needs_is_named() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let id = plant::object(&planted.store, "blob", b"of nobody");
        let start = format!("{}/objects/pack/pack", planted.store);
        let name = git_with(
            &planted.store,
            &["pack-objects", "-q", &start],
            id.as_bytes(),
        );
        fs::remove_file(file_of(&planted.store, &id)).unwrap();
        let [pack, index] = ["pack", "idx"].map(|end| format!("{start}-{}.{end}", name.trim()));
        put(&index, &harmed(&fs::read(&index).unwrap(), Harm::Half));
        let old = SystemTime::now() - Duration::from_secs(21 * 24 * 3_600);
        for path in [&pack, &index] {
            std::process::Command::new("chmod")
                .args(["u+w", path])
                .status()
                .unwrap();
            let file = fs::File::options().write(true).open(path).unwrap();
            file.set_modified(old).unwrap();
        }
        let (ran, _) = with_git(&planted, &program, &["repair"]);
        assert_eq!(ran.status, 2, "{}", ran.out);
        let [packing, line] = remains(&ran)[..] else {
            panic!("{}", ran.out)
        };
        assert!(line.starts_with(&format!("{index:?}, the index of a pack, is damaged: ")));
        assert!(packing.ends_with("; see first what is said about the damaged index of a pack"));
        assert!(!ran.out.contains("two weeks"), "{}", ran.out);
        move_index_out(&planted, &ran, &index);
        let ran = is_whole_after_one(&planted, &program, "index");
        assert!(says(&ran, "packing").starts_with("packed "), "{}", ran.out);
    }
}

// REQ-INST-006, DECISIONS D96: a damaged object that nothing needs stops the `gc` of a newer Git, and everything else is whole. That is what is said, not
// that something is to be looked for that `verify` never finds. Once it is old Git drops it.
#[test]
fn a_damaged_object_that_nothing_needs_is_said_to_do_no_harm() {
    for program in gits() {
        let planted = Planted::new("sha1");
        let id = git_with(
            &planted.store,
            &["hash-object", "-w", "--stdin"],
            b"of nobody",
        );
        let path = file_of(&planted.store, id.trim());
        harm(&path, Harm::End);
        let (ran, _) = with_git(&planted, &program, &["repair"]);
        if program != gits()[0] {
            // An older Git leaves what nothing reaches where it is, and reads none of it.
            assert_eq!(ran.status, 0, "{}", ran.out);
            continue;
        }
        assert_eq!(ran.status, 2, "{}", ran.out);
        let left = remains(&ran);
        let [line] = left[..] else {
            panic!("{}", ran.out)
        };
        assert!(
            line.contains("everything that a ref of the store or its `HEAD` needs can be read")
        );
        for word in FOR_NOTHING {
            assert!(!ran.out.contains(word), "{}", ran.out);
        }
        assert_eq!(with_git(&planted, &program, &["verify"]).0.status, 0);
        let old = SystemTime::now() - Duration::from_secs(15 * 24 * 60 * 60);
        // Git looks at the time of the file.
        let mut permissions = fs::metadata(&path).unwrap().permissions();
        std::os::unix::fs::PermissionsExt::set_mode(&mut permissions, 0o644);
        fs::set_permissions(&path, permissions).unwrap();
        let file = fs::File::options().write(true).open(&path).unwrap();
        file.set_modified(old).unwrap();
        is_whole_after_one(&planted, &program, "old");
        assert!(!fs::exists(&path).unwrap());
    }
}
