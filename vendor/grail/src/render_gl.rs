//! OpenGL 3.3 core / OpenGL ES 3.0 renderer,
//! on `glow`, with `glutin` for the context. Behind the cargo feature `gl`.
//!
//! Every shape is drawn by the same signed
//! distance maths as the software renderer. GL cannot be bit exact with it:
//! the GPU rasterizes triangle edges with its own rules, interpolates
//! varyings in its own precision, evaluates `exp`/`sqrt` with its own
//! approximations and rounds the blended result to 8 bits per blend step
//! where the software renderer keeps a different rounding. Expect a few
//! levels of difference on anti-aliased edges and gradients (see
//! `examples/gl_compare.rs`, which measures it).
use crate::{DrawData, Renderer, Texture, TextureFormat, Vertex};
use glow::HasContext;
use glutin::config::{Config, ConfigTemplateBuilder};
use glutin::context::{ContextApi, ContextAttributesBuilder, PossiblyCurrentContext, Version};
use glutin::display::GetGlDisplay;
use glutin::prelude::*;
use glutin::surface::{Surface, SurfaceAttributesBuilder, SwapInterval, WindowSurface};
use glutin_winit::DisplayBuilder;
use std::cell::RefCell;
use std::num::NonZeroU32;
use std::rc::Rc;
use winit::event_loop::ActiveEventLoop;
use winit::raw_window_handle::HasWindowHandle;
use winit::window::{Window, WindowAttributes};

const VS: &str = "in vec2 a_pos;
in vec2 a_uv;
in vec2 a_local;
in vec2 a_half;
in vec4 a_radii;
in vec2 a_params;
in vec4 a_color;
in vec4 a_bcolor;
uniform vec2 u_viewport;
out vec2 v_uv;
out vec2 v_local;
flat out vec2 v_half;
flat out vec4 v_radii;
flat out vec2 v_params;
out vec4 v_color;
flat out vec4 v_bcolor;
void main() {
  v_uv = a_uv; v_local = a_local; v_half = a_half; v_radii = a_radii;
  v_params = a_params; v_color = a_color; v_bcolor = a_bcolor;
  gl_Position = vec4(a_pos.x / u_viewport.x * 2.0 - 1.0, 1.0 - a_pos.y / u_viewport.y * 2.0, 0.0, 1.0);
}
";

const FS: &str = "in vec2 v_uv;
in vec2 v_local;
flat in vec2 v_half;
flat in vec4 v_radii;
flat in vec2 v_params;
in vec4 v_color;
flat in vec4 v_bcolor;
uniform sampler2D u_tex;
out vec4 frag;
float sd_rrect(vec2 p, vec2 b, vec4 r) {
  float rr = p.x < 0.0 ? (p.y < 0.0 ? r.x : r.w) : (p.y < 0.0 ? r.y : r.z);
  rr = min(rr, min(b.x, b.y));
  vec2 q = abs(p) - b + rr;
  return min(max(q.x, q.y), 0.0) + length(max(q, 0.0)) - rr;
}
float erf_(float x) {
  float s = sign(x); x = abs(x);
  float t = 1.0 / (1.0 + 0.3275911 * x);
  float y = 1.0 - (((((1.061405429 * t - 1.453152027) * t) + 1.421413741) * t - 0.284496736) * t + 0.254829592) * t * exp(-x * x);
  return s * y;
}
void main() {
  int mode = int(v_params.y + 0.5);
  vec4 c = v_color;
  if (mode == 4) { frag = vec4(c.rgb * c.a, c.a); return; }
  if (mode == 0) { float a = c.a * texture(u_tex, v_uv).r; frag = vec4(c.rgb * a, a); return; }
  float d = sd_rrect(v_local, v_half, v_radii);
  if (mode == 1) {
    float outer = clamp(0.5 - d, 0.0, 1.0);
    float bw = v_params.x;
    float inner = bw > 0.0 ? clamp(0.5 - (d + bw), 0.0, 1.0) : outer;
    float fa = c.a * inner, ba = v_bcolor.a * (outer - inner);
    frag = vec4(c.rgb * fa + v_bcolor.rgb * ba, fa + ba);
  } else if (mode == 2) {
    float s = max(v_params.x, 0.01);
    float a = c.a * 0.5 * (1.0 - erf_(d / (s * 1.41421356)));
    frag = vec4(c.rgb * a, a);
  } else {
    float cov = clamp(0.5 - d, 0.0, 1.0);
    vec4 t = texture(u_tex, v_uv);
    float k = c.a * cov;
    frag = vec4(t.rgb * t.a * c.rgb * k, t.a * k);
  }
}
";

