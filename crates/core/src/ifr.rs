//! The setup forms of a BIOS module: HII string and form packages (UEFI spec, chapter 33) found in the module's
//! image, and the IFR opcodes of a form package read into the parts of a settings catalogue (stores, pages,
//! questions with their options, defaults and conditions).
//!
//! The packages are found the way LongSoft's IFRExtractor-RS 1.6.0 finds them, and the opcodes are read as
//! tools/make-catalog.py read that program's text until BiosTuner 0.13, so a catalogue made here is the same as the
//! one those tools made (catalog/1805 and catalog/1817 were made by them).

use std::collections::HashMap;

use anyhow::{Result, bail};
use serde_json::{Value, json};

use crate::catalog::{Cond, Form, Item, Route};

/// One string package: its language and its strings by id.
pub struct Strings {
    pub language: String,
    pub map: HashMap<u16, String>,
}

/// One IFR opcode: number, scope bit and the bytes after its two-byte header.
#[derive(Clone, Debug)]
pub struct Op<'a> {
    pub code: u8,
    pub scope: bool,
    pub data: &'a [u8],
}

fn u16_at(d: &[u8], o: usize) -> Option<u16> {
    Some(u16::from_le_bytes(d.get(o..o + 2)?.try_into().ok()?))
}

fn u32_at(d: &[u8], o: usize) -> Option<u32> {
    Some(u32::from_le_bytes(d.get(o..o + 4)?.try_into().ok()?))
}

fn u64_at(d: &[u8], o: usize) -> Option<u64> {
    Some(u64::from_le_bytes(d.get(o..o + 8)?.try_into().ok()?))
}

/// The string packages (in the order of the image) and the form packages (their opcodes) in `data`.
pub fn packages(data: &[u8]) -> (Vec<Strings>, Vec<Vec<Op<'_>>>) {
    let mut strings = Vec::new();
    let mut i = 0;
    while i < data.len() {
        match string_package(&data[i..]) {
            Some((len, s)) => {
                strings.push(s);
                i += len;
            }
            None => i += 1,
        }
    }
    let mut forms = Vec::new();
    i = 0;
    while i < data.len() {
        match form_package(&data[i..]) {
            Some((len, ops)) => {
                forms.push(ops);
                i += len;
            }
            None => i += 1,
        }
    }
    (strings, forms)
}

/// A string package at the start of `d`: header size 0x34, the last two bytes zero, and at least one string block.
fn string_package(d: &[u8]) -> Option<(usize, Strings)> {
    let raw = u32_at(d, 0)?;
    let len = (raw & 0xFF_FFFF) as usize;
    if len <= 0x38 || raw >> 24 != 0x04 || u32_at(d, 4)? != 0x34 || len > d.len() || u16_at(d, len - 2)? != 0 {
        return None;
    }
    let p = &d[..len];
    let language = String::from_utf8_lossy(p.get(46..51)?).into_owned();
    let blocks = sibt_blocks(p.get(52..)?);
    if blocks.is_empty() {
        return None;
    }
    let mut map = HashMap::from([(0u16, String::new())]);
    let mut k: u16 = 1;
    for b in blocks {
        match b {
            Sibt::Strings(v) => {
                for s in v {
                    map.insert(k, s);
                    k = k.wrapping_add(1);
                }
            }
            Sibt::Skip(n) => k = k.wrapping_add(n),
            Sibt::Other => {}
        }
    }
    Some((len, Strings { language, map }))
}

enum Sibt {
    Strings(Vec<String>),
    /// Ids without a string here (Duplicate counts one, Skip1 and Skip2 their number).
    Skip(u16),
    Other,
}

fn scsu(d: &[u8]) -> Option<(String, usize)> {
    let n = d.iter().position(|b| *b == 0)?;
    Some((String::from_utf8_lossy(&d[..n]).into_owned(), n + 1))
}

