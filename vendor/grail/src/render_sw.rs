//! Software rasterizer for draw data. Same shading
//! as the GPU shader: SDF rounded rectangles with borders, gaussian shadows,
//! alpha-texture text, images and solid geometry, premultiplied blending.
//! Rendering is split over threads by horizontal bands.
use crate::*;
use std::cell::RefCell;
use std::rc::Rc;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SwFormat {
    /// bytes R, G, B, A in memory
    Rgba,
    /// bytes B, G, R, A in memory (Win32 DIBs, X11)
    Bgra,
}

struct SwTex {
    w: i32,
    h: i32,
    fmt: TextureFormat,
    data: Vec<u8>,
    version: u64,
}

pub struct SwRenderer {
    tex: Vec<Option<SwTex>>,
    threads: i32,
    versions: u64,
}

/// A texture as the software renderer holds it, for a host that mirrors grail's textures on its own GPU renderer.
pub struct SwTexView<'a> {
    pub w: i32,
    pub h: i32,
    pub fmt: TextureFormat,
    pub data: &'a [u8],
    /// Changes whenever the pixels do (or the slot is reused): a mirror copies the texture again when it differs.
    pub version: u64,
}

impl Default for SwRenderer {
    fn default() -> Self {
        Self::new()
    }
}

impl SwRenderer {
    pub fn new() -> SwRenderer {
        let n = std::thread::available_parallelism()
            .map(|n| n.get() as i32)
            .unwrap_or(1);
        SwRenderer {
            tex: Vec::new(),
            threads: n.clamp(1, 8),
            versions: 0,
        }
    }
    /// A renderer you can hand to `Ctx::set_renderer` and still render with.
    pub fn shared() -> Rc<RefCell<SwRenderer>> {
        Rc::new(RefCell::new(SwRenderer::new()))
    }
    /// Worker threads (1 = single threaded; default: cores up to 8).
    pub fn set_threads(&mut self, n: i32) {
        self.threads = n.clamp(1, 32);
    }
    /// Texture `tex`'s pixels and version; None when there is no such texture.
    pub fn texture(&self, tex: Texture) -> Option<SwTexView<'_>> {
        let t = self.tex.get(tex.wrapping_sub(1))?.as_ref()?;
        Some(SwTexView {
            w: t.w,
            h: t.h,
            fmt: t.fmt,
            data: &t.data,
            version: t.version,
        })
    }
}

impl Renderer for SwRenderer {
    fn texture_create(
        &mut self,
        w: i32,
        h: i32,
        fmt: TextureFormat,
        pixels: Option<&[u8]>,
    ) -> Texture {
        let bytes = (w * h * fmt as i32) as usize;
        let data = match pixels {
            Some(p) => p[..bytes].to_vec(),
            None => vec![0u8; bytes],
        };
        self.versions += 1;
        let t = SwTex {
            w,
            h,
            fmt,
            data,
            version: self.versions,
        };
        let slot = match self.tex.iter().position(|t| t.is_none()) {
            Some(s) => {
                self.tex[s] = Some(t);
                s
            }
            None => {
                self.tex.push(Some(t));
                self.tex.len() - 1
            }
        };
        slot + 1
    }
    fn texture_update(
        &mut self,
        tex: Texture,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        pixels: &[u8],
        stride: i32,
    ) {
        let Some(Some(t)) = self.tex.get_mut(tex.wrapping_sub(1)) else {
            return;
        };
        self.versions += 1;
        t.version = self.versions;
        let bpp = t.fmt as usize;
        for row in 0..h {
            if y + row < 0 || y + row >= t.h {
                continue;
            }
            let d = ((y + row) as usize * t.w as usize + x as usize) * bpp;
            let s = row as usize * stride as usize;
            t.data[d..d + w as usize * bpp].copy_from_slice(&pixels[s..s + w as usize * bpp]);
        }
    }
    fn texture_destroy(&mut self, tex: Texture) {
        if let Some(t) = self.tex.get_mut(tex.wrapping_sub(1)) {
            *t = None;
        }
    }
}

impl Renderer for Rc<RefCell<SwRenderer>> {
    fn texture_create(
        &mut self,
        w: i32,
        h: i32,
        fmt: TextureFormat,
        pixels: Option<&[u8]>,
    ) -> Texture {
        self.borrow_mut().texture_create(w, h, fmt, pixels)
    }
    fn texture_update(
        &mut self,
        tex: Texture,
        x: i32,
        y: i32,
        w: i32,
        h: i32,
        pixels: &[u8],
        stride: i32,
    ) {
        self.borrow_mut()
            .texture_update(tex, x, y, w, h, pixels, stride)
    }
    fn texture_destroy(&mut self, tex: Texture) {
        self.borrow_mut().texture_destroy(tex)
    }
}

#[inline]
fn sd_rrect(px: f32, py: f32, hw: f32, hh: f32, tl: f32, tr: f32, br: f32, bl: f32) -> f32 {
    let mut r = if px < 0.0 {
        if py < 0.0 {
            tl
        } else {
            bl
        }
    } else if py < 0.0 {
        tr
    } else {
        br
    };
    let m = if hw < hh { hw } else { hh };
    if r > m {
        r = m;
    }
    let qx = px.abs() - hw + r;
    let qy = py.abs() - hh + r;
    let ox = if qx > 0.0 { qx } else { 0.0 };
    let oy = if qy > 0.0 { qy } else { 0.0 };
    let mut inside = if qx > qy { qx } else { qy };
    if inside > 0.0 {
        inside = 0.0;
    }
    inside + (ox * ox + oy * oy).sqrt() - r
}

