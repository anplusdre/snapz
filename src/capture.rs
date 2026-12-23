//! Windows side: grab the desktop, let the user drag a region, save PNGs, copy to the clipboard.
use std::cell::RefCell;
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::Com::CoTaskMemFree;
use windows_sys::Win32::System::DataExchange::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Memory::*;
use windows_sys::Win32::System::SystemInformation::GetLocalTime;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::*;
use windows_sys::Win32::UI::Shell::*;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

/// RGBA8 pixels, top row first.
pub struct Image {
    pub w: i32,
    pub h: i32,
    pub rgba: Vec<u8>,
}

/// The virtual desktop (every monitor) in BGRA, physical pixels.
struct Desktop {
    w: i32,
    h: i32,
    bgra: Vec<u8>,
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn bitmap_info(w: i32, h: i32) -> BITMAPINFO {
    let mut bi: BITMAPINFO = unsafe { zeroed() };
    bi.bmiHeader.biSize = size_of::<BITMAPINFOHEADER>() as u32;
    bi.bmiHeader.biWidth = w;
    bi.bmiHeader.biHeight = -h; // top-down
    bi.bmiHeader.biPlanes = 1;
    bi.bmiHeader.biBitCount = 32;
    bi.bmiHeader.biCompression = BI_RGB;
    bi
}

fn grab_desktop() -> Option<Desktop> {
    unsafe {
        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (w, h) = (GetSystemMetrics(SM_CXVIRTUALSCREEN), GetSystemMetrics(SM_CYVIRTUALSCREEN));
        if w <= 0 || h <= 0 {
            return None;
        }
        let screen = GetDC(null_mut());
        let mem = CreateCompatibleDC(screen);
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp);
        let ok = BitBlt(mem, 0, 0, w, h, screen, x, y, SRCCOPY | CAPTUREBLT) != 0;
        SelectObject(mem, old);
        let mut bgra = vec![0u8; (w * h * 4) as usize];
        let mut bi = bitmap_info(w, h);
        let lines = GetDIBits(mem, bmp, 0, h as u32, bgra.as_mut_ptr().cast(), &mut bi, DIB_RGB_COLORS);
        DeleteObject(bmp);
        DeleteDC(mem);
        ReleaseDC(null_mut(), screen);
        (ok && lines == h).then_some(Desktop { w, h, bgra })
    }
}

fn to_rgba(bgra: &[u8], src_w: i32, x: i32, y: i32, w: i32, h: i32) -> Image {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for row in y..y + h {
        let start = ((row * src_w + x) * 4) as usize;
        for p in bgra[start..start + (w * 4) as usize].chunks_exact(4) {
            rgba.extend_from_slice(&[p[2], p[1], p[0], 255]);
        }
    }
    Image { w, h, rgba }
}

/// While the region overlay is open, hands it Esc and Space from the keyboard hook: a
/// background process can't take focus from the app in front, so the overlay may never see
/// them itself. Returns true when the key belongs to the overlay (swallow it).
pub fn overlay_key(vk: u32, down: bool) -> bool {
    let hwnd = OVERLAY_HWND.with(|h| h.get());
    if hwnd.is_null() || (vk != VK_ESCAPE as u32 && vk != VK_SPACE as u32) {
        return false;
    }
    if down {
        unsafe { PostMessageW(hwnd, WM_KEYDOWN, vk as usize, 0) };
    }
    true
}

/// Freezes the desktop and lets the user drag a rectangle over it (Space takes all of it).
/// `Ok(None)` when the user cancelled (Esc, right click, switching away).
pub fn region() -> Result<Option<Image>, ()> {
    let d = grab_desktop().ok_or(())?;
    Ok(select(&d).map(|r| to_rgba(&d.bgra, d.w, r.left, r.top, r.right - r.left, r.bottom - r.top)))
}

// ---- region overlay ------------------------------------------------------------------------

