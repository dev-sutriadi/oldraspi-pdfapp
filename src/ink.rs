//! Draws strokes and shapes straight onto pixels, so that they show at once and without
//! MuPDF, and smooths the path of a pen. Knows nothing about X11.

use crate::{
    draw::Rect,
    edit::{Annotation, Kind},
};

type Point = [f32; 2];

/// Pixels to draw on. Nothing is drawn outside `clip`.
pub struct Target<'a> {
    pub px: &'a mut [u32],
    pub w: i32,
    pub clip: Rect,
}

/// Width in points of pens, lines and borders, as `edit.js` writes them.
pub const WIDTH: f32 = 2.0;

/// Whether `paint` draws this as MuPDF will.
pub fn paintable(kind: Kind) -> bool {
    !matches!(kind, Kind::Text | Kind::Note | Kind::Image)
}

pub fn rgb(color: [f32; 3]) -> u32 {
    color.iter().fold(0, |all, c| all << 8 | (c.clamp(0.0, 1.0) * 255.0).round() as u32)
}

impl Target<'_> {
    /// Calls `f` for every pixel between two corners; it returns the new colour.
    fn each(&mut self, low: Point, high: Point, f: impl Fn(f32, f32, u32) -> u32) {
        let h = self.px.len() as i32 / self.w.max(1);
        let c = self.clip;
        let (x0, x1) = ((low[0].floor() as i32).max(c.x).max(0), (high[0].ceil() as i32).min(c.x + c.w).min(self.w));
        let (y0, y1) = ((low[1].floor() as i32).max(c.y).max(0), (high[1].ceil() as i32).min(c.y + c.h).min(h));
        for y in y0..y1 {
            for x in x0..x1 {
                let px = &mut self.px[(y * self.w + x) as usize];
                *px = f(x as f32 + 0.5, y as f32 + 0.5, *px);
            }
        }
    }

    /// A line with round ends and smooth edges.
    pub fn line(&mut self, a: Point, b: Point, width: f32, color: u32) {
        let half = (width / 2.0).max(0.5);
        let reach = half + 1.0;
        let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
        let length = dx * dx + dy * dy;
        let low = [a[0].min(b[0]) - reach, a[1].min(b[1]) - reach];
        let high = [a[0].max(b[0]) + reach, a[1].max(b[1]) + reach];
        self.each(low, high, |x, y, under| {
            let along = if length > 0.0 { ((x - a[0]) * dx + (y - a[1]) * dy) / length } else { 0.0 }.clamp(0.0, 1.0);
            let (ex, ey) = (x - a[0] - along * dx, y - a[1] - along * dy);
            blend(under, color, half + 0.5 - (ex * ex + ey * ey).sqrt())
        });
    }

    fn lines(&mut self, points: &[Point], width: f32, color: u32) {
        if let [only] = points {
            self.line(*only, *only, width, color);
        }
        points.windows(2).for_each(|p| self.line(p[0], p[1], width, color));
    }

    fn triangle(&mut self, t: [Point; 3], color: u32) {
        let bound = |i: usize, f: fn(f32, f32) -> f32| f(f(t[0][i], t[1][i]), t[2][i]);
        let side = |a: Point, b: Point, x: f32, y: f32| (b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0]);
        self.each([bound(0, f32::min), bound(1, f32::min)], [bound(0, f32::max), bound(1, f32::max)], |x, y, under| {
            let s = [side(t[0], t[1], x, y), side(t[1], t[2], x, y), side(t[2], t[0], x, y)];
            if s.iter().all(|&v| v >= 0.0) || s.iter().all(|&v| v <= 0.0) { color } else { under }
        });
    }
}

fn blend(under: u32, over: u32, amount: f32) -> u32 {
    if amount <= 0.0 {
        return under;
    }
    let part = (amount.min(1.0) * 256.0) as u32;
    let mix = |shift: u32| {
        let (u, o) = (under >> shift & 255, over >> shift & 255);
        (u * (256 - part) + o * part) >> 8 << shift
    };
    mix(16) | mix(8) | mix(0)
}