#[inline]
fn erf(x: f32) -> f32 {
    let s = if x < 0.0 { -1.0 } else { 1.0 };
    let x = x.abs();
    let t = 1.0 / (1.0 + 0.3275911 * x);
    let y = 1.0
        - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t
            + 0.254829592)
            * t
            * (-x * x).exp();
    s * y
}

#[inline]
fn sat(x: f32) -> f32 {
    if x < 0.0 {
        0.0
    } else if x > 1.0 {
        1.0
    } else {
        x
    }
}

#[derive(Clone, Copy)]
struct Px {
    r: f32,
    g: f32,
    b: f32,
    a: f32,
}

fn sample_r8(t: &SwTex, u: f32, v: f32) -> f32 {
    let x = u * t.w as f32 - 0.5;
    let y = v * t.h as f32 - 0.5;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let x1 = (x0 + 1).clamp(0, t.w - 1) as usize;
    let y1 = (y0 + 1).clamp(0, t.h - 1) as usize;
    let x0 = x0.clamp(0, t.w - 1) as usize;
    let y0 = y0.clamp(0, t.h - 1) as usize;
    let w = t.w as usize;
    let d = &t.data;
    let (a, b, c, e) = (
        d[y0 * w + x0] as f32,
        d[y0 * w + x1] as f32,
        d[y1 * w + x0] as f32,
        d[y1 * w + x1] as f32,
    );
    ((a * (1.0 - fx) + b * fx) * (1.0 - fy) + (c * (1.0 - fx) + e * fx) * fy) / 255.0
}

fn sample_rgba(t: &SwTex, u: f32, v: f32) -> Px {
    let x = u * t.w as f32 - 0.5;
    let y = v * t.h as f32 - 0.5;
    let x0 = x.floor() as i32;
    let y0 = y.floor() as i32;
    let fx = x - x0 as f32;
    let fy = y - y0 as f32;
    let xs = [x0.clamp(0, t.w - 1), (x0 + 1).clamp(0, t.w - 1)];
    let ys = [y0.clamp(0, t.h - 1), (y0 + 1).clamp(0, t.h - 1)];
    let w = [
        (1.0 - fx) * (1.0 - fy),
        fx * (1.0 - fy),
        (1.0 - fx) * fy,
        fx * fy,
    ];
    let mut o = Px {
        r: 0.0,
        g: 0.0,
        b: 0.0,
        a: 0.0,
    };
    for k in 0..4 {
        let p = &t.data[(ys[k >> 1] as usize * t.w as usize + xs[k & 1] as usize) * 4..];
        let a = p[3] as f32 / 255.0;
        o.r += w[k] * p[0] as f32 / 255.0 * a;
        o.g += w[k] * p[1] as f32 / 255.0 * a;
        o.b += w[k] * p[2] as f32 / 255.0 * a;
        o.a += w[k] * a;
    }
    o
}

struct Job<'a> {
    dd: &'a DrawData<'a>,
    tex: &'a [Option<SwTex>],
    width: i32,
    stride: usize,
    bgra: bool,
    y0: i32,
    y1: i32,
    clear: bool,
    x0: i32, // columns drawn: x0..x1 (render_over clips to a rectangle)
    x1: i32,
}

#[inline]
fn blend(p: &mut [u8], s: Px, bgra: bool) {
    if s.a <= 0.0005 {
        return;
    }
    let (ri, bi) = if bgra { (2, 0) } else { (0, 2) };
    if s.a >= 0.9995 {
        p[ri] = (sat(s.r) * 255.0 + 0.5) as u8;
        p[1] = (sat(s.g) * 255.0 + 0.5) as u8;
        p[bi] = (sat(s.b) * 255.0 + 0.5) as u8;
        p[3] = 255;
        return;
    }
    let ia = 1.0 - s.a;
    let dr = p[ri] as f32 / 255.0;
    let dg = p[1] as f32 / 255.0;
    let db = p[bi] as f32 / 255.0;
    let da = p[3] as f32 / 255.0;
    let r = s.r + dr * ia;
    let g = s.g + dg * ia;
    let b = s.b + db * ia;
    let a = s.a + da * ia;
    p[ri] = (sat(r) * 255.0 + 0.5) as u8;
    p[1] = (sat(g) * 255.0 + 0.5) as u8;
    p[bi] = (sat(b) * 255.0 + 0.5) as u8;
    p[3] = (sat(a) * 255.0 + 0.5) as u8;
}

#[inline]
fn c4(c: Color) -> [u8; 4] {
    [c.r, c.g, c.b, c.a]
}