struct Overlay {
    w: i32,
    h: i32,
    bright: HDC,
    dim: HDC,
    back: HDC,
    bitmaps: [HBITMAP; 3],
    font: HFONT,
    small_font: HFONT,
    scale: i32, // dpi / 96, at least 1, for line widths
    anchor: Option<(i32, i32)>,
    cur: (i32, i32),
    done: bool,
    result: Option<RECT>,
}

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    static OVERLAY_HWND: std::cell::Cell<HWND> = const { std::cell::Cell::new(null_mut()) };
}

impl Overlay {
    fn selection(&self) -> Option<RECT> {
        let (ax, ay) = self.anchor?;
        let (cx, cy) = (self.cur.0.clamp(0, self.w), self.cur.1.clamp(0, self.h));
        Some(RECT { left: ax.min(cx), top: ay.min(cy), right: ax.max(cx), bottom: ay.max(cy) })
    }

    unsafe fn paint(&self, hdc: HDC) {
        let (w, h, back) = (self.w, self.h, self.back);
        BitBlt(back, 0, 0, w, h, self.dim, 0, 0, SRCCOPY);
        SelectObject(back, self.font);
        SetBkMode(back, TRANSPARENT as i32);
        SetTextColor(back, 0x00FF_FFFF);
        match self.selection() {
            Some(r) if r.right > r.left && r.bottom > r.top => {
                let (rw, rh) = (r.right - r.left, r.bottom - r.top);
                BitBlt(back, r.left, r.top, rw, rh, self.bright, r.left, r.top, SRCCOPY);
                // 1 pt white frame just outside the selection
                let t = self.scale;
                let white = GetStockObject(WHITE_BRUSH);
                for e in [
                    RECT { left: r.left - t, top: r.top - t, right: r.right + t, bottom: r.top },
                    RECT { left: r.left - t, top: r.bottom, right: r.right + t, bottom: r.bottom + t },
                    RECT { left: r.left - t, top: r.top, right: r.left, bottom: r.bottom },
                    RECT { left: r.right, top: r.top, right: r.right + t, bottom: r.bottom },
                ] {
                    FillRect(back, &e, white);
                }
                // size label under the selection, or inside it when there is no room below
                let label = format!("{rw} \u{00d7} {rh}");
                let (lw, lh) = text_size(back, &label);
                let pad = 6 * t;
                let mut y = r.bottom + 6 * t;
                if y + lh + 2 * pad > h {
                    y = (r.bottom - lh - 2 * pad - 6 * t).max(0);
                }
                let x = r.left.clamp(0, (w - lw - 2 * pad).max(0));
                pill(back, x, y, lw + 2 * pad, lh + 2 * pad, 6 * t);
                text(back, x + pad, y + pad, &label);
            }
            _ => {}
        }
        self.hints(back);
        BitBlt(hdc, 0, 0, w, h, back, 0, 0, SRCCOPY);
    }

    /// Keycaps with small labels at the bottom-left of the primary monitor, above the taskbar.
    unsafe fn hints(&self, dc: HDC) {
        const KEYS: [(&str, &str); 2] = [("Space", "Full screen"), ("Esc", "Cancel")];
        let s = self.scale;
        SelectObject(dc, self.small_font);
        let (_, th) = text_size(dc, "Ag");
        let (cap_pad, cap_h, gap, group_gap, pad) = (6 * s, th + 6 * s, 6 * s, 16 * s, 8 * s);
        let width: i32 = KEYS.iter().map(|(k, l)| text_size(dc, k).0 + 2 * cap_pad + gap + text_size(dc, l).0).sum::<i32>() + group_gap * (KEYS.len() as i32 - 1);

        let mut work: RECT = zeroed();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut work as *mut RECT).cast(), 0);
        let (ox, oy) = (-GetSystemMetrics(SM_XVIRTUALSCREEN), -GetSystemMetrics(SM_YVIRTUALSCREEN));
        let (bw, bh) = (width + 2 * pad, cap_h + 2 * pad);
        let (bx, by) = (ox + work.left + 20 * s, oy + work.bottom - 20 * s - bh);
        round_rect(dc, bx, by, bw, bh, 10 * s, 0x0018_1818, None);

        let mut x = bx + pad;
        let y = by + pad;
        for (key, label) in KEYS {
            let kw = text_size(dc, key).0 + 2 * cap_pad;
            round_rect(dc, x, y, kw, cap_h, 4 * s, 0x0030_3030, Some(0x0060_6060));
            SetTextColor(dc, 0x00FF_FFFF);
            text(dc, x + cap_pad, y + (cap_h - th) / 2, key);
            x += kw + gap;
            SetTextColor(dc, 0x00B4_B4B4);
            text(dc, x, y + (cap_h - th) / 2, label);
            x += text_size(dc, label).0 + group_gap;
        }
    }
}