/// Draws an annotation. `place` takes a point of the page to its pixel; `scale` is the
/// number of pixels per point.
pub fn paint(t: &mut Target, a: &Annotation, scale: f32, place: impl Fn(Point) -> Point) {
    let color = rgb(a.color);
    let width = WIDTH * scale;
    let [x0, y0, x1, y1] = a.rect;
    let corners = |inset: f32| {
        [[x0 + inset, y0 + inset], [x1 - inset, y0 + inset], [x1 - inset, y1 - inset], [x0 + inset, y1 - inset]].map(&place)
    };
    // A level line across a text mark, at a part of its height.
    let level = |part: f32| {
        let y = y1 - (y1 - y0) * part;
        (place([x0, y]), place([x1, y]), (y1 - y0) * 0.07 * scale)
    };
    let box_of = |c: [Point; 4]| {
        ([c[0][0].min(c[2][0]), c[0][1].min(c[2][1])], [c[0][0].max(c[2][0]), c[0][1].max(c[2][1])])
    };
    match a.kind {
        Kind::Text | Kind::Note | Kind::Image => {}
        Kind::Ink => t.lines(&a.points.iter().map(|&p| place(p)).collect::<Vec<_>>(), width, color),
        Kind::Line | Kind::Arrow => {
            let [from, to] = a.points[..] else { return };
            let (p, q) = (place(from), place(to));
            t.line(p, q, width, color);
            if a.kind == Kind::Arrow {
                let (dx, dy) = (p[0] - q[0], p[1] - q[1]);
                let length = (dx * dx + dy * dy).sqrt().max(0.01);
                let (ux, uy) = (dx / length * width, dy / length * width);
                let wing = |side: f32| [q[0] + 8.8 * ux - side * uy, q[1] + 8.8 * uy + side * ux];
                t.triangle([q, wing(4.5), wing(-4.5)], color);
            }
        }
        Kind::Box => {
            let c = corners(WIDTH / 2.0);
            t.lines(&[c[0], c[1], c[2], c[3], c[0]], width, color);
        }
        Kind::Ellipse => {
            let (cx, cy) = ((x0 + x1) / 2.0, (y0 + y1) / 2.0);
            let (rx, ry) = ((x1 - x0 - WIDTH).max(0.0) / 2.0, (y1 - y0 - WIDTH).max(0.0) / 2.0);
            let points: Vec<Point> = (0..=64)
                .map(|i| {
                    let turn = i as f32 * std::f32::consts::TAU / 64.0;
                    place([cx + rx * turn.cos(), cy + ry * turn.sin()])
                })
                .collect();
            t.lines(&points, width, color);
        }
        Kind::Cover => {
            let (low, high) = box_of(corners(0.0));
            t.each(low, high, |_, _, _| 0xffffff);
        }
        Kind::Highlight => {
            let (low, high) = box_of(corners(0.0));
            let pen = rgb([1.0, 0.88, 0.25]);
            t.each(low, high, |_, _, under| {
                let mix = |shift: u32| ((under >> shift & 255) * (pen >> shift & 255) / 255) << shift;
                mix(16) | mix(8) | mix(0)
            });
        }
        Kind::Underline => {
            let (a, b, width) = level(0.075);
            t.line(a, b, width, color);
        }
        Kind::StrikeOut => {
            let (a, b, width) = level(0.375);
            t.line(a, b, width, color);
        }
    }
}

