//! GDI rendering, hit testing and cached source rows. Layout uses logical
//! 96-DPI coordinates. Source glyph advances and bitmap copies use physical
//! pixels to avoid cumulative rounding errors on scaled monitors.
use super::*;
mod overview;
mod sidebar;
mod welcome;

pub(super) const TOOLS: i32 = 43;
pub(super) const TAB_END: i32 = TOOLS + 33;
pub(super) const HEADER: i32 = TAB_END + 30;
const FOOT: i32 = 26;
pub(super) const WHITE: u32 = 0xffffff;
pub(super) const INK: u32 = 0x0a0a0a;
const MID: u32 = 0x617087;
const BLUE: u32 = 0x235fba;
const DARK: u32 = 0x22242b;
const ADD: u32 = 0x127449;
const DEL: u32 = 0xb33c42;
const TINT: u32 = 0xe0ecff;
const BORDER: u32 = 0xe6e9ef;
const BAR: u32 = 0xf7f8fa;
const FILL: [u32; 3] = [0xe6eef9, 0xe0f4df, 0xf1f1f1];
const STRONG: [u32; 3] = [0xc1d8f5, 0xbde6be, 0xd6d6d6];
const MARK: [u32; 3] = [0x91b7e4, 0x80d785, 0xb6b6b6];
pub fn mono() -> String {
    if let Some(base) = std::env::var_os("ProgramFiles")
        && let Ok(dirs) = std::fs::read_dir(PathBuf::from(base).join("JetBrains"))
    {
        for dir in dirs.flatten() {
            let p = dir.path().join("jbr/lib/fonts/JetBrainsMono-Regular.ttf");
            if p.is_file()
                && unsafe {
                    AddFontResourceExW(wide(&p.to_string_lossy()).as_ptr(), FR_PRIVATE, null())
                } > 0
            {
                let i = p.with_file_name("JetBrainsMono-Italic.ttf");
                unsafe {
                    AddFontResourceExW(wide(&i.to_string_lossy()).as_ptr(), FR_PRIVATE, null());
                }
                return "JetBrains Mono".into();
            }
        }
    }
    "Consolas".into()
}
pub(super) fn rgb(c: u32) -> u32 {
    let c = prefs::color(c);
    (c & 255) << 16 | c & 0xff00 | c >> 16
}
fn file_parts(path: &str) -> (&str, &str) {
    path.rsplit_once('/')
        .unwrap_or((tr("根目录", "Project root"), path))
}

fn file_status(kind: char) -> (&'static str, u32) {
    match kind {
        'A' => (tr("新增", "Added"), ADD),
        '?' => (tr("未跟踪", "Untracked"), 0x925c16),
        'U' => (tr("冲突", "Conflict"), DEL),
        'D' => (tr("删除", "Deleted"), DEL),
        'R' => (tr("重命名", "Renamed"), BLUE),
        _ => (tr("修改", "Modified"), BLUE),
    }
}

fn rect(x: i32, y: i32, w: i32, h: i32) -> RECT {
    RECT {
        left: x,
        top: y,
        right: x + w,
        bottom: y + h,
    }
}
struct Canvas {
    aa: aa::Cache,
    dc: HDC,
    ui: HFONT,
    semibold: HFONT,
    title: HFONT,
    hash: HFONT,
    small: HFONT,
    code: HFONT,
    italic: HFONT,
    icon: HFONT,
    numbers: HFONT,
    cw: i32,
    lh: i32,
}
pub(super) fn font(f: &str, h: i32, i: bool) -> HFONT {
    font_weight(f, h, i, 400)
}
fn font_weight(f: &str, h: i32, i: bool, weight: i32) -> HFONT {
    unsafe {
        CreateFontW(
            -h,
            0,
            0,
            0,
            weight,
            i as _,
            0,
            0,
            1,
            0,
            0,
            CLEARTYPE_QUALITY as _,
            0,
            wide(f).as_ptr(),
        )
    }
}
impl Canvas {
    fn new(dc: HDC, mono: &str, z: i32, dpi: i32) -> Self {
        unsafe {
            let pixels = ((14 + z) * dpi + 48) / 96;
            let code = font(mono, pixels, false);
            let mut size = SIZE::default();
            let state = SaveDC(dc);
            SetMapMode(dc, MM_TEXT);
            SelectObject(dc, code);
            GetTextExtentPoint32W(dc, wide("M").as_ptr(), 1, &mut size);
            RestoreDC(dc, state);
            SetBkMode(dc, TRANSPARENT as _);
            Self {
                aa: Default::default(),
                dc,
                ui: font(
                    tr("Microsoft YaHei UI", "Segoe UI"),
                    if english() { 14 } else { 13 },
                    false,
                ),
                semibold: font_weight(
                    tr("Microsoft YaHei UI", "Segoe UI"),
                    if english() { 14 } else { 13 },
                    false,
                    600,
                ),
                title: font_weight(tr("Microsoft YaHei UI", "Segoe UI"), 19, false, 600),
                hash: font(mono, 13, false),
                small: font(
                    tr("Microsoft YaHei UI", "Segoe UI"),
                    if english() { 13 } else { 12 },
                    false,
                ),
                code,
                numbers: font(mono, 14 + z, false),
                italic: font(mono, pixels, true),
                icon: font("Segoe MDL2 Assets", 13, false),
                cw: size.cx.max(5),
                lh: 24 + z * 3 / 2,
            }
        }
    }
    fn fill(&self, r: RECT, c: u32) {
        unsafe {
            SetDCBrushColor(self.dc, rgb(c));
            FillRect(self.dc, &r, GetStockObject(DC_BRUSH));
        }
    }
    fn bar(&self, x: i32, y: i32, w: i32, h: i32, c: u32) {
        self.fill(rect(x, y, w, h), c)
    }
    fn round(&self, r: RECT, c: u32, edge: u32, d: i32) {
        if self.aa.round(self.dc, r, c, edge, d) {
            return;
        }
        unsafe {
            SelectObject(self.dc, GetStockObject(DC_BRUSH));
            SelectObject(self.dc, GetStockObject(DC_PEN));
            SetDCBrushColor(self.dc, rgb(c));
            SetDCPenColor(self.dc, rgb(edge));
            RoundRect(self.dc, r.left, r.top, r.right, r.bottom, d, d);
        }
    }
    fn text(&self, f: HFONT, r: RECT, s: &str, c: u32, flags: u32) {
        unsafe {
            let txt = wide(s);
            let mut r = r;
            SelectObject(self.dc, f);
            SetTextColor(self.dc, rgb(c));
            DrawTextW(
                self.dc,
                txt.as_ptr(),
                txt.len() as i32 - 1,
                &mut r,
                DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX | flags,
            );
        }
    }

