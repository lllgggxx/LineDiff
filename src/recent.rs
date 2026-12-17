//! Recent items contain locations and immutable Git revision IDs only.
//! Parsing a list never probes a repository, drive or file in that list.
use super::{model::*, prefs};
use std::{
    fs,
    io::{self, Read, Seek, Write},
    path::{Path, PathBuf},
};

pub const LIMITS: [usize; 2] = [12, 24];

#[derive(Clone, Debug, Eq, PartialEq)]
pub struct Revision {
    pub head: String,
    pub page: usize,
    pub id: String,
    pub base: Option<String>,
}
#[derive(Clone, Debug, Eq, PartialEq)]
pub enum Recent {
    Project(PathBuf),
    Pair(PathBuf, PathBuf),
    Git {
        root: PathBuf,
        name: String,
        rev: Option<Revision>,
    },
}
fn absolute(p: &Path) -> PathBuf {
    std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf())
}
fn same_path(a: &Path, b: &Path) -> bool {
    a == b || a.as_os_str().eq_ignore_ascii_case(b.as_os_str())
}
fn hash(id: &str) -> bool {
    matches!(id.len(), 40 | 64) && id.bytes().all(|b| b.is_ascii_hexdigit())
}
impl Recent {
    pub fn from_session(s: &Session, file: Option<usize>) -> Option<Self> {
        match &s.source {
            Source::Empty => None,
            Source::Pair(a, b) => Some(Self::Pair(absolute(a), absolute(b))),
            Source::Repo(root, head) => {
                let root = absolute(root);
                let Some(i) = file else {
                    return Some(Self::Project(root));
                };
                let name = s.files.get(i)?.name.clone();
                let rev = s.selected().map(|c| Revision {
                    head: head.clone(),
                    page: s.page,
                    id: c.id.clone(),
                    base: s.base.clone().filter(|b| b != &c.id),
                });
                Some(Self::Git { root, name, rev })
            }
        }
    }
    pub fn column(&self) -> usize {
        usize::from(!matches!(self, Self::Project(_)))
    }
    pub fn same(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::Project(a), Self::Project(b)) => same_path(a, b),
            (Self::Pair(a, b), Self::Pair(l, r)) => same_path(a, l) && same_path(b, r),
            (
                Self::Git {
                    root: a,
                    name: x,
                    rev: l,
                },
                Self::Git {
                    root: b,
                    name: y,
                    rev: r,
                },
            ) => {
                same_path(a, b)
                    && x == y
                    && match (l, r) {
                        (Some(l), Some(r)) => l.id == r.id && l.base == r.base,
                        (None, None) => true,
                        _ => false,
                    }
            }
            _ => false,
        }
    }
    // Only called on the existing background loader. A missing entry must
    // never fall back to the first file or the first commit.
    pub fn reopen(self) -> Res<(Session, Option<usize>)> {
        match self {
            Self::Project(p) => Ok((Self::repository(&p)?, None)),
            Self::Pair(a, b) => {
                if !a.is_file() || !b.is_file() {
                    return Err("找不到对比文件，可能已移动或删除".into());
                }
                Ok((Session::new(&[a, b])?, Some(0)))
            }
            Self::Git { root, name, rev } => {
                let mut s = Self::repository(&root)?;
                if let Some(rev) = rev {
                    s.base = rev.base;
                    s.source = Source::Repo(root.clone(), rev.head);
                    let page = s.history(rev.page, Some(&rev.id));
                    s = match page {
                        Ok(page) if page.selected().is_some_and(|c| c.id == rev.id) => page,
                        _ => {
                            // Old HEAD may have been pruned after a branch switch.
                            s.source = Source::Repo(root, rev.id.clone());
                            s.history(0, Some(&rev.id))
                                .map_err(|_| "原提交或对比基准已不可用")?
                        }
                    };
                    if s.selected().is_none_or(|c| c.id != rev.id) {
                        return Err("原提交或对比基准已不可用".into());
                    }
                }
                let i = s
                    .files
                    .iter()
                    .position(|e| e.name == name)
                    .ok_or("该文件已不在改动列表中，请从项目总览查看当前改动")?;
                Ok((s, Some(i)))
            }
        }
    }
    fn repository(root: &Path) -> Res<Session> {
        if !root.is_dir() {
            return Err("找不到原项目目录，可能已移动或删除".into());
        }
        let s = Session::new(&[root.to_path_buf()])?;
        if !matches!(&s.source, Source::Repo(p,_) if same_path(&absolute(p),root)) {
            return Err("原目录已不再是该 Git 项目的根目录".into());
        }
        Ok(s)
    }
    fn encode(&self) -> Option<String> {
        let fields = match self {
            Self::Project(p) => vec!["P", p.to_str()?],
            Self::Pair(a, b) => vec!["D", a.to_str()?, b.to_str()?],
            Self::Git {
                root,
                name,
                rev: None,
            } => vec!["W", root.to_str()?, name],
            Self::Git {
                root,
                name,
                rev: Some(r),
            } => {
                let page = r.page.to_string();
                return Some(serialize(&[
                    "C",
                    root.to_str()?,
                    name,
                    &r.head,
                    &page,
                    &r.id,
                    r.base.as_deref().unwrap_or(""),
                ]));
            }
        };
        Some(serialize(&fields))
    }
    fn decode(line: &str) -> Option<Self> {
        fn path(s: &str) -> Option<PathBuf> {
            let p = PathBuf::from(s);
            p.is_absolute().then_some(p)
        }
        fn file(s: &str) -> Option<String> {
            (!s.is_empty()
                && Path::new(s)
                    .components()
                    .all(|p| matches!(p, std::path::Component::Normal(_))))
            .then(|| s.to_string())
        }
        if line.contains('\0') {
            return None;
        }
        let data: Vec<_> = line
            .split('\t')
            .map(|s| {
                s.replace("%09", "\t")
                    .replace("%0A", "\n")
                    .replace("%0D", "\r")
                    .replace("%25", "%")
            })
            .collect();
        let parts: Vec<_> = data.iter().map(String::as_str).collect();
        match &parts[..] {
            ["P", p] => Some(Self::Project(path(p)?)),
            ["D", a, b] => Some(Self::Pair(path(a)?, path(b)?)),
            ["W", p, n] => Some(Self::Git {
                root: path(p)?,
                name: file(n)?,
                rev: None,
            }),
            ["C", p, n, head, page, id, base]
                if hash(head) && hash(id) && (base.is_empty() || hash(base)) =>
            {
                let page = page.parse::<usize>().ok()?;
                page.checked_mul(PAGE_SIZE)?;
                Some(Self::Git {
                    root: path(p)?,
                    name: file(n)?,
                    rev: Some(Revision {
                        head: head.to_string(),
                        page,
                        id: id.to_string(),
                        base: (!base.is_empty()).then(|| base.to_string()),
                    }),
                })
            }
            _ => None,
        }
    }
}

