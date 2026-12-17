#![windows_subsystem = "windows"]
#![allow(unsafe_op_in_unsafe_fn)]
//! LineDiff's Win32 entry point. The window thread owns the tab state,
//! input handling and GDI objects. Workers return owned Git/file data via
//! channels and never access a window or a drawing surface.
use std::{
    cell::RefCell,
    ffi::OsString,
    os::windows::ffi::OsStringExt,
    path::PathBuf,
    ptr::{null, null_mut},
};
use windows_sys::Win32::{
    Foundation::*,
    Graphics::Gdi::*,
    System::{Com::*, DataExchange::*, LibraryLoader::*, Memory::*},
    UI::{
        Controls::Dialogs::*, HiDpi::*, Input::KeyboardAndMouse::*, Shell::*,
        WindowsAndMessaging::*,
    },
};
#[macro_use]
mod prefs;
use prefs::{dark, english, tr};
mod aa;
mod find;
mod frame;
mod jobs;
mod model;
mod navigator;
mod popup;
mod recent;
use recent::{Recent, Recents};
mod selection;
mod tabs;
use jobs::{Loader, Query};
use selection::{Pos, Selection, advance};
use std::{sync::Arc, time::Instant};
use tabs::{Closing, Tab};
mod view;
use model::*;
use view::*;
fn wide(t: &str) -> Vec<u16> {
    t.encode_utf16().chain(Some(0)).collect()
}
fn path(v: &[u16]) -> PathBuf {
    OsString::from_wide(v.split(|c| *c == 0).next().unwrap()).into()
}
unsafe fn picker(h: HWND, title: &str, save: bool) -> Option<PathBuf> {
    let mut buf = vec![0u16; 32768];
    let t = wide(title);
    let filter = wide(tr("所有文件\0*.*\0", "All files\0*.*\0"));
    let mut of = OPENFILENAMEW {
        lStructSize: size_of::<OPENFILENAMEW>() as _,
        hwndOwner: h,
        lpstrFile: buf.as_mut_ptr(),
        nMaxFile: 32768,
        lpstrTitle: t.as_ptr(),
        lpstrFilter: filter.as_ptr(),
        Flags: OFN_EXPLORER
            | OFN_NOCHANGEDIR
            | OFN_PATHMUSTEXIST
            | if save {
                OFN_OVERWRITEPROMPT
            } else {
                OFN_FILEMUSTEXIST
            },
        ..Default::default()
    };
    let ok = if save {
        GetSaveFileNameW(&mut of)
    } else {
        GetOpenFileNameW(&mut of)
    };
    (ok != 0).then(|| path(&buf))
}
unsafe fn folder(h: HWND) -> Option<PathBuf> {
    let mut buf = [0u16; 512];
    let t = wide(tr("选择 Git 仓库目录", "Select a Git repository"));
    let p = SHBrowseForFolderW(&BROWSEINFOW {
        hwndOwner: h,
        lpszTitle: t.as_ptr(),
        ulFlags: BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE | BIF_EDITBOX,
        ..Default::default()
    });
    if p.is_null() {
        return None;
    }
    let ok = SHGetPathFromIDListW(p, buf.as_mut_ptr());
    CoTaskMemFree(p.cast());
    (ok != 0).then(|| path(&buf))
}
unsafe fn copy(h: HWND, text: &str) {
    let text = wide(text);
    let mem = GlobalAlloc(GMEM_MOVEABLE, 2 * text.len());
    if mem.is_null() {
        return;
    }
    let ptr = GlobalLock(mem) as *mut u16;
    if ptr.is_null() {
        GlobalFree(mem);
        return;
    }
    ptr.copy_from_nonoverlapping(text.as_ptr(), text.len());
    GlobalUnlock(mem);
    if OpenClipboard(h) != 0 {
        EmptyClipboard();
        let ok = SetClipboardData(13, mem);
        CloseClipboard();
        if !ok.is_null() {
            return;
        }
    }
    GlobalFree(mem);
}
unsafe fn msg(h: HWND, s: &str) {
    MessageBoxW(
        h,
        wide(prefs::notice(s)).as_ptr(),
        wide("LineDiff").as_ptr(),
        MB_OK | MB_ICONINFORMATION,
    );
}
fn down(v: u16) -> bool {
    unsafe { GetKeyState(v as _) < 0 }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Act {
    WinMin,
    WinMax,
    WinClose,
    BlockDrag,
    StartPage,
    Reopen(usize),
    Forget(usize),
    ClearRecent,
    RecentPage(usize, bool),
    Language,
    Theme,
    Pin,
    Commits,
    ShowLog,
    ShowFiles,
    Inspect(usize),
    InspectedDetails,
    Overview,
    CopyHash,
    CopyMessage,
    Worktree,
    Commit(usize),
    Older,
    Newer,
    PrevCommit,
    NextCommit,
    ToggleSide,
    Divider,
    ToggleDetails,
    LogScroll,
    FileScroll,
    ResetZoom,
    Prev,
    Next,
    PrevFile,
    NextFile,
    Edit,
    Fold,
    Split,
    Unified,
    Menu,
    File(usize),
    SelectTab(usize),
    CloseTab(usize),
    CloseOthers(usize),
    CloseTabs,
    TabMenu(usize),
    TabList,
    CycleTab(bool),
    Apply(usize, usize),
    VScroll(usize),
    Stripe(usize),
    Jump(usize),
    HScroll,
    Text(usize, usize),
    Line(usize, usize),
    All,
    Open,
    Repo,
    Refresh,
    Undo,
    Save(usize),
    Copy,
    Find,
    FindStep(bool),
    FindSide,
    FindClose,
    Help,
    Zoom(i32),
    Home,
    End,
    Flip,
    Nothing,
}
use Act::*;
struct App {
    maximized: bool,
    recents: Recents,
    tabs: Vec<Tab>,
    current_tab: Option<usize>,
    tab_first: usize,
    awaiting_file: bool,
    session: Arc<Session>,
    loader: Loader,
    nav: navigator::Navigator,
    surfaces: Option<Surfaces>,
    epoch: u64,
    hidden: bool,
    log_top: i32,
    log_count: i32,
    overview_scroll: i32,
    compact_details: bool,
    log_rail: Rail,
    file_rail: Rail,
    file_count: i32,
    side_width: i32,
    dest: i32,
    motion: Option<(Instant, i32, u64)>,
    drag_origin: (i32, i32),
    highlight: Option<Instant>,
    doc: Doc,
    index: usize,
    active: Option<usize>,
    fold: bool,
    unified: bool,
    zoom: i32,
    scroll: i32,
    horiz: i32,
    list: i32,
    max: i32,
    max_x: i32,
    page: i32,
    sidebar: i32,
    clip_end: i32,
    hover: Act,
    hits: Vec<(RECT, Act)>,
    drag: Act,
    selection: Option<Selection>,
    cell: i32,
    visible_cols: i32,
    search: find::FindBar,
    history: Vec<(usize, String, bool)>,
    dirty: [bool; 2],
    font: String,
    rails: [Rail; 3],
    pressed: Act,
    wheel: [i32; 6],
    armed: bool,
    tracking: bool,
    commit_tip: bool,
}
impl App {
    fn new(session: Session) -> Self {
        let current_tab = matches!(session.source, Source::Pair(..)).then_some(0);
        let doc = current_tab.map_or_else(Doc::default, |i| Doc::load(&session, i, false));
        let mut recents = Recents::new();
        if (session.in_repo() || !doc.label[0].is_empty())
            && let Some(r) = Recent::from_session(&session, current_tab)
        {
            recents.add(r);
        }
        let session = Arc::new(session);
        let tabs = current_tab
            .map(|_| Tab::new(session.clone(), 0))
            .into_iter()
            .collect();
        Self {
            maximized: false,
            recents,
            tabs,
            current_tab,
            tab_first: 0,
            awaiting_file: false,
            session,
            loader: Loader::new(),
            nav: navigator::Navigator::default(),
            surfaces: None,
            epoch: 0,
            hidden: false,
            log_top: 0,
            log_count: 1,
            overview_scroll: 0,
            compact_details: false,
            log_rail: Rail::default(),
            file_rail: Rail::default(),
            file_count: 1,
            side_width: 0,
            dest: 0,
            motion: None,
            drag_origin: (0, 0),
            highlight: None,
            doc,
            index: 0,
            active: None,
            fold: false,
            unified: false,
            zoom: 0,
            scroll: 0,
            horiz: 0,
            list: 0,
            max: 0,
            max_x: 0,
            page: 1,
            sidebar: 0,
            clip_end: 0,
            hover: Nothing,
            hits: vec![],
            drag: Nothing,
            selection: None,
            cell: 8,
            visible_cols: 1,
            search: find::FindBar::new(),
            history: vec![],
            dirty: [false; 2],
            font: mono(),
            rails: Default::default(),
            pressed: Nothing,
            wheel: [0; 6],
            armed: false,
            tracking: false,
            commit_tip: false,
        }
    }
    fn at_home(&self) -> bool {
        self.recents.overlay || (self.current_tab.is_none() && !self.session.in_repo())
    }
    fn title(&self) -> String {
        if self.at_home() {
            return "LineDiff".into();
        }
        let tag = match &self.session.source {
            Source::Pair(a, b) => format!(
                "{} - {} ({})",
                a.file_name().unwrap_or_default().to_string_lossy(),
                b.file_name().unwrap_or_default().to_string_lossy(),
                a.parent().unwrap_or(std::path::Path::new("")).display()
            ),
            Source::Repo(root, _) => {
                if let Some(c) = self.session.selected() {
                    format!("{}   ·   {}  {}", root.display(), c.short(), c.title())
                } else {
                    loc!(
                        "{}  ·  HEAD ↔ 工作区",
                        "{}  ·  HEAD ↔ Working tree",
                        root.display()
                    )
                }
            }
            Source::Empty => return "LineDiff".into(),
        };
        format!(
            "{}{}    —    LineDiff",
            if self.tabs.iter().enumerate().any(|(i, _)| self.tab_dirty(i)) {
                "* "
            } else {
                ""
            },
            tag
        )
    }
    fn hit(&self, x: i32, y: i32) -> Act {
        self.hits
            .iter()
            .rev()
            .find(|(r, _)| x >= r.left && x < r.right && y >= r.top && y < r.bottom)
            .map_or(Nothing, |i| match i.1 {
                Stripe(side) => self
                    .surfaces
                    .as_ref()
                    .and_then(|s| s.marker(side, y - HEADER))
                    .map_or(
                        if self.rails[side].range > 0 {
                            VScroll(side)
                        } else {
                            Nothing
                        },
                        Jump,
                    ),
                a => a,
            })
    }
    fn clear(&mut self) {
        self.awaiting_file = false;
        self.highlight = None;
        self.scroll = 0;
        self.dest = 0;
        self.motion = None;
        self.epoch += 1;
        self.hits.clear();
        self.drag = Nothing;
        self.pressed = Nothing;
        self.horiz = 0;
        self.wheel = [0; 6];
        self.active = None;
        self.selection = None;
        self.history.clear();
        self.dirty = [false; 2];
        self.hover = Nothing;
    }
    fn visible_file(&mut self) {
        let i = self.index as i32;
        self.list = self.list.min(i).max(i - self.file_count + 1).max(0)
    }

    fn lh(&self) -> i32 {
        24 + self.zoom * 3 / 2
    }
    fn animate(&mut self, to: i32) {
        let target = to.clamp(0, self.max);
        self.dest = target;
        let distance = (target - self.scroll).abs();
        if distance == 0 {
            self.motion = None;
            return;
        }
        // Bound the travel on a long jump rather than scrolling through thousands of rows.
        let limit = self.lh() * self.page.clamp(5, 18);
        if distance > limit {
            self.scroll = target + (self.scroll - target).signum() * limit;
        }
        self.motion = Some((
            Instant::now(),
            self.scroll,
            if distance > self.lh() * 5 { 175 } else { 110 },
        ));
    }
    fn move_by(&mut self, d: i32) {
        self.active = None;
        self.animate(self.dest.saturating_add(d))
    }
    // Preserve fractional deltas and keep trackpad inertia independent of the
    // wheel animation. Zoom and the two repository lists have separate remainders.
    fn wheel_delta(&mut self, axis: usize, raw: i32, unit: i32) -> i32 {
        let sum = self.wheel[axis] + raw * unit;
        self.wheel[axis] = sum % 120;
        sum / 120
    }
    fn wheel_scroll(&mut self, raw: i32) {
        let d = self.wheel_delta(0, -raw, self.lh() * 3);
        if raw % 120 == 0 {
            self.move_by(d)
        } else {
            self.active = None;
            self.motion = None;
            self.scroll = (self.scroll + d).clamp(0, self.max);
            self.dest = self.scroll;
        }
    }
    fn step(&mut self, next: bool) {
        let n = self.doc.blocks.len();
        if n == 0 {
            return;
        }
        let idx = if let Some(i) = self.active {
            if next { (i + 1) % n } else { (i + n - 1) % n }
        } else {
            let p = self
                .doc
                .blocks
                .partition_point(|b| b.start[self.unified as usize] * self.lh() < self.scroll);
            if next { p % n } else { (p + n - 1) % n }
        };
        self.jump(idx)
    }
    fn jump(&mut self, idx: usize) {
        if idx >= self.doc.blocks.len() {
            return;
        }
        self.active = Some(idx);
        self.highlight = Some(Instant::now());
        let goal = self.jump_pos(idx) * self.lh();
        self.animate(goal - self.lh() * (self.page / 4).clamp(2, 7));
        self.selection = None
    }
    // Invert the per-pane scroll mapping for thumb drags and search jumps.
    fn master_at(&self, k: usize, target: i32) -> i32 {
        if self.unified || target <= 0 {
            return target.clamp(0, self.max);
        }
        let (mut lo, mut hi) = (0, self.max);
        while lo < hi {
            let mid = (lo + hi) / 2;
            if scroll_map(&self.doc.blocks, mid, self.lh())[k] < target {
                lo = mid + 1
            } else {
                hi = mid
            }
        }
        lo
    }
    fn scroll_to(&mut self, x: i32, y: i32) {
        let (at, base) = self.drag_origin;
        match self.drag {
            VScroll(k) => {
                let rail = self.rails[k];
                let target = rail.drag(base, y - at);
                if target != rail.value {
                    self.scroll = if target == rail.range {
                        self.max
                    } else {
                        self.master_at(k, target)
                    };
                }
                self.dest = self.scroll;
                self.motion = None;
                self.active = None
            }
            HScroll => self.horiz = self.rails[2].drag(base, x - at),
            Divider if x != at || self.side_width != 0 => {
                self.side_width = (base + x - at).clamp(232, 560)
            }
            LogScroll => self.log_top = self.log_rail.drag(base, y - at),
            FileScroll => self.list = self.file_rail.drag(base, y - at),
            _ => {}
        }
    }
    fn selected_file(&self) -> Option<usize> {
        self.current_tab.map(|_| self.index)
    }
    fn selected_commit(&self) -> Option<usize> {
        match self.loader.pending {
            Some(Query::Select(i)) => Some(i),
            _ => self.session.chosen,
        }
    }
    unsafe fn arm(&mut self, h: HWND) {
        if !self.armed {
            self.armed = SetTimer(h, 1, 12, None) != 0;
        }
    }
    unsafe fn request(&mut self, h: HWND, query: Query) {
        if matches!(query, Query::Refresh)
            && let Some(i) = self.current_tab
            && !self.permit_close(h, Closing::One(i))
        {
            return;
        }
        self.close_find(h);
        self.nav.cancel();
        let context = if matches!(query, Query::Pin) {
            self.file_context()
        } else {
            &self.session
        };
        let context = context.clone();
        self.loader
            .queue(query, context, self.selected_file(), self.fold);
        self.arm(h);
    }
    /// Poll the sidebar and editor independently. A completed log request
    /// may update the navigation pane but must not replace an open document.
    unsafe fn tick(&mut self, h: HWND) {
        self.poll_navigator(h);
        let loading_file = matches!(self.loader.pending, Some(Query::File(_)));
        let refreshing = matches!(self.loader.pending, Some(Query::Refresh));
        let opening = matches!(self.loader.pending, Some(Query::Open(_) | Query::Reopen(_)));
        if let Some(result) = self.loader.poll() {
            InvalidateRect(h, null(), 0);
            match result {
                Ok(v) => {
                    if opening {
                        self.recents.overlay = false;
                    }
                    self.accept_loaded(h, v, refreshing, loading_file);
                    if opening || loading_file {
                        self.remember_current();
                    }
                    SetWindowTextW(h, wide(&self.title()).as_ptr());
                }
                Err(e) => {
                    self.cancel_file_load();
                    msg(h, &e)
                }
            }
        }
        if let Some((start, from, ms)) = self.motion {
            let t = (start.elapsed().as_secs_f64() * 1000. / ms as f64).min(1.);
            self.scroll = self.dest + ((from - self.dest) as f64 * (1. - t).powi(3)).round() as i32;
            if t >= 1. || self.scroll == self.dest {
                self.motion = None;
                self.scroll = self.dest
            }
        }
        if self
            .highlight
            .is_some_and(|t| t.elapsed().as_millis() > 380)
        {
            self.highlight = None
        }
        if self.loader.pending.is_none()
            && self.nav.pending().is_none()
            && self.motion.is_none()
            && self.highlight.is_none()
        {
            KillTimer(h, 1);
            self.armed = false;
        }
    }
    fn cancel_file_load(&mut self) {
        if self.awaiting_file {
            self.doc.message = "已取消读取，点击标签可重新打开".into();
        }
    }
    unsafe fn open(&mut self, h: HWND, p: &[PathBuf]) {
        self.request(h, Query::Open(p.to_vec()))
    }
    fn remember_current(&mut self) {
        if (self.current_tab.is_none() || !self.doc.label[0].is_empty())
            && let Some(r) = Recent::from_session(&self.session, self.selected_file())
        {
            self.recents.add(r);
        }
    }
    fn reset_home_hits(&mut self) {
        self.hits.clear();
        self.hover = Nothing;
        self.pressed = Nothing;
        self.epoch += 1;
    }
    unsafe fn action(&mut self, h: HWND, a: Act) {
        self.commit_tip = false;
        if matches!(a, WinMin | WinMax | WinClose) {
            frame::command(h, a);
            return;
        }
        if self.at_home()
            && !matches!(
                a,
                StartPage
                    | Reopen(_)
                    | Forget(_)
                    | ClearRecent
                    | RecentPage(..)
                    | Language
                    | Theme
                    | Repo
                    | Open
                    | Menu
                    | Help
                    | Nothing
                    | Refresh
            )
        {
            return;
        }
        if self.loader.pending.is_some() && matches!(a, Apply(..) | Undo | Save(_) | Pin) {
            return;
        }
        if matches!(a, Fold | Split | Unified | Apply(..) | Undo | Open | Repo) {
            self.close_find(h)
        }
        match a {
            StartPage => {
                self.nav.cancel();
                self.close_find(h);
                if self.loader.pending.is_some() {
                    self.loader.cancel();
                    self.cancel_file_load();
                }
                if self.recents.overlay {
                    self.recents.overlay = false;
                } else {
                    self.recents.overlay = self.session.in_repo() || self.current_tab.is_some();
                    self.recents.reload();
                    self.recents.offset = [0; 2];
                }
                self.reset_home_hits();
            }
            Reopen(i) if self.at_home() => {
                if let Some(item) = self.recents.items.get(i).cloned() {
                    if let Some(tab) = self.recent_tab(&item) {
                        self.recents.overlay = false;
                        self.activate_tab(h, tab);
                        if !self.awaiting_file {
                            self.remember_current();
                        }
                        self.reset_home_hits();
                    } else {
                        self.request(h, Query::Reopen(item));
                    }
                }
            }
            Forget(i) if self.at_home() && self.loader.pending.is_none() => {
                self.recents.remove(i);
                self.reset_home_hits();
            }
            ClearRecent if self.at_home() && self.loader.pending.is_none() => {
                let prompt = tr(
                    "清空最近项目和最近对比的全部记录？\n\n原文件、Git 提交和已打开的标签都会保留。",
                    "Clear all recent projects and comparisons?\n\nYour files, Git commits and open tabs will be kept.",
                );
                if MessageBoxW(
                    h,
                    wide(prompt).as_ptr(),
                    wide(tr("清空历史记录", "Clear history")).as_ptr(),
                    MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
                ) == IDYES
                {
                    self.recents.clear();
                    self.reset_home_hits();
                }
            }
            RecentPage(col, back) if self.at_home() => {
                let size = self.recents.visible.max(1) as i32;
                self.recents.scroll(col, if back { -size } else { size });
                self.reset_home_hits();
            }
            Refresh if self.at_home() => {
                self.recents.reload();
                self.reset_home_hits();
            }
            Language | Theme => {
                self.close_find(h);
                prefs::toggle(a);
                prefs::window_theme(h);
                self.surfaces = None;
                self.hits.clear();
                self.hover = Nothing;
                self.epoch += 1;
                if a == Language {
                    self.translate_tabs();
                    SetWindowTextW(h, wide(&self.title()).as_ptr());
                }
                if let Err(e) = prefs::save() {
                    msg(
                        h,
                        &format!(
                            "{}\n{e}",
                            tr(
                                "本次设置仅在当前窗口有效。",
                                "These settings apply to this window only."
                            )
                        ),
                    );
                }
            }
            Find => self.open_find(h),
            FindClose => self.close_find(h),
            FindStep(back) => self.find_next(h, back),
            FindSide => {
                self.search.side = 1 - self.search.side;
                self.selection = None;
                self.update_find(h);
                SetFocus(self.search.field);
            }
            Repo => {
                if let Some(p) = folder(h) {
                    self.open(h, &[p])
                }
            }
            Open => {
                if let Some(l) = picker(
                    h,
                    tr(
                        "选择左侧文件 · 原版本",
                        "Select the original file for the left pane",
                    ),
                    false,
                ) && let Some(r) = picker(
                    h,
                    tr(
                        "选择右侧文件 · 新版本",
                        "Select the new file for the right pane",
                    ),
                    false,
                ) {
                    self.open(h, &[l, r])
                }
            }
            Pin => {
                if self.file_context().selected().is_some() {
                    self.request(h, Query::Pin)
                }
            }
            Refresh if self.current_tab.is_some() || self.session.in_repo() => {
                self.request(h, Query::Refresh)
            }
            ShowLog | ShowFiles => self.switch_list(h, a == ShowLog),
            Inspect(i) => self.inspect_commit(h, i),
            InspectedDetails => self.show_overview(h, self.file_context().clone()),
            Overview => self.show_overview(h, self.session.clone()),
            ToggleDetails if self.history_list() => {
                self.compact_details = !self.compact_details;
                self.scroll = 0;
                self.dest = 0;
                self.motion = None;
                self.epoch += 1;
                self.hits.clear();
            }
            CopyHash | CopyMessage => {
                if let Some(c) = self.session.selected() {
                    if a == CopyHash {
                        copy(h, &c.id)
                    } else {
                        copy(h, &c.message.replace("\r\n", "\n").replace('\n', "\r\n"))
                    }
                }
            }
            Commits => {
                if self.session.in_repo() {
                    if self.session.chosen.is_none() {
                        self.request(h, Query::History(0))
                    } else {
                        self.hidden = false;
                        self.action(h, Overview)
                    }
                } else {
                    self.action(h, Repo)
                }
            }
            Worktree => {
                if self.session.in_repo() {
                    self.request(h, Query::Worktree)
                }
            }
            Commit(i) => {
                if Some(i) == self.session.chosen {
                    self.action(h, Overview)
                } else if i < self.session.log.len() {
                    self.request(h, Query::Select(i))
                }
            }
            PrevCommit => {
                if let Some(i) = self.selected_commit() {
                    if i > 0 {
                        self.action(h, Commit(i - 1))
                    } else if self.session.page > 0 {
                        self.request(h, Query::BackPage)
                    }
                }
            }
            NextCommit => {
                if let Some(i) = self.selected_commit() {
                    if i + 1 < self.session.log.len() {
                        self.action(h, Commit(i + 1))
                    } else {
                        self.action(h, Older)
                    }
                }
            }
            Older | Newer if self.git_diff() && self.nav.log => self.browse_page(h, a == Older),
            Older => {
                if self.session.more {
                    self.request(h, Query::History(self.session.page + 1))
                }
            }
            Newer => {
                if self.session.page > 0 {
                    self.request(h, Query::History(self.session.page - 1))
                }
            }
            File(i) => self.open_file_tab(h, i),
            PrevFile => self.action(
                h,
                File(self.sidebar_file().map_or(0, |i| i.saturating_sub(1))),
            ),
            NextFile => self.action(h, File(self.sidebar_file().map_or(0, |i| i + 1))),
            SelectTab(i) => self.activate_tab(h, i),
            CloseTab(i) => self.close_tabs(h, Closing::One(i)),
            CloseOthers(i) => self.close_tabs(h, Closing::Others(i)),
            CloseTabs => self.close_tabs(h, Closing::All),
            CycleTab(back) => self.cycle_tab(h, back),
            TabList => self.tab_list(h),
            ToggleSide => self.hidden = !self.hidden,
            Jump(i) => self.jump(i),
            Next | Prev => self.step(a == Next),
            Fold | Split | Unified => {
                if self.loader.pending.is_some() || a == Fold && self.doc.label[0].is_empty() {
                    return;
                }
                let near = self.active.or_else(|| {
                    if self.doc.blocks.is_empty() {
                        None
                    } else {
                        Some(
                            self.doc
                                .blocks
                                .partition_point(|b| {
                                    b.start[self.unified as usize] * self.lh() < self.scroll
                                })
                                .min(self.doc.blocks.len() - 1),
                        )
                    }
                });
                let diff = near
                    .map(|i| self.jump_pos(i) * self.lh() - self.scroll)
                    .unwrap_or(0);
                if a == Fold && !self.doc.label[0].is_empty() {
                    self.fold = !self.fold;
                    self.doc.refold(self.fold)
                } else {
                    self.unified = a == Unified
                }
                self.epoch += 1;
                self.scroll = near
                    .filter(|i| *i < self.doc.blocks.len())
                    .map_or(self.scroll, |i| {
                        (self.jump_pos(i) * self.lh() - diff.min(self.lh() * self.page)).max(0)
                    });
                self.dest = self.scroll;
                self.motion = None;
                self.selection = None;
                self.hits.clear();
            }
            Apply(idx, k) => {
                if idx < self.doc.blocks.len() {
                    self.epoch += 1;
                    self.hits.clear();
                    self.motion = None;
                    let old = self.doc.apply(idx, k, self.fold);
                    self.history.push((k, old, self.dirty[k]));
                    self.dirty[k] = true;
                    while self.history.len() > 40
                        || self.history.iter().map(|x| x.1.len()).sum::<usize>() > 32 * 1024 * 1024
                    {
                        self.history.remove(0);
                    }
                    self.active = None;
                    self.selection = None;
                }
            }
            Undo => {
                if let Some((k, old, dirty)) = self.history.pop() {
                    self.epoch += 1;
                    self.hits.clear();
                    self.motion = None;
                    self.doc.data[k] = old;
                    self.doc.build(self.fold);
                    self.dirty[k] = dirty;
                    self.selection = None;
                    self.active = None
                }
            }
            Save(k) => {
                if !self.doc.label[k].is_empty()
                    && let Some(p) = picker(
                        h,
                        tr(
                            "另存为新文件 · 不覆盖已有文件",
                            "Save a copy with a new name",
                        ),
                        true,
                    )
                {
                    match self.doc.export(k, &p) {
                        Ok(()) => {
                            self.dirty[k] = false;
                            for t in &mut self.history {
                                if t.0 == k {
                                    t.2 = true
                                }
                            }
                        }
                        Err(e) => msg(h, &e),
                    }
                }
            }
            All => self.select_all(),
            Copy => {
                if let Some(sel) = self.selection.filter(|s| !s.empty()) {
                    copy(h, &sel.text(&self.doc, self.unified))
                }
            }
            Flip => {
                if let Source::Pair(l, r) = &self.session.source {
                    self.open(h, &[r.clone(), l.clone()])
                }
            }
            Menu | Edit | TabMenu(_) => {
                let mut items = vec![
                    (
                        Repo,
                        tr("打开 Git 仓库\tCtrl+G", "Open Git repository\tCtrl+G"),
                    ),
                    (Open, tr("对比两个文件\tCtrl+O", "Compare files\tCtrl+O")),
                    (
                        CloseTab(self.current_tab.unwrap_or(usize::MAX)),
                        tr("关闭当前对比\tCtrl+W", "Close current tab\tCtrl+W"),
                    ),
                    (CloseTabs, tr("关闭所有对比", "Close all tabs")),
                    (Refresh, tr("刷新\tF5", "Refresh\tF5")),
                    (Find, tr("查找…\tCtrl+F", "Find…\tCtrl+F")),
                    (Commits, tr("提交历史\tCtrl+H", "Git history\tCtrl+H")),
                    (
                        Worktree,
                        tr("工作区\tCtrl+Shift+W", "Working tree\tCtrl+Shift+W"),
                    ),
                    (ToggleSide, tr("文件栏\tCtrl+B", "Toggle sidebar\tCtrl+B")),
                    (
                        Fold,
                        tr(
                            "折叠 / 展开\tCtrl+K",
                            "Collapse or expand unchanged lines\tCtrl+K",
                        ),
                    ),
                    (ResetZoom, tr("重置字号\tCtrl+0", "Reset font size\tCtrl+0")),
                    (Flip, tr("交换两个文件", "Swap files")),
                    (
                        Undo,
                        tr("撤销预览操作\tCtrl+Z", "Undo preview change\tCtrl+Z"),
                    ),
                    (Save(0), tr("左侧另存为…", "Save left copy as…")),
                    (
                        Save(1),
                        tr("右侧另存为…\tCtrl+S", "Save right copy as…\tCtrl+S"),
                    ),
                    (Copy, tr("复制选中内容\tCtrl+C", "Copy selection\tCtrl+C")),
                    (Help, tr("使用说明\tF1", "Keyboard shortcuts\tF1")),
                ];
                if a == Menu && self.in_overview() && self.session.selected().is_some() {
                    items.insert(
                        0,
                        (
                            CopyHash,
                            tr("复制提交号\tCtrl+C", "Copy commit hash\tCtrl+C"),
                        ),
                    );
                    items.insert(1, (CopyMessage, tr("复制提交说明", "Copy commit message")));
                }
                if let TabMenu(i) = a {
                    items = vec![
                        (CloseTab(i), tr("关闭此对比", "Close tab")),
                        (CloseOthers(i), tr("关闭其他对比", "Close other tabs")),
                        (CloseTabs, tr("关闭所有对比", "Close all tabs")),
                    ];
                }
                if a == Edit {
                    items = vec![
                        (
                            Undo,
                            tr("撤销预览操作\tCtrl+Z", "Undo preview change\tCtrl+Z"),
                        ),
                        (Save(0), tr("左侧另存为…", "Save left copy as…")),
                        (
                            Save(1),
                            tr("右侧另存为…\tCtrl+S", "Save right copy as…\tCtrl+S"),
                        ),
                        (Copy, tr("复制选中内容\tCtrl+C", "Copy selection\tCtrl+C")),
                    ]
                }
                if a == Menu {
                    if self.at_home() {
                        items.retain(|(action, _)| matches!(action, Open | Repo | Help));
                    }
                    items.insert(
                        0,
                        (
                            Language,
                            tr("界面语言    →    English", "Language    →    简体中文"),
                        ),
                    );
                    items.insert(1, (Theme, prefs::theme_label()));
                    if self.recents.overlay || !self.at_home() {
                        let name = if self.at_home() {
                            tr("返回上次视图\tEsc", "Back to review\tEsc")
                        } else {
                            tr(
                                "首页和最近记录\tAlt+Home",
                                "Home and recent files\tAlt+Home",
                            )
                        };
                        items.insert(2, (StartPage, name));
                    }
                }
                let mut menu = popup::Menu::default();
                for (i, (act, label)) in items.iter().enumerate() {
                    if a == Menu && (i == 2 || *act == Help) {
                        menu.add(0, "", MF_SEPARATOR);
                    }
                    let off = match act {
                        Worktree | Commits | ToggleSide => !self.session.in_repo(),
                        CloseTab(i) => *i >= self.tabs.len(),
                        CloseOthers(_) => self.tabs.len() < 2,
                        CloseTabs => self.tabs.is_empty(),
                        Refresh => self.current_tab.is_none() && !self.session.in_repo(),
                        Find | Fold => self.doc.label[0].is_empty(),
                        Undo => self.history.is_empty(),
                        Flip => {
                            self.current_tab.is_none()
                                || !matches!(self.session.source, Source::Pair(..))
                        }
                        Copy => self.selection.is_none_or(|s| s.empty()),
                        Save(_) => self.doc.label[0].is_empty(),
                        _ => false,
                    };
                    menu.add(i + 1, label, if off { MF_GRAYED } else { MF_STRING });
                }
                let id = menu.show(h);
                if id > 0 {
                    self.action(h, items[id as usize - 1].0)
                }
            }
            Help => msg(
                h,
                tr(
                    "Alt+Home 打开首页，Esc 返回。点击最近记录可重新打开。\n\nCtrl+O    对比文件     Ctrl+G    打开仓库\nCtrl+W / Ctrl+F4    关闭当前对比     中键关闭指定标签\nCtrl+Tab / Ctrl+Shift+Tab    切换标签\nF7 / Shift+F7    下 / 上一处差异\nAlt+← / →    上 / 下一个文件     F5    刷新\n打开仓库先看工作区总览，选择提交先看提交详情。\n点击文件查看差异。提交详情页 Ctrl+C 复制提交号。\nCtrl+H    提交历史     Ctrl+Shift+W    工作区\nCtrl+Shift+H    切换侧栏的提交记录和改动文件\nCtrl+P    固定或取消对比基准\nAlt+↑ / ↓    相邻提交     Ctrl+B    文件栏\nCtrl+1 / 2    双栏 / 单栏     Ctrl+0    重置字号\nCtrl+F    查找     F3 / Shift+F3    下 / 上一个匹配\n双击选词，点行号选整行，Shift+点击扩展选区\nCtrl+K    折叠未改动行     Ctrl+滚轮    缩放\nShift+滚轮    横向移动     Ctrl+C 复制选区\n\n双箭头将一侧改动应用到另一侧的内存预览。\n× 从预览中移除单侧新增的代码。\nCtrl+Z 撤销，点击“另存”保存副本。\n绿色 + 表示新增行，红色 − 表示删除行。\n侧栏显示 Git 快照，标题行跟随预览变化。不会修改原文件。\n支持 UTF-8，本地 Git 对比 HEAD 与工作区，包含未跟踪文件。",
                    r"Alt+Home opens recent items. Esc returns to the previous view.

Ctrl+O    Compare files     Ctrl+G    Open repository
Ctrl+W / Ctrl+F4    Close current tab     Middle-click to close any tab
Ctrl+Tab / Ctrl+Shift+Tab    Switch tabs
F7 / Shift+F7    Next or previous change
Alt+← / →    Previous or next file     F5    Refresh
Select a file in the working tree or commit details to see its diff.
Ctrl+C in commit details copies the full commit hash.
Ctrl+H    History     Ctrl+Shift+W    Working tree
Ctrl+Shift+H    Switch sidebar between commits and files
Ctrl+P    Pin or unpin base commit
Alt+↑ / ↓    Previous or next commit     Ctrl+B    Toggle sidebar
Ctrl+1 / 2    Split or unified diff     Ctrl+0    Reset font size
Ctrl+F    Find     F3 / Shift+F3    Next or previous match
Double-click a word or click a line number to select it. Shift-click to extend.
Ctrl+K    Collapse unchanged lines     Ctrl+wheel    Zoom
Shift+wheel    Scroll horizontally     Ctrl+C    Copy selection

Use the center arrows to apply a change to the opposite preview.
Use × to remove a block from one preview. Ctrl+Z undoes a change.
Save a copy to keep your edits. Original files stay untouched.
Green + shows added lines and red − shows deleted lines.
The sidebar shows Git counts. Header counts follow your preview.
UTF-8 files only. Git compares HEAD with local files, including untracked files.",
                ),
            ),
            Zoom(_) | ResetZoom => {
                let old = self.lh();
                self.zoom = if let Zoom(d) = a {
                    (self.zoom + d).clamp(-4, 12)
                } else {
                    0
                };
                self.scroll = self.scroll * self.lh() / old;
                self.dest = self.scroll;
                self.motion = None;
            }
            Home | End => {
                self.animate(if a == Home { 0 } else { self.max });
                self.active = None
            }
            _ => (),
        }
        if self.motion.is_some() || self.highlight.is_some() {
            self.arm(h);
        }
        if matches!(
            a,
            StartPage
                | Reopen(_)
                | Apply(..)
                | Overview
                | InspectedDetails
                | Undo
                | Save(_)
                | CloseTab(_)
                | CloseTabs
                | CloseOthers(_)
                | SelectTab(_)
                | CycleTab(_)
                | File(_)
        ) {
            SetWindowTextW(h, wide(&self.title()).as_ptr());
        }
        InvalidateRect(h, null(), 0);
    }
    unsafe fn event(&mut self, h: HWND, m: u32, w: usize, l: isize) -> Option<isize> {
        let (x, y) = (l as i16 as i32, (l >> 16) as i16 as i32);
        match m {
            WM_PAINT => self.paint(h),
            WM_COMMAND
                if self.search.visible()
                    && l as HWND == self.search.field
                    && (w >> 16) as u32 == EN_CHANGE =>
            {
                self.update_find(h)
            }
            WM_TIMER if w == 1 => {
                let moving = self.motion.is_some() || self.highlight.is_some();
                self.tick(h);
                if !moving && (self.loader.pending.is_some() || self.nav.pending().is_some()) {
                    return Some(0);
                }
            }
            WM_DROPFILES => {
                let hd = w as HDROP;
                let n = DragQueryFileW(hd, u32::MAX, null_mut(), 0);
                let paths = (0..n.min(3))
                    .map(|i| {
                        let mut v = vec![0; 32768];
                        DragQueryFileW(hd, i, v.as_mut_ptr(), 32768);
                        path(&v)
                    })
                    .collect::<Vec<_>>();
                DragFinish(hd);
                self.open(h, &paths);
                SetWindowTextW(h, wide(&self.title()).as_ptr());
            }
            WM_MOUSEWHEEL | WM_MOUSEHWHEEL => {
                self.commit_tip = false;
                let raw = (w >> 16) as i16 as i32;

                let mut p = POINT { x, y };
                ScreenToClient(h, &mut p);
                let dpi = GetDpiForWindow(h) as i32;
                if self.at_home() {
                    let mut r = RECT::default();
                    GetClientRect(h, &mut r);
                    let col = usize::from(p.x >= r.right / 2);
                    let d = self.wheel_delta(3 + col, raw, 1);
                    if d != 0 {
                        self.recents.scroll(col, -d);
                        self.pressed = Nothing;
                        self.hover = Nothing;
                        self.hits.clear();
                    }
                } else if self.tabs.len() > 1
                    && p.x * 96 / dpi >= self.sidebar
                    && (TOOLS..TAB_END).contains(&(p.y * 96 / dpi))
                    && !down(VK_CONTROL)
                {
                    let d = self.wheel_delta(5, if m == WM_MOUSEHWHEEL { -raw } else { raw }, 1);
                    if d != 0 {
                        self.action(h, CycleTab(d > 0))
                    }
                } else if down(VK_CONTROL) {
                    let d = self.wheel_delta(1, raw, 1);
                    if d != 0 {
                        let pos = (p.y * 96 / GetDpiForWindow(h) as i32 - HEADER)
                            .clamp(0, (self.clip_end - HEADER).max(0));
                        let (old, scroll) = (self.lh(), self.scroll);
                        self.action(h, Zoom(d));
                        self.scroll = ((scroll + pos) * self.lh() / old - pos).max(0);
                        self.dest = self.scroll;
                    }
                } else if down(VK_SHIFT) || m == WM_MOUSEHWHEEL {
                    self.horiz +=
                        self.wheel_delta(2, if m == WM_MOUSEHWHEEL { raw } else { -raw }, 6);
                } else if p.x * 96 < self.sidebar * dpi {
                    let before = (self.log_top, self.list);
                    if self.show_log() {
                        let d = self.wheel_delta(3, raw, 2);
                        self.log_top = (self.log_top - d).clamp(
                            0,
                            (self.log_context().log.len() as i32 - self.log_count).max(0),
                        )
                    } else {
                        let d = self.wheel_delta(4, raw, 3);
                        self.list = (self.list - d).clamp(
                            0,
                            (self.file_context().files.len() as i32 - self.file_count).max(0),
                        )
                    }
                    if before != (self.log_top, self.list) {
                        // Recompute the hovered row for the same pointer position.
                        self.hover = match self.hit(p.x * 96 / dpi, p.y * 96 / dpi) {
                            Commit(i) | Inspect(i) => {
                                let row = (i as i32 + self.log_top - self.log_rail.value) as usize;
                                if self.git_diff() {
                                    Inspect(row)
                                } else {
                                    Commit(row)
                                }
                            }
                            File(i) => File((i as i32 + self.list - self.file_rail.value) as usize),
                            a => a,
                        };
                    }
                } else {
                    self.wheel_scroll(raw);
                    if self.motion.is_some() {
                        self.arm(h);
                    }
                }
            }
            windows_sys::Win32::UI::Controls::WM_MOUSEHOVER => {
                let dpi = GetDpiForWindow(h) as i32;
                if self.hover == InspectedDetails
                    && self.pressed == Nothing
                    && self.drag == Nothing
                    && self.hit(x * 96 / dpi, y * 96 / dpi) == InspectedDetails
                {
                    self.commit_tip = true;
                }
            }
            WM_KILLFOCUS | WM_SIZE if self.commit_tip => {
                self.commit_tip = false;
                InvalidateRect(h, null(), 0);
                return None;
            }
            windows_sys::Win32::UI::Controls::WM_MOUSELEAVE => {
                self.commit_tip = false;
                self.tracking = false;
                if self.hover != WinMax || self.pressed != Nothing {
                    self.hover = Nothing;
                }
            }
            WM_MOUSEMOVE | WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
                if !self.tracking {
                    self.tracking = TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 0,
                    }) != 0;
                }
                let dpi = GetDpiForWindow(h) as i32;
                let px = x;
                let (x, y) = (x * 96 / dpi, y * 96 / dpi);
                let a = if matches!(self.drag, Divider | LogScroll | FileScroll) {
                    self.drag
                } else {
                    self.hit(x, y)
                };
                if m != WM_MOUSEMOVE || a != InspectedDetails {
                    self.commit_tip = false;
                } else if self.hover != a && self.drag == Nothing {
                    TrackMouseEvent(&mut TRACKMOUSEEVENT {
                        cbSize: size_of::<TRACKMOUSEEVENT>() as _,
                        dwFlags: TME_HOVER | TME_LEAVE,
                        hwndTrack: h,
                        dwHoverTime: 320,
                    });
                }
                if m == WM_LBUTTONDOWN
                    && !matches!(a, FindStep(_) | FindSide)
                    && self.search.visible()
                {
                    SetFocus(h);
                }
                SetCursor(LoadCursorW(
                    null_mut(),
                    match a {
                        Nothing | BlockDrag | WinMin | WinMax | WinClose => IDC_ARROW,
                        Text(..) => IDC_IBEAM,
                        Divider => IDC_SIZEWE,
                        FileScroll | LogScroll => IDC_ARROW,
                        _ => IDC_HAND,
                    },
                ));
                if m == WM_LBUTTONDBLCLK && a == Divider {
                    self.side_width = 0;
                } else if m == WM_LBUTTONDBLCLK && matches!(a, Text(..) | Line(..)) {
                    self.select_at(a, px, dpi, false, true);
                } else if m == WM_LBUTTONDOWN
                    || m == WM_LBUTTONDBLCLK
                        && matches!(a, Prev | Next | FindStep(_) | Zoom(_) | Older | Newer)
                {
                    if matches!(
                        a,
                        Text(..)
                            | Line(..)
                            | HScroll
                            | VScroll(_)
                            | Divider
                            | LogScroll
                            | FileScroll
                    ) {
                        self.drag = a;
                        self.drag_origin = match a {
                            VScroll(k) => (y, self.rails[k].start_drag(y)),
                            HScroll => (x, self.rails[2].start_drag(x)),
                            Divider => (x, self.sidebar),
                            LogScroll => (y, self.log_rail.start_drag(y)),
                            FileScroll => (y, self.file_rail.start_drag(y)),
                            _ => (0, 0),
                        };
                        SetCapture(h);
                        if matches!(a, Text(..) | Line(..)) {
                            self.motion = None;
                            self.dest = self.scroll;
                            self.select_at(a, px, dpi, down(VK_SHIFT), false);
                        }
                    } else if !matches!(a, Nothing | BlockDrag) {
                        self.pressed = a;
                        SetCapture(h);
                    }
                } else if m == WM_MOUSEMOVE && matches!(self.drag, Text(..) | Line(..)) {
                    self.extend_drag(px, y, dpi);
                    if y < HEADER || y >= self.clip_end {
                        SetTimer(h, 3, 25, None);
                    } else {
                        KillTimer(h, 3);
                    }
                }
                if m == WM_MOUSEMOVE
                    && self.drag == Nothing
                    && (self.hover == a || matches!((self.hover, a), (Text(..), Text(..))))
                {
                    return Some(0);
                }
                self.hover = a;
                self.scroll_to(x, y)
            }
            WM_TIMER if w == 3 => {
                let mut pt = POINT::default();
                GetCursorPos(&mut pt);
                ScreenToClient(h, &mut pt);
                let dpi = GetDpiForWindow(h) as i32;
                let y = pt.y * 96 / dpi;
                if !matches!(self.drag, Text(..) | Line(..)) || (HEADER..self.clip_end).contains(&y)
                {
                    KillTimer(h, 3);
                    return Some(0);
                }
                let gap = if y < HEADER {
                    y - HEADER
                } else {
                    y - self.clip_end + 1
                };
                let scroll =
                    (self.scroll + gap.clamp(-self.lh() * 3, self.lh() * 3)).clamp(0, self.max);
                self.scroll = scroll;
                self.dest = scroll;
                self.motion = None;
                self.extend_drag(pt.x, y, dpi);
            }
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                KillTimer(h, 3);
                if matches!(self.drag, Divider | LogScroll | FileScroll) {
                    self.hover = if m == WM_LBUTTONUP {
                        let dpi = GetDpiForWindow(h) as i32;
                        self.hit(x * 96 / dpi, y * 96 / dpi)
                    } else {
                        Nothing
                    };
                }
                self.drag = Nothing;
                let pressed = std::mem::replace(&mut self.pressed, Nothing);
                if m == WM_LBUTTONUP {
                    ReleaseCapture();
                    let dpi = GetDpiForWindow(h) as i32;
                    if pressed != Nothing && self.hit(x * 96 / dpi, y * 96 / dpi) == pressed {
                        self.action(h, pressed);
                    }
                }
            }
            WM_RBUTTONUP | WM_MBUTTONUP => {
                let dpi = GetDpiForWindow(h) as i32;
                match self.hit(x * 96 / dpi, y * 96 / dpi) {
                    SelectTab(i) | CloseTab(i) => self.action(
                        h,
                        if m == WM_MBUTTONUP {
                            CloseTab(i)
                        } else {
                            TabMenu(i)
                        },
                    ),
                    _ if m == WM_RBUTTONUP => self.action(h, Menu),
                    _ => {}
                }
            }
            WM_SYSKEYDOWN | WM_KEYDOWN => {
                let ctrl = down(VK_CONTROL);
                let alt = down(VK_MENU);
                let a = match w as u16 {
                    VK_ESCAPE if self.commit_tip => Nothing,
                    VK_HOME if alt => StartPage,
                    VK_ESCAPE if self.at_home() && self.loader.pending.is_some() => {
                        self.loader.cancel();
                        self.reset_home_hits();
                        Nothing
                    }
                    VK_ESCAPE if self.recents.overlay => StartPage,
                    VK_HOME | VK_END | VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT | VK_LEFT
                    | VK_RIGHT
                        if self.at_home() =>
                    {
                        Nothing
                    }
                    VK_F7 => {
                        if down(VK_SHIFT) {
                            Prev
                        } else {
                            Next
                        }
                    }
                    VK_F5 => Refresh,
                    70 if ctrl => Find,
                    VK_F3 => FindStep(down(VK_SHIFT)),
                    VK_ESCAPE if self.search.visible() => FindClose,
                    VK_UP if alt => PrevCommit,
                    VK_DOWN if alt => NextCommit,
                    72 if ctrl && down(VK_SHIFT) && self.git_diff() => {
                        if self.nav.log && !self.hidden {
                            ShowFiles
                        } else {
                            ShowLog
                        }
                    }
                    72 if ctrl => Commits,
                    80 if ctrl => Pin,
                    87 if ctrl && down(VK_SHIFT) => Worktree,
                    87 | VK_F4 if ctrl => self.current_tab.map_or(Nothing, CloseTab),
                    VK_TAB if ctrl => CycleTab(down(VK_SHIFT)),
                    66 if ctrl => ToggleSide,
                    49 if ctrl => Split,
                    50 if ctrl => Unified,
                    48 if ctrl => ResetZoom,
                    VK_OEM_PLUS | VK_ADD if ctrl => Zoom(1),
                    VK_OEM_MINUS | VK_SUBTRACT if ctrl => Zoom(-1),
                    VK_F1 => Help,
                    VK_LEFT if alt => PrevFile,
                    VK_RIGHT if alt => NextFile,
                    79 if ctrl => Open,
                    71 if ctrl => Repo,
                    83 if ctrl => Save(1),
                    90 if ctrl => Undo,
                    65 if ctrl => All,
                    67 if ctrl && self.in_overview() && self.session.selected().is_some() => {
                        CopyHash
                    }
                    67 if ctrl => Copy,
                    75 if ctrl => Fold,
                    VK_HOME => Home,
                    VK_END => End,
                    VK_UP | VK_DOWN | VK_PRIOR | VK_NEXT => {
                        self.move_by(
                            self.lh()
                                * match w as u16 {
                                    VK_UP => -1,
                                    VK_DOWN => 1,
                                    VK_PRIOR => -self.page,
                                    _ => self.page,
                                },
                        );
                        self.active = None;
                        Nothing
                    }
                    VK_LEFT | VK_RIGHT => {
                        self.horiz += if w as u16 == VK_LEFT { -4 } else { 4 };
                        Nothing
                    }
                    VK_ESCAPE if self.nav.pending().is_some() => ShowFiles,
                    VK_ESCAPE => {
                        self.selection = None;
                        self.loader.cancel();
                        self.cancel_file_load();
                        self.motion = None;
                        self.dest = self.scroll;
                        Nothing
                    }
                    _ => return None,
                };
                self.action(h, a)
            }
            WM_CANCELMODE => {
                self.pressed = Nothing;
                self.drag = Nothing;
                KillTimer(h, 3);
                ReleaseCapture();
            }
            WM_CLOSE => {
                if self.permit_close(h, Closing::All) {
                    DestroyWindow(h);
                }
            }
            _ => return None,
        }
        if m != WM_PAINT {
            InvalidateRect(h, null(), 0);
        }
        Some(0)
    }
}
thread_local! {static APP:RefCell<Option<App>>=const{RefCell::new(None)};}
unsafe extern "system" fn proc(h: HWND, m: u32, w: usize, l: isize) -> isize {
    match m {
        WM_NCCALCSIZE if l != 0 => return frame::client_area(h, w, l),
        WM_NCHITTEST => return frame::hit(h, l),
        WM_NCLBUTTONDBLCLK if w == HTCAPTION as usize => {
            frame::command(h, WinMax);
            return 0;
        }
        WM_NCLBUTTONDOWN | WM_NCLBUTTONDBLCLK | WM_NCLBUTTONUP if w == HTMAXBUTTON as usize => {
            return frame::max_mouse(h, m, l);
        }
        WM_NCMOUSEMOVE => {
            frame::hover(h, w == HTMAXBUTTON as usize);
        }
        WM_NCMOUSELEAVE => frame::hover(h, false),
        WM_ERASEBKGND => return 1,
        WM_MEASUREITEM | WM_DRAWITEM if w == 0 && l != 0 => {
            if popup::paint(m, l) {
                return 1;
            }
        }
        WM_CTLCOLOREDIT if dark() => {
            let dc = w as HDC;
            SetTextColor(dc, view::rgb(view::INK));
            SetBkColor(dc, view::rgb(view::WHITE));
            SetDCBrushColor(dc, view::rgb(view::WHITE));
            return GetStockObject(DC_BRUSH) as isize;
        }
        WM_DESTROY => {
            for id in [ICON_SMALL, ICON_BIG] {
                let icon = SendMessageW(h, WM_SETICON, id as usize, 0) as HICON;
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
            PostQuitMessage(0);
            return 0;
        }
        WM_DPICHANGED => {
            let r = *(l as *const RECT);
            window_icons(h);
            SetWindowPos(
                h,
                null_mut(),
                r.left,
                r.top,
                r.right - r.left,
                r.bottom - r.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            InvalidateRect(h, null(), 0);
            return 0;
        }
        WM_GETMINMAXINFO => {
            (*(l as *mut MINMAXINFO)).ptMinTrackSize = POINT {
                x: 800 * GetDpiForWindow(h) as i32 / 96,
                y: 490 * GetDpiForWindow(h) as i32 / 96,
            };
            return 0;
        }
        WM_PRINTCLIENT => {
            APP.with(|c| {
                if let Ok(mut op) = c.try_borrow_mut()
                    && let Some(app) = op.as_mut()
                {
                    app.draw(h, w as HDC)
                }
            });
            return 0;
        }
        _ => {}
    }
    let result = APP.with(|c| {
        let mut op = c.try_borrow_mut().ok()?;
        op.as_mut()?.event(h, m, w, l)
    });
    result.unwrap_or_else(|| DefWindowProcW(h, m, w, l))
}
unsafe fn app_icon(size: i32) -> HICON {
    LoadImageW(
        GetModuleHandleW(null()),
        1usize as _,
        IMAGE_ICON,
        size,
        size,
        LR_DEFAULTCOLOR,
    )
}
unsafe fn window_icons(h: HWND) {
    let dpi = GetDpiForWindow(h);
    for (id, metric) in [(ICON_SMALL, SM_CXSMICON), (ICON_BIG, SM_CXICON)] {
        let icon = app_icon(GetSystemMetricsForDpi(metric, dpi));
        if !icon.is_null() {
            let old = SendMessageW(h, WM_SETICON, id as usize, icon as isize) as HICON;
            if !old.is_null() {
                DestroyIcon(old);
            }
        }
    }
}

fn main() {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        prefs::load();
        CoInitializeEx(null(), COINIT_APARTMENTTHREADED as u32);
        let args = std::env::args_os()
            .skip(1)
            .map(PathBuf::from)
            .collect::<Vec<_>>();
        let background = args.len() == 1 && args[0].is_dir();
        let session = Session::new(if background { &[] } else { &args }).unwrap_or_else(|e| {
            msg(null_mut(), &e);
            Session::new(&[]).unwrap()
        });
        let mut app = App::new(session);
        if !app.doc.blocks.is_empty() {
            app.scroll = ((app.jump_pos(0) - 5) * app.lh()).max(0);
            app.dest = app.scroll
        }
        let title = wide(&app.title());
        APP.with(|c| c.replace(Some(app)));
        let instance = GetModuleHandleW(null());
        let class = wide("LineDiffRust");
        let wc = WNDCLASSW {
            lpfnWndProc: Some(proc),
            hInstance: instance,
            lpszClassName: class.as_ptr(),
            style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
            hCursor: LoadCursorW(null_mut(), IDC_ARROW),
            ..Default::default()
        };
        RegisterClassW(&wc);
        let mut r = RECT::default();
        SystemParametersInfoW(SPI_GETWORKAREA, 0, (&mut r as *mut RECT).cast(), 0);
        let dpi = GetDpiForSystem() as i32;
        let width = (1340 * dpi / 96).min(r.right - r.left);
        let height = (830 * dpi / 96).min(r.bottom - r.top);
        let h = CreateWindowExW(
            WS_EX_ACCEPTFILES,
            class.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            (r.right + r.left - width) / 2,
            (r.bottom + r.top - height) / 2,
            width,
            height,
            null_mut(),
            null_mut(),
            instance,
            null(),
        );
        if h.is_null() {
            return;
        }
        window_icons(h);
        prefs::window_theme(h);
        SetWindowPos(
            h,
            null_mut(),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        if background {
            APP.with(|c| {
                let mut guard = c.borrow_mut();
                let app = guard.as_mut().unwrap();
                app.request(h, Query::Open(args));
            });
        }
        ShowWindow(h, SW_SHOWDEFAULT);
        // Lay out the first frame even in a hidden automated smoke test.
        if IsWindowVisible(h) == 0 {
            let dc = GetDC(h);
            APP.with(|c| c.borrow_mut().as_mut().unwrap().draw(h, dc));
            ReleaseDC(h, dc);
        }
        UpdateWindow(h);
        let mut m = MSG::default();
        while GetMessageW(&mut m, null_mut(), 0, 0) > 0 {
            if m.hwnd != h && m.message == WM_KEYDOWN && GetParent(m.hwnd) == h {
                let key = m.wParam as u16;
                if key == 65 && down(VK_CONTROL) {
                    SendMessageW(m.hwnd, windows_sys::Win32::UI::Controls::EM_SETSEL, 0, -1);
                    continue;
                }
                if matches!(key, VK_ESCAPE | VK_RETURN | VK_F3 | VK_F7 | VK_F5)
                    || matches!(key, 70 | 72 | 87 | VK_F4 | VK_TAB) && down(VK_CONTROL)
                {
                    SendMessageW(
                        h,
                        WM_KEYDOWN,
                        if key == VK_RETURN {
                            VK_F3 as usize
                        } else {
                            m.wParam
                        },
                        m.lParam,
                    );
                    continue;
                }
            }
            TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        CoUninitialize();
    }
}

#[cfg(test)]
mod check;
