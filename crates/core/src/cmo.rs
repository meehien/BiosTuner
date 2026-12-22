//! ASUS .CMO profiles (the BIOS's "Save to USB" / "Load from USB"): EFI-compressed text with a short header, the C
//! typedefs and, per settings store, a `$ProfileData(STRUCT)` hex dump of the store's bytes (11 stores, each the size
//! of the store Windows reads). BiosTuner reads a .CMO as a starting point and writes the edited settings as a .CMO:
//! the text of a template from the same BIOS version with only the hex digits replaced (the text keeps its length),
//! compressed the way ASUS does (efi_compress.rs reproduces ASUS's files byte for byte). The BIOS then loads it in
//! Tool > ASUS User Profile > Load from USB; that covers every menu, Ai Tweaker, CBS and PBS included.

use std::collections::BTreeMap;
use std::ops::Range;

use anyhow::{Context, Result, bail};
use serde::{Deserialize, Serialize};

use crate::catalog::{Catalog, Item};
use crate::cond::item_visibility;
use crate::state::{State, StoreData, put};

pub struct Cmo {
    /// The board the profile was saved on ("ROG-STRIX-X870-I-GAMING-WIFI").
    pub board: String,
    /// Struct name -> the store's bytes.
    pub structs: BTreeMap<String, Vec<u8>>,
    /// The decompressed text (header, typedefs, hex dumps): the template for profiles written from it.
    pub text: Vec<u8>,
}

/// The `$ProfileData(STRUCT)` blocks of a decompressed .CMO: struct name and the byte range of its hex dump.
fn blocks(text: &[u8]) -> Vec<(String, Range<usize>)> {
    let mut out = Vec::new();
    let tag = b"$ProfileData(";
    let mut i = 0;
    while let Some(p) = find(&text[i..], tag) {
        let start = i + p + tag.len();
        let Some(close) = find(&text[start..], b")") else { break };
        let name = String::from_utf8_lossy(&text[start..start + close]).into_owned();
        let body = start + close + 1;
        let end = find(&text[body..], b"$End").map(|e| body + e).unwrap_or(text.len());
        if !name.is_empty() && name.chars().all(|c| c.is_ascii_alphanumeric() || c == '_') {
            out.push((name, body..end));
        }
        i = end.max(body);
    }
    out
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// Positions of the hex byte pairs in a block (two hex digits each).
fn hex_pairs(text: &[u8], r: Range<usize>) -> Vec<usize> {
    let mut v = Vec::new();
    let mut i = r.start;
    while i + 1 < r.end {
        if text[i].is_ascii_hexdigit() && text[i + 1].is_ascii_hexdigit() {
            v.push(i);
            i += 2;
        } else {
            i += 1;
        }
    }
    v
}

fn hexval(c: u8) -> u8 {
    (c as char).to_digit(16).unwrap_or(0) as u8
}

pub fn parse(file: &[u8]) -> Result<Cmo> {
    let text = crate::efi_decompress::decompress(file).context("not an ASUS .CMO profile")?;
    if !text.starts_with(b"$ProfileData") {
        bail!("not an ASUS .CMO profile");
    }
    let board: String = text.get(15..80).unwrap_or(&[]).iter().take_while(|c| **c != 0).map(|c| *c as char).collect();
    let mut structs = BTreeMap::new();
    for (name, r) in blocks(&text) {
        let bytes = hex_pairs(&text, r).into_iter().map(|p| hexval(text[p]) << 4 | hexval(text[p + 1])).collect();
        structs.insert(name, bytes);
    }
    if structs.is_empty() {
        bail!("the .CMO holds no settings");
    }
    Ok(Cmo { board, structs, text })
}

impl Cmo {
    /// The profile's stores as a State, named as the catalogue names them.
    pub fn state(&self, cat: &Catalog) -> State {
        let mut s = State::default();
        for st in &cat.stores {
            if let Some(b) = st.struct_name.as_ref().and_then(|n| self.structs.get(n)) {
                s.stores.insert(st.name.clone(), StoreData { name: st.name.clone(), guid: st.guid.clone(), attr: 7, size: b.len(), data: b.clone() });
            }
        }
        s
    }
}

/// Stores a .CMO carries (those the catalogue maps to a profile struct): (store, struct).
pub fn profile_stores(cat: &Catalog) -> Vec<(&str, &str)> {
    cat.stores.iter().filter_map(|s| Some((s.name.as_str(), s.struct_name.as_deref()?))).collect()
}

/// Whether a setting can be part of a .CMO: its store is one of the profile's stores.
pub fn in_profile(cat: &Catalog, it: &Item) -> bool {
    it.store.as_deref().is_some_and(|st| cat.store(st).is_some_and(|s| s.struct_name.is_some()))
}

/// The number field beside an ASUS text field: same store and prompt, kind numeric.
fn partner_of<'a>(cat: &'a Catalog, it: &Item) -> Option<&'a Item> {
    if it.kind != "string" {
        return None;
    }
    cat.items.iter().find(|p| p.kind == "numeric" && p.store == it.store && p.prompt.trim() == it.prompt.trim() && p.id != it.id)
}

