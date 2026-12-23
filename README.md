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

## Build and install

You need Windows and [Rust](https://rustup.rs) with the MSVC toolchain.

```powershell
git clone https://github.com/anplusdre/snapz.git
cd snapz
cargo build --release
```

To try it without installing, run `target\release\snapz.exe`. It starts the PrtSc
watcher and shows the latest snip. `target\release\snapz.exe --stop` stops the watcher.

To install, run this from an **elevated** PowerShell:

```powershell
powershell -ExecutionPolicy Bypass -File install.ps1
```

This copies the exe to `%LOCALAPPDATA%\Programs\Snapz`, adds a Start menu entry,
and registers a scheduled task named `Snapz` that starts it at logon.

The task runs **elevated**, so that PrtSc also works while an admin window has
focus. The exe is in a folder your user account can write to, so any program
running as you could replace it and gain admin rights at the next logon. If that
matters to you, run `snapz.exe` without installing it.

### Uninstall

From an elevated PowerShell:

```powershell
& "$env:LOCALAPPDATA\Programs\Snapz\snapz.exe" --stop
Unregister-ScheduledTask Snapz -Confirm:$false
```

Then delete `%LOCALAPPDATA%\Programs\Snapz` and the Snapz Start menu entry.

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

**Redacting something?** Ctrl+C and the copy button copy the original image, without
your annotations or redactions, even after you save. Saving itself puts the edited
image on the clipboard, so paste right after saving, or use the saved file.

## License

[MIT](LICENSE). The UI library, grail, is bundled in `vendor/grail`, also under MIT;
see its [third-party notices](vendor/grail/THIRD_PARTY_NOTICES.md). The bundled
fonts have their own licenses, in `vendor/grail/assets/fonts`.
