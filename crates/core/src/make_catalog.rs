//! A settings catalogue made from ASUS's .CAP of a BIOS version, inside BiosTuner: the four setup modules give the
//! pages, questions and conditions (ifr.rs), and the C typedefs the image carries give the field name, offset and
//! size of every store field, and StdDefaults the defaults the BIOS loads (nvar.rs). Until BiosTuner 0.13 this was tools/make-catalog-from-capsule.sh with LongSoft's
//! UEFIExtract and IFRExtractor-RS and three Python scripts; this gives the same catalogue.

use std::collections::{BTreeMap, HashMap};

use anyhow::{Context, Result, bail};
use serde_json::json;

use crate::catalog::{Catalog, Cond, Item, Route, Store};
use crate::ifr::{self, Formset};
use crate::uefi::{self, Leaf};

/// The setup modules: key (prefix of page and question ids) and the start of the file GUID. ASUS setup 899407D7
/// (Main, Ai Tweaker, Advanced, Monitor, Boot, Tool), AMD Overclocking A2F41B2D, AMD CBS F21E82E7, AMD PBS BBB77CB9.
pub const MODULES: &[(&str, &str)] = &[("setup", "899407D7"), ("aod", "A2F41B2D"), ("cbs", "F21E82E7"), ("pbs", "BBB77CB9")];

/// The C struct of each store a .CMO carries.
const STRUCT_OF: &[(&str, &str)] = &[
    ("Setup", "SETUP_DATA"),
    ("AodSetupRpl", "AOD_CONFIG_RPL"),
    ("AmdSetupRPL", "CBS_CONFIG"),
    ("VARSTORE_OCMR_SETTINGS_NAME", "VARSTORE_OCMR_SETTINGS"),
    ("AMD_PBS_SETUP", "AMD_PBS_SETUP_OPTION"),
    ("UsbSupport", "USB_SUPPORT_SETUP"),
    ("NetworkStackVar", "NETWORK_STACK"),
    ("AsusQFanSetupData", "ASUS_QFAN_SETUP_DATA"),
    ("AsusHwmSetupOneof", "ASUS_HWM_SETUP_ONEOF"),
    ("SetupLedData", "SETUP_LED_DATA"),
    ("AMITSESetup", "AMITSESETUP"),
];

/// Stores Windows can write (BIOS 1805, checked 2026-12-19): AMD Overclocking takes runtime writes of the variable;
/// the Setup store is written by ASUS's WMI interface (root\wmi ASUSManagement SetOptionData), by field name, in SMM.
const ROUTE: &[(&str, Route)] = &[("AodSetupRpl", Route::Direct), ("Setup", Route::Wmi)];

/// Options ASUS's WMI dispatcher (module 6B35FEF5) maps itself: (store, field) -> option name.
const CURATED: &[((&str, &str), &str)] = &[
    (("NetworkStackVar", "Enable"), "NetworkStackEnable"),
    (("NetworkStackVar", "Ipv4Pxe"), "Ipv4Pxe"),
    (("NetworkStackVar", "Ipv6Pxe"), "Ipv6Pxe"),
    (("UsbSupport", "UsbXhciHandoff"), "UsbXhciHandoff"),
    (("UsbSupport", "UsbLegacySupport"), "UsbLegacySupport"),
    (("AMITSESetup", "AMISilentBoot"), "AMISilentBoot"),
];

/// The AMD stores have one typedef text per CPU family. This board's CPUs (Granite Ridge, CPUID B40F00h) use the
/// files 43856DB2 (CBS_CONFIG) and 467649FB (AOD_CONFIG_RPL), as the setup driver's CPU table says.
const FAMILY_FILES: &[(&str, &str)] = &[("CBS_CONFIG", "43856DB2"), ("AOD_CONFIG_RPL", "467649FB")];

/// The structs whose fields are listed, in this order.
const WANTED: &[&str] = &[
    "SETUP_DATA",
    "AMD_PBS_SETUP_OPTION",
    "VARSTORE_OCMR_SETTINGS",
    "USB_SUPPORT_SETUP",
    "NETWORK_STACK",
    "ASUS_QFAN_SETUP_DATA",
    "ASUS_HWM_SETUP_ONEOF",
    "SETUP_LED_DATA",
    "AMITSESETUP",
    "CBS_CONFIG",
    "AOD_CONFIG_RPL",
];

