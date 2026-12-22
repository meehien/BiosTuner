//! Writing changes: checked against the catalogue, a snapshot of every store first, then the AMD Overclocking store
//! written in one piece and read back, then the Setup options through ASUS WMI and read back from NVRAM.
//! Nothing is written for a change the catalogue does not allow, or when the BIOS is not the catalogue's version.

use std::collections::BTreeMap;
use std::path::Path;

use anyhow::{Result, bail};
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Item, Route};
use crate::cond::item_visibility;
use crate::nvram::Nvram;
use crate::snapshot;
use crate::state::{State, get, put};
use crate::wmi::Wmi;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Change {
    pub id: String,
    pub value: u64,
}

#[derive(Clone, Debug, Serialize)]
pub struct Outcome {
    pub id: String,
    pub prompt: String,
    pub from: Option<u64>,
    pub to: u64,
    pub ok: bool,
    pub message: String,
}

#[derive(Clone, Debug, Serialize)]
pub struct Report {
    pub snapshot: String,
    pub outcomes: Vec<Outcome>,
}

impl Report {
    pub fn ok(&self) -> bool {
        self.outcomes.iter().all(|o| o.ok)
    }
}

/// Why a change can not be written, None when it can. Values of other pending changes count for the BIOS's
/// conditions (an item shown only when another one is set).
pub fn check(cat: &Catalog, state: &State, changes: &[Change], c: &Change) -> Option<String> {
    let Some(item) = cat.item(&c.id) else { return Some("not in the catalogue".into()) };
    if item.permanent {
        return Some("locked, because the BIOS can change the CPU for good with it".into());
    }
    if item.route == Route::Readonly {
        return Some("the firmware does not let Windows change this".into());
    }
    if !item.accepts(c.value) {
        return Some(format!("{} is not a value of this setting", c.value));
    }
    if state.value(item).is_none() {
        return Some("its store could not be read".into());
    }
    let idx = cat.index();
    let get = |id: &str| -> Option<u64> {
        changes.iter().rev().find(|x| x.id == id).map(|x| x.value).or_else(|| idx.get(id).and_then(|i| state.value(i)))
    };
    let vis = item_visibility(item, &get);
    if vis.greyed {
        return Some("the BIOS greys this out with the current settings".into());
    }
    None
}

/// Writes `changes` (the last one wins for an item). `bios` is the installed BIOS version; `snapshots` the folder
/// of snapshots. Returns what happened to each change.
pub fn apply(cat: &Catalog, nv: &dyn Nvram, wmi: &dyn Wmi, bios: &str, changes: &[Change], snapshots: &Path) -> Result<Report> {
    if bios != cat.bios {
        bail!("the installed BIOS is {bios}, the catalogue is for {}: nothing written", cat.bios);
    }
    let mut last: BTreeMap<&str, u64> = BTreeMap::new();
    for c in changes {
        last.insert(&c.id, c.value);
    }
    let changes: Vec<Change> = last.iter().map(|(id, v)| Change { id: id.to_string(), value: *v }).collect();
    let state = State::read(cat, nv);
    for c in &changes {
        if let Some(why) = check(cat, &state, &changes, c) {
            bail!("{}: {why}; nothing written", cat.item(&c.id).map(|i| i.prompt.as_str()).unwrap_or(&c.id));
        }
    }
    let snap = snapshot::take(cat, &state, snapshots, "before applying changes")?;
    let mut outcomes = Vec::new();
    let item = |id: &str| -> &Item { cat.item(id).expect("checked") };

    // Direct stores: one write per store with every change in it, read back.
    let mut by_store: BTreeMap<&str, Vec<&Change>> = BTreeMap::new();
    for c in &changes {
        let it = item(&c.id);
        if it.route == Route::Direct {
            by_store.entry(it.store.as_deref().unwrap()).or_default().push(c);
        }
    }
    for (store, list) in by_store {
        let sd = &state.stores[store];
        let mut data = sd.data.clone();
        for c in &list {
            let it = item(&c.id);
            put(&mut data, it.offset.unwrap(), it.size, c.value);
        }
        let result = nv.write(store, &sd.guid, &data, sd.attr).and_then(|_| {
            let back = nv.read(store, &sd.guid)?.map(|(d, _)| d).unwrap_or_default();
            if back != data {
                bail!("read back differs from what was written");
            }
            Ok(())
        });
        if let Err(e) = &result {
            // Put the store back as it was (best effort): nothing half-written stays.
            let _ = nv.write(store, &sd.guid, &sd.data, sd.attr);
            let _ = e;
        }
        for c in list {
            let it = item(&c.id);
            outcomes.push(Outcome {
                id: c.id.clone(),
                prompt: it.prompt.clone(),
                from: state.value(it),
                to: c.value,
                ok: result.is_ok(),
                message: match &result {
                    Ok(_) => "written".into(),
                    Err(e) => format!("{e:#}"),
                },
            });
        }
    }

    // WMI options: one batch, then read back from NVRAM.
    let wmi_changes: Vec<&Change> = changes.iter().filter(|c| item(&c.id).route == Route::Wmi).collect();
    if !wmi_changes.is_empty() {
        let req: Vec<(String, u64)> = wmi_changes.iter().map(|c| (item(&c.id).wmi.clone().unwrap_or_default(), c.value)).collect();
        let codes = wmi.set(&req);
        let after = State::read(cat, nv);
        for c in wmi_changes {
            let it = item(&c.id);
            let name = it.wmi.clone().unwrap_or_default();
            let (ok, message) = match &codes {
                Err(e) => (false, format!("{e:#}")),
                Ok(m) => match m.get(&name) {
                    Some(0) => {
                        let back = after.stores.get(it.store.as_deref().unwrap()).and_then(|s| get(&s.data, it.offset.unwrap(), it.size));
                        if back == Some(c.value) {
                            (true, "written through ASUS WMI".into())
                        } else {
                            (false, format!("ASUS WMI accepted it but NVRAM holds {back:?}"))
                        }
                    }
                    Some(code) => (false, format!("ASUS WMI error 0x{code:x}")),
                    None => (false, "ASUS WMI gave no answer for it".into()),
                },
            };
            outcomes.push(Outcome { id: c.id.clone(), prompt: it.prompt.clone(), from: state.value(it), to: c.value, ok, message });
        }
    }
    Ok(Report { snapshot: snap, outcomes })
}

/// The changes that bring the writable settings back to a snapshot's values.
pub fn changes_to(cat: &Catalog, now: &State, target: &State) -> Vec<Change> {
    cat.items
        .iter()
        .filter(|i| i.route != Route::Readonly)
        .filter_map(|i| {
            let (a, b) = (now.value(i)?, target.value(i)?);
            (a != b).then(|| Change { id: i.id.clone(), value: b })
        })
        .fold(Vec::new(), |mut v: Vec<Change>, c| {
            // Two questions can share a field (the same option on two pages): one change is enough.
            let it = cat.item(&c.id).unwrap();
            if !v.iter().any(|x| {
                let o = cat.item(&x.id).unwrap();
                o.store == it.store && o.offset == it.offset
            }) {
                v.push(c);
            }
            v
        })
}
