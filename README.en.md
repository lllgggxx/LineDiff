# LineDiff

**[Download for Windows x64](https://github.com/lllgggxx/LineDiff/releases/latest/download/LineDiff-Windows-x64.zip)** · [Release notes and SHA-256](https://github.com/lllgggxx/LineDiff/releases/latest)

Extract the ZIP and run `LineDiff.exe`. No installation or compilation is required. Click **English** on the welcome screen. Git on PATH is needed only for repository review. The current build is unsigned, so Windows may show a security warning.

[简体中文](README.md) · [User guide and shortcuts](docs/guide.en.md) · [Project notices](NOTICE.md) · [MIT](LICENSE)

LineDiff is a native Windows x64 diff viewer built with Rust and Win32. Drop in two files to compare them side by side, or open a local Git repository to go from a project overview to the lines that changed.

![A split diff with inline highlights and a list of changed files](docs/images/diff.png)

## Review a change

1. **Start with the scope.** The working tree overview lists files and line counts relative to HEAD. In History, select a commit to see its message, author and changed files.
2. **Read the code.** Click a file to open its own tab. Jump between changes with `F7` and `Shift+F7`. Press `Ctrl+K` to fold unchanged sections, or switch between split and unified views.
3. **Trace a change.** Press `Ctrl+Shift+H` to switch between commits and files. Selecting a commit leaves the current diff open. Hover over the short hash next to the file count for a preview, or click it for details. Pin a base in the commit list to compare two revisions.

![Commit details and changed files in the English dark theme](docs/images/history.png)

Switch between English and Simplified Chinese or light and dark themes at any time. Screenshots use a fictional thermometer project. Commit messages stay in their original language.

## Run from source

Install stable Rust for Windows x64 MSVC, Visual Studio C++ Build Tools and the Windows SDK. Repository mode also requires Git on PATH. In PowerShell, run these commands from the project root.

~~~powershell
cargo build --release --locked
.\target\release\linediff.exe .\fixtures\before.c .\fixtures\after.c
~~~

Launch `target\release\linediff.exe` without arguments for the welcome screen. Click **English** in the top right. From a Git checkout, run `.\target\release\linediff.exe .` to open its working tree.

## Files and privacy

- The center arrows change an in-memory preview. **Save as** writes the entire selected side to a new file. LineDiff leaves the originals intact and does not stage or commit changes.
- Language and theme settings live in `%LOCALAPPDATA%\LineDiff\settings.ini`. The adjacent `recent.tsv` stores paths and Git revisions. Remove individual items or clear the list on the welcome screen.
- Open only trusted repositories. LineDiff invokes your local Git client. The viewer handles regular UTF-8 text files up to 6 MiB, 120,000 lines and 32,000 bytes per line. Renames appear as deletions and additions.

## Development and license

`src/model.rs` reads files, queries Git and computes diffs. `src/jobs.rs` handles background reads. `src/tabs.rs` keeps per-tab state. `src/view/` draws the sidebar, overview and welcome screen. Tests exercise the Win32 interface off screen.

~~~powershell
cargo fmt --check
cargo clippy --all-targets --locked -- -D warnings
cargo test --release --locked
~~~

LineDiff is an independent project licensed under [MIT](LICENSE) and has no affiliation with JetBrains. Read the [project notices](NOTICE.md) and [third-party licenses](THIRD-PARTY-NOTICES.txt).
