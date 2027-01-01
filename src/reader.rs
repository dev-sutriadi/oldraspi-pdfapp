//! The running `mutool` that keeps the document open and draws its pages, with the script in
//! `serve.js`. Knows nothing about X11.

use crate::{
    edit,
    engine::{self, Bitmap, Error, PageSize},
    view,
    worker::{Key, Source},
};
use std::{
    fs,
    io::{self, BufRead, BufReader, Write},
    os::unix::fs::DirBuilderExt,
    path::PathBuf,
    process::{Child, ChildStdin, ChildStdout, Stdio},
    sync::{Arc, Mutex},
};

const SCRIPT: &str = include_str!("serve.js");
/// MuPDF keeps decoded pictures and fonts for later, up to 256 MB. That is more than a Pi 1
/// has, so they are dropped when the process has grown to this many pages of 4 KB.
const MEMORY: usize = 64 * 256;

/// The process, shared with the window so that it can call off work.
pub type Running = Arc<Mutex<Option<Child>>>;

struct Pipes {
    input: ChildStdin,
    output: BufReader<ChildStdout>,
}

pub struct Reader {
    /// Private folder for the script.
    dir: PathBuf,
    running: Running,
    pipes: Option<Pipes>,
    /// The document that is open.
    open: Option<Source>,
}

fn number(out: &mut Vec<u8>, name: &str, value: impl std::fmt::Display) {
    let _ = write!(out, ",\"{name}\":{value}");
}

impl Reader {
    pub fn new(dir: PathBuf) -> Self {
        Reader { dir, running: Arc::default(), pipes: None, open: None }
    }

    pub fn running(&self) -> Running {
        self.running.clone()
    }

    fn start(&mut self) -> Result<(), Error> {
        if self.pipes.is_some() {
            return Ok(());
        }
        let failed = |e: io::Error| Error::Failed(e.to_string());
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir).map_err(failed)?;
        let script = self.dir.join("serve.js");
        fs::write(&script, SCRIPT).map_err(failed)?;
        let mut command = engine::mutool("run", "");
        // Nobody reads the complaints about broken documents, so they must not pile up.
        command.arg(&script).stdin(Stdio::piped()).stderr(Stdio::null());
        let mut child = command.spawn().map_err(|e| match e.kind() {
            io::ErrorKind::NotFound => Error::Missing,
            _ => failed(e),
        })?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err(Error::Failed("no pipes".into()));
        };
        self.pipes = Some(Pipes { input, output: BufReader::with_capacity(1 << 16, output) });
        *self.running.lock().unwrap_or_else(|e| e.into_inner()) = Some(child);
        Ok(())
    }

    /// Notices that the window has ended the process.
    fn look(&mut self) {
        if self.running.lock().unwrap_or_else(|e| e.into_inner()).is_none() {
            self.stop();
        }
    }

    fn stop(&mut self) {
        self.pipes = None;
        self.open = None;
        if let Some(mut child) = self.running.lock().unwrap_or_else(|e| e.into_inner()).take() {
            let _ = child.kill();
            let _ = child.wait();
        }
    }

    /// Sends a request and reads the answer with `take`. A process that has gone is cleared away.
    fn ask<T>(&mut self, request: &[u8], take: impl FnOnce(&str, &mut BufReader<ChildStdout>) -> io::Result<T>) -> Result<T, Error> {
        self.start()?;
        let Some(pipes) = &mut self.pipes else { return Err(Error::Interrupted) };
        let result = (|| {
            pipes.input.write_all(request)?;
            pipes.input.write_all(b"\n")?;
            pipes.input.flush()?;
            let mut line = String::new();
            // The blanks of the answer before come first.
            while line.trim().is_empty() {
                line.clear();
                if pipes.output.read_line(&mut line)? == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
            }
            let line = line.trim();
            match line.strip_prefix("error ") {
                Some(why) => Ok(Err(why.to_string())),
                None => take(line, &mut pipes.output).map(Ok),
            }
        })();
        match result {
            Ok(Ok(answer)) => Ok(answer),
            Ok(Err(why)) if why.contains("cannot authenticate password") => Err(Error::Password),
            Ok(Err(why)) => Err(Error::Failed(why)),
            Err(error) => {
                // Gone: called off by the window, which then took the process, or by itself.
                let called_off = self.running.lock().unwrap_or_else(|e| e.into_inner()).is_none();
                self.stop();
                Err(if called_off { Error::Interrupted } else { Error::Failed(format!("mutool: {error}")) })
            }
        }
    }

    /// Opens the document and tells the size of every page.
    pub fn open(&mut self, source: &Source) -> Result<Vec<PageSize>, Error> {
        self.look();
        let mut request = String::from("{\"open\":");
        edit::string(&mut request, edit::path_text(&source.path)?);
        request.push_str(",\"password\":");
        edit::string(&mut request, &source.password);
        request.push('}');
        self.open = None;
        let sizes = self.ask(request.as_bytes(), |line, output| {
            let count = line.strip_prefix("sizes ").and_then(|n| n.parse::<usize>().ok()).unwrap_or(0);
            let mut sizes = Vec::new();
            let mut row = String::new();
            for _ in 0..count {
                row.clear();
                if output.read_line(&mut row)? == 0 {
                    return Err(io::ErrorKind::UnexpectedEof.into());
                }
                sizes.push(page_size(&row));
            }
            Ok(sizes)
        })?;
        if sizes.is_empty() {
            return Err(Error::Failed("no pages".into()));
        }
        self.open = Some(source.clone());
        Ok(sizes)
    }

    /// Draws a part of a page that is `size` pixels large as a whole. Fails with `Heavy` if the
    /// page should be asked for in smaller parts.
    pub fn render(&mut self, source: &Source, key: Key, size: (i32, i32)) -> Result<Bitmap, Error> {
        self.look();
        if self.open.as_ref() != Some(source) {
            self.open(source)?;
        }
        let (rows, parts) = (view::rows(size.1, key.part, key.heavy), view::parts(size.1, key.heavy));
        let mut request = Vec::new();
        let _ = write!(request, "{{\"page\":{}", key.page);
        number(&mut request, "scale", key.dpi as f32 / 72_000.0);
        number(&mut request, "rotate", key.rotate);
        number(&mut request, "w", size.0);
        number(&mut request, "y0", rows.0);
        number(&mut request, "y1", rows.1);
        number(&mut request, "h", size.1);
        number(&mut request, "part", key.part);
        number(&mut request, "parts", parts);
        number(&mut request, "step", if key.heavy { view::STRIP } else { 0 });
        number(&mut request, "trim", self.large());
        request.push(b'}');
        let bitmap = self.ask(&request, |line, output| match line {
            "heavy" => Ok(None),
            _ => read_ppm(output).map(Some),
        })?;
        bitmap.ok_or(Error::Heavy)
    }

    fn large(&self) -> bool {
        let running = self.running.lock().unwrap_or_else(|e| e.into_inner());
        let Some(child) = &*running else { return false };
        fs::read_to_string(format!("/proc/{}/statm", child.id()))
            .ok()
            .and_then(|s| s.split_whitespace().nth(1)?.parse::<usize>().ok())
            .is_some_and(|pages| pages > MEMORY)
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        self.stop();
    }
}