/// `pixels` holds the rows y0..y1 of the band (row 0 = y0).
fn raster_tri(
    job: &Job,
    pixels: &mut [u8],
    a: &Vertex,
    b: &Vertex,
    c: &Vertex,
    tex: Option<&SwTex>,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) {
    let area = (b.x - a.x) * (c.y - a.y) - (b.y - a.y) * (c.x - a.x);
    if area.abs() < 1e-8 {
        return;
    }
    let minx = a.x.min(b.x.min(c.x));
    let maxx = a.x.max(b.x.max(c.x));
    let miny = a.y.min(b.y.min(c.y));
    let maxy = a.y.max(b.y.max(c.y));
    let x0 = cx0.max(minx.floor() as i32);
    let x1 = cx1.min(maxx.ceil() as i32);
    let y0 = cy0.max(miny.floor() as i32);
    let y1 = cy1.min(maxy.ceil() as i32);
    if x0 >= x1 || y0 >= y1 {
        return;
    }
    let inv = 1.0 / area;
    let sgn = if area > 0.0 { 1.0 } else { -1.0 };
    let ev = [(b, c), (c, a), (a, b)];
    let mut tl = [false; 3];
    for e in 0..3 {
        let dx = (ev[e].1.x - ev[e].0.x) * sgn;
        let dy = (ev[e].1.y - ev[e].0.y) * sgn;
        tl[e] = dy < 0.0 || (dy == 0.0 && dx > 0.0);
    }
    let mode = (a.mode + 0.5) as i32;
    let (hw, hh, rtl, rtr, rbr, rbl, bw) = (a.hw, a.hh, a.r_tl, a.r_tr, a.r_br, a.r_bl, a.border);
    let bcr = a.border_color.r as f32 / 255.0;
    let bcg = a.border_color.g as f32 / 255.0;
    let bcb = a.border_color.b as f32 / 255.0;
    let bca = a.border_color.a as f32 / 255.0;
    let flat_color = c4(a.color) == c4(b.color) && c4(a.color) == c4(c.color);
    let tv = [a, b, c];
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let row = (y - job.y0) as usize * job.stride;
        let (mut sx0, mut sx1) = (1e30f32, -1e30f32);
        for e in 0..3 {
            let p0 = tv[e];
            let p1 = tv[(e + 1) % 3];
            let (ya, yb) = (p0.y, p1.y);
            if (py < ya && py < yb) || (py > ya && py > yb) {
                continue;
            }
            if yb == ya {
                sx0 = sx0.min(p0.x.min(p1.x));
                sx1 = sx1.max(p0.x.max(p1.x));
                continue;
            }
            let xi = p0.x + (p1.x - p0.x) * (py - ya) / (yb - ya);
            sx0 = sx0.min(xi);
            sx1 = sx1.max(xi);
        }
        if sx1 < sx0 {
            continue;
        }
        let rx0 = x0.max(sx0.floor() as i32 - 1);
        let rx1 = x1.min(sx1.ceil() as i32 + 1);
        for x in rx0..rx1 {
            let px = x as f32 + 0.5;
            let e0 = (b.x - px) * (c.y - py) - (b.y - py) * (c.x - px);
            let e1 = (c.x - px) * (a.y - py) - (c.y - py) * (a.x - px);
            let e2 = (a.x - px) * (b.y - py) - (a.y - py) * (b.x - px);
            let w0 = e0 * inv;
            let w1 = e1 * inv;
            let w2 = e2 * inv;
            if w0 < 0.0 || w1 < 0.0 || w2 < 0.0 {
                continue;
            }
            if (w0 == 0.0 && !tl[0]) || (w1 == 0.0 && !tl[1]) || (w2 == 0.0 && !tl[2]) {
                continue;
            }
            let (cr, cg, cb, ca);
            if flat_color {
                cr = a.color.r as f32 / 255.0;
                cg = a.color.g as f32 / 255.0;
                cb = a.color.b as f32 / 255.0;
                ca = a.color.a as f32 / 255.0;
            } else {
                cr =
                    (a.color.r as f32 * w0 + b.color.r as f32 * w1 + c.color.r as f32 * w2) / 255.0;
                cg =
                    (a.color.g as f32 * w0 + b.color.g as f32 * w1 + c.color.g as f32 * w2) / 255.0;
                cb =
                    (a.color.b as f32 * w0 + b.color.b as f32 * w1 + c.color.b as f32 * w2) / 255.0;
                ca =
                    (a.color.a as f32 * w0 + b.color.a as f32 * w1 + c.color.a as f32 * w2) / 255.0;
            }
            let o;
            if mode == SHADE_SOLID as i32 {
                o = Px {
                    r: cr * ca,
                    g: cg * ca,
                    b: cb * ca,
                    a: ca,
                };
            } else if mode == SHADE_TEXT as i32 {
                let u = a.u * w0 + b.u * w1 + c.u * w2;
                let v = a.v * w0 + b.v * w1 + c.v * w2;
                let cov = match tex {
                    Some(t) if t.fmt == TextureFormat::R8 => sample_r8(t, u, v),
                    _ => 1.0,
                };
                let al = ca * cov;
                o = Px {
                    r: cr * al,
                    g: cg * al,
                    b: cb * al,
                    a: al,
                };
            } else {
                let lx = a.lx * w0 + b.lx * w1 + c.lx * w2;
                let ly = a.ly * w0 + b.ly * w1 + c.ly * w2;
                let d = sd_rrect(lx, ly, hw, hh, rtl, rtr, rbr, rbl);
                if mode == SHADE_RRECT as i32 {
                    let outer = sat(0.5 - d);
                    if outer <= 0.0 {
                        continue;
                    }
                    let inner = if bw > 0.0 { sat(0.5 - (d + bw)) } else { outer };
                    let fa = ca * inner;
                    let ba = bca * (outer - inner);
                    o = Px {
                        r: cr * fa + bcr * ba,
                        g: cg * fa + bcg * ba,
                        b: cb * fa + bcb * ba,
                        a: fa + ba,
                    };
                } else if mode == SHADE_SHADOW as i32 {
                    let sigma = if bw > 0.01 { bw } else { 0.01 };
                    let al = ca * 0.5 * (1.0 - erf(d / (sigma * 1.41421356)));
                    o = Px {
                        r: cr * al,
                        g: cg * al,
                        b: cb * al,
                        a: al,
                    };
                } else {
                    let cov = sat(0.5 - d);
                    if cov <= 0.0 {
                        continue;
                    }
                    let u = a.u * w0 + b.u * w1 + c.u * w2;
                    let v = a.v * w0 + b.v * w1 + c.v * w2;
                    let t = match tex {
                        Some(t) if t.fmt == TextureFormat::Rgba8 => sample_rgba(t, u, v),
                        _ => Px {
                            r: 1.0,
                            g: 1.0,
                            b: 1.0,
                            a: 1.0,
                        },
                    };
                    let k = ca * cov;
                    o = Px {
                        r: t.r * cr * k,
                        g: t.g * cg * k,
                        b: t.b * cb * k,
                        a: t.a * k,
                    };
                }
            }
            let p = row + x as usize * 4;
            blend(&mut pixels[p..p + 4], o, job.bgra);
        }
    }
}

