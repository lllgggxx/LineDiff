use super::*;

impl App {
    pub(super) fn welcome(&mut self, c: &Canvas, w: i32, h: i32) {
        c.bar(0, 0, w + 2, h + 2, WHITE);
        self.window_controls(c, w);
        let controls = w - frame::CONTROLS;
        self.button(
            c,
            rect(controls - 243, 6, 94, 30),
            Language,
            "\u{e774}",
            tr("English", "简体中文"),
        );
        c.bar(controls - 146, 13, 1, 16, BORDER);
        self.button(
            c,
            rect(controls - 140, 6, 124, 30),
            Theme,
            if dark() { "\u{e706}" } else { "\u{e708}" },
            if dark() {
                tr("浅色主题", "Light theme")
            } else {
                tr("暗色主题", "Dark theme")
            },
        );
        if self.recents.overlay {
            self.button(
                c,
                rect(16, 6, 168, 30),
                StartPage,
                "\u{e76b}",
                tr("返回上次视图  Esc", "Back to review  Esc"),
            );
        }
        let x = w / 2;
        let has_list = !self.recents.items.is_empty();
        let compact = has_list && h < 590;
        let y = if has_list {
            ((h - 460) / 4).clamp(50, 92)
        } else {
            (h / 2 - 130).max(53)
        };
        let logo = if compact {
            41
        } else if has_list {
            56
        } else {
            72
        };
        let logo_x = if compact { x - 88 } else { x - logo / 2 };
        let title_box = if compact {
            rect(x - 42, y - 3, 134, 46)
        } else {
            rect(0, y + logo + 5, w, 46)
        };
        let hint = title_box.bottom + 4;
        let button_y = hint + if has_list { 40 } else { 53 };
        unsafe {
            let area = aa::device(c.dc, rect(logo_x, y, logo, logo));
            let size = area.right - area.left;
            let icon = app_icon(size);
            if !icon.is_null() {
                let old = SaveDC(c.dc);
                SetMapMode(c.dc, MM_TEXT);
                DrawIconEx(
                    c.dc,
                    area.left,
                    area.top,
                    icon,
                    size,
                    size,
                    0,
                    null_mut(),
                    DI_NORMAL,
                );
                RestoreDC(c.dc, old);
                DestroyIcon(icon);
            }
            let brand = font_weight("Segoe UI", 34, false, 600);
            let old = SaveDC(c.dc);
            c.text(brand, title_box, "LineDiff", DARK, DT_CENTER);
            RestoreDC(c.dc, old);
            DeleteObject(brand);
        }
        let busy = self.loader.pending.is_some();
        c.center(
            rect(0, hint, w, 24),
            if busy {
                tr(
                    "正在读取改动…   Esc 取消",
                    "Loading changes…   Esc to cancel",
                )
            } else {
                tr(
                    "拖入一个 Git 仓库或两个文件，开始对比",
                    "Drop a Git repository or two files here to compare",
                )
            },
            MID,
        );
        if !busy {
            for (act, left, glyph, label, shortcut) in [
                (
                    Repo,
                    x - 184,
                    "\u{e838}",
                    tr("打开仓库", "Open repository"),
                    "Ctrl+G",
                ),
                (
                    Open,
                    x + 6,
                    "\u{e8c8}",
                    tr("对比文件", "Compare files"),
                    "Ctrl+O",
                ),
            ] {
                let r = rect(left, button_y, 178, 42);
                let hot = self.hover == act;
                let down = hot && self.pressed == act;
                let (bg, edge, fg) = if act == Repo {
                    let bg = if down {
                        0x2651ac
                    } else if hot {
                        0x285ed1
                    } else {
                        0x336de0
                    };
                    (bg, bg, 0xfdfefe)
                } else {
                    (
                        if down {
                            TINT
                        } else if hot {
                            0xedf3fc
                        } else {
                            WHITE
                        },
                        if hot { BLUE } else { 0xcfd3dc },
                        DARK,
                    )
                };
                c.round(r, bg, edge, 13);
                let pad = if english() {
                    if act == Repo { 20 } else { 28 }
                } else {
                    44
                };
                let ic = rect(left + pad, r.top, 20, 42);
                if !c.aa.glyph(c.dc, ic, glyph, fg) {
                    c.text(c.icon, ic, glyph, fg, DT_CENTER);
                }
                c.label(rect(left + pad + 28, r.top, 145 - pad, 42), label, fg);
                c.text(
                    c.small,
                    rect(left, r.bottom + 6, 178, 23),
                    shortcut,
                    MID,
                    DT_CENTER,
                );
                self.hits.push((r, act));
            }
        }
        if has_list && !busy {
            self.recent_lists(c, w, h, button_y + 85);
            self.button(
                c,
                rect(w / 2 - 65, h - 45, 130, 28),
                ClearRecent,
                "trash",
                tr("清空历史记录", "Clear history"),
            );
        }
        let (note, tint) = if self.recents.issue {
            (
                tr(
                    "无法保存或读取本地历史记录",
                    "Cannot read or save local history",
                ),
                DEL,
            )
        } else if matches!(self.hover, Forget(_)) {
            (
                tr("仅移除记录，保留原文件", "Remove from history only"),
                MID,
            )
        } else {
            (concat!("v", env!("CARGO_PKG_VERSION")), MID)
        };
        c.text(
            c.small,
            rect(22, h - 43, w / 2 - 100, 26),
            note,
            tint,
            DT_LEFT | DT_END_ELLIPSIS,
        );
        self.button(
            c,
            rect(w - 160, h - 44, 144, 28),
            Help,
            "",
            tr("快捷键   F1", "Shortcuts   F1"),
        );
    }
}

