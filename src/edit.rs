//! Changes to a document, made by `mutool run` with the script in `edit.js`, and exports.
//! Knows nothing about X11.

use crate::engine::{self, Error};
use std::{
    fmt::Write as _,
    fs,
    io::Write as _,
    os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
};

const SCRIPT: &str = include_str!("edit.js");

/// Something added on top of a page. Rectangles and points are in points from the page's
/// top left, as the page is shown.
#[derive(Clone, Debug, PartialEq)]
pub struct Annotation {
    pub kind: Kind,
    pub rect: [f32; 4],
    /// The ends of a line, or the stroke of the pen.
    pub points: Vec<[f32; 2]>,
    /// Text of a text box or a note.
    pub text: String,
    /// Picture file of an image.
    pub path: PathBuf,
    pub size: f32,
    pub color: [f32; 3],
    /// Drawing of a text box that MuPDF cannot write itself; empty otherwise.
    pub art: String,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Text,
    Note,
    Image,
    Highlight,
    Underline,
    StrikeOut,
    Ink,
    Line,
    Arrow,
    Box,
    Ellipse,
    /// An opaque white patch. What is under it stays in the file.
    Cover,
}

impl Kind {
    fn name(self) -> &'static str {
        match self {
            Kind::Text => "text",
            Kind::Note => "note",
            Kind::Image => "image",
            Kind::Highlight => "highlight",
            Kind::Underline => "underline",
            Kind::StrikeOut => "strikeout",
            Kind::Ink => "ink",
            Kind::Line => "line",
            Kind::Arrow => "arrow",
            Kind::Box => "box",
            Kind::Ellipse => "ellipse",
            Kind::Cover => "cover",
        }
    }
}

/// One change. Pages are counted from 0.
#[derive(Clone, Debug, PartialEq)]
pub enum Op {
    Rotate { pages: Vec<usize>, degrees: u16 },
    /// Keeps these pages in this order.
    Arrange { pages: Vec<usize> },
    Blank { at: usize },
    Insert { at: usize, files: Vec<PathBuf> },
    /// Annotations, each with its page.
    Annotate(Vec<(usize, Annotation)>),
    Clear { page: usize },
    /// Only writes the document again, to change its password or to shrink it.
    Rewrite,
}

/// How the result is protected and packed.
#[derive(Clone, Debug, PartialEq)]
pub enum Save {
    /// As the input was.
    Keep,
    /// AES-256 with this password; an empty one removes the protection.
    Password(String),
    /// As the input was, with unused objects dropped and streams compressed.
    Small,
}

impl Save {
    fn options(&self) -> String {
        match self {
            Save::Keep => "encrypt=keep,garbage=compact".into(),
            Save::Password(p) if p.is_empty() => "encrypt=none,garbage=compact".into(),
            Save::Password(p) => format!("garbage=compact,encrypt=aes-256,user-password={p},owner-password={p}"),
            Save::Small => "encrypt=keep,garbage=deduplicate,compress,compress-images,compress-fonts".into(),
        }
    }
}

/// MuPDF reads its save options as a comma separated list, and AES-256 takes 127 bytes.
pub fn password_allowed(password: &str) -> bool {
    password.len() <= 127 && !password.chars().any(|c| c == ',' || c.is_control())
}

/// Pages named by a list such as "1-3, 5, 8-", counted from 0, in the order written.
pub fn parse_pages(text: &str, count: usize) -> Option<Vec<usize>> {
    let mut pages = Vec::new();
    for part in text.split(',').map(str::trim).filter(|p| !p.is_empty()) {
        let number = |s: &str| s.trim().parse::<usize>().ok().filter(|n| (1..=count).contains(n));
        match part.split_once('-') {
            Some((first, last)) => {
                let first = number(first)?;
                let last = if last.trim().is_empty() { count } else { number(last)? };
                if last < first {
                    return None;
                }
                pages.extend(first - 1..last);
            }
            None => pages.push(number(part)? - 1),
        }
        if pages.len() > 100_000 {
            return None;
        }
    }
    (!pages.is_empty()).then_some(pages)
}

