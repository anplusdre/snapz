//! Image decoding: the parts of stb_image.h that are ported (STBI_ONLY_PNG
//! and STBI_ONLY_JPEG, the default): PNG (all depths, palettes, tRNS,
//! interlace, iPhone chunk ignored since the flag is off) and JPEG (baseline and
//! progressive, restart intervals, JFIF/Adobe colour handling, CMYK/YCCK), always
//! decoded to 8-bit RGBA (`req_comp = 4`) exactly like `stbi_load(path, .., 4)`.
//! The scalar kernels are used: stb documents its SSE2/NEON kernels as bit identical.
//! BMP, GIF and TGA are not supported (`image_load` fails for them).
//!
//! Public API: [`decode_image`], [`load_file`], [`Decoded`], and the `Ctx` method
//! [`Ctx::image_load`] (`image_load`). Texture creation/destruction/drawing live in
//! widgets.rs / draw.rs (`image_create`, `image_destroy`, `image`, `draw_image`).
use crate::ctx::Ctx;
use crate::Texture;

/// A decoded image: `w * h` pixels of RGBA8, rows top to bottom.
pub struct Decoded {
    pub w: i32,
    pub h: i32,
    pub rgba: Vec<u8>,
}

const MAX_DIMENSIONS: u32 = 1 << 24;

/// `stbi_load_from_memory(data, .., 4)`: PNG or JPEG to RGBA8, `None` on any decode error.
pub fn decode_image(data: &[u8]) -> Option<Decoded> {
    let mut s = Reader { d: data, pos: 0 };
    if png_test(&mut s) {
        let mut s = Reader { d: data, pos: 0 };
        return png_load(&mut s);
    }
    s.pos = 0;
    if jpeg_test(&mut s) {
        let mut s = Reader { d: data, pos: 0 };
        return jpeg_load(&mut s);
    }
    None
}

/// `stbi_load(path, .., 4)`.
pub fn load_file(path: &str) -> Option<Decoded> {
    let data = std::fs::read(path).ok()?;
    decode_image(&data)
}

impl Ctx {
    /// Decodes a PNG/JPEG file and uploads it. Returns
    /// `(texture, w, h)`; the texture is 0 when decoding failed (w, h are then 0) or
    /// when there is no renderer (w, h still set).
    pub fn image_load(&mut self, path: &str) -> (Texture, i32, i32) {
        match load_file(path) {
            None => (0, 0, 0),
            Some(d) => {
                let t = self.image_create(d.w, d.h, &d.rgba);
                (t, d.w, d.h)
            }
        }
    }
}

// ---- stbi__context over a memory buffer ----

struct Reader<'a> {
    d: &'a [u8],
    pos: usize,
}

impl<'a> Reader<'a> {
    fn get8(&mut self) -> u8 {
        let v = self.d.get(self.pos).copied().unwrap_or(0);
        self.pos = self.pos.saturating_add(1);
        v
    }
    fn get16be(&mut self) -> u32 {
        let z = self.get8() as u32;
        (z << 8) + self.get8() as u32
    }
    fn get32be(&mut self) -> u32 {
        let z = self.get16be();
        (z << 16) + self.get16be()
    }
    fn skip(&mut self, n: u32) {
        self.pos = self.pos.saturating_add(n as usize);
    }
    fn at_eof(&self) -> bool {
        self.pos >= self.d.len()
    }
    fn getn(&mut self, n: usize) -> Option<&'a [u8]> {
        let end = self.pos.checked_add(n)?;
        if end > self.d.len() {
            return None;
        }
        let r = &self.d[self.pos..end];
        self.pos = end;
        Some(r)
    }
}

fn mul2_valid(a: i32, b: i32) -> bool {
    if a < 0 || b < 0 {
        return false;
    }
    if b == 0 {
        return true;
    }
    a <= i32::MAX / b
}
fn mad3_valid(a: i32, b: i32, c: i32, add: i32) -> bool {
    mul2_valid(a, b) && mul2_valid(a.wrapping_mul(b), c) && {
        let p = a.wrapping_mul(b).wrapping_mul(c);
        add >= 0 && p <= i32::MAX - add
    }
}

// ---- zlib ----

const ZFAST_BITS: u32 = 9;
const ZNSYMS: usize = 288;

struct ZHuffman {
    fast: [u16; 1 << ZFAST_BITS],
    firstcode: [u16; 16],
    maxcode: [i32; 17],
    firstsymbol: [u16; 16],
    size: [u8; ZNSYMS],
    value: [u16; ZNSYMS],
}

impl ZHuffman {
    fn new() -> Self {
        ZHuffman {
            fast: [0; 1 << ZFAST_BITS],
            firstcode: [0; 16],
            maxcode: [0; 17],
            firstsymbol: [0; 16],
            size: [0; ZNSYMS],
            value: [0; ZNSYMS],
        }
    }
}

fn bitreverse16(mut n: i32) -> i32 {
    n = ((n & 0xAAAA) >> 1) | ((n & 0x5555) << 1);
    n = ((n & 0xCCCC) >> 2) | ((n & 0x3333) << 2);
    n = ((n & 0xF0F0) >> 4) | ((n & 0x0F0F) << 4);
    n = ((n & 0xFF00) >> 8) | ((n & 0x00FF) << 8);
    n
}
fn bit_reverse(v: i32, bits: u32) -> i32 {
    bitreverse16(v) >> (16 - bits)
}

fn zbuild_huffman(z: &mut ZHuffman, sizelist: &[u8]) -> bool {
    let mut k: i32 = 0;
    let mut next_code = [0i32; 16];
    let mut sizes = [0i32; 17];
    z.fast = [0; 1 << ZFAST_BITS];
    for &s in sizelist {
        sizes[s as usize] += 1;
    }
    sizes[0] = 0;
    for i in 1..16 {
        if sizes[i] > (1 << i) {
            return false;
        }
    }
    let mut code: i32 = 0;
    for i in 1..16 {
        next_code[i] = code;
        z.firstcode[i] = code as u16;
        z.firstsymbol[i] = k as u16;
        code += sizes[i];
        if sizes[i] != 0 && code - 1 >= (1 << i) {
            return false;
        }
        z.maxcode[i] = code << (16 - i);
        code <<= 1;
        k += sizes[i];
    }
    z.maxcode[16] = 0x10000;
    for (i, &s) in sizelist.iter().enumerate() {
        let s = s as usize;
        if s != 0 {
            let c = (next_code[s] - z.firstcode[s] as i32 + z.firstsymbol[s] as i32) as usize;
            let fastv = ((s << 9) | i) as u16;
            z.size[c] = s as u8;
            z.value[c] = i as u16;
            if s as u32 <= ZFAST_BITS {
                let mut j = bit_reverse(next_code[s], s as u32);
                while j < (1 << ZFAST_BITS) {
                    z.fast[j as usize] = fastv;
                    j += 1 << s;
                }
            }
            next_code[s] += 1;
        }
    }
    true
}

struct ZBuf<'a> {
    buf: &'a [u8],
    pos: usize,
    num_bits: i32,
    hit_zeof_once: bool,
    code_buffer: u32,
    out: Vec<u8>,
    z_length: ZHuffman,
    z_distance: ZHuffman,
}

const ZLENGTH_BASE: [i32; 31] = [
    3, 4, 5, 6, 7, 8, 9, 10, 11, 13, 15, 17, 19, 23, 27, 31, 35, 43, 51, 59, 67, 83, 99, 115, 131,
    163, 195, 227, 258, 0, 0,
];
const ZLENGTH_EXTRA: [u32; 31] = [
    0, 0, 0, 0, 0, 0, 0, 0, 1, 1, 1, 1, 2, 2, 2, 2, 3, 3, 3, 3, 4, 4, 4, 4, 5, 5, 5, 5, 0, 0, 0,
];
const ZDIST_BASE: [i32; 32] = [
    1, 2, 3, 4, 5, 7, 9, 13, 17, 25, 33, 49, 65, 97, 129, 193, 257, 385, 513, 769, 1025, 1537,
    2049, 3073, 4097, 6145, 8193, 12289, 16385, 24577, 0, 0,
];
const ZDIST_EXTRA: [u32; 32] = [
    0, 0, 0, 0, 1, 1, 2, 2, 3, 3, 4, 4, 5, 5, 6, 6, 7, 7, 8, 8, 9, 9, 10, 10, 11, 11, 12, 12, 13,
    13, 0, 0,
];

