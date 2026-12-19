//! The current contents of the settings stores, and item values read from them.

use std::collections::BTreeMap;

use anyhow::Result;
use serde::Serialize;

use crate::catalog::{Catalog, Item};
use crate::nvram::Nvram;

/// Little-endian unsigned value of `size` bytes at `off` (None past the end).
pub fn get(data: &[u8], off: u32, size: u32) -> Option<u64> {
    let (o, n) = (off as usize, size as usize);
    if n == 0 || n > 8 || o + n > data.len() {
        return None;
    }
    let mut v = 0u64;
    for (k, b) in data[o..o + n].iter().enumerate() {
        v |= (*b as u64) << (8 * k);
    }
    Some(v)
}

pub fn put(data: &mut [u8], off: u32, size: u32, v: u64) -> bool {
    let (o, n) = (off as usize, size as usize);
    if n == 0 || n > 8 || o + n > data.len() {
        return false;
    }
    for k in 0..n {
        data[o + k] = (v >> (8 * k)) as u8;
    }
    true
}

/// A text field (UTF-16) at `off`, up to `size` bytes.
pub fn get_text(data: &[u8], off: u32, size: u32) -> Option<String> {
    let (o, n) = (off as usize, size as usize);
    if o + n > data.len() {
        return None;
    }
    let units: Vec<u16> = data[o..o + n].chunks(2).map(|c| u16::from_le_bytes([c[0], *c.get(1).unwrap_or(&0)])).take_while(|u| *u != 0).collect();
    Some(String::from_utf16_lossy(&units))
}

#[derive(Clone, Debug, Serialize)]
pub struct StoreData {
    pub name: String,
    pub guid: String,
    pub attr: u32,
    #[serde(skip)]
    pub data: Vec<u8>,
    pub size: usize,
}

/// All stores the catalogue uses that exist on this PC.
#[derive(Clone, Debug, Default, Serialize)]
pub struct State {
    pub stores: BTreeMap<String, StoreData>,
    /// Stores the catalogue names that could not be read, with the reason.
    pub missing: BTreeMap<String, String>,
}

impl State {
    pub fn read(cat: &Catalog, nv: &dyn Nvram) -> State {
        let mut s = State::default();
        for st in cat.used_stores() {
            match nv.read(&st.name, &st.guid) {
                Ok(Some((data, attr))) => {
                    s.stores.insert(st.name.clone(), StoreData { name: st.name.clone(), guid: st.guid.clone(), attr, size: data.len(), data });
                }
                Ok(None) => {
                    s.missing.insert(st.name.clone(), "not present".into());
                }
                Err(e) => {
                    s.missing.insert(st.name.clone(), format!("{e:#}"));
                }
            }
        }
        s
    }

    pub fn value(&self, item: &Item) -> Option<u64> {
        let st = self.stores.get(item.store.as_deref()?)?;
        if item.kind == "string" || item.kind == "password" {
            return None;
        }
        get(&st.data, item.offset?, item.size)
    }

    pub fn text(&self, item: &Item) -> Option<String> {
        let st = self.stores.get(item.store.as_deref()?)?;
        (item.kind == "string").then(|| get_text(&st.data, item.offset?, item.size)).flatten()
    }

    /// Every item's value (numbers), and text fields as strings.
    pub fn values(&self, cat: &Catalog) -> Result<Values> {
        let mut v = Values::default();
        for it in &cat.items {
            if let Some(x) = self.value(it) {
                v.numbers.insert(it.id.clone(), x);
            } else if let Some(t) = self.text(it) {
                v.texts.insert(it.id.clone(), t);
            }
        }
        Ok(v)
    }
}

#[derive(Clone, Debug, Default, Serialize)]
pub struct Values {
    pub numbers: BTreeMap<String, u64>,
    pub texts: BTreeMap<String, String>,
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn le_values() {
        let mut d = vec![0u8; 8];
        assert!(put(&mut d, 2, 4, 999_999_999));
        assert_eq!(get(&d, 2, 4), Some(999_999_999));
        assert_eq!(&d[2..6], &999_999_999u32.to_le_bytes());
        assert_eq!(get(&d, 6, 4), None);
        assert!(!put(&mut d, 7, 2, 1));
    }
}
