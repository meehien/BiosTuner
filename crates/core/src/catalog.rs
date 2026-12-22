//! The settings catalogue of one BIOS version: every setup question with its store (UEFI variable), offset, size,
//! options, range, default, menu form and the BIOS's own show/hide conditions, plus how Windows can write it.
//! Made from ASUS's .CAP of the version (make_catalog.rs, docs/new-bios-version.md). The catalogues in catalog/ are built
//! into the program; a catalogue file (`BiosTuner-cli catalogue export`) carries one catalogue with its profile
//! template and can be imported into BiosTunerData/catalogues, where it takes precedence over the built-in one.

use std::path::{Path, PathBuf};

use std::collections::HashMap;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};
use serde_json::Value;

/// How Windows can change a store or an item.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Route {
    /// SetFirmwareEnvironmentVariableEx accepts runtime writes (AMD Overclocking).
    Direct,
    /// ASUS's WMI interface writes it in SMM, by field name (the Setup store).
    Wmi,
    /// Shown only: the firmware refuses runtime writes and offers no other way.
    Readonly,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Store {
    pub name: String,
    pub guid: String,
    #[serde(default)]
    pub size: Option<u32>,
    pub route: Route,
    #[serde(default, rename = "struct")]
    pub struct_name: Option<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cond {
    /// "suppress" (hidden), "grayout" (shown, not changeable) or "disable" (hidden and not used).
    pub t: String,
    /// Postfix expression, see cond.rs.
    pub e: Vec<Value>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Form {
    pub id: String,
    #[serde(default)]
    pub title: Option<String>,
    #[serde(default)]
    pub parent: Option<String>,
    #[serde(default)]
    pub prompt: Option<String>,
    #[serde(default)]
    pub cond: Vec<Cond>,
    /// The BIOS never shows this page, whatever the settings hold (classify.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub never_shown: bool,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Item {
    pub id: String,
    #[serde(default)]
    pub form: Option<String>,
    /// oneof, numeric, check, string, list, password
    pub kind: String,
    pub prompt: String,
    #[serde(default)]
    pub help: String,
    #[serde(default)]
    pub store: Option<String>,
    #[serde(default)]
    pub offset: Option<u32>,
    pub size: u32,
    /// [value, label] or [value, label, conditions of this option]
    #[serde(default)]
    pub options: Vec<Value>,
    #[serde(default)]
    pub default: Option<u64>,
    #[serde(default)]
    pub min: Option<u64>,
    #[serde(default)]
    pub max: Option<u64>,
    #[serde(default)]
    pub step: Option<u64>,
    #[serde(default)]
    pub cond: Vec<Cond>,
    #[serde(default)]
    pub field: Option<String>,
    pub route: Route,
    /// The option name for ASUS WMI (route wmi).
    #[serde(default)]
    pub wmi: Option<String>,
    /// A slot the firmware fills: not used while this item (its key) is 0 (classify.rs).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub unused_if_zero: Option<String>,
    /// Data of the firmware, not a setting: never shown (classify.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub internal: bool,
    /// Changing it in the setup screen runs code of the BIOS (EFI_IFR_FLAG_CALLBACK).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub callback: bool,
    /// The BIOS file says it changes something for good (a fuse in the CPU): shown, never changed (classify.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub permanent: bool,
    /// The BIOS never shows this setting, whatever the settings hold, and shows it nowhere else (classify.rs).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub never_shown: bool,
}

impl Item {
    /// The option values with their labels.
    pub fn option_values(&self) -> Vec<(u64, String)> {
        self.options
            .iter()
            .filter_map(|o| Some((o.get(0)?.as_u64()?, o.get(1)?.as_str()?.to_string())))
            .collect()
    }

    /// Whether `v` is a value this item can take (an option, or inside min..max on the step).
    pub fn accepts(&self, v: u64) -> bool {
        match self.kind.as_str() {
            "oneof" | "check" => self.option_values().iter().any(|(o, _)| *o == v),
            "numeric" => {
                let min = self.min.unwrap_or(0);
                let max = self.max.unwrap_or(u64::MAX);
                let step = self.step.unwrap_or(0);
                v >= min && v <= max && (step <= 1 || (v - min) % step == 0) && fits(v, self.size)
            }
            _ => false,
        }
    }
}

fn fits(v: u64, size: u32) -> bool {
    size >= 8 || v < (1u64 << (8 * size))
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Catalog {
    pub bios: String,
    pub board: String,
    pub stores: Vec<Store>,
    pub forms: Vec<Form>,
    pub items: Vec<Item>,
    /// The profile template (a .CMO with every settings block zeroed, base64) in a catalogue file. Built-in
    /// catalogues have none: the template is ASUS's profile text, which BiosTuner takes from a .CMO the owner's BIOS
    /// saved (see cmo::choose_template).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub profile_template: Option<String>,
}

/// The catalogue the program uses, and where it came from.
pub struct Loaded {
    pub cat: Catalog,
    /// The catalogue as JSON for the page (without the template).
    pub json: String,
    /// "built in" or the path of the imported catalogue file.
    pub source: String,
}

/// A catalogue BiosTuner can use: built in or imported.
#[derive(Clone, Debug, Serialize)]
pub struct Available {
    pub bios: String,
    pub board: String,
    pub source: String,
    pub items: usize,
    pub template: bool,
}

/// Board names compared without case, spaces or dashes ("ROG STRIX X870-I GAMING WIFI" = "ROG-STRIX-X870-I-GAMING-WIFI").
pub fn same_board(a: &str, b: &str) -> bool {
    let n = |s: &str| s.chars().filter(|c| c.is_ascii_alphanumeric()).collect::<String>().to_ascii_lowercase();
    n(a) == n(b)
}

/// The file name of a catalogue file: rog-strix-x870-i-gaming-wifi-bios-1805-settings-catalogue.json.
pub fn file_name(cat: &Catalog) -> String {
    let board: String = cat.board.chars().map(|c| if c.is_ascii_alphanumeric() { c.to_ascii_lowercase() } else { '-' }).collect();
    format!("{}-bios-{}-settings-catalogue.json", board.trim_matches('-'), cat.bios)
}

/// The built-in catalogues (BIOS version, JSON) of the ROG STRIX X870-I GAMING WIFI.
pub const BUILTIN: &[(&str, &str)] = &[
    ("1805", include_str!("../../../catalog/1805/catalog.json")),
    ("1817", include_str!("../../../catalog/1817/catalog.json")),
];

impl Catalog {
    pub fn parse(json: &str) -> Result<Catalog> {
        let mut c: Catalog = serde_json::from_str(json).context("settings catalogue")?;
        if c.items.is_empty() {
            bail!("settings catalogue without items");
        }
        crate::classify::classify(&mut c);
        Ok(c)
    }

    /// The catalogue of BIOS 1805 (tests and fallback).
    pub fn builtin() -> Catalog {
        Catalog::builtin_for(BUILTIN[0].0).expect("built-in catalogue")
    }

    /// The built-in catalogue of this BIOS version (without a profile template).
    pub fn builtin_for(bios: &str) -> Option<Catalog> {
        let json = BUILTIN.iter().find(|(v, _)| *v == bios).map(|(_, j)| *j)?;
        Catalog::parse(json).ok()
    }

    pub fn versions() -> Vec<&'static str> {
        BUILTIN.iter().map(|(v, _)| *v).collect()
    }

    /// The profile template (compressed .CMO) this catalogue carries.
    pub fn template(&self) -> Option<Vec<u8>> {
        base64::Engine::decode(&base64::engine::general_purpose::STANDARD, self.profile_template.as_ref()?).ok()
    }

    /// Sets the profile template (a compressed .CMO with zeroed blocks).
    pub fn set_template(&mut self, t: &[u8]) {
        self.profile_template = Some(base64::Engine::encode(&base64::engine::general_purpose::STANDARD, t));
    }

    /// The catalogue as a catalogue file: JSON with the profile template.
    pub fn to_file(&self) -> Result<String> {
        Ok(serde_json::to_string(self)?)
    }

    /// The catalogue for this PC: an imported catalogue file in `dir` for this board and BIOS version (the newest
    /// one), else the built-in one, else the newest built-in one (then profiles are not written).
    pub fn load_for(bios: &str, board: &str, dir: Option<&Path>) -> Loaded {
        let mut files: Vec<(std::time::SystemTime, PathBuf)> = dir
            .and_then(|d| std::fs::read_dir(d).ok())
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x.eq_ignore_ascii_case("json")))
            .map(|p| (std::fs::metadata(&p).and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), p))
            .collect();
        files.sort_by(|a, b| b.0.cmp(&a.0));
        for (_, p) in files {
            if let Some(c) = std::fs::read_to_string(&p).ok().and_then(|j| Catalog::parse(&j).ok()) {
                if c.bios == bios && same_board(&c.board, board) {
                    let json = page_json(&c);
                    return Loaded { cat: c, json, source: p.display().to_string() };
                }
            }
        }
        let c = Catalog::builtin_for(bios).unwrap_or_else(|| Catalog::builtin_for(BUILTIN[BUILTIN.len() - 1].0).expect("built-in catalogue"));
        let json = BUILTIN.iter().find(|(v, _)| *v == c.bios).map(|(_, j)| j.to_string()).unwrap_or_default();
        Loaded { cat: c, json, source: "built in".into() }
    }

    /// Every catalogue BiosTuner can use: the built-in ones and the files in `dir`.
    pub fn available(dir: Option<&Path>) -> Vec<Available> {
        let mut out: Vec<Available> = BUILTIN
            .iter()
            .filter_map(|(v, _)| Catalog::builtin_for(v))
            .map(|c| Available { bios: c.bios.clone(), board: c.board.clone(), source: "built in".into(), items: c.items.len(), template: c.profile_template.is_some() })
            .collect();
        for e in dir.and_then(|d| std::fs::read_dir(d).ok()).into_iter().flatten().flatten() {
            let p = e.path();
            if let Some(c) = std::fs::read_to_string(&p).ok().and_then(|j| Catalog::parse(&j).ok()) {
                out.push(Available { bios: c.bios.clone(), board: c.board.clone(), source: p.display().to_string(), items: c.items.len(), template: c.profile_template.is_some() });
            }
        }
        out
    }

    /// Checks a catalogue file (board, items, a template that fits its stores) and copies it into `dir` under its
    /// standard name. Returns the catalogue and where it went.
    pub fn import(file: &Path, dir: &Path, board: &str) -> Result<(Catalog, PathBuf)> {
        let json = std::fs::read_to_string(file).with_context(|| format!("read {}", file.display()))?;
        let c = Catalog::parse(&json)?;
        if !same_board(&c.board, board) {
            bail!("the catalogue is for the {}, this board is the {board}", c.board);
        }
        if c.profile_template.is_some() && !c.template().is_some_and(|t| crate::cmo::template_fits_catalogue(&c, &t)) {
            bail!("the catalogue's profile template does not fit its stores");
        }
        std::fs::create_dir_all(dir)?;
        let to = dir.join(file_name(&c));
        std::fs::write(&to, c.to_file()?).with_context(|| format!("write {}", to.display()))?;
        Ok((c, to))
    }

    pub fn store(&self, name: &str) -> Option<&Store> {
        self.stores.iter().find(|s| s.name == name)
    }

    pub fn item(&self, id: &str) -> Option<&Item> {
        self.items.iter().find(|i| i.id == id)
    }

    pub fn index(&self) -> HashMap<&str, &Item> {
        self.items.iter().map(|i| (i.id.as_str(), i)).collect()
    }

    /// The stores that items of this catalogue live in (the ones worth reading).
    pub fn used_stores(&self) -> Vec<&Store> {
        let mut names: Vec<&str> = self.items.iter().filter_map(|i| i.store.as_deref()).collect();
        names.sort();
        names.dedup();
        names.into_iter().filter_map(|n| self.store(n)).collect()
    }
}

