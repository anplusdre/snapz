//! Draw list: every shape becomes vertices of one format; rounded rectangles
//! and shadows are signed distance fields.
use crate::ctx::{clampf, fmax, fmin, rect_intersect, rgba, PI};
use crate::theme::alpha;
use crate::*;

#[derive(Clone, Copy, Default)]
pub(crate) struct Xform {
    pub scale: f32,
    pub ox: f32,
    pub oy: f32,
    pub alpha: f32,
}

#[derive(Default)]
pub(crate) struct DrawList {
    pub vtx: Vec<Vertex>,
    pub idx: Vec<u32>,
    pub cmd: Vec<DrawCmd>,
    pub clip_stack: Vec<Rect>,
    pub xform_stack: Vec<Xform>,
    pub cur_tex: Texture,
}

/// Raw triangle vertex with a color (points).
#[derive(Clone, Copy, Default)]
pub(crate) struct CVert {
    pub x: f32,
    pub y: f32,
    pub c: Color,
}

#[inline]
fn xa(mut c: Color, a: f32) -> Color {
    if a >= 1.0 {
        return c;
    }
    c.a = (c.a as f32 * a + 0.5) as u8;
    c
}

#[inline]
fn scale_corners(c: Corners, s: f32) -> Corners {
    Corners {
        tl: c.tl * s,
        tr: c.tr * s,
        br: c.br * s,
        bl: c.bl * s,
    }
}

impl Ctx {
    fn cur_cmd(&mut self) -> usize {
        let dl = &mut self.dl;
        let clip = *dl.clip_stack.last().unwrap();
        if let Some(c) = dl.cmd.last_mut() {
            if c.blur == 0.0 && c.texture == dl.cur_tex && bits_eq(c.clip, clip) {
                return dl.cmd.len() - 1;
            }
            if c.index_count == 0 && c.blur == 0.0 {
                c.texture = dl.cur_tex;
                c.clip = clip;
                return dl.cmd.len() - 1;
            }
        }
        dl.cmd.push(DrawCmd {
            clip,
            texture: dl.cur_tex,
            index_offset: dl.idx.len() as u32,
            index_count: 0,
            blur: 0.0,
            blur_radius: 0.0,
        });
        dl.cmd.len() - 1
    }

    /// Blurs everything drawn so far inside `r` (logical pixels, gaussian `sigma` in logical pixels).
    /// Shapes drawn after it sit on top of the blurred backdrop. Ignored by the software renderer.
    pub fn draw_backdrop_blur(&mut self, r: Rect, sigma: f32) {
        self.draw_backdrop_blur_rounded(r, sigma, 0.0);
    }

    /// `draw_backdrop_blur` kept inside rounded corners of `radius` (logical pixels): the corners' outside stays sharp.
    pub fn draw_backdrop_blur_rounded(&mut self, r: Rect, sigma: f32, radius: f32) {
        if sigma <= 0.0 {
            return;
        }
        let s = self.scale;
        let x = self.xf();
        let px = Rect {
            x: r.x * s * x.scale + x.ox,
            y: r.y * s * x.scale + x.oy,
            w: r.w * s * x.scale,
            h: r.h * s * x.scale,
        };
        let clip = rect_intersect(*self.dl.clip_stack.last().unwrap(), px);
        if clip.w <= 0.0 || clip.h <= 0.0 {
            return;
        }
        let dl = &mut self.dl;
        dl.cmd.push(DrawCmd {
            clip,
            texture: dl.cur_tex,
            index_offset: dl.idx.len() as u32,
            index_count: 0,
            blur: sigma * s * x.scale,
            blur_radius: radius * s * x.scale,
        });
    }

    pub(crate) fn draw_reset(&mut self) {
        let dl = &mut self.dl;
        dl.vtx.clear();
        dl.idx.clear();
        dl.cmd.clear();
        dl.clip_stack.clear();
        dl.clip_stack.push(Rect {
            x: 0.0,
            y: 0.0,
            w: self.vw * self.scale,
            h: self.vh * self.scale,
        });
        dl.xform_stack.clear();
        dl.xform_stack.push(Xform {
            scale: 1.0,
            ox: 0.0,
            oy: 0.0,
            alpha: 1.0,
        });
        dl.cur_tex = 0;
    }

