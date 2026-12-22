//! The parts of a UEFI firmware image BiosTuner reads: firmware volumes (PI spec, volume 3), their files and
//! sections, with LZMA-compressed GUID-defined sections and volume image sections opened on the way. ASUS's .CAP is
//! an AMI signed capsule around the flash image; the volumes are found by their "_FVH" signature, so the capsule
//! header needs no parsing of its own.

use anyhow::{Context, Result, bail};

/// EE4E5898-3914-4259-9D6E-DC7BD79403CF: LZMA compressed sections (edk2 LzmaCustomDecompressLib).
const LZMA: &str = "EE4E5898-3914-4259-9D6E-DC7BD79403CF";

pub const SECTION_PE32: u8 = 0x10;
pub const SECTION_RAW: u8 = 0x19;
/// Not a section type: the body of a raw file (FFS type 0x01), which has no sections (AMI keeps NVAR stores there).
pub const RAW_FILE: u8 = 0xF1;

/// A section that holds no other sections, in the order of the image.
#[derive(Clone, Debug)]
pub struct Leaf {
    /// The section type (0x10 PE32, 0x19 raw, ...).
    pub kind: u8,
    /// The GUID of the file the section belongs to.
    pub file: String,
    /// What holds the section: the file's GUID, the GUID of a GUID-defined section, or "section" for a compressed
    /// section (as UEFIExtract names the folders of its dump).
    pub parent: String,
    pub data: Vec<u8>,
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

/// A GUID in its registry form, upper case.
pub fn guid(b: &[u8]) -> String {
    format!(
        "{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}",
        u32::from_le_bytes([b[0], b[1], b[2], b[3]]),
        u16::from_le_bytes([b[4], b[5]]),
        u16::from_le_bytes([b[6], b[7]]),
        b[8],
        b[9],
        b[10],
        b[11],
        b[12],
        b[13],
        b[14],
        b[15]
    )
}

/// Every leaf section of every firmware volume in `image`.
pub fn leaves(image: &[u8]) -> Vec<Leaf> {
    let mut out = Vec::new();
    let mut p = 0;
    while let Some(k) = find(&image[p..], b"_FVH") {
        let start = (p + k).checked_sub(40);
        let len = start.and_then(|s| volume_len(&image[s..]));
        match (start, len) {
            (Some(s), Some(n)) => {
                volume(&image[s..s + n], &mut out);
                p = s + n;
            }
            _ => p += k + 4,
        }
    }
    out
}

fn find(h: &[u8], n: &[u8]) -> Option<usize> {
    h.windows(n.len()).position(|w| w == n)
}

/// The length of the firmware volume at the start of `d`, when its header is sound (signature, lengths, checksum).
fn volume_len(d: &[u8]) -> Option<usize> {
    if d.get(40..44)? != b"_FVH" {
        return None;
    }
    let len = usize::try_from(u64_at(d, 32)?).ok()?;
    let hlen = u16_at(d, 48)? as usize;
    if hlen < 56 || hlen % 2 != 0 || len < hlen || len > d.len() {
        return None;
    }
    let sum = d[..hlen].chunks(2).fold(0u16, |s, c| s.wrapping_add(u16::from_le_bytes([c[0], c[1]])));
    (sum == 0).then_some(len)
}

fn align(x: usize, a: usize) -> usize {
    x.div_ceil(a) * a
}

/// The files of one volume.
fn volume(fv: &[u8], out: &mut Vec<Leaf>) {
    let Some(hlen) = u16_at(fv, 48).map(|h| h as usize) else { return };
    let ext = u16_at(fv, 52).unwrap_or(0) as usize;
    let mut off = if ext != 0 { align(ext + u32_at(fv, ext + 16).unwrap_or(0) as usize, 8) } else { hlen };
    let erased = if fv.get(44).is_some_and(|a| a & 0x08 != 0) { 0xFF } else { 0x00 };
    while off + 24 <= fv.len() {
        let h = &fv[off..];
        if h[..24].iter().all(|b| *b == erased) || h[..16].iter().all(|b| *b == 0xFF) {
            break;
        }
        let attr = h[19];
        let (size, hdr) = if attr & 0x01 != 0 {
            (u64_at(h, 24).and_then(|s| usize::try_from(s).ok()).unwrap_or(0), 32)
        } else {
            (u32::from_le_bytes([h[20], h[21], h[22], 0]) as usize, 24)
        };
        if size < hdr || off + size > fv.len() {
            break;
        }
        let name = guid(&h[..16]);
        let kind = h[18];
        // Raw files and pad files hold no sections; a raw file is kept whole.
        if kind == 0x01 {
            out.push(Leaf { kind: RAW_FILE, file: name.clone(), parent: name.clone(), data: h[hdr..size].to_vec() });
        } else if kind != 0xF0 {
            sections(&h[hdr..size], &name, &name, out);
        }
        off = align(off + size, 8);
    }
}

/// The sections in `d` (the body of a file, or the contents of an encapsulating section).
fn sections(d: &[u8], file: &str, parent: &str, out: &mut Vec<Leaf>) {
    let mut off = 0;
    while off + 4 <= d.len() {
        let s = &d[off..];
        let mut size = u32::from_le_bytes([s[0], s[1], s[2], 0]) as usize;
        let kind = s[3];
        let mut hdr = 4;
        if size == 0xFF_FFFF {
            size = u32_at(s, 4).unwrap_or(0) as usize;
            hdr = 8;
        }
        if size < hdr || off + size > d.len() {
            break;
        }
        let body = &s[hdr..size];
        match kind {
            // Compression section: standard (EFI) compression or none.
            0x01 if body.len() >= 5 => {
                let inner = &body[5..];
                match body[4] {
                    0 => sections(inner, file, "section", out),
                    _ => {
                        if let Ok(x) = crate::efi_decompress::decompress(inner) {
                            sections(&x, file, "section", out);
                        }
                    }
                }
            }
            // GUID-defined section: LZMA is opened, a section that needs no processing is read as it is.
            0x02 if body.len() >= 20 => {
                let g = guid(&body[..16]);
                let data_off = u16_at(body, 16).unwrap_or(0) as usize;
                let attr = u16_at(body, 18).unwrap_or(0);
                let inner = s.get(data_off..size).unwrap_or(&[]);
                if g == LZMA {
                    if let Ok(x) = lzma(inner) {
                        sections(&x, file, &g, out);
                    }
                } else if attr & 0x01 == 0 {
                    sections(inner, file, &g, out);
                }
            }
            // Firmware volume image.
            0x17 => {
                if let Some(n) = volume_len(body) {
                    volume(&body[..n], out);
                }
            }
            _ => out.push(Leaf { kind, file: file.into(), parent: parent.into(), data: body.to_vec() }),
        }
        off = align(off + size, 4);
    }
}

/// edk2's LZMA section: the 13-byte header of the .lzma format (properties, dictionary size, unpacked size) and
/// the stream.
fn lzma(d: &[u8]) -> Result<Vec<u8>> {
    if d.len() < 13 {
        bail!("LZMA section too short");
    }
    let mut out = Vec::new();
    lzma_rs::lzma_decompress(&mut std::io::BufReader::new(d), &mut out).context("LZMA section")?;
    Ok(out)
}

/// The body of the first PE32 section of the first file whose GUID starts with `prefix` (upper case).
pub fn module<'a>(leaves: &'a [Leaf], prefix: &str) -> Option<&'a [u8]> {
    leaves.iter().find(|l| l.kind == SECTION_PE32 && l.file.starts_with(prefix) && l.parent == l.file).map(|l| l.data.as_slice())
}

#[cfg(test)]
mod tests {
    #[test]
    fn guid_text() {
        let b = [0x98, 0x58, 0x4e, 0xee, 0x14, 0x39, 0x59, 0x42, 0x9d, 0x6e, 0xdc, 0x7b, 0xd7, 0x94, 0x03, 0xcf];
        assert_eq!(super::guid(&b), super::LZMA);
    }
}