/// Fast path for axis aligned quads. Returns false when the quad does not qualify.
fn raster_quad(
    job: &Job,
    pixels: &mut [u8],
    q: &[Vertex],
    tex: Option<&SwTex>,
    cx0: i32,
    cy0: i32,
    cx1: i32,
    cy1: i32,
) -> bool {
    let (v0, v1, v2, v3) = (&q[0], &q[1], &q[2], &q[3]);
    if v0.y != v1.y || v1.x != v2.x || v2.y != v3.y || v3.x != v0.x {
        return false;
    }
    if v0.x >= v1.x || v0.y >= v3.y {
        return false;
    }
    if c4(v0.color) != c4(v1.color) || c4(v2.color) != c4(v3.color) {
        return false;
    }
    let mode = (v0.mode + 0.5) as i32;
    let (qx0, qy0, qx1, qy1) = (v0.x, v0.y, v1.x, v3.y);
    let x0 = cx0.max((qx0 - 0.5).ceil() as i32);
    let x1 = cx1.min((qx1 - 0.5).ceil() as i32);
    let y0 = cy0.max((qy0 - 0.5).ceil() as i32);
    let y1 = cy1.min((qy1 - 0.5).ceil() as i32);
    if x0 >= x1 || y0 >= y1 {
        return true;
    }
    let bgra = job.bgra;
    let (ri, bi) = if bgra { (2, 0) } else { (0, 2) };
    let qh = qy1 - qy0;
    let qw = qx1 - qx0;
    let gradient = c4(v0.color) != c4(v3.color);
    let (hw, hh, bw) = (v0.hw, v0.hh, v0.border);
    let rmax0 = if v0.r_tl > v0.r_tr { v0.r_tl } else { v0.r_tr };
    let rmax1 = if v0.r_br > v0.r_bl { v0.r_br } else { v0.r_bl };
    let mut rmax = if rmax0 > rmax1 { rmax0 } else { rmax1 };
    let m = if hw < hh { hw } else { hh };
    if m < rmax {
        rmax = m;
    }
    let bcr = v0.border_color.r as f32 / 255.0;
    let bcg = v0.border_color.g as f32 / 255.0;
    let bcb = v0.border_color.b as f32 / 255.0;
    let bca = v0.border_color.a as f32 / 255.0;
    let du = (v1.u - v0.u) / qw;
    let dv = (v3.v - v0.v) / qh;
    let text_exact = mode == SHADE_TEXT as i32
        && match tex {
            Some(t) => {
                (du * t.w as f32 - 1.0).abs() < 0.001 && (dv * t.h as f32 - 1.0).abs() < 0.001
            }
            None => false,
        };
    for y in y0..y1 {
        let py = y as f32 + 0.5;
        let ty = (py - qy0) / qh;
        let (cr, cg, cb, ca);
        if gradient {
            cr = (v0.color.r as f32 + (v3.color.r as f32 - v0.color.r as f32) * ty) / 255.0;
            cg = (v0.color.g as f32 + (v3.color.g as f32 - v0.color.g as f32) * ty) / 255.0;
            cb = (v0.color.b as f32 + (v3.color.b as f32 - v0.color.b as f32) * ty) / 255.0;
            ca = (v0.color.a as f32 + (v3.color.a as f32 - v0.color.a as f32) * ty) / 255.0;
        } else {
            cr = v0.color.r as f32 / 255.0;
            cg = v0.color.g as f32 / 255.0;
            cb = v0.color.b as f32 / 255.0;
            ca = v0.color.a as f32 / 255.0;
        }
        let mut opaque = [0u8; 4];
        opaque[ri] = (cr * 255.0 + 0.5) as u8;
        opaque[1] = (cg * 255.0 + 0.5) as u8;
        opaque[bi] = (cb * 255.0 + 0.5) as u8;
        opaque[3] = 255;
        let ly = v0.ly + (py - qy0);
        let ay = ly.abs();
        let row = (y - job.y0) as usize * job.stride;
        if mode == SHADE_TEXT as i32 {
            let vv = v0.v + (py - qy0) * dv;
            let tyi = (vv * tex.map(|t| t.h).unwrap_or(1) as f32) as i32;
            for x in x0..x1 {
                let px = x as f32 + 0.5;
                let cov;
                match tex {
                    Some(t) if t.fmt == TextureFormat::R8 => {
                        if text_exact {
                            let txi = ((v0.u + (px - qx0) * du) * t.w as f32) as i32;
                            if txi < 0 || txi >= t.w || tyi < 0 || tyi >= t.h {
                                continue;
                            }
                            let tv = t.data[tyi as usize * t.w as usize + txi as usize];
                            if tv == 0 {
                                continue;
                            }
                            cov = tv as f32 / 255.0;
                        } else {
                            cov = sample_r8(t, v0.u + (px - qx0) * du, vv);
                        }
                    }
                    _ => cov = 1.0,
                }
                let al = ca * cov;
                let p = row + x as usize * 4;
                blend(
                    &mut pixels[p..p + 4],
                    Px {
                        r: cr * al,
                        g: cg * al,
                        b: cb * al,
                        a: al,
                    },
                    bgra,
                );
            }
            continue;
        }
        for x in x0..x1 {
            let px = x as f32 + 0.5;
            let lx = v0.lx + (px - qx0);
            let p = row + x as usize * 4;
            let o;
            if mode == SHADE_SOLID as i32 {
                if ca >= 0.999 {
                    pixels[p..p + 4].copy_from_slice(&opaque);
                    continue;
                }
                o = Px {
                    r: cr * ca,
                    g: cg * ca,
                    b: cb * ca,
                    a: ca,
                };
            } else if mode == SHADE_RRECT as i32 {
                let ax = lx.abs();
                let inset = bw + 0.5;
                let deep = (ax <= hw - inset - rmax && ay <= hh - inset)
                    || (ax <= hw - inset && ay <= hh - inset - rmax);
                if deep {
                    if ca >= 0.999 {
                        pixels[p..p + 4].copy_from_slice(&opaque);
                        continue;
                    }
                    if ca <= 0.0005 {
                        continue;
                    }
                    o = Px {
                        r: cr * ca,
                        g: cg * ca,
                        b: cb * ca,
                        a: ca,
                    };
                } else {
                    let d = sd_rrect(lx, ly, hw, hh, v0.r_tl, v0.r_tr, v0.r_br, v0.r_bl);
                    let outer = sat(0.5 - d);
                    if outer <= 0.0 {
                        continue;
                    }
                    let inner = if bw > 0.0 { sat(0.5 - (d + bw)) } else { outer };
                    let fa = ca * inner;
                    let ba = bca * (outer - inner);
                    o = Px {
                        r: cr * fa + bcr * ba,
                        g: cg * fa + bcg * ba,
                        b: cb * fa + bcb * ba,
                        a: fa + ba,
                    };
                }
            } else if mode == SHADE_SHADOW as i32 {
                let sigma = if bw > 0.01 { bw } else { 0.01 };
                // well inside the shape the shadow is flat (z <= -2.8: erf is -1 to 4 digits):
                // skip the SDF and erf for the bulk of a card's area
                let k = 2.8 * sigma * 1.41421356;
                let ax = lx.abs();
                let al = if (ax <= hw - k - rmax && ay <= hh - k)
                    || (ax <= hw - k && ay <= hh - k - rmax)
                {
                    ca
                } else {
                    let d = sd_rrect(lx, ly, hw, hh, v0.r_tl, v0.r_tr, v0.r_br, v0.r_bl);
                    let z = d / (sigma * 1.41421356);
                    if z > 2.8 {
                        continue;
                    }
                    ca * 0.5 * (1.0 - erf(z))
                };
                o = Px {
                    r: cr * al,
                    g: cg * al,
                    b: cb * al,
                    a: al,
                };
            } else {
                let d = sd_rrect(lx, ly, hw, hh, v0.r_tl, v0.r_tr, v0.r_br, v0.r_bl);
                let cov = sat(0.5 - d);
                if cov <= 0.0 {
                    continue;
                }
                let u = v0.u + (px - qx0) * du;
                let vv = v0.v + (py - qy0) * dv;
                let t = match tex {
                    Some(t) if t.fmt == TextureFormat::Rgba8 => sample_rgba(t, u, vv),
                    _ => Px {
                        r: 1.0,
                        g: 1.0,
                        b: 1.0,
                        a: 1.0,
                    },
                };
                let k = ca * cov;
                o = Px {
                    r: t.r * cr * k,
                    g: t.g * cg * k,
                    b: t.b * cb * k,
                    a: t.a * k,
                };
            }
            blend(&mut pixels[p..p + 4], o, bgra);
        }
    }
    true
}

