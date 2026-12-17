//! Tab identity includes the repository, revision pair and relative path.
//! Each inactive tab retains its own selection, undo stack and scroll state.
use super::*;

// Only the active document is borrowed by the renderer. Moving a document to
// another tab never clones its source strings, line index, or undo history.
struct SavedView {
    doc: Doc,
    history: Vec<(usize, String, bool)>,
    dirty: [bool; 2],
    selection: Option<Selection>,
    active: Option<usize>,
    scroll: i32,
    horiz: i32,
    zoom: i32,
    fold: bool,
    unified: bool,
}

pub struct Tab {
    session: Arc<Session>,
    file: usize,
    pub name: String,
    pub label: String,
    pub detail: String,
    // Inactive tabs without a saved view were switched away from during load.
    // They resume on demand, so quick clicks don't silently drop a tab.
    saved: Option<SavedView>,
}

fn leaf(p: &std::path::Path) -> String {
    p.file_name()
        .unwrap_or_default()
        .to_string_lossy()
        .into_owned()
}
impl Tab {
    pub fn new(session: Arc<Session>, file: usize) -> Self {
        let (name, label, detail) = match &session.source {
            Source::Empty => unreachable!("the welcome screen is not a tab"),
            Source::Pair(a, b) => {
                let (l, r) = (leaf(a), leaf(b));
                let label = if l == r { l } else { format!("{l} ↔ {r}") };
                (r, label, format!("{}  ↔  {}", a.display(), b.display()))
            }
            Source::Repo(root, _) => {
                let path = &session.files[file].name;
                let name = path.rsplit(['\\', '/']).next().unwrap_or(path).to_owned();
                let (label, scope) = if let Some(c) = session.selected() {
                    let short = &c.short()[..7];
                    let scope = if let Some(id) = &session.base {
                        format!("{} → {short}", &id[..7])
                    } else {
                        short.to_string()
                    };
                    (format!("{name}  ·  {scope}"), scope)
                } else {
                    (name.clone(), tr("工作区", "Working tree").to_string())
                };
                (
                    name,
                    label,
                    format!("{}   ·   {scope}", root.join(path).display()),
                )
            }
        };
        Self {
            session,
            file,
            name,
            label,
            detail,
            saved: None,
        }
    }
    fn parent_hint(&self) -> String {
        match &self.session.source {
            Source::Pair(_, p) => p.parent().map(leaf).unwrap_or_default(),
            Source::Repo(root, _) => {
                let path = &self.session.files[self.file].name;
                let parent = std::path::Path::new(path)
                    .parent()
                    .map(leaf)
                    .unwrap_or_default();
                if parent.is_empty() {
                    leaf(root)
                } else {
                    parent
                }
            }
            Source::Empty => String::new(),
        }
    }
    fn same_scope(&self, s: &Session) -> bool {
        matches!((&self.session.source,&s.source),(Source::Repo(a,_),Source::Repo(b,_)) if a==b)
            && self.session.base == s.base
            && self.session.selected().map(|c| &c.id) == s.selected().map(|c| &c.id)
    }
    pub fn matches(&self, s: &Session, i: usize) -> bool {
        if std::ptr::eq(&*self.session, s) {
            return i == self.file;
        }
        match (&self.session.source, &s.source) {
            (Source::Pair(a, b), Source::Pair(l, r)) => a == l && b == r,
            (Source::Repo(..), Source::Repo(..)) => {
                self.same_scope(s)
                    && s.files
                        .get(i)
                        .is_some_and(|f| f.name == self.session.files[self.file].name)
            }
            _ => false,
        }
    }
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closing {
    One(usize),
    Others(usize),
    All,
}
impl Closing {
    fn contains(self, i: usize) -> bool {
        match self {
            Self::One(n) => n == i,
            Self::Others(n) => n != i,
            Self::All => true,
        }
    }
}
impl App {
    pub fn translate_tabs(&mut self) {
        for tab in &mut self.tabs {
            if tab.session.workspace.is_some() {
                tab.detail = Tab::new(tab.session.clone(), tab.file).detail;
            }
        }
    }