fn scalar(t: &str) -> Option<u32> {
    Some(match t {
        "UINT8" | "BOOLEAN" | "CHAR8" | "INT8" => 1,
        "UINT16" | "CHAR16" | "INT16" => 2,
        "UINT32" | "INT32" => 4,
        "UINT64" | "INT64" => 8,
        _ => return None,
    })
}

/// One field of a store: struct, field path ("AodPerCoreCurveOptimizerSign[3]"), offset, size.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Field {
    pub structure: String,
    pub path: String,
    pub offset: u32,
    pub size: u32,
}

type Typedefs = HashMap<String, Vec<(String, String, Option<u32>)>>;

/// The typedefs in a text: struct name -> [(type, field, array count)].
fn typedefs(text: &str) -> Typedefs {
    let block = regex::Regex::new(r"(?s)typedef struct\s*\w*\s*\{(.*?)\}\s*(\w+)\s*;").expect("regex");
    let line = regex::Regex::new(r"^\s*(\w+)\s+(\w+)\s*(?:\[\s*(\w+)\s*\])?\s*;").expect("regex");
    let mut out = HashMap::new();
    for m in block.captures_iter(text) {
        let mut fields = Vec::new();
        for l in m[1].split(['\n', '\r', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}']) {
            if let Some(f) = line.captures(l) {
                let count = f.get(3).and_then(|c| int0(c.as_str()));
                fields.push((f[1].to_string(), f[2].to_string(), count));
            }
        }
        out.insert(m[2].to_string(), fields);
    }
    out
}

/// A C integer literal (decimal, 0x hex, 0o octal, 0b binary).
fn int0(s: &str) -> Option<u32> {
    let l = s.to_ascii_lowercase();
    if let Some(h) = l.strip_prefix("0x") {
        u32::from_str_radix(h, 16).ok()
    } else if let Some(o) = l.strip_prefix("0o") {
        u32::from_str_radix(o, 8).ok()
    } else if let Some(b) = l.strip_prefix("0b") {
        u32::from_str_radix(b, 2).ok()
    } else {
        l.parse().ok()
    }
}

/// Every field of the stores a profile carries, from the typedef texts of the image (raw sections ASUS's profile
/// code writes into .CMO files).
pub fn struct_fields(leaves: &[Leaf]) -> Result<Vec<Field>> {
    let mut general: Typedefs = HashMap::new();
    let mut family: Typedefs = HashMap::new();
    for l in leaves.iter().filter(|l| l.kind != uefi::RAW_FILE) {
        if !l.data.windows(14).any(|w| w == b"typedef struct") {
            continue;
        }
        let text: String = l.data.iter().map(|b| *b as char).collect();
        let defs = typedefs(&text);
        if FAMILY_FILES.iter().any(|(_, prefix)| l.parent.starts_with(prefix)) {
            family.extend(defs.clone());
        }
        for (k, v) in defs {
            general.entry(k).or_insert(v);
        }
    }
    let mut out = Vec::new();
    for name in WANTED {
        let mut types = general.clone();
        if FAMILY_FILES.iter().any(|(s, _)| s == name) {
            types.extend(family.clone());
        }
        if !types.contains_key(*name) {
            continue;
        }
        fn walk(types: &Typedefs, structure: &str, typ: &str, prefix: &str, mut off: u32, out: &mut Vec<Field>) -> Result<u32> {
            let fields = types.get(typ).with_context(|| format!("no typedef of {typ}"))?;
            for (ftyp, fname, count) in fields {
                for i in 0..count.unwrap_or(1) {
                    let path = format!("{prefix}{fname}{}", if count.is_some() { format!("[{i}]") } else { String::new() });
                    match scalar(ftyp) {
                        Some(size) => {
                            out.push(Field { structure: structure.into(), path, offset: off, size });
                            off += size;
                        }
                        None => off = walk(types, structure, ftyp, &format!("{path}."), off, out)?,
                    }
                }
            }
            Ok(off)
        }
        walk(&types, name, name, "", 0, &mut out)?;
    }
    Ok(out)
}

/// The fields as struct-fields.tsv lists them: struct, path, offset, size.
pub fn fields_tsv(fields: &[Field]) -> String {
    fields.iter().map(|f| format!("{}\t{}\t{}\t{}\n", f.structure, f.path, f.offset, f.size)).collect()
}