fn sw_run(job: &Job, pixels: &mut [u8]) {
    let dd = job.dd;
    // clear this band here, on its own thread, not the whole frame up front on one
    let cc = dd.clear_color;
    let c = if job.bgra {
        [cc.b, cc.g, cc.r, 255]
    } else {
        [cc.r, cc.g, cc.b, 255]
    };
    for y in 0..(job.y1 - job.y0).max(0) as usize {
        if !job.clear {
            break;
        }
        let row = &mut pixels[y * job.stride..y * job.stride + job.width as usize * 4];
        for px in row.chunks_exact_mut(4) {
            px.copy_from_slice(&c);
        }
    }
    for cmd in dd.commands {
        let cx0 = job.x0.max(cmd.clip.x.floor() as i32);
        let cy0 = job.y0.max(cmd.clip.y.floor() as i32);
        let cx1 = job.x1.min((cmd.clip.x + cmd.clip.w).ceil() as i32);
        let cy1 = job.y1.min((cmd.clip.y + cmd.clip.h).ceil() as i32);
        if cx0 >= cx1 || cy0 >= cy1 {
            continue;
        }
        let tid = if cmd.texture != 0 {
            cmd.texture
        } else {
            dd.font_atlas
        };
        let tex = job.tex.get(tid.wrapping_sub(1)).and_then(|t| t.as_ref());
        let base = cmd.index_offset as usize;
        let n = cmd.index_count as usize;
        let mut k = 0usize;
        while k + 2 < n {
            let ix = &dd.indices[base + k..];
            if k + 5 < n
                && ix[3] == ix[0]
                && ix[4] == ix[2]
                && ix[1] == ix[0] + 1
                && ix[2] == ix[0] + 2
                && ix[5] == ix[0] + 3
            {
                let q = &dd.vertices[ix[0] as usize..ix[0] as usize + 4];
                if raster_quad(job, pixels, q, tex, cx0, cy0, cx1, cy1) {
                    k += 6;
                    continue;
                }
            }
            raster_tri(
                job,
                pixels,
                &dd.vertices[ix[0] as usize],
                &dd.vertices[ix[1] as usize],
                &dd.vertices[ix[2] as usize],
                tex,
                cx0,
                cy0,
                cx1,
                cy1,
            );
            k += 3;
        }
    }
}

