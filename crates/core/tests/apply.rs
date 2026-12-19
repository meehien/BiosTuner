//! Writing through the real catalogue of BIOS 1805 into copies of this PC's AMD Overclocking and Setup stores.

use std::path::{Path, PathBuf};
use std::sync::Mutex;

use biostuner_core::apply::{Change, apply, changes_to};
use biostuner_core::catalog::{Catalog, Item, Route};
use biostuner_core::nvram::{FileNvram, Nvram};
use biostuner_core::snapshot;
use biostuner_core::state::{State, put};
use biostuner_core::wmi::Wmi;

fn tmp(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("biostuner-test-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(d.join("nv")).unwrap();
    for f in ["AodSetupRpl.bin", "Setup.bin"] {
        std::fs::copy(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures").join(f), d.join("nv").join(f)).unwrap();
    }
    d
}

/// ASUS WMI as the firmware does it: writes the Setup field by name.
struct FieldWmi {
    dir: PathBuf,
    cat: Catalog,
    log: Mutex<Vec<(String, u64)>>,
}

impl Wmi for FieldWmi {
    fn get(&self, _: &[String]) -> anyhow::Result<std::collections::BTreeMap<String, Result<u64, u32>>> {
        unimplemented!()
    }
    fn set(&self, values: &[(String, u64)]) -> anyhow::Result<std::collections::BTreeMap<String, u32>> {
        let p = self.dir.join("Setup.bin");
        let mut d = std::fs::read(&p)?;
        let mut out = std::collections::BTreeMap::new();
        for (n, v) in values {
            let it = self.cat.items.iter().find(|i| i.wmi.as_deref() == Some(n.as_str()) && i.store.as_deref() == Some("Setup"));
            let code = match it {
                Some(i) => {
                    put(&mut d, i.offset.unwrap(), i.size, *v);
                    0
                }
                None => 0xE,
            };
            self.log.lock().unwrap().push((n.clone(), *v));
            out.insert(n.clone(), code);
        }
        std::fs::write(&p, d)?;
        Ok(out)
    }
}

fn find<'a>(cat: &'a Catalog, store: &str, prompt: &str) -> &'a Item {
    cat.items.iter().find(|i| i.store.as_deref() == Some(store) && i.prompt == prompt).unwrap_or_else(|| panic!("{prompt}"))
}

fn numlock(cat: &Catalog) -> &Item {
    cat.items.iter().find(|i| i.wmi.as_deref() == Some("Numlock")).unwrap()
}

#[test]
fn catalogue_routes() {
    let cat = Catalog::builtin();
    assert_eq!(cat.bios, "1805");
    assert_eq!(cat.store("AodSetupRpl").unwrap().route, Route::Direct);
    assert_eq!(cat.store("Setup").unwrap().route, Route::Wmi);
    assert_eq!(find(&cat, "AodSetupRpl", "PPT Limit [mW]").offset, Some(156));
    assert_eq!(cat.item("aod/percore-magnitude-15").unwrap().offset, Some(280));
    assert_eq!((numlock(&cat).offset, numlock(&cat).route), (Some(0), Route::Wmi));
    assert!(cat.items.iter().filter(|i| i.store.as_deref() == Some("VARSTORE_OCMR_SETTINGS_NAME")).all(|i| i.route == Route::Readonly));
}

#[test]
fn values_of_this_pc() {
    let d = tmp("values");
    let cat = Catalog::builtin();
    let st = State::read(&cat, &FileNvram(d.join("nv")));
    assert_eq!(st.value(find(&cat, "AodSetupRpl", "PPT Limit [mW]")), Some(999_999_999));
    assert_eq!(st.value(find(&cat, "AodSetupRpl", "Precision Boost Overdrive Scalar")), Some(1000));
    assert_eq!(st.value(find(&cat, "AodSetupRpl", "Curve Optimizer")), Some(0));
    assert_eq!(st.value(numlock(&cat)), Some(0));
}