fn ucs2(d: &[u8]) -> Option<(String, usize)> {
    let mut u = Vec::new();
    let mut o = 0;
    loop {
        let c = u16_at(d, o)?;
        o += 2;
        if c == 0 {
            break;
        }
        u.push(c);
    }
    Some((String::from_utf16_lossy(&u), o))
}

/// The string blocks, read until one cannot be read (as IFRExtractor-RS does, which also stops at type 0x13).
fn sibt_blocks(mut d: &[u8]) -> Vec<Sibt> {
    let mut out = Vec::new();
    while let Some((b, n)) = sibt_block(d) {
        out.push(b);
        d = &d[n..];
    }
    out
}

fn sibt_block(d: &[u8]) -> Option<(Sibt, usize)> {
    let t = *d.first()?;
    let r = &d[1..];
    let many = |r: &[u8], one: fn(&[u8]) -> Option<(String, usize)>| -> Option<(Vec<String>, usize)> {
        let cnt = u16_at(r, 0)? as usize;
        let mut o = 2;
        let mut v = Vec::new();
        for _ in 0..cnt {
            let (s, n) = one(&r[o..])?;
            v.push(s);
            o += n;
        }
        Some((v, o))
    };
    Some(match t {
        0x00 => (Sibt::Other, 1),
        0x10 => scsu(r).map(|(s, n)| (Sibt::Strings(vec![s]), 1 + n))?,
        0x11 => scsu(r.get(1..)?).map(|(s, n)| (Sibt::Strings(vec![s]), 2 + n))?,
        0x12 => many(r, scsu).map(|(v, n)| (Sibt::Strings(v), 1 + n))?,
        0x14 => ucs2(r).map(|(s, n)| (Sibt::Strings(vec![s]), 1 + n))?,
        0x15 => ucs2(r.get(1..)?).map(|(s, n)| (Sibt::Strings(vec![s]), 2 + n))?,
        0x16 => many(r, ucs2).map(|(v, n)| (Sibt::Strings(v), 1 + n))?,
        0x17 => many(r.get(1..)?, ucs2).map(|(v, n)| (Sibt::Strings(v), 2 + n))?,
        0x20 => {
            r.get(..2)?;
            (Sibt::Skip(1), 3)
        }
        0x21 => (Sibt::Skip(u16_at(r, 0)?), 3),
        0x22 => (Sibt::Skip(*r.first()? as u16), 2),
        // Extended blocks: a block type and their length (counted from the block type).
        0x30 => {
            let l = *r.get(1)? as usize;
            r.get(..l)?;
            (Sibt::Other, 1 + l)
        }
        0x31 => {
            let l = u16_at(r, 1)? as usize;
            r.get(..l)?;
            (Sibt::Other, 1 + l)
        }
        0x32 => {
            let l = u32_at(r, 1)? as usize;
            r.get(..l)?;
            (Sibt::Other, 1 + l)
        }
        _ => return None,
    })
}

/// A form package at the start of `d`: it starts with a FormSet opcode and ends with End.
fn form_package(d: &[u8]) -> Option<(usize, Vec<Op<'_>>)> {
    let raw = u32_at(d, 0)?;
    let len = (raw & 0xFF_FFFF) as usize;
    if len <= 4 || raw >> 24 != 0x02 || *d.get(4)? != 0x0E || len > d.len() || u16_at(d, len - 2)? != 0x0229 {
        return None;
    }
    let ops = operations(&d[4..len]);
    (!ops.is_empty()).then_some((len, ops))
}

/// The opcodes of a form package, up to the first one that cannot be read.
pub fn operations(mut d: &[u8]) -> Vec<Op<'_>> {
    let mut out = Vec::new();
    while d.len() >= 2 {
        let len = (d[1] & 0x7F) as usize;
        if len < 2 || len > d.len() {
            break;
        }
        out.push(Op { code: d[0], scope: d[1] & 0x80 != 0, data: &d[2..len] });
        d = &d[len..];
    }
    out
}

// ------------------------------------------------------------------------------------------------ the catalogue

/// A settings store as a formset declares it.
#[derive(Clone, Debug)]
pub struct VarStore {
    pub name: Option<String>,
    pub guid: String,
    pub size: Option<u32>,
}