impl SwRenderer {
    /// Renders draw data into a pixel buffer of width x height (stride in bytes).
    pub fn render(
        &self,
        dd: &DrawData,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        stride: i32,
        fmt: SwFormat,
    ) {
        self.render_rect(
            dd,
            pixels,
            width,
            height,
            stride,
            fmt,
            true,
            (0, 0, width, height),
        );
    }

    /// Like `render`, but without clearing: the draw data is blended over what `pixels` already holds, and only
    /// inside `clip` (x, y, w, h in pixels). For a host that draws its own frame and lays grail over parts of it.
    #[allow(clippy::too_many_arguments)]
    pub fn render_over(
        &self,
        dd: &DrawData,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        stride: i32,
        fmt: SwFormat,
        clip: (i32, i32, i32, i32),
    ) {
        self.render_rect(dd, pixels, width, height, stride, fmt, false, clip);
    }

    /// Draws `dd` inside `clip`. A backdrop blur needs every pixel drawn before it, across the threads' bands: the
    /// commands are drawn in runs, each blur in between them on this thread.
    #[allow(clippy::too_many_arguments)]
    fn render_rect(
        &self,
        dd: &DrawData,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        stride: i32,
        fmt: SwFormat,
        clear: bool,
        clip: (i32, i32, i32, i32),
    ) {
        if !dd.commands.iter().any(|c| c.blur > 0.0) {
            self.render_run(dd, pixels, width, height, stride, fmt, clear, clip);
            return;
        }
        let (mut start, mut clear) = (0, clear);
        for (k, c) in dd.commands.iter().enumerate() {
            if c.blur <= 0.0 {
                continue;
            }
            let run = DrawData {
                commands: &dd.commands[start..k],
                ..*dd
            };
            self.render_run(&run, pixels, width, height, stride, fmt, clear, clip);
            clear = false;
            start = k + 1;
            let r = (
                c.clip.x.floor() as i32,
                c.clip.y.floor() as i32,
                (c.clip.x + c.clip.w).ceil() as i32,
                (c.clip.y + c.clip.h).ceil() as i32,
            );
            let x0 = r.0.max(clip.0).max(0);
            let y0 = r.1.max(clip.1).max(0);
            let x1 = r.2.min(clip.0 + clip.2).min(width);
            let y1 = r.3.min(clip.1 + clip.3).min(height);
            if x0 < x1 && y0 < y1 {
                // the rounded corners are the blurred box's, not of the part of it inside `clip`
                let shape = (c.clip.x, c.clip.y, c.clip.w, c.clip.h, c.blur_radius);
                backdrop_blur(pixels, stride as usize, (x0, y0, x1, y1), c.blur, shape);
            }
        }
        let run = DrawData {
            commands: &dd.commands[start..],
            ..*dd
        };
        self.render_run(&run, pixels, width, height, stride, fmt, clear, clip);
    }

    #[allow(clippy::too_many_arguments)]
    fn render_run(
        &self,
        dd: &DrawData,
        pixels: &mut [u8],
        width: i32,
        height: i32,
        stride: i32,
        fmt: SwFormat,
        clear: bool,
        clip: (i32, i32, i32, i32),
    ) {
        let stride = stride as usize;
        let (x0, x1) = (clip.0.max(0), (clip.0 + clip.2).min(width));
        let (top, bottom) = (clip.1.max(0), (clip.1 + clip.3).min(height));
        if x0 >= x1 || top >= bottom {
            return;
        }
        let rows = bottom - top;
        let mut threads = self.threads;
        if rows < 64 || dd.indices.len() < 600 {
            threads = 1;
        }
        if threads > rows / 16 {
            threads = 1.max(rows / 16);
        }
        let band = (rows + threads - 1) / threads;
        let bgra = fmt == SwFormat::Bgra;
        let mk = |t: i32| Job {
            dd,
            tex: &self.tex,
            width,
            stride,
            bgra,
            y0: top + t * band,
            y1: bottom.min(top + (t + 1) * band),
            clear,
            x0,
            x1,
        };
        let used = &mut pixels[top as usize * stride..bottom as usize * stride];
        if threads == 1 {
            sw_run(&mk(0), used);
            return;
        }
        std::thread::scope(|s| {
            let mut rest = used;
            let mut t = 0;
            let mut handles = Vec::new();
            while t < threads {
                let job = mk(t);
                let rows = (job.y1 - job.y0).max(0) as usize;
                let (mine, tail) = rest.split_at_mut(rows * stride);
                rest = tail;
                if t == threads - 1 {
                    sw_run(&job, mine);
                } else {
                    handles.push(s.spawn(move || sw_run(&job, mine)));
                }
                t += 1;
            }
            for h in handles {
                h.join().unwrap();
            }
        });
    }
}