/// What a capsule gives: the catalogue, the store fields it was made with and how many defaults StdDefaults set.
pub struct Made {
    pub catalog: Catalog,
    pub fields: Vec<Field>,
    pub std_defaults: usize,
}

/// The catalogue of BIOS `bios` of `board` from its capsule (ASUS's .CAP).
pub fn from_capsule(cap: &[u8], bios: &str, board: &str) -> Result<Made> {
    let leaves = uefi::leaves(cap);
    if leaves.is_empty() {
        bail!("no firmware volume in the file: not a BIOS image");
    }
    let fields = struct_fields(&leaves)?;
    let mut sets = Vec::new();
    for (key, prefix) in MODULES {
        let m = uefi::module(&leaves, prefix).with_context(|| format!("the setup module {prefix} ({key}) is not in the image"))?;
        sets.push(ifr::module_formset(key, m)?);
    }
    let mut catalog = assemble(bios, board, sets, &fields)?;
    let defaults = crate::nvar::std_defaults(&leaves).context("no StdDefaults in the image")?;
    let changed = std_defaults(&mut catalog, &defaults);
    crate::classify::classify(&mut catalog);
    Ok(Made { catalog, fields, std_defaults: changed })
}

/// The defaults of the BIOS itself: every setting of a store StdDefaults holds (same name and GUID, same size) takes
/// its value there as its default, when it is a value the setting takes. The other settings (AMD Overclocking, AMD PBS
/// and text fields, which the firmware fills at boot) keep the default of their form. Returns how many defaults
/// changed.
pub fn std_defaults(cat: &mut Catalog, defaults: &BTreeMap<String, (String, Vec<u8>)>) -> usize {
    let stores: HashMap<String, (String, Option<u32>)> = cat.stores.iter().map(|s| (s.name.clone(), (s.guid.to_uppercase(), s.size))).collect();
    let mut changed = 0;
    for it in cat.items.iter_mut().filter(|i| matches!(i.kind.as_str(), "oneof" | "check" | "numeric")) {
        let (Some(store), Some(off)) = (it.store.as_deref(), it.offset) else { continue };
        let (Some((guid, size)), Some((dguid, body))) = (stores.get(store), defaults.get(store)) else { continue };
        if guid != dguid || size.is_some_and(|n| n as usize != body.len()) {
            continue;
        }
        if let Some(v) = crate::state::get(body, off, it.size).filter(|v| it.accepts(*v))
            && it.default != Some(v)
        {
            it.default = Some(v);
            changed += 1;
        }
    }
    changed
}

/// After a download: the catalogue of `version` for `board`, made from its capsule into `dir`
/// (BiosTunerData/catalogues) when BiosTuner has none yet. Returns what happened and whether a catalogue is there.
pub fn for_version(cap: &[u8], version: &str, board: &str, dir: &std::path::Path) -> (String, bool) {
    let have = Catalog::available(Some(dir)).into_iter().find(|a| a.bios == version && crate::catalog::same_board(&a.board, board));
    if let Some(a) = have {
        return (if a.source == "built in" { "built in".into() } else { format!("there already ({})", a.source) }, true);
    }
    let made = from_capsule(cap, version, board).and_then(|m| {
        std::fs::create_dir_all(dir)?;
        let to = dir.join(crate::catalog::file_name(&m.catalog));
        std::fs::write(&to, m.catalog.to_file()?).with_context(|| format!("write {}", to.display()))?;
        Ok(m.catalog.items.len())
    });
    match made {
        Ok(n) => (format!("made from this file, {n} settings"), true),
        Err(e) => (format!("could not be made from this file: {e:#}"), false),
    }
}

