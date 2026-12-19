//! EFI decompression (the "EFI 1.1" variant of the LZ77 + Huffman scheme, as edk2's UefiDecompressLib with
//! version 1, P-bit 4), which ASUS uses for .CMO profile files. Ported from edk2
//! MdePkg/Library/BaseUefiDecompressLib/UefiDecompressLib.c.

use anyhow::{Result, bail};

const BITBUFSIZ: u32 = 32;
const MAXMATCH: usize = 256;
const THRESHOLD: usize = 3;
const CODE_BIT: usize = 16;
const NC: usize = 0xff + MAXMATCH + 2 - THRESHOLD;
const CBIT: u32 = 9;
const MAXPBIT: usize = 5;
const TBIT: u32 = 5;
const MAXNP: usize = (1 << MAXPBIT) - 1;
const NT: usize = CODE_BIT + 3;
const NPT: usize = if NT > MAXNP { NT } else { MAXNP };

struct D<'a> {
    src: &'a [u8],
    inb: usize,
    comp: u32,
    bitbuf: u32,
    subbitbuf: u32,
    bitcount: u32,
    blocksize: u16,
    left: Vec<u16>,
    right: Vec<u16>,
    clen: Vec<u8>,
    ptlen: Vec<u8>,
    ctable: Vec<u16>,
    pttable: Vec<u16>,
    pbit: u32,
    bad: bool,
}

#[derive(Clone, Copy)]
enum Slot {
    Table(usize),
    Left(usize),
    Right(usize),
}

impl D<'_> {
    fn fill(&mut self, mut n: u32) {
        self.bitbuf = ((self.bitbuf as u64) << n) as u32;
        while n > self.bitcount {
            n -= self.bitcount;
            self.bitbuf |= ((self.subbitbuf as u64) << n) as u32;
            if self.comp > 0 {
                self.comp -= 1;
                self.subbitbuf = *self.src.get(self.inb).unwrap_or(&0) as u32;
                self.inb += 1;
            } else {
                self.subbitbuf = 0;
            }
            self.bitcount = 8;
        }
        self.bitcount -= n;
        self.bitbuf |= self.subbitbuf >> self.bitcount;
    }

    fn bits(&mut self, n: u32) -> u32 {
        let out = if n == 0 { 0 } else { self.bitbuf >> (BITBUFSIZ - n) };
        self.fill(n);
        out
    }

    /// Builds a decoding table; false when the code lengths do not form a valid code.
    fn make_table(&mut self, nchar: usize, which_len: bool, tablebits: u32, which_table: bool) -> bool {
        let bitlen: Vec<u8> = if which_len { self.clen[..nchar].to_vec() } else { self.ptlen[..nchar].to_vec() };
        let mut count = [0u16; 17];
        let mut weight = [0u16; 17];
        let mut start = [0u16; 18];
        for &l in &bitlen {
            if l > 16 {
                return false;
            }
            count[l as usize] += 1;
        }
        for i in 1..=16 {
            start[i + 1] = start[i].wrapping_add(count[i].wrapping_shl(16 - i as u32));
        }
        if start[17] != 0 {
            return false;
        }
        let jubits = 16 - tablebits;
        for i in 1..=tablebits as usize {
            start[i] >>= jubits;
            weight[i] = 1u16 << (tablebits - i as u32);
        }
        for i in tablebits as usize + 1..=16 {
            weight[i] = 1u16 << (16 - i);
        }
        let table_len = 1usize << tablebits;
        let mut index = (start[tablebits as usize + 1] >> jubits) as usize;
        if index != 0 {
            while index != table_len {
                self.set(which_table, Slot::Table(index), 0);
                index += 1;
            }
        }
        let mut avail = nchar;
        let mask = 1u32 << (15 - tablebits);
        for (ch, &len) in bitlen.iter().enumerate() {
            let len = len as usize;
            if len == 0 {
                continue;
            }
            let nextcode = start[len].wrapping_add(weight[len]);
            if len <= tablebits as usize {
                if nextcode as usize > table_len {
                    return false;
                }
                for i in start[len]..nextcode {
                    self.set(which_table, Slot::Table(i as usize), ch as u16);
                }
            } else {
                let mut index3 = start[len] as u32;
                let mut p = Slot::Table((index3 >> jubits) as usize);
                let mut k = len - tablebits as usize;
                while k != 0 {
                    if self.get(which_table, p) == 0 {
                        if avail >= 2 * NC - 1 {
                            return false;
                        }
                        self.right[avail] = 0;
                        self.left[avail] = 0;
                        self.set(which_table, p, avail as u16);
                        avail += 1;
                    }
                    let v = self.get(which_table, p) as usize;
                    p = if index3 & mask != 0 { Slot::Right(v) } else { Slot::Left(v) };
                    index3 <<= 1;
                    k -= 1;
                }
                self.set(which_table, p, ch as u16);
            }
            start[len] = nextcode;
        }
        true
    }

    fn get(&self, ctable: bool, s: Slot) -> u16 {
        match s {
            Slot::Table(i) => if ctable { self.ctable[i] } else { self.pttable[i] },
            Slot::Left(i) => self.left[i],
            Slot::Right(i) => self.right[i],
        }
    }

    fn set(&mut self, ctable: bool, s: Slot, v: u16) {
        match s {
            Slot::Table(i) => {
                if ctable {
                    self.ctable[i] = v
                } else {
                    self.pttable[i] = v
                }
            }
            Slot::Left(i) => self.left[i] = v,
            Slot::Right(i) => self.right[i] = v,
        }
    }

    fn walk(&self, mut v: u16, limit: usize, shift: u32) -> u16 {
        let mut mask = 1u32 << (BITBUFSIZ - 1 - shift);
        while v as usize >= limit {
            v = if self.bitbuf & mask != 0 { self.right[v as usize] } else { self.left[v as usize] };
            mask >>= 1;
            if mask == 0 {
                break;
            }
        }
        v
    }

    fn decode_p(&mut self) -> u32 {
        let v = self.pttable[(self.bitbuf >> (BITBUFSIZ - 8)) as usize];
        let v = if v as usize >= MAXNP { self.walk(v, MAXNP, 8) } else { v };
        self.fill(self.ptlen[v as usize] as u32);
        let v = v as u32;
        if v > 1 { (1u32 << (v - 1)) + self.bits(v - 1) } else { v }
    }

    fn read_pt_len(&mut self, nn: usize, nbit: u32, special: usize) -> bool {
        let number = self.bits(nbit) as usize;
        if number == 0 {
            let c = self.bits(nbit) as u16;
            self.pttable.iter_mut().for_each(|x| *x = c);
            self.ptlen[..nn].iter_mut().for_each(|x| *x = 0);
            return true;
        }
        let mut index = 0usize;
        while index < number && index < NPT {
            let mut c = self.bitbuf >> (BITBUFSIZ - 3);
            if c == 7 {
                let mut mask = 1u32 << (BITBUFSIZ - 1 - 3);
                while mask & self.bitbuf != 0 {
                    mask >>= 1;
                    c += 1;
                }
            }
            self.fill(if c < 7 { 3 } else { c - 3 });
            self.ptlen[index] = c as u8;
            index += 1;
            if index == special {
                let mut z = self.bits(2);
                while z > 0 && index < NPT {
                    self.ptlen[index] = 0;
                    index += 1;
                    z -= 1;
                }
            }
        }
        while index < nn {
            self.ptlen[index] = 0;
            index += 1;
        }
        self.make_table(nn, false, 8, false)
    }

    fn read_c_len(&mut self) {
        let number = self.bits(CBIT) as usize;
        if number == 0 {
            let c = self.bits(CBIT) as u16;
            self.clen.iter_mut().for_each(|x| *x = 0);
            self.ctable.iter_mut().for_each(|x| *x = c);
            return;
        }
        let mut index = 0usize;
        while index < number && index < NC {
            let c = self.pttable[(self.bitbuf >> (BITBUFSIZ - 8)) as usize];
            let c = if c as usize >= NT { self.walk(c, NT, 8) } else { c };
            self.fill(self.ptlen[c as usize] as u32);
            if c <= 2 {
                let mut n = match c {
                    0 => 1,
                    1 => self.bits(4) + 3,
                    _ => self.bits(CBIT) + 20,
                };
                while n > 0 && index < NC {
                    self.clen[index] = 0;
                    index += 1;
                    n -= 1;
                }
            } else {
                self.clen[index] = (c - 2) as u8;
                index += 1;
            }
        }
        while index < NC {
            self.clen[index] = 0;
            index += 1;
        }
        if !self.make_table(NC, true, 12, true) {
            self.bad = true;
        }
    }

    fn decode_c(&mut self) -> u16 {
        if self.blocksize == 0 {
            self.blocksize = self.bits(16) as u16;
            if !self.read_pt_len(NT, TBIT, 3) {
                self.bad = true;
                return 0;
            }
            self.read_c_len();
            if self.bad || !self.read_pt_len(MAXNP, self.pbit, usize::MAX) {
                self.bad = true;
                return 0;
            }
        }
        self.blocksize = self.blocksize.wrapping_sub(1);
        let i = self.ctable[(self.bitbuf >> (BITBUFSIZ - 12)) as usize];
        let i = if i as usize >= NC { self.walk(i, NC, 12) } else { i };
        self.fill(self.clen[i as usize] as u32);
        i
    }
}

