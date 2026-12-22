//! AMI NVAR variable stores (Aptio V), as the BIOS keeps its NVRAM and its defaults. An entry is "NVAR", a 16-bit
//! size, a 24-bit link to a newer copy (0xFFFFFF: none), an attribute byte, then the GUID (16 bytes, or a 1-byte index
//! into the GUID table at the end of the store, counted from the end), the name (ASCII or UCS-2, zero-terminated) and
//! the data. An entry with only data (attribute 0x08) is the newer copy another entry links to.
//!
//! StdDefaults, the defaults the BIOS loads (Load Optimized Defaults, a cleared CMOS), is one entry of the store in a
//! raw file of the image, and its data is a store of its own: the default bytes of each settings store.

use std::collections::BTreeMap;

const VALID: u8 = 0x80;
const ASCII_NAME: u8 = 0x02;
const GUID_IN_ENTRY: u8 = 0x04;
const DATA_ONLY: u8 = 0x08;

/// The GUID of StdDefaults (and MfgDefaults).
pub const DEFAULTS_GUID: &str = "4599D26F-1A11-49B8-B91F-858745CFF824";

/// One variable of a store.
#[derive(Clone, Debug, PartialEq)]
pub struct Var {
    pub name: String,
    /// The GUID, upper case ("" when the GUID table does not have it).
    pub guid: String,
    pub data: Vec<u8>,
}

/// The variables of a store that starts with its first entry. The GUID table is read from the end of `store`, after
/// the entries and the free space (0xFF) between.
pub fn variables(store: &[u8]) -> Vec<Var> {
    let mut out = Vec::new();
    let mut o = 0;
    let mut heads = Vec::new();
    while o + 10 <= store.len() && &store[o..o + 4] == b"NVAR" {
        let size = u16::from_le_bytes([store[o + 4], store[o + 5]]) as usize;
        if size < 10 || o + size > store.len() {
            break;
        }
        heads.push(o);
        o += size;
    }
    let guid_at = |k: usize| -> String {
        let end = store.len().checked_sub(16 * (k + 1));
        end.filter(|e| *e >= o).map(|e| crate::uefi::guid(&store[e..e + 16])).unwrap_or_default()
    };
    for &h in &heads {
        let e = &store[h..h + u16::from_le_bytes([store[h + 4], store[h + 5]]) as usize];
        let attr = e[9];
        if attr & VALID == 0 || attr & DATA_ONLY != 0 {
            continue;
        }
        let mut p = 10;
        let guid = if attr & GUID_IN_ENTRY != 0 {
            p += 16;
            match e.get(10..26) {
                Some(g) => crate::uefi::guid(g),
                None => continue,
            }
        } else {
            p += 1;
            match e.get(10) {
                Some(k) => guid_at(*k as usize),
                None => continue,
            }
        };
        let name = if attr & ASCII_NAME != 0 {
            let Some(n) = e[p.min(e.len())..].iter().position(|b| *b == 0) else { continue };
            let s = String::from_utf8_lossy(&e[p..p + n]).into_owned();
            p += n + 1;
            s
        } else {
            let mut u = Vec::new();
            while let Some(c) = e.get(p..p + 2).map(|c| u16::from_le_bytes([c[0], c[1]])) {
                p += 2;
                if c == 0 {
                    break;
                }
                u.push(c);
            }
            String::from_utf16_lossy(&u)
        };
        // The newest copy is at the end of the chain of links.
        let mut data = e.get(p..).unwrap_or(&[]).to_vec();
        let mut link = u32::from_le_bytes([e[6], e[7], e[8], 0]) as usize;
        let mut at = h;
        while link != 0xFF_FFFF && link != 0 && at + link + 10 <= store.len() && &store[at + link..at + link + 4] == b"NVAR" {
            at += link;
            let n = &store[at..];
            let size = u16::from_le_bytes([n[4], n[5]]) as usize;
            if n[9] & DATA_ONLY != 0 && size >= 10 && at + size <= store.len() {
                data = n[10..size].to_vec();
            }
            link = u32::from_le_bytes([n[6], n[7], n[8], 0]) as usize;
        }
        out.push(Var { name, guid, data });
    }
    out
}

/// The default bytes of each settings store (name -> (GUID, bytes)), from StdDefaults in the raw files of an image.
pub fn std_defaults(leaves: &[crate::uefi::Leaf]) -> Option<BTreeMap<String, (String, Vec<u8>)>> {
    for l in leaves.iter().filter(|l| l.kind == crate::uefi::RAW_FILE && l.data.starts_with(b"NVAR")) {
        if let Some(v) = variables(&l.data).into_iter().find(|v| v.name == "StdDefaults" && v.guid == DEFAULTS_GUID) {
            return Some(variables(&v.data).into_iter().map(|x| (x.name, (x.guid, x.data))).collect());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, guid_index: u8, data: &[u8]) -> Vec<u8> {
        let size = 10 + 1 + name.len() + 1 + data.len();
        let mut e = b"NVAR".to_vec();
        e.extend_from_slice(&(size as u16).to_le_bytes());
        e.extend_from_slice(&[0xFF, 0xFF, 0xFF, VALID | ASCII_NAME | 0x01, guid_index]);
        e.extend_from_slice(name.as_bytes());
        e.push(0);
        e.extend_from_slice(data);
        e
    }

    /// Entries with ASCII names, GUIDs from the table at the end (index 0 last), free space in between.
    #[test]
    fn store_with_guid_table() {
        let g0 = [0x43, 0xd6, 0x87, 0xec, 0xa4, 0xeb, 0xb5, 0x4b, 0xa1, 0xe5, 0x3f, 0x3e, 0x36, 0xb2, 0x0d, 0xa9];
        let g1 = [0x61, 0xdf, 0xe4, 0x8b, 0xca, 0x93, 0xd2, 0x11, 0xaa, 0x0d, 0x00, 0xe0, 0x98, 0x03, 0x2b, 0x8c];
        let mut s = entry("Setup", 0, &[1, 2, 3]);
        s.extend(entry("Timeout", 1, &[5, 0]));
        s.extend([0xFF; 20]);
        s.extend(g1);
        s.extend(g0);
        let v = variables(&s);
        assert_eq!(v.len(), 2);
        assert_eq!((v[0].name.as_str(), v[0].guid.as_str(), v[0].data.as_slice()), ("Setup", "EC87D643-EBA4-4BB5-A1E5-3F3E36B20DA9", &[1u8, 2, 3][..]));
        assert_eq!((v[1].name.as_str(), v[1].guid.as_str()), ("Timeout", "8BE4DF61-93CA-11D2-AA0D-00E098032B8C"));
    }
}