    fn width(&self, font: HFONT, s: &str) -> i32 {
        if s.is_empty() {
            return 0;
        }
        let text = wide(s);
        let mut size = SIZE::default();
        unsafe {
            SelectObject(self.dc, font);
            GetTextExtentPoint32W(self.dc, text.as_ptr(), text.len() as i32 - 1, &mut size);
        }
        size.cx
    }
    fn counts(&self, stats: Option<Stats>, r: RECT, total: bool) {
        if let Some(v) = stats {
            let mid = (r.left + r.right) / 2;
            for (x, n, sign, col) in [(mid - 4, v.added, "+", ADD), (r.right, v.removed, "−", DEL)]
            {
                if !total && n == 0 && v != Stats::default() {
                    continue;
                }
                self.text(
                    self.small,
                    rect(
                        x - (mid - r.left) + 4,
                        r.top,
                        mid - r.left - 4,
                        r.bottom - r.top,
                    ),
                    &format!("{sign}{n}"),
                    if n == 0 { MID } else { col },
                    DT_RIGHT,
                );
            }
        } else {
            self.text(self.small, r, "—", MID, DT_RIGHT)
        }
    }
    fn file_icon(&self, x: i32, y: i32, name: &str) {
        let ext = name.rsplit_once('.').map_or("", |(_, ext)| ext);
        let (glyph, col, bg) = match ext {
            "h" | "hpp" => ("H", 0x7e50a7, 0xede5fd),
            "c" | "cpp" | "cc" => ("C", 0x235fb6, 0xddeafa),
            "rs" => ("R", 0x9a4816, 0xffe6ce),
            "py" => ("P", 0x12616f, 0xc9f0f2),
            "toml" | "ini" | "cfg" | "json" => ("{}", 0x29644c, 0xd9f2e6),
            _ => ("≡", 0x55647b, 0xe8ebf1),
        };
        self.round(rect(x, y, 18, 18), bg, bg, 6);
        self.text(self.small, rect(x, y - 1, 18, 19), glyph, col, DT_CENTER);
    }
    fn label(&self, r: RECT, s: &str, c: u32) {
        self.text(self.ui, r, s, c, DT_END_ELLIPSIS)
    }
    fn center(&self, r: RECT, s: &str, c: u32) {
        self.text(self.ui, r, s, c, DT_CENTER)
    }
    fn clip(&self, r: RECT) {
        unsafe {
            SaveDC(self.dc);
            IntersectClipRect(self.dc, r.left, r.top, r.right, r.bottom);
        }
    }
    fn unclip(&self) {
        unsafe {
            RestoreDC(self.dc, -1);
        }
    }
    fn code(&self, r: RECT, row: &Row, kind: usize, side: usize, key: Key, query: &str) {
        // Measure and place each token in physical pixels. Rounding the advance to
        // a logical unit would accumulate gaps on fractional DPI displays.
        let r = aa::device(self.dc, r);
        let state = unsafe {
            let state = SaveDC(self.dc);
            SetMapMode(self.dc, MM_TEXT);
            state
        };
        let chars: Vec<char> = row.text.chars().collect();
        let mut j = 0;
        let Key { hor, selected, .. } = key;
        let mut x = r.left - self.cw * hor;
        let mut matches = Vec::new();
        if !query.is_empty() {
            let mut prev = 0;
            for (at, found) in row.text.match_indices(query) {
                let start = matches.len() + row.text[prev..at].chars().count();
                matches.resize(start, false);
                matches.resize(start + found.chars().count(), true);
                prev = at + found.len();
            }
        }
        let mut caret = None;
        if let Some((a, b)) = selected {
            let start = chars.iter().take(a).fold(0, |n, &c| n + advance(n, c));
            let x0 = x + start * self.cw;
            if a == b {
                caret = Some(x0)
            } else {
                let x1 = if b == usize::MAX {
                    r.right
                } else {
                    let end = chars
                        .iter()
                        .skip(a)
                        .take(b - a)
                        .fold(start, |n, &c| n + advance(n, c));
                    x + end * self.cw
                };
                if x0 < r.right && x1 > r.left {
                    self.bar(
                        x0.max(r.left),
                        r.top,
                        x1.min(r.right) - x0.max(r.left),
                        r.bottom - r.top,
                        0xa6ccfa,
                    );
                }
            }
        }
        while j < chars.len() && x < r.right {
            let (end, color, ital) = token(&chars, j);
            let mut pos = j;
            while pos < end && x < r.right {
                let background = |j| {
                    if selected.is_some_and(|(a, b)| j >= a && j < b) {
                        None
                    } else if matches.get(j) == Some(&true) {
                        Some(0xffe89c)
                    } else if kind == 0 && row.marks.get(j) == Some(&true) {
                        Some(if row.inserted {
                            STRONG[2 - side]
                        } else {
                            STRONG[0]
                        })
                    } else {
                        None
                    }
                };
                let marked = background(pos);
                let mut q = pos;
                let initial = x;
                let mut buf = String::new();
                while q < end && background(q) == marked && x < r.right {
                    let ch = chars[q];
                    let width = advance((x - r.left) / self.cw + hor, ch);
                    if ch == '\t' {
                        for _ in 0..width {
                            buf.push(' ')
                        }
                    } else {
                        buf.push(ch)
                    }
                    x += width * self.cw;
                    q += 1;
                    if width != 1 {
                        break;
                    }
                }
                if let Some(bg) = marked {
                    self.bar(initial, r.top, x - initial, r.bottom - r.top, bg);
                }
                if x > r.left {
                    self.text(
                        if ital { self.italic } else { self.code },
                        rect(initial, r.top, x - initial + 3, r.bottom - r.top),
                        &buf,
                        color,
                        DT_LEFT,
                    )
                }
                pos = q;
            }
            j = end;
        }
        if let Some(at) = caret
            && at >= r.left
            && at < r.right
        {
            self.bar(at, r.top + 2, 1, r.bottom - r.top - 4, INK);
        }
        unsafe {
            RestoreDC(self.dc, state);
        }
    }
}
impl Drop for Canvas {
    fn drop(&mut self) {
        unsafe {
            for f in [
                self.code,
                self.italic,
                self.numbers,
                self.title,
                self.semibold,
                self.hash,
                self.icon,
                self.ui,
                self.small,
            ] {
                DeleteObject(f);
            }
        }
    }
}
fn token(c: &[char], i: usize) -> (usize, u32, bool) {
    let ch = c[i];
    let mut j = i + 1;
    if ch == '/' && matches!(c.get(j), Some('/' | '*')) {
        return (c.len(), 0x81899c, true);
    }
    if ch == '"' || ch == '\'' || (ch == '<' && c.first() == Some(&'#')) {
        let close = if ch == '<' { '>' } else { ch };
        while j < c.len() {
            j += 1;
            if c[j - 1] == close {
                break;
            }
            if c[j - 1] == '\\' && j < c.len() {
                j += 1
            }
        }
        return (j, 0x007e36, false);
    }
    if ch.is_ascii_alphanumeric() || ch == '_' || ch == '#' {
        while j < c.len() && (c[j].is_ascii_alphanumeric() || c[j] == '_') {
            j += 1
        }
        let s = c[i..j].iter().collect::<String>();
        let col = if ch == '#' {
            0xb47600
        } else if ch.is_ascii_digit() {
            0x153dea
        } else if matches!(
            s.as_str(),
            "const"
                | "bool"
                | "static"
                | "int"
                | "char"
                | "if"
                | "else"
                | "void"
                | "case"
                | "true"
                | "false"
                | "while"
                | "break"
                | "for"
                | "return"
                | "auto"
                | "switch"
                | "class"
                | "struct"
                | "double"
                | "typedef"
                | "unsigned"
                | "float"
                | "short"
                | "long"
                | "enum"
                | "namespace"
                | "sizeof"
                | "extern"
                | "volatile"
                | "fn"
                | "mut"
                | "pub"
                | "use"
                | "let"
                | "match"
                | "impl"
                | "async"
                | "await"
                | "def"
                | "import"
                | "from"
                | "function"
                | "var"
                | "continue"
                | "new"
                | "private"
                | "public"
                | "self"
                | "null"
                | "None"
                | "nullptr"
        ) {
            0x0000fc
        } else {
            INK
        };
        return (j, col, false);
    }
    (j, INK, false)
}

