//! One background thread runs `mutool`, so that the window keeps answering while a slow
//! page is drawn. The window hands over one job at a time and so decides what is urgent.

use crate::{
    edit,
    engine::{self, Bitmap, Error, Line, PageSize},
    history::Version,
};
use std::{path::PathBuf, sync::mpsc, thread};

/// What a page bitmap was drawn from. Dots per inch in thousandths.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub page: usize,
    pub dpi: u32,
    pub rotate: u16,
}

#[derive(Clone)]
pub struct Source {
    pub path: PathBuf,
    pub password: String,
}

/// Why the document moves to another version.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    /// Something was changed; this page is to be shown.
    Edit(usize),
    Undo,
    Redo,
}

/// A change to be made: run the script on `from`, giving `to`.
pub struct Edit {
    pub scratch: PathBuf,
    pub from: Version,
    pub to: Version,
    pub op: edit::Op,
    pub save: edit::Save,
}

/// Work that only reports how it went, with a text for the reader.
pub type Task = Box<dyn FnOnce() -> Result<String, Error> + Send>;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Report {
    /// The text is a sentence for the status bar.
    Status,
    /// The text is what the notes of a page say.
    Notes,
}

pub enum Job {
    Open(Source),
    Render(Source, Key),
    Text(Source, usize, usize),
    Edit(Box<Edit>),
    Revisit(Change, Version),
    Task(Report, Task),
}

pub enum Done {
    Open(Source, Result<Vec<PageSize>, Error>),
    Render(Source, Key, Result<Bitmap, Error>),
    Text(Source, usize, usize, Result<Vec<Vec<Line>>, Error>),
    Version(Change, Version, Result<Vec<PageSize>, Error>),
    Task(Report, Result<String, Error>),
}

pub struct Worker {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
    pub busy: bool,
}

impl Worker {
    pub fn start() -> Self {
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel();
        thread::spawn(move || {
            for job in inbox {
                let result = match job {
                    Job::Open(s) => {
                        let sizes = engine::page_sizes(&s.path, &s.password);
                        Done::Open(s, sizes)
                    }
                    Job::Render(s, key) => {
                        let dpi = key.dpi as f32 / 1000.0;
                        let bitmap = engine::render(&s.path, &s.password, key.page, dpi, key.rotate);
                        Done::Render(s, key, bitmap)
                    }
                    Job::Text(s, first, count) => {
                        let text = engine::text(&s.path, &s.password, first, count);
                        Done::Text(s, first, count, text)
                    }
                    Job::Edit(e) => {
                        let sizes = edit::apply(&e.scratch, &e.from.path, &e.from.password, &e.to.path, &e.op, &e.save)
                            .and_then(|()| engine::page_sizes(&e.to.path, &e.to.password));
                        let page = match e.op {
                            edit::Op::Annotate { page, .. } | edit::Op::Clear { page } => page,
                            edit::Op::Blank { at } => at,
                            _ => usize::MAX,
                        };
                        Done::Version(Change::Edit(page), e.to, sizes)
                    }
                    Job::Revisit(change, version) => {
                        let sizes = engine::page_sizes(&version.path, &version.password);
                        Done::Version(change, version, sizes)
                    }
                    Job::Task(report, task) => Done::Task(report, task()),
                };
                if outbox.send(result).is_err() {
                    break;
                }
            }
        });
        Worker { jobs, done, busy: false }
    }

    pub fn send(&mut self, job: Job) {
        self.busy = self.jobs.send(job).is_ok();
    }

    pub fn finished(&mut self) -> Option<Done> {
        let done = self.done.try_recv().ok()?;
        self.busy = false;
        Some(done)
    }
}
