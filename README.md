# Snapz

Screen snipping for Windows, on the PrtSc key. Written in Rust.

Press PrtSc, drag a rectangle, and the snip is saved as a PNG and copied to the
clipboard. A small thumbnail appears in the corner; click it to zoom, annotate
or redact.

## Features

- Works across all monitors, on a frozen copy of the screen.
- Snips are saved to `Pictures\snapz` and copied to the clipboard.
- The thumbnail closes itself after 5 seconds unless you use it. From it you can
  copy the image and its path, show the file in its folder, move it to the
  Recycle Bin, or take a new snip.
- The viewer has zoom and pan, rectangle and ellipse outlines, and solid black
  redaction that is written into the pixels when you save.
- The background process has no window or renderer; it just waits for the key.

## Install

Download `Snapz-<version>-Setup.exe` from the
[latest release](https://github.com/anplusdre/snapz/releases/latest) and run it. It needs admin rights and
64-bit Windows 10 or later. It installs to `Program Files\Snapz`, starts Snapz and
registers a scheduled task named `Snapz` that starts it at every logon. The task runs
elevated, so that PrtSc also works while an admin window has focus.

The installer isn't code signed, so Windows SmartScreen may warn about it.

Uninstall it from Windows Settings, under installed apps. Your snips are kept.

## Build

You need Windows and [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
git clone https://github.com/anplusdre/snapz.git
cd snapz
cargo build --release
```

To try it without installing, run `target\release\snapz.exe`. It starts the PrtSc
watcher and shows the latest snip. `target\release\snapz.exe --stop` stops the watcher.

To build the installer, get [Inno Setup 6](https://jrsoftware.org/isinfo.php)
(`winget install JRSoftware.InnoSetup`), then run:

```powershell
powershell -ExecutionPolicy Bypass -File installer\build.ps1
```

The result is `target\installer\Snapz-<version>-Setup.exe`.

`install.ps1` is an older script for development installs. It runs the elevated task from
`%LOCALAPPDATA%\Programs\Snapz`, which any program running as you can write to, so
prefer the installer ([#2](https://github.com/anplusdre/snapz/issues/2)).

## Keys

| Where | Key | Action |
| --- | --- | --- |
| Anywhere | PrtSc | New snip (Alt+PrtSc is left to Windows) |
| Selecting | Space | Take the whole desktop |
| Selecting | Esc or right click | Cancel |
| Thumbnail, viewer | Ctrl+C | Copy the image and its path |
| Thumbnail, viewer | Esc | Close |
| Viewer | Wheel, `+`, `-` | Zoom |
| Viewer | `0` / `1` | Fit to window / actual size |
| Viewer | Double-click (Pan tool) | Switch between fit and actual size |
| Viewer | H / R / E / X | Pan / rectangle / ellipse / redact |
| Viewer | Ctrl+Z | Undo the last shape |
| Viewer | Ctrl+S / Ctrl+Shift+S | Save (overwrites) / save as a copy |

Copying in the viewer includes your annotations and redactions. While you have unsaved
edits only the image is copied, not the path, because the file doesn't have them yet.

## License

[MIT](LICENSE). The UI library, grail, is bundled in `vendor/grail`, also under MIT;
see its [third-party notices](vendor/grail/THIRD_PARTY_NOTICES.md). The bundled
fonts have their own licenses, in `vendor/grail/assets/fonts`.