/// Makes a hand-drawn path smooth and short. A screen reports whole pixels, which gives
/// small steps, and a quick hand leaves long gaps between the points.
pub fn smooth(points: &[Point]) -> Vec<Point> {
    let mut path = points.to_vec();
    path.dedup();
    if path.len() < 3 {
        return path;
    }
    for _ in 0..2 {
        let before = path.clone();
        for i in 1..path.len() - 1 {
            path[i] = [0, 1].map(|k| (before[i - 1][k] + 2.0 * before[i][k] + before[i + 1][k]) / 4.0);
        }
    }
    // A curve through the points, with more of them where they lie far apart.
    let mut curve = vec![path[0]];
    for i in 0..path.len() - 1 {
        let [a, b, c, d] = [path[i.saturating_sub(1)], path[i], path[i + 1], path[(i + 2).min(path.len() - 1)]];
        let steps = ((distance(b, c) / 2.0).ceil() as usize).clamp(1, 24);
        for s in 1..=steps {
            let t = s as f32 / steps as f32;
            curve.push([0, 1].map(|k| {
                0.5 * (2.0 * b[k] + (c[k] - a[k]) * t + (2.0 * a[k] - 5.0 * b[k] + 4.0 * c[k] - d[k]) * t * t
                    + (3.0 * b[k] - a[k] - 3.0 * c[k] + d[k]) * t * t * t)
            }));
        }
    }
    thin(&curve, 0.12)
}

fn distance(a: Point, b: Point) -> f32 {
    ((a[0] - b[0]).powi(2) + (a[1] - b[1]).powi(2)).sqrt()
}

/// Drops the points that lie within `error` of the path without them.
fn thin(path: &[Point], error: f32) -> Vec<Point> {
    let mut keep = vec![false; path.len()];
    let mut todo = vec![(0, path.len() - 1)];
    while let Some((first, last)) = todo.pop() {
        (keep[first], keep[last]) = (true, true);
        let (a, b) = (path[first], path[last]);
        let length = distance(a, b);
        let off = |p: Point| {
            if length < 0.001 {
                return distance(a, p);
            }
            let along = ((p[0] - a[0]) * (b[0] - a[0]) + (p[1] - a[1]) * (b[1] - a[1])) / (length * length);
            let along = along.clamp(0.0, 1.0);
            distance(p, [a[0] + along * (b[0] - a[0]), a[1] + along * (b[1] - a[1])])
        };
        let far = (first + 1..last).map(|i| (i, off(path[i]))).max_by(|a, b| a.1.total_cmp(&b.1));
        if let Some((i, _)) = far.filter(|f| f.1 > error) {
            todo.extend([(first, i), (i, last)]);
        }
    }
    path.iter().zip(keep).filter(|p| p.1).map(|p| *p.0).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn smoothing_keeps_the_ends_and_drops_needless_points() {
        // A level stroke with one-pixel steps.
        let stroke: Vec<Point> = (0..200).map(|i| [i as f32, if i % 9 < 4 { 10.0 } else { 11.0 }]).collect();
        let path = smooth(&stroke);
        assert_eq!((path[0], *path.last().unwrap()), (stroke[0], stroke[199]));
        assert!(path.len() < 150, "{}", path.len());
        assert!(path.iter().all(|p| (9.9..=11.1).contains(&p[1])));
        // A straight line needs its ends only, and a quick curve gets more points.
        assert_eq!(smooth(&(0..50).map(|i| [i as f32, 0.0]).collect::<Vec<_>>()).len(), 2);
        assert!(smooth(&[[0.0, 0.0], [40.0, 40.0], [80.0, 0.0]]).len() > 5);
        assert_eq!(smooth(&[[1.0, 1.0], [1.0, 1.0]]), [[1.0, 1.0]]);
    }

    #[test]
    fn drawing_stays_inside_the_clip() {
        let mut px = vec![0xffffff; 400];
        let mut t = Target { px: &mut px, w: 20, clip: Rect::new(5, 5, 10, 10) };
        t.line([-50.0, 10.0], [50.0, 10.0], 2.0, 0);
        t.triangle([[0.0, 0.0], [20.0, 0.0], [0.0, 20.0]], 0xff);
        for (i, &p) in px.iter().enumerate() {
            let inside = (5..15).contains(&(i % 20)) && (5..15).contains(&(i / 20));
            assert!(inside || p == 0xffffff);
        }
        assert_eq!(px[9 * 20 + 14], 0);
        assert_eq!(px[5 * 20 + 5], 0xff);
    }
}