pub(crate) fn string(out: &mut String, text: &str) {
    out.push('"');
    for c in text.chars() {
        match c {
            '"' | '\\' => {
                out.push('\\');
                out.push(c);
            }
            c if c < ' ' => {
                let _ = write!(out, "\\u{:04x}", u32::from(c));
            }
            c => out.push(c),
        }
    }
    out.push('"');
}

fn numbers<T: std::fmt::Display>(values: impl IntoIterator<Item = T>) -> String {
    let list: Vec<String> = values.into_iter().map(|v| v.to_string()).collect();
    format!("[{}]", list.join(","))
}

pub(crate) fn path_text(path: &Path) -> Result<&str, Error> {
    path.to_str().ok_or_else(|| Error::Failed(format!("name is not UTF-8: {}", path.display())))
}

/// The job file that `edit.js` reads.
fn job(input: &Path, password: &str, output: &Path, op: &Op, save: &Save) -> Result<String, Error> {
    let mut out = String::from("{\"input\":");
    string(&mut out, path_text(input)?);
    out.push_str(",\"password\":");
    string(&mut out, password);
    out.push_str(",\"output\":");
    string(&mut out, path_text(output)?);
    out.push_str(",\"save\":");
    string(&mut out, &save.options());
    match op {
        Op::Rotate { pages, degrees } => {
            let _ = write!(out, ",\"op\":\"rotate\",\"degrees\":{degrees},\"pages\":{}", numbers(pages));
        }
        Op::Arrange { pages } => {
            let _ = write!(out, ",\"op\":\"arrange\",\"pages\":{}", numbers(pages));
        }
        Op::Blank { at } => {
            let _ = write!(out, ",\"op\":\"blank\",\"at\":{at}");
        }
        Op::Insert { at, files } => {
            let _ = write!(out, ",\"op\":\"insert\",\"at\":{at},\"files\":[");
            for (i, file) in files.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                string(&mut out, path_text(file)?);
            }
            out.push(']');
        }
        Op::Annotate(items) => {
            out.push_str(",\"op\":\"annotate\",\"items\":[");
            for (i, (page, a)) in items.iter().enumerate() {
                let points: Vec<String> = a.points.iter().map(numbers).collect();
                let _ = write!(out, "{}{{\"page\":{page},\"kind\":\"{}\",\
                    \"rect\":{},\"points\":[{}],\"size\":{},\"color\":{},\"text\":",
                    if i > 0 { "," } else { "" },
                    a.kind.name(), numbers(a.rect), points.join(","), a.size, numbers(a.color));
                string(&mut out, &a.text);
                out.push_str(",\"art\":");
                string(&mut out, &a.art);
                out.push_str(",\"path\":");
                string(&mut out, path_text(&a.path)?);
                out.push('}');
            }
            out.push(']');
        }
        Op::Clear { page } => {
            let _ = write!(out, ",\"op\":\"clear\",\"page\":{page}");
        }
        Op::Rewrite => out.push_str(",\"op\":\"rewrite\""),
    }
    out.push('}');
    Ok(out)
}

fn friendly(error: Error) -> Error {
    match error {
        Error::Failed(text) if text.contains("needs-password") => Error::Failed(
            crate::chrome::tr(
                "Berkas yang digabung berkata sandi.\nBuka dan hapus dulu kata sandinya.",
                "The file to add has a password.\nOpen it and remove the password first.",
            ).into(),
        ),
        other => other,
    }
}

/// Runs the script on a job. `scratch` is a private folder for the script and the job
/// file, which holds passwords and is removed again.
fn script(scratch: &Path, job: &str) -> Result<Vec<u8>, Error> {
    let failed = |e: std::io::Error| Error::Failed(e.to_string());
    fs::DirBuilder::new().recursive(true).mode(0o700).create(scratch).map_err(failed)?;
    let script = scratch.join("edit.js");
    let job_file = scratch.join("job.json");
    fs::write(&script, SCRIPT).map_err(failed)?;
    let _ = fs::remove_file(&job_file);
    fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&job_file)
        .and_then(|mut f| f.write_all(job.as_bytes()))
        .map_err(failed)?;
    let mut command = engine::mutool("run", "");
    command.arg(&script).arg(&job_file);
    let result = engine::run(command);
    let _ = fs::remove_file(&job_file);
    result.map_err(friendly)
}

