//! EFI compression (the "EFI 1.1" variant: 8 KiB window, PBIT 4), a port of edk2's EfiCompress.c. ASUS's .CMO
//! profiles are made with it; compressing a decompressed .CMO gives the ASUS file back byte for byte (tests/cmo.rs).
//! Output: compressed size (u32 LE, includes the closing zero byte), original size (u32 LE), the bit stream.

const UINT8_BIT: u32 = 8;
const THRESHOLD: usize = 3;
const WNDBIT: usize = 13;
const WNDSIZ: usize = 1 << WNDBIT;
const MAXMATCH: usize = 256;
const PERC_FLAG: i32 = 0x8000;
const CODE_BIT: usize = 16;
const NIL: usize = 0;
const NC: usize = 255 + MAXMATCH + 2 - THRESHOLD;
const CBIT: u32 = 9;
const NP: usize = WNDBIT + 1;
const PBIT: u32 = 4;
const NT: usize = CODE_BIT + 3;
const TBIT: u32 = 5;
const NPT: usize = if NT > NP { NT } else { NP };
const MAX_HASH_VAL: usize = 3 * WNDSIZ + (WNDSIZ / 512 + 1) * 255;
const BUFSIZ: usize = 16 * 1024;

fn hash(p: usize, c: u8) -> usize {
    p + ((c as usize) << (WNDBIT - 9)) + WNDSIZ * 2
}

struct Enc<'a> {
    src: &'a [u8],
    src_pos: usize,
    dst: Vec<u8>,
    comp_size: u32,
    orig_size: u32,
    // sliding dictionary
    text: Vec<u8>,
    level: Vec<u8>,
    child_count: Vec<u8>,
    position: Vec<i32>, // NODE values incl. PERC_FLAG, kept as the C code's INT16 (sign-extended)
    parent: Vec<usize>,
    prev: Vec<usize>,
    next: Vec<usize>,
    avail: usize,
    pos: usize,
    match_pos: usize,
    match_len: usize,
    remainder: i64,
    // huffman
    buf: Vec<u8>,
    output_pos: usize,
    output_mask: u32,
    cpos: usize,
    c_freq: Vec<u16>,
    p_freq: Vec<u16>,
    t_freq: Vec<u16>,
    c_len: Vec<u8>,
    pt_len: Vec<u8>,
    c_code: Vec<u16>,
    pt_code: Vec<u16>,
    left: Vec<u16>,
    right: Vec<u16>,
    heap: Vec<i32>,
    heap_size: usize,
    len_cnt: [u16; 17],
    depth: i32,
    bit_count: i32,
    sub_bit_buf: u32,
}

/// Sign-extends a 16-bit NODE value, as the C code stores mPosition in INT16.
fn node(v: i32) -> i32 {
    v as i16 as i32
}

impl<'a> Enc<'a> {
    fn new(src: &'a [u8]) -> Self {
        Enc {
            src,
            src_pos: 0,
            dst: Vec::with_capacity(src.len() / 2 + 64),
            comp_size: 0,
            orig_size: 0,
            text: vec![0; WNDSIZ * 2 + MAXMATCH],
            level: vec![0; WNDSIZ + 256],
            child_count: vec![0; WNDSIZ + 256],
            position: vec![0; WNDSIZ + 256],
            parent: vec![0; WNDSIZ * 2],
            prev: vec![0; WNDSIZ * 2],
            next: vec![0; MAX_HASH_VAL + 1],
            avail: 0,
            pos: 0,
            match_pos: 0,
            match_len: 0,
            remainder: 0,
            buf: vec![0; BUFSIZ],
            output_pos: 0,
            output_mask: 0,
            cpos: 0,
            c_freq: vec![0; 2 * NC - 1],
            p_freq: vec![0; 2 * NP - 1],
            t_freq: vec![0; 2 * NT - 1],
            c_len: vec![0; NC],
            pt_len: vec![0; NPT],
            c_code: vec![0; NC],
            pt_code: vec![0; NPT],
            left: vec![0; 2 * NC - 1],
            right: vec![0; 2 * NC - 1],
            heap: vec![0; NC + 1],
            heap_size: 0,
            len_cnt: [0; 17],
            depth: 0,
            bit_count: 0,
            sub_bit_buf: 0,
        }
    }

