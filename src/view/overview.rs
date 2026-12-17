use super::*;

impl Canvas {
    // Measure and paint with identical wrapping flags so long commit messages
    // keep their paragraph breaks and push the file list down by the right amount.
    pub(super) fn paragraph(
        &self,
        font: HFONT,
        mut r: RECT,
        text: &str,
        color: u32,
        measure: bool,
    ) -> i32 {
        let buf = wide(text);
        let flags = DT_LEFT | DT_WORDBREAK | DT_NOPREFIX | DT_EXPANDTABS | DT_EXTERNALLEADING;
        unsafe {
            SelectObject(self.dc, font);
            SetTextColor(self.dc, rgb(color));
            DrawTextW(
                self.dc,
                buf.as_ptr(),
                buf.len() as i32 - 1,
                &mut r,
                if measure { flags | DT_CALCRECT } else { flags },
            )
        }
    }
}

impl App {
    pub(super) fn overview_tools(&mut self, c: &Canvas, w: i32) {
        if self.session.workspace.is_some() {
            self.button(
                c,
                rect(12, 8, 112, 28),
                Repo,
                "\u{e838}",
                tr("打开仓库", "Open repo"),
            );
            self.button(
                c,
                rect(126, 8, 103, 28),
                Open,
                "\u{e8c8}",
                tr("对比文件", "Compare"),
            );
            c.bar(234, 12, 1, 20, 0xd8dbe2);
            self.button(
                c,
                rect(240, 8, 94, 28),
                Refresh,
                "\u{e72c}",
                tr("刷新", "Refresh"),
            );
            self.button(c, rect(336, 8, 28, 28), ToggleSide, "\u{e700}", "");
            self.button(
                c,
                rect(w - 181, 8, 95, 28),
                Commits,
                "commit",
                tr("提交历史", "History"),
            );
            c.bar(w - 80, 12, 1, 20, 0xd8dbe2);
            self.button(c, rect(w - 40, 8, 28, 28), Menu, "\u{e712}", "");
            return;
        }
        let mut x = 12;
        for (a, glyph, label, width) in [
            (PrevCommit, "\u{e74a}", tr("上一条", "Previous"), 96),
            (NextCommit, "\u{e74b}", tr("下一条", "Next"), 78),
            (Repo, "\u{e838}", tr("打开仓库", "Open repo"), 112),
            (Open, "\u{e8c8}", tr("对比文件", "Compare"), 103),
            (Refresh, "\u{e72c}", "", 28),
            (ToggleSide, "\u{e700}", "", 28),
        ] {
            if a == Repo {
                c.bar(x + 5, 12, 1, 20, 0xd8dbe2);
                x += 12;
            }
            let compact = match a {
                PrevCommit | NextCommit => w < 880,
                Repo | Open => w < 770,
                _ => false,
            };
            let width = if compact { 30 } else { width };
            self.button(
                c,
                rect(x, 8, width, 28),
                a,
                glyph,
                if compact { "" } else { label },
            );
            x += width + 1;
        }
        self.button(
            c,
            rect(w - 300, 8, 115, 28),
            CopyMessage,
            "",
            tr("复制说明", "Copy message"),
        );
        self.button(
            c,
            rect(w - 184, 8, 100, 28),
            CopyHash,
            "\u{e8c8}",
            tr("复制提交号", "Copy hash"),
        );
        c.bar(w - 80, 12, 1, 20, 0xd8dbe2);
        self.button(c, rect(w - 40, 8, 28, 28), Menu, "\u{e712}", "");
    }