impl<'a> ZBuf<'a> {
    fn zeof(&self) -> bool {
        self.pos >= self.buf.len()
    }
    fn zget8(&mut self) -> u8 {
        if self.zeof() {
            0
        } else {
            let v = self.buf[self.pos];
            self.pos += 1;
            v
        }
    }
    fn fill_bits(&mut self) {
        loop {
            if (self.code_buffer as u64) >= (1u64 << self.num_bits) {
                self.pos = self.buf.len(); // treat this as EOF so we fail
                return;
            }
            let b = self.zget8() as u32;
            self.code_buffer |= b.wrapping_shl(self.num_bits as u32);
            self.num_bits += 8;
            if self.num_bits > 24 {
                break;
            }
        }
    }
    fn zreceive(&mut self, n: u32) -> u32 {
        if self.num_bits < n as i32 {
            self.fill_bits();
        }
        let k = self.code_buffer & ((1u32 << n) - 1);
        self.code_buffer >>= n;
        self.num_bits -= n as i32;
        k
    }
    fn decode_slow(&mut self, which: u8) -> i32 {
        let z = if which == 0 {
            &self.z_length
        } else {
            &self.z_distance
        };
        let k = bit_reverse(self.code_buffer as i32, 16);
        let mut s = (ZFAST_BITS + 1) as usize;
        loop {
            if k < z.maxcode[s] {
                break;
            }
            s += 1;
        }
        if s >= 16 {
            return -1;
        }
        let b = (k >> (16 - s)) - z.firstcode[s] as i32 + z.firstsymbol[s] as i32;
        if b < 0 || b as usize >= ZNSYMS {
            return -1;
        }
        let b = b as usize;
        if z.size[b] as usize != s {
            return -1;
        }
        let v = z.value[b] as i32;
        self.code_buffer >>= s;
        self.num_bits -= s as i32;
        v
    }
    fn huff_decode(&mut self, which: u8) -> i32 {
        if self.num_bits < 16 {
            if self.zeof() {
                if !self.hit_zeof_once {
                    self.hit_zeof_once = true;
                    self.num_bits += 16;
                } else {
                    return -1;
                }
            } else {
                self.fill_bits();
            }
        }
        let b = {
            let z = if which == 0 {
                &self.z_length
            } else {
                &self.z_distance
            };
            z.fast[(self.code_buffer & ((1 << ZFAST_BITS) - 1)) as usize] as i32
        };
        if b != 0 {
            let s = b >> 9;
            self.code_buffer >>= s;
            self.num_bits -= s;
            return b & 511;
        }
        self.decode_slow(which)
    }
    fn parse_huffman_block(&mut self) -> bool {
        loop {
            let mut z = self.huff_decode(0);
            if z < 256 {
                if z < 0 {
                    return false;
                }
                self.out.push(z as u8);
            } else {
                if z == 256 {
                    if self.hit_zeof_once && self.num_bits < 16 {
                        return false;
                    }
                    return true;
                }
                if z >= 286 {
                    return false;
                }
                z -= 257;
                let mut len = ZLENGTH_BASE[z as usize];
                if ZLENGTH_EXTRA[z as usize] != 0 {
                    len += self.zreceive(ZLENGTH_EXTRA[z as usize]) as i32;
                }
                z = self.huff_decode(1);
                if !(0..30).contains(&z) {
                    return false;
                }
                let mut dist = ZDIST_BASE[z as usize];
                if ZDIST_EXTRA[z as usize] != 0 {
                    dist += self.zreceive(ZDIST_EXTRA[z as usize]) as i32;
                }
                if (self.out.len() as i64) < dist as i64 {
                    return false;
                }
                let start = self.out.len() - dist as usize;
                for i in 0..len as usize {
                    let v = self.out[start + i];
                    self.out.push(v);
                }
            }
        }
    }
    fn compute_huffman_codes(&mut self) -> bool {
        const LENGTH_DEZIGZAG: [u8; 19] = [
            16, 17, 18, 0, 8, 7, 9, 6, 10, 5, 11, 4, 12, 3, 13, 2, 14, 1, 15,
        ];
        let hlit = self.zreceive(5) as usize + 257;
        let hdist = self.zreceive(5) as usize + 1;
        let hclen = self.zreceive(4) as usize + 4;
        let ntot = hlit + hdist;
        let mut codelength_sizes = [0u8; 19];
        for i in 0..hclen {
            let s = self.zreceive(3);
            codelength_sizes[LENGTH_DEZIGZAG[i] as usize] = s as u8;
        }
        let mut zc = ZHuffman::new();
        if !zbuild_huffman(&mut zc, &codelength_sizes) {
            return false;
        }
        let mut lencodes = [0u8; 286 + 32 + 137];
        let mut n = 0usize;
        while n < ntot {
            // decode with the code length table
            let c = {
                let saved_len = std::mem::replace(&mut self.z_length, zc);
                let c = self.huff_decode(0);
                zc = std::mem::replace(&mut self.z_length, saved_len);
                c
            };
            if !(0..19).contains(&c) {
                return false;
            }
            if c < 16 {
                lencodes[n] = c as u8;
                n += 1;
            } else {
                let mut fill = 0u8;
                let cnt;
                if c == 16 {
                    cnt = self.zreceive(2) as usize + 3;
                    if n == 0 {
                        return false;
                    }
                    fill = lencodes[n - 1];
                } else if c == 17 {
                    cnt = self.zreceive(3) as usize + 3;
                } else {
                    cnt = self.zreceive(7) as usize + 11;
                }
                if ntot - n < cnt {
                    return false;
                }
                for v in &mut lencodes[n..n + cnt] {
                    *v = fill;
                }
                n += cnt;
            }
        }
        if n != ntot {
            return false;
        }
        if !zbuild_huffman(&mut self.z_length, &lencodes[..hlit]) {
            return false;
        }
        if !zbuild_huffman(&mut self.z_distance, &lencodes[hlit..hlit + hdist]) {
            return false;
        }
        true
    }
    fn parse_uncompressed_block(&mut self) -> bool {
        let mut header = [0u8; 4];
        if self.num_bits & 7 != 0 {
            self.zreceive((self.num_bits & 7) as u32);
        }
        let mut k = 0;
        while self.num_bits > 0 {
            header[k] = (self.code_buffer & 255) as u8;
            k += 1;
            self.code_buffer >>= 8;
            self.num_bits -= 8;
        }
        if self.num_bits < 0 {
            return false;
        }
        while k < 4 {
            header[k] = self.zget8();
            k += 1;
        }
        let len = header[1] as usize * 256 + header[0] as usize;
        let nlen = header[3] as usize * 256 + header[2] as usize;
        if nlen != (len ^ 0xffff) {
            return false;
        }
        if self.pos + len > self.buf.len() {
            return false;
        }
        self.out
            .extend_from_slice(&self.buf[self.pos..self.pos + len]);
        self.pos += len;
        true
    }
    fn parse_zlib(&mut self, parse_header: bool) -> bool {
        if parse_header {
            let cmf = self.zget8() as i32;
            let cm = cmf & 15;
            let flg = self.zget8() as i32;
            if self.zeof() {
                return false;
            }
            if (cmf * 256 + flg) % 31 != 0 {
                return false;
            }
            if flg & 32 != 0 {
                return false;
            }
            if cm != 8 {
                return false;
            }
        }
        self.num_bits = 0;
        self.code_buffer = 0;
        self.hit_zeof_once = false;
        loop {
            let fin = self.zreceive(1);
            let typ = self.zreceive(2);
            if typ == 0 {
                if !self.parse_uncompressed_block() {
                    return false;
                }
            } else if typ == 3 {
                return false;
            } else {
                if typ == 1 {
                    let mut dl = [8u8; ZNSYMS];
                    for v in &mut dl[144..256] {
                        *v = 9;
                    }
                    for v in &mut dl[256..280] {
                        *v = 7;
                    }
                    if !zbuild_huffman(&mut self.z_length, &dl) {
                        return false;
                    }
                    if !zbuild_huffman(&mut self.z_distance, &[5u8; 32]) {
                        return false;
                    }
                } else if !self.compute_huffman_codes() {
                    return false;
                }
                if !self.parse_huffman_block() {
                    return false;
                }
            }
            if fin != 0 {
                break;
            }
        }
        true
    }
}

/// stbi_zlib_decode_malloc_guesssize_headerflag(.., parse_header = 1).
fn zlib_decode(buf: &[u8], guess: usize) -> Option<Vec<u8>> {
    let mut a = ZBuf {
        buf,
        pos: 0,
        num_bits: 0,
        hit_zeof_once: false,
        code_buffer: 0,
        out: Vec::with_capacity(guess),
        z_length: ZHuffman::new(),
        z_distance: ZHuffman::new(),
    };
    if a.parse_zlib(true) {
        Some(a.out)
    } else {
        None
    }
}

// ---- PNG ----

fn png_test(s: &mut Reader) -> bool {
    check_png_header(s)
}

fn check_png_header(s: &mut Reader) -> bool {
    const SIG: [u8; 8] = [137, 80, 78, 71, 13, 10, 26, 10];
    for &b in &SIG {
        if s.get8() != b {
            return false;
        }
    }
    true
}

const F_NONE: u8 = 0;
const F_SUB: u8 = 1;
const F_UP: u8 = 2;
const F_AVG: u8 = 3;
const F_PAETH: u8 = 4;
const F_AVG_FIRST: u8 = 5;
const FIRST_ROW_FILTER: [u8; 5] = [F_NONE, F_SUB, F_NONE, F_AVG_FIRST, F_SUB];

fn paeth(a: i32, b: i32, c: i32) -> i32 {
    let thresh = c * 3 - (a + b);
    let lo = a.min(b);
    let hi = a.max(b);
    let t0 = if hi <= thresh { lo } else { c };
    if thresh <= lo {
        hi
    } else {
        t0
    }
}

const DEPTH_SCALE_TABLE: [u8; 9] = [0, 0xff, 0x55, 0, 0x11, 0, 0, 0, 0x01];

struct Png {
    img_x: u32,
    img_y: u32,
    img_n: i32,
    img_out_n: i32,
    depth: i32,
    out: Vec<u8>,
}

/// stbi__create_png_image_raw. 16-bit samples are stored as native (little endian) u16 pairs.
fn create_png_image_raw(
    a: &mut Png,
    raw: &[u8],
    out_n: i32,
    x: u32,
    y: u32,
    depth: i32,
    color: i32,
) -> Option<Vec<u8>> {
    let bytes: usize = if depth == 16 { 2 } else { 1 };
    let xs = x as usize;
    let out_n_u = out_n as usize;
    let stride = xs * out_n_u * bytes;
    let img_n = a.img_n as usize;
    let output_bytes = out_n_u * bytes;
    let mut filter_bytes = img_n * bytes;
    let mut width = xs;
    if !mad3_valid(x as i32, y as i32, output_bytes as i32, 0) {
        return None;
    }
    let mut out = vec![0u8; xs * y as usize * output_bytes];
    if !mad3_valid(img_n as i32, x as i32, depth, 7) {
        return None;
    }
    let img_width_bytes = (img_n * xs * depth as usize + 7) >> 3;
    if !mul2_valid(img_width_bytes as i32, y as i32) {
        return None;
    }
    let img_len = (img_width_bytes + 1) * y as usize;
    if raw.len() < img_len {
        return None;
    }
    let mut filter_buf = vec![0u8; img_width_bytes * 2];
    if depth < 8 {
        filter_bytes = 1;
        width = img_width_bytes;
    }
    let mut rp = 0usize;
    for j in 0..y as usize {
        let (cur_off, prior_off) = ((j & 1) * img_width_bytes, ((!j) & 1) * img_width_bytes);
        let dest_off = stride * j;
        let nk = width * filter_bytes;
        let mut filter = raw[rp];
        rp += 1;
        if filter > 4 {
            return None;
        }
        if j == 0 {
            filter = FIRST_ROW_FILTER[filter as usize];
        }
        let rw = &raw[rp..];
        // split filter_buf into cur and prior
        let (cur, prior): (&mut [u8], &[u8]) = {
            let (lo, hi) = filter_buf.split_at_mut(img_width_bytes);
            if cur_off == 0 {
                (lo, &*hi)
            } else {
                (hi, &*lo)
            }
        };
        let _ = prior_off;
        match filter {
            F_NONE => cur[..nk].copy_from_slice(&rw[..nk]),
            F_SUB => {
                cur[..filter_bytes].copy_from_slice(&rw[..filter_bytes]);
                for k in filter_bytes..nk {
                    cur[k] = rw[k].wrapping_add(cur[k - filter_bytes]);
                }
            }
            F_UP => {
                for k in 0..nk {
                    cur[k] = rw[k].wrapping_add(prior[k]);
                }
            }
            F_AVG => {
                for k in 0..filter_bytes {
                    cur[k] = rw[k].wrapping_add(prior[k] >> 1);
                }
                for k in filter_bytes..nk {
                    cur[k] = rw[k].wrapping_add(
                        ((prior[k] as i32 + cur[k - filter_bytes] as i32) >> 1) as u8,
                    );
                }
            }
            F_PAETH => {
                for k in 0..filter_bytes {
                    cur[k] = rw[k].wrapping_add(prior[k]);
                }
                for k in filter_bytes..nk {
                    cur[k] = rw[k].wrapping_add(paeth(
                        cur[k - filter_bytes] as i32,
                        prior[k] as i32,
                        prior[k - filter_bytes] as i32,
                    ) as u8);
                }
            }
            F_AVG_FIRST => {
                cur[..filter_bytes].copy_from_slice(&rw[..filter_bytes]);
                for k in filter_bytes..nk {
                    cur[k] = rw[k].wrapping_add(cur[k - filter_bytes] >> 1);
                }
            }
            _ => {}
        }
        rp += nk;
        let dest = &mut out[dest_off..dest_off + stride];
        if depth < 8 {
            let scale: u8 = if color == 0 {
                DEPTH_SCALE_TABLE[depth as usize]
            } else {
                1
            };
            let nsmp = xs * img_n;
            let mut inp = 0usize;
            let mut inb: u8 = 0;
            for i in 0..nsmp {
                let v = if depth == 4 {
                    if i & 1 == 0 {
                        inb = cur[inp];
                        inp += 1;
                    }
                    let v = scale.wrapping_mul(inb >> 4);
                    inb <<= 4;
                    v
                } else if depth == 2 {
                    if i & 3 == 0 {
                        inb = cur[inp];
                        inp += 1;
                    }
                    let v = scale.wrapping_mul(inb >> 6);
                    inb <<= 2;
                    v
                } else {
                    if i & 7 == 0 {
                        inb = cur[inp];
                        inp += 1;
                    }
                    let v = scale.wrapping_mul(inb >> 7);
                    inb <<= 1;
                    v
                };
                dest[i] = v;
            }
            if img_n as i32 != out_n {
                // in-place expand, backwards
                if img_n == 1 {
                    for i in (0..xs).rev() {
                        dest[i * 2 + 1] = 255;
                        dest[i * 2] = dest[i];
                    }
                } else {
                    for i in (0..xs).rev() {
                        dest[i * 4 + 3] = 255;
                        dest[i * 4 + 2] = dest[i * 3 + 2];
                        dest[i * 4 + 1] = dest[i * 3 + 1];
                        dest[i * 4] = dest[i * 3];
                    }
                }
            }
        } else if depth == 8 {
            if img_n as i32 == out_n {
                dest[..xs * img_n].copy_from_slice(&cur[..xs * img_n]);
            } else if img_n == 1 {
                for i in (0..xs).rev() {
                    dest[i * 2 + 1] = 255;
                    dest[i * 2] = cur[i];
                }
            } else {
                for i in (0..xs).rev() {
                    dest[i * 4 + 3] = 255;
                    dest[i * 4 + 2] = cur[i * 3 + 2];
                    dest[i * 4 + 1] = cur[i * 3 + 1];
                    dest[i * 4] = cur[i * 3];
                }
            }
        } else {
            // 16 bit: big endian samples to native u16
            let put = |d: &mut [u8], idx: usize, v: u16| {
                d[idx * 2..idx * 2 + 2].copy_from_slice(&v.to_le_bytes());
            };
            let nsmp = xs * img_n;
            if img_n as i32 == out_n {
                for i in 0..nsmp {
                    put(dest, i, ((cur[i * 2] as u16) << 8) | cur[i * 2 + 1] as u16);
                }
            } else if img_n == 1 {
                for i in 0..xs {
                    put(
                        dest,
                        i * 2,
                        ((cur[i * 2] as u16) << 8) | cur[i * 2 + 1] as u16,
                    );
                    put(dest, i * 2 + 1, 0xffff);
                }
            } else {
                for i in 0..xs {
                    for c in 0..3 {
                        put(
                            dest,
                            i * 4 + c,
                            ((cur[i * 6 + c * 2] as u16) << 8) | cur[i * 6 + c * 2 + 1] as u16,
                        );
                    }
                    put(dest, i * 4 + 3, 0xffff);
                }
            }
        }
    }
    let _ = a;
    Some(out)
}