/// Size of a page as shown, from a row of `serve.js`: media box, crop box, rotation, unit.
fn page_size(row: &str) -> PageSize {
    let v: Vec<Option<f32>> = row.split_whitespace().map(|v| v.parse().ok().filter(|v: &f32| v.is_finite())).collect();
    let pdf_box = |at: usize| {
        let side = |i: usize| v.get(at + i).copied().flatten();
        let (l, b, r, t) = (side(0)?, side(1)?, side(2)?, side(3)?);
        Some([l.min(r), b.min(t), l.max(r), b.max(t)])
    };
    // MuPDF falls back to US Letter for a missing or empty box.
    let media = pdf_box(0).unwrap_or([0.0, 0.0, 612.0, 792.0]);
    let c = pdf_box(4).unwrap_or(media);
    let mut w = c[2].min(media[2]) - c[0].max(media[0]);
    let mut h = c[3].min(media[3]) - c[1].max(media[1]);
    if w < 1.0 || h < 1.0 {
        (w, h) = (612.0, 792.0);
    }
    if (v.get(8).copied().flatten().unwrap_or(0.0) as i32).rem_euclid(180) == 90 {
        (w, h) = (h, w);
    }
    let unit = v.get(9).copied().flatten().filter(|u| *u > 0.0).unwrap_or(1.0);
    PageSize { w: w * unit, h: h * unit }
}

fn read_ppm(input: &mut impl BufRead) -> io::Result<Bitmap> {
    let bad = || io::Error::new(io::ErrorKind::InvalidData, "bad image");
    let mut numbers = Vec::new();
    let mut line = String::new();
    // "P6", the size and the depth, each on a line of its own.
    while numbers.len() < 3 {
        line.clear();
        if input.read_line(&mut line)? == 0 {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
        if !line.starts_with(['P', '#']) {
            for word in line.split_whitespace() {
                numbers.push(word.parse::<usize>().map_err(|_| bad())?);
            }
        }
    }
    let [w, h, 255] = numbers[..] else { return Err(bad()) };
    let pixels = w.checked_mul(h).filter(|&n| n <= 1 << 26).ok_or_else(bad)?;
    let mut px = Vec::with_capacity(pixels);
    let mut row = vec![0; w * 3];
    for _ in 0..h {
        input.read_exact(&mut row)?;
        px.extend(row.chunks_exact(3).map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2])));
    }
    Ok(Bitmap { w, h, px })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_sizes_follow_crop_box_rotation_and_unit() {
        let size = |row| {
            let s = page_size(row);
            (s.w, s.h)
        };
        assert_eq!(size("0 0 600 400 - - - - 90 1\n"), (400.0, 600.0));
        assert_eq!(size("0 0 400 600 50 50 350 550 0 1"), (300.0, 500.0));
        assert_eq!(size("0 0 100 200 - - - - -90 2"), (400.0, 200.0));
        assert_eq!(size("- - - - - - - - 0 1"), (612.0, 792.0));
        assert_eq!(size(""), (612.0, 792.0));
    }

    #[test]
    fn reads_ppm() {
        let bitmap = read_ppm(&mut &b"P6\n# c\n2 1\n255\n\x01\x02\x03\x0a\x20\xffrest"[..]).unwrap();
        assert_eq!((bitmap.w, bitmap.h, bitmap.px), (2, 1, vec![0x010203, 0x0a20ff]));
        assert!(read_ppm(&mut &b"P6\n2 2\n255\n\x00"[..]).is_err());
        assert!(read_ppm(&mut &b""[..]).is_err());
    }
}
