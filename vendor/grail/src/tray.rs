//! The system tray icon and closing the window to it. Windows only for now; elsewhere
//! `tray_start` returns false and closing the window quits.
use std::sync::atomic::{AtomicBool, Ordering};

static CLOSE_TO_TRAY: AtomicBool = AtomicBool::new(false);
static ACTIVE: AtomicBool = AtomicBool::new(false);
static EXITING: AtomicBool = AtomicBool::new(false);
static SHOW: AtomicBool = AtomicBool::new(false);

/// The tray icon. Open shows the window, Exit really quits.
#[derive(Clone, Debug)]
pub struct TrayOpts {
    pub tooltip: String,
    pub open_label: String,
    pub exit_label: String,
    /// `size * size` pixels of RGBA8.
    pub icon: Vec<u8>,
    pub size: i32,
}

// The flags are written on the tray thread and read on the window thread: Release/Acquire so
// whatever the writer did before the store is visible to the reader that sees it.

/// Whether closing the window should hide it to the tray.
pub(crate) fn hide_on_close() -> bool {
    CLOSE_TO_TRAY.load(Ordering::Acquire)
        && ACTIVE.load(Ordering::Acquire)
        && !EXITING.load(Ordering::Acquire)
}

/// True once, after the tray asked to show the window.
pub(crate) fn take_show() -> bool {
    SHOW.swap(false, Ordering::AcqRel)
}

/// While on, the close button and Alt+F4 hide the window instead of quitting,
/// provided the tray icon is up.
pub fn set_close_to_tray(on: bool) {
    CLOSE_TO_TRAY.store(on, Ordering::Release);
}

#[cfg(windows)]
mod imp {
    use super::*;
    use std::sync::atomic::{AtomicIsize, AtomicU32};
    use std::sync::Mutex;
    use windows_sys::Win32::Foundation::*;
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::UI::Shell::*;
    use windows_sys::Win32::UI::WindowsAndMessaging::*;

    const CALLBACK: u32 = WM_APP + 1;
    const CMD_OPEN: u32 = 1;
    const CMD_EXIT: u32 = 2;

    static TRAY: AtomicIsize = AtomicIsize::new(0);
    static MAIN: AtomicIsize = AtomicIsize::new(0);
    /// "TaskbarCreated": Explorer (re)started, every tray icon must be added again.
    static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

    /// What the tray thread needs to (re)build the icon and its menu. Replaced by every
    /// `start`, so a second start shows its own labels and tooltip.
    struct Look {
        open: Vec<u16>,
        exit: Vec<u16>,
        tooltip: String,
        icon: HICON,
    }
    // SAFETY: HICON is a plain handle value, usable from any thread
    unsafe impl Send for Look {}
    static LOOK: Mutex<Option<Look>> = Mutex::new(None);

    /// NIM_ADD with the current look; false if Explorer refused it.
    unsafe fn add_icon(hwnd: HWND) -> bool {
        let look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
        let Some(l) = look.as_ref() else { return false };
        let mut d = data(hwnd);
        d.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP;
        d.uCallbackMessage = CALLBACK;
        d.hIcon = l.icon;
        copy(&mut d.szTip, &l.tooltip);
        Shell_NotifyIconW(NIM_ADD, &d) != 0
    }

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn copy(to: &mut [u16], s: &str) {
        for (i, c) in s.encode_utf16().take(to.len() - 1).enumerate() {
            to[i] = c;
        }
    }

    fn data(hwnd: HWND) -> NOTIFYICONDATAW {
        // SAFETY: an all-zero NOTIFYICONDATAW is valid
        let mut d: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        d.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        d.hWnd = hwnd;
        d.uID = 1;
        d
    }

    /// The loop only needs waking; `about_to_wait` does the showing on the window's own thread.
    fn request_show() {
        SHOW.store(true, Ordering::Release);
        // SAFETY: posting to a window handle is safe even if it is gone
        unsafe { PostMessageW(MAIN.load(Ordering::Acquire) as HWND, WM_NULL, 0, 0) };
    }

    fn request_exit() {
        EXITING.store(true, Ordering::Release);
        // SAFETY: as above
        unsafe { PostMessageW(MAIN.load(Ordering::Acquire) as HWND, WM_CLOSE, 0, 0) };
    }

    unsafe fn show_menu(hwnd: HWND) {
        let (open, exit) = {
            let look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
            let Some(l) = look.as_ref() else { return };
            (l.open.clone(), l.exit.clone())
        };
        let menu = CreatePopupMenu();
        AppendMenuW(menu, MF_STRING, CMD_OPEN as usize, open.as_ptr());
        AppendMenuW(menu, MF_STRING, CMD_EXIT as usize, exit.as_ptr());
        SetMenuDefaultItem(menu, CMD_OPEN, 0);
        let mut p = POINT { x: 0, y: 0 };
        GetCursorPos(&mut p);
        // Without this the menu doesn't close when you click elsewhere.
        SetForegroundWindow(hwnd);
        let cmd = TrackPopupMenu(
            menu,
            TPM_RETURNCMD | TPM_NONOTIFY | TPM_RIGHTBUTTON,
            p.x,
            p.y,
            0,
            hwnd,
            std::ptr::null(),
        ) as u32;
        PostMessageW(hwnd, WM_NULL, 0, 0);
        DestroyMenu(menu);
        match cmd {
            CMD_OPEN => request_show(),
            CMD_EXIT => request_exit(),
            _ => {}
        }
    }

