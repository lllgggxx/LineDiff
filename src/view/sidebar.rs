use super::*;

const LOG_ROW: i32 = 53;
const FILE_ROW: i32 = 46;
const PAD: i32 = 16;
const HEAD: i32 = 39;

// Leave both numbers intact. A one-sided change needs just one number.
// Measure the actual text for this row, independently of the project total.
struct Delta {
    parts: Vec<(String, u32, i32)>,
    width: i32,
}
impl Delta {
    fn new(c: &Canvas, stats: Option<Stats>) -> Self {
        let mut parts = Vec::with_capacity(2);
        let mut add = |s: String, color| {
            let width = c.width(c.small, &s) + 2;
            parts.push((s, color, width));
        };
        match stats {
            Some(Stats {
                added: 0,
                removed: 0,
            }) => add("0".into(), MID),
            Some(v) => {
                if v.added > 0 {
                    add(format!("+{}", v.added), ADD);
                }
                if v.removed > 0 {
                    add(format!("−{}", v.removed), DEL);
                }
            }
            None => add("—".into(), MID),
        }
        let width = parts.iter().map(|p| p.2).sum::<i32>() + if parts.len() > 1 { 12 } else { 0 };
        Self { parts, width }
    }
    fn draw(&self, c: &Canvas, end: i32, y: i32, h: i32) {
        let mut x = end - self.width;
        for (text, color, w) in &self.parts {
            c.text(c.small, rect(x, y, *w, h), text, *color, DT_RIGHT);
            x += w + 12;
        }
    }
}

impl Canvas {
    // Keep the extension or the last directory visible for similarly named files.
    pub(super) fn path_part(&self, r: RECT, s: &str, dir: bool, color: u32) {
        let font = if dir { self.small } else { self.ui };
        let max = r.right - r.left - 2;
        if max < 12 {
            return;
        }
        if self.width(font, s) <= max {
            self.text(font, r, s, color, DT_LEFT);
            return;
        }
        let chars: Vec<_> = s.char_indices().map(|p| p.0).chain([s.len()]).collect();
        let n = chars.len() - 1;
        let shorten = |k: usize| {
            let tail = if dir { k } else { (k / 2).min(10) };
            format!("{}…{}", &s[..chars[k - tail]], &s[chars[n - tail]..])
        };
        let (mut a, mut b) = (0, n);
        while a + 1 < b {
            let k = (a + b) / 2;
            if self.width(font, &shorten(k)) <= max {
                a = k
            } else {
                b = k
            }
        }
        self.text(font, r, &shorten(a), color, DT_LEFT);
    }

    fn list_row(&self, r: RECT, active: bool, hover: bool) {
        if active || hover {
            let bg = if active { TINT } else { 0xeff1f5 };
            self.round(
                rect(6, r.top + 1, r.right - 11, r.bottom - r.top - 2),
                bg,
                bg,
                9,
            );
            if active {
                self.round(rect(6, r.top + 9, 3, r.bottom - r.top - 18), BLUE, BLUE, 3);
            }
        }
    }
}

impl App {
    pub(super) fn sidebar(&mut self, c: &Canvas, s: i32, bottom: i32) {
        c.bar(0, TOOLS, s - 1, TAB_END - TOOLS, BAR);
        c.bar(s - 1, TOOLS, 1, bottom - TOOLS, BORDER);
        if self.git_diff() {
            let labels = [
                (
                    Worktree,
                    tr("工作区", if s < 300 { "Worktree" } else { "Working tree" }),
                ),
                (ShowLog, tr("提交记录", "Commits")),
                (
                    ShowFiles,
                    tr("改动文件", if s < 334 { "Files" } else { "Changed files" }),
                ),
            ];
            for (i, (a, label)) in labels.into_iter().enumerate() {
                let start = 7 + (s - 12) * i as i32 / 3;
                let end = 7 + (s - 12) * (i as i32 + 1) / 3 - 3;
                self.button(c, rect(start, TOOLS + 3, end - start, 26), a, "", label);
            }
        } else {
            let half = (s - 21) / 2;
            self.button(
                c,
                rect(8, TOOLS + 3, half, 26),
                Worktree,
                "",
                tr("工作区", "Working tree"),
            );
            self.button(
                c,
                rect(12 + half, TOOLS + 3, half, 26),
                Commits,
                "",
                tr("提交历史", "History"),
            );
        }
        c.bar(0, TAB_END - 1, s, 1, BORDER);
        c.clip(rect(0, TAB_END, s - 1, bottom - TAB_END));
        if self.show_log() {
            self.commit_list(c, s, bottom)
        } else {
            self.changed_files(c, s, bottom)
        }
        c.unclip();
    }