    pub(crate) fn push_xform(
        &mut self,
        s: f32,
        mut ox: f32,
        mut oy: f32,
        alpha: f32,
        mut tx: f32,
        mut ty: f32,
    ) {
        if self.dl.xform_stack.len() >= 32 {
            return;
        }
        let p = *self.dl.xform_stack.last().unwrap();
        let sc = self.scale;
        ox *= sc;
        oy *= sc;
        tx *= sc;
        ty *= sc;
        let bx = ox - ox * s + tx;
        let by = oy - oy * s + ty;
        self.dl.xform_stack.push(Xform {
            scale: s * p.scale,
            ox: bx * p.scale + p.ox,
            oy: by * p.scale + p.oy,
            alpha: alpha * p.alpha,
        });
    }

    pub(crate) fn pop_xform(&mut self) {
        if self.dl.xform_stack.len() > 1 {
            self.dl.xform_stack.pop();
        }
    }

    #[inline]
    pub(crate) fn xf(&self) -> Xform {
        *self.dl.xform_stack.last().unwrap()
    }

    pub fn push_clip(&mut self, r: Rect) {
        let x = self.xf();
        let s = self.scale;
        let px = Rect {
            x: r.x * s * x.scale + x.ox,
            y: r.y * s * x.scale + x.oy,
            w: r.w * s * x.scale,
            h: r.h * s * x.scale,
        };
        let x0 = px.x.floor();
        let y0 = px.y.floor();
        let x1 = (px.x + px.w).ceil();
        let y1 = (px.y + px.h).ceil();
        let px = Rect {
            x: x0,
            y: y0,
            w: x1 - x0,
            h: y1 - y0,
        };
        let cur = *self.dl.clip_stack.last().unwrap();
        if self.dl.clip_stack.len() < 64 {
            self.dl.clip_stack.push(rect_intersect(cur, px));
        }
    }

    pub fn pop_clip(&mut self) {
        if self.dl.clip_stack.len() > 1 {
            self.dl.clip_stack.pop();
        }
    }

    /// Reserves vertices/indices in the current command; returns the base vertex index.
    fn reserve(&mut self, nv: usize, ni: usize) -> u32 {
        let c = self.cur_cmd();
        let dl = &mut self.dl;
        let base = dl.vtx.len() as u32;
        dl.vtx.resize(dl.vtx.len() + nv, Vertex::default());
        dl.idx.reserve(ni);
        dl.cmd[c].index_count += ni as u32;
        base
    }

    fn clip_rejects(&self, x0: f32, y0: f32, x1: f32, y1: f32) -> bool {
        let c = *self.dl.clip_stack.last().unwrap();
        x1 < c.x || y1 < c.y || x0 > c.x + c.w || y0 > c.y + c.h || c.w <= 0.0 || c.h <= 0.0
    }