unsafe fn text_size(dc: HDC, s: &str) -> (i32, i32) {
    let w: Vec<u16> = s.encode_utf16().collect();
    let mut sz: SIZE = zeroed();
    GetTextExtentPoint32W(dc, w.as_ptr(), w.len() as i32, &mut sz);
    (sz.cx, sz.cy)
}

unsafe fn text(dc: HDC, x: i32, y: i32, s: &str) {
    let w: Vec<u16> = s.encode_utf16().collect();
    TextOutW(dc, x, y, w.as_ptr(), w.len() as i32);
}

/// Dark rounded label background.
unsafe fn pill(dc: HDC, x: i32, y: i32, w: i32, h: i32, radius: i32) {
    round_rect(dc, x, y, w, h, radius, 0x0018_1818, None);
}

/// A filled rounded rectangle (COLORREF 0x00BBGGRR), with an optional 1 px border.
unsafe fn round_rect(dc: HDC, x: i32, y: i32, w: i32, h: i32, radius: i32, fill: u32, border: Option<u32>) {
    let brush = CreateSolidBrush(fill);
    let pen = border.map(|c| CreatePen(PS_SOLID, 1, c));
    let old_brush = SelectObject(dc, brush);
    let old_pen = SelectObject(dc, pen.unwrap_or(GetStockObject(NULL_PEN)));
    let grow = if pen.is_some() { 0 } else { 1 }; // a NULL pen draws one pixel short
    RoundRect(dc, x, y, x + w + grow, y + h + grow, radius * 2, radius * 2);
    SelectObject(dc, old_pen);
    SelectObject(dc, old_brush);
    DeleteObject(brush);
    if let Some(p) = pen {
        DeleteObject(p);
    }
}

/// A memory DC holding `bgra` (w x h, top-down).
unsafe fn memory_dc(screen: HDC, bgra: &[u8], w: i32, h: i32) -> (HDC, HBITMAP) {
    let dc = CreateCompatibleDC(screen);
    let bmp = CreateCompatibleBitmap(screen, w, h);
    SelectObject(dc, bmp);
    let bi = bitmap_info(w, h);
    SetDIBitsToDevice(dc, 0, 0, w as u32, h as u32, 0, 0, 0, h as u32, bgra.as_ptr().cast(), &bi, DIB_RGB_COLORS);
    (dc, bmp)
}

fn lparam_point(lp: LPARAM) -> (i32, i32) {
    ((lp & 0xFFFF) as i16 as i32, ((lp >> 16) & 0xFFFF) as i16 as i32)
}