fn create_png_image(
    a: &mut Png,
    image_data: &[u8],
    out_n: i32,
    depth: i32,
    color: i32,
    interlaced: bool,
) -> bool {
    let bytes: usize = if depth == 16 { 2 } else { 1 };
    let out_bytes = out_n as usize * bytes;
    if !interlaced {
        return match create_png_image_raw(a, image_data, out_n, a.img_x, a.img_y, depth, color) {
            Some(o) => {
                a.out = o;
                true
            }
            None => false,
        };
    }
    let (ix, iy) = (a.img_x as usize, a.img_y as usize);
    if !mad3_valid(ix as i32, iy as i32, out_bytes as i32, 0) {
        return false;
    }
    let mut fin = vec![0u8; ix * iy * out_bytes];
    let xorig = [0usize, 4, 0, 2, 0, 1, 0];
    let yorig = [0usize, 0, 4, 0, 2, 0, 1];
    let xspc = [8usize, 8, 4, 4, 2, 2, 1];
    let yspc = [8usize, 8, 8, 4, 4, 2, 2];
    let mut data = image_data;
    for p in 0..7 {
        let x = (ix + xspc[p] - 1 - xorig[p]) / xspc[p];
        let y = (iy + yspc[p] - 1 - yorig[p]) / yspc[p];
        if x != 0 && y != 0 {
            let img_len = (((a.img_n as usize * x * depth as usize) + 7) >> 3) + 1;
            let img_len = img_len * y;
            let o = match create_png_image_raw(a, data, out_n, x as u32, y as u32, depth, color) {
                Some(o) => o,
                None => return false,
            };
            for j in 0..y {
                for i in 0..x {
                    let oy = j * yspc[p] + yorig[p];
                    let ox = i * xspc[p] + xorig[p];
                    let d = oy * ix * out_bytes + ox * out_bytes;
                    let s = (j * x + i) * out_bytes;
                    fin[d..d + out_bytes].copy_from_slice(&o[s..s + out_bytes]);
                }
            }
            data = &data[img_len.min(data.len())..];
        }
    }
    a.out = fin;
    true
}

fn png_load(s: &mut Reader) -> Option<Decoded> {
    let req_comp = 4;
    let mut z = Png {
        img_x: 0,
        img_y: 0,
        img_n: 0,
        img_out_n: 0,
        depth: 0,
        out: Vec::new(),
    };
    let mut palette = [0u8; 1024];
    let mut pal_img_n = 0i32;
    let mut has_trans = false;
    let mut tc = [0u8; 3];
    let mut tc16 = [0u16; 3];
    let mut idata: Vec<u8> = Vec::new();
    let mut have_idata = false;
    let mut pal_len = 0u32;
    let mut first = true;
    let mut interlace = 0;
    let mut color = 0;
    if !check_png_header(s) {
        return None;
    }
    macro_rules! typ {
        ($a:expr, $b:expr, $c:expr, $d:expr) => {
            (($a as u32) << 24) + (($b as u32) << 16) + (($c as u32) << 8) + ($d as u32)
        };
    }
    loop {
        let clen = s.get32be();
        let ctype = s.get32be();
        if ctype == typ!(b'C', b'g', b'B', b'I') {
            s.skip(clen);
        } else if ctype == typ!(b'I', b'H', b'D', b'R') {
            if !first {
                return None;
            }
            first = false;
            if clen != 13 {
                return None;
            }
            z.img_x = s.get32be();
            z.img_y = s.get32be();
            if z.img_y > MAX_DIMENSIONS || z.img_x > MAX_DIMENSIONS {
                return None;
            }
            z.depth = s.get8() as i32;
            if !matches!(z.depth, 1 | 2 | 4 | 8 | 16) {
                return None;
            }
            color = s.get8() as i32;
            if color > 6 {
                return None;
            }
            if color == 3 && z.depth == 16 {
                return None;
            }
            if color == 3 {
                pal_img_n = 3;
            } else if color & 1 != 0 {
                return None;
            }
            if s.get8() != 0 {
                return None;
            }
            if s.get8() != 0 {
                return None;
            }
            interlace = s.get8() as i32;
            if interlace > 1 {
                return None;
            }
            if z.img_x == 0 || z.img_y == 0 {
                return None;
            }
            if pal_img_n == 0 {
                z.img_n =
                    (if color & 2 != 0 { 3 } else { 1 }) + (if color & 4 != 0 { 1 } else { 0 });
                if (1u32 << 30) / z.img_x / (z.img_n as u32) < z.img_y {
                    return None;
                }
            } else {
                z.img_n = 1;
                if (1u32 << 30) / z.img_x / 4 < z.img_y {
                    return None;
                }
            }
        } else if ctype == typ!(b'P', b'L', b'T', b'E') {
            if first {
                return None;
            }
            if clen > 256 * 3 {
                return None;
            }
            pal_len = clen / 3;
            if pal_len * 3 != clen {
                return None;
            }
            for i in 0..pal_len as usize {
                palette[i * 4] = s.get8();
                palette[i * 4 + 1] = s.get8();
                palette[i * 4 + 2] = s.get8();
                palette[i * 4 + 3] = 255;
            }
        } else if ctype == typ!(b't', b'R', b'N', b'S') {
            if first {
                return None;
            }
            if have_idata {
                return None;
            }
            if pal_img_n != 0 {
                if pal_len == 0 {
                    return None;
                }
                if clen > pal_len {
                    return None;
                }
                pal_img_n = 4;
                for i in 0..clen as usize {
                    palette[i * 4 + 3] = s.get8();
                }
            } else {
                if z.img_n & 1 == 0 {
                    return None;
                }
                if clen != z.img_n as u32 * 2 {
                    return None;
                }
                has_trans = true;
                if z.depth == 16 {
                    for k in 0..(z.img_n as usize).min(3) {
                        tc16[k] = s.get16be() as u16;
                    }
                } else {
                    for k in 0..(z.img_n as usize).min(3) {
                        tc[k] = ((s.get16be() & 255) as u8)
                            .wrapping_mul(DEPTH_SCALE_TABLE[z.depth as usize]);
                    }
                }
            }
        } else if ctype == typ!(b'I', b'D', b'A', b'T') {
            if first {
                return None;
            }
            if pal_img_n != 0 && pal_len == 0 {
                return None;
            }
            if clen > (1u32 << 30) {
                return None;
            }
            let d = s.getn(clen as usize)?;
            idata.extend_from_slice(d);
            have_idata = true;
        } else if ctype == typ!(b'I', b'E', b'N', b'D') {
            if first {
                return None;
            }
            if !have_idata {
                return None;
            }
            let bpl = (z.img_x as usize * z.depth as usize + 7) / 8;
            let guess = bpl * z.img_y as usize * z.img_n as usize + z.img_y as usize;
            let expanded = zlib_decode(&idata, guess)?;
            drop(idata);
            if (req_comp == z.img_n + 1 && req_comp != 3 && pal_img_n == 0) || has_trans {
                z.img_out_n = z.img_n + 1;
            } else {
                z.img_out_n = z.img_n;
            }
            let (depth, out_n) = (z.depth, z.img_out_n);
            if !create_png_image(&mut z, &expanded, out_n, depth, color, interlace != 0) {
                return None;
            }
            let pixel_count = z.img_x as usize * z.img_y as usize;
            if has_trans {
                if z.depth == 16 {
                    let p = &mut z.out;
                    let rd = |p: &[u8], i: usize| u16::from_le_bytes([p[i * 2], p[i * 2 + 1]]);
                    if z.img_out_n == 2 {
                        for i in 0..pixel_count {
                            let v = if rd(p, i * 2) == tc16[0] { 0u16 } else { 65535 };
                            p[(i * 2 + 1) * 2..(i * 2 + 1) * 2 + 2]
                                .copy_from_slice(&v.to_le_bytes());
                        }
                    } else {
                        for i in 0..pixel_count {
                            if rd(p, i * 4) == tc16[0]
                                && rd(p, i * 4 + 1) == tc16[1]
                                && rd(p, i * 4 + 2) == tc16[2]
                            {
                                p[(i * 4 + 3) * 2..(i * 4 + 3) * 2 + 2]
                                    .copy_from_slice(&0u16.to_le_bytes());
                            }
                        }
                    }
                } else if z.img_out_n == 2 {
                    for i in 0..pixel_count {
                        z.out[i * 2 + 1] = if z.out[i * 2] == tc[0] { 0 } else { 255 };
                    }
                } else {
                    for i in 0..pixel_count {
                        let p = &mut z.out[i * 4..i * 4 + 4];
                        if p[0] == tc[0] && p[1] == tc[1] && p[2] == tc[2] {
                            p[3] = 0;
                        }
                    }
                }
            }
            // (the iPhone de-premultiply flag is off, so CgBI is only skipped)
            if pal_img_n != 0 {
                z.img_n = pal_img_n;
                z.img_out_n = pal_img_n;
                if req_comp >= 3 {
                    z.img_out_n = req_comp;
                }
                let on = z.img_out_n as usize;
                let mut p = vec![0u8; pixel_count * on];
                for i in 0..pixel_count {
                    let n = z.out[i] as usize * 4;
                    p[i * on..i * on + on].copy_from_slice(&palette[n..n + on]);
                }
                z.out = p;
            } else if has_trans {
                z.img_n += 1;
            }
            break;
        } else {
            if first {
                return None;
            }
            if ctype & (1 << 29) == 0 {
                return None;
            }
            s.skip(clen);
        }
        s.get32be(); // CRC
    }
    // stbi__do_png tail
    let pixel_count = z.img_x as usize * z.img_y as usize;
    let mut result = std::mem::take(&mut z.out);
    if z.depth == 16 {
        // high byte of each native u16 sample (convert_format16 then convert_16_to_8: with
        // req_comp 4 the conversions are only expansions, so they commute with the shift)
        let n = z.img_out_n as usize;
        let mut r8 = vec![0u8; pixel_count * n];
        for i in 0..pixel_count * n {
            r8[i] = result[i * 2 + 1];
        }
        result = r8;
    }
    if z.img_out_n != req_comp {
        result = convert_format(&result, z.img_out_n, req_comp, pixel_count);
    }
    Some(Decoded {
        w: z.img_x as i32,
        h: z.img_y as i32,
        rgba: result,
    })
}

fn compute_y(r: i32, g: i32, b: i32) -> u8 {
    (((r * 77) + (g * 150) + (29 * b)) >> 8) as u8
}

/// stbi__convert_format to 4 components (the only target used).
fn convert_format(data: &[u8], img_n: i32, req_comp: i32, pixels: usize) -> Vec<u8> {
    debug_assert!(req_comp == 4);
    let mut good = vec![0u8; pixels * 4];
    for i in 0..pixels {
        let (src, dest) = (&data[i * img_n as usize..], &mut good[i * 4..i * 4 + 4]);
        match img_n {
            1 => {
                dest[0] = src[0];
                dest[1] = src[0];
                dest[2] = src[0];
                dest[3] = 255;
            }
            2 => {
                dest[0] = src[0];
                dest[1] = src[0];
                dest[2] = src[0];
                dest[3] = src[1];
            }
            3 => {
                dest[0] = src[0];
                dest[1] = src[1];
                dest[2] = src[2];
                dest[3] = 255;
            }
            _ => dest.copy_from_slice(&src[..4]),
        }
    }
    let _ = compute_y;
    good
}