/// Decompresses an EFI-compressed buffer (8-byte header: compressed size, original size).
pub fn decompress(data: &[u8]) -> Result<Vec<u8>> {
    if data.len() < 8 {
        bail!("not an EFI compressed file");
    }
    let comp = u32::from_le_bytes(data[0..4].try_into().unwrap());
    let orig = u32::from_le_bytes(data[4..8].try_into().unwrap()) as usize;
    if comp as usize + 8 > data.len() || orig > 64 << 20 {
        bail!("not an EFI compressed file (sizes {comp} / {orig})");
    }
    let mut d = D {
        src: &data[8..],
        inb: 0,
        comp,
        bitbuf: 0,
        subbitbuf: 0,
        bitcount: 0,
        blocksize: 0,
        left: vec![0; 2 * NC - 1],
        right: vec![0; 2 * NC - 1],
        clen: vec![0; NC],
        ptlen: vec![0; NPT],
        ctable: vec![0; 4096],
        pttable: vec![0; 256],
        pbit: 4,
        bad: false,
    };
    d.fill(BITBUFSIZ);
    let mut out = Vec::with_capacity(orig);
    while out.len() < orig {
        let c = d.decode_c();
        if d.bad {
            bail!("corrupt EFI compressed data");
        }
        if (c as usize) < 256 {
            out.push(c as u8);
        } else {
            let len = c as usize - (0xff + 1 - THRESHOLD);
            let dist = d.decode_p() as usize + 1;
            if dist > out.len() {
                bail!("corrupt EFI compressed data (distance)");
            }
            let mut from = out.len() - dist;
            for _ in 0..len {
                if out.len() >= orig {
                    break;
                }
                out.push(out[from]);
                from += 1;
            }
        }
    }
    Ok(out)
}