unsafe extern "system" fn overlay_proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    let handled = OVERLAY.with(|cell| {
        // A message sent while we are already inside the handler (e.g. by ReleaseCapture) falls
        // through to the default procedure instead of re-borrowing.
        let Ok(mut slot) = cell.try_borrow_mut() else { return None };
        let o = slot.as_mut()?;
        match msg {
            WM_LBUTTONDOWN => {
                o.anchor = Some(lparam_point(lp));
                o.cur = lparam_point(lp);
                SetCapture(hwnd);
            }
            WM_MOUSEMOVE => {
                o.cur = lparam_point(lp);
                if o.anchor.is_none() {
                    return Some(0);
                }
            }
            WM_LBUTTONUP => {
                o.cur = lparam_point(lp);
                match o.selection() {
                    Some(r) if r.right - r.left >= 2 && r.bottom - r.top >= 2 => {
                        o.result = Some(r);
                        o.done = true;
                    }
                    _ => o.anchor = None, // a click without a drag: start over
                }
            }
            WM_RBUTTONUP => o.done = true,
            WM_KEYDOWN if wp == VK_ESCAPE as usize => o.done = true,
            WM_KEYDOWN if wp == VK_SPACE as usize => {
                o.result = Some(RECT { left: 0, top: 0, right: o.w, bottom: o.h });
                o.done = true;
            }
            WM_ACTIVATE if (wp & 0xFFFF) as u32 == WA_INACTIVE => o.done = true,
            WM_ERASEBKGND => return Some(1),
            WM_PAINT => {
                let mut ps: PAINTSTRUCT = zeroed();
                let hdc = BeginPaint(hwnd, &mut ps);
                o.paint(hdc);
                EndPaint(hwnd, &ps);
                return Some(0);
            }
            _ => return None,
        }
        InvalidateRect(hwnd, null(), 0);
        Some(0)
    });
    match handled {
        Some(r) => r,
        None => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Runs a modal topmost window over the whole desktop showing the frozen screenshot.
fn select(d: &Desktop) -> Option<RECT> {
    unsafe {
        let instance = GetModuleHandleW(null());
        let class = wide("snapz-region");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(overlay_proc),
            hInstance: instance,
            hCursor: LoadCursorW(null_mut(), IDC_CROSS),
            lpszClassName: class.as_ptr(),
            ..zeroed()
        };
        RegisterClassExW(&wc); // fails harmlessly when already registered

        let (x, y) = (GetSystemMetrics(SM_XVIRTUALSCREEN), GetSystemMetrics(SM_YVIRTUALSCREEN));
        let hwnd = CreateWindowExW(
            WS_EX_TOPMOST | WS_EX_TOOLWINDOW,
            class.as_ptr(),
            wide("Snapz region").as_ptr(),
            WS_POPUP,
            x,
            y,
            d.w,
            d.h,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if hwnd.is_null() {
            return None;
        }

        let dim: Vec<u8> = d.bgra.chunks_exact(4).flat_map(|p| [p[0] / 2, p[1] / 2, p[2] / 2, 255]).collect();
        let screen = GetDC(null_mut());
        let (bright, b1) = memory_dc(screen, &d.bgra, d.w, d.h);
        let (dim_dc, b2) = memory_dc(screen, &dim, d.w, d.h);
        let back = CreateCompatibleDC(screen);
        let b3 = CreateCompatibleBitmap(screen, d.w, d.h);
        SelectObject(back, b3);
        ReleaseDC(null_mut(), screen);
        drop(dim);

        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let face = wide("Segoe UI");
        let make_font = |pt: i32, weight: u32| CreateFontW(-(pt * dpi / 72), 0, 0, 0, weight as i32, 0, 0, 0, DEFAULT_CHARSET as u32, 0, 0, CLEARTYPE_QUALITY as u32, 0, face.as_ptr());
        let font = make_font(11, FW_MEDIUM);
        let small_font = make_font(9, FW_NORMAL);

        OVERLAY.with(|c| {
            *c.borrow_mut() = Some(Overlay {
                w: d.w,
                h: d.h,
                bright,
                dim: dim_dc,
                back,
                bitmaps: [b1, b2, b3],
                font,
                small_font,
                scale: (dpi / 96).max(1),
                anchor: None,
                cur: (0, 0),
                done: false,
                result: None,
            })
        });

        ShowWindow(hwnd, SW_SHOW);
        OVERLAY_HWND.with(|h| h.set(hwnd));
        SetForegroundWindow(hwnd);
        SetFocus(hwnd);

        let mut msg: MSG = zeroed();
        while !OVERLAY.with(|c| c.borrow().as_ref().is_none_or(|o| o.done)) {
            match GetMessageW(&mut msg, null_mut(), 0, 0) {
                0 => {
                    PostQuitMessage(msg.wParam as i32); // leave WM_QUIT for the app's own loop
                    break;
                }
                -1 => break,
                _ => {
                    TranslateMessage(&msg);
                    DispatchMessageW(&msg);
                }
            }
        }

        ReleaseCapture();
        OVERLAY_HWND.with(|h| h.set(null_mut()));
        let o = OVERLAY.with(|c| c.borrow_mut().take())?;
        DestroyWindow(hwnd);
        for dc in [o.bright, o.dim, o.back] {
            DeleteDC(dc);
        }
        for b in o.bitmaps {
            DeleteObject(b);
        }
        DeleteObject(o.font);
        DeleteObject(o.small_font);
        o.result
    }
}

// ---- files and clipboard -------------------------------------------------------------------

/// Box-filtered copy whose longer side is at most `max`, so a 4K snap stays crisp as a thumbnail.
pub fn thumbnail(img: &Image, max: i32) -> Image {
    let k = (img.w.max(img.h) as f32 / max as f32).max(1.0);
    let (tw, th) = (((img.w as f32 / k).round() as i32).max(1), ((img.h as f32 / k).round() as i32).max(1));
    let mut rgba = Vec::with_capacity((tw * th * 4) as usize);
    for ty in 0..th {
        let (y0, y1) = (ty * img.h / th, ((ty + 1) * img.h / th).max(ty * img.h / th + 1));
        for tx in 0..tw {
            let (x0, x1) = (tx * img.w / tw, ((tx + 1) * img.w / tw).max(tx * img.w / tw + 1));
            let mut sum = [0u32; 4];
            for y in y0..y1 {
                for x in x0..x1 {
                    let i = ((y * img.w + x) * 4) as usize;
                    for c in 0..4 {
                        sum[c] += img.rgba[i + c] as u32;
                    }
                }
            }
            let n = ((y1 - y0) * (x1 - x0)) as u32;
            rgba.extend(sum.map(|v| (v / n) as u8));
        }
    }
    Image { w: tw, h: th, rgba }
}

/// Where snaps go: `Pictures\snapz` (following a redirected, e.g. OneDrive, Pictures folder).
/// Debug builds honor `SNAPZ_DIR`, for screenshots with sample data.
pub fn snap_dir() -> PathBuf {
    #[cfg(debug_assertions)]
    if let Ok(d) = std::env::var("SNAPZ_DIR") {
        return d.into();
    }
    let pictures = unsafe {
        let mut p: windows_sys::core::PWSTR = null_mut();
        let found = if SHGetKnownFolderPath(&FOLDERID_Pictures, 0, null_mut(), &mut p) == 0 && !p.is_null() {
            let len = (0..).take_while(|&i| *p.add(i) != 0).count();
            Some(PathBuf::from(String::from_utf16_lossy(std::slice::from_raw_parts(p, len))))
        } else {
            None
        };
        CoTaskMemFree(p as _);
        found
    };
    pictures
        .unwrap_or_else(|| PathBuf::from(std::env::var("USERPROFILE").unwrap_or_default()).join("Pictures"))
        .join("snapz")
}

/// `Snap 2026-11-11 14-30-52.png`, with ` (2)` and so on when that name is taken.
pub fn new_path(dir: &Path) -> PathBuf {
    let mut t: SYSTEMTIME = unsafe { zeroed() };
    unsafe { GetLocalTime(&mut t) };
    let stem = format!("Snap {:04}-{:02}-{:02} {:02}-{:02}-{:02}", t.wYear, t.wMonth, t.wDay, t.wHour, t.wMinute, t.wSecond);
    let mut path = dir.join(format!("{stem}.png"));
    let mut n = 2;
    while path.exists() {
        path = dir.join(format!("{stem} ({n}).png"));
        n += 1;
    }
    path
}

pub fn save_png(img: &Image, path: &Path) -> Result<(), String> {
    let file = std::fs::File::create(path).map_err(|e| e.to_string())?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), img.w as u32, img.h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    enc.set_compression(png::Compression::Fast);
    let mut wr = enc.write_header().map_err(|e| e.to_string())?;
    wr.write_image_data(&img.rgba).map_err(|e| e.to_string())
}

