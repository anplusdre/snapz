//! Native file dialogs and URL opening. Win32
//! common dialogs on Windows, AppleScript on macOS, zenity or kdialog on
//! Linux and BSD. Blocking.

/// Which dialog.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum FileDialogKind {
    #[default]
    Open,
    Save,
    Folder,
}

/// Dialog options.
#[derive(Clone, Debug, Default)]
pub struct FileDialogOpts {
    pub kind: FileDialogKind,
    pub title: Option<String>,
    /// e.g. "Images"
    pub filter_name: Option<String>,
    /// Extensions separated by ';', e.g. "png;jpg".
    pub filter: Option<String>,
    /// Save dialogs.
    pub default_name: Option<String>,
    /// Open dialogs: set by `file_dialog_multi`.
    pub multiple: bool,
}

fn default_title(o: &FileDialogOpts) -> &str {
    o.title
        .as_deref()
        .unwrap_or(if o.kind == FileDialogKind::Save {
            "Save"
        } else {
            "Open"
        })
}

/// The extensions of a filter such as "png;jpg", without empty entries.
fn exts(filter: &str) -> Vec<&str> {
    filter
        .split(';')
        .map(|e| e.trim().trim_start_matches("*."))
        .filter(|e| !e.is_empty())
        .collect()
}

/// Shows a native dialog and returns the chosen path (UTF-8) when confirmed.
pub fn file_dialog(o: &FileDialogOpts) -> Option<String> {
    platform_file_dialog(o).filter(|p| !p.is_empty())
}

/// Shows an Open dialog that allows several files; empty when cancelled.
pub fn file_dialog_multi(o: &FileDialogOpts) -> Vec<String> {
    let o = FileDialogOpts {
        kind: FileDialogKind::Open,
        multiple: true,
        ..o.clone()
    };
    platform_file_dialog(&o).map_or(Vec::new(), |s| {
        s.lines()
            .filter(|l| !l.is_empty())
            .map(str::to_string)
            .collect()
    })
}

/// Windows returns one path, or the folder followed by the file names, all NUL separated.
#[cfg_attr(not(windows), allow(dead_code))]
fn join_multi(parts: &[String]) -> String {
    match parts {
        [dir, names @ ..] if !names.is_empty() => names
            .iter()
            .map(|n| format!("{}\\{n}", dir.trim_end_matches('\\')))
            .collect::<Vec<_>>()
            .join("\n"),
        _ => parts.join("\n"),
    }
}

#[cfg(windows)]
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// Opens a URL or file with the system's default handler.
#[cfg(windows)]
pub fn open_url(url: &str) -> bool {
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    if url.is_empty() {
        return false;
    }
    let w = wide(url);
    let open = wide("open");
    // SAFETY: both strings are NUL terminated and outlive the call
    let r = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            open.as_ptr(),
            w.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            1,
        )
    };
    r as isize > 32
}