    fn put_byte(&mut self, b: u8) {
        self.dst.push(b);
        self.comp_size += 1;
    }

    fn put_bits(&mut self, n: u32, x: u32) {
        let mut n = n as i32;
        if n < self.bit_count {
            self.bit_count -= n;
            self.sub_bit_buf |= x.wrapping_shl(self.bit_count as u32);
        } else {
            n -= self.bit_count;
            let t = (self.sub_bit_buf | x.wrapping_shr(n as u32)) as u8;
            self.put_byte(t);
            if n < UINT8_BIT as i32 {
                self.bit_count = UINT8_BIT as i32 - n;
                self.sub_bit_buf = x.wrapping_shl(self.bit_count as u32);
            } else {
                let t = x.wrapping_shr((n - UINT8_BIT as i32) as u32) as u8;
                self.put_byte(t);
                self.bit_count = 2 * UINT8_BIT as i32 - n;
                self.sub_bit_buf = x.wrapping_shl(self.bit_count as u32);
            }
        }
    }

    fn fread(&mut self, at: usize, n: usize) -> usize {
        let take = n.min(self.src.len() - self.src_pos);
        self.text[at..at + take].copy_from_slice(&self.src[self.src_pos..self.src_pos + take]);
        self.src_pos += take;
        self.orig_size += take as u32;
        take
    }

    fn init_slide(&mut self) {
        for i in WNDSIZ..=WNDSIZ + 255 {
            self.level[i] = 1;
            self.position[i] = NIL as i32;
        }
        for i in WNDSIZ..WNDSIZ * 2 {
            self.parent[i] = NIL;
        }
        self.avail = 1;
        for i in 1..WNDSIZ - 1 {
            self.next[i] = i + 1;
        }
        self.next[WNDSIZ - 1] = NIL;
        for i in WNDSIZ * 2..=MAX_HASH_VAL {
            self.next[i] = NIL;
        }
    }

    fn child(&mut self, q: usize, c: u8) -> usize {
        let mut r = self.next[hash(q, c)];
        self.parent[NIL] = q;
        while self.parent[r] != q {
            r = self.next[r];
        }
        r
    }

    fn make_child(&mut self, q: usize, c: u8, r: usize) {
        let h = hash(q, c);
        let t = self.next[h];
        self.next[h] = r;
        self.next[r] = t;
        self.prev[t] = r;
        self.prev[r] = h;
        self.parent[r] = q;
        self.child_count[q] = self.child_count[q].wrapping_add(1);
    }

    fn split(&mut self, old: usize) {
        let new = self.avail;
        self.avail = self.next[new];
        self.child_count[new] = 0;
        let t = self.prev[old];
        self.prev[new] = t;
        self.next[t] = new;
        let t = self.next[old];
        self.next[new] = t;
        self.prev[t] = new;
        self.parent[new] = self.parent[old];
        self.level[new] = self.match_len as u8;
        self.position[new] = node(self.pos as i32);
        let c1 = self.text[self.match_pos + self.match_len];
        self.make_child(new, c1, old);
        let c2 = self.text[self.pos + self.match_len];
        let p = self.pos;
        self.make_child(new, c2, p);
    }