const BLUR_VS: &str = "void main() {
  vec2 p = vec2(float((gl_VertexID << 1) & 2), float(gl_VertexID & 2));
  gl_Position = vec4(p * 2.0 - 1.0, 0.0, 1.0);
}
";

// One separable gaussian pass. u_step is one texel of the (downscaled) blur target in uv space,
// along the pass direction; taps are clamped to the blurred region so nothing outside it bleeds in.
const BLUR_FS: &str = "uniform sampler2D u_src;
uniform vec2 u_size;
uniform vec2 u_step;
uniform vec2 u_lo;
uniform vec2 u_hi;
uniform float u_sigma;
out vec4 frag;
void main() {
  vec2 uv = gl_FragCoord.xy / u_size;
  int r = int(ceil(u_sigma * 3.0));
  float wsum = 0.0;
  vec3 acc = vec3(0.0);
  for (int i = -r; i <= r; i++) {
    float w = exp(-0.5 * float(i * i) / (u_sigma * u_sigma));
    vec2 q = clamp(uv + u_step * float(i), u_lo, u_hi);
    acc += texture(u_src, q).rgb * w;
    wsum += w;
  }
  frag = vec4(acc / wsum, 1.0);
}
";

/// Blur scratch space, rebuilt when the viewport size changes.
struct BlurRes {
    w: i32,
    h: i32,
    full: glow::Texture,
    small: glow::Texture,
    small_fbo: glow::Framebuffer,
    sw: i32,
    sh: i32,
}

/// The blur target is this many times smaller than the screen; the blur is soft, so it is not visible.
const BLUR_DOWN: i32 = 4;

struct Tex {
    id: glow::Texture,
    fmt: TextureFormat,
}

/// The GL renderer. A GL context must be current on the calling thread for
/// every method, including the `Renderer` texture calls.
pub struct GlRenderer {
    gl: Rc<glow::Context>,
    program: glow::Program,
    vao: glow::VertexArray,
    vbo: glow::Buffer,
    ebo: glow::Buffer,
    u_viewport: Option<glow::UniformLocation>,
    u_tex: Option<glow::UniformLocation>,
    tex: Vec<Option<Tex>>,
    blur_prog: glow::Program,
    blur_vao: glow::VertexArray,
    blur: std::cell::RefCell<Option<BlurRes>>,
}

