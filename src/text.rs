//! Text boxes in Arabic and other scripts. MuPDF writes a text box with Helvetica, which only
//! has Latin letters, so such a box gets its own picture: the outlines of DejaVu Sans, with
//! Arabic joined and in reading order. The box keeps the text itself as its contents.

use ab_glyph::{Font, FontRef, OutlineCurve, Point};
use ruztpi_bidi::{is_mark, layout, Base};
use std::fmt::Write;

/// A text box ready to be put on a page.
pub struct Art {
    pub width: f32,
    pub height: f32,
    /// The text runs from right to left.
    pub right_to_left: bool,
    /// PDF drawing operators, with the origin at the bottom left of the box.
    pub ops: String,
}

/// Whether MuPDF's own font cannot write the text.
pub fn needed(text: &str) -> bool {
    text.chars().any(|c| c > '\u{ff}')
}

fn right_to_left(text: &str) -> bool {
    text.chars()
        .find(|c| c.is_alphabetic())
        .is_some_and(|c| matches!(c, '\u{590}'..='\u{8ff}' | '\u{fb1d}'..='\u{fdff}' | '\u{fe70}'..='\u{fefc}'))
}

fn width(font: &FontRef, text: &str, scale: f32) -> f32 {
    layout(text, Base::Auto)
        .iter()
        .filter(|c| !is_mark(c.ch))
        .map(|c| font.h_advance_unscaled(font.glyph_id(c.ch)) * scale)
        .sum()
}

/// Words put on lines no wider than `room`. A word wider than that keeps its own line.
fn lines(font: &FontRef, text: &str, scale: f32, room: f32) -> Vec<String> {
    let mut lines: Vec<String> = Vec::new();
    for word in text.split_whitespace() {
        match lines.last_mut() {
            Some(line) if width(font, &format!("{line} {word}"), scale) <= room => {
                line.push(' ');
                line.push_str(word);
            }
            _ => lines.push(word.into()),
        }
    }
    lines
}

/// Lays the text out at `size` points in the colour given, no wider than `room` if the words allow.
pub fn draw(font: &[u8], text: &str, size: f32, room: f32, color: [f32; 3]) -> Option<Art> {
    let font = FontRef::try_from_slice(font).ok()?;
    let scale = size / font.units_per_em()?;
    let lines = lines(&font, text, scale, room - 4.0);
    let widest = lines.iter().map(|l| width(&font, l, scale)).fold(0.0, f32::max);
    let (width_, height) = (widest + 4.0, lines.len() as f32 * size * 1.25 + 4.0);
    let right_to_left = right_to_left(text);
    let mut ops = format!("q {} {} {} rg\n", color[0], color[1], color[2]);
    for (i, line) in lines.iter().enumerate() {
        let baseline = height - 2.0 - size * 0.95 - i as f32 * size * 1.25;
        let mut pen = if right_to_left { width_ - 2.0 - width(&font, line, scale) } else { 2.0 };
        let mut previous = 0.0;
        for cell in layout(line, Base::Auto) {
            let id = font.glyph_id(cell.ch);
            let mark = is_mark(cell.ch);
            let advance = if mark { 0.0 } else { font.h_advance_unscaled(id) * scale };
            if let Some(outline) = font.outline(id) {
                // A vowel sign is centred over the letter before it.
                let x = if mark {
                    pen - previous / 2.0 - (outline.bounds.min.x + outline.bounds.max.x) / 2.0 * scale
                } else {
                    pen
                };
                let at = |p: Point| (x + p.x * scale, baseline + p.y * scale);
                let mut end: Option<Point> = None;
                for curve in outline.curves {
                    let (from, to) = match curve {
                        OutlineCurve::Line(a, b) => (a, b),
                        OutlineCurve::Quad(a, _, b) => (a, b),
                        OutlineCurve::Cubic(a, _, _, b) => (a, b),
                    };
                    if end != Some(from) {
                        let (px, py) = at(from);
                        let _ = writeln!(ops, "{px:.2} {py:.2} m");
                    }
                    let _ = match curve {
                        OutlineCurve::Line(_, b) => {
                            let (bx, by) = at(b);
                            writeln!(ops, "{bx:.2} {by:.2} l")
                        }
                        OutlineCurve::Quad(a, c, b) => {
                            // PDF has cubic curves only.
                            let third = |p: Point| at(Point { x: p.x + (c.x - p.x) * 2.0 / 3.0, y: p.y + (c.y - p.y) * 2.0 / 3.0 });
                            let ((ux, uy), (vx, vy), (bx, by)) = (third(a), third(b), at(b));
                            writeln!(ops, "{ux:.2} {uy:.2} {vx:.2} {vy:.2} {bx:.2} {by:.2} c")
                        }
                        OutlineCurve::Cubic(_, c, d, b) => {
                            let ((cx, cy), (dx, dy), (bx, by)) = (at(c), at(d), at(b));
                            writeln!(ops, "{cx:.2} {cy:.2} {dx:.2} {dy:.2} {bx:.2} {by:.2} c")
                        }
                    };
                    end = Some(to);
                }
            }
            pen += advance;
            if !mark {
                previous = advance;
            }
        }
        ops.push_str("f\n");
    }
    ops.push('Q');
    Some(Art { width: width_, height, right_to_left, ops })
}

/// DejaVu Sans, where Alpine and other systems keep it.
pub fn font() -> Option<Vec<u8>> {
    ["/usr/share/fonts/dejavu", "/usr/share/fonts/truetype/dejavu", "/usr/share/fonts/TTF"]
        .iter()
        .find_map(|d| std::fs::read(format!("{d}/DejaVuSans.ttf")).ok())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn latin_is_left_to_mupdf() {
        assert!(!needed("Catatan é"));
        assert!(needed("سلام"));
        assert!(needed("Привет"));
    }

    #[test]
    fn arabic_runs_right_to_left_and_wraps() {
        let Some(font) = font() else { return };
        let one = draw(&font, "السلام عليكم", 14.0, 500.0, [0.0; 3]).unwrap();
        assert!(one.right_to_left && one.ops.contains(" c\n"));
        let two = draw(&font, "السلام عليكم", 14.0, one.width - 10.0, [0.0; 3]).unwrap();
        assert!(two.height > one.height && two.width < one.width);
    }
}