/// The catalogue from the formsets and the store fields (make-catalog.py's main).
pub fn assemble(bios: &str, board: &str, sets: Vec<Formset>, fields: &[Field]) -> Result<Catalog> {
    let mut by_struct: HashMap<&str, HashMap<(u32, u32), &str>> = HashMap::new();
    for f in fields {
        by_struct.entry(f.structure.as_str()).or_default().insert((f.offset, f.size), f.path.as_str());
    }
    let mut stores: BTreeMap<String, Store> = BTreeMap::new();
    let mut forms = Vec::new();
    let mut items: Vec<Item> = Vec::new();
    for s in sets {
        for (_, vs) in s.stores {
            let name = vs.name.context("a store without a name")?;
            stores.entry(name.clone()).or_insert_with(|| Store {
                route: ROUTE.iter().find(|(n, _)| *n == name).map(|(_, r)| *r).unwrap_or(Route::Readonly),
                struct_name: STRUCT_OF.iter().find(|(n, _)| *n == name).map(|(_, s)| s.to_string()),
                name,
                guid: vs.guid,
                size: vs.size,
            });
        }
        forms.extend(s.forms);
        items.extend(s.items);
    }
    for it in items.iter_mut() {
        let st = it.store.as_deref().and_then(|n| stores.get(n));
        let name = it.offset.and_then(|o| st.and_then(|s| s.struct_name.as_deref()).and_then(|s| by_struct.get(s)).and_then(|m| m.get(&(o, it.size))).map(|p| p.to_string()));
        let mut route = st.map(|s| s.route).unwrap_or(Route::Readonly);
        if matches!(it.kind.as_str(), "string" | "password" | "list") {
            route = Route::Readonly;
        }
        if route == Route::Wmi && name.is_none() {
            route = Route::Readonly;
        }
        let curated = CURATED.iter().find(|((s, f), _)| Some(*s) == it.store.as_deref() && Some(*f) == name.as_deref()).map(|(_, w)| w.to_string());
        if let Some(w) = curated {
            route = Route::Wmi;
            it.wmi = Some(w);
        } else if route == Route::Wmi {
            it.wmi = name.clone();
        }
        it.field = name;
        it.route = route;
    }
    // AMD Overclocking's per-core Curve Optimizer lines are made at run time by AMD's driver, so they are not in the
    // forms: they come from the struct, shown when "Curve Optimizer" is Per Core, for the 16 cores of this CPU.
    if let Some(co) = items.iter().find(|i| i.store.as_deref() == Some("AodSetupRpl") && i.prompt == "Curve Optimizer").cloned() {
        let aod = by_struct.get("AOD_CONFIG_RPL").cloned().unwrap_or_default();
        let off_of: HashMap<&str, u32> = aod.iter().map(|((o, _), p)| (*p, *o)).collect();
        let mut cond = co.cond.clone();
        cond.push(Cond { t: "suppress".into(), e: vec![json!(["eq", co.id, 2]), json!(["not"])] });
        for core in 0..16 {
            for (part, opts, size) in [("Sign", true, 1u32), ("Magnitude", false, 2)] {
                let path = format!("AodPerCoreCurveOptimizer{part}[{core}]");
                let offset = *off_of.get(path.as_str()).with_context(|| format!("no field {path} in AOD_CONFIG_RPL"))?;
                items.push(Item {
                    id: format!("aod/percore-{}-{core}", part.to_lowercase()),
                    form: co.form.clone(),
                    kind: if opts { "oneof" } else { "numeric" }.into(),
                    prompt: format!("Core {core} Curve Optimizer {part}"),
                    help: format!("Curve Optimizer {} of core {core} (used when Curve Optimizer is Per Core).", part.to_lowercase()),
                    store: Some("AodSetupRpl".into()),
                    offset: Some(offset),
                    size,
                    options: if opts { vec![json!([0, "Positive"]), json!([1, "Negative"])] } else { vec![] },
                    default: Some(0),
                    min: if opts { None } else { Some(0) },
                    max: if opts { None } else { Some(60) },
                    step: if opts { None } else { Some(1) },
                    cond: cond.clone(),
                    field: Some(path),
                    route: Route::Direct,
                    wmi: None,
                    unused_if_zero: None,
                    internal: false,
                    never_shown: false,
                    callback: false,
                    permanent: false,
                });
            }
        }
    }
    Ok(Catalog { bios: bios.into(), board: board.into(), stores: stores.into_values().collect(), forms, items, profile_template: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typedef_fields() {
        let t = "typedef struct {\n  UINT8 A;\n  UINT16 B[2];\n  INNER C;\n} OUTER;\ntypedef struct _I {\n UINT32 X;\n} INNER;\n";
        let defs = typedefs(t);
        assert_eq!(defs["OUTER"].len(), 3);
        assert_eq!(defs["OUTER"][1], ("UINT16".into(), "B".into(), Some(2)));
        assert_eq!(int0("0x10"), Some(16));
    }
}