impl GlRenderer {
    /// Creates the renderer. None (with a message on stderr) when the context is
    /// older than GL 3.3 / ES 3.0 or the shaders do not build.
    pub fn new(gl: Rc<glow::Context>) -> Option<GlRenderer> {
        let v = gl.version();
        let es = v.is_embedded;
        if (!es && (v.major < 3 || (v.major == 3 && v.minor < 3))) || (es && v.major < 3) {
            eprintln!("grail: OpenGL 3.3 required, have {}.{}", v.major, v.minor);
            return None;
        }
        unsafe {
            let prefix = if es {
                "#version 300 es\nprecision highp float;\nprecision highp int;\n"
            } else {
                "#version 330 core\n"
            };
            let mk = |ty: u32, src: &str| -> Option<glow::Shader> {
                let s = gl.create_shader(ty).ok()?;
                gl.shader_source(s, &format!("{prefix}{src}"));
                gl.compile_shader(s);
                if !gl.get_shader_compile_status(s) {
                    eprintln!(
                        "grail: shader compile failed: {}",
                        gl.get_shader_info_log(s)
                    );
                    gl.delete_shader(s);
                    return None;
                }
                Some(s)
            };
            let vs = mk(glow::VERTEX_SHADER, VS)?;
            let fs = mk(glow::FRAGMENT_SHADER, FS)?;
            let program = gl.create_program().ok()?;
            gl.attach_shader(program, vs);
            gl.attach_shader(program, fs);
            for (i, n) in [
                "a_pos", "a_uv", "a_local", "a_half", "a_radii", "a_params", "a_color", "a_bcolor",
            ]
            .iter()
            .enumerate()
            {
                gl.bind_attrib_location(program, i as u32, n);
            }
            gl.link_program(program);
            gl.delete_shader(vs);
            gl.delete_shader(fs);
            if !gl.get_program_link_status(program) {
                eprintln!(
                    "grail: program link failed: {}",
                    gl.get_program_info_log(program)
                );
                gl.delete_program(program);
                return None;
            }
            let blur_prog = {
                let vs = mk(glow::VERTEX_SHADER, BLUR_VS)?;
                let fs = mk(glow::FRAGMENT_SHADER, BLUR_FS)?;
                let p = gl.create_program().ok()?;
                gl.attach_shader(p, vs);
                gl.attach_shader(p, fs);
                gl.link_program(p);
                gl.delete_shader(vs);
                gl.delete_shader(fs);
                if !gl.get_program_link_status(p) {
                    eprintln!(
                        "grail: blur program link failed: {}",
                        gl.get_program_info_log(p)
                    );
                    return None;
                }
                p
            };
            let blur_vao = gl.create_vertex_array().ok()?;
            let u_viewport = gl.get_uniform_location(program, "u_viewport");
            let u_tex = gl.get_uniform_location(program, "u_tex");
            let vao = gl.create_vertex_array().ok()?;
            let vbo = gl.create_buffer().ok()?;
            let ebo = gl.create_buffer().ok()?;
            gl.bind_vertex_array(Some(vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(vbo));
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(ebo));
            let stride = std::mem::size_of::<Vertex>() as i32;
            // (location, components, type, normalized, byte offset): x,u,lx,hw,r_tl,border then the two colors
            let attrs: [(u32, i32, u32, bool, i32); 8] = [
                (0, 2, glow::FLOAT, false, 0),
                (1, 2, glow::FLOAT, false, 8),
                (2, 2, glow::FLOAT, false, 16),
                (3, 2, glow::FLOAT, false, 24),
                (4, 4, glow::FLOAT, false, 32),
                (5, 2, glow::FLOAT, false, 48),
                (6, 4, glow::UNSIGNED_BYTE, true, 56),
                (7, 4, glow::UNSIGNED_BYTE, true, 60),
            ];
            for (i, n, ty, norm, off) in attrs {
                gl.enable_vertex_attrib_array(i);
                gl.vertex_attrib_pointer_f32(i, n, ty, norm, stride, off);
            }
            gl.bind_vertex_array(None);
            Some(GlRenderer {
                gl,
                program,
                vao,
                vbo,
                ebo,
                u_viewport,
                u_tex,
                tex: Vec::new(),
                blur_prog,
                blur_vao,
                blur: std::cell::RefCell::new(None),
            })
        }
    }