// Reuse the frame buffer and a bounded strip of rendered source rows.
// The strip is independent of document length and is discarded on a DPI/size change.
struct Buffer {
    c: Canvas,
    bm: HBITMAP,
    old: HGDIOBJ,
}
impl Buffer {
    unsafe fn new(dc: HDC, width: i32, height: i32, dpi: i32, face: &str, z: i32) -> Option<Self> {
        let mem = CreateCompatibleDC(dc);
        if mem.is_null() {
            return None;
        }
        let bm = CreateCompatibleBitmap(dc, width, height);
        if bm.is_null() {
            DeleteDC(mem);
            return None;
        }
        let old = SelectObject(mem, bm);
        SetMapMode(mem, MM_ISOTROPIC);
        SetWindowExtEx(mem, 96, 96, null_mut());
        SetViewportExtEx(mem, dpi, dpi, null_mut());
        Some(Self {
            c: Canvas::new(mem, face, z, dpi),
            bm,
            old,
        })
    }
}
impl Drop for Buffer {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.c.dc, self.old);
            DeleteObject(self.bm);
            DeleteDC(self.c.dc);
        }
    }
}
#[derive(Clone, Copy, PartialEq, Eq)]
struct Key {
    idx: usize,
    epoch: u64,
    width: i32,
    hor: i32,
    selected: Option<(usize, usize)>,
}
struct Atlas {
    buf: Buffer,
    keys: Vec<Option<Key>>,
    cap: usize,
}
// The frame itself retains the toolbar, headers, Git pane and status during
// scrolling. Their hit rectangles must survive a skipped paint as well.
#[derive(PartialEq, Eq)]
struct PanelState {
    maximized: bool,
    epoch: u64,
    sidebar: i32,
    log_top: i32,
    list: i32,
    active: Option<usize>,
    hover: Act,
    pressed: Act,
    drag: Act,
    dirty: [bool; 2],
}
pub struct Surfaces {
    panels: Option<PanelState>,
    panel_hits: Vec<(RECT, Act)>,
    spec: [i32; 5],
    frame: Buffer,
    atlas: Atlas,
    marks: [Vec<Option<usize>>; 2],
    stamp: (u64, bool, i32),
}
impl Surfaces {
    pub fn marker(&self, k: usize, y: i32) -> Option<usize> {
        self.marks[k].get(y as usize).copied().flatten()
    }
    unsafe fn new(dc: HDC, spec: [i32; 5], face: &str) -> Option<Self> {
        let [w, h, dpi, z, u] = spec;
        let frame = Buffer::new(dc, w, h, dpi, face, z)?;
        let cap = (h * 96 / dpi / frame.c.lh + 5) as usize;
        let row_h = frame.c.lh;
        // Defer the large code-row bitmap until a project or file is open.
        let (aw, ah) = if u < 0 {
            (1, 1)
        } else {
            (
                if u == 0 { w / 2 + 6 } else { w + 6 },
                (2 * cap as i32 * (row_h + 2) + 4) * dpi / 96 + 4,
            )
        };
        let buf = Buffer::new(dc, aw, ah, dpi, face, z)?;
        Some(Self {
            spec,
            frame,
            atlas: Atlas {
                buf,
                keys: vec![None; 2 * cap],
                cap,
            },
            panels: None,
            panel_hits: vec![],
            marks: Default::default(),
            stamp: (u64::MAX, false, 0),
        })
    }
}
// Map the logical pixel position to both panes with a binary search over prefix sums.
pub(super) fn scroll_map(blocks: &[Block], px: i32, lh: i32) -> [i32; 2] {
    let end = blocks.partition_point(|b| b.start[0] * lh <= px);
    if end == 0 {
        return [px; 2];
    }
    let b = &blocks[end - 1];
    let d = px - b.start[0] * lh;
    let height = (b.pos[0].len().max(b.pos[1].len()) as i32 * lh).max(1);
    [0, 1].map(|k| {
        let len = b.pos[k].len() as i32 * lh;
        b.pos[k].start as i32 * lh
            + (d.min(height) as i64 * len as i64 / height as i64) as i32
            + (d - height).max(0)
    })
}
#[derive(Clone, Copy, Default)]
pub(super) struct Rail {
    origin: i32,
    thumb: i32,
    travel: i32,
    pub range: i32,
    pub value: i32,
}
impl Rail {
    fn new(origin: i32, length: i32, thumb: i32, range: i32, value: i32) -> Self {
        let thumb = thumb.min(length);
        Self {
            origin,
            thumb,
            travel: length - thumb,
            range,
            value,
        }
    }
    fn pos(self) -> i32 {
        self.origin + (self.value as i64 * self.travel as i64 / self.range.max(1) as i64) as i32
    }
    pub fn start_drag(self, coord: i32) -> i32 {
        let offset = coord - self.pos();
        if (0..self.thumb).contains(&offset) {
            self.value
        } else {
            self.drag(0, coord - self.origin - self.thumb / 2)
        }
    }
    pub fn drag(self, base: i32, delta: i32) -> i32 {
        (base + (delta as f64 * self.range as f64 / self.travel.max(1) as f64).round() as i32)
            .clamp(0, self.range)
    }
}
impl App {
    pub fn jump_pos(&self, i: usize) -> i32 {
        self.doc.blocks[i].start[self.unified as usize]
    }
    pub unsafe fn paint(&mut self, h: HWND) {
        let mut ps = PAINTSTRUCT::default();
        let dc = BeginPaint(h, &mut ps);
        self.draw(h, dc);
        EndPaint(h, &ps);
    }
    pub unsafe fn draw(&mut self, h: HWND, dc: HDC) {
        let mut r = RECT::default();
        GetClientRect(h, &mut r);
        if r.right <= 0 || r.bottom <= 0 {
            return;
        }
        let dpi = GetDpiForWindow(h) as i32;
        self.maximized = IsZoomed(h) != 0;
        self.search.resize(dpi);
        self.draw_scaled(dc, r, dpi);
    }
    pub(super) unsafe fn draw_scaled(&mut self, dc: HDC, r: RECT, dpi: i32) {
        let pane_mode = if self.at_home() {
            -1
        } else {
            self.unified as i32
        };
        let spec = [r.right, r.bottom, dpi, self.zoom, pane_mode];
        let mut surfaces = if let Some(s) = self.surfaces.take().filter(|s| s.spec == spec) {
            s
        } else if let Some(s) = Surfaces::new(dc, spec, &self.font) {
            s
        } else {
            return;
        };
        let (w, h) = (r.right * 96 / dpi, r.bottom * 96 / dpi);
        self.layout(&mut surfaces, w, h);
        if self.commit_tip && self.hover == InspectedDetails && self.pressed == Nothing {
            self.draw_commit_tip(&surfaces.frame.c, w, h);
            // The popup covers the retained sidebar. Repaint it on dismissal.
            surfaces.panels = None;
        }
        // The frame has already been rasterized at the destination DPI. Copy physical
        // pixels 1:1 or BitBlt applies the source mapping a second time.
        let saved = SaveDC(surfaces.frame.c.dc);
        SetMapMode(surfaces.frame.c.dc, MM_TEXT);
        BitBlt(
            dc,
            0,
            0,
            r.right,
            r.bottom,
            surfaces.frame.c.dc,
            0,
            0,
            SRCCOPY,
        );
        RestoreDC(surfaces.frame.c.dc, saved);
        self.surfaces = Some(surfaces);
    }