    fn pin_button(&mut self, c: &Canvas, s: i32) -> i32 {
        let pin = match &self.file_context().base {
            Some(id) if s >= 288 => loc!("取消基准  {}", "Unpin  {}", &id[..8]),
            Some(_) => tr("取消基准", "Unpin").to_owned(),
            None => tr("固定基准", "Pin base").to_owned(),
        };
        let w = c.width(c.ui, &pin) + 42;
        let x = s - 8 - w;
        self.button(c, rect(x, TAB_END + 6, w, 27), Pin, "pin", &pin);
        x
    }

    fn commit_list(&mut self, c: &Canvas, s: i32, bottom: i32) {
        let session = self.log_context().clone();
        let total = session.log.len() as i32;
        let pages = session.page > 0 || session.more;
        c.bar(0, TAB_END, s - 1, HEAD, BAR);
        let pin = if self.sidebar_commit().is_some() && self.nav.pending().is_none() {
            self.pin_button(c, s)
        } else {
            s - PAD
        };
        let label = if self.nav.pending().is_some() {
            tr("正在读取…", "Loading…").to_owned()
        } else if pages {
            let first = session.page * PAGE_SIZE + 1;
            format!("{} – {}", first, first + (total as usize).saturating_sub(1))
        } else if total == 1 {
            tr("1 次提交", "1 commit").to_owned()
        } else {
            loc!("{total} 次提交", "{total} commits")
        };
        c.text(
            c.semibold,
            rect(PAD, TAB_END, pin - PAD - 4, HEAD),
            &label,
            DARK,
            DT_END_ELLIPSIS,
        );
        if total == 0 && self.nav.pending().is_none() {
            c.center(
                rect(0, TAB_END + HEAD, s - 1, 52),
                tr("这个仓库还没有提交", "No commits in this repository"),
                MID,
            );
        }
        let start = TAB_END + HEAD + 4;
        c.bar(0, start - 5, s - 1, 1, BORDER);
        let end = if pages { bottom - 36 } else { bottom };
        let capacity = ((end - start) / LOG_ROW).max(1);
        let selected = self.sidebar_commit();
        if self.log_count != capacity {
            if let Some(i) = selected.map(|i| i as i32)
                && (self.log_top..self.log_top + self.log_count).contains(&i)
            {
                self.log_top = self.log_top.max(i + 1 - capacity);
            }
            self.log_count = capacity;
        }
        self.log_top = self.log_top.clamp(0, (total - capacity).max(0));
        let end_x = s - PAD - 2;
        let hash_w = c.width(c.hash, "00000000") + 2;
        let date_w = c.width(c.small, "0000-00-00") + 4;
        let hash_x = end_x - date_w - 12 - hash_w;
        for (i, item) in session
            .log
            .iter()
            .enumerate()
            .skip(self.log_top as usize)
            .take(capacity as usize)
        {
            let y = start + (i as i32 - self.log_top) * LOG_ROW;
            let r = rect(4, y, s - 15, LOG_ROW);
            let active = selected == Some(i);
            let row_action = if self.git_diff() {
                Inspect(i)
            } else {
                Commit(i)
            };
            c.list_row(r, active, self.hover == row_action);
            let pinned = session.base.as_ref() == Some(&item.id);
            let title_x = if pinned {
                c.aa.glyph(c.dc, rect(PAD, y + 5, 17, 23), "pin", 0x139975);
                PAD + 22
            } else {
                PAD
            };
            c.label(
                rect(title_x, y + 5, end_x - title_x, 22),
                item.title(),
                if active { BLUE } else { DARK },
            );
            c.text(
                c.small,
                rect(PAD, y + 27, hash_x - PAD - 8, 21),
                &item.author,
                MID,
                DT_END_ELLIPSIS,
            );
            c.text(
                c.hash,
                rect(hash_x, y + 27, hash_w, 21),
                item.short(),
                if active { BLUE } else { MID },
                DT_LEFT,
            );
            c.text(
                c.small,
                rect(end_x - date_w, y + 27, date_w, 21),
                &item.date,
                MID,
                DT_RIGHT,
            );
            self.hits.push((r, row_action));
        }
        self.list_scrollbar(c, LogScroll, s, start, end);
        if pages {
            c.bar(0, end, s - 1, 36, BAR);
            c.bar(0, end, s - 1, 1, BORDER);
            c.center(
                rect(44, end, s - 88, 36),
                &loc!("第 {} 页", "Page {}", session.page + 1),
                MID,
            );
            self.button(c, rect(10, end + 4, 30, 28), Newer, "\u{e76b}", "");
            self.button(c, rect(s - 40, end + 4, 30, 28), Older, "\u{e76c}", "");
        }
    }