/// What one formset gives the catalogue.
#[derive(Default)]
pub struct Formset {
    /// Stores by their id in this formset, in the order they are declared.
    pub stores: Vec<(u16, VarStore)>,
    pub forms: Vec<Form>,
    pub items: Vec<Item>,
}

const SUPPRESS: u8 = 0x0A;
const GRAYOUT: u8 = 0x19;
const DISABLE: u8 = 0x1E;
const END: u8 = 0x29;

fn is_question(c: u8) -> bool {
    matches!(c, 0x05 | 0x06 | 0x07 | 0x08 | 0x1C | 0x23)
}

fn is_condition(c: u8) -> bool {
    matches!(c, SUPPRESS | GRAYOUT | DISABLE)
}

/// The expression opcodes the conditions are written with.
fn expression(c: u8) -> Option<&'static str> {
    Some(match c {
        0x12 => "eq",
        0x13 => "eqid",
        0x14 => "in",
        0x15 => "and",
        0x16 => "or",
        0x17 => "not",
        0x2F => "==",
        0x30 => "!=",
        0x31 => ">",
        0x32 => ">=",
        0x33 => "<",
        0x34 => "<=",
        0x35 => "&",
        0x36 => "|",
        0x40 => "ref",
        0x42..=0x45 => "const",
        0x46 => "true",
        0x47 => "false",
        0x52 => "zero",
        0x53 => "one",
        0x54 => "ones",
        _ => return None,
    })
}

/// A text from the string package, or "InvalidId" as IFRExtractor-RS writes a missing one. Line breaks become one
/// space each with the following line's outer spaces dropped, as the text dump was read line by line.
fn text(strings: &HashMap<u16, String>, id: u16) -> String {
    let s = strings.get(&id).map(String::as_str).unwrap_or("InvalidId");
    let s = s.replace("\r\n", "\n").replace('\r', "\n");
    let parts: Vec<&str> = s.split(['\n', '\x0b', '\x0c', '\x1c', '\x1d', '\x1e', '\u{85}', '\u{2028}', '\u{2029}']).collect();
    let mut out = parts[0].to_string();
    // The last line went on with the rest of the opcode's text, so only its start was stripped.
    for (k, p) in parts.iter().enumerate().skip(1) {
        out.push(' ');
        out.push_str(if k + 1 == parts.len() { p.trim_start() } else { p.trim() });
    }
    out
}

/// The common head of a question: prompt, help, question id, store id, store offset (or string info), flags.
struct Head {
    prompt: u16,
    help: u16,
    qid: u16,
    vsid: u16,
    info: u16,
}

fn head(d: &[u8]) -> Option<Head> {
    Some(Head { prompt: u16_at(d, 0)?, help: u16_at(d, 2)?, qid: u16_at(d, 4)?, vsid: u16_at(d, 6)?, info: u16_at(d, 8)? })
}

/// Size (bytes), min, max and step of a OneOf or Numeric; None when the opcode is too short.
fn range(d: &[u8]) -> Option<(u32, u64, u64, u64)> {
    let f = *d.get(11)?;
    let w = 1usize << (f & 0x03);
    let at = |k: usize| -> Option<u64> {
        let o = 12 + k * w;
        Some(match w {
            1 => *d.get(o)? as u64,
            2 => u16_at(d, o)? as u64,
            4 => u32_at(d, o)? as u64,
            _ => u64_at(d, o)?,
        })
    };
    Some((w as u32, at(0)?, at(1)?, at(2)?))
}

/// A numeric value of an option or default (types 0-3); None for the other types.
fn number(d: &[u8]) -> Option<u64> {
    let t = *d.first()?;
    match t {
        0 => d.get(1).map(|b| *b as u64),
        1 => u16_at(d, 1).map(|v| v as u64),
        2 => u32_at(d, 1).map(|v| v as u64),
        3 => u64_at(d, 1),
        _ => None,
    }
}