    fn insert_node(&mut self) {
        let mut q;
        let mut r;
        if self.match_len >= 4 {
            self.match_len -= 1;
            r = (self.match_pos + 1) | WNDSIZ;
            loop {
                q = self.parent[r];
                if q != NIL {
                    break;
                }
                r = self.next[r];
            }
            while self.level[q] as usize >= self.match_len {
                r = q;
                q = self.parent[q];
            }
            let mut t = q;
            while self.position[t] < 0 {
                self.position[t] = node(self.pos as i32);
                t = self.parent[t];
            }
            if t < WNDSIZ {
                self.position[t] = node(self.pos as i32 | PERC_FLAG);
            }
        } else {
            q = self.text[self.pos] as usize + WNDSIZ;
            let c = self.text[self.pos + 1];
            r = self.child(q, c);
            if r == NIL {
                let p = self.pos;
                self.make_child(q, c, p);
                self.match_len = 1;
                return;
            }
            self.match_len = 2;
        }
        loop {
            let j;
            if r >= WNDSIZ {
                j = MAXMATCH;
                self.match_pos = r;
            } else {
                j = self.level[r] as usize;
                self.match_pos = (self.position[r] & !PERC_FLAG & 0xFFFF) as usize;
            }
            if self.match_pos >= self.pos {
                self.match_pos -= WNDSIZ;
            }
            let mut t1 = self.pos + self.match_len;
            let mut t2 = self.match_pos + self.match_len;
            while self.match_len < j {
                if self.text[t1] != self.text[t2] {
                    self.split(r);
                    return;
                }
                self.match_len += 1;
                t1 += 1;
                t2 += 1;
            }
            if self.match_len >= MAXMATCH {
                break;
            }
            self.position[r] = node(self.pos as i32);
            q = r;
            let c = self.text[t1];
            r = self.child(q, c);
            if r == NIL {
                let p = self.pos;
                self.make_child(q, c, p);
                return;
            }
            self.match_len += 1;
        }
        let t = self.prev[r];
        self.prev[self.pos] = t;
        self.next[t] = self.pos;
        let t = self.next[r];
        self.next[self.pos] = t;
        self.prev[t] = self.pos;
        self.parent[self.pos] = q;
        self.parent[r] = NIL;
        self.next[r] = self.pos;
    }

    fn delete_node(&mut self) {
        if self.parent[self.pos] == NIL {
            return;
        }
        let r = self.prev[self.pos];
        let s = self.next[self.pos];
        self.next[r] = s;
        self.prev[s] = r;
        let r = self.parent[self.pos];
        self.parent[self.pos] = NIL;
        if r >= WNDSIZ {
            return;
        }
        self.child_count[r] = self.child_count[r].wrapping_sub(1);
        if self.child_count[r] > 1 {
            return;
        }
        let mut t = (self.position[r] & !PERC_FLAG & 0xFFFF) as usize;
        if t >= self.pos {
            t -= WNDSIZ;
        }
        let mut s = t as i32;
        let mut q = self.parent[r];
        let mut u;
        loop {
            u = self.position[q];
            if u & PERC_FLAG == 0 {
                break;
            }
            u &= !PERC_FLAG & 0xFFFF;
            if u >= self.pos as i32 {
                u -= WNDSIZ as i32;
            }
            if u > s {
                s = u;
            }
            self.position[q] = node(s | WNDSIZ as i32);
            q = self.parent[q];
        }
        if q < WNDSIZ {
            if u >= self.pos as i32 {
                u -= WNDSIZ as i32;
            }
            if u > s {
                s = u;
            }
            self.position[q] = node(s | WNDSIZ as i32 | PERC_FLAG);
        }
        // edk2: Child(r, mText[t + mLevel[r]]).
        let c = self.text[t + self.level[r] as usize];
        let s = self.child(r, c);
        let t = self.prev[s];
        let u = self.next[s];
        self.next[t] = u;
        self.prev[u] = t;
        let t = self.prev[r];
        self.next[t] = s;
        self.prev[s] = t;
        let t = self.next[r];
        self.prev[t] = s;
        self.next[s] = t;
        self.parent[s] = self.parent[r];
        self.parent[r] = NIL;
        self.next[r] = self.avail;
        self.avail = r;
    }

    fn get_next_match(&mut self) {
        self.remainder -= 1;
        self.pos += 1;
        if self.pos == WNDSIZ * 2 {
            self.text.copy_within(WNDSIZ..WNDSIZ * 2 + MAXMATCH, 0);
            let n = self.fread(WNDSIZ + MAXMATCH, WNDSIZ);
            self.remainder += n as i64;
            self.pos = WNDSIZ;
        }
        self.delete_node();
        self.insert_node();
    }

    fn output(&mut self, c: usize, p: usize) {
        self.output_mask >>= 1;
        if self.output_mask == 0 {
            self.output_mask = 1 << (UINT8_BIT - 1);
            if self.output_pos >= BUFSIZ - 3 * UINT8_BIT as usize {
                self.send_block();
                self.output_pos = 0;
            }
            self.cpos = self.output_pos;
            self.output_pos += 1;
            self.buf[self.cpos] = 0;
        }
        self.buf[self.output_pos] = c as u8;
        self.output_pos += 1;
        self.c_freq[c] = self.c_freq[c].wrapping_add(1);
        if c >= 1 << UINT8_BIT {
            self.buf[self.cpos] |= self.output_mask as u8;
            self.buf[self.output_pos] = (p >> UINT8_BIT) as u8;
            self.output_pos += 1;
            self.buf[self.output_pos] = p as u8;
            self.output_pos += 1;
            let mut c = 0;
            let mut p = p;
            while p != 0 {
                p >>= 1;
                c += 1;
            }
            self.p_freq[c] = self.p_freq[c].wrapping_add(1);
        }
    }