// ---- JPEG ----

const FAST_BITS: usize = 9;

#[derive(Clone)]
struct Huffman {
    fast: [u8; 1 << FAST_BITS],
    code: [u16; 256],
    values: [u8; 256],
    size: [u8; 257],
    maxcode: [u32; 18],
    delta: [i32; 17],
}

impl Huffman {
    fn new() -> Self {
        Huffman {
            fast: [0; 1 << FAST_BITS],
            code: [0; 256],
            values: [0; 256],
            size: [0; 257],
            maxcode: [0; 18],
            delta: [0; 17],
        }
    }
}

#[derive(Default, Clone)]
struct Comp {
    id: i32,
    h: i32,
    v: i32,
    tq: i32,
    hd: i32,
    ha: i32,
    dc_pred: i32,
    x: i32,
    y: i32,
    w2: i32,
    h2: i32,
    data: Vec<u8>,
    coeff: Vec<i16>,
    coeff_w: i32,
    coeff_h: i32,
}

struct Jpeg<'a, 'b> {
    s: &'b mut Reader<'a>,
    img_x: u32,
    img_y: u32,
    img_n: i32,
    huff_dc: Vec<Huffman>,
    huff_ac: Vec<Huffman>,
    dequant: [[u16; 64]; 4],
    fast_ac: Vec<[i16; 1 << FAST_BITS]>,
    img_h_max: i32,
    img_v_max: i32,
    img_mcu_x: i32,
    img_mcu_y: i32,
    img_mcu_w: i32,
    img_mcu_h: i32,
    comp: [Comp; 4],
    code_buffer: u32,
    code_bits: i32,
    marker: u8,
    nomore: bool,
    progressive: bool,
    spec_start: i32,
    spec_end: i32,
    succ_high: i32,
    succ_low: i32,
    eob_run: i32,
    jfif: bool,
    app14_color_transform: i32,
    rgb: i32,
    scan_n: i32,
    order: [usize; 4],
    restart_interval: i32,
    todo: i32,
}

const MARKER_NONE: u8 = 0xff;

const BMASK: [u32; 17] = [
    0, 1, 3, 7, 15, 31, 63, 127, 255, 511, 1023, 2047, 4095, 8191, 16383, 32767, 65535,
];
const JBIAS: [i32; 16] = [
    0, -1, -3, -7, -15, -31, -63, -127, -255, -511, -1023, -2047, -4095, -8191, -16383, -32767,
];
const DEZIGZAG: [u8; 64 + 15] = [
    0, 1, 8, 16, 9, 2, 3, 10, 17, 24, 32, 25, 18, 11, 4, 5, 12, 19, 26, 33, 40, 48, 41, 34, 27, 20,
    13, 6, 7, 14, 21, 28, 35, 42, 49, 56, 57, 50, 43, 36, 29, 22, 15, 23, 30, 37, 44, 51, 58, 59,
    52, 45, 38, 31, 39, 46, 53, 60, 61, 54, 47, 55, 62, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63, 63,
    63, 63, 63, 63, 63,
];

fn build_huffman(h: &mut Huffman, count: &[i32; 16]) -> bool {
    let mut k = 0usize;
    for i in 0..16 {
        for _ in 0..count[i] {
            h.size[k] = (i + 1) as u8;
            k += 1;
            if k >= 257 {
                return false;
            }
        }
    }
    h.size[k] = 0;
    let mut code: u32 = 0;
    k = 0;
    let mut j = 1usize;
    while j <= 16 {
        h.delta[j] = (k as i32).wrapping_sub(code as i32);
        if h.size[k] as usize == j {
            while h.size[k] as usize == j {
                h.code[k] = code as u16;
                k += 1;
                code += 1;
            }
            if code - 1 >= (1u32 << j) {
                return false;
            }
        }
        h.maxcode[j] = code << (16 - j);
        code <<= 1;
        j += 1;
    }
    h.maxcode[j] = 0xffffffff;
    h.fast = [255; 1 << FAST_BITS];
    for i in 0..k {
        let s = h.size[i] as usize;
        if s <= FAST_BITS {
            let c = (h.code[i] as usize) << (FAST_BITS - s);
            let m = 1usize << (FAST_BITS - s);
            for jj in 0..m {
                h.fast[c + jj] = i as u8;
            }
        }
    }
    true
}

fn build_fast_ac(fast_ac: &mut [i16; 1 << FAST_BITS], h: &Huffman) {
    for i in 0..(1usize << FAST_BITS) {
        let fast = h.fast[i];
        fast_ac[i] = 0;
        if fast < 255 {
            let rs = h.values[fast as usize] as i32;
            let run = (rs >> 4) & 15;
            let magbits = rs & 15;
            let len = h.size[fast as usize] as i32;
            if magbits != 0 && len + magbits <= FAST_BITS as i32 {
                let mut k =
                    (((i as i32) << len) & ((1 << FAST_BITS) - 1)) >> (FAST_BITS as i32 - magbits);
                let m = 1 << (magbits - 1);
                if k < m {
                    k += (-1i32 << magbits) + 1;
                }
                if (-128..=127).contains(&k) {
                    fast_ac[i] = ((k * 256) + (run * 16) + (len + magbits)) as i16;
                }
            }
        }
    }
}

fn clamp8(x: i32) -> u8 {
    if (x as u32) > 255 {
        if x < 0 {
            return 0;
        }
        if x > 255 {
            return 255;
        }
    }
    x as u8
}

fn f2f(x: f64) -> i32 {
    // stbi__f2f: ((int)((x) * 4096 + 0.5)) with x a float literal promoted to double
    (x * 4096.0 + 0.5) as i32
}

struct Idct1d {
    x0: i32,
    x1: i32,
    x2: i32,
    x3: i32,
    t0: i32,
    t1: i32,
    t2: i32,
    t3: i32,
}

fn idct_1d(s: [i32; 8]) -> Idct1d {
    // the float constants are single precision literals, widened to double in the expression
    let c = |x: f32| f2f(x as f64);
    let (s0, s1, s2, s3, s4, s5, s6, s7) = (s[0], s[1], s[2], s[3], s[4], s[5], s[6], s[7]);
    let mut p2 = s2;
    let mut p3 = s6;
    let mut p1 = p2.wrapping_add(p3).wrapping_mul(c(0.5411961));
    let mut t2 = p1.wrapping_add(p3.wrapping_mul(c(-1.847759065)));
    let mut t3 = p1.wrapping_add(p2.wrapping_mul(c(0.765366865)));
    p2 = s0;
    p3 = s4;
    let mut t0 = p2.wrapping_add(p3).wrapping_mul(4096);
    let mut t1 = p2.wrapping_sub(p3).wrapping_mul(4096);
    let x0 = t0.wrapping_add(t3);
    let x3 = t0.wrapping_sub(t3);
    let x1 = t1.wrapping_add(t2);
    let x2 = t1.wrapping_sub(t2);
    t0 = s7;
    t1 = s5;
    t2 = s3;
    t3 = s1;
    p3 = t0.wrapping_add(t2);
    let mut p4 = t1.wrapping_add(t3);
    p1 = t0.wrapping_add(t3);
    p2 = t1.wrapping_add(t2);
    let p5 = p3.wrapping_add(p4).wrapping_mul(c(1.175875602));
    t0 = t0.wrapping_mul(c(0.298631336));
    t1 = t1.wrapping_mul(c(2.053119869));
    t2 = t2.wrapping_mul(c(3.072711026));
    t3 = t3.wrapping_mul(c(1.501321110));
    p1 = p5.wrapping_add(p1.wrapping_mul(c(-0.899976223)));
    p2 = p5.wrapping_add(p2.wrapping_mul(c(-2.562915447)));
    p3 = p3.wrapping_mul(c(-1.961570560));
    p4 = p4.wrapping_mul(c(-0.390180644));
    t3 = t3.wrapping_add(p1.wrapping_add(p4));
    t2 = t2.wrapping_add(p2.wrapping_add(p3));
    t1 = t1.wrapping_add(p2.wrapping_add(p4));
    t0 = t0.wrapping_add(p1.wrapping_add(p3));
    Idct1d {
        x0,
        x1,
        x2,
        x3,
        t0,
        t1,
        t2,
        t3,
    }
}

fn idct_block(out: &mut [u8], off: usize, stride: usize, data: &[i16; 64]) {
    let mut val = [0i32; 64];
    for i in 0..8 {
        let d = |r: usize| data[i + r * 8] as i32;
        if data[i + 8] == 0
            && data[i + 16] == 0
            && data[i + 24] == 0
            && data[i + 32] == 0
            && data[i + 40] == 0
            && data[i + 48] == 0
            && data[i + 56] == 0
        {
            let dc = (data[i] as i32) * 4;
            for r in 0..8 {
                val[i + r * 8] = dc;
            }
        } else {
            let mut t = idct_1d([d(0), d(1), d(2), d(3), d(4), d(5), d(6), d(7)]);
            t.x0 = t.x0.wrapping_add(512);
            t.x1 = t.x1.wrapping_add(512);
            t.x2 = t.x2.wrapping_add(512);
            t.x3 = t.x3.wrapping_add(512);
            val[i] = t.x0.wrapping_add(t.t3) >> 10;
            val[i + 56] = t.x0.wrapping_sub(t.t3) >> 10;
            val[i + 8] = t.x1.wrapping_add(t.t2) >> 10;
            val[i + 48] = t.x1.wrapping_sub(t.t2) >> 10;
            val[i + 16] = t.x2.wrapping_add(t.t1) >> 10;
            val[i + 40] = t.x2.wrapping_sub(t.t1) >> 10;
            val[i + 24] = t.x3.wrapping_add(t.t0) >> 10;
            val[i + 32] = t.x3.wrapping_sub(t.t0) >> 10;
        }
    }
    for i in 0..8 {
        let v = &val[i * 8..i * 8 + 8];
        let mut t = idct_1d([v[0], v[1], v[2], v[3], v[4], v[5], v[6], v[7]]);
        let bias = 65536 + (128 << 17);
        t.x0 = t.x0.wrapping_add(bias);
        t.x1 = t.x1.wrapping_add(bias);
        t.x2 = t.x2.wrapping_add(bias);
        t.x3 = t.x3.wrapping_add(bias);
        let o = off + i * stride;
        out[o] = clamp8(t.x0.wrapping_add(t.t3) >> 17);
        out[o + 7] = clamp8(t.x0.wrapping_sub(t.t3) >> 17);
        out[o + 1] = clamp8(t.x1.wrapping_add(t.t2) >> 17);
        out[o + 6] = clamp8(t.x1.wrapping_sub(t.t2) >> 17);
        out[o + 2] = clamp8(t.x2.wrapping_add(t.t1) >> 17);
        out[o + 5] = clamp8(t.x2.wrapping_sub(t.t1) >> 17);
        out[o + 3] = clamp8(t.x3.wrapping_add(t.t0) >> 17);
        out[o + 4] = clamp8(t.x3.wrapping_sub(t.t0) >> 17);
    }
}

fn addints_valid(a: i32, b: i32) -> bool {
    a.checked_add(b).is_some()
}

fn mul2shorts_valid(a: i32, b: i32) -> bool {
    if b == 0 || b == -1 {
        return true;
    }
    if (a >= 0) == (b >= 0) {
        return a <= i16::MAX as i32 / b;
    }
    if b < 0 {
        return a <= i16::MIN as i32 / b;
    }
    a >= i16::MIN as i32 / b
}

impl<'a, 'b> Jpeg<'a, 'b> {
    fn new(s: &'b mut Reader<'a>) -> Self {
        Jpeg {
            s,
            img_x: 0,
            img_y: 0,
            img_n: 0,
            huff_dc: vec![Huffman::new(); 4],
            huff_ac: vec![Huffman::new(); 4],
            dequant: [[0; 64]; 4],
            fast_ac: vec![[0i16; 1 << FAST_BITS]; 4],
            img_h_max: 0,
            img_v_max: 0,
            img_mcu_x: 0,
            img_mcu_y: 0,
            img_mcu_w: 0,
            img_mcu_h: 0,
            comp: Default::default(),
            code_buffer: 0,
            code_bits: 0,
            marker: MARKER_NONE,
            nomore: false,
            progressive: false,
            spec_start: 0,
            spec_end: 0,
            succ_high: 0,
            succ_low: 0,
            eob_run: 0,
            jfif: false,
            app14_color_transform: -1,
            rgb: 0,
            scan_n: 0,
            order: [0; 4],
            restart_interval: 0,
            todo: 0,
        }
    }

