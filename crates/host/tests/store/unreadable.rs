//! What cannot be read of all that the refs lead to, and which packs name it.

use std::fs;

use register_host::Unread;
use register_kernel::names::LEDGER_REF;

use crate::make::{manifest, session};
use crate::plant::{self, git_with, ledger_format, session_commit};
use crate::{FORMATS, Fixture, host};

const TEXT: &[u8] = b"{\"kind\":\"prompt\",\"text\":\"hello\"}\n";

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
            indexes: Vec::new(),
        };
        assert_eq!(fixture.store().unreadable().unwrap(), nothing);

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
        let unread = fixture.store().unreadable().unwrap();
        let [object] = &unread.objects[..] else {
            panic!("{unread:?}")
        };
        assert_eq!(object.id, id);
        assert_eq!((&object.file, object.is_taken), (&None, false));
        assert_eq!(object.packs, [format!("{pack}.pack")]);
        assert!(unread.indexes.is_empty(), "{unread:?}");

        // Now it is the index of a pack.
        fs::write(odd("pack"), "PACK").unwrap();
        let unread = fixture.store().unreadable().unwrap();
        assert_eq!(unread.indexes, ["objects/pack/pack-7.idx"]);
        assert_eq!(unread.objects[0].packs, [format!("{pack}.pack")]);

        // Without its index a pack is asked nothing.
        fs::remove_file(odd("pack")).unwrap();
        fs::remove_file(format!("{store}/{pack}.idx")).unwrap();
        let unread = fixture.store().unreadable().unwrap();
        assert!(unread.objects.len() > 1 && unread.indexes.is_empty());
        assert!(unread.objects.iter().all(|one| one.packs.is_empty()));
    }
}