/// Blurs the pixels in `area` (x0, y0, x1, y1, device px) in place, reading only those pixels (the edges clamp): a
/// gaussian of `sigma` (device px), from three box blurs on a copy shrunk to about a sixth of the sigma a pixel, then
/// scaled back up. `shape` (x, y, w, h, corner radius): the blurred box; outside its rounded corners the pixels stay as
/// they were. Every channel is blurred alike, so it works on RGBA and BGRA.
fn backdrop_blur(
    pixels: &mut [u8],
    stride: usize,
    area: (i32, i32, i32, i32),
    sigma: f32,
    shape: (f32, f32, f32, f32, f32),
) {
    let (x0, y0, x1, y1) = area;
    let (w, h) = ((x1 - x0) as usize, (y1 - y0) as usize);
    let f = ((sigma / 6.0).floor() as usize).clamp(1, 16);
    let (sw, sh) = (w.div_ceil(f), h.div_ceil(f));
    // shrink: the mean of each f x f block
    let mut small = vec![[0f32; 4]; sw * sh];
    for sy in 0..sh {
        for sx in 0..sw {
            let mut acc = [0f32; 4];
            let mut n = 0f32;
            for y in sy * f..((sy + 1) * f).min(h) {
                let row = (y0 as usize + y) * stride;
                for x in sx * f..((sx + 1) * f).min(w) {
                    let p = row + (x0 as usize + x) * 4;
                    for c in 0..4 {
                        acc[c] += pixels[p + c] as f32;
                    }
                    n += 1.0;
                }
            }
            small[sy * sw + sx] = acc.map(|v| v / n);
        }
    }
    // three box blurs of the same width make a near gaussian of the shrunk sigma
    let s = sigma / f as f32;
    let radius = ((((12.0 * s * s / 3.0) + 1.0).sqrt() - 1.0) * 0.5)
        .round()
        .max(1.0) as usize;
    let mut tmp = vec![[0f32; 4]; sw * sh];
    for _ in 0..3 {
        box_pass(&small, &mut tmp, sw, sh, radius, true);
        box_pass(&tmp, &mut small, sw, sh, radius, false);
    }
    // back up, bilinear (each row's two source rows mixed once, then across), kept inside the rounded box
    let (bx, by, bw, bh, rad) = shape;
    let rad = rad.min(bw * 0.5).min(bh * 0.5).max(0.0);
    let at = |k: usize, n: usize| {
        let v = ((k as f32 + 0.5) / f as f32 - 0.5).clamp(0.0, (n - 1) as f32);
        let a = v as usize;
        (a, (a + 1).min(n - 1), v - a as f32)
    };
    let cols: Vec<(usize, usize, f32)> = (0..w).map(|x| at(x, sw)).collect();
    let mut line = vec![[0f32; 4]; sw];
    for y in 0..h {
        let py = y0 as f32 + y as f32 + 0.5;
        let (ya, yb, t) = at(y, sh);
        for (sx, l) in line.iter_mut().enumerate() {
            let (a, b) = (small[ya * sw + sx], small[yb * sw + sx]);
            *l = [0, 1, 2, 3].map(|c| a[c] + (b[c] - a[c]) * t);
        }
        // only the rows by the rounded corners need their pixels' cover
        let corners = rad > 0.0 && (py < by + rad || py > by + bh - rad);
        let row = (y0 as usize + y) * stride;
        for (x, &(xa, xb, u)) in cols.iter().enumerate() {
            let cover = if corners {
                corner_cover(x0 as f32 + x as f32 + 0.5, py, (bx, by, bw, bh), rad)
            } else {
                1.0
            };
            if cover <= 0.0 {
                continue;
            }
            let (a, b) = (line[xa], line[xb]);
            let p = row + (x0 as usize + x) * 4;
            let px = &mut pixels[p..p + 4];
            for c in 0..4 {
                let v = a[c] + (b[c] - a[c]) * u;
                let v = if cover >= 1.0 {
                    v
                } else {
                    px[c] as f32 + (v - px[c] as f32) * cover
                };
                px[c] = (v + 0.5) as u8; // `as` saturates: no clamp, and no call to round
            }
        }
    }
}

/// One box blur pass of `radius` along rows (`across`) or columns, the edges clamped.
fn box_pass(
    src: &[[f32; 4]],
    dst: &mut [[f32; 4]],
    w: usize,
    h: usize,
    radius: usize,
    across: bool,
) {
    let (len, lines) = if across { (w, h) } else { (h, w) };
    let at = |line: usize, k: usize| if across { line * w + k } else { k * w + line };
    let r = radius as isize;
    let n = (2 * radius + 1) as f32;
    let last = len as isize - 1;
    for line in 0..lines {
        let mut acc = [0f32; 4];
        for k in -r..=r {
            let v = src[at(line, k.clamp(0, last) as usize)];
            for c in 0..4 {
                acc[c] += v[c];
            }
        }
        for k in 0..len as isize {
            dst[at(line, k as usize)] = acc.map(|v| v / n);
            let (out, inn) = (
                src[at(line, (k - r).clamp(0, last) as usize)],
                src[at(line, (k + r + 1).clamp(0, last) as usize)],
            );
            for c in 0..4 {
                acc[c] += inn[c] - out[c];
            }
        }
    }
}

