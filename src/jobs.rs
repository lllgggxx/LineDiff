//! Background Git and file operations. Each queue has its own sequence
//! counter so a canceled request cannot supersede a newer result.
use crate::model::*;
use std::{
    path::PathBuf,
    sync::{
        Arc,
        mpsc::{self, Receiver, Sender},
    },
    time::Duration,
};

#[derive(Clone)]
pub enum Query {
    Open(Vec<PathBuf>),
    Reopen(crate::recent::Recent),
    Worktree,
    History(usize),
    LogPage(usize),
    BackPage,
    Pin,
    Select(usize),
    File(usize),
    Refresh,
}
pub struct Loaded {
    pub session: Arc<Session>,
    pub doc: Doc,
    pub file: Option<usize>,
}
pub struct Task {
    pub seq: u64,
    pub query: Query,
    pub current: Arc<Session>,
    pub old_file: Option<usize>,
    pub fold: bool,
}
impl Task {
    pub fn load(self) -> Res<Loaded> {
        let s = self.current;
        // A repository starts on its overview. Only a file request or a refresh
        // of an open file can choose an index in the project's change list.
        let reopening = matches!(self.query, Query::Reopen(_));
        let mut index = None;
        let next = match self.query {
            Query::Open(p) => Arc::new(Session::new(&p)?),
            Query::Reopen(r) => {
                let (s, file) = r.reopen()?;
                index = file;
                Arc::new(s)
            }
            Query::Worktree => Arc::new(Session::new(&s.paths())?),
            Query::BackPage => {
                let page = s.log_page(s.page.saturating_sub(1))?;
                Arc::new(page.commit(page.log.len() - 1)?)
            }
            Query::History(p) => Arc::new(s.history(p, None)?),
            Query::LogPage(p) => Arc::new(s.log_page(p)?),
            Query::Pin => {
                let i = s.chosen.ok_or("请先选择提交")?;
                let mut view = (*s).clone();
                view.base = if s.base.is_some() {
                    None
                } else {
                    Some(s.log[i].id.clone())
                };
                Arc::new(view.commit(i)?)
            }
            Query::Select(i) => Arc::new(s.commit(i)?),
            Query::File(i) => {
                index = Some(i);
                s
            }
            Query::Refresh => {
                let mut fresh = Session::new(&s.paths())?;
                if let Some(c) = s.selected() {
                    fresh.base = s.base.clone();
                    fresh = fresh.history(s.page, Some(&c.id))?
                }
                if let Some(old) = self.old_file.and_then(|i| s.files.get(i)) {
                    index = fresh.files.iter().position(|f| f.name == old.name);
                }
                Arc::new(fresh)
            }
        };
        if matches!(next.source, Source::Pair(..)) {
            index = Some(0);
        }
        let doc = index.map_or_else(Doc::default, |i| Doc::load(&next, i, self.fold));
        if reopening && index.is_some() && doc.label[0].is_empty() {
            return Err(doc.message);
        }
        Ok(Loaded {
            session: next,
            doc,
            file: index,
        })
    }
}
pub struct Loader {
    tx: Sender<Task>,
    rx: Receiver<(u64, Res<Loaded>)>,
    pub seq: u64,
    pub pending: Option<Query>,
}
impl Loader {
    pub fn new() -> Self {
        let (tx, requests) = mpsc::channel::<Task>();
        let (output, rx) = mpsc::channel();
        std::thread::spawn(move || {
            while let Ok(mut job) = requests.recv() {
                // Coalesce repeated navigation. Jobs already running can finish but cannot
                // overwrite the user's most recent selection.
                while let Ok(newer) = requests.recv_timeout(Duration::from_millis(9)) {
                    job = newer
                }
                if output.send((job.seq, job.load())).is_err() {
                    break;
                }
            }
        });
        Self {
            tx,
            rx,
            seq: 0,
            pending: None,
        }
    }
    pub fn queue(
        &mut self,
        query: Query,
        session: Arc<Session>,
        old_file: Option<usize>,
        fold: bool,
    ) {
        self.seq += 1;
        self.pending = Some(query.clone());
        if self
            .tx
            .send(Task {
                seq: self.seq,
                query,
                current: session,
                old_file,
                fold,
            })
            .is_err()
        {
            self.pending = None
        }
    }
    pub fn poll(&mut self) -> Option<Res<Loaded>> {
        while let Ok((seq, result)) = self.rx.try_recv() {
            if seq == self.seq {
                self.pending = None;
                return Some(result);
            }
        }
        None
    }
    pub fn cancel(&mut self) {
        self.seq += 1;
        self.pending = None
    }
}
