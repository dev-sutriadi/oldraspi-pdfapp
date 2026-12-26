//! MuPDF's `mutool` does the PDF work. This module runs it and reads what it prints.
//! Knows nothing about X11.

use std::{
    ffi::OsStr,
    io::{ErrorKind, Read},
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The document is encrypted and the password given does not open it.
    Password,
    /// `mutool` is not installed.
    Missing,
    Failed(String),
}

/// Size of a page in points, as shown: cropped, with the page's own rotation applied.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct PageSize {
    pub w: f32,
    pub h: f32,
}

#[derive(Clone)]
pub struct Bitmap {
    pub w: usize,
    pub h: usize,
    pub px: Vec<u32>,
}

/// A line of text with the box of every character, in points from the page's top left.
#[derive(Debug, Default)]
pub struct Line {
    pub chars: Vec<(char, [f32; 4])>,
}

pub(crate) fn mutool(action: &str, password: &str) -> Command {
    let mut command = Command::new(std::env::var_os("RPDF_MUTOOL").unwrap_or_else(|| "mutool".into()));
    command.arg(action);
    if !password.is_empty() {
        command.args(["-p", password]);
    }
    command.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped());
    command
}

/// Runs the command and returns what it printed. Broken documents often make MuPDF
/// complain and still deliver, so only a failing exit status counts as an error.
pub(crate) fn run(mut command: Command) -> Result<Vec<u8>, Error> {
    let output = command.output().map_err(|e| match e.kind() {
        ErrorKind::NotFound => Error::Missing,
        _ => Error::Failed(e.to_string()),
    })?;
    if output.status.success() {
        return Ok(output.stdout);
    }
    let message = String::from_utf8_lossy(&output.stderr);
    if message.contains("cannot authenticate password") {
        return Err(Error::Password);
    }
    Err(Error::Failed(reason(&message).map_or_else(|| output.status.to_string(), str::to_string)))
}

/// The line of MuPDF's complaint that says what went wrong: a failing script is followed by
/// the places it was at.
fn reason(message: &str) -> Option<&str> {
    let line = message.lines().rev().map(str::trim).find(|l| !l.is_empty() && !l.starts_with("at "))?;
    Some(line.strip_prefix("Error: ").unwrap_or(line))
}

pub fn page_sizes(path: &Path, password: &str) -> Result<Vec<PageSize>, Error> {
    let mut command = mutool("pages", password);
    command.arg(path).arg("1-N");
    let sizes = parse_pages(&String::from_utf8_lossy(&run(command)?));
    if sizes.is_empty() {
        return Err(Error::Failed("no pages".into()));
    }
    Ok(sizes)
}

/// Value of an XML attribute inside one tag.
fn attribute<'a>(tag: &'a str, name: &str) -> Option<&'a str> {
    let mut rest = tag;
    loop {
        let at = rest.find(name)?;
        let before = rest[..at].chars().next_back();
        rest = &rest[at + name.len()..];
        if before.is_some_and(char::is_whitespace) {
            if let Some(value) = rest.strip_prefix("=\"") {
                return value.split('"').next();
            }
        }
    }
}

/// Left, bottom, right, top of a `MediaBox` or `CropBox` tag.
fn pdf_box(tag: &str) -> Option<[f32; 4]> {
    let v = |name| attribute(tag, name)?.parse::<f32>().ok().filter(|v| v.is_finite());
    let (l, b, r, t) = (v("l")?, v("b")?, v("r")?, v("t")?);
    Some([l.min(r), b.min(t), l.max(r), b.max(t)])
}