/// Puts the image on the clipboard as a device-independent bitmap, with `text` alongside it
/// for places that only take text (a terminal gets the path, a browser or Paint the picture).
pub fn copy_image(img: &Image, text: Option<&str>) -> bool {
    const CF_DIB: u32 = 8;
    unsafe {
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: img.w,
            biHeight: img.h, // bottom-up: the most widely understood layout
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB,
            biSizeImage: (img.w * img.h * 4) as u32,
            ..zeroed()
        };
        let hsize = size_of::<BITMAPINFOHEADER>();
        let total = hsize + img.rgba.len();
        let mem = GlobalAlloc(GMEM_MOVEABLE, total);
        if mem.is_null() {
            return false;
        }
        let dst = GlobalLock(mem) as *mut u8;
        if dst.is_null() {
            GlobalFree(mem);
            return false;
        }
        std::ptr::copy_nonoverlapping(&header as *const _ as *const u8, dst, hsize);
        let row = (img.w * 4) as usize;
        for (i, src) in img.rgba.chunks_exact(row).rev().enumerate() {
            let out = std::slice::from_raw_parts_mut(dst.add(hsize + i * row), row);
            for (o, p) in out.chunks_exact_mut(4).zip(src.chunks_exact(4)) {
                o.copy_from_slice(&[p[2], p[1], p[0], 255]);
            }
        }
        GlobalUnlock(mem);
        if OpenClipboard(null_mut()) == 0 {
            GlobalFree(mem);
            return false;
        }
        EmptyClipboard();
        let ok = !SetClipboardData(CF_DIB, mem).is_null();
        if !ok {
            GlobalFree(mem);
        }
        if let Some(text) = text {
            set_text(text);
        }
        CloseClipboard();
        ok
    }
}