/// The text holds a set value (not "Auto") equal to its number: the plain mapping, proven by this state.
fn identity_proven(cat: &Catalog, state: &State, it: &Item) -> bool {
    let (Some(p), Some(text)) = (partner_of(cat, it), state.text(it)) else { return false };
    let t = text.trim();
    !t.eq_ignore_ascii_case("auto") && t.parse::<u64>().ok().is_some_and(|n| Some(n) == state.value(p) && n != 0)
}

/// The number field that goes with an ASUS text field (Ai Tweaker keeps e.g. Tcl both as text "30" and as number 30,
/// "Auto" = 0), when the plain mapping holds: the text and number agree now ("Auto" with 0, or the same number), and
/// the mapping is proven by a set value, in this field or in another text field of the same page (the DRAM timings
/// share one page). Fields stored in other units (volts as text, a coded number) never pass.
pub fn number_partner<'a>(cat: &'a Catalog, state: &State, it: &Item) -> Option<&'a Item> {
    let partner = partner_of(cat, it)?;
    let text = state.text(it)?;
    let num = state.value(partner)?;
    let t = text.trim();
    let agrees = if t.eq_ignore_ascii_case("auto") { num == 0 } else { t.parse::<u64>().ok() == Some(num) };
    if !agrees {
        return None;
    }
    let proven = identity_proven(cat, state, it)
        || cat.items.iter().any(|o| o.kind == "string" && o.form == it.form && o.id != it.id && identity_proven(cat, state, o));
    proven.then_some(partner)
}

/// One change to a starting point: a number for choices and numbers, a text for ASUS text fields.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Edit {
    pub id: String,
    #[serde(default)]
    pub value: Option<u64>,
    #[serde(default)]
    pub text: Option<String>,
}

fn put_text(data: &mut [u8], off: u32, size: u32, text: &str) -> Result<()> {
    let units: Vec<u16> = text.encode_utf16().collect();
    if (units.len() + 1) * 2 > size as usize {
        bail!("\"{text}\" is longer than {} characters", size / 2 - 1);
    }
    let (o, n) = (off as usize, size as usize);
    if o + n > data.len() {
        bail!("outside its store");
    }
    data[o..o + n].fill(0);
    for (k, u) in units.iter().enumerate() {
        data[o + 2 * k..o + 2 * k + 2].copy_from_slice(&u.to_le_bytes());
    }
    Ok(())
}

/// The starting point with the edits applied. Each edit is checked: the setting is part of a profile, the value is
/// one of its options or within its range, a text field has a number partner (both change), and no edited setting
/// ends up greyed out by the BIOS with the final values.
pub fn edit(cat: &Catalog, seed: &State, edits: &[Edit]) -> Result<State> {
    let mut s = seed.clone();
    let idx = cat.index();
    for e in edits {
        let it = cat.item(&e.id).with_context(|| format!("{}: not in the catalogue", e.id))?;
        let what = || format!("{} ({})", it.prompt.trim(), it.id);
        if !in_profile(cat, it) {
            bail!("{}: not part of a profile; the BIOS screen keeps it elsewhere", what());
        }
        if it.internal {
            bail!("{}: data of the firmware, not a setting", what());
        }
        if it.permanent {
            bail!("{}: locked, because the BIOS can change the CPU for good with it", what());
        }
        let store = it.store.clone().unwrap_or_default();
        let off = it.offset.with_context(|| format!("{}: no offset", what()))?;
        if let Some(text) = &e.text {
            let partner = number_partner(cat, seed, it).with_context(|| format!("{}: this text field is changed in the BIOS screen only", what()))?;
            let num = if text.trim().eq_ignore_ascii_case("auto") {
                0
            } else {
                text.trim().parse::<u64>().map_err(|_| anyhow::anyhow!("{}: \"{text}\" is neither Auto nor a whole number", what()))?
            };
            let shown = if num == 0 { "Auto".to_string() } else { num.to_string() };
            let data = &mut s.stores.get_mut(&store).with_context(|| format!("{}: store {store} missing", what()))?.data;
            put_text(data, off, it.size, &shown)?;
            let p_off = partner.offset.context("partner offset")?;
            if !put(data, p_off, partner.size, num) {
                bail!("{}: its number field is outside the store", what());
            }
        } else {
            let v = e.value.with_context(|| format!("{}: no value", what()))?;
            if !it.accepts(v) {
                bail!("{}: {v} is not a value of this setting", what());
            }
            let data = &mut s.stores.get_mut(&store).with_context(|| format!("{}: store {store} missing", what()))?.data;
            if !put(data, off, it.size, v) {
                bail!("{}: outside its store", what());
            }
        }
    }
    for e in edits {
        let it = cat.item(&e.id).expect("checked above");
        let get = |id: &str| idx.get(id).and_then(|i| s.value(i));
        let v = item_visibility(it, &get);
        if v.greyed {
            bail!("{} ({}): the BIOS greys this out with the other values", it.prompt.trim(), it.id);
        }
        if v.unused {
            bail!("{} ({}): an empty slot, not used by the BIOS", it.prompt.trim(), it.id);
        }
    }
    Ok(s)
}