    fn edge(&self) -> u32 {
        let t = self.highlight.map_or(1., |start| {
            (start.elapsed().as_secs_f32() / 0.38).clamp(0., 1.)
        });
        let amount = 1. - (1. - t) * (1. - t);
        ((49 + (67. * amount) as u32) << 16)
            | ((108 + (46. * amount) as u32) << 8)
            | (211 + (5. * amount) as u32)
    }
    fn button(&mut self, c: &Canvas, r: RECT, a: Act, icon: &'static str, label: &str) {
        let hot = self.hover == a;
        let active = match a {
            Pin => self.file_context().base.is_some(),
            Fold => self.fold,
            Split => !self.unified,
            Unified => self.unified,
            Worktree => !self.git_diff() && self.session.chosen.is_none(),
            ShowLog => self.nav.log,
            ShowFiles => !self.nav.log,
            Commits => self.session.chosen.is_some(),
            ToggleSide => !self.hidden,
            _ => false,
        };
        let disabled = match a {
            Undo => self.history.is_empty(),
            Next | Prev => self.doc.blocks.is_empty(),
            Older => !self.log_context().more,
            Newer => self.log_context().page == 0,
            PrevCommit => self.session.page == 0 && self.selected_commit().is_none_or(|i| i == 0),
            NextCommit => {
                !self.session.more
                    && self
                        .selected_commit()
                        .is_none_or(|i| i + 1 >= self.session.log.len())
            }
            PrevFile => self.sidebar_file().is_none_or(|i| i == 0),
            NextFile => self.sidebar_file().map_or(0, |i| i + 1) >= self.file_context().files.len(),
            Refresh => self.current_tab.is_none() && !self.session.in_repo(),
            Find => self.doc.label[0].is_empty() || self.loader.pending.is_some(),
            FindStep(_) => self.search.total == 0,
            Edit | Fold => self.doc.label[0].is_empty(),
            _ => false,
        };
        let col = if disabled {
            0xa9afbb
        } else if active && !matches!(a, Split | Unified) || hot {
            BLUE
        } else {
            DARK
        };
        if hot && self.pressed == a {
            c.round(r, 0xd7dfec, 0xc5cfde, 8)
        } else if active && matches!(a, Split | Unified) {
            c.round(r, WHITE, 0xaeb3c0, 9);
        } else if active || hot && !disabled {
            let bg = if active { TINT } else { 0xe8ebf0 };
            c.round(r, bg, bg, 8)
        }
        if !icon.is_empty() {
            let mut ic = r;
            if !label.is_empty() {
                ic.left += 8;
                ic.right = ic.left + 18;
            }
            let tint = if disabled || hot || active && !matches!(a, Split | Unified) {
                col
            } else {
                0x62697d
            };
            if !c.aa.glyph(c.dc, ic, icon, tint) {
                c.text(c.icon, ic, icon, tint, DT_CENTER)
            }
        }
        if !label.is_empty() {
            if icon.is_empty() {
                c.center(r, label, col)
            } else {
                c.label(
                    rect(r.left + 31, r.top, r.right - r.left - 33, r.bottom - r.top),
                    label,
                    col,
                )
            }
        }
        if !disabled {
            self.hits.push((r, a))
        } else if r.top < TOOLS {
            self.hits.push((r, BlockDrag))
        }
    }
    fn file_counts(&self) -> Stats {
        if self.session.in_repo() && self.history.is_empty() {
            self.session
                .files
                .get(self.index)
                .and_then(|f| f.stats)
                .unwrap_or(self.doc.stats)
        } else {
            self.doc.stats
        }
    }
    fn window_controls(&mut self, c: &Canvas, w: i32) {
        let start = w - frame::CONTROLS;
        c.bar(start - 1, 11, 1, 21, BORDER);
        let maximize = if self.maximized {
            "restore"
        } else {
            "maximize"
        };
        for (i, (a, icon)) in [
            (WinMin, "minimize"),
            (WinMax, maximize),
            (WinClose, "close-window"),
        ]
        .into_iter()
        .enumerate()
        {
            let r = rect(
                start + i as i32 * frame::BUTTON_WIDTH,
                0,
                frame::BUTTON_WIDTH,
                TOOLS - 1,
            );
            let hot = self.hover == a;
            if hot {
                let color = match (a, self.pressed == a) {
                    (WinClose, true) => 0xc42b1c,
                    (WinClose, false) => 0xe81123,
                    (_, true) => 0xd7dfec,
                    _ => 0xe8ebf0,
                };
                c.fill(r, color);
            }
            c.aa.glyph(
                c.dc,
                r,
                icon,
                if hot && a == WinClose { 0xfdfefe } else { DARK },
            );
            self.hits.push((r, a));
        }
    }
    fn toolbar(&mut self, c: &Canvas, w: i32) {
        c.bar(0, 0, w + 2, TOOLS, BAR);
        c.bar(0, TOOLS - 1, w + 2, 1, BORDER);
        self.window_controls(c, w);
        let w = w - frame::CONTROLS;
        if !self.search.visible() {
            self.button(c, rect(w - 72, 8, 28, 28), StartPage, "home", "");
        }
        if self.in_overview() {
            self.overview_tools(c, w);
            return;
        }
        if self.search.visible() {
            let bad = self.search.total == 0 && !self.search.query.is_empty();
            c.round(
                rect(12, 8, 267, 28),
                WHITE,
                if bad { DEL } else { 0x6797db },
                10,
            );
            c.aa.glyph(c.dc, rect(15, 8, 26, 28), "find", MID);
            let scope = if self.unified {
                tr("单栏", "Unified")
            } else if self.search.side == 0 {
                tr("左侧", "Left")
            } else {
                tr("右侧", "Right")
            };
            if self.unified {
                c.center(rect(284, 8, 48, 28), scope, MID)
            } else {
                self.button(c, rect(284, 8, 48, 28), FindSide, "", scope)
            }
            let caption = if self.search.query.is_empty() {
                String::new()
            } else if bad {
                tr("无结果", "No matches").to_string()
            } else {
                format!("{} / {}", self.search.current + 1, self.search.total)
            };
            c.center(rect(337, 8, 156, 28), &caption, if bad { DEL } else { MID });
            self.button(c, rect(495, 8, 28, 28), FindStep(true), "\u{e74a}", "");
            self.button(c, rect(524, 8, 28, 28), FindStep(false), "\u{e74b}", "");
            self.button(c, rect(557, 8, 28, 28), FindClose, "\u{e711}", "");
            if w >= 850 {
                c.text(
                    c.ui,
                    rect(595, 8, w - 615, 28),
                    tr(
                        "区分大小写    ·    Esc 关闭",
                        "Case sensitive    ·    Esc to close",
                    ),
                    MID,
                    DT_RIGHT,
                );
            }
            return;
        }
        let mut x = 12;
        let large = w >= 1080;
        let compact = w < 820;
        let fold = if self.fold {
            ("\u{e740}", tr("展开上下文", "Expand"))
        } else {
            ("\u{e73f}", tr("折叠未改动", "Collapse"))
        };
        let mut group = |buttons: &[(Act, &'static str, &str, i32)]| {
            for &(a, icon, label, width) in buttons {
                self.button(c, rect(x, 8, width, 28), a, icon, label);
                x += width + 1;
            }
            c.bar(x + 4, 12, 1, 20, 0xd8dbe2);
            x += 10;
        };
        group(&[(Prev, "\u{e74a}", "", 28), (Next, "\u{e74b}", "", 28)]);
        group(&[
            (
                Fold,
                fold.0,
                if large { fold.1 } else { "" },
                if large { 104 } else { 28 },
            ),
            (Find, "find", "", 28),
        ]);
        group(&[
            (
                Repo,
                "\u{e838}",
                if compact {
                    ""
                } else {
                    tr("打开仓库", "Open repo")
                },
                if compact {
                    28
                } else if english() {
                    112
                } else {
                    90
                },
            ),
            (
                Open,
                "\u{e8c8}",
                if compact {
                    ""
                } else {
                    tr("对比文件", "Compare")
                },
                if compact {
                    28
                } else if english() {
                    103
                } else {
                    90
                },
            ),
            (Refresh, "\u{e72c}", "", 28),
        ]);
        if self.session.in_repo() {
            self.button(c, rect(x, 8, 28, 28), ToggleSide, "\u{e700}", "");
            x += 30;
        }
        self.button(c, rect(x, 8, 28, 28), Undo, "\u{e7a7}", "");
        self.button(
            c,
            rect(
                x + 29,
                8,
                if !large {
                    28
                } else if english() {
                    90
                } else {
                    68
                },
                28,
            ),
            Edit,
            "\u{e74e}",
            if large { tr("另存", "Save as") } else { "" },
        );
        x += if !large {
            59
        } else if english() {
            121
        } else {
            99
        };

        let right = w - 12;
        self.button(c, rect(right - 28, 8, 28, 28), Menu, "\u{e712}", "");
        let bw = if w < 930 {
            49
        } else if english() {
            87
        } else {
            65
        };
        let sw = right - 69 - 2 * bw;
        c.round(rect(sw, 8, 2 * bw, 28), BAR, 0xcfd3dc, 9);
        self.button(
            c,
            rect(sw, 8, bw, 28),
            Split,
            "split",
            if bw > 49 { tr("双栏", "Split") } else { "" },
        );
        self.button(
            c,
            rect(sw + bw, 8, bw, 28),
            Unified,
            "single",
            if bw > 49 { tr("单栏", "Unified") } else { "" },
        );
        if self.doc.label[0].is_empty() {
            return;
        }
        let n = self.doc.blocks.len();
        let mut stat = match self.active {
            Some(i) => loc!("{} / {n} 处", "{} / {n}", i + 1),
            None => loc!("{n} 处差异", "Changes  {n}"),
        };
        let v = self.file_counts();
        let total = v.added + v.removed;
        let avail = sw - 14 - x;
        if !self.doc.label[0].is_empty()
            && avail
                > (if english() { 215 } else { 145 })
                    + (n.max(1).ilog10() * 2 + total.max(1).ilog10()) as i32 * 9
        {
            stat = loc!(
                "{stat}    ·    {total} 行改动",
                "{stat}    ·    Lines changed  {total}"
            );
        }
        c.text(
            c.ui,
            rect(x, 8, avail, 28),
            &stat,
            DARK,
            DT_RIGHT | DT_END_ELLIPSIS,
        );
    }
    fn status(&mut self, c: &Canvas, w: i32, h: i32) {
        let y = h - FOOT;
        c.bar(0, y, w, FOOT, BAR);
        c.bar(0, y, w, 1, BORDER);
        let status = if self.loader.pending.is_some() {
            tr(
                "正在读取改动…   Esc 取消",
                "Loading changes…   Esc to cancel",
            )
            .to_owned()
        } else {
            match self.hover {
                WinMin =>tr("最小化","Minimize"),
                WinMax if self.maximized=>tr("还原窗口","Restore window"),
                WinMax=>tr("最大化","Maximize"),
                WinClose=>tr("关闭窗口   Alt+F4","Close window   Alt+F4"),
                StartPage => tr("首页和最近记录   Alt+Home","Home and recent files   Alt+Home"),
                SelectTab(i) => self.tabs.get(i).map_or("", |t| &t.detail),
                CloseTab(_) => tr("关闭此对比   ·   中键关闭标签    Ctrl+W 关闭当前对比", "Close tab   ·   Middle-click a tab to close it    Ctrl+W closes the current tab"),
                CycleTab(false) => tr("下一个标签   Ctrl+Tab", "Next tab   Ctrl+Tab"),
                CycleTab(true) => tr("上一个标签   Ctrl+Shift+Tab", "Previous tab   Ctrl+Shift+Tab"),
                TabList => tr("全部已打开的文件   ·   Ctrl+Tab 切换", "All open files   ·   Ctrl+Tab to switch"),
                Overview if self.session.workspace.is_some() => tr("返回工作区总览", "Back to the working tree overview"),
                Overview => tr("返回提交详情", "Back to commit details"),
                CopyHash => tr("复制完整提交号   Ctrl+C", "Copy full commit hash   Ctrl+C"),
                CopyMessage => tr("复制提交标题和正文", "Copy commit subject and body"),
                PrevCommit => tr("上一条提交   Alt+↑", "Previous commit   Alt+↑"),
                NextCommit => tr("下一条提交   Alt+↓", "Next commit   Alt+↓"),
                FindSide => tr("切换搜索范围   ·   左侧或右侧", "Switch search between the left and right panes"),
                FindClose => tr("关闭查找   Esc", "Close search   Esc"),
                FindStep(true) => tr("上一个匹配   Shift+F3", "Previous match   Shift+F3"),
                FindStep(false) => tr("下一个匹配   F3", "Next match   F3"),
                Line(..) => tr("点击或拖动行号选中整行", "Click or drag line numbers to select full lines"),
                Find => tr("查找   Ctrl+F", "Find   Ctrl+F"),
                Repo => tr("打开 Git 仓库   Ctrl+G", "Open Git repository   Ctrl+G"),
                Open => tr("选择两个文件   Ctrl+O", "Choose two files   Ctrl+O"),
                Refresh => tr("重新读取当前对比   F5", "Refresh   F5"),
                Jump(_) => tr("点击色条跳转到这处差异", "Click the marker to jump to this change"),
                Prev => tr("上一处差异   Shift+F7", "Previous change   Shift+F7"),
                Next => tr("下一处差异   F7", "Next change   F7"),
                PrevFile => tr("上一个文件   Alt+←", "Previous file   Alt+←"),
                NextFile => tr("下一个文件   Alt+→", "Next file   Alt+→"),
                Fold => tr("折叠或展开未改动代码   Ctrl+K", "Collapse or expand unchanged lines   Ctrl+K"),
                Split => tr("双栏对比   Ctrl+1", "Side by side   Ctrl+1"),
                Unified => tr("单栏对比   Ctrl+2", "Unified diff   Ctrl+2"),
                Apply(_, 0) => tr("应用到左侧预览   ·   Ctrl+Z 撤销", "Apply to left preview   ·   Ctrl+Z to undo"),
                Apply(_, 1) => tr("应用到右侧预览   ·   Ctrl+Z 撤销", "Apply to right preview   ·   Ctrl+Z to undo"),
                Undo => tr("撤销上次预览操作   Ctrl+Z", "Undo preview change   Ctrl+Z"),
                Edit => tr("另存预览副本   ·   右侧 Ctrl+S", "Save a preview copy   ·   Ctrl+S for the right side"),
                Menu => tr("更多操作   ·   F1 查看快捷键", "More actions   ·   F1 for shortcuts"),
                ShowLog => tr("在侧栏浏览提交记录，不关闭当前差异   Ctrl+Shift+H", "Browse commits in the sidebar   Ctrl+Shift+H"),
                ShowFiles => tr("在侧栏查看改动文件   Ctrl+Shift+H", "Show changed files in the sidebar   Ctrl+Shift+H"),
                InspectedDetails => self.file_context().selected().map_or("", |rev| rev.title()),
                Commits => tr("查看提交历史   Ctrl+H", "Git history   Ctrl+H"),
                Worktree => tr("返回工作区   Ctrl+Shift+W", "Back to working tree   Ctrl+Shift+W"),
                Pin if self.file_context().base.is_some() => tr("取消固定基准，恢复逐条审阅   Ctrl+P", "Unpin the base and review individual commits   Ctrl+P"),
                Pin => tr("固定当前提交为左侧基准，再选择右侧提交   Ctrl+P", "Pin this commit as the left side, then choose the right side   Ctrl+P"),
                Older => tr("更早的提交", "Older commits"),
                Newer => tr("更新的提交", "Newer commits"),
                ToggleSide => tr("显示或隐藏侧栏   Ctrl+B", "Toggle sidebar   Ctrl+B"),
                Divider => tr("拖动调整侧栏宽度，双击恢复默认宽度", "Drag to resize the sidebar or double-click to reset"),
                ToggleDetails => tr("展开或收起提交信息", "Expand or collapse the commit information"),
                LogScroll => tr("拖动浏览提交记录", "Drag to scroll through commits"),
                FileScroll => tr("拖动浏览改动文件", "Drag to scroll through files"),
                File(i) => self.file_context().files.get(i).map_or("", |e| &e.name),
                Commit(i) | Inspect(i) => self.log_context().log.get(i).map_or("", |e| e.title()),
                Zoom(_) | ResetZoom => tr("缩放代码   Ctrl+滚轮     重置   Ctrl+0", "Zoom   Ctrl+wheel     Reset   Ctrl+0"),
                _ if self.search.visible() && self.unified => tr("Enter / Shift+Enter  切换匹配", "Enter / Shift+Enter  Next or previous match"),
                _ if self.search.visible() => {
                    tr("Enter / Shift+Enter  切换匹配     点击左侧或右侧按钮切换搜索范围", "Enter / Shift+Enter for matches     Click Left or Right to change scope")
                }
                _ if self.git_diff() && self.nav.log => tr("选择提交查看改动文件，右侧差异保持打开     Ctrl+Shift+H  切换列表", "Select a commit to see its files     Ctrl+Shift+H  Switch lists"),
                _ if self.nav.files.is_some() => tr("点击文件打开这次提交的差异，点击提交号查看详情", "Select a file to open its diff or click the commit hash for details"),
                _ if self.dirty.contains(&true) => tr("预览已修改   ·   可另存副本，原文件未改动", "Preview edited   ·   Save a copy to keep changes. Originals are unchanged."),
                _ if self.in_overview() && self.session.workspace.is_some() => {
                    tr("点击文件查看差异     F5  刷新工作区     Ctrl+H  提交历史", "Select a file to view its diff     F5  Refresh     Ctrl+H  History")
                }
                _ if self.in_overview() => {
                    tr("点击文件查看差异     Alt+↑ ↓  切换提交     Ctrl+C  复制提交号", "Select a file to view its diff     Alt+↑ ↓  Commits     Ctrl+C  Copy hash")
                }
                _ if !self.doc.message.is_empty() => prefs::notice(&self.doc.message),
                _ if self.doc.blocks.is_empty() => tr("两侧内容相同", "Files are identical"),
                _ if self.session.base.is_some()
                    && self
                        .session
                        .selected()
                        .is_some_and(|v| Some(&v.id) == self.session.base.as_ref()) =>
                {
                    tr("已固定左侧基准，请选择另一个提交进行对比", "Base pinned. Select another commit to compare.")
                }
                _ if self.session.chosen.is_some() => {
                    tr("Alt+↑ ↓  切换提交       Alt+← →  切换文件       F7  下一处", "Alt+↑ ↓  Commits       Alt+← →  Files       F7  Next change")
                }
                _ if self.session.in_repo() => {
                    tr("工作区   ·   Alt+← →  切换文件       Ctrl+H  提交历史       F5  刷新", "Working tree   ·   Alt+← →  Files       Ctrl+H  History       F5  Refresh")
                }
                _ => tr("F7  下一处       Shift+F7  上一处       Ctrl+K  折叠未改动", "F7  Next change       Shift+F7  Previous       Ctrl+K  Collapse unchanged lines"),
            }
            .to_owned()
        };
        c.label(
            rect(14, y, w - 292, FOOT),
            &status,
            if self.loader.pending.is_some() {
                BLUE
            } else {
                MID
            },
        );
        let right = w - 8;
        if self.in_overview() {
            if let Some(cmt) = self.session.selected() {
                c.text(
                    c.ui,
                    rect(right - 232, y, 218, FOOT),
                    &loc!("提交   {}", "Commit   {}", cmt.short()),
                    MID,
                    DT_RIGHT,
                );
            } else {
                c.text(
                    c.ui,
                    rect(right - 255, y, 240, FOOT),
                    tr(
                        "工作区   ·   含已暂存和未暂存的改动",
                        "Staged and unstaged changes",
                    ),
                    MID,
                    DT_RIGHT,
                );
            }
            return;
        }
        if !self.doc.label[0].is_empty() {
            let counts = self.doc.crlf.map(|yes| if yes { "CRLF" } else { "LF" });
            let code = if counts[0] == counts[1] {
                counts[0].to_string()
            } else {
                format!("{} → {}", counts[0], counts[1])
            };
            c.text(
                c.ui,
                rect(right - 297, y, 145, FOOT),
                &format!("UTF-8     {code}"),
                MID,
                DT_RIGHT,
            )
        }
        c.bar(right - 138, y + 5, 1, 16, BORDER);
        self.button(
            c,
            rect(right - 130, y + 1, 30, 24),
            Zoom(-1),
            "\u{e738}",
            "",
        );
        self.button(
            c,
            rect(right - 98, y + 1, 62, 24),
            ResetZoom,
            "",
            &format!("{}%", ((14 + self.zoom) * 100 + 7) / 14),
        );
        self.button(c, rect(right - 34, y + 1, 30, 24), Zoom(1), "\u{e710}", "");
    }
    fn tab_bar(&mut self, c: &Canvas, s: i32, w: i32) {
        let h = TAB_END - TOOLS;
        let n = self.tabs.len();
        if n == 0 && !self.session.in_repo() {
            return;
        }
        c.bar(s, TOOLS, w - s, h, BAR);
        c.bar(s, TAB_END - 1, w - s, 1, BORDER);
        let mut s = s;
        if self.session.in_repo() {
            let work = self.session.workspace.is_some();
            let tw = if work {
                119
            } else if english() {
                145
            } else {
                107
            };
            let active = self.in_overview();
            let r = rect(s + 2, TOOLS, tw, h);
            if active || self.hover == Overview {
                c.fill(r, if active { WHITE } else { 0xeceff4 });
                c.bar(r.left, TAB_END - 1, tw, 1, BORDER);
            }
            if active {
                c.bar(r.left + 2, TAB_END - 3, tw - 4, 3, 0x3574f0)
            }
            c.aa.glyph(
                c.dc,
                rect(s + 11, TOOLS, 20, h - 1),
                if work { "\u{e838}" } else { "commit" },
                if active { BLUE } else { MID },
            );
            c.label(
                rect(s + 37, TOOLS, tw - 40, h - 1),
                if work {
                    tr("工作区总览", "Overview")
                } else {
                    tr("提交详情", "Commit details")
                },
                if active { DARK } else { MID },
            );
            c.bar(r.right - 1, TOOLS + 8, 1, h - 16, 0xdee2e9);
            self.hits.push((r, Overview));
            s = r.right;
        }
        if n == 0 {
            return;
        }
        let labels = self.tab_labels();
        let widths: Vec<i32> = labels
            .iter()
            .map(|text| (c.width(c.ui, text) + 67).clamp(116, 248))
            .collect();
        let limit = w - s - 3;
        let overflow = widths.iter().sum::<i32>() > limit;
        let room = limit - if overflow { 86 } else { 0 };
        if !overflow {
            self.tab_first = 0
        }
        let selected = self.current_tab.unwrap_or(0);
        let mut first = self.tab_first.min(selected);
        let mut used = widths[first..=selected].iter().sum::<i32>();
        while first < selected && used > room {
            used -= widths[first];
            first += 1;
        }
        // Backfill the last page after a close or resize.
        let mut rest = widths[first..].iter().sum::<i32>();
        while first > 0 && rest + widths[first - 1] <= room {
            first -= 1;
            rest += widths[first];
        }
        self.tab_first = first;
        let mut x = s + 2;
        for (i, &width) in widths.iter().enumerate().skip(first) {
            if x + width > s + room + 2 && i != first {
                break;
            }
            let active = self.current_tab == Some(i);
            let hit = rect(x, TOOLS, width, h);
            let close = rect(x + width - 26, TOOLS + 6, 21, 21);
            let hot = matches!(self.hover,SelectTab(j)|CloseTab(j) if i==j);
            if active || hot {
                c.fill(hit, if active { WHITE } else { 0xeceff4 });
                c.bar(x, TAB_END - 1, width, 1, BORDER);
            }
            if active {
                c.bar(x + 2, TAB_END - 3, width - 4, 3, 0x3574f0);
            }
            c.bar(x + width - 1, TOOLS + 8, 1, h - 16, 0xdee2e9);
            let tab = &self.tabs[i];
            c.file_icon(x + 9, TOOLS + 7, &tab.name);
            c.label(
                rect(x + 33, TOOLS, width - 61, h - 1),
                &labels[i],
                if active { DARK } else { 0x535968 },
            );
            if self.hover == CloseTab(i) {
                let bg = if self.pressed == CloseTab(i) {
                    0xc7d1df
                } else {
                    0xe1e5eb
                };
                c.round(close, bg, bg, 8);
            }
            c.aa.glyph(c.dc, close, "\u{e711}", if hot { DARK } else { 0x818897 });
            self.hits.push((hit, SelectTab(i)));
            self.hits.push((close, CloseTab(i)));
            x += width;
        }
        if overflow {
            self.button(
                c,
                rect(w - 86, TOOLS + 3, 26, 27),
                CycleTab(true),
                "\u{e76b}",
                "",
            );
            self.button(
                c,
                rect(w - 59, TOOLS + 3, 26, 27),
                CycleTab(false),
                "\u{e76c}",
                "",
            );
            self.button(c, rect(w - 32, TOOLS + 3, 27, 27), TabList, "\u{e712}", "");
        }
    }
    pub(super) fn invalidate_panels(&mut self) {
        if let Some(surfaces) = &mut self.surfaces {
            surfaces.panels = None;
        }
    }
    fn layout(&mut self, surfaces: &mut Surfaces, w: i32, h: i32) {
        let c = &surfaces.frame.c;
        self.hits.clear();
        let lh = c.lh;
        self.cell = c.cw;
        self.sidebar = if self.session.in_repo() && !self.hidden {
            (if self.side_width == 0 {
                (w * 27 / 100).clamp(274, 376)
            } else {
                self.side_width
            })
            .clamp(232, (w - 548).clamp(232, 560))
        } else {
            0
        };
        let s = self.sidebar;
        let mid = (w + s) / 2;
        let top = HEADER;
        let bottom = h - FOOT;
        if self.at_home() {
            surfaces.panels = None;
            self.welcome(c, w, h);
            return;
        }
        let panels = PanelState {
            maximized: self.maximized,
            epoch: self.epoch,
            sidebar: s,
            log_top: self.log_top,
            list: self.list,
            active: self.active,
            hover: match self.hover {
                Text(..) => Text(0, 0),
                Line(..) => Line(0, 0),
                other => other,
            },
            pressed: self.pressed,
            drag: self.drag,
            dirty: self.dirty,
        };
        if surfaces.panels.as_ref() == Some(&panels)
            && self.loader.pending.is_none()
            && !self.search.visible()
        {
            c.bar(s, top, w - s + 2, bottom - top, WHITE);
            self.hits.extend_from_slice(&surfaces.panel_hits);
        } else {
            surfaces.panels = None;
            c.bar(0, 0, w + 2, h + 2, WHITE);
            self.toolbar(c, w);
            if s > 0 {
                self.sidebar(c, s, h - FOOT)
            }
            self.status(c, w, h);
            self.tab_bar(c, s, w);
            if self.in_overview() {
                self.overview(c, s, w, bottom);
                return;
            }
            if self.doc.label[0].is_empty() {
                self.max = 0;
                self.max_x = 0;
                c.center(
                    rect(s, (top + bottom) / 2 - 30, w - s, 60),
                    prefs::notice(&self.doc.message),
                    MID,
                );
                if s > 0 {
                    self.hits
                        .push((rect(s - 3, TOOLS, 6, bottom - TOOLS), Divider))
                }
                return;
            }
            for k in 0..2 {
                let x = if k == 0 { s + 7 } else { mid + 17 };
                let end = if k == 0 { mid - 14 } else { w - 14 };
                let label = &self.doc.label[k];
                let dirty = if self.dirty[k] { "* " } else { "" };
                let title = if english() && self.session.workspace.is_some() && k == 1 {
                    format!(
                        "{dirty}{}  (Working tree)",
                        self.session.files[self.index].name
                    )
                } else if english()
                    && k == 0
                    && self
                        .session
                        .selected()
                        .is_some_and(|c| self.session.left_id(c).is_empty())
                {
                    format!("{dirty}{}  (Initial)", self.session.files[self.index].name)
                } else {
                    format!("{dirty}{label}")
                };
                let actual = self.file_counts();
                let (sign, num, color) = if k == 0 {
                    ("−", actual.removed, DEL)
                } else {
                    ("+", actual.added, ADD)
                };
                let count = loc!("{sign}{num} 行", "{sign}{num}");
                let count_w = (num.max(1).ilog10() as i32 + 1) * 9 + 35;
                let width = end - x - count_w - 6;
                let head = rect(x, TAB_END, width, HEADER - TAB_END - 1);
                c.text(
                    c.ui,
                    head,
                    &title,
                    0x111318,
                    DT_LEFT
                        | if self.session.in_repo() {
                            DT_PATH_ELLIPSIS | DT_END_ELLIPSIS
                        } else {
                            DT_END_ELLIPSIS
                        },
                );
                c.text(
                    c.ui,
                    rect(end - count_w, TAB_END, count_w, HEADER - TAB_END - 1),
                    &count,
                    if num == 0 { MID } else { color },
                    DT_RIGHT,
                );
            }
            c.bar(s, top - 1, w - s, 1, BORDER);

            if self.loader.pending.is_none() && !self.search.visible() {
                surfaces.panel_hits.clone_from(&self.hits);
                surfaces.panels = Some(panels);
            }
        }
        let n = self.doc.blocks.len();
        let lengths = self.doc.rows.each_ref().map(|v| v.len() as i32);
        let total = self.doc.total[self.unified as usize];
        let digits = self
            .doc
            .rows
            .iter()
            .filter_map(|v| v.last())
            .map(|r| r.no.max(1).ilog10() as i32 + 1)
            .max()
            .unwrap_or(1);
        let number_width =
            ((digits * c.cw * 96 + surfaces.spec[2] - 1) / surfaces.spec[2] + 2).max(18);
        let gutter = 59 + number_width;
        let room = if self.unified {
            w - s - 94
        } else {
            mid - s - gutter - 21
        };
        let room = room * surfaces.spec[2] / 96;
        self.visible_cols = (room / c.cw - 1).max(1);
        self.max_x = (self.doc.columns - self.visible_cols).max(0);
        self.horiz = self.horiz.clamp(0, self.max_x);
        let bottom = bottom - if self.max_x > 0 { 12 } else { 0 };
        self.clip_end = bottom;
        let height = (bottom - top).max(1);
        self.page = (height / lh).max(1);
        self.max = (total * lh - height + 8).max(0);
        self.scroll = self.scroll.clamp(0, self.max);
        self.dest = if self.motion.is_none() {
            self.scroll
        } else {
            self.dest.clamp(0, self.max)
        };
        let shift = scroll_map(&self.doc.blocks, self.scroll, lh);
        let offsets = [0, 1].map(|k| shift[k].min((lengths[k] * lh - height + 8).max(0)));
        let lines = self.page + 2;
        c.clip(rect(s, top, w - s, height));
        if self.unified {
            let scroll = self.scroll / lh;
            let first = self.doc.blocks.partition_point(|b| {
                b.start[1] + (b.pos[0].len() + b.pos[1].len()) as i32 <= scroll
            });
            let mut start = if first == 0 {
                0
            } else {
                self.doc.blocks[first - 1].pos[0].end
            };
            let mut pos = if first == 0 {
                0
            } else {
                let b = &self.doc.blocks[first - 1];
                b.start[1] + (b.pos[0].len() + b.pos[1].len()) as i32
            };
            for i in first..=n {
                let end = if i < n {
                    self.doc.blocks[i].pos[0].start
                } else {
                    lengths[0] as usize
                };
                for (side, range, change) in [
                    (0, start..end, false),
                    (
                        0,
                        if i < n {
                            self.doc.blocks[i].pos[0].clone()
                        } else {
                            0..0
                        },
                        true,
                    ),
                    (
                        1,
                        if i < n {
                            self.doc.blocks[i].pos[1].clone()
                        } else {
                            0..0
                        },
                        true,
                    ),
                ] {
                    let len = range.len() as i32;
                    for j in (scroll - pos).max(0)..len.min(scroll + lines - pos) {
                        let idx = range.start + j as usize;
                        let y = top + (pos + j) * lh - self.scroll;
                        let sign = if !change {
                            ""
                        } else if side == 0 {
                            "−"
                        } else {
                            "+"
                        };
                        let row = &self.doc.rows[side][idx];
                        let bg = if change { FILL[2 - side] } else { WHITE };
                        c.bar(s, y, 74, lh, bg);
                        if row.no > 0 {
                            self.hits.push((
                                rect(s, y.max(top), 74, (y + lh).min(bottom) - y.max(top)),
                                Line(side, idx),
                            ));
                            c.center(rect(s + 2, y, 70, lh), &format!("{}  {sign}", row.no), MID);
                        }
                        if change && self.active == Some(i) {
                            c.bar(s, y, 3, lh, self.edge())
                        }
                        self.draw_row(
                            c,
                            &mut surfaces.atlas,
                            side,
                            idx,
                            rect(s + 74, y, w - s - 90, lh),
                        );
                    }
                    pos += len;
                }
                if i < n {
                    start = self.doc.blocks[i].pos[0].end
                }
                if pos > scroll + lines {
                    break;
                }
            }
        } else {
            let bounds = [(s + 18, mid - gutter), (mid + gutter + 3, w - 14)];
            for k in 0..2 {
                let (left, right) = bounds[k];
                for j in 0..lines {
                    let idx = (offsets[k] / lh + j) as usize;
                    if idx >= self.doc.rows[k].len() {
                        break;
                    }
                    let y = top + j * lh - offsets[k] % lh;
                    self.draw_row(
                        c,
                        &mut surfaces.atlas,
                        k,
                        idx,
                        rect(left, y, right - left, lh),
                    )
                }
            }
            let first = self.doc.blocks.partition_point(|b| {
                b.pos[0].end as i32 * lh < offsets[0] && b.pos[1].end as i32 * lh < offsets[1]
            });
            for (i, b) in self.doc.blocks.iter().enumerate().skip(first) {
                let yy = [0, 1].map(|k| top + b.pos[k].start as i32 * lh - offsets[k]);
                if yy[0].min(yy[1]) > bottom {
                    break;
                }
                let hh = [0, 1].map(|k| b.pos[k].len() as i32 * lh);
                let kind = b.kind();
                let col = STRONG[kind];
                let focus = self.active == Some(i);
                // Pixel-aligned gutters meet a continuous coverage mask in the middle.
                let ends = [0, 1].map(|k| yy[k] + hh[k].max(1));
                c.bar(mid - gutter, yy[0], gutter - 12, hh[0].max(1), col);
                c.bar(mid + 12, yy[1], gutter - 9, hh[1].max(1), col);
                let y0 = yy[0].min(yy[1]).max(top);
                let y1 = ends[0].max(ends[1]).min(bottom);
                if y1 > y0 {
                    let area = rect(mid - 12, y0, 24, y1 - y0);
                    if (yy[0] == yy[1] && ends[0] == ends[1])
                        || !c.aa.ribbon(c.dc, area, yy, ends, col)
                    {
                        c.fill(area, col)
                    }
                }
                for k in 0..2 {
                    let (x, end) = bounds[k];
                    let y = yy[k];
                    let ht = hh[k];
                    if ht == 0 || focus {
                        let edge = if focus { self.edge() } else { MARK[kind] };
                        c.bar(x, y, end - x, 1, edge);
                        if ht > 0 {
                            c.bar(x, y + ht - 1, end - x, 1, edge);
                            c.bar(if k == 0 { x } else { end - 3 }, y, 3, ht, edge)
                        }
                    }
                    let a = Apply(i, 1 - k);
                    let ax = if k == 0 {
                        mid - gutter + 15
                    } else {
                        mid + number_width + 21
                    };
                    let rr = rect(ax, if ht == 0 { y.min(bottom - lh) } else { y }, 23, lh);
                    if self.hover == a && self.motion.is_none() {
                        c.round(rr, 0xdceafd, 0x93afd7, 6)
                    }
                    if ht == 0 && (top..=bottom).contains(&y) {
                        c.aa.glyph(c.dc, rr, "\u{e711}", MID);
                        self.hits.push((rr, a))
                    } else if ht > 0 && y + lh > top && y < bottom {
                        c.aa.glyph(
                            c.dc,
                            rr,
                            if k == 0 { "right" } else { "left" },
                            if self.hover == a { BLUE } else { MID },
                        );
                        let mut hit = rr;
                        hit.top = hit.top.max(top);
                        hit.bottom = hit.bottom.min(bottom);
                        self.hits.push((hit, a));
                    }
                }
            }
            for k in 0..2 {
                c.bar(
                    if k == 0 {
                        mid - gutter - 1
                    } else {
                        mid + gutter + 1
                    },
                    top,
                    1,
                    height,
                    BORDER,
                );
                let width = number_width;
                let x = if k == 0 { mid - 20 - width } else { mid + 20 };
                for j in 0..lines {
                    if let Some(row) = self.doc.rows[k].get((offsets[k] / lh + j) as usize)
                        && row.no != 0
                    {
                        let yy = top + j * lh - offsets[k] % lh;
                        self.hits.push((
                            rect(x, yy.max(top), width, (yy + lh).min(bottom) - yy.max(top)),
                            Line(k, (offsets[k] / lh + j) as usize),
                        ));
                        c.text(
                            c.numbers,
                            rect(x, yy, width, lh),
                            &row.no.to_string(),
                            if row.group.is_some() {
                                0x8490a3
                            } else {
                                0xa2aaba
                            },
                            DT_RIGHT,
                        );
                    }
                }
            }
        }
        c.unclip();
        let horizontal = (w - s).max(1);
        let len = (horizontal as i64 * (room / c.cw).max(1) as i64 / self.doc.columns.max(1) as i64)
            .clamp(44, horizontal as i64) as i32;
        self.rails[2] = Rail::new(s, horizontal, len, self.max_x, self.horiz);
        let stamp = (self.epoch, self.unified, height);
        if surfaces.stamp != stamp {
            surfaces.stamp = stamp;
            for k in 0..2 {
                let marks = &mut surfaces.marks[k];
                marks.clear();
                marks.resize(height as usize, None);
                for (idx, b) in self.doc.blocks.iter().enumerate() {
                    let (p, len, tot) = if self.unified {
                        (b.start[1], b.pos[0].len() + b.pos[1].len(), total)
                    } else {
                        (b.pos[k].start as i32, b.pos[k].len(), lengths[k])
                    };
                    let scale = height as f64 / tot.max(1) as f64;
                    let y = ((p as f64 * scale) as i32).min(height - 2);
                    let hh = ((len as f64 * scale) as i32).max(2).min(height - y);
                    if y >= 0 {
                        marks[y as usize..(y + hh) as usize].fill(Some(idx));
                    }
                }
            }
        }
        for (k, marks) in surfaces.marks.iter().enumerate() {
            if k == 0 && self.unified {
                continue;
            }
            let x = if k == 0 { s + 1 } else { w - 14 };
            let (range, value) = if self.unified {
                (self.max, self.scroll)
            } else {
                ((lengths[k] * lh - height + 8).max(0), offsets[k])
            };
            let size = (height as i64 * height as i64 / (height + range) as i64).max(24) as i32;
            let rail = Rail::new(top, height, size, range, value);
            self.rails[k] = rail;
            if range > 0 {
                let hot = self.drag == VScroll(k) || self.hover == VScroll(k);
                let bg = if hot { 0xb7bac1 } else { 0xe2e2e2 };
                c.round(
                    rect(x + 2, rail.pos(), if hot { 10 } else { 9 }, rail.thumb),
                    bg,
                    bg,
                    9,
                );
                self.hits.push((rect(x, top, 14, height), VScroll(k)));
            }
            let sx = x + if k == 0 { 0 } else { 8 };
            self.hits.push((rect(sx, top, 6, height), Stripe(k)));
            let mut y = 0;
            while y < marks.len() {
                let start = y;
                let mark = marks[y];
                y += 1;
                while y < marks.len() && marks[y] == mark {
                    y += 1;
                }
                if let Some(i) = mark {
                    let active = self.hover == Jump(i) || self.active == Some(i);
                    let width = if active { 9 } else { 6 };
                    c.bar(
                        if k == 0 { sx } else { sx + 6 - width },
                        top + start as i32,
                        width,
                        (y - start) as i32,
                        if active {
                            BLUE
                        } else {
                            MARK[self.doc.blocks[i].kind()]
                        },
                    );
                }
            }
        }
        if self.max_x > 0 {
            c.bar(s, bottom, w - s, 12, BAR);
            let x = self.rails[2].pos();
            c.round(rect(x, bottom + 2, len, 8), 0xc7cfdb, 0xc7cfdb, 8);
            self.hits.push((rect(s, bottom, w - s, 12), HScroll))
        }
        if s > 0 {
            if self.hover == Divider || self.drag == Divider {
                c.bar(s - 1, TOOLS, 2, h - FOOT - TOOLS, BLUE)
            }
            self.hits
                .push((rect(s - 3, TOOLS, 6, h - FOOT - TOOLS), Divider))
        }
    }
    fn draw_row(&mut self, c: &Canvas, atlas: &mut Atlas, k: usize, idx: usize, r: RECT) {
        let row = &self.doc.rows[k][idx];
        let selected = self
            .selection
            .and_then(|s| s.span(&self.doc, self.unified, k, idx));
        let slot = k * atlas.cap + idx % atlas.cap;
        let key = Key {
            epoch: self.epoch,
            idx,
            width: r.right - r.left,
            hor: self.horiz,
            selected,
        };
        let src = rect(0, (c.lh + 2) * slot as i32, key.width, c.lh + 1);
        if atlas.keys[slot] != Some(key) {
            let p = &atlas.buf.c;
            let kind = if self.unified {
                2 - k
            } else {
                row.group.map_or(0, |b| self.doc.blocks[b].kind())
            };
            let col = if row.fold > 0 {
                BAR
            } else if row.group.is_none() {
                WHITE
            } else if self.unified {
                FILL[kind]
            } else if row.extra {
                STRONG[2 - k]
            } else if kind == 2 {
                STRONG[2]
            } else {
                FILL[kind]
            };
            p.fill(src, col);
            if row.fold > 0 {
                p.center(
                    src,
                    &loc!(
                        "···  {} 行未改动  ···",
                        "···  Unchanged lines  {}  ···",
                        row.fold
                    ),
                    MID,
                )
            } else {
                p.code(
                    rect(0, src.top, key.width, c.lh),
                    row,
                    kind,
                    k,
                    key,
                    if self.search.visible() && (k == self.search.side || self.unified) {
                        &self.search.query
                    } else {
                        ""
                    },
                )
            }
            atlas.keys[slot] = Some(key);
        }
        unsafe {
            BitBlt(
                c.dc,
                r.left,
                r.top,
                key.width,
                c.lh,
                atlas.buf.c.dc,
                0,
                src.top,
                SRCCOPY,
            );
        }
        let mut hit = r;
        hit.top = hit.top.max(HEADER);
        hit.bottom = hit.bottom.min(self.clip_end);
        if hit.top < hit.bottom {
            self.hits
                .push((hit, if row.fold > 0 { Fold } else { Text(k, idx) }))
        }
    }
}