    /// Draws a frame into the bound framebuffer.
    pub fn render(&self, dd: &DrawData, clear: bool) {
        let gl = &*self.gl;
        let (w, h) = (dd.width_px, dd.height_px);
        unsafe {
            gl.viewport(0, 0, w, h);
            if clear {
                let c = dd.clear_color;
                gl.clear_color(
                    c.r as f32 / 255.0,
                    c.g as f32 / 255.0,
                    c.b as f32 / 255.0,
                    1.0,
                );
                gl.clear(glow::COLOR_BUFFER_BIT);
            }
            if dd.indices.is_empty() {
                return;
            }
            gl.enable(glow::BLEND);
            gl.blend_equation(glow::FUNC_ADD);
            gl.blend_func(glow::ONE, glow::ONE_MINUS_SRC_ALPHA);
            gl.disable(glow::DEPTH_TEST);
            gl.disable(glow::CULL_FACE);
            gl.enable(glow::SCISSOR_TEST);
            gl.use_program(Some(self.program));
            gl.uniform_2_f32(self.u_viewport.as_ref(), w as f32, h as f32);
            gl.uniform_1_i32(self.u_tex.as_ref(), 0);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_vertex_array(Some(self.vao));
            gl.bind_buffer(glow::ARRAY_BUFFER, Some(self.vbo));
            // SAFETY: Vertex is repr(C) with no padding (14 f32 and two 4 byte colors)
            let vb = std::slice::from_raw_parts(
                dd.vertices.as_ptr() as *const u8,
                std::mem::size_of_val(dd.vertices),
            );
            gl.buffer_data_u8_slice(glow::ARRAY_BUFFER, vb, glow::STREAM_DRAW);
            gl.bind_buffer(glow::ELEMENT_ARRAY_BUFFER, Some(self.ebo));
            let ib = std::slice::from_raw_parts(
                dd.indices.as_ptr() as *const u8,
                std::mem::size_of_val(dd.indices),
            );
            gl.buffer_data_u8_slice(glow::ELEMENT_ARRAY_BUFFER, ib, glow::STREAM_DRAW);
            let mut bound: Option<Option<glow::Texture>> = None;
            for c in dd.commands {
                if c.blur > 0.0 {
                    self.blur_region(c.clip, c.blur, w, h);
                    // blur_region left its own state bound: restore the shape pipeline
                    gl.use_program(Some(self.program));
                    gl.bind_vertex_array(Some(self.vao));
                    gl.active_texture(glow::TEXTURE0);
                    gl.enable(glow::BLEND);
                    gl.enable(glow::SCISSOR_TEST);
                    gl.viewport(0, 0, w, h);
                    bound = None;
                    continue;
                }
                if c.index_count == 0 {
                    continue;
                }
                let x0 = c.clip.x.floor() as i32;
                let y0 = c.clip.y.floor() as i32;
                let x1 = (c.clip.x + c.clip.w).ceil() as i32;
                let y1 = (c.clip.y + c.clip.h).ceil() as i32;
                if x1 <= x0 || y1 <= y0 {
                    continue;
                }
                gl.scissor(x0, h - y1, x1 - x0, y1 - y0);
                let t = if c.texture != 0 {
                    c.texture
                } else {
                    dd.font_atlas
                };
                let tid = t
                    .checked_sub(1)
                    .and_then(|s| self.tex.get(s))
                    .and_then(|t| t.as_ref())
                    .map(|t| t.id);
                if bound != Some(tid) {
                    gl.bind_texture(glow::TEXTURE_2D, tid);
                    bound = Some(tid);
                }
                gl.draw_elements(
                    glow::TRIANGLES,
                    c.index_count as i32,
                    glow::UNSIGNED_INT,
                    (c.index_offset as usize * 4) as i32,
                );
            }
            gl.disable(glow::SCISSOR_TEST);
            gl.bind_vertex_array(None);
            gl.use_program(None);
        }
    }