fn parse_pages(text: &str) -> Vec<PageSize> {
    let mut sizes = Vec::new();
    for page in text.split("<page ").skip(1) {
        let (mut media, mut crop, mut rotate) = (None, None, 0);
        for tag in page.split('<') {
            if tag.starts_with("MediaBox ") {
                media = pdf_box(tag);
            } else if tag.starts_with("CropBox ") {
                crop = pdf_box(tag);
            } else if tag.starts_with("Rotate ") {
                rotate = attribute(tag, "v").and_then(|v| v.parse::<i32>().ok()).unwrap_or(0);
            }
        }
        // MuPDF falls back to US Letter for a missing or empty box.
        let media = media.unwrap_or([0.0, 0.0, 612.0, 792.0]);
        let c = crop.unwrap_or(media);
        let mut w = c[2].min(media[2]) - c[0].max(media[0]);
        let mut h = c[3].min(media[3]) - c[1].max(media[1]);
        if w < 1.0 || h < 1.0 {
            (w, h) = (612.0, 792.0);
        }
        if rotate.rem_euclid(180) == 90 {
            (w, h) = (h, w);
        }
        sizes.push(PageSize { w, h });
    }
    sizes
}

/// Draws one page (counted from 0) at `dpi`, turned clockwise by `rotate` degrees.
pub fn render(path: &Path, password: &str, page: usize, dpi: f32, rotate: u16) -> Result<Bitmap, Error> {
    let mut command = mutool("draw", password);
    command.args(["-q", "-F", "ppm", "-c", "rgb", "-o", "-"]);
    command.args(["-r", &format!("{dpi:.3}"), "-R", &rotate.to_string()]);
    command.arg(path).arg(OsStr::new(&(page + 1).to_string()));
    parse_ppm(run(command)?.as_slice()).ok_or_else(|| Error::Failed("bad image from mutool".into()))
}

fn parse_ppm(mut input: &[u8]) -> Option<Bitmap> {
    let mut word = || {
        let mut out = String::new();
        let mut byte = [0];
        let mut comment = false;
        while input.read(&mut byte).ok()? == 1 {
            match byte[0] {
                b'\n' if comment => comment = false,
                _ if comment => {}
                b'#' => comment = true,
                c if c.is_ascii_whitespace() && !out.is_empty() => return Some(out),
                c if c.is_ascii_whitespace() => {}
                c => out.push(c as char),
            }
        }
        None
    };
    if word()? != "P6" {
        return None;
    }
    let w: usize = word()?.parse().ok()?;
    let h: usize = word()?.parse().ok()?;
    if word()? != "255" {
        return None;
    }
    let data = input.get(..w.checked_mul(h)?.checked_mul(3)?)?;
    let px = data
        .chunks_exact(3)
        .map(|p| u32::from(p[0]) << 16 | u32::from(p[1]) << 8 | u32::from(p[2]))
        .collect();
    Some(Bitmap { w, h, px })
}

/// Text of the pages `first..first + count` (counted from 0), one list of lines per page.
pub fn text(path: &Path, password: &str, first: usize, count: usize) -> Result<Vec<Vec<Line>>, Error> {
    let mut command = mutool("draw", password);
    command.args(["-q", "-F", "stext", "-o", "-"]);
    command.arg(path).arg(format!("{}-{}", first + 1, first + count));
    Ok(parse_stext(&String::from_utf8_lossy(&run(command)?)))
}

