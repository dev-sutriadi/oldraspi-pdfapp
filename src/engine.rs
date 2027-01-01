//! MuPDF's `mutool` does the PDF work. This module runs it and reads what it prints.
//! Knows nothing about X11.

use std::{
    io::ErrorKind,
    path::Path,
    process::{Command, Stdio},
};

#[derive(Debug, PartialEq)]
pub enum Error {
    /// The document is encrypted and the password given does not open it.
    Password,
    /// `mutool` is not installed.
    Missing,
    /// The work was called off because something else became more urgent.
    Interrupted,
    /// The page has so much on it that it should be drawn in small parts.
    Heavy,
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