    /// Gaussian blur, in place, of the pixels already in the bound framebuffer inside `clip`
    /// (top-down device pixels). Copies the region out, blurs it horizontally into a texture a
    /// quarter of the screen size and vertically back onto the framebuffer.
    fn blur_region(&self, clip: crate::Rect, sigma: f32, w: i32, h: i32) {
        let gl = &*self.gl;
        let x0 = (clip.x.floor() as i32).clamp(0, w);
        let x1 = ((clip.x + clip.w).ceil() as i32).clamp(0, w);
        let y0 = (h - ((clip.y + clip.h).ceil() as i32)).clamp(0, h); // GL origin is bottom-left
        let y1 = (h - (clip.y.floor() as i32)).clamp(0, h);
        if x1 <= x0 || y1 <= y0 {
            return;
        }
        unsafe {
            // remember where we were drawing
            let prev = gl.get_parameter_i32(glow::DRAW_FRAMEBUFFER_BINDING) as u32;
            let prev_fb = std::num::NonZeroU32::new(prev).map(glow::NativeFramebuffer);

            let mut slot = self.blur.borrow_mut();
            if slot.as_ref().map_or(true, |b| b.w != w || b.h != h) {
                if let Some(old) = slot.take() {
                    gl.delete_texture(old.full);
                    gl.delete_texture(old.small);
                    gl.delete_framebuffer(old.small_fbo);
                }
                let mk_tex = |tw: i32, th: i32| {
                    let t = gl.create_texture().expect("texture");
                    gl.bind_texture(glow::TEXTURE_2D, Some(t));
                    gl.tex_image_2d(
                        glow::TEXTURE_2D,
                        0,
                        glow::RGBA8 as i32,
                        tw,
                        th,
                        0,
                        glow::RGBA,
                        glow::UNSIGNED_BYTE,
                        glow::PixelUnpackData::Slice(None),
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MIN_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_MAG_FILTER,
                        glow::LINEAR as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_WRAP_S,
                        glow::CLAMP_TO_EDGE as i32,
                    );
                    gl.tex_parameter_i32(
                        glow::TEXTURE_2D,
                        glow::TEXTURE_WRAP_T,
                        glow::CLAMP_TO_EDGE as i32,
                    );
                    t
                };
                let (sw, sh) = (
                    (w + BLUR_DOWN - 1) / BLUR_DOWN,
                    (h + BLUR_DOWN - 1) / BLUR_DOWN,
                );
                let full = mk_tex(w, h);
                let small = mk_tex(sw, sh);
                let small_fbo = gl.create_framebuffer().expect("framebuffer");
                gl.bind_framebuffer(glow::FRAMEBUFFER, Some(small_fbo));
                gl.framebuffer_texture_2d(
                    glow::FRAMEBUFFER,
                    glow::COLOR_ATTACHMENT0,
                    glow::TEXTURE_2D,
                    Some(small),
                    0,
                );
                *slot = Some(BlurRes {
                    w,
                    h,
                    full,
                    small,
                    small_fbo,
                    sw,
                    sh,
                });
            }
            let b = slot.as_ref().unwrap();
            gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fb);

            gl.disable(glow::BLEND);
            gl.disable(glow::SCISSOR_TEST);
            gl.active_texture(glow::TEXTURE0);
            gl.bind_texture(glow::TEXTURE_2D, Some(b.full));
            gl.copy_tex_sub_image_2d(glow::TEXTURE_2D, 0, x0, y0, x0, y0, x1 - x0, y1 - y0);

            let sig = (sigma / BLUR_DOWN as f32).max(0.5);
            gl.use_program(Some(self.blur_prog));
            gl.bind_vertex_array(Some(self.blur_vao));
            let u = |n: &str| gl.get_uniform_location(self.blur_prog, n);
            gl.uniform_1_i32(u("u_src").as_ref(), 0);
            gl.uniform_1_f32(u("u_sigma").as_ref(), sig);
            let (fw, fh) = (w as f32, h as f32);
            // keep taps half a texel inside the region
            gl.uniform_2_f32(
                u("u_lo").as_ref(),
                (x0 as f32 + 0.5) / fw,
                (y0 as f32 + 0.5) / fh,
            );
            gl.uniform_2_f32(
                u("u_hi").as_ref(),
                (x1 as f32 - 0.5) / fw,
                (y1 as f32 - 0.5) / fh,
            );

            // pass 1: horizontal, full -> small
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(b.small_fbo));
            gl.viewport(0, 0, b.sw, b.sh);
            gl.uniform_2_f32(u("u_size").as_ref(), b.sw as f32, b.sh as f32);
            gl.uniform_2_f32(u("u_step").as_ref(), 1.0 / b.sw as f32, 0.0);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);

            // pass 2: vertical, small -> framebuffer, only inside the region
            gl.bind_framebuffer(glow::FRAMEBUFFER, prev_fb);
            gl.bind_texture(glow::TEXTURE_2D, Some(b.small));
            gl.viewport(0, 0, w, h);
            gl.enable(glow::SCISSOR_TEST);
            gl.scissor(x0, y0, x1 - x0, y1 - y0);
            gl.uniform_2_f32(u("u_size").as_ref(), fw, fh);
            gl.uniform_2_f32(u("u_step").as_ref(), 0.0, 1.0 / b.sh as f32);
            gl.draw_arrays(glow::TRIANGLES, 0, 3);
        }
    }

    /// Renders a frame into an offscreen framebuffer of the draw data's size
    /// and returns it as top-down RGBA. Needs no visible window, so it is how
    /// the output is compared with the software renderer.
    pub fn render_offscreen(&self, dd: &DrawData) -> Vec<u8> {
        let gl = &*self.gl;
        let (w, h) = (dd.width_px, dd.height_px);
        unsafe {
            let fbo = gl.create_framebuffer().expect("framebuffer");
            let rb = gl.create_renderbuffer().expect("renderbuffer");
            gl.bind_renderbuffer(glow::RENDERBUFFER, Some(rb));
            gl.renderbuffer_storage(glow::RENDERBUFFER, glow::RGBA8, w, h);
            gl.bind_framebuffer(glow::FRAMEBUFFER, Some(fbo));
            gl.framebuffer_renderbuffer(
                glow::FRAMEBUFFER,
                glow::COLOR_ATTACHMENT0,
                glow::RENDERBUFFER,
                Some(rb),
            );
            self.render(dd, true);
            let px = self.read_pixels(w, h);
            gl.bind_framebuffer(glow::FRAMEBUFFER, None);
            gl.delete_framebuffer(fbo);
            gl.delete_renderbuffer(rb);
            px
        }
    }

    /// The framebuffer as top-down RGBA.
    pub fn read_pixels(&self, w: i32, h: i32) -> Vec<u8> {
        let gl = &*self.gl;
        let row = w as usize * 4;
        let mut px = vec![0u8; row * h as usize];
        unsafe {
            gl.finish();
            gl.pixel_store_i32(glow::PACK_ALIGNMENT, 1);
            gl.read_pixels(
                0,
                0,
                w,
                h,
                glow::RGBA,
                glow::UNSIGNED_BYTE,
                glow::PixelPackData::Slice(Some(&mut px)),
            );
        }
        let mut out = vec![0u8; px.len()];
        for y in 0..h as usize {
            out[y * row..(y + 1) * row]
                .copy_from_slice(&px[(h as usize - 1 - y) * row..(h as usize - y) * row]);
        }
        out
    }
}