    pub(super) fn overview(&mut self, c: &Canvas, left: i32, w: i32, bottom: i32) {
        let session = self.session.clone();
        let Source::Repo(root, head) = &session.source else {
            return;
        };
        let top = TAB_END;
        let height = (bottom - top).max(1);
        let pad = if w - left > 760 { 28 } else { 18 };
        let x = left + pad;
        let end = w - pad - 6;
        let width = (end - x).max(1);
        let gap = if width < 560 { 76 } else { 90 };
        let (stats, unknown) = session.summary;
        let count = session.files.len();
        let mut fields = Vec::new();
        let (title, body, group);
        let (author, committer, project, path);
        let workspace = session.workspace.as_ref();
        if let Some(info) = workspace {
            project = root
                .file_name()
                .unwrap_or(root.as_os_str())
                .to_string_lossy();
            path = root.to_string_lossy();
            title = project.as_ref();
            body = path.as_ref();
            let branch = if info.branch.is_empty() {
                if head.is_empty() {
                    tr("尚无提交", "No commits")
                } else {
                    tr("分离的 HEAD", "Detached HEAD")
                }
            } else {
                &info.branch
            };
            fields.push((tr("当前分支", "Branch"), branch, c.ui));
            if head.is_empty() {
                fields.push((
                    tr("对比基准", "Base"),
                    tr(
                        "尚无提交，按当前文件统计",
                        "No commits yet. All current files are included.",
                    ),
                    c.ui,
                ))
            } else {
                fields.push(("HEAD", head.as_str(), c.hash))
            }
            group = loc!(
                "工作区改动    ·    {count} 个文件",
                "Working tree    ·    Files  {count}"
            );
        } else if let Some(rev) = session.selected() {
            title = rev.title();
            body = rev.body();
            let base = session.base.as_ref().filter(|id| *id != &rev.id);
            let parents = rev.parents.split_whitespace().collect::<Vec<_>>();
            author = format!("{}  <{}>", rev.author, rev.email);
            committer = format!("{}  <{}>", rev.committer, rev.committer_email);
            fields.push((tr("作者", "Author"), author.as_str(), c.ui));
            if author != committer {
                fields.push((tr("提交者", "Committer"), committer.as_str(), c.ui))
            }
            if rev.authored != rev.committed {
                fields.push((tr("作者时间", "Authored"), rev.authored.as_str(), c.ui))
            }
            fields.push((tr("提交时间", "Committed"), rev.committed.as_str(), c.ui));
            fields.push((tr("提交号", "Commit"), rev.id.as_str(), c.hash));
            if parents.is_empty() {
                fields.push((
                    tr("父提交", "Parent"),
                    tr("无（初始提交）", "None (initial commit)"),
                    c.ui,
                ))
            }
            for (i, id) in parents.iter().enumerate() {
                fields.push((
                    if i == 0 {
                        tr("父提交", "Parent")
                    } else {
                        ""
                    },
                    *id,
                    c.hash,
                ));
            }
            group = if let Some(id) = base {
                loc!(
                    "对比固定基准 {}    ·    {count} 个文件",
                    "Compared with {}    ·    Files  {count}",
                    &id[..8]
                )
            } else if parents.len() > 1 {
                loc!(
                    "对比第一父提交    ·    {count} 个文件",
                    "Compared with first parent    ·    Files  {count}"
                )
            } else {
                loc!(
                    "本次提交改动    ·    {count} 个文件",
                    "Changes in this commit    ·    Files  {count}"
                )
            };
        } else {
            return;
        }
        let collapsed = workspace.is_none() && self.compact_details;
        let title_width = if workspace.is_some() {
            width
        } else {
            width - 126
        };
        let title_h = if collapsed {
            26
        } else {
            c.paragraph(c.title, rect(0, 0, title_width, 0), title, DARK, true)
                .max(26)
        };
        let body_h = if workspace.is_some() {
            26
        } else if body.is_empty() || collapsed {
            0
        } else {
            c.paragraph(c.ui, rect(0, 0, width, 0), body, DARK, true) + 12
        };
        let field_h = 27;
        let n = stats.added.max(stats.removed).max(1).ilog10() as i32 + 1;
        let stat_width = (n * 8 + 18).max(56) * 2;
        let stacked_dir = width - stat_width < 514;
        let row_h = if stacked_dir { 46 } else { 36 };
        let table_head = if count > 0 { 30 } else { 0 };
        if collapsed {
            fields.clear();
        }
        let file_y = 22
            + title_h
            + body_h
            + if collapsed {
                12
            } else {
                14 + field_h * (fields.len() as i32 + if workspace.is_some() { 2 } else { 0 }) + 20
            }
            + 42
            + table_head;
        let total = file_y + row_h * (count.max(1) as i32) + 20;
        self.page = (height / self.lh()).max(1);
        self.max = (total - height).max(0);
        self.max_x = 0;
        self.horiz = 0;
        self.scroll = self.scroll.clamp(0, self.max);
        self.dest = self.dest.clamp(0, self.max);
        self.clip_end = bottom;
        let origin = top - self.scroll;
        c.clip(rect(left, top, w - left, height));
        let mut y = origin + 22;
        if collapsed {
            c.text(
                c.title,
                rect(x, y, title_width, title_h),
                title,
                DARK,
                DT_END_ELLIPSIS,
            );
        } else {
            c.paragraph(
                c.title,
                rect(x, y, title_width, title_h),
                title,
                DARK,
                false,
            );
        }
        if workspace.is_none() && y >= top && y + 28 <= bottom {
            let (glyph, caption) = if collapsed {
                ("expand", tr("展开详情", "Show details"))
            } else {
                ("collapse", tr("收起详情", "Hide details"))
            };
            self.button(
                c,
                rect(end - 112, y, 112, 28),
                ToggleDetails,
                glyph,
                caption,
            );
        }
        y += title_h;
        if workspace.is_some() {
            c.text(
                c.ui,
                rect(x, y + 3, width, body_h - 3),
                body,
                MID,
                DT_END_ELLIPSIS | DT_PATH_ELLIPSIS,
            );
        } else if body_h > 0 {
            c.paragraph(c.ui, rect(x, y + 12, width, body_h - 12), body, DARK, false);
        }
        y += body_h;
        if !collapsed {
            y += 14;
        }
        for (key, value, f) in fields {
            c.label(rect(x, y, gap - 5, field_h), key, MID);
            c.text(
                f,
                rect(x + gap, y, width - gap, field_h),
                value,
                DARK,
                DT_END_ELLIPSIS,
            );
            y += field_h;
        }
        if let Some(info) = workspace {
            c.label(rect(x, y, gap - 5, field_h), tr("文件状态", "Files"), MID);
            let span = ((width - gap) / 4).min(135);
            for (i, (tag, n, color)) in [
                (tr("修改", "Modified"), info.modified, BLUE),
                (tr("新增", "Added"), info.added, ADD),
                (tr("删除", "Deleted"), info.removed, DEL),
                (tr("未跟踪", "Untracked"), info.untracked, 0x925c16),
            ]
            .into_iter()
            .enumerate()
            {
                c.label(
                    rect(x + gap + span * i as i32, y, span - 3, field_h),
                    &format!("{tag}  {n}"),
                    if n == 0 { MID } else { color },
                );
            }
            y += field_h;
            c.label(rect(x, y, gap - 5, field_h), tr("改动行数", "Lines"), MID);
            let offset = (width - gap).min(480) / 3;
            c.label(
                rect(x + gap, y, offset - 3, field_h),
                &loc!("+{} 行", "+{}", stats.added),
                ADD,
            );
            c.label(
                rect(x + gap + offset, y, offset - 3, field_h),
                &loc!("−{} 行", "−{}", stats.removed),
                DEL,
            );
            if unknown > 0 {
                c.label(
                    rect(x + gap + 2 * offset, y, width - gap - 2 * offset, field_h),
                    &loc!("{unknown} 个文件未计入行数", "Excluded files  {unknown}"),
                    MID,
                );
            }
            y += field_h;
        }
        y += if collapsed { 12 } else { 20 };
        c.bar(x, y, width, 1, BORDER);
        let stat_x = end - stat_width - 26;
        let state_x = stat_x - 86;
        let names = state_x - x - 12;
        let dir_x = x + (names * 47 / 100).clamp(180, 380);
        let unknown_text = if unknown > 0 {
            loc!("{unknown} 项未计入行数", "{unknown} excluded")
        } else {
            String::new()
        };
        let limit = if workspace.is_some() {
            end
        } else {
            stat_x - 12
        };
        let note_w = c.width(c.small, &unknown_text) + 10;
        let note = unknown > 0
            && workspace.is_none()
            && limit - x >= c.width(c.semibold, &group) + note_w + 16;
        c.text(
            c.semibold,
            rect(x, y, limit - x - if note { note_w } else { 0 }, 42),
            &group,
            DARK,
            DT_END_ELLIPSIS,
        );
        if note {
            c.text(
                c.small,
                rect(limit - note_w, y, note_w, 42),
                &unknown_text,
                MID,
                DT_RIGHT,
            );
        }
        if workspace.is_none() {
            c.counts(Some(stats), rect(stat_x, y, stat_width, 42), true);
        }
        y += 42;
        // The column names stay above a long list. Clipping and hit-testing
        // both use this same line so a row behind the header cannot be opened.
        let heading = y.max(top);
        let rows_top = heading + table_head;
        if count > 0 {
            c.bar(x - 7, heading, width + 12, table_head, BAR);
            c.text(
                c.small,
                rect(x, heading, names, table_head),
                if stacked_dir {
                    tr("文件 / 目录", "File / Folder")
                } else {
                    tr("文件名", "File")
                },
                MID,
                DT_LEFT,
            );
            if !stacked_dir {
                c.text(
                    c.small,
                    rect(dir_x, heading, state_x - dir_x - 8, table_head),
                    tr("所在目录", "Folder"),
                    MID,
                    DT_LEFT,
                );
            }
            c.text(
                c.small,
                rect(state_x, heading, 78, table_head),
                tr("状态", "Status"),
                MID,
                DT_CENTER,
            );
            c.text(
                c.small,
                rect(stat_x, heading, stat_width / 2 - 4, table_head),
                tr("新增行", "Added"),
                MID,
                DT_RIGHT,
            );
            c.text(
                c.small,
                rect(stat_x + stat_width / 2, heading, stat_width / 2, table_head),
                tr("删除行", "Deleted"),
                MID,
                DT_RIGHT,
            );
            y += table_head;
        }
        debug_assert_eq!(y, origin + file_y);
        if count == 0 {
            c.label(
                rect(x, y, width, 36),
                if workspace.is_some() {
                    tr("工作区干净，当前没有改动", "Working tree clean")
                } else {
                    tr("没有文件改动", "No files changed")
                },
                MID,
            )
        }
        c.clip(rect(left, rows_top, w - left, (bottom - rows_top).max(0)));
        let first = ((rows_top - y) / row_h).max(0) as usize;
        for (i, entry) in session.files.iter().enumerate().skip(first) {
            let row = y + i as i32 * row_h;
            if row >= bottom {
                break;
            }
            let hit = RECT {
                left: x - 7,
                top: row.max(rows_top),
                right: end + 5,
                bottom: (row + row_h).min(bottom),
            };
            if hit.bottom <= hit.top {
                continue;
            }
            let hot = self.hover == File(i);
            if hot {
                let bg = if self.pressed == File(i) {
                    TINT
                } else {
                    0xedf3fc
                };
                c.round(rect(x - 7, row + 1, width + 12, row_h - 2), bg, bg, 8);
            }
            let (label, tint) = file_status(entry.kind);
            let (dir, file) = file_parts(&entry.name);
            let (name_rect, dir_rect) = if stacked_dir {
                (
                    rect(x + 27, row + 3, names - 27, 21),
                    rect(x + 27, row + 23, names - 27, 19),
                )
            } else {
                (
                    rect(x + 27, row, dir_x - x - 42, row_h),
                    rect(dir_x, row, state_x - dir_x - 10, row_h),
                )
            };
            c.file_icon(x, row + if stacked_dir { 6 } else { 9 }, file);
            c.path_part(name_rect, file, false, if hot { BLUE } else { DARK });
            c.path_part(dir_rect, dir, true, MID);
            c.text(
                c.small,
                rect(state_x, row, 78, row_h),
                label,
                tint,
                DT_CENTER,
            );
            c.counts(entry.stats, rect(stat_x, row, stat_width, row_h), false);
            c.aa.glyph(
                c.dc,
                rect(end - 18, row, 18, row_h),
                "\u{e76c}",
                if hot { BLUE } else { 0xa1a9b5 },
            );
            self.hits.push((hit, File(i)));
        }
        c.unclip();
        c.unclip();
        if self.max > 0 {
            let size = (height as i64 * height as i64 / total as i64).max(26) as i32;
            let rail = Rail::new(top, height, size, self.max, self.scroll);
            self.rails[1] = rail;
            let col = if self.hover == VScroll(1) || self.drag == VScroll(1) {
                0xb4bac5
            } else {
                0xdcdfe4
            };
            c.round(rect(w - 11, rail.pos(), 8, size), col, col, 8);
            self.hits.push((rect(w - 15, top, 15, height), VScroll(1)));
        }
        if left > 0 {
            if self.hover == Divider || self.drag == Divider {
                c.bar(left - 1, TOOLS, 2, bottom - TOOLS, BLUE)
            }
            self.hits
                .push((rect(left - 3, TOOLS, 6, bottom - TOOLS), Divider));
        }
    }
}