/// The .CMO of `state` on the text of `template` (a decompressed .CMO of the same BIOS version): every profile block
/// is replaced by its store's bytes, which must have the block's size. Compressed, then checked by reading it back.
pub fn render(cat: &Catalog, template: &[u8], state: &State) -> Result<Vec<u8>> {
    let mut text = template.to_vec();
    let map: BTreeMap<&str, &str> = profile_stores(cat).into_iter().map(|(store, st)| (st, store)).collect();
    let bl = blocks(&text);
    if bl.is_empty() {
        bail!("the template holds no profile blocks");
    }
    for (name, r) in &bl {
        let store = map.get(name.as_str()).with_context(|| format!("the template has a block {name} the catalogue does not know"))?;
        let data = &state.stores.get(*store).with_context(|| format!("store {store} ({name}) was not read"))?.data;
        let pairs = hex_pairs(&text, r.clone());
        if pairs.len() != data.len() {
            bail!("{name}: the template holds {} bytes, the store {}: the template does not match this BIOS", pairs.len(), data.len());
        }
        for (p, b) in pairs.iter().zip(data) {
            let h = format!("{b:02X}");
            text[*p..*p + 2].copy_from_slice(h.as_bytes());
        }
    }
    let out = crate::efi_compress::compress(&text);
    let back = parse(&out).context("the written .CMO does not read back")?;
    for (name, _) in &bl {
        let store = map[name.as_str()];
        if back.structs.get(name) != Some(&state.stores[store].data) {
            bail!("{name}: the written .CMO does not read back the same");
        }
    }
    Ok(out)
}

/// The decompressed text of the profile template the catalogue carries, if it has one.
pub fn catalogue_template(cat: &Catalog) -> Option<Vec<u8>> {
    parse(&cat.template()?).ok().map(|c| c.text)
}

/// Whether a .CMO (compressed) can be a template for this catalogue: every block is one of the profile's stores and
/// holds as many bytes as the catalogue says the store has.
pub fn template_fits_catalogue(cat: &Catalog, cmo: &[u8]) -> bool {
    let Ok(c) = parse(cmo) else { return false };
    let map: BTreeMap<&str, &crate::catalog::Store> = cat.stores.iter().filter_map(|s| Some((s.struct_name.as_deref()?, s))).collect();
    let bl = blocks(&c.text);
    !bl.is_empty() && bl.iter().all(|(name, r)| map.get(name.as_str()).and_then(|s| s.size).is_some_and(|n| hex_pairs(&c.text, r.clone()).len() == n as usize))
}

/// A profile template from a .CMO saved by the BIOS: the same text with every settings block zeroed, compressed and
/// checked by reading it back.
pub fn make_template(cmo: &[u8]) -> Result<Vec<u8>> {
    let mut text = parse(cmo)?.text;
    let bl = blocks(&text);
    if bl.is_empty() {
        bail!("the .CMO holds no profile blocks");
    }
    for (_, r) in &bl {
        for p in hex_pairs(&text, r.clone()) {
            text[p..p + 2].copy_from_slice(b"00");
        }
    }
    let out = crate::efi_compress::compress(&text);
    if parse(&out)?.text != text {
        bail!("the template does not read back the same");
    }
    Ok(out)
}