fn nul_name(d: &[u8]) -> Option<String> {
    let n = d.iter().position(|b| *b == 0)?;
    Some(String::from_utf8_lossy(&d[..n]).into_owned())
}

/// A condition being read: its kind and the expression so far.
#[derive(Clone, Debug, PartialEq)]
struct Pending {
    t: &'static str,
    e: Vec<Value>,
}

/// Reads one formset (the opcodes of a form package with its strings). `key` prefixes every page and question id
/// ("setup", "aod", "cbs", "pbs").
pub fn formset(key: &str, ops: &[Op], strings: &HashMap<u16, String>) -> Formset {
    let id = |n: u16| format!("{key}/0x{n:X}");
    let mut fs = Formset::default();
    let mut forms: Vec<Form> = Vec::new();
    let mut form_at: HashMap<String, usize> = HashMap::new();
    // The open scopes: opcode and, for a condition, the index of its expression in `conds`.
    let mut stack: Vec<(u8, Option<usize>)> = Vec::new();
    let mut conds: Vec<Pending> = Vec::new();
    let mut pending: Option<usize> = None;
    let mut cur_form: Option<String> = None;
    let mut q: Option<usize> = None;
    let mut refs: Vec<(Option<String>, String, String, Vec<Pending>)> = Vec::new();
    let open = |stack: &[(u8, Option<usize>)], conds: &[Pending], only_suppress: bool| -> Vec<Pending> {
        stack.iter().filter(|(c, _)| if only_suppress { *c == SUPPRESS } else { is_condition(*c) }).filter_map(|(_, k)| k.map(|k| conds[k].clone())).collect()
    };
    for op in ops {
        let d = op.data;
        if op.code == END {
            if let Some(top) = stack.pop()
                && is_question(top.0)
            {
                q = None;
            }
            pending = None;
            continue;
        }
        if let (Some(p), Some(name)) = (pending, expression(op.code)) {
            if op.scope {
                stack.push((op.code, None));
            }
            let e = &mut conds[p].e;
            match op.code {
                0x12 => e.push(json!(["eq", u16_at(d, 0).map(id), u16_at(d, 2)])),
                0x13 => e.push(json!(["eqid", u16_at(d, 0).map(id), u16_at(d, 2).map(id)])),
                0x14 => {
                    let vals: Vec<u16> = match (u16_at(d, 0), u16_at(d, 2)) {
                        (Some(_), Some(n)) if d.len() >= 4 + 2 * n as usize => (0..n as usize).filter_map(|k| u16_at(d, 4 + 2 * k)).collect(),
                        _ => vec![],
                    };
                    e.push(json!(["in", u16_at(d, 0).map(id), vals]));
                }
                0x40 => e.push(json!(["ref", u16_at(d, 0).map(id)])),
                0x42 => e.push(json!(["const", d.first()])),
                0x43 => e.push(json!(["const", u16_at(d, 0)])),
                0x44 => e.push(json!(["const", u32_at(d, 0)])),
                0x45 => e.push(json!(["const", u64_at(d, 0)])),
                _ => e.push(json!([name])),
            }
            continue;
        }
        pending = None;
        match op.code {
            // VarStore and VarStoreEfi.
            0x24 => {
                if let (Some(vsid), Some(size), Some(name)) = (u16_at(d, 16), u16_at(d, 18), d.get(20..).and_then(nul_name)) {
                    let vs = VarStore { name: Some(name), guid: crate::uefi::guid(&d[..16]).to_lowercase(), size: Some(size as u32) };
                    set_store(&mut fs.stores, vsid, vs);
                }
            }
            0x26 => {
                if let (Some(vsid), Some(_attr)) = (u16_at(d, 0), u32_at(d, 18)) {
                    let size = if d.len() >= 24 { u16_at(d, 22).map(|s| s as u32) } else { None };
                    let name = if d.len() >= 26 { d.get(24..).and_then(nul_name) } else { None };
                    if d.len() < 26 || name.is_some() {
                        set_store(&mut fs.stores, vsid, VarStore { name, guid: crate::uefi::guid(&d[2..18]).to_lowercase(), size });
                    }
                }
            }
            0x01 => {
                if let (Some(fid), Some(title)) = (u16_at(d, 0), u16_at(d, 2)) {
                    let f = id(fid);
                    cur_form = Some(f.clone());
                    if !form_at.contains_key(&f) {
                        form_at.insert(f.clone(), forms.len());
                        forms.push(Form { id: f, title: Some(text(strings, title)), parent: None, prompt: None, cond: vec![], never_shown: false });
                    }
                }
            }
            c if is_condition(c) => {
                conds.push(Pending { t: if c == SUPPRESS { "suppress" } else if c == GRAYOUT { "grayout" } else { "disable" }, e: vec![] });
                pending = Some(conds.len() - 1);
                stack.push((c, pending));
                continue;
            }
            // Ref: a link to another page, which gives that page its parent and prompt.
            0x0F => {
                if let Some(h) = head(d)
                    && d.len() >= 13
                    && let Some(target) = u16_at(d, 11)
                {
                    refs.push((cur_form.clone(), id(target), text(strings, h.prompt), open(&stack, &conds, false)));
                }
            }
            c if is_question(c) => {
                let h = head(d);
                let kind = match c {
                    0x05 => "oneof",
                    0x06 => "check",
                    0x07 => "numeric",
                    0x08 => "password",
                    0x1C => "string",
                    _ => "list",
                };
                // A question whose opcode cannot be read keeps only what the dump showed of it: nothing.
                let rng = if c == 0x05 || c == 0x07 { range(d) } else { None };
                let ok = match c {
                    0x05 | 0x07 => rng.is_some(),
                    0x06 => d.len() >= 12,
                    0x08 => d.len() >= 15,
                    0x1C => d.len() >= 14,
                    _ => d.len() >= 13,
                } && h.is_some();
                let (prompt, help) = h.as_ref().filter(|_| ok).map(|h| (text(strings, h.prompt), text(strings, h.help))).unwrap_or_default();
                let store = h.as_ref().filter(|_| ok).and_then(|h| fs.stores.iter().find(|(v, _)| *v == h.vsid)).and_then(|(_, s)| s.name.clone());
                let (offset, size) = match c {
                    _ if !ok => (None, if c == 0x05 || c == 0x07 { 1 } else if c == 0x1C { 0 } else { 1 }),
                    0x1C => (h.as_ref().map(|h| h.info as u32), 2 * d[12] as u32),
                    0x08 => (None, 1),
                    0x05 | 0x07 => (h.as_ref().map(|h| h.info as u32), rng.map(|r| r.0).unwrap_or(1)),
                    _ => (h.as_ref().map(|h| h.info as u32), 1),
                };
                let (min, max, step) = rng.map(|r| (Some(r.1), Some(r.2), Some(r.3))).unwrap_or((None, None, None));
                let mut it = Item {
                    id: h.as_ref().filter(|_| ok).map(|h| id(h.qid)).unwrap_or_else(|| format!("{key}/None")),
                    form: cur_form.clone(),
                    kind: kind.into(),
                    prompt,
                    help,
                    store,
                    offset,
                    size,
                    options: vec![],
                    default: None,
                    min,
                    max,
                    step,
                    cond: open(&stack, &conds, false).into_iter().map(to_cond).collect(),
                    field: None,
                    route: Route::Readonly,
                    wmi: None,
                    unused_if_zero: None,
                    internal: false,
                    never_shown: false,
                    callback: ok && d.get(10).is_some_and(|f| f & 0x04 != 0),
                    permanent: false,
                };
                if c == 0x06 {
                    it.default = Some(if ok && d[11] & 0x01 != 0 { 1 } else { 0 });
                    it.options = vec![json!([0, "Disabled"]), json!([1, "Enabled"])];
                }
                fs.items.push(it);
                q = Some(fs.items.len() - 1);
            }
            // OneOfOption: an option of the question in scope, with the conditions of its own.
            0x09 => {
                if let Some(k) = q
                    && let (Some(sid), Some(flags)) = (u16_at(d, 0), d.get(2))
                    && let Some(v) = number(&d[3..])
                {
                    let mut opt = vec![json!(v), json!(text(strings, sid))];
                    let item_cond: Vec<Cond> = fs.items[k].cond.clone();
                    let own: Vec<Pending> = open(&stack, &conds, true).into_iter().filter(|c| !item_cond.iter().any(|x| same(x, c))).collect();
                    if !own.is_empty() {
                        opt.push(Value::Array(own.into_iter().map(|c| json!({"t": c.t, "e": c.e})).collect()));
                    }
                    fs.items[k].options.push(Value::Array(opt));
                    if flags & 0x10 != 0 && fs.items[k].default.is_none() {
                        fs.items[k].default = Some(v);
                    }
                }
            }
            // Default: the first numeric default of the question in scope.
            0x5B => {
                if let Some(k) = q
                    && fs.items[k].default.is_none()
                    && let Some(v) = d.get(2..).and_then(number)
                {
                    fs.items[k].default = Some(v);
                }
            }
            _ => {}
        }
        if op.scope {
            stack.push((op.code, None));
        }
    }
    // A page's place is its first link; a link the BIOS never shows counts only when there is no other.
    let refs: Vec<_> = refs.into_iter().map(|(p, c, t, cond)| (p, c, t, cond.into_iter().map(to_cond).collect::<Vec<Cond>>())).collect();
    let (hidden, shown): (Vec<_>, Vec<_>) = refs.into_iter().partition(|r| crate::cond::never_shown(&r.3));
    for (parent, child, prompt, cond) in shown.into_iter().chain(hidden) {
        if let Some(&k) = form_at.get(&child)
            && forms[k].parent.is_none()
            && Some(&child) != parent.as_ref()
        {
            forms[k].parent = parent;
            forms[k].prompt = Some(prompt);
            forms[k].cond = cond;
        }
    }
    fs.forms = forms;
    fs
}

