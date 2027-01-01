//! One background thread runs `mutool`, so that the window keeps answering while a slow
//! page is drawn. The window hands over one job at a time and so decides what is urgent.

use crate::{
    edit,
    engine::{self, Bitmap, Error, Line, PageSize},
    history::Version,
    reader::{Reader, Running},
};
use std::{
    io::{Read, Write},
    os::unix::net::UnixStream,
    path::PathBuf,
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

/// Processor time goes to the window and the rest of the desktop first.
const NICE: i32 = 10;
/// A page no longer wanted may take this long before its drawing is called off.
const PATIENCE: Duration = Duration::from_millis(700);

/// What a bitmap was drawn from: a page, or a part of a large one. Dots per inch in thousandths.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub struct Key {
    pub page: usize,
    pub part: usize,
    /// The page takes long and has smaller parts.
    pub heavy: bool,
    pub dpi: u32,
    pub rotate: u16,
}

/// Bitmap to draw: `size` is that of the whole page in pixels.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Piece {
    pub key: Key,
    pub size: (i32, i32),
}

#[derive(Clone, PartialEq)]
pub struct Source {
    pub path: PathBuf,
    pub password: String,
}

/// Why the document moves to another version.
#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Change {
    /// Something was changed; this page is to be shown.
    Edit(usize),
    /// Annotations were added, or those of a page removed: the pages stay where they are.
    Marks,
    Clear(usize),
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
    Render(Source, Piece),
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

fn source(version: &Version) -> Source {
    Source { path: version.path.clone(), password: version.password.clone() }
}

pub struct Worker {
    jobs: mpsc::Sender<Job>,
    done: mpsc::Receiver<Done>,
    pub busy: bool,
    /// Something can be read here when work has finished.
    pub bell: UnixStream,
    running: Running,
    /// The page being drawn, and since when.
    drawing: Option<(Key, Instant)>,
}

impl Worker {
    /// `scratch` is a private folder for the script that draws.
    pub fn start(scratch: PathBuf) -> std::io::Result<Self> {
        let (bell, mut ring) = UnixStream::pair()?;
        bell.set_nonblocking(true)?;
        ring.set_nonblocking(true)?;
        let mut reader = Reader::new(scratch);
        let running = reader.running();
        let (jobs, inbox) = mpsc::channel::<Job>();
        let (outbox, done) = mpsc::channel();
        thread::spawn(move || {
            // Linux keeps this per thread; the programs started here inherit it.
            let _ = rustix::process::nice(NICE);
            for job in inbox {
                let result = match job {
                    Job::Open(s) => {
                        let sizes = reader.open(&s);
                        Done::Open(s, sizes)
                    }
                    Job::Render(s, Piece { key, size }) => {
                        let bitmap = reader.render(&s, key, size);
                        Done::Render(s, key, bitmap)
                    }
                    Job::Text(s, first, count) => {
                        let text = engine::text(&s.path, &s.password, first, count);
                        Done::Text(s, first, count, text)
                    }
                    Job::Edit(e) => {
                        let sizes = edit::apply(&e.scratch, &e.from.path, &e.from.password, &e.to.path, &e.op, &e.save)
                            .and_then(|()| reader.open(&source(&e.to)));
                        let change = match e.op {
                            edit::Op::Annotate(_) => Change::Marks,
                            edit::Op::Clear { page } => Change::Clear(page),
                            edit::Op::Blank { at } => Change::Edit(at),
                            _ => Change::Edit(usize::MAX),
                        };
                        Done::Version(change, e.to, sizes)
                    }
                    Job::Revisit(change, version) => {
                        let sizes = reader.open(&source(&version));
                        Done::Version(change, version, sizes)
                    }
                    Job::Task(report, task) => Done::Task(report, task()),
                };
                if outbox.send(result).is_err() {
                    break;
                }
                let _ = ring.write(&[1]);
            }
        });
        Ok(Worker { jobs, done, busy: false, bell, running, drawing: None })
    }

    pub fn send(&mut self, job: Job) {
        self.drawing = match &job {
            Job::Render(_, piece) => Some((piece.key, Instant::now())),
            _ => None,
        };
        self.busy = self.jobs.send(job).is_ok();
    }

    /// Ends the drawing at hand if `wanted` says that nobody waits for it and it takes long.
    /// Returns when to ask again.
    pub fn call_off(&mut self, wanted: impl FnOnce(Key) -> bool) -> Option<Instant> {
        let (key, since) = self.drawing?;
        if wanted(key) {
            return None;
        }
        if since.elapsed() < PATIENCE {
            return Some(since + PATIENCE);
        }
        self.drawing = None;
        if let Some(mut child) = self.running.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
        None
    }

    pub fn finished(&mut self) -> Option<Done> {
        let _ = self.bell.read(&mut [0; 16]);
        let done = self.done.try_recv().ok()?;
        self.busy = false;
        self.drawing = None;
        Some(done)
    }
}