#[test]
fn write_read_back_and_undo() {
    let d = tmp("apply");
    let cat = Catalog::builtin();
    let nv = FileNvram(d.join("nv"));
    let wmi = FieldWmi { dir: d.join("nv"), cat: cat.clone(), log: Mutex::new(vec![]) };
    let ppt = find(&cat, "AodSetupRpl", "PPT Limit [mW]").id.clone();
    let scalar = find(&cat, "AodSetupRpl", "Precision Boost Overdrive Scalar").id.clone();
    let co = find(&cat, "AodSetupRpl", "Curve Optimizer").id.clone();
    let nl = numlock(&cat).id.clone();
    let before = State::read(&cat, &nv);
    let changes = vec![
        Change { id: ppt.clone(), value: 400_000 },
        Change { id: scalar.clone(), value: 900 },
        Change { id: co.clone(), value: 2 },
        Change { id: "aod/percore-magnitude-3".into(), value: 12 },
        Change { id: "aod/percore-sign-3".into(), value: 1 },
        Change { id: nl.clone(), value: 1 },
    ];
    let rep = apply(&cat, &nv, &wmi, "1805", &changes, &d.join("snapshots")).unwrap();
    assert!(rep.ok(), "{:?}", rep.outcomes);
    let after = State::read(&cat, &nv);
    assert_eq!(after.value(cat.item(&ppt).unwrap()), Some(400_000));
    assert_eq!(after.value(cat.item("aod/percore-magnitude-3").unwrap()), Some(12));
    assert_eq!(after.value(cat.item(&nl).unwrap()), Some(1));
    // Only the written bytes changed in the AMD Overclocking store.
    let (a, b) = (&before.stores["AodSetupRpl"].data, &after.stores["AodSetupRpl"].data);
    let diff: Vec<usize> = (0..a.len()).filter(|k| a[*k] != b[*k]).collect();
    let expect: Vec<usize> = (0..a.len())
        .filter(|k| [156, 157, 158, 159, 169, 182, 189, 256].contains(k) && {
            let mut x = a.clone();
            x[156..160].copy_from_slice(&400_000u32.to_le_bytes());
            x[169..173].copy_from_slice(&900u32.to_le_bytes());
            x[182] = 2;
            x[189] = 1;
            x[256..258].copy_from_slice(&12u16.to_le_bytes());
            x[*k] != a[*k]
        })
        .collect();
    assert_eq!(diff, expect);
    assert_eq!(*wmi.log.lock().unwrap(), vec![("Numlock".to_string(), 1)]);
    // The snapshot taken first holds the old values, and gives the changes back to them.
    let snaps = snapshot::list(&d.join("snapshots"));
    assert_eq!(snaps.len(), 1);
    let old = snapshot::load(&cat, &d.join("snapshots"), &snaps[0].name).unwrap();
    let back = changes_to(&cat, &after, &old);
    let rep = apply(&cat, &nv, &wmi, "1805", &back, &d.join("snapshots")).unwrap();
    assert!(rep.ok(), "{:?}", rep.outcomes);
    assert_eq!(nv.read("AodSetupRpl", "").unwrap().unwrap().0, before.stores["AodSetupRpl"].data);
    assert_eq!(nv.read("Setup", "").unwrap().unwrap().0, before.stores["Setup"].data);
}

#[test]
fn refusals_write_nothing() {
    let d = tmp("refuse");
    let cat = Catalog::builtin();
    let nv = FileNvram(d.join("nv"));
    let wmi = FieldWmi { dir: d.join("nv"), cat: cat.clone(), log: Mutex::new(vec![]) };
    let ppt = find(&cat, "AodSetupRpl", "PPT Limit [mW]").id.clone();
    let scalar = find(&cat, "AodSetupRpl", "Precision Boost Overdrive Scalar").id.clone();
    let ai = cat.items.iter().find(|i| i.route == Route::Readonly && i.kind == "numeric").unwrap().id.clone();
    let before = std::fs::read(d.join("nv/AodSetupRpl.bin")).unwrap();
    // Wrong BIOS, a read-only item, a value that is not an option: an error and no write.
    assert!(apply(&cat, &nv, &wmi, "1817", &[Change { id: ppt.clone(), value: 1 }], &d.join("s")).is_err());
    assert!(apply(&cat, &nv, &wmi, "1805", &[Change { id: ppt.clone(), value: 1 }, Change { id: ai, value: 1 }], &d.join("s")).is_err());
    assert!(apply(&cat, &nv, &wmi, "1805", &[Change { id: scalar, value: 950 }], &d.join("s")).is_err());
    assert_eq!(std::fs::read(d.join("nv/AodSetupRpl.bin")).unwrap(), before);
    assert!(wmi.log.lock().unwrap().is_empty());
    assert!(!d.join("s").exists() || snapshot::list(&d.join("s")).is_empty());
}