    fn count_t_freq(&mut self) {
        for i in 0..NT {
            self.t_freq[i] = 0;
        }
        let mut n = NC;
        while n > 0 && self.c_len[n - 1] == 0 {
            n -= 1;
        }
        let mut i = 0;
        while i < n {
            let k = self.c_len[i] as usize;
            i += 1;
            if k == 0 {
                let mut count = 1;
                while i < n && self.c_len[i] == 0 {
                    i += 1;
                    count += 1;
                }
                if count <= 2 {
                    self.t_freq[0] = self.t_freq[0].wrapping_add(count as u16);
                } else if count <= 18 {
                    self.t_freq[1] += 1;
                } else if count == 19 {
                    self.t_freq[0] += 1;
                    self.t_freq[1] += 1;
                } else {
                    self.t_freq[2] += 1;
                }
            } else {
                self.t_freq[k + 2] += 1;
            }
        }
    }

    fn write_pt_len(&mut self, n: usize, nbit: u32, special: i32) {
        let mut n = n;
        while n > 0 && self.pt_len[n - 1] == 0 {
            n -= 1;
        }
        self.put_bits(nbit, n as u32);
        let mut i = 0;
        while i < n {
            let k = self.pt_len[i] as u32;
            i += 1;
            if k <= 6 {
                self.put_bits(3, k);
            } else {
                self.put_bits(k - 3, (1u32 << (k - 3)) - 2);
            }
            if i as i32 == special {
                while i < 6 && self.pt_len[i] == 0 {
                    i += 1;
                }
                self.put_bits(2, ((i as i32 - 3) & 3) as u32);
            }
        }
    }

    fn write_c_len(&mut self) {
        let mut n = NC;
        while n > 0 && self.c_len[n - 1] == 0 {
            n -= 1;
        }
        self.put_bits(CBIT, n as u32);
        let mut i = 0;
        while i < n {
            let k = self.c_len[i] as usize;
            i += 1;
            if k == 0 {
                let mut count = 1u32;
                while i < n && self.c_len[i] == 0 {
                    i += 1;
                    count += 1;
                }
                if count <= 2 {
                    for _ in 0..count {
                        self.put_bits(self.pt_len[0] as u32, self.pt_code[0] as u32);
                    }
                } else if count <= 18 {
                    self.put_bits(self.pt_len[1] as u32, self.pt_code[1] as u32);
                    self.put_bits(4, count - 3);
                } else if count == 19 {
                    self.put_bits(self.pt_len[0] as u32, self.pt_code[0] as u32);
                    self.put_bits(self.pt_len[1] as u32, self.pt_code[1] as u32);
                    self.put_bits(4, 15);
                } else {
                    self.put_bits(self.pt_len[2] as u32, self.pt_code[2] as u32);
                    self.put_bits(CBIT, count - 20);
                }
            } else {
                self.put_bits(self.pt_len[k + 2] as u32, self.pt_code[k + 2] as u32);
            }
        }
    }

    fn encode_c(&mut self, c: usize) {
        self.put_bits(self.c_len[c] as u32, self.c_code[c] as u32);
    }

    fn encode_p(&mut self, p: u32) {
        let mut c = 0usize;
        let mut q = p;
        while q != 0 {
            q >>= 1;
            c += 1;
        }
        self.put_bits(self.pt_len[c] as u32, self.pt_code[c] as u32);
        if c > 1 {
            self.put_bits(c as u32 - 1, p & (0xFFFFu32 >> (17 - c)));
        }
    }