    unsafe extern "system" fn proc(hwnd: HWND, msg: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        if msg == CALLBACK {
            match (l & 0xFFFF) as u32 {
                WM_LBUTTONUP => request_show(),
                WM_RBUTTONUP | WM_CONTEXTMENU => show_menu(hwnd),
                _ => {}
            }
            return 0;
        }
        let tc = TASKBAR_CREATED.load(Ordering::Acquire);
        if tc != 0 && msg == tc {
            // Explorer restarted and forgot every icon: add ours again
            add_icon(hwnd);
            return 0;
        }
        if msg == WM_DESTROY {
            PostQuitMessage(0); // ends this thread's message loop
            return 0;
        }
        DefWindowProcW(hwnd, msg, w, l)
    }

    pub fn start(main: usize, o: super::TrayOpts) -> bool {
        if ACTIVE.load(Ordering::Acquire)
            || o.size <= 0
            || o.icon.len() != (o.size * o.size * 4) as usize
        {
            return false;
        }
        MAIN.store(main as isize, Ordering::Release);
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            // SAFETY: Win32 calls on buffers that outlive them; the window lives on this thread
            unsafe {
                let inst = GetModuleHandleW(std::ptr::null());
                let class = wide("grail_tray");
                let mut wc: WNDCLASSW = std::mem::zeroed();
                wc.lpfnWndProc = Some(proc);
                wc.hInstance = inst;
                wc.lpszClassName = class.as_ptr();
                RegisterClassW(&wc); // fails harmlessly on a second start: the class exists
                TASKBAR_CREATED.store(
                    RegisterWindowMessageW(wide("TaskbarCreated").as_ptr()),
                    Ordering::Release,
                );
                // a top-level (not message-only) window, so it receives the TaskbarCreated broadcast
                let hwnd = CreateWindowExW(
                    0,
                    class.as_ptr(),
                    class.as_ptr(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                    inst,
                    std::ptr::null(),
                );
                let bgra: Vec<u8> = o
                    .icon
                    .chunks_exact(4)
                    .flat_map(|p| [p[2], p[1], p[0], p[3]])
                    .collect();
                let mask = vec![0u8; ((o.size + 31) / 32 * 4 * o.size) as usize];
                let icon = CreateIcon(inst, o.size, o.size, 1, 32, mask.as_ptr(), bgra.as_ptr());
                *LOOK.lock().unwrap_or_else(|e| e.into_inner()) = Some(Look {
                    open: wide(&o.open_label),
                    exit: wide(&o.exit_label),
                    tooltip: o.tooltip.clone(),
                    icon,
                });
                let ok = !hwnd.is_null() && add_icon(hwnd);
                if ok {
                    TRAY.store(hwnd as isize, Ordering::Release);
                }
                let _ = ready_tx.send(ok);
                if ok {
                    let mut msg: MSG = std::mem::zeroed();
                    while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
                        TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }
                } else if !hwnd.is_null() {
                    DestroyWindow(hwnd);
                }
                // the window is gone: free the icon this start made
                let mut look = LOOK.lock().unwrap_or_else(|e| e.into_inner());
                if look.as_ref().is_some_and(|l| l.icon == icon) {
                    *look = None;
                }
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        });
        let ok = ready_rx.recv().unwrap_or(false);
        ACTIVE.store(ok, Ordering::Release);
        ok
    }

    pub fn notify(title: &str, message: &str) -> bool {
        let hwnd = TRAY.load(Ordering::Acquire) as HWND;
        if hwnd.is_null() {
            return false;
        }
        let mut d = data(hwnd);
        d.uFlags = NIF_INFO;
        copy(&mut d.szInfoTitle, title);
        copy(&mut d.szInfo, message);
        // SAFETY: d is fully initialized
        unsafe { Shell_NotifyIconW(NIM_MODIFY, &d) != 0 }
    }

    pub fn remove() {
        let hwnd = TRAY.swap(0, Ordering::AcqRel) as HWND;
        if !hwnd.is_null() {
            ACTIVE.store(false, Ordering::Release);
            let d = data(hwnd);
            // SAFETY: d is fully initialized. The window belongs to the tray thread, so ask it
            // to close itself: WM_DESTROY then ends that thread's loop and it frees the icon.
            unsafe {
                Shell_NotifyIconW(NIM_DELETE, &d);
                PostMessageW(hwnd, WM_CLOSE, 0, 0);
            }
        }
    }
}

#[cfg(not(windows))]
mod imp {
    pub fn start(_main: usize, _o: super::TrayOpts) -> bool {
        false
    }
    pub fn notify(_title: &str, _message: &str) -> bool {
        false
    }
    pub fn remove() {}
}

/// Adds the tray icon. Call from a frame, so the window exists. False if it couldn't be
/// added (or on another OS); closing the window then quits.
pub fn tray_start(o: TrayOpts) -> bool {
    match crate::app::native_window() {
        Some(main) => imp::start(main, o),
        None => false,
    }
}

/// A desktop notification from the tray icon. False if there is no icon.
pub fn tray_notify(title: &str, message: &str) -> bool {
    imp::notify(title, message)
}

/// Takes the icon away. Call once `run` has returned, or a dead icon stays until hovered.
pub fn tray_remove() {
    imp::remove();
}