    // Draw last, without adding a hit target over the editor. Lengthy
    // messages are bounded by the window and remain available on click.
    pub(super) fn draw_commit_tip(&self, c: &Canvas, w: i32, h: i32) {
        let Some((anchor, _)) = self.hits.iter().find(|(_, a)| *a == InspectedDetails) else {
            return;
        };
        let session = self.file_context();
        let Some(rev) = session.selected() else {
            return;
        };
        let author = if rev.email.is_empty() {
            rev.author.clone()
        } else {
            format!("{}  <{}>", rev.author, rev.email)
        };
        let mut fields = vec![
            (tr("作者", "Author"), author.as_str(), c.ui),
            (tr("提交时间", "Committed"), rev.committed.as_str(), c.ui),
            (tr("提交号", "Commit"), rev.id.as_str(), c.hash),
        ];
        if let Some(base) = session.base.as_deref().filter(|id| *id != rev.id) {
            fields.push((tr("对比基准", "Base"), base, c.hash));
        } else if !rev.parents.is_empty() {
            fields.push((tr("父提交", "Parent"), rev.parents.as_str(), c.hash));
        }
        let width = (c.width(c.hash, &rev.id) + 122).max(460).min(w - 28);
        let left = (anchor.left - 8).clamp(8, (w - width - 8).max(8));
        let top = anchor.bottom + 5;
        let max_h = h - FOOT - top - 8;
        let inner = width - 32;
        let metadata = fields.len() as i32 * 23;
        let fixed = 12 + 10 + metadata + 48;
        if inner < 140 || max_h < fixed + 22 {
            return;
        }
        let title = rev.title();
        let body = rev.body();
        let title_h = c
            .paragraph(c.semibold, rect(0, 0, inner, 0), title, DARK, true)
            .clamp(21, (max_h - fixed).min(88));
        let room = max_h - fixed - title_h;
        let body_h = if body.is_empty() || room < 30 {
            0
        } else {
            (c.paragraph(c.ui, rect(0, 0, inner, 0), body, DARK, true) + 8).min(room.min(200))
        };
        let height = fixed + title_h + body_h;
        let x = left + 16;
        c.round(
            rect(left + 1, top + 3, width, height),
            0xcfd3dc,
            0xcfd3dc,
            11,
        );
        c.round(rect(left, top, width, height), WHITE, 0xc5cfde, 11);
        let mut y = top + 12;
        c.paragraph(c.semibold, rect(x, y, inner, title_h), title, DARK, false);
        y += title_h;
        if body_h > 0 {
            c.paragraph(c.ui, rect(x, y + 8, inner, body_h - 8), body, DARK, false);
            y += body_h;
        }
        y += 10;
        for (key, value, font) in fields {
            c.text(c.small, rect(x, y, 80, 23), key, MID, DT_LEFT);
            c.text(
                font,
                rect(x + 82, y, inner - 82, 23),
                value,
                DARK,
                DT_END_ELLIPSIS,
            );
            y += 23;
        }
        c.bar(x, y + 9, inner, 1, BORDER);
        c.text(
            c.small,
            rect(x, y + 10, inner, 36),
            tr(
                "点击提交号查看完整详情",
                "Click the commit hash for full details",
            ),
            BLUE,
            DT_LEFT,
        );
    }

