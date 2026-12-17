use super::*;
use windows_sys::Win32::UI::Controls::{EM_SETCUEBANNER, EM_SETLIMITTEXT, EM_SETSEL};

// Keep just one entry per matched row, even for a query like a single space.
#[derive(Default)]
pub struct FindBar {
    pub field: HWND,
    font: HFONT,
    dpi: i32,
    pub side: usize,
    pub query: String,
    rows: Vec<(usize, usize)>,
    pub current: usize,
    pub total: usize,
}

impl FindBar {
    pub fn new() -> Self {
        let mut bar = Self::default();
        bar.side = 1;
        bar
    }
    pub fn visible(&self) -> bool {
        !self.field.is_null()
    }
    pub unsafe fn resize(&mut self, dpi: i32) {
        if !self.visible() || self.dpi == dpi {
            return;
        }
        self.dpi = dpi;
        let px = |n: i32| (n * dpi + 48) / 96;
        let face = font("Microsoft YaHei UI", px(14), false);
        SendMessageW(self.field, WM_SETFONT, face as usize, 1);
        if !self.font.is_null() {
            DeleteObject(self.font);
        }
        self.font = face;
        SetWindowPos(
            self.field,
            null_mut(),
            px(41),
            px(12),
            px(230),
            px(21),
            SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
    fn index(&mut self, doc: &Doc, unified: bool) {
        self.rows.clear();
        self.current = 0;
        self.total = 0;
        if self.query.is_empty() {
            return;
        }
        let len = if unified {
            doc.total[1] as usize
        } else {
            doc.rows[self.side].len()
        };
        for line in 0..len {
            let (k, i) = doc.row_at(unified, self.side, line);
            let n = doc.rows[k][i].text.matches(self.query.as_str()).count();
            if n > 0 {
                self.rows.push((line, self.total));
                self.total += n;
            }
        }
    }
    fn result(&self, doc: &Doc, unified: bool) -> Option<Selection> {
        let n = self
            .rows
            .partition_point(|&(_, first)| first <= self.current);
        let &(line, first) = self.rows.get(n.checked_sub(1)?)?;
        let (k, i) = doc.row_at(unified, self.side, line);
        let text = &doc.rows[k][i].text;
        let (byte, _) = text.match_indices(&self.query).nth(self.current - first)?;
        let col = text[..byte].chars().count();
        Some(Selection {
            side: k,
            anchor: Pos { line, col },
            tip: Pos {
                line,
                col: col + self.query.chars().count(),
            },
            lines: false,
        })
    }
}
impl Drop for FindBar {
    fn drop(&mut self) {
        if !self.font.is_null() {
            unsafe {
                DeleteObject(self.font);
            }
        }
    }
}
impl App {
    pub unsafe fn open_find(&mut self, h: HWND) {
        if self.doc.label[0].is_empty() || self.loader.pending.is_some() {
            return;
        }
        let selected = self.selection;
        if let Some(sel) = selected {
            self.search.side = sel.side;
            if !sel.empty() && sel.anchor.line == sel.tip.line {
                let seed = sel.text(&self.doc, self.unified);
                if !seed.is_empty() && seed.len() <= 512 {
                    self.search.query = seed
                }
            }
        }
        if !self.search.visible() {
            self.search.field = CreateWindowExW(
                0,
                wide("EDIT").as_ptr(),
                null(),
                WS_CHILD | ES_AUTOHSCROLL as u32,
                0,
                0,
                1,
                1,
                h,
                null_mut(),
                GetModuleHandleW(null()),
                null(),
            );
            let e = self.search.field;
            if e.is_null() {
                return;
            }
            self.search.resize(GetDpiForWindow(h) as i32);
            SendMessageW(e, EM_SETLIMITTEXT, 512, 0);
            SendMessageW(
                e,
                EM_SETCUEBANNER,
                1,
                wide(tr("查找文本", "Find text")).as_ptr() as isize,
            );
            ShowWindow(e, SW_SHOWNA);
        }
        let e = self.search.field;
        SetWindowTextW(e, wide(&self.search.query).as_ptr());
        SendMessageW(e, EM_SETSEL, 0, -1);
        SetFocus(e);
        self.update_find(h);
    }
    pub unsafe fn close_find(&mut self, h: HWND) {
        if self.search.visible() {
            let e = std::mem::replace(&mut self.search.field, null_mut());
            if GetFocus() == e {
                SetFocus(h);
            }
            DestroyWindow(e);
            self.search.dpi = 0;
            self.search.rows.clear();
            self.search.total = 0;
            self.epoch += 1;
            self.hits.clear();
        }
    }
    pub unsafe fn update_find(&mut self, h: HWND) {
        if !self.search.visible() {
            return;
        }
        let mut buf = [0u16; 513];
        let n = GetWindowTextW(self.search.field, buf.as_mut_ptr(), buf.len() as i32);
        self.search.query = String::from_utf16_lossy(&buf[..n as usize]);
        if !self.search.query.is_empty() && self.fold {
            self.fold = false;
            self.doc.refold(false);
            self.hits.clear();
            self.selection = None;
            self.max =
                (self.doc.total[self.unified as usize] * self.lh() - (self.clip_end - HEADER) + 8)
                    .max(0);
        }
        self.epoch += 1;
        self.search.index(&self.doc, self.unified);
        let start = self.selection.map_or_else(
            || {
                ({
                    if self.unified {
                        self.scroll / self.lh()
                    } else {
                        scroll_map(&self.doc.blocks, self.scroll, self.lh())[self.search.side]
                            / self.lh()
                    }
                }) as usize
            },
            |s| s.anchor.line,
        );
        if let Some(&(_, first)) = self.search.rows.iter().find(|&&(line, _)| line >= start) {
            self.search.current = first;
        }
        self.select_result(h);
    }
    pub unsafe fn find_next(&mut self, h: HWND, back: bool) {
        if !self.search.visible() {
            self.open_find(h);
            return;
        }
        let n = self.search.total;
        if n == 0 {
            return;
        }
        self.search.current = (self.search.current + if back { n - 1 } else { 1 }) % n;
        self.select_result(h);
    }
    unsafe fn select_result(&mut self, h: HWND) {
        self.selection = self.search.result(&self.doc, self.unified);
        let Some(sel) = self.selection else { return };
        self.active = None;
        let (k, i) = self.doc.row_at(self.unified, sel.side, sel.anchor.line);
        let lh = self.lh();
        let y = if self.unified {
            sel.anchor.line as i32 * lh
        } else {
            i as i32 * lh
        };
        let offset = |scroll| {
            if self.unified {
                scroll
            } else {
                scroll_map(&self.doc.blocks, scroll, lh)[k]
            }
        };
        let top = offset(self.scroll);
        if y < top || y + lh > top + self.clip_end - HEADER {
            let target = (y - self.page * lh / 3).max(0);
            self.animate(self.master_at(k, target));
            self.arm(h);
        } else {
            self.motion = None;
            self.dest = self.scroll;
        }
        let text = &self.doc.rows[k][i].text;
        let col = |n| text.chars().take(n).fold(0, |v, c| v + advance(v, c));
        let left = col(sel.anchor.col);
        let right = col(sel.tip.col);
        if left < self.horiz || right > self.horiz + self.visible_cols {
            self.horiz = (left - 4).max(0).min(self.max_x);
        }
    }
}