/// Whether a template's blocks have the sizes of these stores (the same BIOS version's layout).
pub fn template_fits(cat: &Catalog, template: &[u8], state: &State) -> bool {
    let map: BTreeMap<&str, &str> = profile_stores(cat).into_iter().map(|(store, st)| (st, store)).collect();
    let bl = blocks(template);
    !bl.is_empty()
        && bl.iter().all(|(name, r)| map.get(name.as_str()).and_then(|s| state.stores.get(*s)).is_some_and(|d| hex_pairs(template, r.clone()).len() == d.data.len()))
}

/// Shown settings of the profile's stores that differ between two states, one per store field, text fields included.
pub fn differences(cat: &Catalog, from: &State, to: &State) -> Vec<Difference> {
    let idx = cat.index();
    let get_to = |id: &str| idx.get(id).and_then(|i| to.value(i));
    let mut seen = std::collections::HashSet::new();
    let mut out = Vec::new();
    for it in cat.items.iter().filter(|i| in_profile(cat, i)) {
        if item_visibility(it, &get_to).hidden {
            continue;
        }
        let (a, b) = if it.kind == "string" {
            (from.text(it), to.text(it))
        } else {
            (from.value(it).map(|v| label(it, v)), to.value(it).map(|v| label(it, v)))
        };
        if a != b && b.is_some() && seen.insert((it.store.clone(), it.offset)) {
            out.push(Difference { id: it.id.clone(), from: a.unwrap_or_else(|| "-".into()), to: b.unwrap_or_default() });
        }
    }
    out
}

/// One setting that differs: its id and both values as the BIOS screen shows them.
#[derive(Debug, Clone, serde::Serialize)]
pub struct Difference {
    pub id: String,
    pub from: String,
    pub to: String,
}

/// A number as the BIOS screen shows it: the option's name, else the number.
pub fn label(it: &Item, v: u64) -> String {
    it.option_values().into_iter().find(|(o, _)| *o == v).map(|(_, l)| l).unwrap_or_else(|| v.to_string())
}

/// The text to write a profile on, and where it came from: the starting profile's own text when there is one,
/// else the catalogue's profile template, else the first .CMO among `others` (the chosen drive, saved profiles)
/// whose blocks fit these stores. A template whose block sizes differ from the stores never fits.
pub fn choose_template(cat: &Catalog, state: &State, own: Option<&[u8]>, others: &[std::path::PathBuf]) -> Result<(Vec<u8>, String)> {
    if let Some(t) = own.filter(|t| template_fits(cat, t, state)) {
        return Ok((t.to_vec(), "the profile it starts from".into()));
    }
    if let Some(t) = catalogue_template(cat).filter(|t| template_fits(cat, t, state)) {
        return Ok((t, format!("the template of the BIOS {} catalogue", cat.bios)));
    }
    for p in others {
        if let Ok(c) = std::fs::read(p).map_err(anyhow::Error::from).and_then(|b| parse(&b)) {
            if template_fits(cat, &c.text, state) {
                return Ok((c.text, p.display().to_string()));
            }
        }
    }
    bail!("no profile template fits BIOS {}: save one profile from the BIOS once (Tool > ASUS User Profile > Save to USB) and put it on the chosen drive", cat.bios)
}

/// .CMO files in a folder (not recursive), newest first.
pub fn files_in(dir: &std::path::Path) -> Vec<std::path::PathBuf> {
    let mut v: Vec<(std::time::SystemTime, std::path::PathBuf)> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_name().to_string_lossy().to_uppercase().ends_with(".CMO"))
        .map(|e| (e.metadata().and_then(|m| m.modified()).unwrap_or(std::time::UNIX_EPOCH), e.path()))
        .collect();
    v.sort_by(|a, b| b.0.cmp(&a.0));
    v.into_iter().map(|(_, p)| p).collect()
}

/// A name usable as a .CMO file name on a FAT32 drive and as the profile name the BIOS shows (up to 14 characters:
/// letters, digits, '-', '_').
pub fn check_name(name: &str) -> Result<()> {
    if name.is_empty() || name.chars().count() > 14 || !name.chars().all(|c| c.is_ascii_alphanumeric() || c == '-' || c == '_') {
        bail!("a profile name is 1 to 14 letters, digits, '-' or '_'");
    }
    Ok(())
}