impl Drop for GlRenderer {
    fn drop(&mut self) {
        // needs the context to be current; the window layer drops it before the context
        unsafe {
            for t in self.tex.drain(..).flatten() {
                self.gl.delete_texture(t.id);
            }
            self.gl.delete_buffer(self.vbo);
            self.gl.delete_buffer(self.ebo);
            self.gl.delete_vertex_array(self.vao);
            self.gl.delete_program(self.program);
            self.gl.delete_program(self.blur_prog);
            self.gl.delete_vertex_array(self.blur_vao);
            if let Some(b) = self.blur.borrow_mut().take() {
                self.gl.delete_texture(b.full);
                self.gl.delete_texture(b.small);
                self.gl.delete_framebuffer(b.small_fbo);
            }
        }
    }
}

impl Renderer for GlRenderer {
    fn texture_create(
        &mut self,
        w: i32,
        h: i32,
        fmt: TextureFormat,
        pixels: Option<&[u8]>,
    ) -> Texture {
        let gl = &*self.gl;
        let bytes = (w * h * fmt as i32) as usize;
        unsafe {
            let Ok(id) = gl.create_texture() else {
                return 0;
            };
            gl.bind_texture(glow::TEXTURE_2D, Some(id));
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MIN_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_MAG_FILTER,
                glow::LINEAR as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_S,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.tex_parameter_i32(
                glow::TEXTURE_2D,
                glow::TEXTURE_WRAP_T,
                glow::CLAMP_TO_EDGE as i32,
            );
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
            let data = pixels.map(|p| &p[..bytes]);
            let (internal, format) = if fmt == TextureFormat::R8 {
                (glow::R8, glow::RED)
            } else {
                (glow::RGBA8, glow::RGBA)
            };
            gl.tex_image_2d(
                glow::TEXTURE_2D,
                0,
                internal as i32,
                w,
                h,
                0,
                format,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(data),
            );
            let t = Some(Tex { id, fmt });
            match self.tex.iter().position(|t| t.is_none()) {
                Some(s) => {
                    self.tex[s] = t;
                    s + 1
                }
                None => {
                    self.tex.push(t);
                    self.tex.len()
                }
            }
        }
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
        let Some(Some(t)) = self.tex.get(tex.wrapping_sub(1)) else {
            return;
        };
        let gl = &*self.gl;
        let bpp = t.fmt as i32;
        unsafe {
            gl.bind_texture(glow::TEXTURE_2D, Some(t.id));
            gl.pixel_store_i32(glow::UNPACK_ALIGNMENT, 1);
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, stride / bpp);
            let format = if t.fmt == TextureFormat::R8 {
                glow::RED
            } else {
                glow::RGBA
            };
            gl.tex_sub_image_2d(
                glow::TEXTURE_2D,
                0,
                x,
                y,
                w,
                h,
                format,
                glow::UNSIGNED_BYTE,
                glow::PixelUnpackData::Slice(Some(pixels)),
            );
            gl.pixel_store_i32(glow::UNPACK_ROW_LENGTH, 0);
        }
    }
    fn texture_destroy(&mut self, tex: Texture) {
        if let Some(t) = self.tex.get_mut(tex.wrapping_sub(1)) {
            if let Some(t) = t.take() {
                unsafe { self.gl.delete_texture(t.id) };
            }
        }
    }
}

