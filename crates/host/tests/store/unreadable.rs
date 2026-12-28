//! What cannot be read of all that the refs lead to, and which packs have it.

use std::collections::BTreeSet;
use std::fs;

use register_core::ids::CommitId;
use register_host::{BadPacks, Unread};
use register_kernel::names::{LEDGER_REF, session_ref};

use crate::make::{manifest, session};
use crate::plant::{self, git_with, ledger_format, session_commit};
use crate::{FORMATS, Fixture, host};

const TEXT: &[u8] = b"{\"kind\":\"prompt\",\"text\":\"hello\"}\n";

/// What is said of the packs by a Git that starts now.
fn asked(fixture: &mut Fixture, lost: &BTreeSet<String>) -> BadPacks {
    fixture.host = host(&fixture.code);
    fixture.store().bad_packs(lost).unwrap()
}

// REQ-INST-006, REQ-STORE-007, DECISIONS D96 point 7: the packs whose index names what is lost are found, with every kind of ID, and the
// indexes that Git cannot read. A pack without an index and an index without a pack say nothing.
#[test]
fn what_is_lost_in_a_pack_has_the_name_of_the_pack() {
    for format in FORMATS {
        let mut fixture = Fixture::new(format);
        let store = fixture.layout.store();
        session_commit(&store, &manifest(&session(1), 1, TEXT), TEXT);
        let head = plant::commit(&store, &[ledger_format()]);
        plant::point(&store, LEDGER_REF, head.as_str());
        git_with(&store, &["repack", "-a", "-d", "-q"], b"");
        let listing = fs::read_dir(format!("{store}/objects/pack")).unwrap();
        let mut names = listing.map(|entry| entry.unwrap().file_name().into_string().unwrap());
        let pack = names.find(|name| name.ends_with(".pack")).unwrap();
        let pack = format!("objects/pack/{}", pack.strip_suffix(".pack").unwrap());
        let nothing = Unread {
            has_broken_ref: false,
            objects: Vec::new(),
        };
        assert_eq!(
            fixture.store().unreadable(&mut BTreeSet::new()).unwrap(),
            nothing
        );

        // An index that has no pack.
        let odd = |end: &str| format!("{store}/objects/pack/pack-7.{end}");
        fs::write(odd("idx"), "no index").unwrap();
        let id = git_with(&store, &["rev-parse", &format!("{LEDGER_REF}:format")], b"");
        let id = id.trim();
        let listed = git_with(&store, &["verify-pack", "-v", &format!("{pack}.idx")], b"");
        let line = listed.lines().find(|line| line.starts_with(id)).unwrap();
        let at: usize = line.split_whitespace().nth(4).unwrap().parse().unwrap();
        let path = format!("{store}/{pack}.pack");
        let mut bytes = fs::read(&path).unwrap();
        bytes[at + 5..at + 9]
            .iter_mut()
            .for_each(|byte| *byte ^= 0xff);
        fs::remove_file(&path).unwrap();
        fs::write(&path, bytes).unwrap();
        // The Git that is still there from before has the old pack open.
        fixture.host = host(&fixture.code);
        let unread = fixture.store().unreadable(&mut BTreeSet::new()).unwrap();
        let [object] = &unread.objects[..] else {
            panic!("{unread:?}")
        };
        assert_eq!(object.id, id);
        assert_eq!((&object.file, object.is_taken), (&None, false));
        let lost = BTreeSet::from([id.to_string()]);
        let pack_file = format!("{pack}.pack");
        let mut expected = BadPacks {
            packs: vec![(pack_file, lost.clone())],
            ..BadPacks::default()
        };
        let found = asked(&mut fixture, &lost);
        assert_eq!(found, expected);
        // One that has nothing of it is not named.
        let nobody = BTreeSet::from(["1".repeat(id.len())]);
        assert_eq!(asked(&mut fixture, &nobody), Default::default());

        // Now it is the index of a pack.
        fs::write(odd("pack"), "PACK").unwrap();
        expected.indexes = vec!["objects/pack/pack-7.idx".to_string()];
        let found = asked(&mut fixture, &lost);
        assert_eq!(found, expected);

        // Without its index a pack is asked nothing.
        fs::remove_file(odd("pack")).unwrap();
        fs::remove_file(format!("{store}/{pack}.idx")).unwrap();
        let unread = fixture.store().unreadable(&mut BTreeSet::new()).unwrap();
        assert!(unread.objects.len() > 1);
        assert_eq!(asked(&mut fixture, &lost), Default::default());
    }
}

// REQ-INST-006, DECISIONS D96 point 7: a transcript that was read whole before is not read again, and that is all that is taken
// over from the first look. What a purge took away between the two is not missed, and what a writer brought is read.
#[test]
fn a_second_look_reads_only_what_is_new() {
    let mut fixture = Fixture::new("sha1");
    let store = fixture.layout.store();
    let commit = |number: u64, text: &[u8]| {
        session_commit(&store, &manifest(&session(number), number, text), text)
    };
    let blob = |commit: &CommitId| {
        let printed = git_with(&store, &["ls-tree", "-r", commit.as_str()], b"");
        let line = printed.lines().find(|line| line.ends_with("/transcript"));
        line.unwrap().split_whitespace().nth(2).unwrap().to_string()
    };
    let file = |id: &str| format!("{store}/objects/{}/{}", &id[..2], &id[2..]);
    // The second half of the file is gone, and Git still says what is in it.
    let long: String = (0..4000).map(|number| format!("{number}\n")).collect();
    let cut = |id: &str| {
        let bytes = fs::read(file(id)).unwrap();
        fs::remove_file(file(id)).unwrap();
        fs::write(file(id), &bytes[..bytes.len() / 2]).unwrap();
    };
    let ids = |unread: Unread| unread.objects.into_iter().map(|object| object.id);

    let kept = commit(1, long.as_bytes());
    let purged = commit(2, b"purged");
    let mut whole = BTreeSet::new();
    let first = fixture.store().unreadable(&mut whole).unwrap();
    assert_eq!(ids(first).count(), 0);
    assert!(whole.contains(&blob(&kept)) && whole.contains(&blob(&purged)));
    assert!(
        !whole.contains(kept.as_str()),
        "only what is of no use to follow"
    );

    let of_purged = session_ref(session(2).id().as_str()).unwrap();
    git_with(&store, &["update-ref", "-d", &of_purged], b"");
    fs::remove_file(file(&blob(&purged))).unwrap();
    let text = format!("new {long}");
    let new = commit(3, text.as_bytes());
    cut(&blob(&new));
    let second = fixture.store().unreadable(&mut whole).unwrap();
    assert_eq!(ids(second).collect::<Vec<_>>(), [blob(&new)]);

    // That it is there is asked each time.
    let lost = |fixture: &mut Fixture, whole: &mut BTreeSet<String>| {
        ids(fixture.store().unreadable(whole).unwrap()).collect::<BTreeSet<_>>()
    };
    cut(&blob(&kept));
    assert_eq!(lost(&mut fixture, &mut whole), [blob(&new)].into());
    fs::remove_file(file(&blob(&kept))).unwrap();
    let both = BTreeSet::from([blob(&kept), blob(&new)]);
    assert_eq!(lost(&mut fixture, &mut whole), both);
    assert_eq!(
        fixture.store().lost_below(&kept, &both),
        Ok([blob(&kept)].into())
    );
    assert_eq!(fixture.store().lost_below(&purged, &both), Ok([].into()));
}