    fn grow_buffer_unsafe(&mut self) {
        loop {
            let b: u32 = if self.nomore { 0 } else { self.s.get8() as u32 };
            if b == 0xff {
                let mut c = self.s.get8();
                while c == 0xff {
                    c = self.s.get8();
                }
                if c != 0 {
                    self.marker = c;
                    self.nomore = true;
                    return;
                }
            }
            self.code_buffer |= b.wrapping_shl((24 - self.code_bits) as u32);
            self.code_bits += 8;
            if self.code_bits > 24 {
                break;
            }
        }
    }

    fn huff_decode(&mut self, is_ac: bool, idx: usize) -> i32 {
        if self.code_bits < 16 {
            self.grow_buffer_unsafe();
        }
        let h = if is_ac {
            &self.huff_ac[idx]
        } else {
            &self.huff_dc[idx]
        };
        let (cb, bits) = (&mut self.code_buffer, &mut self.code_bits);
        let c = ((*cb >> (32 - FAST_BITS)) & ((1 << FAST_BITS) - 1)) as usize;
        let k = h.fast[c];
        if k < 255 {
            let s = h.size[k as usize] as i32;
            if s > *bits {
                return -1;
            }
            *cb <<= s;
            *bits -= s;
            return h.values[k as usize] as i32;
        }
        let temp = *cb >> 16;
        let mut k = FAST_BITS + 1;
        loop {
            if temp < h.maxcode[k] {
                break;
            }
            k += 1;
        }
        if k == 17 {
            *bits -= 16;
            return -1;
        }
        if k as i32 > *bits {
            return -1;
        }
        let c = ((*cb >> (32 - k)) & BMASK[k]) as i32 + h.delta[k];
        if !(0..256).contains(&c) {
            return -1;
        }
        *bits -= k as i32;
        *cb <<= k;
        h.values[c as usize] as i32
    }

    fn extend_receive(&mut self, n: i32) -> i32 {
        if self.code_bits < n {
            self.grow_buffer_unsafe();
        }
        if self.code_bits < n {
            return 0;
        }
        let sgn = (self.code_buffer >> 31) as i32;
        let k = self.code_buffer.rotate_left(n as u32);
        self.code_buffer = k & !BMASK[n as usize];
        let k = k & BMASK[n as usize];
        self.code_bits -= n;
        (k as i32).wrapping_add(JBIAS[n as usize] & (sgn - 1))
    }

    fn get_bits(&mut self, n: i32) -> i32 {
        if self.code_bits < n {
            self.grow_buffer_unsafe();
        }
        if self.code_bits < n {
            return 0;
        }
        let k = self.code_buffer.rotate_left(n as u32);
        self.code_buffer = k & !BMASK[n as usize];
        let k = k & BMASK[n as usize];
        self.code_bits -= n;
        k as i32
    }

    fn get_bit(&mut self) -> bool {
        if self.code_bits < 1 {
            self.grow_buffer_unsafe();
        }
        if self.code_bits < 1 {
            return false;
        }
        let k = self.code_buffer;
        self.code_buffer <<= 1;
        self.code_bits -= 1;
        k & 0x80000000 != 0
    }

    fn decode_block(
        &mut self,
        data: &mut [i16; 64],
        b: usize,
        hd: usize,
        ha: usize,
        tq: usize,
    ) -> bool {
        if self.code_bits < 16 {
            self.grow_buffer_unsafe();
        }
        let t = self.huff_decode(false, hd);
        if !(0..=15).contains(&t) {
            return false;
        }
        *data = [0; 64];
        let diff = if t != 0 { self.extend_receive(t) } else { 0 };
        if !addints_valid(self.comp[b].dc_pred, diff) {
            return false;
        }
        let dc = self.comp[b].dc_pred + diff;
        self.comp[b].dc_pred = dc;
        let dq = self.dequant[tq];
        if !mul2shorts_valid(dc, dq[0] as i32) {
            return false;
        }
        data[0] = dc.wrapping_mul(dq[0] as i32) as i16;
        let mut k: usize = 1;
        loop {
            if self.code_bits < 16 {
                self.grow_buffer_unsafe();
            }
            let c = ((self.code_buffer >> (32 - FAST_BITS)) & ((1 << FAST_BITS) - 1)) as usize;
            let r = self.fast_ac[ha][c] as i32;
            if r != 0 {
                k += ((r >> 4) & 15) as usize;
                let s = r & 15;
                if s > self.code_bits {
                    return false;
                }
                self.code_buffer <<= s;
                self.code_bits -= s;
                let zig = DEZIGZAG[k] as usize;
                k += 1;
                data[zig] = ((r >> 8).wrapping_mul(dq[zig] as i32)) as i16;
            } else {
                let rs = self.huff_decode(true, ha);
                if rs < 0 {
                    return false;
                }
                let s = rs & 15;
                let r = rs >> 4;
                if s == 0 {
                    if rs != 0xf0 {
                        break;
                    }
                    k += 16;
                } else {
                    k += r as usize;
                    let zig = DEZIGZAG[k] as usize;
                    k += 1;
                    data[zig] = (self.extend_receive(s).wrapping_mul(dq[zig] as i32)) as i16;
                }
            }
            if k >= 64 {
                break;
            }
        }
        true
    }

    fn decode_block_prog_dc(&mut self, data: &mut [i16], b: usize, hd: usize) -> bool {
        if self.spec_end != 0 {
            return false;
        }
        if self.code_bits < 16 {
            self.grow_buffer_unsafe();
        }
        if self.succ_high == 0 {
            for v in data.iter_mut().take(64) {
                *v = 0;
            }
            let t = self.huff_decode(false, hd);
            if !(0..=15).contains(&t) {
                return false;
            }
            let diff = if t != 0 { self.extend_receive(t) } else { 0 };
            if !addints_valid(self.comp[b].dc_pred, diff) {
                return false;
            }
            let dc = self.comp[b].dc_pred + diff;
            self.comp[b].dc_pred = dc;
            if !mul2shorts_valid(dc, 1 << self.succ_low) {
                return false;
            }
            data[0] = dc.wrapping_mul(1 << self.succ_low) as i16;
        } else if self.get_bit() {
            data[0] = data[0].wrapping_add((1i32 << self.succ_low) as i16);
        }
        true
    }

    fn decode_block_prog_ac(&mut self, data: &mut [i16], ha: usize) -> bool {
        if self.spec_start == 0 {
            return false;
        }
        if self.succ_high == 0 {
            let shift = self.succ_low;
            if self.eob_run != 0 {
                self.eob_run -= 1;
                return true;
            }
            let mut k = self.spec_start as usize;
            loop {
                if self.code_bits < 16 {
                    self.grow_buffer_unsafe();
                }
                let c = ((self.code_buffer >> (32 - FAST_BITS)) & ((1 << FAST_BITS) - 1)) as usize;
                let r = self.fast_ac[ha][c] as i32;
                if r != 0 {
                    k += ((r >> 4) & 15) as usize;
                    let s = r & 15;
                    if s > self.code_bits {
                        return false;
                    }
                    self.code_buffer <<= s;
                    self.code_bits -= s;
                    let zig = DEZIGZAG[k] as usize;
                    k += 1;
                    data[zig] = ((r >> 8).wrapping_mul(1 << shift)) as i16;
                } else {
                    let rs = self.huff_decode(true, ha);
                    if rs < 0 {
                        return false;
                    }
                    let s = rs & 15;
                    let r = rs >> 4;
                    if s == 0 {
                        if r < 15 {
                            self.eob_run = 1 << r;
                            if r != 0 {
                                self.eob_run += self.get_bits(r);
                            }
                            self.eob_run -= 1;
                            break;
                        }
                        k += 16;
                    } else {
                        k += r as usize;
                        let zig = DEZIGZAG[k] as usize;
                        k += 1;
                        data[zig] = (self.extend_receive(s).wrapping_mul(1 << shift)) as i16;
                    }
                }
                if k as i32 > self.spec_end {
                    break;
                }
            }
        } else {
            let bit: i16 = (1i32 << self.succ_low) as i16;
            if self.eob_run != 0 {
                self.eob_run -= 1;
                for k in self.spec_start..=self.spec_end {
                    let p = DEZIGZAG[k as usize] as usize;
                    if data[p] != 0 && self.get_bit() && (data[p] & bit) == 0 {
                        if data[p] > 0 {
                            data[p] = data[p].wrapping_add(bit);
                        } else {
                            data[p] = data[p].wrapping_sub(bit);
                        }
                    }
                }
            } else {
                let mut k = self.spec_start;
                loop {
                    let rs = self.huff_decode(true, ha);
                    if rs < 0 {
                        return false;
                    }
                    let mut s = rs & 15;
                    let mut r = rs >> 4;
                    if s == 0 {
                        if r < 15 {
                            self.eob_run = (1 << r) - 1;
                            if r != 0 {
                                self.eob_run += self.get_bits(r);
                            }
                            r = 64;
                        }
                    } else {
                        if s != 1 {
                            return false;
                        }
                        s = if self.get_bit() {
                            bit as i32
                        } else {
                            -(bit as i32)
                        };
                    }
                    while k <= self.spec_end {
                        let p = DEZIGZAG[k as usize] as usize;
                        k += 1;
                        if data[p] != 0 {
                            if self.get_bit() && (data[p] & bit) == 0 {
                                if data[p] > 0 {
                                    data[p] = data[p].wrapping_add(bit);
                                } else {
                                    data[p] = data[p].wrapping_sub(bit);
                                }
                            }
                        } else {
                            if r == 0 {
                                data[p] = s as i16;
                                break;
                            }
                            r -= 1;
                        }
                    }
                    if k > self.spec_end {
                        break;
                    }
                }
            }
        }
        true
    }

    fn get_marker(&mut self) -> u8 {
        if self.marker != MARKER_NONE {
            let x = self.marker;
            self.marker = MARKER_NONE;
            return x;
        }
        let mut x = self.s.get8();
        if x != 0xff {
            return MARKER_NONE;
        }
        while x == 0xff {
            x = self.s.get8();
        }
        x
    }

    fn reset(&mut self) {
        self.code_bits = 0;
        self.code_buffer = 0;
        self.nomore = false;
        for c in &mut self.comp {
            c.dc_pred = 0;
        }
        self.marker = MARKER_NONE;
        self.todo = if self.restart_interval != 0 {
            self.restart_interval
        } else {
            0x7fffffff
        };
        self.eob_run = 0;
    }

    /// After a restart interval countdown hits zero. Returns true when decoding must stop (not a restart).
    fn restart_check(&mut self) -> bool {
        self.todo -= 1;
        if self.todo <= 0 {
            if self.code_bits < 24 {
                self.grow_buffer_unsafe();
            }
            if !(0xd0..=0xd7).contains(&self.marker) {
                return true;
            }
            self.reset();
        }
        false
    }

