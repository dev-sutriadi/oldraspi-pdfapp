//! One background thread runs `mutool`, so that the window keeps answering while a slow
//! page is drawn. The window hands over one job at a time and so decides what is urgent.

use crate::engine::{self, Bitmap, Error, Line, PageSize};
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

pub enum Job {
    Open(Source),
    Render(Source, Key),
    Text(Source, usize, usize),
}

pub enum Done {
    Open(Source, Result<Vec<PageSize>, Error>),
    Render(Source, Key, Result<Bitmap, Error>),
    Text(Source, usize, usize, Result<Vec<Vec<Line>>, Error>),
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
