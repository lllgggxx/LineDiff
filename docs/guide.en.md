# LineDiff 0.12.0 for Windows x64

Run **LineDiff.exe** directly. The first launch opens a blank welcome screen in Simplified Chinese with the light theme. Click **English** in the upper right. Click the moon to use the dark theme or the sun to return to the light theme.

## Window controls

The minimize, maximize or restore, and close buttons are at the right end of the toolbar. Drag any empty space in the toolbar to move the window. Double-click it to maximize or restore. Drag an edge or corner to resize a restored window. Some toolbar buttons show only their icons in narrow windows.

Click **Close** or press **Alt+F4** to quit. If you have unsaved preview edits, LineDiff asks for confirmation. You can still identify the open project or files in the Windows task switcher.

## Appearance

After opening a repository or a pair of files, use the first two commands in the **…** menu or right-click the editor. Changing the language or theme preserves your tabs, scroll positions and preview edits. File names, code and commit messages keep their original text.

The app saves your language and theme in %LOCALAPPDATA%\LineDiff\settings.ini. Removing that file resets both preferences on the next launch. Windows file pickers, confirmation dialogs and system errors may follow your system settings.

The app icon is embedded. LineDiff.ico is an optional copy for shortcuts. It includes 11 sizes from 16 to 256 pixels.

## Recent projects and comparisons

Click the house in the toolbar or press **Alt+Home**. **Esc** returns to the previous view with open tabs and preview edits intact. A fresh installation and an empty history show only the welcome screen.

- **Recent projects** lists up to 12 local Git repositories. Click one for its working tree overview.
- **Recent comparisons** keeps up to 24 file pairs, working tree diffs and commit diffs. A pinned comparison keeps both revisions. Open items move to the top. Reversing a pair creates a separate entry.
- Click a record to switch to an open tab or reopen the comparison. Local files are read again when reopened. History uses the saved revisions. Scroll in either column or use the paging arrows.
- Click **×** on a row to remove that entry, or click **Clear history** and confirm to clear both columns. This keeps your files, commits, tabs and preferences intact. Press F5 on another window’s home screen to refresh its list.

The local file %LOCALAPPDATA%\LineDiff\recent.tsv stores paths and Git revision references only. It contains no file contents or unsaved previews. Preview images use test data.

## Compare files

Drop two files together or click **Compare files**. Select the original for the left pane, then the new file for the right pane. The **…** menu lets you swap the files. Blue highlights modifications and green highlights additions. Deletions appear gray in the light theme and dark red in the dark theme. Replacing one line counts as one deletion and one addition.

Click a scrollbar marker to jump to a change. Drag across text to select it, double-click a word, or click line numbers for whole lines. The arrows in the middle apply changes to a preview in memory. Use **Save as** to save the full left or right preview to a new file. **Ctrl+S** saves a copy of the right preview. The app never overwrites the originals. Close a tab with its × button or the middle mouse button. Closing the last local comparison brings back the welcome screen.

## Review a Git repository

Drop a trusted local repository folder or click **Open repository**. Git must be on PATH. The overview compares HEAD to local content, including staged, unstaged and non-ignored untracked changes. An initial repository without commits lists its current files. A dash means the file is excluded from line counts.

Click **History** or press **Ctrl+H**. The left pane lists commits. Select a commit to see its message and changed files on the right. Scroll either pane independently. Click **Hide details** to make more room for files. Column headings stay visible as you scroll. The folder column helps distinguish files with identical names.

Click a file to open a diff against the first parent. In both working tree and commit diffs, click **Commits** or **Changed files** (**Files** in a narrow sidebar), or press **Ctrl+Shift+H** to switch between them. Each list keeps its scroll position. The current diff, search and unsaved preview stay open.

Select a commit in the sidebar to browse its files. Click a file to open its diff. The short hash sits beside the file count. Hover over it to preview the message, author, date and revisions. Click the hash for full details. Click the current file tab to return to that file’s change list. **Ctrl+H** opens the full history view. Drag the vertical divider to resize the sidebar or double-click it to restore the default width.

In the commit list, **Pin base** holds the selected commit on the left while you choose another revision. Use **Unpin** to return to single-commit review.

Open tabs keep their individual positions and preview history for the current session. Use **Overview** or **Commit details** to return to the file list. F5 refreshes the current file or overview. Other open tabs retain their snapshots until refreshed.

## Keyboard shortcuts

| Action | Shortcut |
|---|---|
| Recent items or return to review | Alt+Home or Esc |
| Open repository or compare files | Ctrl+G or Ctrl+O |
| Open history or return to working tree | Ctrl+H or Ctrl+Shift+W |
| Switch between commits and changed files in a Git diff | Ctrl+Shift+H |
| Previous or next commit | Alt+↑ or Alt+↓ |
| Previous or next file | Alt+← or Alt+→ |
| Pin or unpin a commit | Ctrl+P |
| Toggle sidebar | Ctrl+B |
| Close tab | Ctrl+W or Ctrl+F4 |
| Switch tabs | Ctrl+Tab or Ctrl+Shift+Tab |
| Next or previous change | F7 or Shift+F7 |
| Split or unified view | Ctrl+1 or Ctrl+2 |
| Collapse or expand unchanged lines | Ctrl+K |
| Find, next match, previous match | Ctrl+F, F3, Shift+F3 |
| Copy selection or full hash in commit details | Ctrl+C |
| Zoom or reset font size | Ctrl+wheel or Ctrl+0 |
| Undo preview change or save a right-side copy | Ctrl+Z or Ctrl+S |
| Refresh or show shortcuts | F5 or F1 |

## Command line

After building from source, run these commands in the project root. The second command requires a Git checkout.

~~~powershell
.\target\release\linediff.exe .\fixtures\before.c .\fixtures\after.c
.\target\release\linediff.exe .
~~~

## Limits and build

Supports regular UTF-8 text files up to 6 MiB, 120,000 lines and 32,000 bytes per line. Binary files, UTF-16, symbolic links and submodules are outside the text viewer. Renames appear as deletions and additions. Review is local. LineDiff does not stage, commit, switch branches or synchronize remotes.

This is an unsigned Windows build written in Rust with Win32 GDI. To build the source archive, use stable Rust for Windows x64 MSVC and Visual Studio C++ Build Tools. The Windows SDK resource compiler embeds the icon. Files in fixtures are only used by tests. Third-party notices are in THIRD-PARTY-NOTICES.txt.

~~~powershell
cargo build --release --locked
cargo test --release --locked
cargo clippy --all-targets --locked -- -D warnings
~~~