fn unescape(text: &str) -> Option<char> {
    let Some(entity) = text.strip_prefix('&') else { return text.chars().next() };
    match entity.strip_suffix(';')? {
        "amp" => Some('&'),
        "lt" => Some('<'),
        "gt" => Some('>'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        number => {
            let number = number.strip_prefix('#')?;
            let code = match number.strip_prefix('x') {
                Some(hex) => u32::from_str_radix(hex, 16).ok()?,
                None => number.parse().ok()?,
            };
            char::from_u32(code)
        }
    }
}

fn parse_stext(xml: &str) -> Vec<Vec<Line>> {
    let mut pages: Vec<Vec<Line>> = Vec::new();
    for row in xml.lines() {
        let row = row.trim_start();
        if row.starts_with("<page ") {
            pages.push(Vec::new());
        } else if row.starts_with("<line ") {
            if let Some(page) = pages.last_mut() {
                page.push(Line::default());
            }
        } else if row.starts_with("<char ") {
            let Some(line) = pages.last_mut().and_then(|p| p.last_mut()) else { continue };
            let (Some(quad), Some(c)) = (attribute(row, "quad"), attribute(row, "c").and_then(unescape)) else {
                continue;
            };
            let v: Vec<f32> = quad.split_whitespace().filter_map(|v| v.parse().ok()).collect();
            if v.len() != 8 {
                continue;
            }
            let span = |a: usize| {
                let values = [v[a], v[a + 2], v[a + 4], v[a + 6]];
                (values.into_iter().fold(f32::MAX, f32::min), values.into_iter().fold(f32::MIN, f32::max))
            };
            let ((x0, x1), (y0, y1)) = (span(0), span(1));
            line.chars.push((c, [x0, y0, x1, y1]));
        }
    }
    pages
}

/// Boxes of every occurrence of `query` (ignoring case) in the lines of one page.
pub fn find(lines: &[Line], query: &str) -> Vec<[f32; 4]> {
    let lower = |c: char| c.to_lowercase().next().unwrap_or(c);
    let query: Vec<char> = query.chars().map(lower).collect();
    let mut found = Vec::new();
    if query.is_empty() {
        return found;
    }
    for line in lines {
        let text: Vec<char> = line.chars.iter().map(|c| lower(c.0)).collect();
        let mut at = 0;
        while at + query.len() <= text.len() {
            if text[at..at + query.len()] != query[..] {
                at += 1;
                continue;
            }
            let boxes = line.chars[at..at + query.len()].iter().map(|c| c.1);
            found.extend(boxes.reduce(|a, b| [a[0].min(b[0]), a[1].min(b[1]), a[2].max(b[2]), a[3].max(b[3])]));
            at += query.len();
        }
    }
    found
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn script_errors_give_their_message() {
        assert_eq!(reason("Error: needs-password\n\tat [string]:135\n"), Some("needs-password"));
        assert_eq!(reason("warning: x\nargument error: bad\n"), Some("argument error: bad"));
    }

    #[test]
    fn page_sizes_follow_crop_box_and_rotation() {
        let text = "a.pdf:\n<page pagenum=\"1\">\n<MediaBox l=\"0\" b=\"0\" r=\"600\" t=\"400\" />\n\
            <Rotate v=\"90\" />\n</page>\n<page pagenum=\"2\">\n<MediaBox l=\"0\" b=\"0\" r=\"400\" t=\"600\" />\n\
            <CropBox l=\"50\" b=\"50\" r=\"350\" t=\"550\" />\n<Rotate v=\"0\" />\n</page>\n\
            <page pagenum=\"3\">\n</page>\n";
        let sizes: Vec<_> = parse_pages(text).iter().map(|s| (s.w, s.h)).collect();
        assert_eq!(sizes, [(400.0, 600.0), (300.0, 500.0), (612.0, 792.0)]);
    }

    #[test]
    fn reads_ppm() {
        let bitmap = parse_ppm(b"P6\n# c\n2 1\n255\n\x01\x02\x03\x0a\x20\xff").unwrap();
        assert_eq!((bitmap.w, bitmap.h, bitmap.px), (2, 1, vec![0x010203, 0x0a20ff]));
        assert!(parse_ppm(b"P6\n2 2\n255\n\x00").is_none());
        assert!(parse_ppm(b"").is_none());
    }

    #[test]
    fn finds_text_ignoring_case() {
        let row = |c: &str, x: u32| {
            format!("<char c=\"{c}\" quad=\"{x} 0 {0} 0 {x} 9 {0} 9\" x=\"{x}\" />\n", x + 5)
        };
        let mut xml = String::from("<document>\n<page id=\"page1\">\n<line bbox=\"0 0 1 1\">\n");
        for (i, c) in ["A", "&amp;", "b", "a", "&#x26;", "B"].iter().enumerate() {
            xml += &row(c, i as u32 * 10);
        }
        xml += "</line>\n</page>\n<page id=\"page2\">\n</page>\n</document>\n";
        let pages = parse_stext(&xml);
        assert_eq!(pages.len(), 2);
        assert_eq!(find(&pages[0], "a&B"), [[0.0, 0.0, 25.0, 9.0], [30.0, 0.0, 55.0, 9.0]]);
        assert!(find(&pages[0], "").is_empty());
        assert!(find(&pages[1], "a").is_empty());
    }
}