impl App {
    fn recent_lists(&mut self, c: &Canvas, w: i32, h: i32, top: i32) {
        let span = ((w - 110) / 2).min(461);
        let row_h = if h < 590 { 49 } else { 56 };
        let first = top + 39;
        let visible = ((h - 58 - first) / row_h).clamp(1, 8) as usize;
        self.recents.visible = visible;
        for col in 0..2 {
            let x = if col == 0 {
                w / 2 - span - 23
            } else {
                w / 2 + 23
            };
            let end = x + span;
            let total = self.recents.count(col);
            self.recents.scroll(col, 0);
            let offset = self.recents.offset[col];
            let title = if col == 0 {
                tr("最近项目", "Recent projects")
            } else {
                tr("最近对比", "Recent comparisons")
            };
            c.label(
                rect(x + 4, top, span - 132, 34),
                &format!("{title}   ·   {total}"),
                DARK,
            );
            c.bar(x, top + 34, span, 1, BORDER);
            if total > visible {
                c.text(
                    c.small,
                    rect(end - 151, top, 88, 34),
                    &format!(
                        "{}–{} / {}",
                        offset + 1,
                        (offset + visible).min(total),
                        total
                    ),
                    MID,
                    DT_RIGHT,
                );
                for back in [true, false] {
                    let r = rect(end - if back { 55 } else { 27 }, top + 4, 26, 26);
                    let icon = if back { "\u{e76b}" } else { "\u{e76c}" };
                    if (back && offset == 0) || (!back && offset + visible >= total) {
                        c.aa.glyph(c.dc, r, icon, 0xa9afbb);
                    } else {
                        self.button(c, r, RecentPage(col, back), "", "");
                        c.aa.glyph(c.dc, r, icon, MID);
                    }
                }
            }
            if total == 0 {
                c.label(
                    rect(x + 4, first, span - 8, row_h),
                    if col == 0 {
                        tr("暂无最近项目", "No recent projects")
                    } else {
                        tr("暂无最近对比", "No recent comparisons")
                    },
                    MID,
                );
            }
            for (pos, (i, record)) in self
                .recents
                .items
                .iter()
                .enumerate()
                .filter(|(_, r)| r.column() == col)
                .skip(offset)
                .take(visible)
                .enumerate()
            {
                let y = first + pos as i32 * row_h;
                let hot = matches!(self.hover,Reopen(j)|Forget(j) if j==i);
                let bounds = rect(x - 3, y + 1, span + 6, row_h - 2);
                if hot {
                    let bg = if self.pressed == Reopen(i) {
                        TINT
                    } else {
                        0xedf3fc
                    };
                    c.round(bounds, bg, bg, 11);
                }
                let RecentLabel {
                    icon,
                    name,
                    detail,
                    color,
                    tag,
                } = RecentLabel::new(record);
                let cy = y + row_h / 2;
                let ic = rect(x + 6, cy - 13, 26, 26);
                let shade = match record {
                    Recent::Project(_) => 0xddeafa,
                    Recent::Pair(..) => 0xd9f2e6,
                    _ => 0xede5fd,
                };
                c.round(ic, shade, shade, 10);
                c.aa.glyph(c.dc, ic, icon, color);
                let text_x = x + 43;
                let text_w = end - 36 - text_x;
                let badge = if tag.is_empty() {
                    0
                } else {
                    (tag.chars().count() as i32 * 8 + 18)
                        .max(64)
                        .min(text_w / 2)
                };
                c.text(
                    c.ui,
                    rect(text_x, cy - 21, text_w - badge, 21),
                    &name,
                    if self.hover == Reopen(i) { BLUE } else { DARK },
                    DT_END_ELLIPSIS,
                );
                if badge > 0 {
                    c.text(
                        c.small,
                        rect(end - 36 - badge, cy - 21, badge, 21),
                        &tag,
                        MID,
                        DT_RIGHT | DT_END_ELLIPSIS,
                    );
                }
                c.text(
                    c.small,
                    rect(text_x, cy, text_w, 21),
                    &detail,
                    MID,
                    DT_PATH_ELLIPSIS | DT_END_ELLIPSIS,
                );
                let remove = rect(end - 27, cy - 12, 25, 25);
                let del = self.hover == Forget(i);
                if del {
                    c.round(remove, TINT, TINT, 9);
                }
                c.aa.glyph(c.dc, remove, "\u{e711}", if del { DEL } else { 0x818897 });
                self.hits.push((
                    rect(bounds.left, y + 1, end - 31 - bounds.left, row_h - 2),
                    Reopen(i),
                ));
                self.hits.push((remove, Forget(i)));
            }
        }
    }
}