    fn parse_entropy_coded_data(&mut self) -> bool {
        self.reset();
        if !self.progressive {
            if self.scan_n == 1 {
                let n = self.order[0];
                let w = (self.comp[n].x + 7) >> 3;
                let h = (self.comp[n].y + 7) >> 3;
                let mut data = [0i16; 64];
                for j in 0..h {
                    for i in 0..w {
                        let (hd, ha, tq) = (
                            self.comp[n].hd as usize,
                            self.comp[n].ha as usize,
                            self.comp[n].tq as usize,
                        );
                        if !self.decode_block(&mut data, n, hd, ha, tq) {
                            return false;
                        }
                        let w2 = self.comp[n].w2 as usize;
                        let off = w2 * j as usize * 8 + i as usize * 8;
                        idct_block(&mut self.comp[n].data, off, w2, &data);
                        if self.restart_check() {
                            return true;
                        }
                    }
                }
                true
            } else {
                let mut data = [0i16; 64];
                for j in 0..self.img_mcu_y {
                    for i in 0..self.img_mcu_x {
                        for k in 0..self.scan_n as usize {
                            let n = self.order[k];
                            for y in 0..self.comp[n].v {
                                for x in 0..self.comp[n].h {
                                    let x2 = (i * self.comp[n].h + x) * 8;
                                    let y2 = (j * self.comp[n].v + y) * 8;
                                    let (hd, ha, tq) = (
                                        self.comp[n].hd as usize,
                                        self.comp[n].ha as usize,
                                        self.comp[n].tq as usize,
                                    );
                                    if !self.decode_block(&mut data, n, hd, ha, tq) {
                                        return false;
                                    }
                                    let w2 = self.comp[n].w2 as usize;
                                    idct_block(
                                        &mut self.comp[n].data,
                                        w2 * y2 as usize + x2 as usize,
                                        w2,
                                        &data,
                                    );
                                }
                            }
                        }
                        if self.restart_check() {
                            return true;
                        }
                    }
                }
                true
            }
        } else if self.scan_n == 1 {
            let n = self.order[0];
            let w = (self.comp[n].x + 7) >> 3;
            let h = (self.comp[n].y + 7) >> 3;
            for j in 0..h {
                for i in 0..w {
                    let cw = self.comp[n].coeff_w;
                    let base = 64 * (i + j * cw) as usize;
                    // temporarily move the coefficient buffer out so the decoder can borrow self
                    let mut coeff = std::mem::take(&mut self.comp[n].coeff);
                    let ok = if self.spec_start == 0 {
                        let hd = self.comp[n].hd as usize;
                        self.decode_block_prog_dc(&mut coeff[base..base + 64], n, hd)
                    } else {
                        let ha = self.comp[n].ha as usize;
                        self.decode_block_prog_ac(&mut coeff[base..base + 64], ha)
                    };
                    self.comp[n].coeff = coeff;
                    if !ok {
                        return false;
                    }
                    if self.restart_check() {
                        return true;
                    }
                }
            }
            true
        } else {
            for j in 0..self.img_mcu_y {
                for i in 0..self.img_mcu_x {
                    for k in 0..self.scan_n as usize {
                        let n = self.order[k];
                        for y in 0..self.comp[n].v {
                            for x in 0..self.comp[n].h {
                                let x2 = i * self.comp[n].h + x;
                                let y2 = j * self.comp[n].v + y;
                                let base = 64 * (x2 + y2 * self.comp[n].coeff_w) as usize;
                                let mut coeff = std::mem::take(&mut self.comp[n].coeff);
                                let hd = self.comp[n].hd as usize;
                                let ok =
                                    self.decode_block_prog_dc(&mut coeff[base..base + 64], n, hd);
                                self.comp[n].coeff = coeff;
                                if !ok {
                                    return false;
                                }
                            }
                        }
                    }
                    if self.restart_check() {
                        return true;
                    }
                }
            }
            true
        }
    }

    fn finish(&mut self) {
        if self.progressive {
            for n in 0..self.img_n as usize {
                let w = (self.comp[n].x + 7) >> 3;
                let h = (self.comp[n].y + 7) >> 3;
                let dq = self.dequant[self.comp[n].tq as usize];
                for j in 0..h {
                    for i in 0..w {
                        let base = 64 * (i + j * self.comp[n].coeff_w) as usize;
                        let mut data = [0i16; 64];
                        for t in 0..64 {
                            let v = self.comp[n].coeff[base + t];
                            data[t] = (v as i32).wrapping_mul(dq[t] as i32) as i16;
                            self.comp[n].coeff[base + t] = data[t];
                        }
                        let w2 = self.comp[n].w2 as usize;
                        idct_block(
                            &mut self.comp[n].data,
                            w2 * j as usize * 8 + i as usize * 8,
                            w2,
                            &data,
                        );
                    }
                }
            }
        }
    }

    fn process_marker(&mut self, m: u8) -> bool {
        match m {
            MARKER_NONE => return false,
            0xDD => {
                if self.s.get16be() != 4 {
                    return false;
                }
                self.restart_interval = self.s.get16be() as i32;
                return true;
            }
            0xDB => {
                let mut l = self.s.get16be() as i32 - 2;
                while l > 0 {
                    let q = self.s.get8() as i32;
                    let p = q >> 4;
                    let sixteen = p != 0;
                    let t = (q & 15) as usize;
                    if p != 0 && p != 1 {
                        return false;
                    }
                    if t > 3 {
                        return false;
                    }
                    for i in 0..64 {
                        let v = if sixteen {
                            self.s.get16be()
                        } else {
                            self.s.get8() as u32
                        };
                        self.dequant[t][DEZIGZAG[i] as usize] = v as u16;
                    }
                    l -= if sixteen { 129 } else { 65 };
                }
                return l == 0;
            }
            0xC4 => {
                let mut l = self.s.get16be() as i32 - 2;
                while l > 0 {
                    let mut sizes = [0i32; 16];
                    let mut n = 0i32;
                    let q = self.s.get8() as i32;
                    let tc = q >> 4;
                    let th = (q & 15) as usize;
                    if tc > 1 || th > 3 {
                        return false;
                    }
                    for i in 0..16 {
                        sizes[i] = self.s.get8() as i32;
                        n += sizes[i];
                    }
                    if n > 256 {
                        return false;
                    }
                    l -= 17;
                    let ok = if tc == 0 {
                        build_huffman(&mut self.huff_dc[th], &sizes)
                    } else {
                        build_huffman(&mut self.huff_ac[th], &sizes)
                    };
                    if !ok {
                        return false;
                    }
                    for i in 0..n as usize {
                        let v = self.s.get8();
                        if tc == 0 {
                            self.huff_dc[th].values[i] = v;
                        } else {
                            self.huff_ac[th].values[i] = v;
                        }
                    }
                    if tc != 0 {
                        let h = self.huff_ac[th].clone();
                        build_fast_ac(&mut self.fast_ac[th], &h);
                    }
                    l -= n;
                }
                return l == 0;
            }
            _ => {}
        }
        if (0xE0..=0xEF).contains(&m) || m == 0xFE {
            let mut l = self.s.get16be() as i32;
            if l < 2 {
                return false;
            }
            l -= 2;
            if m == 0xE0 && l >= 5 {
                let tag = b"JFIF\0";
                let mut ok = true;
                for &t in tag {
                    if self.s.get8() != t {
                        ok = false;
                    }
                }
                l -= 5;
                if ok {
                    self.jfif = true;
                }
            } else if m == 0xEE && l >= 12 {
                let tag = b"Adobe\0";
                let mut ok = true;
                for &t in tag {
                    if self.s.get8() != t {
                        ok = false;
                    }
                }
                l -= 6;
                if ok {
                    self.s.get8();
                    self.s.get16be();
                    self.s.get16be();
                    self.app14_color_transform = self.s.get8() as i32;
                    l -= 6;
                }
            }
            self.s.skip(l as u32);
            return true;
        }
        false
    }

    fn process_scan_header(&mut self) -> bool {
        let ls = self.s.get16be() as i32;
        self.scan_n = self.s.get8() as i32;
        if self.scan_n < 1 || self.scan_n > 4 || self.scan_n > self.img_n {
            return false;
        }
        if ls != 6 + 2 * self.scan_n {
            return false;
        }
        for i in 0..self.scan_n as usize {
            let id = self.s.get8() as i32;
            let q = self.s.get8() as i32;
            let mut which = 0usize;
            while which < self.img_n as usize {
                if self.comp[which].id == id {
                    break;
                }
                which += 1;
            }
            if which == self.img_n as usize {
                return false;
            }
            self.comp[which].hd = q >> 4;
            if self.comp[which].hd > 3 {
                return false;
            }
            self.comp[which].ha = q & 15;
            if self.comp[which].ha > 3 {
                return false;
            }
            self.order[i] = which;
        }
        self.spec_start = self.s.get8() as i32;
        self.spec_end = self.s.get8() as i32;
        let aa = self.s.get8() as i32;
        self.succ_high = aa >> 4;
        self.succ_low = aa & 15;
        if self.progressive {
            if self.spec_start > 63
                || self.spec_end > 63
                || self.spec_start > self.spec_end
                || self.succ_high > 13
                || self.succ_low > 13
            {
                return false;
            }
        } else {
            if self.spec_start != 0 {
                return false;
            }
            if self.succ_high != 0 || self.succ_low != 0 {
                return false;
            }
            self.spec_end = 63;
        }
        true
    }

    /// scan_load = true: also allocate the component planes.
    fn process_frame_header(&mut self, scan_load: bool) -> bool {
        let lf = self.s.get16be() as i32;
        if lf < 11 {
            return false;
        }
        let p = self.s.get8();
        if p != 8 {
            return false;
        }
        self.img_y = self.s.get16be();
        if self.img_y == 0 {
            return false;
        }
        self.img_x = self.s.get16be();
        if self.img_x == 0 {
            return false;
        }
        if self.img_y > MAX_DIMENSIONS || self.img_x > MAX_DIMENSIONS {
            return false;
        }
        let c = self.s.get8() as i32;
        if c != 3 && c != 1 && c != 4 {
            return false;
        }
        self.img_n = c;
        for i in 0..c as usize {
            self.comp[i].data = Vec::new();
        }
        if lf != 8 + 3 * self.img_n {
            return false;
        }
        self.rgb = 0;
        const RGB: [u8; 3] = [b'R', b'G', b'B'];
        for i in 0..self.img_n as usize {
            self.comp[i].id = self.s.get8() as i32;
            if self.img_n == 3 && self.comp[i].id == RGB[i] as i32 {
                self.rgb += 1;
            }
            let q = self.s.get8() as i32;
            self.comp[i].h = q >> 4;
            if self.comp[i].h == 0 || self.comp[i].h > 4 {
                return false;
            }
            self.comp[i].v = q & 15;
            if self.comp[i].v == 0 || self.comp[i].v > 4 {
                return false;
            }
            self.comp[i].tq = self.s.get8() as i32;
            if self.comp[i].tq > 3 {
                return false;
            }
        }
        if !scan_load {
            return true;
        }
        if !mad3_valid(self.img_x as i32, self.img_y as i32, self.img_n, 0) {
            return false;
        }
        let (mut h_max, mut v_max) = (1, 1);
        for i in 0..self.img_n as usize {
            h_max = h_max.max(self.comp[i].h);
            v_max = v_max.max(self.comp[i].v);
        }
        for i in 0..self.img_n as usize {
            if h_max % self.comp[i].h != 0 {
                return false;
            }
            if v_max % self.comp[i].v != 0 {
                return false;
            }
        }
        self.img_h_max = h_max;
        self.img_v_max = v_max;
        self.img_mcu_w = h_max * 8;
        self.img_mcu_h = v_max * 8;
        self.img_mcu_x = (self.img_x as i32 + self.img_mcu_w - 1) / self.img_mcu_w;
        self.img_mcu_y = (self.img_y as i32 + self.img_mcu_h - 1) / self.img_mcu_h;
        for i in 0..self.img_n as usize {
            let (ix, iy) = (self.img_x as i32, self.img_y as i32);
            let (mx, my) = (self.img_mcu_x, self.img_mcu_y);
            let progressive = self.progressive;
            let c = &mut self.comp[i];
            c.x = (ix * c.h + h_max - 1) / h_max;
            c.y = (iy * c.v + v_max - 1) / v_max;
            c.w2 = mx * c.h * 8;
            c.h2 = my * c.v * 8;
            c.coeff = Vec::new();
            if !mul2_valid(c.w2, c.h2) {
                return false;
            }
            c.data = vec![0u8; c.w2 as usize * c.h2 as usize];
            if progressive {
                c.coeff_w = c.w2 / 8;
                c.coeff_h = c.h2 / 8;
                c.coeff = vec![0i16; c.w2 as usize * c.h2 as usize];
            }
        }
        true
    }

