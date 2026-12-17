use super::*;
use unicode_width::UnicodeWidthChar;

pub fn advance(col: i32, ch: char) -> i32 {
    if ch == '\t' {
        4 - col % 4
    } else {
        ch.width().unwrap_or(0) as i32
    }
}

// Column offsets are character indices. Device pixels and UTF-8 byte offsets
// are converted only at the input, text drawing and clipboard boundaries.
fn column(text: &str, x: i32, cw: i32, nearest: bool) -> usize {
    let mut cells = 0;
    let mut end = 0;
    for (i, ch) in text.chars().enumerate() {
        let next = cells + advance(cells, ch);
        let edge = if nearest {
            (cells + next) * cw / 2
        } else {
            next * cw
        };
        if x < edge {
            return i;
        }
        end = i + 1;
        cells = next;
    }
    end
}

fn word(text: &str, col: usize) -> (usize, usize) {
    let chars: Vec<_> = text.chars().collect();
    let Some(&ch) = chars.get(col) else {
        return (col, col);
    };
    let belongs = |c: char| {
        if ch.is_whitespace() {
            c.is_whitespace()
        } else if ch.is_alphanumeric() || ch == '_' {
            c.is_alphanumeric() || c == '_'
        } else {
            c == ch
        }
    };
    let mut a = col;
    let mut b = col + 1;
    while a > 0 && belongs(chars[a - 1]) {
        a -= 1
    }
    while b < chars.len() && belongs(chars[b]) {
        b += 1
    }
    (a, b)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Pos {
    pub line: usize,
    pub col: usize,
}
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Selection {
    pub side: usize,
    pub anchor: Pos,
    pub tip: Pos,
    pub lines: bool,
}

impl Doc {
    // Unchanged rows occur once in the unified projection, on the old side.
    pub fn visual_line(&self, unified: bool, k: usize, i: usize) -> usize {
        if !unified {
            return i;
        }
        let count = self.blocks.partition_point(|b| b.pos[k].start <= i);
        if count == 0 {
            return i;
        }
        let b = &self.blocks[count - 1];
        b.start[1] as usize
            + if k == 1 {
                b.pos[0].len()
            } else if i >= b.pos[0].end {
                b.pos[1].len()
            } else {
                0
            }
            + (i - b.pos[k].start)
    }
    pub fn row_at(&self, unified: bool, side: usize, line: usize) -> (usize, usize) {
        if !unified {
            return (side, line);
        }
        let n = self.blocks.partition_point(|b| b.start[1] as usize <= line);
        if n == 0 {
            return (0, line);
        }
        let b = &self.blocks[n - 1];
        let d = line - b.start[1] as usize;
        let [left, right] = b.pos.each_ref().map(|p| p.len());
        if d < left {
            (0, b.pos[0].start + d)
        } else if d < left + right {
            (1, b.pos[1].start + (d - left))
        } else {
            (0, b.pos[0].start + (d - right))
        }
    }
}

impl Selection {
    pub fn empty(&self) -> bool {
        !self.lines && self.anchor == self.tip
    }
    pub fn span(self, doc: &Doc, unified: bool, k: usize, i: usize) -> Option<(usize, usize)> {
        if !unified && k != self.side {
            return None;
        }
        let n = doc.visual_line(unified, k, i);
        let (a, b) = (self.anchor.min(self.tip), self.anchor.max(self.tip));
        if n < a.line || n > b.line {
            return None;
        }
        let start = if n == a.line && !self.lines { a.col } else { 0 };
        let end = if n == b.line && !self.lines {
            b.col
        } else {
            usize::MAX
        };
        Some((start, end))
    }
    pub fn text(self, doc: &Doc, unified: bool) -> String {
        let (a, b) = (self.anchor.min(self.tip), self.anchor.max(self.tip));
        let mut out = String::new();
        let mut originals: [Option<Vec<&str>>; 2] = Default::default();
        for line in a.line..=b.line {
            let (k, i) = doc.row_at(unified, self.side, line);
            let Some(row) = doc.rows[k].get(i) else { break };
            if line != a.line {
                out.push_str("\r\n")
            }
            if row.fold > 0 {
                let original = originals[k].get_or_insert_with(|| doc.data[k].lines().collect());
                let first = doc.rows[k][i - 1].no;
                out.push_str(&original[first..first + row.fold].join("\r\n"));
            } else if self.lines || (line != a.line && line != b.line) {
                out.push_str(&row.text);
            } else {
                let from = if line == a.line { a.col } else { 0 };
                let to = if line == b.line { b.col } else { usize::MAX };
                out.extend(row.text.chars().skip(from).take(to.saturating_sub(from)))
            }
        }
        out
    }
}

impl App {
    pub fn select_all(&mut self) {
        let side = self.selection.map_or(1, |s| s.side);
        let count = if self.unified {
            self.doc.total[1] as usize
        } else {
            self.doc.rows[side].len()
        };
        self.selection = count.checked_sub(1).map(|line| Selection {
            side,
            anchor: Pos { line: 0, col: 0 },
            tip: Pos { line, col: 0 },
            lines: true,
        });
    }
    pub fn extend_drag(&mut self, x: i32, y: i32, dpi: i32) {
        let (k, lines) = match self.drag {
            Text(k, _) => (k, false),
            Line(k, _) => (k, true),
            _ => return,
        };
        // Clamp to the nearest visible text row of the originating pane, even
        // across a fold, past EOF or while the pointer is outside the window.
        if let Some((_, Text(side, i))) = self
            .hits
            .iter()
            .filter(|(_, a)| matches!(*a,Text(j,_) if j==k || self.unified))
            .min_by_key(|(r, _)| (y - y.clamp(r.top, r.bottom - 1)).abs())
        {
            let act = if lines {
                Line(*side, *i)
            } else {
                Text(*side, *i)
            };
            self.select_at(act, x, dpi, true, false);
        }
    }
    pub fn select_at(&mut self, act: Act, x: i32, dpi: i32, extend: bool, double: bool) {
        let (k, i) = match act {
            Text(k, i) | Line(k, i) => (k, i),
            _ => return,
        };
        let Some(row) = self.doc.rows[k].get(i) else {
            return;
        };
        let Some((r, _)) = self.hits.iter().find(|p| p.1 == Text(k, i)) else {
            return;
        };
        let line = self.doc.visual_line(self.unified, k, i);
        let lines = matches!(act, Line(..));
        let col = if lines {
            0
        } else {
            column(
                &row.text,
                x - (r.left * dpi + 48) / 96 + self.horiz * self.cell,
                self.cell,
                !double,
            )
        };
        let tip = Pos { line, col };
        if extend
            && let Some(sel) = self.selection.as_mut()
            && (sel.side == k || self.unified)
        {
            sel.tip = tip;
            return;
        }
        let (start, end) = if double && !lines {
            word(&row.text, col)
        } else {
            (col, col)
        };
        self.selection = Some(Selection {
            side: k,
            anchor: Pos { line, col: start },
            tip: Pos { line, col: end },
            lines,
        });
    }
}