/// Writes `output` as `input` with the change applied.
pub fn apply(scratch: &Path, input: &Path, password: &str, output: &Path, op: &Op, save: &Save) -> Result<(), Error> {
    let failed = |e: std::io::Error| Error::Failed(e.to_string());
    if !matches!(op, Op::Annotate(_)) {
        return script(scratch, &job(input, password, output, op, save)?).map(drop);
    }
    // Annotations are added to the end of a copy, which spares writing a large document
    // anew. A damaged one cannot be continued; the script then leaves a complete new file.
    fs::copy(input, output).map_err(failed)?;
    fs::set_permissions(output, fs::Permissions::from_mode(0o600)).map_err(failed)?;
    script(scratch, &job(output, password, output, op, save)?)?;
    let mut whole = output.as_os_str().to_owned();
    whole.push(".new");
    match fs::rename(whole, output) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(failed(e)),
        _ => Ok(()),
    }
}

/// What the notes and marks of a page say.
pub fn notes(scratch: &Path, input: &Path, password: &str, page: usize) -> Result<String, Error> {
    let mut text = String::from("{\"op\":\"notes\",\"input\":");
    string(&mut text, path_text(input)?);
    text.push_str(",\"password\":");
    string(&mut text, password);
    let _ = write!(text, ",\"page\":{page}}}");
    Ok(String::from_utf8_lossy(&script(scratch, &text)?).trim().to_string())
}

/// One page as a PNG picture.
pub fn export_image(input: &Path, password: &str, page: usize, dpi: u32, output: &Path) -> Result<(), Error> {
    let mut command = engine::mutool("draw", password);
    command.args(["-q", "-F", "png", "-r", &dpi.to_string(), "-o"]).arg(output);
    command.arg(input).arg((page + 1).to_string());
    engine::run(command).map(drop)
}

/// The text of the whole document.
pub fn export_text(input: &Path, password: &str, output: &Path) -> Result<(), Error> {
    let mut command = engine::mutool("draw", password);
    command.args(["-q", "-F", "txt", "-o"]).arg(output).arg(input);
    engine::run(command).map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn page_lists() {
        assert_eq!(parse_pages("1-3, 5,8-", 9), Some(vec![0, 1, 2, 4, 7, 8]));
        assert_eq!(parse_pages("3,1", 3), Some(vec![2, 0]));
        for bad in ["", "0", "4", "2-1", "a", "1-x", "-2"] {
            assert_eq!(parse_pages(bad, 3), None, "{bad}");
        }
    }

    #[test]
    fn job_escapes_text() {
        let op = Op::Annotate(vec![
            (1, Annotation {
                kind: Kind::Text, rect: [1.0, 2.0, 3.0, 4.0], points: vec![[5.0, 6.0]],
                text: "a\"b\\c\nd".into(), path: PathBuf::new(), size: 12.0, color: [0.0, 0.0, 1.0], art: String::new(),
            }),
        ]);
        let job = job(Path::new("/a \"b\".pdf"), "p\"w", Path::new("/o.pdf"), &op, &Save::Keep).unwrap();
        assert!(job.contains(r#""input":"/a \"b\".pdf""#), "{job}");
        assert!(job.contains(r#""password":"p\"w""#));
        assert!(job.contains(r#""text":"a\"b\\c\u000ad""#));
        assert!(job.contains(r#""rect":[1,2,3,4],"points":[[5,6]]"#), "{job}");
    }

    #[test]
    fn passwords_and_save_options() {
        assert!(password_allowed("a b=c"));
        assert!(!password_allowed("a,b"));
        assert!(!password_allowed(&"x".repeat(128)));
        assert!(Save::Password(String::new()).options().starts_with("encrypt=none"));
        assert!(Save::Password("x y".into()).options().contains("user-password=x y,"));
        assert!(Save::Small.options().contains("compress-images"));
    }
}