    #[allow(clippy::too_many_arguments)]
    fn sdf_quad(
        &mut self,
        cx: f32,
        cy: f32,
        hw: f32,
        hh: f32,
        expand: f32,
        rad: Corners,
        border: f32,
        mode: f32,
        cc: [Color; 4],
        bc: Color,
        tex: Texture,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
    ) {
        let x = self.xf();
        let s = x.scale;
        let ncx = cx * s + x.ox;
        let ncy = cy * s + x.oy;
        let nhw = hw * s;
        let nhh = hh * s;
        let mut ne = expand * s;
        if mode == SHADE_RRECT || mode == SHADE_IMAGE {
            ne = fmax(ne, 1.0);
        }
        let x0 = ncx - nhw - ne;
        let y0 = ncy - nhh - ne;
        let x1 = ncx + nhw + ne;
        let y1 = ncy + nhh + ne;
        if self.clip_rejects(x0, y0, x1, y1) {
            return;
        }
        let a = x.alpha;
        self.dl.cur_tex = tex;
        let base = self.reserve(4, 6);
        let pxs = [x0, x1, x1, x0];
        let pys = [y0, y0, y1, y1];
        let uu = [u0, u1, u1, u0];
        let vv = [v0, v0, v1, v1];
        let maxr = fmin(nhw, nhh);
        let v = &mut self.dl.vtx[base as usize..base as usize + 4];
        for i in 0..4 {
            let q = &mut v[i];
            q.x = pxs[i];
            q.y = pys[i];
            q.lx = pxs[i] - ncx;
            q.ly = pys[i] - ncy;
            q.hw = nhw;
            q.hh = nhh;
            q.r_tl = fmin(rad.tl * s, maxr);
            q.r_tr = fmin(rad.tr * s, maxr);
            q.r_br = fmin(rad.br * s, maxr);
            q.r_bl = fmin(rad.bl * s, maxr);
            if mode == SHADE_SHADOW {
                q.r_tl = rad.tl * s;
                q.r_tr = rad.tr * s;
                q.r_br = rad.br * s;
                q.r_bl = rad.bl * s;
            }
            q.border = border * s;
            q.mode = mode;
            q.color = xa(cc[i], a);
            q.border_color = xa(bc, a);
            q.u = uu[i];
            q.v = vv[i];
        }
        if mode == SHADE_IMAGE && ne > 0.0 {
            let du = (u1 - u0) / (2.0 * nhw);
            let dv = (v1 - v0) / (2.0 * nhh);
            for q in v.iter_mut() {
                q.u = u0 + (q.lx + nhw) * du;
                q.v = v0 + (q.ly + nhh) * dv;
            }
        }
        self.dl
            .idx
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    pub fn draw_rect(&mut self, r: Rect, rad: Corners, fill: Color) {
        let fill = self.color_of(fill);
        if fill.a == 0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let s = self.scale;
        self.sdf_quad(
            (r.x + r.w * 0.5) * s,
            (r.y + r.h * 0.5) * s,
            r.w * 0.5 * s,
            r.h * 0.5 * s,
            1.0,
            scale_corners(rad, s),
            0.0,
            SHADE_RRECT,
            [fill; 4],
            fill,
            0,
            0.0,
            0.0,
            0.0,
            0.0,
        );
    }

    pub fn draw_rect_border(&mut self, r: Rect, rad: Corners, fill: Color, border: Color, bw: f32) {
        let fill = self.color_of(fill);
        let border = self.color_of(border);
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        if bw <= 0.0 || border.a == 0 {
            self.draw_rect(r, rad, fill);
            return;
        }
        let s = self.scale;
        let bpx = fmax(bw * s, 1.0);
        self.sdf_quad(
            (r.x + r.w * 0.5) * s,
            (r.y + r.h * 0.5) * s,
            r.w * 0.5 * s,
            r.h * 0.5 * s,
            1.0,
            scale_corners(rad, s),
            bpx,
            SHADE_RRECT,
            [fill; 4],
            border,
            0,
            0.0,
            0.0,
            0.0,
            0.0,
        );
    }

    pub fn draw_rect_gradient(&mut self, r: Rect, rad: Corners, top: Color, bottom: Color) {
        let top = self.color_of(top);
        let bottom = self.color_of(bottom);
        if r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let s = self.scale;
        self.sdf_quad(
            (r.x + r.w * 0.5) * s,
            (r.y + r.h * 0.5) * s,
            r.w * 0.5 * s,
            r.h * 0.5 * s,
            1.0,
            scale_corners(rad, s),
            0.0,
            SHADE_RRECT,
            [top, top, bottom, bottom],
            top,
            0,
            0.0,
            0.0,
            0.0,
            0.0,
        );
    }

    pub fn draw_shadow(
        &mut self,
        r: Rect,
        rad: Corners,
        blur: f32,
        spread: f32,
        off: Vec2,
        color: Color,
    ) {
        let color = self.color_of(color);
        if color.a == 0 {
            return;
        }
        let s = self.scale;
        let sigma = fmax(blur * 0.5, 0.5) * s;
        let hw = (r.w * 0.5 + spread) * s;
        let hh = (r.h * 0.5 + spread) * s;
        if hw <= 0.0 || hh <= 0.0 {
            return;
        }
        let mut rr = scale_corners(rad, s);
        rr.tl += spread * s;
        rr.tr += spread * s;
        rr.br += spread * s;
        rr.bl += spread * s;
        let cx = (r.x + r.w * 0.5 + off.x) * s;
        let cy = (r.y + r.h * 0.5 + off.y) * s;
        self.sdf_quad(
            cx,
            cy,
            hw,
            hh,
            sigma * 3.0,
            rr,
            sigma,
            SHADE_SHADOW,
            [color; 4],
            color,
            0,
            0.0,
            0.0,
            0.0,
            0.0,
        );
    }

    pub fn draw_circle(&mut self, c: Vec2, radius: f32, color: Color) {
        let r = Rect {
            x: c.x - radius,
            y: c.y - radius,
            w: radius * 2.0,
            h: radius * 2.0,
        };
        self.draw_rect(r, corners(radius), color);
    }

    pub fn draw_image(&mut self, tex: Texture, r: Rect, uv: Rect, rad: Corners, tint: Color) {
        let mut tint = self.color_of(tint);
        if tint.a == 0 && !tint.is_token() {
            tint = rgba(255, 255, 255, 255);
        }
        if tex == 0 || r.w <= 0.0 || r.h <= 0.0 {
            return;
        }
        let s = self.scale;
        self.sdf_quad(
            (r.x + r.w * 0.5) * s,
            (r.y + r.h * 0.5) * s,
            r.w * 0.5 * s,
            r.h * 0.5 * s,
            0.0,
            scale_corners(rad, s),
            0.0,
            SHADE_IMAGE,
            [tint; 4],
            tint,
            tex,
            uv.x,
            uv.y,
            uv.x + uv.w,
            uv.y + uv.h,
        );
    }

    /// Coordinates already in pixels.
    pub(crate) fn draw_glyph_quad(
        &mut self,
        mut x0: f32,
        mut y0: f32,
        mut x1: f32,
        mut y1: f32,
        u0: f32,
        v0: f32,
        u1: f32,
        v1: f32,
        mut c: Color,
    ) {
        let x = self.xf();
        if !(x.scale == 1.0 && x.ox == 0.0 && x.oy == 0.0 && x.alpha == 1.0) {
            x0 = x0 * x.scale + x.ox;
            y0 = y0 * x.scale + x.oy;
            x1 = x1 * x.scale + x.ox;
            y1 = y1 * x.scale + x.oy;
            c = xa(c, x.alpha);
        }
        if self.clip_rejects(x0, y0, x1, y1) {
            return;
        }
        self.dl.cur_tex = 0;
        let base = self.reserve(4, 6);
        let pxs = [x0, x1, x1, x0];
        let pys = [y0, y0, y1, y1];
        let uu = [u0, u1, u1, u0];
        let vv = [v0, v0, v1, v1];
        for i in 0..4 {
            let q = &mut self.dl.vtx[base as usize + i];
            q.x = pxs[i];
            q.y = pys[i];
            q.u = uu[i];
            q.v = vv[i];
            q.mode = SHADE_TEXT;
            q.color = c;
        }
        self.dl
            .idx
            .extend_from_slice(&[base, base + 1, base + 2, base, base + 2, base + 3]);
    }

    fn polyline_px(&mut self, pts: &[Vec2], thick: f32, mut col: Color, closed: bool) {
        let n = pts.len();
        if n < 2 {
            return;
        }
        self.dl.cur_tex = 0;
        let segs = if closed { n } else { n - 1 };
        let aa = 1.0f32;
        let mut hw = thick * 0.5;
        let thin = hw < 0.5;
        if thin {
            col.a = (col.a as f32 * if thick > 0.0 { thick } else { 1.0 }) as u8;
            hw = 0.5;
        }
        let mut trans = col;
        trans.a = 0;
        let mut nrm_stack = [Vec2::default(); 256];
        let mut nrm_heap;
        let nrm: &mut [Vec2] = if n <= 256 {
            &mut nrm_stack[..n]
        } else {
            nrm_heap = vec![Vec2::default(); n];
            &mut nrm_heap[..]
        };
        for i in 0..segs {
            let j = (i + 1) % n;
            let mut dx = pts[j].x - pts[i].x;
            let mut dy = pts[j].y - pts[i].y;
            let l = (dx * dx + dy * dy).sqrt();
            if l > 0.0 {
                dx /= l;
                dy /= l;
            }
            nrm[i] = vec2(dy, -dx);
        }
        if !closed {
            nrm[n - 1] = nrm[n - 2];
        }
        let caps = if closed { 0 } else { 2 };
        let nv = n * 4 + caps * 4;
        let ni = segs * 18 + caps * 18;
        let base = self.reserve(nv, ni) as usize;
        let sv = |v: &mut Vertex, x: f32, y: f32, c: Color| {
            v.x = x;
            v.y = y;
            v.mode = SHADE_SOLID;
            v.color = c;
        };
        let vq = &mut self.dl.vtx[base..base + n * 4];
        for (i, q) in vq.chunks_exact_mut(4).enumerate() {
            let na = if i == 0 && !closed {
                nrm[0]
            } else {
                nrm[(i + n - 1) % n]
            };
            let mut nb = nrm[i];
            if !closed && i == n - 1 {
                nb = na;
            }
            let mut mx = (na.x + nb.x) * 0.5;
            let mut my = (na.y + nb.y) * 0.5;
            let d2 = mx * mx + my * my;
            if d2 > 0.000001 {
                let mut inv = 1.0 / d2;
                if inv > 25.0 {
                    inv = 25.0;
                }
                mx *= inv;
                my *= inv;
            }
            let p = hw;
            let o = hw + aa;
            sv(&mut q[0], pts[i].x + mx * o, pts[i].y + my * o, trans);
            sv(&mut q[1], pts[i].x + mx * p, pts[i].y + my * p, col);
            sv(&mut q[2], pts[i].x - mx * p, pts[i].y - my * p, col);
            sv(&mut q[3], pts[i].x - mx * o, pts[i].y - my * o, trans);
        }
        let b0 = base as u32;
        for i in 0..segs {
            let a = b0 + i as u32 * 4;
            let b = b0 + ((i + 1) % n) as u32 * 4;
            self.dl.idx.extend_from_slice(&[
                a,
                b,
                b + 1,
                a,
                b + 1,
                a + 1,
                a + 1,
                b + 1,
                b + 2,
                a + 1,
                b + 2,
                a + 2,
                a + 2,
                b + 2,
                b + 3,
                a + 2,
                b + 3,
                a + 3,
            ]);
        }
        if caps != 0 {
            for e in 0..2usize {
                let end = if e == 0 { 0 } else { n - 1 };
                let tn = if e == 0 {
                    vec2(-nrm[0].y, nrm[0].x)
                } else {
                    vec2(nrm[n - 2].y, -nrm[n - 2].x)
                };
                let t = vec2(-tn.x * aa, -tn.y * aa);
                let a = b0 + end as u32 * 4;
                let c = b0 + (n * 4 + e * 4) as u32;
                for k in 0..4 {
                    let src = self.dl.vtx[base + end * 4 + k];
                    sv(
                        &mut self.dl.vtx[base + n * 4 + e * 4 + k],
                        src.x + t.x,
                        src.y + t.y,
                        trans,
                    );
                }
                self.dl.idx.extend_from_slice(&[
                    a,
                    c,
                    c + 1,
                    a,
                    c + 1,
                    a + 1,
                    a + 1,
                    c + 1,
                    c + 2,
                    a + 1,
                    c + 2,
                    a + 2,
                    a + 2,
                    c + 2,
                    c + 3,
                    a + 2,
                    c + 3,
                    a + 3,
                ]);
            }
        }
    }

    fn xf_points(&self, pts: &[Vec2]) -> Vec<Vec2> {
        let x = self.xf();
        let s = self.scale * x.scale;
        pts.iter()
            .map(|p| vec2(p.x * s + x.ox, p.y * s + x.oy))
            .collect()
    }

    pub fn draw_polyline(&mut self, pts: &[Vec2], thick: f32, col: Color, closed: bool) {
        let col = self.color_of(col);
        if pts.len() < 2 || col.a == 0 {
            return;
        }
        let x = self.xf();
        let col = xa(col, x.alpha);
        let s = self.scale * x.scale;
        let n = pts.len();
        let mut stack = [Vec2::default(); 256];
        let mut heap;
        let p: &mut [Vec2] = if n <= 256 {
            &mut stack[..n]
        } else {
            heap = vec![Vec2::default(); n];
            &mut heap[..]
        };
        for (o, q) in p.iter_mut().zip(pts) {
            *o = vec2(q.x * s + x.ox, q.y * s + x.oy);
        }
        self.polyline_px(p, thick * self.scale * x.scale, col, closed);
    }

    pub fn draw_line(&mut self, a: Vec2, b: Vec2, thick: f32, col: Color) {
        self.draw_polyline(&[a, b], thick, col, false);
    }

    /// Convex polygon.
    pub fn draw_polygon(&mut self, pts: &[Vec2], col: Color) {
        let col = self.color_of(col);
        let n = pts.len();
        if n < 3 || col.a == 0 {
            return;
        }
        let x = self.xf();
        let col = xa(col, x.alpha);
        let p = self.xf_points(pts);
        self.dl.cur_tex = 0;
        let mut trans = col;
        trans.a = 0;
        let mut area = 0.0f32;
        for i in 0..n {
            let j = (i + 1) % n;
            area += p[i].x * p[j].y - p[j].x * p[i].y;
        }
        let sign = if area < 0.0 { -1.0 } else { 1.0 };
        let mut nrm = vec![Vec2::default(); n];
        for i in 0..n {
            let j = (i + 1) % n;
            let mut dx = p[j].x - p[i].x;
            let mut dy = p[j].y - p[i].y;
            let l = (dx * dx + dy * dy).sqrt();
            if l > 0.0 {
                dx /= l;
                dy /= l;
            }
            nrm[i] = vec2(dy * sign, -dx * sign);
        }
        let base = self.reserve(n * 2, (n - 2) * 3 + n * 6) as usize;
        for i in 0..n {
            let na = nrm[(i + n - 1) % n];
            let nb = nrm[i];
            let mut mx = (na.x + nb.x) * 0.5;
            let mut my = (na.y + nb.y) * 0.5;
            let d2 = mx * mx + my * my;
            if d2 > 0.000001 {
                let mut inv = 1.0 / d2;
                if inv > 25.0 {
                    inv = 25.0;
                }
                mx *= inv;
                my *= inv;
            }
            let v = &mut self.dl.vtx;
            let a = &mut v[base + i * 2];
            a.x = p[i].x - mx * 0.5;
            a.y = p[i].y - my * 0.5;
            a.mode = SHADE_SOLID;
            a.color = col;
            let b = &mut v[base + i * 2 + 1];
            b.x = p[i].x + mx * 0.5;
            b.y = p[i].y + my * 0.5;
            b.mode = SHADE_SOLID;
            b.color = trans;
        }
        let b0 = base as u32;
        for i in 2..n {
            self.dl
                .idx
                .extend_from_slice(&[b0, b0 + (i as u32 - 1) * 2, b0 + i as u32 * 2]);
        }
        for i in 0..n {
            let a = b0 + i as u32 * 2;
            let b = b0 + ((i + 1) % n) as u32 * 2;
            self.dl
                .idx
                .extend_from_slice(&[a, b, b + 1, a, b + 1, a + 1]);
        }
    }

    pub fn draw_arc(&mut self, c: Vec2, r: f32, a0: f32, a1: f32, thick: f32, col: Color) {
        let span = (a1 - a0).abs();
        if span <= 0.0001 {
            return;
        }
        let seg = clampf(span * r * self.scale / 3.0, 8.0, 256.0) as usize;
        let mut p = Vec::with_capacity(seg + 1);
        for i in 0..=seg {
            let a = a0 + (a1 - a0) * i as f32 / seg as f32;
            p.push(vec2(
                c.x + ((a as f64).cos() as f32) * r,
                c.y + ((a as f64).sin() as f32) * r,
            ));
        }
        let closed = span >= 2.0 * PI - 0.001;
        let cnt = if closed { seg } else { seg + 1 };
        self.draw_polyline(&p[..cnt], thick, col, closed);
    }

    // ---- composite helpers ----

    pub(crate) fn draw_top_light(&mut self, r: Rect, rad: Corners, alpha: f32) {
        if r.w < 4.0 || r.h < 4.0 || alpha <= 0.0 {
            return;
        }
        const B: i32 = 10;
        let reach = fmin(r.h * 0.5, 60.0);
        for k in 1..=B {
            self.push_clip(Rect {
                x: r.x - 1.0,
                y: r.y - 1.0,
                w: r.w + 2.0,
                h: reach * k as f32 / B as f32 + 1.0,
            });
            self.draw_rect_border(
                r,
                rad,
                rgba(0, 0, 0, 0),
                rgba(255, 255, 255, (255.0 * alpha / B as f32 + 0.5) as i32),
                1.0,
            );
            self.pop_clip();
        }
    }

    pub(crate) fn draw_sheen(&mut self, r: Rect, rad: Corners, k: f32) {
        if r.w < 2.0 || r.h < 2.0 || k <= 0.0 {
            return;
        }
        const B: i32 = 8;
        for i in 1..=B {
            self.push_clip(Rect {
                x: r.x - 1.0,
                y: r.y - 1.0,
                w: r.w + 2.0,
                h: r.h * 0.42 * i as f32 / B as f32 + 1.0,
            });
            self.draw_rect_border(
                r,
                rad,
                rgba(0, 0, 0, 0),
                rgba(255, 255, 255, (255.0 * 0.16 * k / B as f32 + 0.5) as i32),
                1.0,
            );
            self.pop_clip();
        }
    }

    pub(crate) fn draw_check(&mut self, r: Rect, t: f32, thick: f32, c: Color) {
        if t <= 0.001 {
            return;
        }
        let a = vec2(r.x + r.w * 0.22, r.y + r.h * 0.53);
        let b = vec2(r.x + r.w * 0.42, r.y + r.h * 0.72);
        let d = vec2(r.x + r.w * 0.78, r.y + r.h * 0.32);
        let l1 = (b.x - a.x).hypot(b.y - a.y);
        let l2 = (d.x - b.x).hypot(d.y - b.y);
        let len = (l1 + l2) * clampf(t, 0.0, 1.0);
        let mut pts = [a, b, d];
        let mut n = 3;
        if len < l1 {
            let k = len / l1;
            pts[1] = vec2(a.x + (b.x - a.x) * k, a.y + (b.y - a.y) * k);
            n = 2;
        } else {
            let k = (len - l1) / l2;
            pts[2] = vec2(b.x + (d.x - b.x) * k, b.y + (d.y - b.y) * k);
        }
        self.draw_polyline(&pts[..n], thick, c, false);
    }

    pub(crate) fn draw_spinner(&mut self, c: Vec2, radius: f32, thick: f32, col: Color) {
        let t = self.time as f32;
        let col = self.color_of(col);
        let track = alpha(col, 0.18);
        self.draw_arc(c, radius, 0.0, 2.0 * PI, thick, track);
        let head = t * 5.2;
        let len = 1.2 + 0.9 * (t * 2.4).sin();
        self.draw_arc(c, radius, head, head + len, thick, col);
        self.animating = true;
    }

    pub(crate) fn draw_focus_ring(&mut self, r: Rect, rad: Corners, a: f32) {
        if a <= 0.01 {
            return;
        }
        let o = 3.0;
        let rr = Rect {
            x: r.x - o,
            y: r.y - o,
            w: r.w + 2.0 * o,
            h: r.h + 2.0 * o,
        };
        let cr = Corners {
            tl: rad.tl + o,
            tr: rad.tr + o,
            br: rad.br + o,
            bl: rad.bl + o,
        };
        let c = alpha(self.c(Token::FocusRing), a);
        self.draw_rect_border(rr, cr, rgba(0, 0, 0, 0), c, 2.0);
    }

    /// Focus state of text fields and selects: a 3 px halo outside the field in the accent color at
    /// 8% (scaled by `a`). It reaches 4 px beyond the field (3 plus anti-aliasing), so a scroll area that
    /// holds fields needs at least that much padding.
    pub(crate) fn draw_focus_glow(&mut self, r: Rect, rad: Corners, a: f32) {
        if a <= 0.01 {
            return;
        }
        let o = 3.0;
        let rr = Rect {
            x: r.x - o,
            y: r.y - o,
            w: r.w + 2.0 * o,
            h: r.h + 2.0 * o,
        };
        let cr = Corners {
            tl: rad.tl + o,
            tr: rad.tr + o,
            br: rad.br + o,
            bl: rad.bl + o,
        };
        let c = alpha(self.c(Token::Accent), 0.08 * a);
        self.draw_rect_border(rr, cr, rgba(0, 0, 0, 0), c, o);
    }

    /// A 3 px halo outside a surface in the accent color; `a` is its alpha (0.12 for a hovered card).
    pub(crate) fn draw_halo(&mut self, r: Rect, rad: Corners, a: f32) {
        if a <= 0.001 {
            return;
        }
        let o = 3.0;
        let rr = Rect {
            x: r.x - o,
            y: r.y - o,
            w: r.w + 2.0 * o,
            h: r.h + 2.0 * o,
        };
        let cr = Corners {
            tl: rad.tl + o,
            tr: rad.tr + o,
            br: rad.br + o,
            bl: rad.bl + o,
        };
        let c = alpha(self.c(Token::Accent), a);
        self.draw_rect_border(rr, cr, rgba(0, 0, 0, 0), c, o);
    }

    pub(crate) fn draw_elevation(&mut self, r: Rect, rad: Corners, e: Elevation, a: f32) {
        if e == Elevation::None || a <= 0.0 {
            return;
        }
        let t = &self.theme;
        let sh = match e {
            Elevation::Resting => t.shadow_resting,
            Elevation::Raised => t.shadow_raised,
            _ => t.shadow_floating,
        };
        for i in (0..2).rev() {
            if sh[i].alpha <= 0.0 {
                continue;
            }
            self.draw_shadow(
                r,
                rad,
                sh[i].blur,
                sh[i].spread,
                vec2(0.0, sh[i].y),
                rgba(0, 0, 0, (255.0 * sh[i].alpha * a) as i32),
            );
        }
    }

    pub(crate) fn draw_triangles(&mut self, src: &[CVert], idx: &[u32]) {
        if src.is_empty() || idx.is_empty() {
            return;
        }
        let x = self.xf();
        let s = self.scale * x.scale;
        self.dl.cur_tex = 0;
        let base = self.reserve(src.len(), idx.len());
        let mut last_in = src[0].c;
        let mut last_out = xa(self.color_of(last_in), x.alpha);
        let b = base as usize;
        let n = src.len();
        let (theme, dl) = (&self.theme, &mut self.dl);
        for (sv, v) in src.iter().zip(dl.vtx[b..b + n].iter_mut()) {
            if sv.c != last_in {
                last_in = sv.c;
                let rc = if sv.c.is_token() {
                    if (sv.c.r as usize) < TOKEN_COUNT {
                        theme.colors[sv.c.r as usize]
                    } else {
                        rgba(0, 0, 0, 0)
                    }
                } else {
                    sv.c
                };
                last_out = xa(rc, x.alpha);
            }
            v.x = sv.x * s + x.ox;
            v.y = sv.y * s + x.oy;
            v.mode = SHADE_SOLID;
            v.color = last_out;
        }
        dl.idx.extend(idx.iter().map(|i| base + i));
    }
}

/// memcmp of two rects (compares the bytes, so -0.0 != 0.0 and NaN == NaN by bits).
#[inline]
fn bits_eq(a: Rect, b: Rect) -> bool {
    a.x.to_bits() == b.x.to_bits()
        && a.y.to_bits() == b.y.to_bits()
        && a.w.to_bits() == b.w.to_bits()
        && a.h.to_bits() == b.h.to_bits()
}
