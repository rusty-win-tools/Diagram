<p align="center"><img src="docs/images/banner.svg" width="100%" alt="Rusty Diagram: Draw flowcharts, mind maps and architecture boards"></p>
<h1 align="center"><img src="docs/images/icon.svg" width="40" height="40" align="middle" alt=""> Rusty Diagram</h1>
<p align="center">
  <a href="https://github.com/rusty-win-tools/Diagram/actions/workflows/windows.yml"><img src="https://github.com/rusty-win-tools/Diagram/actions/workflows/windows.yml/badge.svg?branch=main" alt="Windows CI and release"></a>
  <a href="https://github.com/rusty-win-tools/Diagram/actions/workflows/security.yml"><img src="https://github.com/rusty-win-tools/Diagram/actions/workflows/security.yml/badge.svg?branch=main" alt="Repository security"></a>
  <a href="LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
</p>

Draw flowcharts, mind maps and architecture boards.

## Windows downloads

Choose the download that matches **Settings > System > About > System type**. No GitHub account is required.

| Your PC | Installer | Portable |
| --- | --- | --- |
| Intel or AMD (x64) | [Install x64](https://github.com/rusty-win-tools/Diagram/releases/latest/download/Diagram-windows-x64.msi) | [x64 ZIP](https://github.com/rusty-win-tools/Diagram/releases/latest/download/Diagram-windows-x64.zip) |
| Windows on Arm (ARM64) | [Install ARM64](https://github.com/rusty-win-tools/Diagram/releases/latest/download/Diagram-windows-arm64.msi) | [ARM64 ZIP](https://github.com/rusty-win-tools/Diagram/releases/latest/download/Diagram-windows-arm64.zip) |

- **Installer:** Close the app before updating. Run the MSI, then open **Rusty Diagram** from Start. It installs for your account only. Uninstall in **Settings > Apps** without removing your data or portable copies.
- **Portable:** Extract the **entire ZIP** into a new folder and run `Diagram.exe`. Keep `rusty-diagram-engine.exe`, the runtime, resources and subfolders together.

Both formats contain the WinUI 3 app, its local Rust engine, .NET and the Windows App SDK.
`Diagram.exe` alone is not a portable copy. To check the download in PowerShell, run
`Get-FileHash .\Diagram-windows-x64.msi -Algorithm SHA256`, replacing the filename with your MSI or ZIP.
Compare the hash with the entry in [SHA256SUMS.txt](https://github.com/rusty-win-tools/Diagram/releases/latest/download/SHA256SUMS.txt) from the same release.

## Using Diagram

**Start a drawing.** Open **Templates** for a blank board, an approval
flowchart, web architecture, mind map or team whiteboard. Each example is a
normal editable drawing. Starting another project replaces the open board;
cancel the discard prompt and save first to keep your work. The dot beside the
filename indicates unsaved edits. There is no autosave.

**Build and edit.**

1. On **Canvas**, pick **Add** or a shape in **Details**, then click the board.
   Use processes, start/end capsules, decisions and input/output shapes for
   flows; services and databases for systems; topics, sticky notes and plain
   text for brainstorming. Type in Details. Double-click a shape or connector
   to return to its text. Change type, font size, fill and outline/text color
   without redrawing. Labels wrap and shrink to fit; enlarge a box if a label
   ends in an ellipsis.
2. In **Select** (`V`), drag a shape to move it or drag its blue lower-right
   handle to resize it. Width and height can also be entered in Details. Pick
   **To front** or **To back** to change shape order. Shift-click to toggle
   objects; drag from empty space to enclose shapes and ink. Arrow keys move a
   selection by one unit, Shift+arrow by 20. **Arrange** lays out all shapes
   in a grid or follows links down or across. It leaves ink in place.
3. Choose **Connect** (`C`), then click two different shapes in order or drag
   from one to the other. Attachments follow moves and resizes. Use Select on
   the line to add a caption, reverse its direction, change its color or toggle
   an arrowhead or right-angle bends. Lines do not route around other shapes.
4. **Pen** (`P`) draws freehand over the board. Choose color and width in
   Details. In Select, click a stroke to edit or remove it. Escape cancels a
   gesture or returns to Select. **Pan** or drag with the middle/right button
   or Space held down. Scroll to zoom under the pointer, click the percentage
   for 100%, or use **Fit** (`F`). Grid lines and 20-unit snapping are separate
   view controls; neither is printed into the artwork.

When not typing, use `Ctrl+A` to select all, `Ctrl+C` / `Ctrl+V` for the
in-app copy buffer, `Ctrl+D` to duplicate, and Delete to remove. Copying both
endpoint shapes includes their connectors. Deleting a shape removes attached
lines. `Ctrl+Z` undoes and `Ctrl+Y` redoes (up to 48 edits in memory).

**Files and sharing.** Use `Ctrl+N` for a new board, `Ctrl+O` to open,
`Ctrl+S` to save or `Ctrl+Shift+S` to save a separate copy. Drop one
`.diagram` file, reopen one from Worksets or send it from Rusty Hub. The
editable format is version 1 UTF-8 JSON with shapes, links and pen paths.
Invalid references, sizes, positions and versions are rejected without
replacing the open drawing. Limits: 12 MiB per file, 1,024 shapes, 2,048 links,
2,048 strokes, 100,000 ink points and 256 KiB of text. Coordinates are bounded
to ±50,000. Saves replace the selected target after writing a sibling file.

**Project & export** writes the whole drawing on white with a 24-unit border.
SVG keeps vector lines and text; PNG rasterizes at 1–4×, up to 8,192 pixels
per edge and 32 megapixels. Use SVG for larger boards. Exporting doesn't save
the editable project. Fonts are not embedded in SVG; layout and glyph coverage
can differ by viewer. PNG uses available Windows UI fonts and a bundled
fallback. SVG, PNG and third-party diagram formats are not project inputs.

Drawing and export run locally, without uploads or account sign-in. Drawings,
undo history and copied shapes live in memory until you save or close the
project. The app stores appearance, a session lock and any saved Worksets under
`%LOCALAPPDATA%\Rusty\Diagram.WinUI`. Drawing files and exports go where you choose.

## App updates

**App updates > Check for updates** compares this copy with the latest stable release on GitHub.
Turn on **Check automatically** for daily checks while the app is open and an in-app notice for each new version.
Checks are optional and off by default. They request only this app's public release address, never upload
your files or install anything. Check preferences and results are saved locally.

## Worksets and offline guide

Open **Worksets** from the sidebar or press **Ctrl+Alt+J**. Search page names,
saved worksets and the built-in guide. Press Enter to open the first matching page.
Choose **Build**, add pages in the order you use them, rearrange the steps and
save a named workset. Reopen it under **Saved** and choose a step to go there.
Press **Ctrl+Alt+J** again to pick up at the next step. A step changes the view;
it never automatically runs a command. Up to 24 worksets are stored locally in
`worksets.txt` alongside appearance settings.

To reuse inputs, drop them into the app first. **Attach last drop** adds up to
64 local paths to a draft. Saving records the paths in plain text, not the files
or unsaved changes. Review the list and use **Open inputs in this view** to send
it through the normal drop handler. Existing format and item limits still apply.
Removing a workset never removes source files.

## WinUI 3 and local builds

The Windows downloads use WinUI 3 and a local Rust engine. Settings and
Worksets live in `%LOCALAPPDATA%\Rusty\Diagram.WinUI`, separate from the classic app.

For a framework-dependent build, use the .NET 10 SDK, Windows App Runtime 2, stable Rust
for MSVC, Visual C++ tools and the Windows SDK:

```powershell
dotnet build .\winui\RustyDiagram.csproj -c Release -r win-x64 -p:Platform=x64
cargo test --locked --release --manifest-path .\winui\engine\Cargo.toml
```

Open `Diagram.exe` in the build output. Keep `rusty-diagram-engine.exe` and
the other output files beside it. Press **Ctrl+Alt+J** for Worksets and help.

For a self-contained build, run `.\release.ps1` from the repository root.
It checks the Rust engine, publishes the WinUI project and verifies the ZIP
under `dist`. The root Cargo project also contains the classic interface.
GitHub Actions builds x64 and ARM64, checks the installers against the ZIPs,
and publishes both formats and checksums only for the PR merge at the tip of `main`.

## Build

Use stable Rust with the MSVC toolchain, Visual Studio C++ build tools and the Windows SDK. Run `cargo test --locked` and `cargo clippy --locked --all-targets -- -D warnings`.

For a native WinUI build, run `.\release.ps1 -Architecture x64` or `.\release.ps1 -Architecture arm64` with the corresponding Rust target and MSVC libraries installed. Run tests on the target architecture when cross-compiling.

### Build the Windows installer

From the repository root in PowerShell 7.3 or later, with the .NET 10 SDK:

```powershell
.\release.ps1 -Architecture x64
.\installer\build.ps1 -Architecture x64
```

Use `arm64` in both commands for Windows on Arm. The installer script restores WiX 5.0.2
in a temporary folder and checks every installed file against the ZIP before writing
the MSI to `dist`.