fn serialize(fields: &[&str]) -> String {
    fields
        .iter()
        .map(|s| {
            s.replace('%', "%25")
                .replace('\t', "%09")
                .replace('\n', "%0A")
                .replace('\r', "%0D")
        })
        .collect::<Vec<_>>()
        .join("\t")
}

#[derive(Default)]
pub struct Recents {
    pub items: Vec<Recent>,
    file: Option<PathBuf>,
    pub offset: [usize; 2],
    pub visible: usize,
    pub overlay: bool,
    pub issue: bool,
}
enum Change {
    Add(Recent),
    Remove(Recent),
    Clear,
}
impl Recents {
    pub fn new() -> Self {
        let file = if cfg!(test) {
            None
        } else {
            prefs::folder().map(|dir| dir.join("recent.tsv"))
        };
        let mut r = Self {
            issue: file.is_none() && !cfg!(test),
            file,
            ..Default::default()
        };
        r.reload();
        r
    }
    pub fn reload(&mut self) {
        let Some(path) = &self.file else {
            return;
        };
        match fs::File::open(path).and_then(|mut f| Self::read(&mut f)) {
            Ok(items) => {
                self.items = items;
                self.issue = false;
            }
            Err(e) if e.kind() == io::ErrorKind::NotFound => {
                self.items.clear();
                self.issue = false;
            }
            Err(_) => self.issue = true,
        }
    }
    fn read(f: &mut fs::File) -> io::Result<Vec<Recent>> {
        let mut text = String::new();
        f.take(8 * 1024 * 1024).read_to_string(&mut text)?;
        let mut items: Vec<Recent> = Vec::new();
        let mut counts = [0; 2];
        for r in text.lines().filter_map(Recent::decode) {
            let col = r.column();
            if counts[col] < LIMITS[col] && !items.iter().any(|i| i.same(&r)) {
                items.push(r);
                counts[col] += 1;
            }
        }
        Ok(items)
    }
    fn apply(items: &mut Vec<Recent>, change: &Change) {
        match change {
            Change::Add(r) => {
                items.retain(|i| !i.same(r));
                items.insert(0, r.clone());
                let mut n = [0; 2];
                items.retain(|i| {
                    let col = i.column();
                    n[col] += 1;
                    n[col] <= LIMITS[col]
                });
            }
            Change::Remove(r) => items.retain(|i| !i.same(r)),
            Change::Clear => items.clear(),
        }
    }
    fn persist(path: &Path, change: &Change) -> io::Result<Vec<Recent>> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        // Merge with what other windows wrote, never restore entries from a
        // stale in-memory list after another instance cleared its history.
        let mut f = fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .read(true)
            .write(true)
            .open(path)?;
        f.lock()?;
        let mut items = if matches!(change, Change::Clear) {
            Vec::new()
        } else {
            Self::read(&mut f)?
        };
        Self::apply(&mut items, change);
        let text = items
            .iter()
            .filter_map(Recent::encode)
            .collect::<Vec<_>>()
            .join("\r\n");
        f.rewind()?;
        f.write_all(text.as_bytes())?;
        f.set_len(text.len() as u64)?;
        Ok(items)
    }
    fn update(&mut self, change: Change) {
        if let Some(p) = &self.file {
            match Self::persist(p, &change) {
                Ok(items) => {
                    self.items = items;
                    self.issue = false;
                    return;
                }
                Err(_) => self.issue = true,
            }
        }
        Self::apply(&mut self.items, &change);
    }
    pub fn add(&mut self, r: Recent) {
        self.offset[r.column()] = 0;
        self.update(Change::Add(r))
    }
    pub fn remove(&mut self, i: usize) {
        if let Some(r) = self.items.get(i) {
            self.update(Change::Remove(r.clone()));
        }
    }
    pub fn clear(&mut self) {
        self.update(Change::Clear);
        self.offset = [0; 2];
    }
    pub fn count(&self, col: usize) -> usize {
        self.items.iter().filter(|r| r.column() == col).count()
    }
    pub fn scroll(&mut self, col: usize, delta: i32) {
        let last = self.count(col).saturating_sub(self.visible.max(1));
        self.offset[col] = self.offset[col]
            .saturating_add_signed(delta as isize)
            .min(last);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_and_reject_invalid_records() {
        let root = PathBuf::from(r"C:\local repo\中文%0A");
        let items = [
            Recent::Project(root.clone()),
            Recent::Pair(root.join("version 1.rs"), root.join("二.rs")),
            Recent::Git {
                root: root.clone(),
                name: "folder/hello.c".into(),
                rev: None,
            },
            Recent::Git {
                root,
                name: "temp/温度 test %.c".into(),
                rev: Some(Revision {
                    page: 2,
                    head: "a".repeat(64),
                    id: "b".repeat(64),
                    base: Some("c".repeat(64)),
                }),
            },
        ];
        for r in items {
            assert_eq!(Recent::decode(&r.encode().unwrap()), Some(r));
        }
        for invalid in [
            "",
            "P\t..",
            "D\tC:\\a.c",
            "W\tC:\\repo\t../private.c",
            "C\tC:\\repo\tmain.c\tabcdef\t1\t--all\t",
            "P\tC:\\path\0",
        ] {
            assert_eq!(Recent::decode(invalid), None);
        }
    }

    #[test]
    fn independent_limits_and_most_recent_first() {
        let mut list = Recents::default();
        for i in 0..30 {
            list.add(Recent::Project(format!(r"C:\proj{i}").into()));
            list.add(Recent::Pair(format!(r"C:\a{i}").into(), r"C:\b".into()));
        }
        assert_eq!([list.count(0), list.count(1)], LIMITS);
        let swap = Recent::Pair(r"c:\A21".into(), r"C:\b".into());
        list.add(swap.clone());
        assert_eq!(list.items[0], swap);
        assert_eq!(list.items.iter().filter(|r| r.same(&swap)).count(), 1);
        let reverse = Recent::Pair(r"C:\b".into(), r"c:\A21".into());
        list.add(reverse);
        assert_eq!(list.items[1], swap);
        list.visible = 3;
        list.scroll(1, 45);
        assert_eq!(list.offset, [0, 21]);
        list.remove(0);
        list.scroll(1, 0);
        assert_eq!(list.offset, [0, 20]);
        list.clear();
        assert!(list.items.is_empty());
    }

    #[test]
    fn changes_persist_across_windows_and_clear_only_paths() {
        let dir = std::env::temp_dir().join(format!(
            "linediff-recents-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        fs::create_dir(&dir).unwrap();
        let file = dir.join("recent.tsv");
        let source = dir.join("before.txt");
        fs::write(&source, b"secret preview marker").unwrap();
        let a = Recent::Pair(source.clone(), dir.join("after.c"));
        let b = Recent::Project(dir.clone());
        let saved = || Recents {
            file: Some(file.clone()),
            ..Default::default()
        };
        let mut left = saved();
        left.add(a.clone());
        left.add(b.clone());
        assert!(
            !fs::read_to_string(&file)
                .unwrap()
                .contains("secret preview marker")
        );
        let mut right = saved();
        right.reload();
        assert_eq!(right.items, left.items);
        right.remove(0);
        left.reload();
        assert_eq!(left.items, vec![a]);
        right.clear();
        assert_eq!(fs::metadata(&file).unwrap().len(), 0);
        left.add(b.clone());
        right.reload();
        assert_eq!(right.items, vec![b]);
        assert_eq!(
            fs::read_to_string(&source).unwrap(),
            "secret preview marker"
        );
        fs::remove_file(source).unwrap();
        fs::remove_file(file).unwrap();
        fs::remove_dir(dir).unwrap();
    }

    #[test]
    fn missing_comparisons_do_not_open_a_different_file() {
        let a = Recent::Pair(
            absolute(Path::new("fixtures/before.c")),
            absolute(Path::new("fixtures/no-such-file.c")),
        );
        assert!(a.reopen().is_err());
        if let Some(path) = std::env::var_os("LINEDIFF_CHECK_GIT") {
            let r = Recent::Git {
                root: absolute(Path::new(&path)),
                name: "not-a-change.c".into(),
                rev: None,
            };
            assert!(r.reopen().is_err());
        }
    }
}
