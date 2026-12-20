//! The settings catalogue of one BIOS version: every setup question with its store (UEFI variable), offset, size,
//! options, range, default, menu form and the BIOS's own show/hide conditions, plus how Windows can write it.
//! Made by tools/make-catalog.py from the BIOS image; the one for BIOS 1805 is built into the program.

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
}

/// The built-in catalogues (BIOS version, JSON) of the ROG STRIX X870-I GAMING WIFI.
/// Profile templates per BIOS version: the .CMO text of a profile saved by that version, every settings block
/// zeroed (tools/make-profile-template.py). Profiles are written on it (cmo::render).
pub const TEMPLATES: &[(&str, &[u8])] = &[("1805", include_bytes!("../../../catalog/1805/profile-template.cmo"))];

/// The built-in profile template of this BIOS version, if there is one.
pub fn profile_template(bios: &str) -> Option<&'static [u8]> {
    TEMPLATES.iter().find(|(v, _)| *v == bios).map(|(_, t)| *t)
}

pub const BUILTIN: &[(&str, &str)] = &[
    ("1805", include_str!("../../../catalog/1805/catalog.json")),
    ("1817", include_str!("../../../catalog/1817/catalog.json")),
];

impl Catalog {
    pub fn parse(json: &str) -> Result<Catalog> {
        let c: Catalog = serde_json::from_str(json).context("settings catalogue")?;
        if c.items.is_empty() {
            bail!("settings catalogue without items");
        }
        Ok(c)
    }

    /// The catalogue of BIOS 1805 (tests and fallback).
    pub fn builtin() -> Catalog {
        Catalog::parse(BUILTIN[0].1).expect("built-in catalogue")
    }

    /// The JSON of the built-in catalogue for this BIOS version, if there is one.
    pub fn json_for(bios: &str) -> Option<&'static str> {
        BUILTIN.iter().find(|(v, _)| *v == bios).map(|(_, j)| *j)
    }

    /// The catalogue for the installed BIOS, or the newest built-in one (then nothing can be written).
    pub fn for_bios(bios: &str) -> Catalog {
        Catalog::parse(Catalog::json_for(bios).unwrap_or(BUILTIN[BUILTIN.len() - 1].1)).expect("built-in catalogue")
    }

    pub fn versions() -> Vec<&'static str> {
        BUILTIN.iter().map(|(v, _)| *v).collect()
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