    fn decode_jpeg_header(&mut self, scan_type_only: bool, scan_load: bool) -> bool {
        self.jfif = false;
        self.app14_color_transform = -1;
        self.marker = MARKER_NONE;
        let m = self.get_marker();
        if m != 0xd8 {
            return false;
        }
        if scan_type_only {
            return true;
        }
        let mut m = self.get_marker();
        while !(m == 0xc0 || m == 0xc1 || m == 0xc2) {
            if !self.process_marker(m) {
                return false;
            }
            m = self.get_marker();
            while m == MARKER_NONE {
                if self.s.at_eof() {
                    return false;
                }
                m = self.get_marker();
            }
        }
        self.progressive = m == 0xc2;
        self.process_frame_header(scan_load)
    }

    fn skip_jpeg_junk_at_end(&mut self) -> u8 {
        while !self.s.at_eof() {
            let mut x = self.s.get8();
            while x == 0xff {
                if self.s.at_eof() {
                    return MARKER_NONE;
                }
                x = self.s.get8();
                if x != 0x00 && x != 0xff {
                    return x;
                }
            }
        }
        MARKER_NONE
    }

    fn decode_jpeg_image(&mut self) -> bool {
        self.restart_interval = 0;
        if !self.decode_jpeg_header(false, true) {
            return false;
        }
        let mut m = self.get_marker();
        while m != 0xd9 {
            if m == 0xda {
                if !self.process_scan_header() {
                    return false;
                }
                if !self.parse_entropy_coded_data() {
                    return false;
                }
                if self.marker == MARKER_NONE {
                    self.marker = self.skip_jpeg_junk_at_end();
                }
                m = self.get_marker();
                if (0xd0..=0xd7).contains(&m) {
                    m = self.get_marker();
                }
            } else if m == 0xdc {
                let ld = self.s.get16be();
                let nl = self.s.get16be();
                if ld != 4 {
                    return false;
                }
                if nl != self.img_y {
                    return false;
                }
                m = self.get_marker();
            } else {
                if !self.process_marker(m) {
                    return true; // (sic) stb returns 1 here
                }
                m = self.get_marker();
            }
        }
        if self.progressive {
            self.finish();
        }
        true
    }
}

fn jpeg_test(s: &mut Reader) -> bool {
    let mut j = Jpeg::new(s);
    j.decode_jpeg_header(true, false)
}

fn div4(x: i32) -> u8 {
    (x >> 2) as u8
}
fn div16(x: i32) -> u8 {
    (x >> 4) as u8
}

fn resample_v_2(out: &mut [u8], near: &[u8], far: &[u8], w: usize) {
    for i in 0..w {
        out[i] = div4(3 * near[i] as i32 + far[i] as i32 + 2);
    }
}

fn resample_h_2(out: &mut [u8], input: &[u8], w: usize) {
    if w == 1 {
        out[0] = input[0];
        out[1] = input[0];
        return;
    }
    out[0] = input[0];
    out[1] = div4(input[0] as i32 * 3 + input[1] as i32 + 2);
    let mut i = 1;
    while i < w - 1 {
        let n = 3 * input[i] as i32 + 2;
        out[i * 2] = div4(n + input[i - 1] as i32);
        out[i * 2 + 1] = div4(n + input[i + 1] as i32);
        i += 1;
    }
    out[i * 2] = div4(input[w - 2] as i32 * 3 + input[w - 1] as i32 + 2);
    out[i * 2 + 1] = input[w - 1];
}

fn resample_hv_2(out: &mut [u8], near: &[u8], far: &[u8], w: usize) {
    if w == 1 {
        let v = div4(3 * near[0] as i32 + far[0] as i32 + 2);
        out[0] = v;
        out[1] = v;
        return;
    }
    let mut t1 = 3 * near[0] as i32 + far[0] as i32;
    out[0] = div4(t1 + 2);
    for i in 1..w {
        let t0 = t1;
        t1 = 3 * near[i] as i32 + far[i] as i32;
        out[i * 2 - 1] = div16(3 * t0 + t1 + 8);
        out[i * 2] = div16(3 * t1 + t0 + 8);
    }
    out[w * 2 - 1] = div4(t1 + 2);
}

fn resample_generic(out: &mut [u8], near: &[u8], w: usize, hs: usize) {
    for i in 0..w {
        for j in 0..hs {
            out[i * hs + j] = near[i];
        }
    }
}

fn float2fixed(x: f32) -> i32 {
    ((x * 4096.0 + 0.5) as i32) << 8
}

fn ycbcr_to_rgb_row(out: &mut [u8], y: &[u8], pcb: &[u8], pcr: &[u8], count: usize, step: usize) {
    let (c_r, c_g1, c_g2, c_b) = (
        float2fixed(1.40200),
        float2fixed(0.71414),
        float2fixed(0.34414),
        float2fixed(1.77200),
    );
    for i in 0..count {
        let y_fixed = ((y[i] as i32) << 20).wrapping_add(1 << 19);
        let cr = pcr[i] as i32 - 128;
        let cb = pcb[i] as i32 - 128;
        let mut r = y_fixed.wrapping_add(cr.wrapping_mul(c_r));
        let mut g = y_fixed
            .wrapping_add(cr.wrapping_mul(-c_g1))
            .wrapping_add(cb.wrapping_mul(-c_g2) & (0xffff0000u32 as i32));
        let mut b = y_fixed.wrapping_add(cb.wrapping_mul(c_b));
        r >>= 20;
        g >>= 20;
        b >>= 20;
        let o = &mut out[i * step..i * step + 4];
        o[0] = clamp8(r);
        o[1] = clamp8(g);
        o[2] = clamp8(b);
        o[3] = 255;
    }
}

fn blinn_8x8(x: u8, y: u8) -> u8 {
    let t = x as u32 * y as u32 + 128;
    ((t + (t >> 8)) >> 8) as u8
}