impl Renderer for Rc<RefCell<GlRenderer>> {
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

/// A window with a current GL context, its surface and a renderer.
pub struct GlWindow {
    pub window: Rc<Window>,
    pub renderer: Rc<RefCell<GlRenderer>>,
    ctx: PossiblyCurrentContext,
    surface: Surface<WindowSurface>,
}

fn nz(v: u32) -> NonZeroU32 {
    NonZeroU32::new(v.max(1)).unwrap()
}

impl GlWindow {
    /// Creates the window and a GL 3.3 core (or ES 3.0) context and makes it
    /// current. `vsync` picks the swap interval. Err when no
    /// suitable context exists; the caller then falls back to software.
    pub fn new(
        el: &ActiveEventLoop,
        attrs: WindowAttributes,
        vsync: bool,
    ) -> Result<GlWindow, String> {
        let template = ConfigTemplateBuilder::new().with_alpha_size(8);
        let pick = |configs: Box<dyn Iterator<Item = Config> + '_>| {
            configs
                .reduce(|a, b| {
                    if b.num_samples() < a.num_samples() {
                        b
                    } else {
                        a
                    }
                })
                .unwrap()
        };
        let (window, config) = DisplayBuilder::new()
            .with_window_attributes(Some(attrs))
            .build(el, template, pick)
            .map_err(|e| e.to_string())?;
        let window = Rc::new(window.ok_or("no window")?);
        let raw = window.window_handle().map_err(|e| e.to_string())?.as_raw();
        let display = config.display();
        let gl33 = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::OpenGl(Some(Version::new(3, 3))))
            .build(Some(raw));
        let es3 = ContextAttributesBuilder::new()
            .with_context_api(ContextApi::Gles(Some(Version::new(3, 0))))
            .build(Some(raw));
        let not_current = unsafe {
            display
                .create_context(&config, &gl33)
                .or_else(|_| display.create_context(&config, &es3))
        }
        .map_err(|e| e.to_string())?;
        let size = window.inner_size();
        let sattrs = SurfaceAttributesBuilder::<WindowSurface>::new().build(
            raw,
            nz(size.width),
            nz(size.height),
        );
        let surface = unsafe { display.create_window_surface(&config, &sattrs) }
            .map_err(|e| e.to_string())?;
        let ctx = not_current
            .make_current(&surface)
            .map_err(|e| e.to_string())?;
        let interval = if vsync {
            SwapInterval::Wait(nz(1))
        } else {
            SwapInterval::DontWait
        };
        let _ = surface.set_swap_interval(&ctx, interval);
        let gl =
            unsafe { glow::Context::from_loader_function_cstr(|s| display.get_proc_address(s)) };
        let r = GlRenderer::new(Rc::new(gl)).ok_or("OpenGL renderer unavailable")?;
        Ok(GlWindow {
            window,
            renderer: Rc::new(RefCell::new(r)),
            ctx,
            surface,
        })
    }

    /// Resizes the surface to the window's pixel size.
    pub fn resize(&self, w: u32, h: u32) {
        self.surface.resize(&self.ctx, nz(w), nz(h));
    }

    pub fn make_current(&self) {
        let _ = self.ctx.make_current(&self.surface);
    }

    pub fn swap(&self) {
        let _ = self.surface.swap_buffers(&self.ctx);
    }
}