    fn send_block(&mut self) {
        let root = self.make_tree(Which::C);
        let size = self.c_freq[root] as usize;
        self.put_bits(16, size as u32);
        if root >= NC {
            self.count_t_freq();
            let root = self.make_tree(Which::T);
            if root >= NT {
                self.write_pt_len(NT, TBIT, 3);
            } else {
                self.put_bits(TBIT, 0);
                self.put_bits(TBIT, root as u32);
            }
            self.write_c_len();
        } else {
            self.put_bits(TBIT, 0);
            self.put_bits(TBIT, 0);
            self.put_bits(CBIT, 0);
            self.put_bits(CBIT, root as u32);
        }
        let root = self.make_tree(Which::P);
        if root >= NP {
            self.write_pt_len(NP, PBIT, -1);
        } else {
            self.put_bits(PBIT, 0);
            self.put_bits(PBIT, root as u32);
        }
        let mut pos = 0;
        let mut flags: u32 = 0;
        for i in 0..size {
            if i % UINT8_BIT as usize == 0 {
                flags = self.buf[pos] as u32;
                pos += 1;
            } else {
                flags <<= 1;
            }
            if flags & (1 << (UINT8_BIT - 1)) != 0 {
                let c = self.buf[pos] as usize + (1 << UINT8_BIT);
                pos += 1;
                self.encode_c(c);
                let k = ((self.buf[pos] as u32) << UINT8_BIT) + self.buf[pos + 1] as u32;
                pos += 2;
                self.encode_p(k);
            } else {
                let c = self.buf[pos] as usize;
                pos += 1;
                self.encode_c(c);
            }
        }
        for i in 0..NC {
            self.c_freq[i] = 0;
        }
        for i in 0..NP {
            self.p_freq[i] = 0;
        }
    }

    fn freq(&self, w: Which, i: usize) -> u16 {
        match w {
            Which::C => self.c_freq[i],
            Which::P => self.p_freq[i],
            Which::T => self.t_freq[i],
        }
    }

    fn set_freq(&mut self, w: Which, i: usize, v: u16) {
        match w {
            Which::C => self.c_freq[i] = v,
            Which::P => self.p_freq[i] = v,
            Which::T => self.t_freq[i] = v,
        }
    }

    fn down_heap(&mut self, w: Which, mut i: usize) {
        let k = self.heap[i];
        loop {
            let mut j = 2 * i;
            if j > self.heap_size {
                break;
            }
            if j < self.heap_size && self.freq(w, self.heap[j] as usize) > self.freq(w, self.heap[j + 1] as usize) {
                j += 1;
            }
            if self.freq(w, k as usize) <= self.freq(w, self.heap[j] as usize) {
                break;
            }
            self.heap[i] = self.heap[j];
            i = j;
        }
        self.heap[i] = k;
    }

    fn count_len(&mut self, n: usize, i: usize) {
        if i < n {
            let d = if self.depth < 16 { self.depth as usize } else { 16 };
            self.len_cnt[d] = self.len_cnt[d].wrapping_add(1);
        } else {
            self.depth += 1;
            let (l, r) = (self.left[i] as usize, self.right[i] as usize);
            self.count_len(n, l);
            self.count_len(n, r);
            self.depth -= 1;
        }
    }