    // Measure the row with the current UI font and DPI. The revision belongs
    // to the file list, which can differ from the open editor tab.
    fn file_header(&mut self, c: &Canvas, s: i32) -> i32 {
        let y = TAB_END;
        let session = self.file_context().clone();
        let (sum, unknown) = session.summary;
        let total = session.files.len();
        let mut label = if total == 1 {
            tr("1 个文件", "1 file").to_owned()
        } else {
            loc!("{total} 个文件", "{total} files")
        };
        let delta = Delta::new(c, Some(sum));
        let hash = session.selected().map(|rev| rev.short());
        let hash_w = hash.map_or(0, |id| c.width(c.hash, id) + 12);
        let label_w = c.width(c.semibold, &label) + 2;
        let compact = PAD + label_w + hash_w + delta.width + 22 + 78 > s;
        let (pad, gap, button, right) = if compact {
            (10, 5, 24, 6)
        } else {
            (PAD, 10, 28, 10)
        };
        let next = s - right - button;
        let prev = next - button - 1;
        let stats_end = prev - gap;
        let hash_font = if compact { c.small } else { c.hash };
        let hash_w = hash.map_or(0, |id| {
            c.width(hash_font, id) + if compact { 8 } else { 12 }
        });
        let mut count_w = label_w;
        let room =
            stats_end - delta.width - gap - pad - hash_w - if hash.is_some() { gap } else { 0 };
        if count_w > room && compact && hash.is_some() {
            label = loc!("{total} 项", "{total} files");
            count_w = c.width(c.semibold, &label) + 2;
        }
        let inline = unknown == 0 && count_w <= room;
        let height = if inline { HEAD } else { HEAD + 22 };
        c.bar(0, y, s - 1, height, BAR);
        c.bar(0, y + height - 1, s - 1, 1, BORDER);
        let count_w = count_w.min((prev - pad - hash_w - 2 * gap).max(0));
        c.text(
            c.semibold,
            rect(pad, y, count_w, HEAD),
            &label,
            DARK,
            DT_END_ELLIPSIS,
        );
        if let Some(id) = hash {
            let r = rect(pad + count_w + gap, y + 6, hash_w, 27);
            let hot = self.hover == InspectedDetails;
            if hot {
                let bg = if self.pressed == InspectedDetails {
                    0xd7dfec
                } else {
                    TINT
                };
                c.round(r, bg, bg, 8);
            }
            c.text(hash_font, r, id, BLUE, DT_CENTER);
            self.hits.push((r, InspectedDetails));
        }
        self.button(c, rect(prev, y + 5, button, 28), PrevFile, "\u{e76b}", "");
        self.button(c, rect(next, y + 5, button, 28), NextFile, "\u{e76c}", "");
        if inline {
            delta.draw(c, stats_end, y, HEAD);
        } else {
            let note = if unknown == 0 {
                tr("合计", "Total").to_owned()
            } else {
                loc!("{unknown} 项未计", "{unknown} excluded")
            };
            c.text(
                c.small,
                rect(pad, y + 33, (s - 2 * pad - delta.width - 8).max(0), 22),
                &note,
                MID,
                DT_END_ELLIPSIS,
            );
            delta.draw(c, s - pad, y + 33, 22);
        }
        y + height + 4
    }

    fn changed_files(&mut self, c: &Canvas, s: i32, bottom: i32) {
        let session = self.file_context().clone();
        let total = session.files.len();
        let start = self.file_header(c, s);
        let end_x = s - PAD - 2;
        let capacity = ((bottom - start) / FILE_ROW).max(1);
        if self.file_count != capacity {
            self.file_count = capacity;
            if self.sidebar_file().is_some() {
                self.visible_file()
            }
        }
        self.list = self.list.clamp(0, (total as i32 - capacity).max(0));
        if total == 0 {
            c.center(rect(0, start, s, 52), tr("没有改动", "No changes"), MID);
        }
        let selected = self.sidebar_file();
        for (i, e) in session
            .files
            .iter()
            .enumerate()
            .skip(self.list as usize)
            .take(capacity as usize)
        {
            let y = start + (i as i32 - self.list) * FILE_ROW;
            let r = rect(4, y, s - 15, FILE_ROW);
            let active = Some(i) == selected;
            c.list_row(r, active, self.hover == File(i));
            let (dir, file) = file_parts(&e.name);
            let (status, col) = file_status(e.kind);
            c.file_icon(PAD, y + 6, file);
            let left = PAD + 26;
            let delta = Delta::new(c, e.stats);
            c.path_part(
                rect(left, y + 3, (end_x - left - delta.width - 12).max(0), 21),
                file,
                false,
                if active { BLUE } else { DARK },
            );
            delta.draw(c, end_x, y + 3, 21);
            let tag_w = c.width(c.small, status) + 2;
            c.path_part(
                rect(left, y + 23, end_x - left - tag_w - 10, 19),
                dir,
                true,
                MID,
            );
            c.text(
                c.small,
                rect(end_x - tag_w, y + 23, tag_w, 19),
                status,
                col,
                DT_RIGHT,
            );
            self.hits.push((r, File(i)));
        }
        self.list_scrollbar(c, FileScroll, s, start, bottom)
    }

    fn list_scrollbar(&mut self, c: &Canvas, action: Act, s: i32, start: i32, end: i32) {
        let (n, count, offset, rail) = if action == LogScroll {
            (
                self.log_context().log.len() as i32,
                self.log_count,
                self.log_top,
                &mut self.log_rail,
            )
        } else {
            (
                self.file_context().files.len() as i32,
                self.file_count,
                self.list,
                &mut self.file_rail,
            )
        };
        let h = end - start - 3;
        if n <= count || h <= 0 {
            *rail = Rail::default();
            return;
        }
        let thumb = (h * count / n).max(22);
        *rail = Rail::new(start, h, thumb, n - count, offset);
        let hot = self.hover == action || self.drag == action;
        let w = if hot { 7 } else { 4 };
        let color = if hot { 0x94a0b3 } else { 0xc6cfdc };
        c.round(rect(s - 4 - w, rail.pos(), w, rail.thumb), color, color, w);
        self.hits.push((rect(s - 12, start, 9, h), action));
    }
}
