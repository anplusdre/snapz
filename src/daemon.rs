//! The background part: no window, no tray, no renderer. It owns PrtSc and sleeps in
//! GetMessage until a key arrives. Each snip is saved and copied here, then the thumbnail widget
//! is started as its own short-lived process, so nothing but this loop stays resident.
//!
//! PrtSc comes from a low-level keyboard hook (not RegisterHotKey) so it works even when
//! Windows' own "Print screen opens Snipping Tool" setting holds the key. The hook only posts a
//! message: hooks must return fast, and the snip runs a modal overlay.
use std::cell::{Cell, RefCell};
use std::mem::{size_of, zeroed};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::ptr::{null, null_mut};

use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::Threading::{CreateMutexW, OpenMutexW, Sleep};
use windows_sys::Win32::UI::HiDpi::{SetProcessDpiAwarenessContext, DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::VK_SNAPSHOT;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::capture::{self, Image};

/// Start a snip (PrtSc, or the widget's New snip button).
const MSG_SNIP: u32 = WM_APP + 7;
/// Stop the background process (the widget's "Stop Snapz").
const MSG_QUIT: u32 = WM_APP + 8;
const CLASS: &str = "snapz-daemon";
const MUTEX: &str = "Local\\snapz-daemon";
const SYNCHRONIZE: u32 = 0x0010_0000;

thread_local! {
    static BUSY: Cell<bool> = const { Cell::new(false) };
    static WIDGET: RefCell<Option<Child>> = const { RefCell::new(None) };
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

/// Whether a daemon is already running (also when it is elevated and we are not).
pub fn running() -> bool {
    unsafe {
        let h = OpenMutexW(SYNCHRONIZE, 0, wide(MUTEX).as_ptr());
        if !h.is_null() {
            CloseHandle(h);
            return true;
        }
        GetLastError() == ERROR_ACCESS_DENIED
    }
}

/// Starts the daemon: through the "Snapz" logon task when it is installed (elevated, no UAC
/// prompt), otherwise as a plain child process.
pub fn launch() {
    let via_task = Command::new("schtasks").args(["/run", "/tn", "Snapz"]).output().is_ok_and(|o| o.status.success());
    if !via_task {
        if let Ok(exe) = std::env::current_exe() {
            let _ = Command::new(exe).arg("--daemon").spawn();
        }
    }
}

/// Asks the running daemon for a snip.
pub fn request_snip() {
    post(MSG_SNIP);
}

/// Stops the running daemon.
pub fn request_quit() {
    post(MSG_QUIT);
}

fn post(msg: u32) {
    unsafe {
        let hwnd = FindWindowExW(HWND_MESSAGE, null_mut(), wide(CLASS).as_ptr(), null());
        if !hwnd.is_null() {
            PostMessageW(hwnd, msg, 0, 0);
        }
    }
}

/// Runs until `request_quit` (or logoff). Returns at once if another daemon owns PrtSc.
pub fn run() {
    unsafe {
        // physical pixels for the capture and overlay on every monitor
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        // kept for the life of the process on purpose
        if CreateMutexW(null(), 0, wide(MUTEX).as_ptr()).is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let instance = GetModuleHandleW(null());
        let class = wide(CLASS);
        let wc = WNDCLASSEXW { cbSize: size_of::<WNDCLASSEXW>() as u32, lpfnWndProc: Some(proc), hInstance: instance, lpszClassName: class.as_ptr(), ..zeroed() };
        RegisterClassExW(&wc);
        let hwnd = CreateWindowExW(0, class.as_ptr(), class.as_ptr(), 0, 0, 0, 0, 0, HWND_MESSAGE, null_mut(), instance, null());
        if hwnd.is_null() {
            return;
        }
        // A widget started from the Start menu is not elevated: let its messages through.
        for m in [MSG_SNIP, MSG_QUIT] {
            ChangeWindowMessageFilterEx(hwnd, m, MSGFLT_ALLOW, null_mut());
        }
        let hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), instance, 0);
        if hook.is_null() {
            return;
        }
        let mut msg: MSG = zeroed();
        while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        UnhookWindowsHookEx(hook);
    }
}

unsafe extern "system" fn hook(code: i32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    if code == HC_ACTION as i32 {
        let k = &*(lp as *const KBDLLHOOKSTRUCT);
        let down = wp == WM_KEYDOWN as usize || wp == WM_SYSKEYDOWN as usize;
        if capture::overlay_key(k.vkCode, down) {
            return 1;
        }
        // Alt+PrtSc stays Windows' "capture the active window"
        if k.vkCode == VK_SNAPSHOT as u32 && k.flags & LLKHF_ALTDOWN == 0 {
            if down {
                request_snip();
            }
            return 1; // swallow it so Windows doesn't also open its own tool
        }
    }
    CallNextHookEx(null_mut(), code, wp, lp)
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wp: WPARAM, lp: LPARAM) -> LRESULT {
    match msg {
        MSG_SNIP => {
            if !BUSY.with(|b| b.replace(true)) {
                snip();
                BUSY.with(|b| b.set(false));
            }
            0
        }
        MSG_QUIT => {
            close_widget();
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, wp, lp),
    }
}

/// Closes the previous snip's widget; true if one was still open.
fn close_widget() -> bool {
    let Some(mut c) = WIDGET.with(|w| w.borrow_mut().take()) else { return false };
    if !c.try_wait().is_ok_and(|s| s.is_none()) {
        return false; // already closed itself
    }
    let _ = c.kill();
    let _ = c.wait();
    true
}

unsafe fn snip() {
    if close_widget() {
        Sleep(150); // let it vanish so it isn't in the shot
    }
    let img = match capture::region() {
        Ok(Some(img)) => img,
        Ok(None) => return, // cancelled
        Err(()) => return error("Couldn't capture the screen."),
    };
    match save(&img) {
        Ok(path) => {
            let copied = capture::copy_image(&img, None);
            drop(img); // the widget reads the file; keep this process small
            show_widget(&path, copied);
        }
        Err(e) => error(&e),
    }
}

fn save(img: &Image) -> Result<PathBuf, String> {
    let dir = capture::snap_dir();
    std::fs::create_dir_all(&dir).map_err(|e| format!("Couldn't create {}: {e}", dir.display()))?;
    let path = capture::new_path(&dir);
    capture::save_png(img, &path).map_err(|e| format!("Couldn't save the snip: {e}"))?;
    Ok(path)
}

fn show_widget(path: &Path, copied: bool) {
    let Ok(exe) = std::env::current_exe() else { return };
    let mut cmd = Command::new(exe);
    cmd.arg("--snip").arg(path);
    if copied {
        cmd.arg("--copied");
    }
    if let Ok(child) = cmd.spawn() {
        WIDGET.with(|w| *w.borrow_mut() = Some(child));
    }
}

fn error(text: &str) {
    unsafe {
        MessageBoxW(null_mut(), wide(text).as_ptr(), wide("Snapz").as_ptr(), MB_ICONERROR | MB_TOPMOST | MB_SETFOREGROUND);
    }
}