    pub fn tab_labels(&self) -> Vec<String> {
        let mut counts = std::collections::HashMap::new();
        for t in &self.tabs {
            *counts.entry(&t.label).or_insert(0usize) += 1;
        }
        self.tabs
            .iter()
            .enumerate()
            .map(|(i, t)| {
                let mut label = t.label.clone();
                if counts[&t.label] > 1 {
                    let dir = t.parent_hint();
                    if !dir.is_empty() {
                        label.push_str(&format!("  ·  {dir}"))
                    }
                }
                if self.tab_dirty(i) {
                    label.insert_str(0, "* ")
                }
                label
            })
            .collect()
    }
    pub fn tab_dirty(&self, i: usize) -> bool {
        if self.current_tab == Some(i) {
            self.dirty.contains(&true)
        } else {
            self.tabs[i]
                .saved
                .as_ref()
                .is_some_and(|v| v.dirty.contains(&true))
        }
    }
    pub fn recent_tab(&self, item: &Recent) -> Option<usize> {
        self.tabs.iter().enumerate().position(|(i, t)| {
            let loaded = if self.current_tab == Some(i) {
                !self.doc.label[0].is_empty()
            } else {
                t.saved.as_ref().is_some_and(|v| !v.doc.label[0].is_empty())
            };
            loaded && Recent::from_session(&t.session, Some(t.file)).is_some_and(|r| r.same(item))
        })
    }
    pub fn find_tab(&self, s: &Session, file: usize) -> Option<usize> {
        self.tabs.iter().position(|t| t.matches(s, file))
    }
    fn stash(&mut self) {
        if let Some(i) = self.current_tab.take()
            && !self.awaiting_file
        {
            self.tabs[i].saved = Some(SavedView {
                doc: std::mem::take(&mut self.doc),
                history: std::mem::take(&mut self.history),
                dirty: self.dirty,
                selection: self.selection,
                active: self.active,
                scroll: self.scroll,
                horiz: self.horiz,
                zoom: self.zoom,
                fold: self.fold,
                unified: self.unified,
            })
        }
    }
    fn use_session(&mut self, s: Arc<Session>, index: usize) {
        let inspected = self
            .nav
            .files
            .as_ref()
            .is_some_and(|files| Arc::ptr_eq(files, &s));
        self.nav.reset();
        let same = Arc::ptr_eq(&self.session, &s)
            || (self.session.chosen.is_some()
                && self.session.chosen == s.chosen
                && self.session.page == s.page
                && self.session.base == s.base
                && self.session.selected().map(|r| &r.id) == s.selected().map(|r| &r.id)
                && matches!((&self.session.source,&s.source),(Source::Repo(a,_),Source::Repo(b,_)) if a==b));
        let reset_log = self.session.page != s.page || self.session.chosen.is_none();
        self.session = s;
        self.index = index;
        self.clear();
        if !same {
            self.overview_scroll = 0;
            self.compact_details = false;
            if !inspected {
                self.list = 0;
            }
            self.hidden = false;
        }
        self.visible_file();
        if same || inspected {
            // Inspecting a file and returning to details must not move the log.
            return;
        }
        if let Some(i) = self.session.chosen {
            if reset_log {
                self.log_top = 0;
            }
            self.log_top = self
                .log_top
                .min(i as i32)
                .max(i as i32 - self.log_count + 1)
                .max(0);
        } else {
            self.log_top = 0;
        }
    }
    fn first_change(&mut self) {
        if !self.doc.blocks.is_empty() {
            self.scroll = ((self.jump_pos(0) - 5) * self.lh()).max(0)
        }
        self.dest = self.scroll;
    }
    pub unsafe fn activate_tab(&mut self, h: HWND, i: usize) {
        if i >= self.tabs.len() {
            return;
        }
        self.close_find(h);
        if self.current_tab == Some(i) && !self.awaiting_file {
            if self.nav.log || self.nav.files.is_some() {
                self.nav.reset();
                self.hits.clear();
                self.epoch += 1;
            }
            self.loader.cancel();
            self.visible_file();
            return;
        }
        self.loader.cancel();
        if self.history_list() {
            self.overview_scroll = self.scroll;
        }
        self.stash();
        let (s, file) = (self.tabs[i].session.clone(), self.tabs[i].file);
        self.use_session(s, file);
        self.current_tab = Some(i);
        if let Some(saved) = self.tabs[i].saved.take() {
            self.doc = saved.doc;
            self.history = saved.history;
            self.dirty = saved.dirty;
            self.selection = saved.selection;
            self.active = saved.active;
            self.scroll = saved.scroll;
            self.dest = saved.scroll;
            self.horiz = saved.horiz;
            self.zoom = saved.zoom;
            self.fold = saved.fold;
            self.unified = saved.unified;
        } else {
            self.awaiting_file = true;
            self.doc = Doc {
                message: "正在读取文件…".into(),
                ..Default::default()
            };
            self.request(h, Query::File(file));
        }
    }
    pub unsafe fn open_file_tab(&mut self, h: HWND, file: usize) {
        let files = self.file_context().clone();
        if !files.in_repo() || file >= files.files.len() {
            return;
        }
        let i = self.find_tab(&files, file).unwrap_or_else(|| {
            self.tabs.push(Tab::new(files, file));
            self.tabs.len() - 1
        });
        self.activate_tab(h, i);
        if !self.awaiting_file {
            self.remember_current();
        }
    }
    pub fn history_list(&self) -> bool {
        self.in_overview() && self.session.chosen.is_some()
    }
    pub fn in_overview(&self) -> bool {
        self.current_tab.is_none() && self.session.in_repo()
    }
    pub unsafe fn show_overview(&mut self, h: HWND, session: Arc<Session>) {
        if !session.in_repo() {
            return;
        }
        self.close_find(h);
        self.loader.cancel();
        if self.history_list() {
            self.overview_scroll = self.scroll;
        }
        self.stash();
        self.use_session(session, 0);
        if self.history_list() {
            self.scroll = self.overview_scroll;
            self.dest = self.scroll;
        }
        self.doc = Doc::default();
    }
    pub unsafe fn accept_loaded(
        &mut self,
        h: HWND,
        v: jobs::Loaded,
        refresh: bool,
        loading_file: bool,
    ) {
        let jobs::Loaded { session, doc, file } = v;
        if loading_file {
            self.clear();
            self.doc = doc;
            self.first_change();
            return;
        }
        let mut scroll = 0;
        let mut insert = self.tabs.len();
        if refresh && let Some(i) = self.current_tab.take() {
            scroll = self.scroll;
            insert = i;
            self.tabs.remove(i);
        }
        let Some(file) = file else {
            self.show_overview(h, session);
            return;
        };
        if let Some(i) = self.find_tab(&session, file) {
            self.activate_tab(h, i);
            return;
        }
        self.stash();
        self.use_session(session, file);
        self.tabs
            .insert(insert, Tab::new(self.session.clone(), file));
        self.current_tab = Some(insert);
        self.doc = doc;
        if refresh {
            self.scroll = scroll;
            self.dest = scroll
        } else {
            self.first_change()
        }
    }
    pub unsafe fn permit_close(&self, h: HWND, which: Closing) -> bool {
        let dirty: Vec<_> = self
            .tabs
            .iter()
            .enumerate()
            .filter(|(i, _)| which.contains(*i) && self.tab_dirty(*i))
            .map(|(_, t)| t.detail.as_str())
            .collect();
        if dirty.is_empty() {
            return true;
        }
        let list = dirty[..dirty.len().min(4)].join("\n");
        let more = if dirty.len() > 4 { "\n…" } else { "" };
        let text = loc!(
            "以下 {} 个对比有未另存的预览改动，确定放弃吗？\n\n{list}{more}",
            "Discard unsaved preview changes in {} tab(s)?\n\n{list}{more}",
            dirty.len()
        );
        MessageBoxW(
            h,
            wide(&text).as_ptr(),
            wide("LineDiff").as_ptr(),
            MB_YESNO | MB_ICONQUESTION | MB_DEFBUTTON2,
        ) == IDYES
    }
    pub unsafe fn close_tabs(&mut self, h: HWND, which: Closing) {
        if self.tabs.is_empty()
            || matches!(which,Closing::One(i)|Closing::Others(i) if i>=self.tabs.len())
            || !self.permit_close(h, which)
        {
            return;
        }
        let old = self.current_tab;
        let active_closed = old.is_some_and(|i| which.contains(i));
        let mut keep = 0;
        let mut index = 0;
        self.tabs.retain(|_| {
            let retained = !which.contains(index);
            if retained && old.is_some_and(|i| index < i) {
                keep += 1
            }
            index += 1;
            retained
        });
        self.epoch += 1;
        self.hits.clear();
        self.hover = Nothing;
        if old.is_none() && matches!(which, Closing::Others(_)) {
            self.activate_tab(h, 0);
            return;
        }
        if !active_closed && !matches!(which, Closing::All) {
            self.current_tab = old.map(|_| keep);
            return;
        }
        self.close_find(h);
        self.loader.cancel();
        self.current_tab = None;
        if self.session.in_repo() && matches!(which, Closing::One(_)) {
            // Stay in the current project and revision when its last file closes.
            let next = self
                .tabs
                .iter()
                .enumerate()
                .filter(|(_, t)| t.same_scope(&self.session))
                .min_by_key(|(i, _)| i.abs_diff(keep))
                .map(|(i, _)| i);
            if let Some(i) = next {
                self.activate_tab(h, i)
            } else {
                self.show_overview(h, self.session.clone())
            }
        } else if !self.tabs.is_empty() {
            self.activate_tab(h, keep.min(self.tabs.len() - 1));
        } else if self.session.in_repo() {
            self.show_overview(h, self.session.clone());
        } else {
            self.clear();
            self.hidden = false;
            self.tab_first = 0;
            self.index = 0;
            self.doc = Doc::default();
            self.nav.reset();
            self.session = Arc::new(Session::new(&[]).unwrap());
            self.recents.reload();
            self.recents.offset = [0; 2];
        }
    }
    pub unsafe fn cycle_tab(&mut self, h: HWND, back: bool) {
        let n = self.tabs.len();
        if n == 0 {
            return;
        }
        let i = self.current_tab.map_or(if back { n - 1 } else { 0 }, |i| {
            (i + if back { n - 1 } else { 1 }) % n
        });
        self.activate_tab(h, i)
    }
    pub unsafe fn tab_list(&mut self, h: HWND) {
        let mut menu = popup::Menu::default();
        for (i, t) in self.tabs.iter().enumerate() {
            let flag = if self.current_tab == Some(i) {
                MF_CHECKED
            } else {
                0
            };
            let label = format!("{}{}", if self.tab_dirty(i) { "* " } else { "" }, t.detail);
            menu.add(i + 1, &label, flag);
        }
        let choice = menu.show(h);
        if choice > 0 {
            self.action(h, SelectTab(choice as usize - 1))
        }
    }
}