/// Adds text to the already open clipboard.
unsafe fn set_text(text: &str) {
    const CF_UNICODETEXT: u32 = 13;
    let w = wide(text);
    let mem = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
    if mem.is_null() {
        return;
    }
    let dst = GlobalLock(mem) as *mut u16;
    if dst.is_null() {
        GlobalFree(mem);
        return;
    }
    std::ptr::copy_nonoverlapping(w.as_ptr(), dst, w.len());
    GlobalUnlock(mem);
    if SetClipboardData(CF_UNICODETEXT, mem).is_null() {
        GlobalFree(mem);
    }
}

/// Reads a PNG as RGBA8 (8-bit gray, gray+alpha, RGB and RGBA; palettes are expanded).
pub fn load_png(path: &Path) -> Option<Image> {
    let mut dec = png::Decoder::new(std::io::BufReader::new(std::fs::File::open(path).ok()?));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let mut buf = vec![0; reader.output_buffer_size()];
    let info = reader.next_frame(&mut buf).ok()?;
    let px = &buf[..info.buffer_size()];
    let rgba: Vec<u8> = match info.color_type {
        png::ColorType::Rgba => px.to_vec(),
        png::ColorType::Rgb => px.chunks_exact(3).flat_map(|p| [p[0], p[1], p[2], 255]).collect(),
        png::ColorType::GrayscaleAlpha => px.chunks_exact(2).flat_map(|p| [p[0], p[0], p[0], p[1]]).collect(),
        png::ColorType::Grayscale => px.iter().flat_map(|&g| [g, g, g, 255]).collect(),
        png::ColorType::Indexed => return None, // EXPAND turns palettes into RGB(A)
    };
    Some(Image { w: info.width as i32, h: info.height as i32, rgba })
}

