//! Local Git snapshots and the in-memory text comparison model.
//! Each file has a left side (index 0) and a right side (index 1).
//! Source ranges keep their original line endings even when the display
//! ignores line-ending differences or folds unchanged regions.
use similar::{DiffTag, TextDiff};
use std::{
    fs,
    io::Write,
    ops::Range,
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
    time::Duration,
};

pub type Res<T> = Result<T, String>;
pub const LIMIT: usize = 6 * 1024 * 1024;
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct Stats {
    pub added: usize,
    pub removed: usize,
}
impl Stats {
    fn tally(&mut self, other: Self) {
        self.added += other.added;
        self.removed += other.removed
    }
}
#[derive(Clone)]
pub struct Entry {
    pub stats: Option<Stats>,
    pub name: String,
    pub kind: char,
}
#[derive(Clone)]
pub enum Source {
    Empty,
    Pair(PathBuf, PathBuf),
    Repo(PathBuf, String),
}
pub const PAGE_SIZE: usize = 60;
#[derive(Clone, Debug, Default)]
pub struct Commit {
    pub id: String,
    pub parents: String,
    pub email: String,
    pub authored: String,
    pub committer: String,
    pub committer_email: String,
    pub committed: String,
    pub message: std::sync::Arc<str>,
    pub subject: String,
    pub author: String,
    pub date: String,
}
impl Commit {
    pub fn title(&self) -> &str {
        if self.subject.is_empty() {
            crate::prefs::tr("（无标题）", "(No subject)")
        } else {
            &self.subject
        }
    }
    pub fn body(&self) -> &str {
        self.message
            .split_once('\n')
            .map_or("", |(_, body)| body.trim_start_matches(['\r', '\n']))
    }
    pub fn short(&self) -> &str {
        &self.id[..8]
    }
}
#[derive(Clone, Default, Debug, PartialEq, Eq)]
pub struct WorkspaceInfo {
    pub branch: String,
    pub modified: usize,
    pub added: usize,
    pub removed: usize,
    pub untracked: usize,
}
impl WorkspaceInfo {
    fn from_entries(branch: String, files: &[Entry]) -> Self {
        let mut info = Self {
            branch,
            ..Default::default()
        };
        for entry in files {
            match entry.kind {
                'A' => info.added += 1,
                'D' => info.removed += 1,
                '?' => info.untracked += 1,
                _ => info.modified += 1,
            }
        }
        info
    }
}

#[derive(Clone)]
pub struct Session {
    pub workspace: Option<WorkspaceInfo>,
    pub log: Vec<Commit>,
    pub chosen: Option<usize>,
    pub base: Option<String>,
    pub page: usize,
    pub more: bool,
    pub source: Source,
    pub files: Vec<Entry>,
    pub summary: (Stats, usize),
}
pub fn git(dir: &Path, args: &[&str]) -> Res<Vec<u8>> {
    let o = Command::new("git.exe")
        .current_dir(dir)
        .args([
            "--no-optional-locks",
            "-c",
            "core.quotepath=false",
            "-c",
            "core.fsmonitor=false",
        ])
        .args(args)
        .creation_flags(0x08000000)
        .output()
        .map_err(|e| format!("git.exe  ·  {e}"))?;
    if o.status.success() {
        Ok(o.stdout)
    } else {
        Err(String::from_utf8_lossy(&o.stderr).trim().to_string())
    }
}