    /// Builds the Huffman tree of the C, P or T frequencies; fills the matching length and code tables.
    fn make_tree(&mut self, w: Which) -> usize {
        let n = match w {
            Which::C => NC,
            Which::P => NP,
            Which::T => NT,
        };
        let mut avail = n;
        self.heap_size = 0;
        self.heap[1] = 0;
        let mut lens = vec![0u8; n];
        for i in 0..n {
            if self.freq(w, i) != 0 {
                self.heap_size += 1;
                self.heap[self.heap_size] = i as i32;
            }
        }
        if self.heap_size < 2 {
            let r = self.heap[1] as usize;
            match w {
                Which::C => {
                    self.c_len[..n].fill(0);
                    self.c_code[r] = 0;
                }
                _ => {
                    self.pt_len[..n].fill(0);
                    self.pt_code[r] = 0;
                }
            }
            return r;
        }
        let mut i = self.heap_size / 2;
        while i >= 1 {
            self.down_heap(w, i);
            i -= 1;
        }
        let mut sort: Vec<usize> = Vec::with_capacity(n);
        let mut k;
        loop {
            let i = self.heap[1] as usize;
            if i < n {
                sort.push(i);
            }
            self.heap[1] = self.heap[self.heap_size];
            self.heap_size -= 1;
            self.down_heap(w, 1);
            let j = self.heap[1] as usize;
            if j < n {
                sort.push(j);
            }
            k = avail;
            avail += 1;
            let f = self.freq(w, i).wrapping_add(self.freq(w, j));
            self.set_freq(w, k, f);
            self.heap[1] = k as i32;
            self.down_heap(w, 1);
            self.left[k] = i as u16;
            self.right[k] = j as u16;
            if self.heap_size <= 1 {
                break;
            }
        }
        // MakeLen
        self.len_cnt = [0; 17];
        self.depth = 0;
        self.count_len(n, k);
        let mut cum: u32 = 0;
        for i in (1..=16).rev() {
            cum = cum.wrapping_add((self.len_cnt[i] as u32) << (16 - i));
        }
        while cum != 1 << 16 {
            self.len_cnt[16] = self.len_cnt[16].wrapping_sub(1);
            for i in (1..=15).rev() {
                if self.len_cnt[i] != 0 {
                    self.len_cnt[i] -= 1;
                    self.len_cnt[i + 1] += 2;
                    break;
                }
            }
            cum = cum.wrapping_sub(1);
        }
        let mut sp = 0;
        for i in (1..=16).rev() {
            let mut c = self.len_cnt[i] as i32;
            while c > 0 {
                lens[sort[sp]] = i as u8;
                sp += 1;
                c -= 1;
            }
        }
        // MakeCode
        let mut start = [0u16; 18];
        for i in 1..=16 {
            start[i + 1] = start[i].wrapping_add(self.len_cnt[i]).wrapping_shl(1);
        }
        let mut codes = vec![0u16; n];
        for i in 0..n {
            codes[i] = start[lens[i] as usize];
            start[lens[i] as usize] = start[lens[i] as usize].wrapping_add(1);
        }
        match w {
            Which::C => {
                self.c_len[..n].copy_from_slice(&lens);
                self.c_code[..n].copy_from_slice(&codes);
            }
            _ => {
                self.pt_len[..n].copy_from_slice(&lens);
                self.pt_code[..n].copy_from_slice(&codes);
            }
        }
        k
    }

    fn encode(&mut self) {
        self.init_slide();
        // HufEncodeStart
        self.output_pos = 0;
        self.output_mask = 0;
        self.bit_count = UINT8_BIT as i32;
        self.sub_bit_buf = 0;
        self.remainder = self.fread(WNDSIZ, WNDSIZ + MAXMATCH) as i64;
        self.match_len = 0;
        self.pos = WNDSIZ;
        self.insert_node();
        if self.match_len as i64 > self.remainder {
            self.match_len = self.remainder.max(0) as usize;
        }
        while self.remainder > 0 {
            let mut last_len = self.match_len;
            let last_pos = self.match_pos;
            self.get_next_match();
            if self.match_len as i64 > self.remainder {
                self.match_len = self.remainder.max(0) as usize;
            }
            if self.match_len > last_len || last_len < THRESHOLD {
                let c = self.text[self.pos - 1] as usize;
                self.output(c, 0);
            } else {
                let p = (self.pos.wrapping_sub(last_pos).wrapping_sub(2)) & (WNDSIZ - 1);
                self.output(last_len + (256 - THRESHOLD), p);
                loop {
                    last_len -= 1;
                    if last_len == 0 {
                        break;
                    }
                    self.get_next_match();
                }
                if self.match_len as i64 > self.remainder {
                    self.match_len = self.remainder.max(0) as usize;
                }
            }
        }
        // HufEncodeEnd
        self.send_block();
        self.put_bits(UINT8_BIT - 1, 0);
    }
}

#[derive(Clone, Copy)]
enum Which {
    C,
    P,
    T,
}

/// Compresses `src` with EFI compression; the result starts with the 8-byte size header.
pub fn compress(src: &[u8]) -> Vec<u8> {
    let mut e = Enc::new(src);
    e.encode();
    // edk2 writes a null byte after the stream and counts it in the compressed size.
    e.dst.push(0);
    let mut out = Vec::with_capacity(e.dst.len() + 8);
    out.extend_from_slice(&(e.comp_size + 1).to_le_bytes());
    out.extend_from_slice(&e.orig_size.to_le_bytes());
    out.extend_from_slice(&e.dst);
    out
}