/// A catalogue as the page reads it: without the profile template.
fn page_json(c: &Catalog) -> String {
    let mut c = c.clone();
    c.profile_template = None;
    serde_json::to_string(&c).unwrap_or_default()
}

/// What differs between two catalogues for a profile: store sizes, and settings of the profile's stores whose place,
/// size, kind, options, range, step or default changed, or that one of them lacks. Empty = a profile of one sets the
/// same fields, with the same meaning, under the other.
pub fn compare(a: &Catalog, b: &Catalog) -> Vec<String> {
    let mut out = Vec::new();
    let prof = |c: &Catalog| -> Vec<String> { c.stores.iter().filter(|s| s.struct_name.is_some()).map(|s| s.name.clone()).collect() };
    let (pa, pb) = (prof(a), prof(b));
    for n in pa.iter().chain(pb.iter().filter(|n| !pa.contains(n))) {
        let (sa, sb) = (a.store(n).and_then(|s| s.size), b.store(n).and_then(|s| s.size));
        if sa != sb {
            out.push(format!("store {n}: {sa:?} bytes in {}, {sb:?} in {}", a.bios, b.bios));
        }
    }
    let ib = b.index();
    for it in a.items.iter().filter(|i| i.store.as_ref().is_some_and(|s| pa.contains(s))) {
        let Some(o) = ib.get(it.id.as_str()) else {
            out.push(format!("{} ({}): only in {}", it.id, it.prompt.trim(), a.bios));
            continue;
        };
        let mut what = vec![];
        if (&it.store, it.offset, it.size) != (&o.store, o.offset, o.size) {
            what.push("place");
        }
        if it.kind != o.kind {
            what.push("kind");
        }
        if it.option_values() != o.option_values() {
            what.push("options");
        }
        if (it.min, it.max, it.step) != (o.min, o.max, o.step) {
            what.push("range");
        }
        if it.default != o.default {
            what.push("default");
        }
        if !what.is_empty() {
            out.push(format!("{} ({}): {}", it.id, it.prompt.trim(), what.join(", ")));
        }
    }
    let ia = a.index();
    for it in b.items.iter().filter(|i| i.store.as_ref().is_some_and(|s| pb.contains(s)) && !ia.contains_key(i.id.as_str())) {
        out.push(format!("{} ({}): only in {}", it.id, it.prompt.trim(), b.bios));
    }
    out
}
