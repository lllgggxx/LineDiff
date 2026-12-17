use super::*;

// The active tab owns the diff, preview and search. Browsing the sidebar can
// temporarily refer to a different revision without changing any of them.
#[derive(Default)]
pub(super) struct Navigator {
    pub log: bool,
    page: Option<Arc<Session>>,
    pub files: Option<Arc<Session>>,
    worker: Option<Loader>,
}
impl Navigator {
    pub fn pending(&self) -> Option<&Query> {
        self.worker.as_ref()?.pending.as_ref()
    }

    pub fn cancel(&mut self) {
        if let Some(worker) = self.worker.as_mut() {
            worker.cancel();
        }
    }

    pub fn reset(&mut self) {
        self.cancel();
        self.log = false;
        self.page = None;
        self.files = None;
    }
}

impl App {
    pub fn git_diff(&self) -> bool {
        self.current_tab.is_some() && self.session.in_repo()
    }

    pub fn show_log(&self) -> bool {
        self.history_list() || (self.git_diff() && self.nav.log)
    }

    pub fn file_context(&self) -> &Arc<Session> {
        self.nav.files.as_ref().unwrap_or(&self.session)
    }

    pub fn log_context(&self) -> &Arc<Session> {
        self.nav
            .page
            .as_ref()
            .unwrap_or_else(|| self.file_context())
    }

    pub fn sidebar_file(&self) -> Option<usize> {
        if self.nav.files.is_some() {
            None
        } else {
            self.selected_file()
        }
    }

    pub fn sidebar_commit(&self) -> Option<usize> {
        if !self.git_diff() {
            return self.selected_commit();
        }
        if let Some(Query::Select(i)) = self.nav.pending() {
            return Some(*i);
        }
        let selected = self.file_context().selected()?;
        self.log_context()
            .log
            .iter()
            .position(|v| v.id == selected.id)
    }

    fn redraw_sidebar(&mut self) {
        self.hover = Nothing;
        self.pressed = Nothing;
        self.hits.clear();
        self.invalidate_panels();
    }

    // Lazy, independent queue. Switching lists must not cancel a real file
    // load or let a slow result overwrite a more recent navigation.
    unsafe fn browse_request(&mut self, h: HWND, q: Query) {
        let source = self.log_context().clone();
        self.nav
            .worker
            .get_or_insert_with(Loader::new)
            .queue(q, source, None, false);
        self.invalidate_panels();
        self.arm(h);
    }

    pub unsafe fn switch_list(&mut self, h: HWND, log: bool) {
        if !self.git_diff() {
            return;
        }
        self.hidden = false;
        if log && self.nav.log && self.nav.pending().is_some() {
            return;
        }
        self.nav.cancel();
        self.nav.log = log;
        if log
            && self.log_context().log.is_empty()
            && !matches!(&self.session.source,Source::Repo(_, head) if head.is_empty())
        {
            self.browse_request(h, Query::LogPage(0));
        }
        self.redraw_sidebar();
    }

    pub unsafe fn browse_page(&mut self, h: HWND, older: bool) {
        let s = self.log_context();
        let page = if older && s.more {
            s.page + 1
        } else if !older && s.page > 0 {
            s.page - 1
        } else {
            return;
        };
        self.browse_request(h, Query::LogPage(page));
    }

    pub unsafe fn inspect_commit(&mut self, h: HWND, index: usize) {
        if !self.git_diff() || !self.nav.log {
            return;
        }
        let s = self.log_context();
        let Some(item) = s.log.get(index) else { return };
        if self
            .file_context()
            .selected()
            .is_some_and(|v| v.id == item.id)
        {
            self.switch_list(h, false);
        } else if self.session.selected().is_some_and(|v| v.id == item.id) {
            self.nav.files = None;
            self.list = 0;
            self.visible_file();
            self.switch_list(h, false);
        } else {
            self.browse_request(h, Query::Select(index));
        }
    }

    fn set_inspected(&mut self, session: Arc<Session>) {
        self.nav.cancel();
        self.nav.page = None;
        self.nav.files = Some(session);
        self.list = 0;
        self.nav.log = false;
    }

    pub unsafe fn poll_navigator(&mut self, h: HWND) {
        let page = matches!(self.nav.pending(), Some(Query::LogPage(_)));
        let Some(result) = self.nav.worker.as_mut().and_then(Loader::poll) else {
            return;
        };
        match result {
            Ok(v) if page => {
                self.nav.page = Some(v.session);
                self.log_top = 0;
            }
            Ok(v) => self.set_inspected(v.session),
            Err(err) => {
                if self.log_context().log.is_empty() {
                    self.nav.log = false;
                }
                msg(h, &err)
            }
        }
        self.redraw_sidebar();
        InvalidateRect(h, null(), 0);
    }
}