// One Git process can serve both sides. Check the announced size before allocation.
fn blobs(root: &Path, specs: [Option<String>; 2]) -> Res<[String; 2]> {
    use std::{
        io::{BufRead, BufReader, Read},
        process::Stdio,
    };
    let mut data = [String::new(), String::new()];
    if specs.iter().all(Option::is_none) {
        return Ok(data);
    }
    let mut child = Command::new("git.exe")
        .current_dir(root)
        .args(["--no-optional-locks", "cat-file", "--batch"])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let result = (|| -> Res<()> {
        let mut input = child.stdin.take().unwrap();
        let mut out = BufReader::new(child.stdout.take().unwrap());
        for (i, spec) in specs.into_iter().enumerate() {
            if let Some(key) = spec {
                if key.contains(['\n', '\r']) {
                    return Err("文件名含换行符".into());
                }
                writeln!(input, "{key}").map_err(|e| e.to_string())?;
                let mut header = String::new();
                out.read_line(&mut header).map_err(|e| e.to_string())?;
                let mut parts = header.split_whitespace();
                if parts.nth(1) != Some("blob") {
                    return Err("Git 中无法读取该文件或对象不是普通文件".into());
                }
                let size = parts
                    .next()
                    .and_then(|n| n.parse::<usize>().ok())
                    .ok_or("无效的文件长度")?;
                if size > LIMIT {
                    return Err("仓库文件超过 6 MiB".into());
                }
                let mut buf = vec![0; size + 1];
                out.read_exact(&mut buf).map_err(|e| e.to_string())?;
                buf.pop();
                data[i] = as_text(buf)?;
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result?;
    Ok(data)
}
fn as_text(b: Vec<u8>) -> Res<String> {
    if b.len() > LIMIT {
        return Err("文件超过 6 MiB".into());
    }
    if b.contains(&0) {
        return Err("暂不支持二进制文件和 UTF-16".into());
    }
    let s = String::from_utf8(b).map_err(|_| "文件不是 UTF-8 编码")?;
    if s.lines().count() > 120000 || s.lines().any(|s| s.len() > 32000) {
        return Err("文件行数或单行长度超过限制".into());
    }
    Ok(s)
}
fn read(p: &Path) -> Res<String> {
    let m = p.symlink_metadata().map_err(|e| e.to_string())?;
    if !m.is_file() || m.len() > LIMIT as u64 {
        return Err("仅支持 6 MiB 以内的普通文件".into());
    }
    as_text(fs::read(p).map_err(|e| e.to_string())?)
}
fn fields(data: &[u8]) -> Res<Vec<&str>> {
    Ok(std::str::from_utf8(data)
        .map_err(|_| "路径编码不受支持")?
        .split_terminator('\0')
        .collect())
}

fn summary(entries: &[Entry]) -> (Stats, usize) {
    let mut total = Stats::default();
    let mut unavailable = 0;
    for item in entries {
        if let Some(v) = item.stats {
            total.tally(v)
        } else {
            unavailable += 1
        }
    }
    (total, unavailable)
}
// With --no-renames and -z, Git emits a raw header and path per entry,
// followed by name-keyed numstat records. Preserve tabs inside the path.
pub(crate) fn entries(data: &[u8]) -> Res<Vec<Entry>> {
    let mut fields = fields(data)?.into_iter().peekable();
    let mut files = Vec::new();
    while fields.peek().is_some_and(|s| s.starts_with(':')) {
        let header = fields.next().unwrap();
        let kind = header
            .split_whitespace()
            .last()
            .and_then(|s| s.chars().next())
            .ok_or("Git 状态为空")?;
        let name = fields.next().ok_or("Git 路径为空")?;
        files.push(Entry {
            name: name.into(),
            kind,
            stats: None,
        });
    }
    let mut by_path = std::collections::HashMap::new();
    for record in fields {
        let mut v = record.splitn(3, '\t');
        if let (Some(a), Some(d), Some(path)) = (v.next(), v.next(), v.next())
            && let (Ok(added), Ok(removed)) = (a.parse(), d.parse())
        {
            by_path.insert(path, Stats { added, removed });
        }
    }
    for f in &mut files {
        f.stats = by_path.get(f.name.as_str()).copied()
    }
    Ok(files)
}
fn added_file(root: &Path, n: &str, kind: char) -> Entry {
    let stats = read(&root.join(n)).ok().map(|s| Stats {
        added: s.lines().count(),
        removed: 0,
    });
    Entry {
        name: n.into(),
        kind,
        stats,
    }
}
impl Session {
    #[cfg(test)]
    pub fn fixture() -> Self {
        Self::new(&["fixtures/before.c".into(), "fixtures/after.c".into()]).unwrap()
    }

    pub fn new(paths: &[PathBuf]) -> Res<Self> {
        let source = match paths {
            [] => Source::Empty,
            [a, b] => Source::Pair(a.clone(), b.clone()),
            [dir] if dir.is_dir() => {
                let root = String::from_utf8(git(dir, &["rev-parse", "--show-toplevel"])?)
                    .map_err(|_| "路径编码错误")?;
                let root = PathBuf::from(root.trim_end());
                let rev = match git(&root, &["rev-parse", "--verify", "HEAD"]) {
                    Ok(b) => String::from_utf8_lossy(&b).trim().to_owned(),
                    Err(_) => String::new(),
                };
                Source::Repo(root, rev)
            }
            _ => return Err("请打开一个 Git 仓库，或同时拖入两个文件".into()),
        };
        let mut files = vec![];
        if let Source::Repo(root, rev) = &source {
            if rev.is_empty() {
                for n in fields(&git(root, &["ls-files", "--cached", "-z"])?)? {
                    if root.join(n).is_file() {
                        files.push(added_file(root, n, 'A'))
                    }
                }
            } else {
                let output = git(
                    root,
                    &[
                        "diff",
                        "--no-ext-diff",
                        "--no-textconv",
                        "--no-renames",
                        "--raw",
                        "--numstat",
                        "-z",
                        rev,
                        "--",
                    ],
                )?;
                files = entries(&output)?;
            }
            for n in fields(&git(
                root,
                &["ls-files", "--others", "--exclude-standard", "-z"],
            )?)? {
                files.push(added_file(root, n, '?'))
            }
            files.sort_by(|a, b| a.name.cmp(&b.name));
            let mut both = Vec::new();
            files.dedup_by(|a, b| {
                if a.name == b.name {
                    b.kind = 'M';
                    b.stats = None;
                    both.push(b.name.clone());
                    true
                } else {
                    false
                }
            });
            for path in both {
                let Ok(i) = files.binary_search_by(|e| e.name.cmp(&path)) else {
                    continue;
                };
                let e = &mut files[i];
                // A staged deletion with an untracked replacement has two input records.
                if let Ok(s) = read(&root.join(&e.name))
                    && let Ok([old, _]) = blobs(root, [Some(format!("{rev}:{}", e.name)), None])
                {
                    let mut doc = Doc {
                        data: [old, s],
                        ..Default::default()
                    };
                    doc.build(true);
                    e.stats = Some(doc.stats);
                }
            }
        } else if matches!(source, Source::Pair(..)) {
            files.push(Entry {
                stats: None,
                name: "".into(),
                kind: 'M',
            })
        }
        let workspace = if let Source::Repo(root, _) = &source {
            let branch = git(root, &["symbolic-ref", "--quiet", "--short", "HEAD"])
                .map(|bytes| String::from_utf8_lossy(&bytes).trim().to_string())
                .unwrap_or_default();
            Some(WorkspaceInfo::from_entries(branch, &files))
        } else {
            None
        };
        Ok(Self {
            source,
            workspace,
            summary: summary(&files),
            files,
            log: vec![],
            chosen: None,
            base: None,
            page: 0,
            more: false,
        })
    }

    pub fn in_repo(&self) -> bool {
        matches!(self.source, Source::Repo(..))
    }
    pub fn selected(&self) -> Option<&Commit> {
        self.chosen.and_then(|i| self.log.get(i))
    }
    pub fn history(&self, page: usize, keep: Option<&str>) -> Res<Self> {
        let list = self.log_page(page)?;
        let i = list
            .log
            .iter()
            .position(|c| Some(c.id.as_str()) == keep)
            .unwrap_or(0);
        list.commit(i)
    }

    // A diff sidebar can browse the log without calculating changes for
    // the first commit on every page, especially for a large initial import.
    pub fn log_page(&self, page: usize) -> Res<Self> {
        let Source::Repo(root, head) = &self.source else {
            return Err("先打开一个 Git 仓库".into());
        };
        if head.is_empty() {
            return Err("这个仓库还没有提交".into());
        }
        // Keep the page pinned to the same HEAD until an explicit refresh.
        let bytes = git(
            root,
            &[
                "log",
                "--no-show-signature",
                "--no-decorate",
                "--no-color",
                "--encoding=UTF-8",
                "-z",
                "--format=%H%x00%P%x00%an%x00%ai%x00%B%x00%ae%x00%cn%x00%ce%x00%ci",
                &format!("--skip={}", page * PAGE_SIZE),
                &format!("-{}", PAGE_SIZE + 1),
                head,
                "--",
            ],
        )?;
        let text = String::from_utf8_lossy(&bytes);
        let fields = text.split_terminator('\0').collect::<Vec<_>>();
        let mut log = Vec::new();
        let (records, tail) = fields.as_chunks::<9>();
        if !tail.is_empty() {
            return Err("无法解析提交信息".into());
        }
        for row in records {
            if !row[0].bytes().all(|v| v.is_ascii_hexdigit()) || row[0].len() < 8 {
                return Err("无法读取提交编号".into());
            }
            let message = row[4].trim_end_matches(['\r', '\n']);
            let subject = message.lines().next().unwrap_or_default();
            log.push(Commit {
                id: row[0].into(),
                parents: row[1].into(),
                author: row[2].into(),
                date: row[3].split_whitespace().next().unwrap_or_default().into(),
                authored: row[3].into(),
                email: row[5].into(),
                committer: row[6].into(),
                committer_email: row[7].into(),
                committed: row[8].into(),
                message: message.into(),
                subject: subject.into(),
            });
        }
        let more = log.len() > PAGE_SIZE;
        log.truncate(PAGE_SIZE);
        if log.is_empty() {
            return Err("没有更多提交".into());
        }
        Ok(Self {
            source: self.source.clone(),
            workspace: None,
            log,
            files: vec![],
            summary: Default::default(),
            chosen: None,
            base: self.base.clone(),
            page,
            more,
        })
    }
    pub fn left_id<'a>(&'a self, c: &'a Commit) -> &'a str {
        self.base
            .as_deref()
            .filter(|&id| id != c.id)
            .or_else(|| c.parents.split_whitespace().next())
            .unwrap_or_default()
    }
    /// Collect paths and statistics for a revision. The file contents are
    /// intentionally read later, only when a specific path is opened.
    pub fn commit(&self, i: usize) -> Res<Self> {
        let Source::Repo(root, _) = &self.source else {
            return Err("未选择仓库".into());
        };
        let c = self.log.get(i).ok_or("没有更多提交")?;
        let mut args = vec![
            "diff-tree",
            "--no-commit-id",
            "-r",
            "-z",
            "--raw",
            "--numstat",
            "--no-renames",
            "--no-ext-diff",
            "--no-textconv",
        ];
        let left = self.left_id(c);
        if !left.is_empty() {
            args.push(left)
        } else {
            args.push("--root")
        }
        args.extend([c.id.as_str(), "--"]);
        let raw = git(root, &args)?;
        let files = entries(&raw)?;
        Ok(Self {
            source: self.source.clone(),
            workspace: None,
            log: self.log.clone(),
            summary: summary(&files),
            files,
            chosen: Some(i),
            base: self.base.clone(),
            page: self.page,
            more: self.more,
        })
    }
    pub fn paths(&self) -> Vec<PathBuf> {
        match &self.source {
            Source::Empty => vec![],
            Source::Pair(a, b) => vec![a.clone(), b.clone()],
            Source::Repo(p, _) => vec![p.clone()],
        }
    }
    pub fn load(&self, i: usize) -> Res<([String; 2], [String; 2])> {
        Ok(match &self.source {
            Source::Empty => return Err("请打开一个 Git 仓库，或同时拖入两个文件".into()),
            Source::Pair(a, b) => {
                let label = |p: &Path| {
                    format!(
                        "{} ({})",
                        p.file_name().unwrap_or_default().to_string_lossy(),
                        p.parent().unwrap_or(Path::new("")).display()
                    )
                };
                ([label(a), label(b)], [read(a)?, read(b)?])
            }
            Source::Repo(root, rev) => {
                let c = self.selected();
                let e = self.files.get(i).ok_or(if c.is_some() {
                    "此提交没有文件差异"
                } else {
                    "工作区没有改动"
                })?;
                let n = &e.name;
                let base = c.map_or(rev.as_str(), |c| self.left_id(c));
                let mut specs = [None, None];
                if !matches!(e.kind, 'A' | '?') && !base.is_empty() {
                    specs[0] = Some(format!("{base}:{n}"))
                }
                if let Some(commit) = c
                    && e.kind != 'D'
                {
                    specs[1] = Some(format!("{}:{n}", commit.id))
                }
                let mut data = blobs(root, specs)?;
                if c.is_none() && e.kind != 'D' {
                    data[1] = read(&root.join(n))?
                }
                let labels = if let Some(c) = c {
                    [
                        if base.is_empty() {
                            "初始版本".into()
                        } else {
                            base[..8].into()
                        },
                        c.short().to_owned(),
                    ]
                } else {
                    ["HEAD".into(), "工作区".into()]
                };
                (labels.map(|tag| format!("{n}  ({tag})")), data)
            }
        })
    }
}
#[derive(Default, Clone)]
pub struct Row {
    pub no: usize,
    pub text: String,
    pub marks: Vec<bool>,
    pub extra: bool,
    pub inserted: bool,
    pub group: Option<usize>,
    pub fold: usize,
}
#[derive(Clone, Debug)]
pub struct Block {
    pub src: [Range<usize>; 2],
    pub pos: [Range<usize>; 2],
    pub start: [i32; 2],
}
impl Block {
    pub fn kind(&self) -> usize {
        if self.src[0].is_empty() {
            1
        } else if self.src[1].is_empty() {
            2
        } else {
            0
        }
    }
}
#[derive(Default)]
pub struct Doc {
    pub stats: Stats,
    pub data: [String; 2],
    pub label: [String; 2],
    pub rows: [Vec<Row>; 2],
    pub blocks: Vec<Block>,
    pub message: String,
    pub columns: i32,
    pub crlf: [bool; 2],
    pub total: [i32; 2],
}
fn lines(s: &str) -> Vec<&str> {
    s.split_inclusive('\n').collect()
}
fn plain(s: &str) -> &str {
    s.strip_suffix("\r\n")
        .or_else(|| s.strip_suffix('\n'))
        .unwrap_or(s)
}

// Pair lines with similar beginnings/endings before comparing individual characters.
// Giving whole inserted lines their own color avoids spurious matches in indentation.
fn inline(a: &mut [Row], b: &mut [Row]) {
    if a.len() * b.len() > 2400 {
        return;
    }
    let mut at = [0usize; 2];
    let mut spent = 0;
    while at[0] < a.len() && at[1] < b.len() {
        let rest = [a.len() - at[0], b.len() - at[1]];
        let longer = usize::from(rest[1] > rest[0]);
        let skip = rest[0].abs_diff(rest[1]);
        let similarity = |offset: usize| {
            let x = a[at[0] + if longer == 0 { offset } else { 0 }].text.trim();
            let y = b[at[1] + if longer == 1 { offset } else { 0 }].text.trim();
            let n = x.bytes().zip(y.bytes()).take_while(|(l, r)| l == r).count()
                + x.bytes()
                    .rev()
                    .zip(y.bytes().rev())
                    .take_while(|(l, r)| l == r)
                    .count();
            n * 1000 / (1 + x.len().max(y.len()))
        };
        let shift = (0..=skip).rev().max_by_key(|&j| similarity(j)).unwrap();
        for _ in 0..shift {
            if longer == 0 {
                a[at[0]].extra = true
            } else {
                b[at[1]].extra = true
            }
            at[longer] += 1;
        }
        let (x, y) = (&mut a[at[0]], &mut b[at[1]]);
        spent += x.text.len() + y.text.len();
        if spent > 16000 {
            return;
        }
        let d = TextDiff::configure()
            .timeout(Duration::from_millis(6))
            .diff_chars(x.text.as_str(), y.text.as_str());
        for op in d.ops() {
            x.marks.extend(std::iter::repeat_n(
                op.tag() != DiffTag::Equal,
                op.old_range().len(),
            ));
            y.marks.extend(std::iter::repeat_n(
                op.tag() != DiffTag::Equal,
                op.new_range().len(),
            ));
        }
        x.inserted = !y.marks.iter().any(|&v| v);
        y.inserted = !x.marks.iter().any(|&v| v);
        at[0] += 1;
        at[1] += 1
    }
    for r in a[at[0]..].iter_mut().chain(&mut b[at[1]..]) {
        r.extra = true
    }
}
impl Doc {
    pub fn load(session: &Session, i: usize, fold: bool) -> Self {
        match session.load(i) {
            Ok((label, data)) => {
                let mut d = Self {
                    label,
                    data,
                    ..Default::default()
                };
                d.build(fold);
                d
            }
            Err(message) => Self {
                message,
                ..Default::default()
            },
        }
    }
    pub fn build(&mut self, fold: bool) {
        self.crlf = self.data.each_ref().map(|s| s.contains("\r\n"));
        self.rows = Default::default();
        self.blocks.clear();
        let orig = self.data.each_ref().map(|s| lines(s));
        let clean = orig
            .each_ref()
            .map(|v| v.iter().map(|s| plain(s)).collect::<Vec<_>>());
        let diff = TextDiff::configure()
            .timeout(Duration::from_millis(350))
            .diff_slices(&clean[0], &clean[1]);
        let mut extra = [0i32; 2];
        let inline_budget = std::time::Instant::now();
        for op in diff.ops() {
            let ranges = [op.old_range(), op.new_range()];
            let changed = op.tag() != DiffTag::Equal;
            let mut block = Block {
                src: ranges.clone(),
                pos: [0..0, 0..0],
                start: extra.map(|n| n + self.rows[0].len() as i32),
            };
            for k in 0..2 {
                let rows = &mut self.rows[k];
                let start = rows.len();
                for (j, i) in ranges[k].clone().enumerate() {
                    if fold && !changed && ranges[k].len() > 9 && j >= 3 && j < ranges[k].len() - 3
                    {
                        if j == 3 {
                            rows.push(Row {
                                fold: ranges[k].len() - 6,
                                ..Default::default()
                            })
                        }
                        continue;
                    }
                    rows.push(Row {
                        no: i + 1,
                        text: clean[k][i].to_string(),
                        group: changed.then_some(self.blocks.len()),
                        ..Default::default()
                    });
                }
                block.pos[k] = start..rows.len();
            }
            if changed {
                if block.kind() == 0 && inline_budget.elapsed() < Duration::from_millis(450) {
                    let [a, b] = &mut self.rows;
                    inline(&mut a[block.pos[0].clone()], &mut b[block.pos[1].clone()]);
                }
                extra[0] += block.pos[1].len().saturating_sub(block.pos[0].len()) as i32;
                extra[1] += block.pos[1].len() as i32;
                self.blocks.push(block)
            }
        }
        self.total = extra.map(|n| n + self.rows[0].len() as i32);
        self.metrics();
    }
    // Folding changes only the projection. Keep all character marks and changed rows.
    pub fn refold(&mut self, fold: bool) {
        let orig = self.data.each_ref().map(|s| lines(s));
        let mut prior = std::mem::take(&mut self.rows);
        let mut cursor = [0usize; 2];
        let mut extra = [0i32; 2];
        for i in 0..=self.blocks.len() {
            let mut block = self.blocks.get_mut(i);
            for k in 0..2 {
                let end = block.as_ref().map_or(orig[k].len(), |b| b.src[k].start);
                let start = cursor[k];
                let rows = &mut self.rows[k];
                let mut j = start;
                while j < end {
                    if fold && end - start > 9 && j == start + 3 {
                        rows.push(Row {
                            fold: end - start - 6,
                            ..Default::default()
                        });
                        j = end - 3;
                    } else {
                        rows.push(Row {
                            no: j + 1,
                            text: plain(orig[k][j]).to_owned(),
                            ..Default::default()
                        });
                        j += 1;
                    }
                }
                if let Some(b) = block.as_mut() {
                    let begin = rows.len();
                    for row in &mut prior[k][b.pos[k].clone()] {
                        rows.push(std::mem::take(row))
                    }
                    b.pos[k] = begin..rows.len();
                    cursor[k] = b.src[k].end;
                }
            }
            if let Some(b) = block {
                b.start = extra.map(|n| n + b.pos[0].start as i32);
                extra[0] += b.pos[1].len().saturating_sub(b.pos[0].len()) as i32;
                extra[1] += b.pos[1].len() as i32;
            }
        }
        self.total = extra.map(|n| n + self.rows[0].len() as i32);
        self.metrics();
    }
    fn metrics(&mut self) {
        self.stats = Stats::default();
        for b in &self.blocks {
            self.stats.tally(Stats {
                added: b.src[1].len(),
                removed: b.src[0].len(),
            })
        }
        self.columns = self
            .rows
            .iter()
            .flatten()
            .map(|r| r.text.chars().fold(0i32, |n, c| n + crate::advance(n, c)))
            .max()
            .unwrap_or(0);
        self.message = if self.data[0] != self.data[1] && self.blocks.is_empty() {
            "仅换行格式或末尾换行不同".into()
        } else {
            String::new()
        };
    }
    /// Replace one hunk in memory and return the old target for undo.
    /// Neither the working tree nor the Git index is updated here.
    pub fn apply(&mut self, idx: usize, to: usize, fold: bool) -> String {
        let from = 1 - to;
        let block = &self.blocks[idx];
        let src = lines(&self.data[from]);
        let target = lines(&self.data[to]);
        let eol = if (if self.data[to].is_empty() {
            &self.data[from]
        } else {
            &self.data[to]
        })
        .split_inclusive('\n')
        .next()
        .is_some_and(|s| s.ends_with("\r\n"))
        {
            "\r\n"
        } else {
            "\n"
        };
        let range = block.src[to].clone();
        let mut next = target[..range.start].concat();
        let part = &src[block.src[from].clone()];
        if !part.is_empty() && !next.is_empty() && !next.ends_with('\n') {
            next.push_str(eol)
        }
        for (i, s) in part.iter().enumerate() {
            next.push_str(plain(s));
            if s.ends_with('\n') || i + 1 < part.len() || range.end < target.len() {
                next.push_str(eol)
            }
        }
        next.push_str(&target[range.end..].concat());
        let old = std::mem::replace(&mut self.data[to], next);
        self.build(fold);
        old
    }
    /// Create the destination exclusively so a concurrent save cannot
    /// silently overwrite a file between the picker and the write.
    pub fn export(&self, k: usize, p: &Path) -> Res<()> {
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(p)
            .map_err(|e| {
                loc!(
                    "请选择新文件名，已有文件不会被覆盖。\n{e}",
                    "Choose a new file name. Existing files will not be overwritten.\n{e}"
                )
            })?;
        f.write_all(self.data[k].as_bytes())
            .and_then(|_| f.sync_all())
            .map_err(|e| e.to_string())
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    fn make(a: &str, b: &str) -> Doc {
        let mut d = Doc {
            data: [a.into(), b.into()],
            ..Default::default()
        };
        d.build(false);
        d
    }
    #[test]
    fn compare() {
        let s = Session::fixture();
        let mut d = Doc::load(&s, 0, false);
        assert_eq!(d.blocks.len(), 4);
        assert!(d.rows[1][12].extra);
        assert!(!d.rows[1][15].extra);
        assert!(d.rows[0][3].marks.ends_with(&[true, true]));
        for i in (0..4).rev() {
            d.apply(i, 1, false);
        }
        assert_eq!(d.data[0], d.data[1]);
    }
    #[test]
    fn roundtrip() {
        for (a, b) in [
            ("", "new\n"),
            ("old", ""),
            ("a\nb", "a"),
            ("a", "a\nb"),
            ("x\nz", "x\ny\nz"),
            ("温度 32\n", "温度 38\n"),
        ] {
            for t in 0..2 {
                let mut d = make(a, b);
                d.apply(0, t, false);
                assert_eq!(d.blocks.len(), 0)
            }
        }
    }
    #[test]
    fn endings() {
        let d = make("x\r\ny\r\n", "x\ny\n");
        assert!(d.blocks.is_empty());
        assert!(!d.message.is_empty())
    }
    #[test]
    fn fold() {
        let mut d = make(&"x\n".repeat(30), &"x\n".repeat(30));
        d.build(true);
        assert_eq!(d.rows[0][3].fold, 24)
    }
}

#[test]
fn mixed_line_endings() {
    let mut d = Doc {
        data: ["a\n1\nb\n".into(), "a\n2\nb\r\n".into()],
        ..Default::default()
    };
    d.build(false);
    d.apply(0, 1, false);
    assert_eq!(d.data[1], "a\n1\nb\r\n");
    let mut d = Doc {
        data: ["a\r\nb\r\n".into(), String::new()],
        ..Default::default()
    };
    d.build(false);
    d.apply(0, 1, false);
    assert_eq!(d.data[0], d.data[1]);
}