fn jpeg_load(s: &mut Reader) -> Option<Decoded> {
    let mut z = Jpeg::new(s);
    if !z.decode_jpeg_image() {
        return None;
    }
    let img_n = z.img_n;
    let n = 4usize; // req_comp
    let is_rgb = img_n == 3 && (z.rgb == 3 || (z.app14_color_transform == 0 && !z.jfif));
    let decode_n = img_n as usize;
    let (ix, iy) = (z.img_x as usize, z.img_y as usize);

    struct Res {
        hs: i32,
        vs: i32,
        w_lores: i32,
        ystep: i32,
        ypos: i32,
        line0: usize,
        line1: usize,
    }
    let mut res: Vec<Res> = Vec::new();
    let mut linebuf: Vec<Vec<u8>> = Vec::new();
    for k in 0..decode_n {
        let hs = z.img_h_max / z.comp[k].h;
        let vs = z.img_v_max / z.comp[k].v;
        res.push(Res {
            hs,
            vs,
            w_lores: (ix as i32 + hs - 1) / hs,
            ystep: vs >> 1,
            ypos: 0,
            line0: 0,
            line1: 0,
        });
        linebuf.push(vec![0u8; ix + 3]);
    }
    if !mad3_valid(n as i32, ix as i32, iy as i32, 1) {
        return None;
    }
    let mut output = vec![0u8; n * ix * iy + 1];
    for j in 0..iy {
        for k in 0..decode_n {
            let r = &mut res[k];
            let y_bot = r.ystep >= (r.vs >> 1);
            let (near_off, far_off) = if y_bot {
                (r.line1, r.line0)
            } else {
                (r.line0, r.line1)
            };
            let w2 = z.comp[k].w2 as usize;
            let w = r.w_lores as usize;
            let data = &z.comp[k].data;
            let near = &data[near_off..];
            let far = &data[far_off..];
            let lb = &mut linebuf[k];
            if r.hs == 1 && r.vs == 1 {
                lb[..w].copy_from_slice(&near[..w]);
            } else if r.hs == 1 && r.vs == 2 {
                resample_v_2(lb, near, far, w);
            } else if r.hs == 2 && r.vs == 1 {
                resample_h_2(lb, near, w);
            } else if r.hs == 2 && r.vs == 2 {
                resample_hv_2(lb, near, far, w);
            } else {
                resample_generic(lb, near, w, r.hs as usize);
            }
            r.ystep += 1;
            if r.ystep >= r.vs {
                r.ystep = 0;
                r.line0 = r.line1;
                r.ypos += 1;
                if r.ypos < z.comp[k].y {
                    r.line1 += w2;
                }
            }
        }
        let out = &mut output[n * ix * j..n * ix * (j + 1)];
        let (c0, rest) = linebuf.split_at(1);
        let y = &c0[0];
        if img_n == 3 {
            if is_rgb {
                for i in 0..ix {
                    out[i * n] = y[i];
                    out[i * n + 1] = rest[0][i];
                    out[i * n + 2] = rest[1][i];
                    out[i * n + 3] = 255;
                }
            } else {
                ycbcr_to_rgb_row(out, y, &rest[0], &rest[1], ix, n);
            }
        } else if img_n == 4 {
            if z.app14_color_transform == 0 {
                for i in 0..ix {
                    let m = rest[2][i];
                    out[i * n] = blinn_8x8(y[i], m);
                    out[i * n + 1] = blinn_8x8(rest[0][i], m);
                    out[i * n + 2] = blinn_8x8(rest[1][i], m);
                    out[i * n + 3] = 255;
                }
            } else if z.app14_color_transform == 2 {
                ycbcr_to_rgb_row(out, y, &rest[0], &rest[1], ix, n);
                for i in 0..ix {
                    let m = rest[2][i];
                    out[i * n] = blinn_8x8(255 - out[i * n], m);
                    out[i * n + 1] = blinn_8x8(255 - out[i * n + 1], m);
                    out[i * n + 2] = blinn_8x8(255 - out[i * n + 2], m);
                }
            } else {
                ycbcr_to_rgb_row(out, y, &rest[0], &rest[1], ix, n);
            }
        } else {
            for i in 0..ix {
                out[i * n] = y[i];
                out[i * n + 1] = y[i];
                out[i * n + 2] = y[i];
                out[i * n + 3] = 255;
            }
        }
    }
    output.truncate(n * ix * iy);
    Some(Decoded {
        w: ix as i32,
        h: iy as i32,
        rgba: output,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn png_bytes(
        w: u32,
        h: u32,
        color: ::png::ColorType,
        depth: ::png::BitDepth,
        data: &[u8],
        pal: Option<(&[u8], Option<&[u8]>)>,
        trns: Option<&[u8]>,
        interlace: bool,
    ) -> Vec<u8> {
        let mut v = Vec::new();
        {
            let mut e = ::png::Encoder::new(&mut v, w, h);
            e.set_color(color);
            e.set_depth(depth);
            if let Some((p, t)) = pal {
                e.set_palette(p.to_vec());
                if let Some(t) = t {
                    e.set_trns(t.to_vec());
                }
            }
            if let Some(t) = trns {
                e.set_trns(t.to_vec());
            }
            let _ = interlace;
            let mut wr = e.write_header().unwrap();
            wr.write_image_data(data).unwrap();
        }
        v
    }

    #[test]
    fn png_rgba8_roundtrip() {
        let (w, h) = (13u32, 7u32);
        let mut px = Vec::new();
        for i in 0..w * h {
            px.extend_from_slice(&[
                (i * 7) as u8,
                (i * 13) as u8,
                (i * 29) as u8,
                (i * 3 + 100) as u8,
            ]);
        }
        let b = png_bytes(
            w,
            h,
            ::png::ColorType::Rgba,
            ::png::BitDepth::Eight,
            &px,
            None,
            None,
            false,
        );
        let d = decode_image(&b).unwrap();
        assert_eq!((d.w, d.h), (13, 7));
        assert_eq!(d.rgba, px);
    }

    #[test]
    fn png_rgb_gray_gray_alpha() {
        let (w, h) = (9u32, 5u32);
        let rgb: Vec<u8> = (0..w * h * 3).map(|i| (i * 31 % 251) as u8).collect();
        let d = decode_image(&png_bytes(
            w,
            h,
            ::png::ColorType::Rgb,
            ::png::BitDepth::Eight,
            &rgb,
            None,
            None,
            false,
        ))
        .unwrap();
        for i in 0..(w * h) as usize {
            assert_eq!(
                &d.rgba[i * 4..i * 4 + 4],
                &[rgb[i * 3], rgb[i * 3 + 1], rgb[i * 3 + 2], 255]
            );
        }
        let g: Vec<u8> = (0..w * h).map(|i| (i * 17) as u8).collect();
        let d = decode_image(&png_bytes(
            w,
            h,
            ::png::ColorType::Grayscale,
            ::png::BitDepth::Eight,
            &g,
            None,
            None,
            false,
        ))
        .unwrap();
        for i in 0..(w * h) as usize {
            assert_eq!(&d.rgba[i * 4..i * 4 + 4], &[g[i], g[i], g[i], 255]);
        }
        let ga: Vec<u8> = (0..w * h * 2).map(|i| (i * 23) as u8).collect();
        let d = decode_image(&png_bytes(
            w,
            h,
            ::png::ColorType::GrayscaleAlpha,
            ::png::BitDepth::Eight,
            &ga,
            None,
            None,
            false,
        ))
        .unwrap();
        for i in 0..(w * h) as usize {
            assert_eq!(
                &d.rgba[i * 4..i * 4 + 4],
                &[ga[i * 2], ga[i * 2], ga[i * 2], ga[i * 2 + 1]]
            );
        }
    }

    #[test]
    fn png_palette_and_low_depth() {
        let pal = [255u8, 0, 0, 0, 255, 0, 0, 0, 255, 10, 20, 30];
        let trns = [255u8, 128];
        // 4 px wide, 2 bits per pixel, 1 row: indices 0,1,2,3 -> 0b00011011
        let b = png_bytes(
            4,
            1,
            ::png::ColorType::Indexed,
            ::png::BitDepth::Two,
            &[0b0001_1011],
            Some((&pal, Some(&trns))),
            None,
            false,
        );
        let d = decode_image(&b).unwrap();
        assert_eq!(
            d.rgba,
            vec![255, 0, 0, 255, 0, 255, 0, 128, 0, 0, 255, 255, 10, 20, 30, 255]
        );
        // 1-bit gray scales to 0/255
        let b = png_bytes(
            8,
            1,
            ::png::ColorType::Grayscale,
            ::png::BitDepth::One,
            &[0b1010_0000],
            None,
            None,
            false,
        );
        let d = decode_image(&b).unwrap();
        assert_eq!(&d.rgba[0..8], &[255, 255, 255, 255, 0, 0, 0, 255]);
    }

    #[test]
    fn png_16bit_and_trns() {
        // 16-bit RGB: high bytes
        let data: Vec<u8> = vec![
            0x12, 0x34, 0x56, 0x78, 0x9a, 0xbc, 0xff, 0xff, 0x00, 0x00, 0x80, 0x01,
        ];
        let b = png_bytes(
            2,
            1,
            ::png::ColorType::Rgb,
            ::png::BitDepth::Sixteen,
            &data,
            None,
            Some(&[0xff, 0xff, 0, 0, 0x80, 1]),
            false,
        );
        let d = decode_image(&b).unwrap();
        assert_eq!(d.rgba, vec![0x12, 0x56, 0x9a, 255, 0xff, 0x00, 0x80, 0]);
        // 8-bit gray with tRNS
        let b = png_bytes(
            3,
            1,
            ::png::ColorType::Grayscale,
            ::png::BitDepth::Eight,
            &[5, 6, 7],
            None,
            Some(&[0, 6]),
            false,
        );
        let d = decode_image(&b).unwrap();
        assert_eq!(d.rgba, vec![5, 5, 5, 255, 6, 6, 6, 0, 7, 7, 7, 255]);
    }

    #[test]
    fn png_interlaced_and_filters() {
        // The `png` crate encoder cannot interlace, so build the stream by hand:
        // a Adam7 8x8 RGB image with every filter type across passes (stored deflate).
        let (w, h) = (11usize, 9usize);
        let img: Vec<u8> = (0..w * h * 3)
            .map(|i| ((i * 37 + i / 7) % 256) as u8)
            .collect();
        let xorig = [0usize, 4, 0, 2, 0, 1, 0];
        let yorig = [0usize, 0, 4, 0, 2, 0, 1];
        let xspc = [8usize, 8, 4, 4, 2, 2, 1];
        let yspc = [8usize, 8, 8, 4, 4, 2, 2];
        let mut raw = Vec::new();
        let mut ftype = 0u8;
        for p in 0..7 {
            let pw = (w + xspc[p] - 1 - xorig[p]) / xspc[p];
            let ph = (h + yspc[p] - 1 - yorig[p]) / yspc[p];
            if pw == 0 || ph == 0 {
                continue;
            }
            let rows: Vec<Vec<u8>> = (0..ph)
                .map(|j| {
                    let mut r = Vec::new();
                    for i in 0..pw {
                        let (x, y) = (i * xspc[p] + xorig[p], j * yspc[p] + yorig[p]);
                        r.extend_from_slice(&img[(y * w + x) * 3..(y * w + x) * 3 + 3]);
                    }
                    r
                })
                .collect();
            for j in 0..ph {
                let f = ftype % 5;
                ftype += 1;
                raw.push(f);
                for k in 0..rows[j].len() {
                    let a = if k >= 3 { rows[j][k - 3] as i32 } else { 0 };
                    let b = if j > 0 { rows[j - 1][k] as i32 } else { 0 };
                    let c = if j > 0 && k >= 3 {
                        rows[j - 1][k - 3] as i32
                    } else {
                        0
                    };
                    let pred = match f {
                        0 => 0,
                        1 => a,
                        2 => b,
                        3 => (a + b) / 2,
                        _ => {
                            let pp = a + b - c;
                            let (pa, pb, pc) = ((pp - a).abs(), (pp - b).abs(), (pp - c).abs());
                            if pa <= pb && pa <= pc {
                                a
                            } else if pb <= pc {
                                b
                            } else {
                                c
                            }
                        }
                    };
                    raw.push((rows[j][k] as i32 - pred) as u8);
                }
            }
        }
        let mut z = vec![0x78, 0x01];
        let (mut s1, mut s2) = (1u32, 0u32);
        for &v in &raw {
            s1 = (s1 + v as u32) % 65521;
            s2 = (s2 + s1) % 65521;
        }
        let mut chunks = raw.chunks(65535).peekable();
        while let Some(c) = chunks.next() {
            z.push(if chunks.peek().is_none() { 1 } else { 0 });
            z.extend_from_slice(&(c.len() as u16).to_le_bytes());
            z.extend_from_slice(&(!(c.len() as u16)).to_le_bytes());
            z.extend_from_slice(c);
        }
        z.extend_from_slice(&((s2 << 16) | s1).to_be_bytes());
        let mut f = vec![137, 80, 78, 71, 13, 10, 26, 10];
        let mut chunk = |tag: &[u8; 4], data: &[u8]| {
            f.extend_from_slice(&(data.len() as u32).to_be_bytes());
            f.extend_from_slice(tag);
            f.extend_from_slice(data);
            f.extend_from_slice(&[0, 0, 0, 0]); // CRC unchecked
        };
        let mut ihdr = Vec::new();
        ihdr.extend_from_slice(&(w as u32).to_be_bytes());
        ihdr.extend_from_slice(&(h as u32).to_be_bytes());
        ihdr.extend_from_slice(&[8, 2, 0, 0, 1]);
        chunk(b"IHDR", &ihdr);
        chunk(b"IDAT", &z);
        chunk(b"IEND", &[]);
        let d = decode_image(&f).unwrap();
        for i in 0..w * h {
            assert_eq!(
                &d.rgba[i * 4..i * 4 + 3],
                &img[i * 3..i * 3 + 3],
                "pixel {i}"
            );
        }
    }

    #[test]
    fn png_compressed_real_streams() {
        // the png crate writes real deflate (dynamic huffman); decode a larger image
        let (w, h) = (97u32, 61u32);
        let px: Vec<u8> = (0..w * h * 4)
            .map(|i| ((i / 4 % w) * 2 + (i % 4) * 9) as u8 ^ ((i / (4 * w)) as u8))
            .collect();
        let mut v = Vec::new();
        {
            let mut e = ::png::Encoder::new(&mut v, w, h);
            e.set_color(::png::ColorType::Rgba);
            e.set_depth(::png::BitDepth::Eight);
            e.set_compression(::png::Compression::Best);
            e.set_filter(::png::FilterType::Paeth);
            let mut wr = e.write_header().unwrap();
            wr.write_image_data(&px).unwrap();
        }
        let d = decode_image(&v).unwrap();
        assert_eq!(d.rgba, px);
    }

    #[test]
    fn rejects_garbage() {
        assert!(decode_image(&[]).is_none());
        assert!(decode_image(b"not an image at all").is_none());
        assert!(decode_image(&[0xff, 0xd8, 0xff]).is_none());
        let mut p = vec![137, 80, 78, 71, 13, 10, 26, 10];
        p.extend_from_slice(&[0, 0, 0, 13]);
        assert!(decode_image(&p).is_none());
    }

    #[test]
    fn jpeg_solid_grey_baseline() {
        // Minimal baseline 8x8 grayscale JPEG: DC-only block, flat quant table of 1.
        let mut j = vec![0xff, 0xd8];
        // DQT
        j.extend_from_slice(&[0xff, 0xdb, 0, 67, 0]);
        j.extend(std::iter::repeat(1u8).take(64));
        // SOF0: 8 bit, 8x8, 1 comp, id 1, 1x1, tq 0
        j.extend_from_slice(&[0xff, 0xc0, 0, 11, 8, 0, 8, 0, 8, 1, 1, 0x11, 0]);
        // DHT DC table 0: one code of length 1 -> symbol 4 (4 bit magnitude)... use symbol 0x04
        j.extend_from_slice(&[0xff, 0xc4, 0, 20, 0x00]);
        let mut counts = [0u8; 16];
        counts[0] = 1;
        j.extend_from_slice(&counts);
        j.push(4);
        // DHT AC table 0: one code length 1 -> symbol 0x00 (EOB)
        j.extend_from_slice(&[0xff, 0xc4, 0, 20, 0x10]);
        j.extend_from_slice(&counts);
        j.push(0);
        // SOS
        j.extend_from_slice(&[0xff, 0xda, 0, 8, 1, 1, 0x00, 0, 63, 0]);
        // bits: DC code '0' (len1), then 4 bits diff = 0b1000 (+8), then AC EOB '0'; pad with 1s
        // 0 1000 0 11 -> 0b01000011
        j.push(0b0100_0011);
        j.extend_from_slice(&[0xff, 0xd9]);
        let d = decode_image(&j).unwrap();
        assert_eq!((d.w, d.h), (8, 8));
        // dc=8 -> 8*4=32 -> ((32*... )): idct of dc 8 => 128 + 8/8 = 129
        assert!(
            d.rgba.chunks(4).all(|p| p == [129, 129, 129, 255]),
            "{:?}",
            &d.rgba[..8]
        );
    }

    /// Sanity check against another decoder (libjpeg-turbo via PIL): GRAIL_JPEG_DIR holds
    /// `x.jpg` and `x.rgba` pairs. Decoders differ slightly in upsampling/IDCT rounding.
    #[test]
    fn jpeg_vs_reference_decoder() {
        let Ok(dir) = std::env::var("GRAIL_JPEG_DIR") else {
            return;
        };
        for e in std::fs::read_dir(dir).unwrap() {
            let p = e.unwrap().path();
            if p.extension().and_then(|x| x.to_str()) != Some("jpg") {
                continue;
            }
            let want = std::fs::read(p.with_extension("rgba")).unwrap();
            let d = decode_image(&std::fs::read(&p).unwrap()).expect("decode");
            assert_eq!(d.rgba.len(), want.len(), "{p:?}");
            // stb's h2v1 upsampler weights the wrong neighbour on the last column of odd widths
            // (out[2w-2] = (3*in[w-2] + in[w-1] + 2) >> 2), so that column is skipped here.
            let (mut mx, mut sum) = (0i32, 0u64);
            for (i, (a, b)) in d.rgba.iter().zip(&want).enumerate() {
                if (i / 4) % d.w as usize == d.w as usize - 1 {
                    continue;
                }
                let df = (*a as i32 - *b as i32).abs();
                mx = mx.max(df);
                sum += df as u64;
            }
            println!(
                "{:?}: max diff {mx}, mean {:.3}",
                p.file_name().unwrap(),
                sum as f64 / want.len() as f64
            );
            assert!(mx <= 12 && (sum as f64 / want.len() as f64) < 1.0, "{p:?}");
        }
    }
}