/// A store id declared again replaces the store, in its first place.
fn set_store(stores: &mut Vec<(u16, VarStore)>, id: u16, vs: VarStore) {
    match stores.iter_mut().find(|(v, _)| *v == id) {
        Some(s) => s.1 = vs,
        None => stores.push((id, vs)),
    }
}

fn to_cond(p: Pending) -> Cond {
    Cond { t: p.t.into(), e: p.e }
}

fn same(c: &Cond, p: &Pending) -> bool {
    c.t == p.t && c.e == p.e
}

/// The forms of a module read with its first string package, which has to be in English (en-US).
pub fn module_formset(key: &str, module: &[u8]) -> Result<Formset> {
    let (strings, forms) = packages(module);
    let Some(s) = strings.first() else { bail!("{key}: no string package") };
    if s.language != "en-US" {
        bail!("{key}: the first string package is in {}, not en-US", s.language);
    }
    let Some(ops) = forms.first() else { bail!("{key}: no form package") };
    Ok(formset(key, ops, &s.map))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn line_breaks_in_texts() {
        let m = HashMap::from([(1u16, "Default is 100.\r\n  Second line \nthird".to_string())]);
        assert_eq!(text(&m, 1), "Default is 100. Second line third");
        assert_eq!(text(&m, 9), "InvalidId");
    }

    #[test]
    fn opcodes() {
        // Form 0x10 with title 1 (scoped), End.
        let b = [0x01, 0x86, 0x10, 0x00, 0x01, 0x00, 0x29, 0x02];
        let ops = operations(&b);
        assert_eq!(ops.len(), 2);
        assert!(ops[0].scope && ops[0].code == 0x01 && ops[0].data == [0x10, 0, 1, 0]);
        let s = HashMap::from([(1u16, "Main".to_string())]);
        let f = formset("setup", &ops, &s);
        assert_eq!(f.forms[0].id, "setup/0x10");
        assert_eq!(f.forms[0].title.as_deref(), Some("Main"));
    }
}