struct RecentLabel {
    icon: &'static str,
    name: String,
    detail: String,
    color: u32,
    tag: String,
}
impl RecentLabel {
    fn new(r: &Recent) -> Self {
        fn name(p: &std::path::Path) -> String {
            p.file_name()
                .unwrap_or(p.as_os_str())
                .to_string_lossy()
                .into_owned()
        }
        match r {
            Recent::Project(p) => Self {
                icon: "\u{e838}",
                name: name(p),
                detail: p.display().to_string(),
                color: BLUE,
                tag: String::new(),
            },
            Recent::Pair(a, b) => {
                let detail = if a.parent() == b.parent() {
                    a.parent().unwrap_or(a).display().to_string()
                } else {
                    format!(
                        "{}   ↔   {}",
                        a.parent().unwrap_or(a).display(),
                        b.parent().unwrap_or(b).display()
                    )
                };
                Self {
                    icon: "\u{e8c8}",
                    name: format!("{}  ↔  {}", name(a), name(b)),
                    detail,
                    color: ADD,
                    tag: String::new(),
                }
            }
            Recent::Git {
                root,
                name: file,
                rev,
            } => {
                let tag = match rev {
                    None => tr("工作区", "Working tree").to_owned(),
                    Some(r) => {
                        if let Some(base) = &r.base {
                            format!("{} → {}", &base[..7], &r.id[..7])
                        } else {
                            r.id[..8].to_string()
                        }
                    }
                };
                Self {
                    icon: if rev.is_some() { "commit" } else { "split" },
                    name: name(file.as_ref()),
                    detail: format!("{}   ·   {file}", name(root)),
                    color: 0x7e50a7,
                    tag,
                }
            }
        }
    }
}
