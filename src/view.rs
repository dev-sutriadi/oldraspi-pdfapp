//! Zoom and scroll arithmetic for one page. Knows nothing about X11 or MuPDF.

use crate::engine::PageSize;

/// Workspace colour of classic Windows applications.
pub const BACKGROUND: u32 = 0x00808080;
/// Grey edge around the page.
pub const MARGIN: i32 = 6;
/// 100% shows a page at its printed size on a 96 dpi screen.
const ACTUAL_DPI: f32 = 96.0;
const MIN_ZOOM: f32 = 0.25;
const MAX_ZOOM: f32 = 3.0;
/// Most pixels of one page bitmap: about 24 MB while it is read.
const MAX_PIXELS: f32 = 6_000_000.0;

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Zoom {
    Width,
    Page,
    Fixed(f32),
}

/// A page as shown: its size after the user's rotation.
pub fn turned(size: PageSize, rotate: u16) -> PageSize {
    if rotate % 180 == 90 { PageSize { w: size.h, h: size.w } } else { size }
}

/// Resolution for a page of `size` (already turned) in a workspace of `w` x `h` pixels.
/// `bar` is the scroll bar width, which "fit width" always leaves free.
pub fn dpi(zoom: Zoom, size: PageSize, w: i32, h: i32, bar: i32) -> f32 {
    let room = |pixels: i32| (pixels - 2 * MARGIN).max(16) as f32 * 72.0;
    let wanted = match zoom {
        Zoom::Width => room(w - bar) / size.w,
        Zoom::Page => (room(w) / size.w).min(room(h) / size.h),
        Zoom::Fixed(zoom) => ACTUAL_DPI * zoom,
    };
    wanted.min(72.0 * (MAX_PIXELS / (size.w * size.h)).sqrt()).max(1.0)
}

pub fn percent(dpi: f32) -> f32 {
    dpi / ACTUAL_DPI * 100.0
}

/// The next zoom step up or down from the current resolution.
pub fn step(dpi: f32, up: bool) -> Zoom {
    const STEPS: [f32; 10] = [0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0];
    let now = dpi / ACTUAL_DPI;
    let next = if up {
        STEPS.iter().copied().find(|&s| s > now * 1.02).unwrap_or(MAX_ZOOM)
    } else {
        STEPS.iter().rev().copied().find(|&s| s < now / 1.02).unwrap_or(MIN_ZOOM)
    };
    Zoom::Fixed(next)
}

/// Pixel size of a page at `dpi`, as MuPDF will draw it.
pub fn pixels(size: PageSize, dpi: f32) -> (i32, i32) {
    let side = |points: f32| ((points * dpi / 72.0).round() as i32).max(1);
    (side(size.w), side(size.h))
}

/// Where the page's left or top edge lies in a view of `view` pixels, scrolled by `scroll`.
pub fn origin(page: i32, view: i32, scroll: i32) -> i32 {
    let content = page + 2 * MARGIN;
    if content <= view { (view - page) / 2 } else { MARGIN - scroll }
}

pub fn max_scroll(page: i32, view: i32) -> i32 {
    (page + 2 * MARGIN - view).max(0)
}

/// Pages taller than this many pixels are drawn in parts, so that the part on screen comes first.
const WHOLE: i32 = 1600;
const PART: i32 = 800;
/// Rows of a part of a page that takes long to draw.
pub const STRIP: i32 = 160;

/// Number of parts a page of `h` pixels is drawn in. `heavy` pages have smaller ones.
pub fn parts(h: i32, heavy: bool) -> usize {
    match heavy {
        true => (h / STRIP).max(1) as usize,
        false if h <= WHOLE => 1,
        false => (h / PART) as usize,
    }
}

/// First and last row (not included) of a part of a page of `h` pixels.
pub fn rows(h: i32, part: usize, heavy: bool) -> (i32, i32) {
    let parts = parts(h, heavy);
    let step = if heavy { STRIP } else { PART };
    (part as i32 * step, if part + 1 >= parts { h } else { (part as i32 + 1) * step })
}

/// Space between two pages.
const GAP: i32 = 8;

/// All pages below one another: where each starts and how large it is.
#[derive(Default)]
pub struct Flow {
    pub dpi: Vec<f32>,
    pub size: Vec<(i32, i32)>,
    /// Upper edge of every page, counted from the top of the whole.
    pub top: Vec<i32>,
    pub height: i32,
}

impl Flow {
    pub fn new(sizes: &[PageSize], rotate: u16, zoom: Zoom, area: (i32, i32), bar: i32) -> Self {
        let mut flow = Flow { height: MARGIN, ..Flow::default() };
        for &size in sizes {
            let size = turned(size, rotate);
            let dpi = dpi(zoom, size, area.0, area.1, bar);
            let pixels = pixels(size, dpi);
            flow.dpi.push(dpi);
            flow.size.push(pixels);
            flow.top.push(flow.height);
            flow.height = flow.height.saturating_add(pixels.1 + GAP);
        }
        flow.height += MARGIN - GAP;
        flow
    }