/// Moves `hwnd` to the bottom-right of the work area under the mouse, above other windows.
pub fn place_bottom_right(hwnd: HWND) {
    unsafe {
        let mut pt: POINT = zeroed();
        GetCursorPos(&mut pt);
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        GetMonitorInfoW(MonitorFromPoint(pt, MONITOR_DEFAULTTONEAREST), &mut mi);
        let mut r: RECT = zeroed();
        GetWindowRect(hwnd, &mut r);
        let margin = 12 * GetDpiForWindow(hwnd).max(96) as i32 / 96;
        let (x, y) = (mi.rcWork.right - (r.right - r.left) - margin, mi.rcWork.bottom - (r.bottom - r.top) - margin);
        SetWindowPos(hwnd, HWND_TOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Resizes `hwnd` to `w` x `h` points (at most 90% of the work area), centers it on its
/// monitor and makes it an ordinary window again (no longer always on top).
pub fn center_window(hwnd: HWND, w: i32, h: i32) {
    unsafe {
        let mut mi = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..zeroed() };
        GetMonitorInfoW(MonitorFromWindow(hwnd, MONITOR_DEFAULTTONEAREST), &mut mi);
        let work = mi.rcWork;
        let dpi = GetDpiForWindow(hwnd).max(96) as i32;
        let (ww, wh) = (work.right - work.left, work.bottom - work.top);
        let pw = (w * dpi / 96).min(ww * 9 / 10);
        let ph = (h * dpi / 96).min(wh * 9 / 10);
        SetWindowPos(hwnd, HWND_NOTOPMOST, work.left + (ww - pw) / 2, work.top + (wh - ph) / 2, pw, ph, 0);
    }
}

/// Whether the mouse is over `hwnd`.
pub fn mouse_over(hwnd: HWND) -> bool {
    unsafe {
        let (mut pt, mut r): (POINT, RECT) = (zeroed(), zeroed());
        GetCursorPos(&mut pt);
        GetWindowRect(hwnd, &mut r);
        pt.x >= r.left && pt.x < r.right && pt.y >= r.top && pt.y < r.bottom
    }
}

/// Moves the file to the Recycle Bin (so a wrong click can be undone there).
pub fn recycle(path: &Path) -> bool {
    let from: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain([0, 0]).collect();
    let mut op = SHFILEOPSTRUCTW {
        wFunc: FO_DELETE,
        pFrom: from.as_ptr(),
        fFlags: (FOF_ALLOWUNDO | FOF_NOCONFIRMATION | FOF_SILENT | FOF_NOERRORUI) as u16,
        ..unsafe { zeroed() }
    };
    unsafe { SHFileOperationW(&mut op) == 0 && op.fAnyOperationsAborted == 0 }
}

/// Opens Explorer with `path` selected.
pub fn reveal(path: &Path) {
    let _ = std::process::Command::new("explorer").arg(format!("/select,{}", path.display())).spawn();
}


#[cfg(test)]
mod tests {
    #[test]
    fn crop_converts_bgra_to_rgba() {
        // 3x2 BGRA image, pixel value = index; crop the 2x1 block at (1, 1)
        let bgra: Vec<u8> = (0..6u8).flat_map(|i| [i, 10 + i, 20 + i, 0]).collect();
        let img = super::to_rgba(&bgra, 3, 1, 1, 2, 1);
        assert_eq!((img.w, img.h), (2, 1));
        assert_eq!(img.rgba, vec![24, 14, 4, 255, 25, 15, 5, 255]);
    }

    #[test]
    fn thumbnail_averages_boxes() {
        // 4x2: left half black, right half white -> 2x1 of black and white
        let rgba: Vec<u8> = (0..8).flat_map(|i| if i % 4 < 2 { [0, 0, 0, 255] } else { [255, 255, 255, 255] }).collect();
        let t = super::thumbnail(&super::Image { w: 4, h: 2, rgba }, 2);
        assert_eq!((t.w, t.h), (2, 1));
        assert_eq!(t.rgba, vec![0, 0, 0, 255, 255, 255, 255, 255]);
    }
}
