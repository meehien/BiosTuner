//! The catalogue made from ASUS's capsule is the one in the repository (catalog/<version>): every store, page and
//! setting the same, and the same store fields. Needs the .CAP files of the built-in versions in the folder
//! BIOSTUNER_TEST_CAPSULES (ASUS's file names, ROG-STRIX-X870-I-GAMING-WIFI-ASUS-1805.CAP); skipped without it.

use biostuner_core::catalog::{BUILTIN, Catalog};
use biostuner_core::make_catalog::{fields_tsv, from_capsule};

#[test]
fn capsules_give_the_built_in_catalogues() {
    let Some(dir) = std::env::var_os("BIOSTUNER_TEST_CAPSULES") else {
        eprintln!("BIOSTUNER_TEST_CAPSULES not set: skipped");
        return;
    };
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../catalog");
    let mut checked = 0;
    for (v, _) in BUILTIN {
        let cap = std::path::Path::new(&dir).join(format!("ROG-STRIX-X870-I-GAMING-WIFI-ASUS-{v}.CAP"));
        let Ok(bytes) = std::fs::read(&cap) else {
            eprintln!("{}: missing, skipped", cap.display());
            continue;
        };
        let made = from_capsule(&bytes, v, "ROG STRIX X870-I GAMING WIFI").unwrap();
        assert!(made.std_defaults > 0, "{v}: StdDefaults gives defaults");
        let want = Catalog::builtin_for(v).unwrap();
        assert_eq!(serde_json::to_value(&want.stores).unwrap(), serde_json::to_value(&made.catalog.stores).unwrap(), "{v}: stores");
        assert_eq!(serde_json::to_value(&want.forms).unwrap(), serde_json::to_value(&made.catalog.forms).unwrap(), "{v}: pages");
        assert_eq!(want.items.len(), made.catalog.items.len(), "{v}: number of settings");
        for (a, b) in want.items.iter().zip(&made.catalog.items) {
            assert_eq!(serde_json::to_value(a).unwrap(), serde_json::to_value(b).unwrap(), "{v}: setting {}", a.id);
        }
        assert_eq!((want.bios.as_str(), want.board.as_str()), (made.catalog.bios.as_str(), made.catalog.board.as_str()));
        let tsv = std::fs::read_to_string(root.join(v).join("struct-fields.tsv")).unwrap();
        assert!(tsv == fields_tsv(&made.fields), "{v}: struct-fields.tsv differs");
        checked += 1;
    }
    eprintln!("{checked} capsules checked");
}