#[cfg(windows)]
fn platform_file_dialog(o: &FileDialogOpts) -> Option<String> {
    use windows_sys::Win32::System::Com::{
        CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
    };
    use windows_sys::Win32::UI::Controls::Dialogs::*;
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    use windows_sys::Win32::UI::Shell::{
        SHBrowseForFolderW, SHGetPathFromIDListW, BIF_NEWDIALOGSTYLE, BIF_RETURNONLYFSDIRS,
        BROWSEINFOW,
    };

    // SAFETY: plain Win32 calls on NUL terminated buffers that outlive them
    unsafe {
        let owner = GetActiveWindow();
        let title = wide(default_title(o));
        let mut path = vec![0u16; if o.multiple { 1 << 16 } else { 260 * 4 }];
        if o.kind == FileDialogKind::Folder {
            // the new style folder dialog needs COM on this thread
            let com = CoInitializeEx(
                std::ptr::null(),
                (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32,
            );
            let mut bi: BROWSEINFOW = std::mem::zeroed();
            bi.hwndOwner = owner;
            bi.lpszTitle = title.as_ptr();
            bi.ulFlags = BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE;
            let pidl = SHBrowseForFolderW(&bi);
            let mut ok = false;
            if !pidl.is_null() {
                ok = SHGetPathFromIDListW(pidl, path.as_mut_ptr()) != 0;
                windows_sys::Win32::System::Com::CoTaskMemFree(pidl as *const _);
            }
            if com >= 0 {
                CoUninitialize();
            }
            if !ok {
                return None;
            }
        } else {
            // "Images\0*.png;*.jpg\0All files\0*.*\0\0"
            let mut filter: Vec<u16> = Vec::new();
            if let Some(f) = o.filter.as_deref().filter(|f| !f.is_empty()) {
                let spec: Vec<String> = exts(f).iter().map(|e| format!("*.{e}")).collect();
                if !spec.is_empty() {
                    filter.extend(o.filter_name.as_deref().unwrap_or("Files").encode_utf16());
                    filter.push(0);
                    filter.extend(spec.join(";").encode_utf16());
                    filter.push(0);
                }
            }
            filter.extend("All files".encode_utf16());
            filter.push(0);
            filter.extend("*.*".encode_utf16());
            filter.push(0);
            filter.push(0);
            if let Some(n) = o.default_name.as_deref() {
                for (i, c) in n.encode_utf16().take(path.len() - 1).enumerate() {
                    path[i] = c;
                }
            }
            let mut ofn: OPENFILENAMEW = std::mem::zeroed();
            ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
            ofn.hwndOwner = owner;
            ofn.lpstrFilter = filter.as_ptr();
            ofn.lpstrFile = path.as_mut_ptr();
            ofn.nMaxFile = path.len() as u32;
            ofn.lpstrTitle = title.as_ptr();
            ofn.Flags = OFN_EXPLORER
                | OFN_NOCHANGEDIR
                | if o.kind == FileDialogKind::Save {
                    OFN_OVERWRITEPROMPT
                } else {
                    OFN_FILEMUSTEXIST
                }
                | if o.multiple { OFN_ALLOWMULTISELECT } else { 0 };
            let ok = if o.kind == FileDialogKind::Save {
                GetSaveFileNameW(&mut ofn)
            } else {
                GetOpenFileNameW(&mut ofn)
            };
            if ok == 0 {
                return None;
            }
        }
        if o.multiple {
            let end = path
                .windows(2)
                .position(|w| w == [0, 0])
                .unwrap_or(path.len());
            let parts: Vec<String> = path[..end]
                .split(|&c| c == 0)
                .map(String::from_utf16_lossy)
                .collect();
            return Some(join_multi(&parts));
        }
        let n = path.iter().position(|&c| c == 0).unwrap_or(path.len());
        Some(String::from_utf16_lossy(&path[..n]))
    }
}

#[cfg(all(unix, not(target_os = "macos")))]
fn have(tool: &str) -> bool {
    use std::process::{Command, Stdio};
    Command::new("sh")
        .args(["-c", &format!("command -v {tool} >/dev/null 2>&1")])
        .stdout(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

#[cfg(unix)]
fn run_lines(mut c: std::process::Command, all: bool) -> Option<String> {
    use std::process::Stdio;
    let out = c.stderr(Stdio::null()).output().ok()?;
    if !out.status.success() {
        return None;
    }
    let s = String::from_utf8_lossy(&out.stdout);
    if all {
        return Some(
            s.lines()
                .map(|l| l.trim_end_matches('\r'))
                .collect::<Vec<_>>()
                .join("\n"),
        )
        .filter(|l| !l.is_empty());
    }
    let line = s
        .lines()
        .next()
        .unwrap_or("")
        .trim_end_matches('\r')
        .to_string();
    if line.is_empty() {
        None
    } else {
        Some(line)
    }
}

#[cfg(target_os = "macos")]
fn platform_file_dialog(o: &FileDialogOpts) -> Option<String> {
    let q = |s: &str| s.replace('\\', "\\\\").replace('"', "\\\"");
    let title = q(default_title(o));
    let name = q(o.default_name.as_deref().unwrap_or("Untitled"));
    let script = match o.kind {
        FileDialogKind::Folder => format!("POSIX path of (choose folder with prompt \"{title}\")"),
        FileDialogKind::Save => format!(
            "POSIX path of (choose file name with prompt \"{title}\" default name \"{name}\")"
        ),
        FileDialogKind::Open => {
            let types = match o.filter.as_deref().map(exts).filter(|e| !e.is_empty()) {
                Some(e) => format!(
                    " of type {{{}}}",
                    e.iter()
                        .map(|x| format!("\"{x}\""))
                        .collect::<Vec<_>>()
                        .join(", ")
                ),
                None => String::new(),
            };
            if o.multiple {
                format!("set out to \"\"\nrepeat with f in (choose file with prompt \"{title}\"{types} with multiple selections allowed)\nset out to out & POSIX path of f & linefeed\nend repeat\nout")
            } else {
                format!("POSIX path of (choose file with prompt \"{title}\"{types})")
            }
        }
    };
    let mut c = std::process::Command::new("osascript");
    c.args(["-e", &script]);
    run_lines(c, o.multiple)
}

#[cfg(all(unix, not(target_os = "macos")))]
fn platform_file_dialog(o: &FileDialogOpts) -> Option<String> {
    use std::process::Command;
    let title = default_title(o);
    let e = o.filter.as_deref().map(exts).unwrap_or_default();
    let fname = o.filter_name.as_deref().unwrap_or("Files");
    let spec: Vec<String> = e.iter().map(|x| format!("*.{x}")).collect();
    let filtered = !e.is_empty() && o.kind != FileDialogKind::Folder;
    if have("zenity") {
        let mut c = Command::new("zenity");
        c.args(["--file-selection", &format!("--title={title}")]);
        match o.kind {
            FileDialogKind::Save => {
                c.args(["--save", "--confirm-overwrite"]);
                if let Some(n) = &o.default_name {
                    c.arg(format!("--filename={n}"));
                }
            }
            FileDialogKind::Folder => {
                c.arg("--directory");
            }
            FileDialogKind::Open if o.multiple => {
                c.args(["--multiple", "--separator=\n"]);
            }
            FileDialogKind::Open => {}
        }
        if filtered {
            c.arg(format!("--file-filter={fname} | {}", spec.join(" ")));
        }
        run_lines(c, o.multiple)
    } else if have("kdialog") {
        let mode = match o.kind {
            FileDialogKind::Save => "--getsavefilename",
            FileDialogKind::Folder => "--getexistingdirectory",
            FileDialogKind::Open => "--getopenfilename",
        };
        let mut c = Command::new("kdialog");
        if o.multiple {
            c.args(["--multiple", "--separate-output"]);
        }
        c.arg(mode).arg(o.default_name.as_deref().unwrap_or("."));
        if filtered {
            c.arg(format!("{}|{fname}", spec.join(" ")));
        }
        c.args(["--title", title]);
        run_lines(c, o.multiple)
    } else {
        eprintln!("grail: install zenity or kdialog for file dialogs");
        None
    }
}

/// Opens a URL or file with the system's default handler.
#[cfg(target_os = "macos")]
pub fn open_url(url: &str) -> bool {
    !url.is_empty() && std::process::Command::new("open").arg(url).spawn().is_ok()
}

/// Opens a URL or file with the system's default handler.
#[cfg(all(unix, not(target_os = "macos")))]
pub fn open_url(url: &str) -> bool {
    !url.is_empty()
        && have("xdg-open")
        && std::process::Command::new("xdg-open")
            .arg(url)
            .spawn()
            .is_ok()
}

#[cfg(not(any(windows, unix)))]
fn platform_file_dialog(_o: &FileDialogOpts) -> Option<String> {
    None
}

/// Opens a URL or file with the system's default handler.
#[cfg(not(any(windows, unix)))]
pub fn open_url(_url: &str) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::join_multi;

    #[test]
    fn windows_multi_select_joins_folder_and_names() {
        let v = |s: &[&str]| s.iter().map(|x| x.to_string()).collect::<Vec<_>>();
        assert_eq!(join_multi(&v(&["C:\\a\\f.txt"])), "C:\\a\\f.txt");
        assert_eq!(join_multi(&v(&["C:\\a", "x", "y"])), "C:\\a\\x\nC:\\a\\y");
        assert_eq!(join_multi(&v(&["C:\\", "x"])), "C:\\x");
    }
}