    /// The page at this height, or the nearest one.
    pub fn page_at(&self, y: i32) -> usize {
        self.top.partition_point(|&t| t <= y + GAP / 2).saturating_sub(1)
    }

    /// The pages with something between two heights.
    pub fn pages(&self, from: i32, to: i32) -> std::ops::Range<usize> {
        let first = self.page_at(from);
        let first = if self.top[first] + self.size[first].1 <= from { first + 1 } else { first };
        first..self.top.partition_point(|&t| t < to).max(first)
    }
}

/// Turns a box on a page of `size` points clockwise with the page.
pub fn turn_box(b: [f32; 4], size: PageSize, rotate: u16) -> [f32; 4] {
    let [x0, y0, x1, y1] = b;
    match rotate % 360 {
        90 => [size.h - y1, x0, size.h - y0, x1],
        180 => [size.w - x1, size.h - y1, size.w - x0, size.h - y0],
        270 => [y0, size.w - x1, y1, size.w - x0],
        _ => b,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A4: PageSize = PageSize { w: 595.0, h: 842.0 };

    #[test]
    fn fits_width_and_page() {
        let width = dpi(Zoom::Width, A4, 800, 600, 16);
        assert_eq!(pixels(A4, width).0, 800 - 16 - 2 * MARGIN);
        let page = dpi(Zoom::Page, A4, 800, 600, 16);
        assert_eq!(pixels(A4, page).1, 600 - 2 * MARGIN);
        assert_eq!(percent(dpi(Zoom::Fixed(1.0), A4, 1, 1, 16)), 100.0);
    }

    #[test]
    fn huge_pages_are_limited() {
        let poster = PageSize { w: 14400.0, h: 14400.0 };
        let (w, h) = pixels(poster, dpi(Zoom::Fixed(3.0), poster, 800, 600, 16));
        assert!((w * h) as f32 <= MAX_PIXELS * 1.01);
    }

    #[test]
    fn parts_cover_the_page() {
        for (h, heavy) in [(1, false), (1600, false), (1601, false), (2399, false), (5000, false), (1, true), (1128, true)] {
            let all: Vec<_> = (0..parts(h, heavy)).map(|p| rows(h, p, heavy)).collect();
            assert_eq!((all[0].0, all.last().unwrap().1), (0, h));
            assert!(all.windows(2).all(|w| w[0].1 == w[1].0) && all.iter().all(|r| r.0 < r.1), "{all:?}");
        }
    }

    #[test]
    fn pages_flow_below_one_another() {
        let flow = Flow::new(&[A4; 3], 0, Zoom::Fixed(1.0), (900, 600), 16);
        let h = flow.size[0].1;
        assert_eq!(flow.top, [MARGIN, MARGIN + h + GAP, MARGIN + 2 * (h + GAP)]);
        assert_eq!(flow.height, flow.top[2] + h + MARGIN);
        assert_eq!((flow.page_at(-5), flow.page_at(h / 2), flow.page_at(h + 100), flow.page_at(i32::MAX / 2)), (0, 0, 1, 2));
        assert_eq!(flow.pages(0, 600), 0..1);
        assert_eq!(flow.pages(h - 100, h + 500), 0..2);
        // Only the space between two pages.
        assert!(flow.pages(MARGIN + h, MARGIN + h + GAP).is_empty());
        assert_eq!(flow.pages(flow.height - 600, flow.height), 2..3);
    }

    #[test]
    fn zoom_steps() {
        assert_eq!(step(96.0, true), Zoom::Fixed(1.25));
        assert_eq!(step(96.0, false), Zoom::Fixed(0.75));
        assert_eq!(step(96.0 * 1.1, false), Zoom::Fixed(1.0));
        assert_eq!(step(96.0 * 3.0, true), Zoom::Fixed(3.0));
        assert_eq!(step(96.0 * 0.1, false), Zoom::Fixed(0.25));
    }

    #[test]
    fn small_pages_are_centred_and_large_ones_scroll() {
        assert_eq!(origin(100, 300, 0), 100);
        assert_eq!(max_scroll(100, 300), 0);
        assert_eq!(origin(500, 300, 0), MARGIN);
        assert_eq!(origin(500, 300, max_scroll(500, 300)) + 500, 300 - MARGIN);
    }

    #[test]
    fn boxes_turn_with_the_page() {
        let size = PageSize { w: 100.0, h: 200.0 };
        let b = [10.0, 20.0, 30.0, 25.0];
        assert_eq!(turn_box(b, size, 90), [175.0, 10.0, 180.0, 30.0]);
        assert_eq!(turn_box(b, size, 180), [70.0, 175.0, 90.0, 180.0]);
        assert_eq!(turn_box(b, size, 270), [20.0, 70.0, 25.0, 90.0]);
        assert_eq!(turn_box(turn_box(b, size, 90), turned(size, 90), 270), b);
    }
}