/// How much of the pixel centered at (x, y) lies inside the box `b` with corners of `rad` (0..1, a pixel of soft edge).
fn corner_cover(x: f32, y: f32, b: (f32, f32, f32, f32), rad: f32) -> f32 {
    let (bx, by, bw, bh) = b;
    if rad <= 0.0 {
        return 1.0;
    }
    let cx = x.clamp(bx + rad, bx + bw - rad);
    let cy = y.clamp(by + rad, by + bh - rad);
    let (dx, dy) = (x - cx, y - cy);
    if dx == 0.0 && dy == 0.0 {
        return 1.0;
    }
    let d = (dx * dx + dy * dy).sqrt() - rad;
    (0.5 - d).clamp(0.0, 1.0)
}

#[cfg(test)]
mod tests {
    use crate::*;

    fn frame(ui: &mut Ctx) {
        ui.begin_frame(1.0 / 60.0);
        ui.column(
            Boxed {
                pad: 8.0,
                ..Default::default()
            },
            |ui| {
                ui.boxed(
                    Boxed {
                        width: px(40.0),
                        height: px(40.0),
                        bg: Color::ACCENT,
                        radius: 10.0,
                        ..Default::default()
                    },
                    |_| {},
                );
            },
        );
        ui.end_frame();
    }

    #[test]
    fn render_over_blends_like_render_and_stays_inside_its_clip() {
        let sw = SwRenderer::shared();
        let mut ui = Ctx::new(&CtxDesc::default());
        ui.set_renderer(Some(Box::new(sw.clone())));
        ui.set_viewport(64.0, 64.0, 1.0);
        frame(&mut ui);
        frame(&mut ui);
        let dd = ui.draw_data();
        let (w, h) = (dd.width_px, dd.height_px);
        let n = (w * h * 4) as usize;
        let mut full = vec![0u8; n];
        sw.borrow()
            .render(&dd, &mut full, w, h, w * 4, render_sw::SwFormat::Bgra);

        // over a buffer that already holds the clear color: the same pixels as a full render
        let cc = dd.clear_color;
        let mut over: Vec<u8> = [cc.b, cc.g, cc.r, 255].repeat((w * h) as usize);
        sw.borrow().render_over(
            &dd,
            &mut over,
            w,
            h,
            w * 4,
            render_sw::SwFormat::Bgra,
            (0, 0, w, h),
        );
        assert_eq!(over, full);

        // clipped to the left half: the right half keeps what it had, and nothing is cleared
        let mut half = vec![7u8; n];
        sw.borrow().render_over(
            &dd,
            &mut half,
            w,
            h,
            w * 4,
            render_sw::SwFormat::Bgra,
            (0, 0, w / 2, h),
        );
        for y in 0..h as usize {
            for x in 0..w as usize {
                let p = &half[(y * w as usize + x) * 4..][..4];
                if x >= w as usize / 2 {
                    assert_eq!(p, [7, 7, 7, 7], "outside the clip at {x},{y}");
                }
            }
        }
        assert_eq!(
            &half[0..4],
            &[7, 7, 7, 7],
            "the transparent background is not cleared"
        );
        let inside = ((20 * w + 20) * 4) as usize;
        assert_eq!(
            &half[inside..inside + 4],
            &full[inside..inside + 4],
            "the box is drawn inside the clip"
        );

        // an empty or off-screen clip draws nothing
        let mut none = vec![7u8; n];
        sw.borrow().render_over(
            &dd,
            &mut none,
            w,
            h,
            w * 4,
            render_sw::SwFormat::Bgra,
            (w, 0, 10, 10),
        );
        sw.borrow().render_over(
            &dd,
            &mut none,
            w,
            h,
            w * 4,
            render_sw::SwFormat::Bgra,
            (0, 0, 0, 0),
        );
        assert!(none.iter().all(|&b| b == 7));
    }

    #[test]
    fn a_backdrop_blur_softens_inside_and_keeps_the_rounded_corners_sharp() {
        // stripes, one pixel black, one white
        let (w, h) = (64usize, 48usize);
        let mut px = vec![0u8; w * h * 4];
        for y in 0..h {
            for x in 0..w {
                let v = if x % 2 == 0 { 255 } else { 0 };
                px[(y * w + x) * 4..(y * w + x) * 4 + 4].copy_from_slice(&[v, v, v, 255]);
            }
        }
        let before = px.clone();
        super::backdrop_blur(
            &mut px,
            w * 4,
            (0, 0, w as i32, h as i32),
            12.0,
            (0.0, 0.0, w as f32, h as f32, 16.0),
        );
        let at = |p: &[u8], x: usize, y: usize| p[(y * w + x) * 4];
        let mid = at(&px, 32, 24) as i32;
        assert!((mid - 128).abs() < 24, "the stripes blur to grey: {mid}");
        assert_eq!(
            at(&px, 0, 0),
            at(&before, 0, 0),
            "outside the rounded corner: untouched"
        );
        assert_eq!(px[(24 * w + 32) * 4 + 3], 255, "opaque stays opaque");
    }
}
