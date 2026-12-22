//! Settings of a real profile carried over to the catalogues of other BIOS versions made from ASUS's capsules: to
//! 1817 (the same layout as 1805) everything goes over, to 1681 (763 profile settings differ from 1805) what goes over
//! reads back with its value and what stays has a reason. Needs a .CMO saved by BIOS 1805 in BIOSTUNER_TEST_CMO and
//! the capsules in BIOSTUNER_TEST_CAPSULES; skipped without them.

use biostuner_core::carry::carry;
use biostuner_core::catalog::{Catalog, Item};
use biostuner_core::cmo::{self, label};
use biostuner_core::make_catalog::from_capsule;
use biostuner_core::state::{State, StoreData};

/// The stores of `cat`, every byte zero (a BIOS whose settings are all 0).
fn zeros(cat: &Catalog) -> State {
    let mut s = State::default();
    for st in cat.stores.iter().filter(|s| s.struct_name.is_some()) {
        let n = st.size.unwrap_or(0) as usize;
        s.stores.insert(st.name.clone(), StoreData { name: st.name.clone(), guid: st.guid.clone(), attr: 7, data: vec![0; n], size: n });
    }
    s
}

fn shown(it: &Item, s: &State) -> Option<String> {
    if it.kind == "string" { s.text(it) } else { s.value(it).map(|v| label(it, v)) }
}

#[test]
fn a_profile_of_1805_carried_to_1817_and_1681() {
    let (Some(cmo_path), Some(dir)) = (std::env::var_os("BIOSTUNER_TEST_CMO"), std::env::var_os("BIOSTUNER_TEST_CAPSULES")) else {
        eprintln!("BIOSTUNER_TEST_CMO or BIOSTUNER_TEST_CAPSULES not set: skipped");
        return;
    };
    let old = Catalog::builtin_for("1805").unwrap();
    let then = cmo::parse(&std::fs::read(cmo_path).unwrap()).unwrap().state(&old);
    for v in ["1817", "1681"] {
        let cap = std::fs::read(std::path::Path::new(&dir).join(format!("ROG-STRIX-X870-I-GAMING-WIFI-ASUS-{v}.CAP"))).unwrap();
        let new = from_capsule(&cap, v, "ROG STRIX X870-I GAMING WIFI").unwrap().catalog;
        let c = carry(&old, &then, &new, &zeros(&new));
        eprintln!("1805 -> {v}: {} carried, {} left", c.carried.len(), c.left.len());
        for l in &c.left {
            eprintln!("  left {} ({}): {}", l.prompt, l.value, l.why);
        }
        assert!(c.carried.len() > 20, "a tuned profile changes more than 20 settings");
        for x in &c.carried {
            let it = new.item(&x.id).unwrap();
            assert_eq!(shown(it, &c.state).as_deref(), Some(x.value.as_str()), "{v}: {} reads back", x.prompt);
        }
        if v == "1817" {
            assert!(c.left.is_empty(), "1817 has the layout of 1805");
            // A BIOS that holds these values already gets nothing carried.
            assert!(carry(&old, &then, &new, &then).carried.is_empty(), "nothing to carry onto the same values");
        }
        // The new BIOS as its StdDefaults leave it (before the firmware sets anything at boot).
        let leaves = biostuner_core::uefi::leaves(&cap);
        let mut fresh = zeros(&new);
        for (name, (_, body)) in biostuner_core::nvar::std_defaults(&leaves).unwrap() {
            if let Some(s) = fresh.stores.get_mut(&name).filter(|s| s.data.len() == body.len()) {
                s.data = body;
            }
        }
        eprintln!("1805 -> {v} onto StdDefaults: {} carried", carry(&old, &then, &new, &fresh).carried.len());
        assert!(c.left.iter().all(|l| !l.why.contains("outside its store") && !l.why.contains("could not be read")));
    }
}
