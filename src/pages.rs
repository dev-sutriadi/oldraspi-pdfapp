//! Where the pages lie in the window, which of them have to be drawn, and painting them.

use crate::{
    chrome::tr,
    draw::{Canvas, Fonts, Rect, DARK, LIGHT},
    edit::{Annotation, Kind},
    engine::{Bitmap, PageSize},
    ink::{self, Target},
    mark, panel,
    view::{self, Flow, Zoom, BACKGROUND, MARGIN},
    worker::{Key, Piece},
    App, Doc, Geometry, Grab, BAR, CACHE_PIXELS, CURRENT_MATCH, MATCH,
};
use std::{cell::Ref, cmp::Reverse};

/// What the arrangement of the pages depends on.
pub type FlowKey = (u64, Zoom, (i32, i32), bool, u16);

/// A drawn part of a page.
pub struct Drawn {
    pub key: Key,
    pub bitmap: Bitmap,
    /// The page has changed since; this is shown until it is drawn again.
    pub stale: bool,
}

/// A page in the window.
#[derive(Clone, Copy)]
pub struct Placed {
    pub page: usize,
    pub rect: Rect,
    pub dpi: f32,
}

/// What the last frame showed where, so that the server can move it.
#[derive(Clone, Copy, PartialEq)]
pub struct Frame {
    view: Rect,
    flow: FlowKey,
    page: Option<usize>,
    at: (i32, i32),
}

/// An annotation not yet part of the document.
pub struct Mark {
    pub page: usize,
    pub annotation: Annotation,
    /// The worker is writing it.
    pub sent: bool,
}

pub fn key(page: usize, part: usize, heavy: bool, dpi: f32, rotate: u16) -> Key {
    Key { page, part, heavy, dpi: (dpi * 1000.0).round() as u32, rotate }
}

/// Takes a point of a page of `size` points to pixels of the page at `dpi`, turned by `rotate`.
fn on_page(size: PageSize, rotate: u16, dpi: f32, p: [f32; 2]) -> [f32; 2] {
    let b = view::turn_box([p[0], p[1], p[0], p[1]], size, rotate);
    [b[0] * dpi / 72.0, b[1] * dpi / 72.0]
}

impl App {
    /// Shows one page at a time rather than all below one another.
    pub fn single(&self) -> bool {
        self.zoom == Zoom::Page
    }

    fn flow_key(&self) -> Option<FlowKey> {
        let (doc, area) = (self.doc.as_ref()?, self.area());
        Some((doc.revision, self.zoom, (area.w, area.h), self.fullscreen, doc.rotate))
    }

    pub fn flow(&self) -> Option<Ref<'_, Flow>> {
        let (key, doc) = (self.flow_key()?, self.doc.as_ref()?);
        if self.flow.borrow().0 != Some(key) {
            let bar = if self.fullscreen { 0 } else { BAR };
            *self.flow.borrow_mut() = (Some(key), Flow::new(&doc.sizes, doc.rotate, self.zoom, key.2, bar));
        }
        Some(Ref::map(self.flow.borrow(), |f| &f.1))
    }

    pub fn geometry(&self) -> Option<Geometry> {
        let (doc, flow, area) = (self.doc.as_ref()?, self.flow()?, self.area());
        let page = flow.size[doc.page];
        let (start, tall) = if self.single() {
            (0, page.1 + 2 * MARGIN)
        } else {
            (flow.top[doc.page] - MARGIN, flow.height)
        };
        let all = (page.0 + 2 * MARGIN, tall);
        let bars = !self.fullscreen;
        let across = bars && (all.0 > area.w || (all.1 > area.h && all.0 > area.w - BAR));
        let down = bars && (all.1 > area.h || (across && all.1 > area.h - BAR));
        let view = (
            (area.w - if down { BAR } else { 0 }).max(1),
            (area.h - if across { BAR } else { 0 }).max(1),
        );
        Some(Geometry { dpi: flow.dpi[doc.page], all, start, view, across, down })
    }

    /// Scrolls without choosing another current page. Positions count from the current page.
    pub fn clamp_to(&mut self, x: i32, y: i32) {
        let Some(g) = self.geometry() else { return };
        if let Some(doc) = &mut self.doc {
            let limit = |all: i32, view: i32| (all - view).max(0);
            doc.scroll = (x.clamp(0, limit(g.all.0, g.view.0)), y.clamp(-g.start, limit(g.all.1, g.view.1) - g.start));
        }
    }

    /// Scrolls, and makes the page in the middle of the window the current one.
    pub fn scroll_to(&mut self, x: i32, y: i32) {
        self.clamp_to(x, y);
        let (Some(g), false) = (self.geometry(), self.single()) else { return };
        let Some((page, at)) = self.flow().zip(self.doc.as_ref()).map(|(flow, doc)| {
            let (at, most) = (g.start + doc.scroll.1, g.all.1 - g.view.1);
            let page = match at {
                _ if most <= 0 => doc.page,
                0 => 0,
                _ if at >= most => flow.size.len() - 1,
                _ => flow.page_at(at + g.view.1 / 2),
            };
            (page, at + MARGIN - flow.top[page])
        }) else {
            return;
        };
        if let Some(doc) = self.doc.as_mut().filter(|d| d.page != page) {
            (doc.page, doc.scroll.1) = (page, at);
            self.notice = None;
        }
    }

    /// The pages on screen.
    pub fn placed(&self) -> Vec<Placed> {
        let (Some(doc), Some(flow), Some(g)) = (&self.doc, self.flow(), self.geometry()) else { return Vec::new() };
        let area = self.area();
        let at = g.start + doc.scroll.1 - (g.view.1 - g.all.1).max(0) / 2;
        let pages = if self.single() { doc.page..doc.page + 1 } else { flow.pages(at, at + g.view.1) };
        pages.map(|page| {
            let (w, h) = flow.size[page];
            let scroll = doc.scroll.0.min(view::max_scroll(w, g.view.0));
            let top = if self.single() { view::origin(h, g.view.1, doc.scroll.1) } else { flow.top[page] - at };
            let rect = Rect::new(area.x + view::origin(w, g.view.0, scroll), area.y + top, w, h);
            Placed { page, rect, dpi: flow.dpi[page] }
        }).collect()
    }

    /// Makes the page under the pointer the current one; nothing moves.
    pub fn focus(&mut self, x: i32, y: i32) -> bool {
        let Some(page) = self.placed().iter().find(|p| p.rect.contains(x, y)).map(|p| p.page) else { return false };
        let Some(tops) = self.flow().zip(self.doc.as_ref()).map(|(f, d)| f.top[d.page] - f.top[page]) else { return false };
        if let Some(doc) = self.doc.as_mut().filter(|d| d.page != page) {
            doc.page = page;
            doc.scroll.1 += tops;
        }
        true
    }

    /// The bitmaps the window needs, most urgent first, and how many of them are for now.
    /// The others are for scrolling on, as far as there is memory for them.
    pub fn pieces(&self) -> (Vec<Piece>, usize) {
        let (Some(doc), Some(flow), Some(g)) = (&self.doc, self.flow(), self.geometry()) else { return Default::default() };
        let area = self.area();
        let mut list: Vec<Piece> = Vec::new();
        let mut add = |page: usize, from: i32, to: i32, backwards: bool| {
            let (size, heavy) = (flow.size[page], doc.heavy.contains(&page));
            let mut parts: Vec<usize> = (0..view::parts(size.1, heavy))
                .filter(|&p| {
                    let (a, b) = view::rows(size.1, p, heavy);
                    a < to && b > from
                })
                .collect();
            if backwards {
                parts.reverse();
            }
            for part in parts {
                let piece = Piece { key: key(page, part, heavy, flow.dpi[page], doc.rotate), size };
                if !list.contains(&piece) {
                    list.push(piece);
                }
            }
        };
        let placed = self.placed();
        let rows = |p: &Placed| (area.y - p.rect.y, area.y + g.view.1 - p.rect.y);
        for p in placed.iter().filter(|p| p.page == doc.page).chain(placed.iter().filter(|p| p.page != doc.page)) {
            let (from, to) = rows(p);
            add(p.page, from, to, false);
        }
        // One more windowful each way, first where the reader is going.
        // A page that takes long keeps the processor busy, so only one way is prepared.
        let busy = placed.iter().any(|p| doc.heavy.contains(&p.page));
        for backwards in [self.backwards, !self.backwards].into_iter().take(if busy { 1 } else { 2 }) {
            if self.single() {
                // The rest of this page, then the next one.
                let (from, to) = placed.first().map_or((0, 0), rows);
                if backwards { add(doc.page, from - g.view.1, from, true) } else { add(doc.page, to, to + g.view.1, false) }
                let next = if backwards { doc.page.checked_sub(1) } else { Some(doc.page + 1) };
                if let Some(next) = next.filter(|&n| n < flow.size.len()) {
                    add(next, 0, g.view.1, false);
                }
            } else {
                let at = g.start + doc.scroll.1;
                let (from, to) = if backwards { (at - g.view.1, at) } else { (at + g.view.1, at + 2 * g.view.1) };
                let pages = flow.pages(from.max(0), to.max(1));
                let pages: Vec<usize> = if backwards { pages.rev().collect() } else { pages.collect() };
                for page in pages {
                    add(page, from - flow.top[page], to - flow.top[page], backwards);
                }
            }
        }
        let now = list.iter().filter(|piece| {
            placed.iter().any(|p| {
                let (from, to) = rows(p);
                let (a, b) = view::rows(p.rect.h, piece.key.part, piece.key.heavy);
                p.page == piece.key.page && a < to && b > from
            })
        }).count();
        let mut pixels = 0;
        let mut i = 0;
        list.retain(|piece| {
            let (a, b) = view::rows(piece.size.1, piece.key.part, piece.key.heavy);
            pixels += piece.size.0 as usize * (b - a) as usize;
            i += 1;
            i <= now || pixels <= CACHE_PIXELS
        });
        (list, now)
    }

    /// The first bitmap still to be drawn, among those on screen or among the others.
    pub fn missing(&self, ahead: bool) -> Option<Piece> {
        let doc = self.doc.as_ref()?;
        let (list, now) = self.pieces();
        let range = if ahead { now..list.len() } else { 0..now };
        list[range].iter().find(|p| !doc.cached(p.key) && !doc.failed.iter().any(|f| f.0 == p.key)).copied()
    }

    /// Adds a bitmap and drops those least likely to be wanted again.
    pub fn store(&mut self, key: Key, bitmap: Bitmap) {
        let (list, _) = self.pieces();
        let Some(doc) = &mut self.doc else { return };
        doc.cache.retain(|d| d.key != key);
        doc.cache.push(Drawn { key, bitmap, stale: false });
        let page = doc.page;
        doc.cache.sort_by_cached_key(|d| {
            let place = list.iter().position(|p| p.key == d.key).unwrap_or(usize::MAX);
            (place, d.stale, Reverse(d.key.dpi == list.first().map_or(0, |p| p.key.dpi)), d.key.page.abs_diff(page))
        });
        let (mut pixels, mut keep) = (0, 0);
        for d in &doc.cache {
            pixels += d.bitmap.px.len();
            if keep > 0 && pixels > CACHE_PIXELS && !list.iter().any(|p| p.key == d.key) {
                break;
            }
            keep += 1;
        }
        doc.cache.truncate(keep);
    }

    /// Lets the server move what stays on screen after scrolling.
    pub fn shift(&mut self) -> crate::x::Res<()> {
        let frame = self.geometry().zip(self.flow_key()).zip(self.doc.as_ref()).map(|((g, flow), doc)| {
            let area = self.area();
            Frame {
                view: Rect::new(area.x, area.y, g.view.0, g.view.1),
                flow,
                page: self.single().then_some(doc.page),
                at: (doc.scroll.0, g.start + doc.scroll.1),
            }
        });
        if let (Some(a), Some(b)) = (self.frame, frame) {
            if (a.view, a.flow, a.page) == (b.view, b.flow, b.page) && self.chrome.open.is_none() {
                self.x.shift(&mut self.main, b.view, a.at.0 - b.at.0, a.at.1 - b.at.1)?;
            }
        }
        self.frame = frame;
        Ok(())
    }

    /// Paints the pages with everything on them.
    pub fn paint_pages(&mut self) {
        let (placed, area) = (self.placed(), self.area());
        let (Some(g), Some(doc)) = (self.geometry(), &self.doc) else { return };
        let (c, fonts) = (&mut self.main.canvas, &mut self.fonts);
        let view = Rect::new(area.x, area.y, g.view.0, g.view.1);
        let back = if self.fullscreen { DARK } else { BACKGROUND };
        let mut y = view.y;
        for p in &placed {
            let r = clip(p.rect, view);
            c.fill(Rect::new(view.x, y, view.w, r.y - y), back);
            c.fill(Rect::new(view.x, r.y, r.x - view.x, r.h), back);
            c.fill(Rect::new(r.x + r.w, r.y, view.x + view.w - r.x - r.w, r.h), back);
            y = r.y + r.h;
            paint_page(c, fonts, doc, p, r);
            let size = doc.sizes[p.page];
            for (i, &found) in self.search.found.get(&p.page).into_iter().flatten().enumerate() {
                let b = view::turn_box(found, size, doc.rotate);
                let at = |v: f32| (v * p.dpi / 72.0).round() as i32;
                let box_ = Rect::new(p.rect.x + at(b[0]), p.rect.y + at(b[1]), at(b[2] - b[0]), at(b[3] - b[1]));
                let current = self.search.current == Some((p.page, i));
                mark(c, r, box_, if current { CURRENT_MATCH } else { MATCH });
            }
            let mut target = Target { px: &mut c.px, w: c.w, clip: r };
            for m in self.marks.iter().filter(|m| m.page == p.page) {
                ink::paint(&mut target, &m.annotation, p.dpi / 72.0, |q| {
                    let q = on_page(size, doc.rotate, p.dpi, q);
                    [q[0] + p.rect.x as f32, q[1] + p.rect.y as f32]
                });
            }
        }
        c.fill(Rect::new(view.x, y, view.w, view.y + view.h - y), back);
        if let (Some(kind), Some(Grab::Draw(path))) = (self.tool, &self.grab) {
            if kind != Kind::Ink {
                App::preview(kind, path, c, view);
            } else if let Some(p) = placed.iter().find(|p| p.page == doc.page) {
                let color = ink::rgb(self.pen_color());
                let mut target = Target { px: &mut self.main.canvas.px, w: self.main.canvas.w, clip: clip(p.rect, view) };
                for s in path.windows(2) {
                    target.line(pixel(s[0]), pixel(s[1]), ink::WIDTH * p.dpi / 72.0, color);
                }
            }
        }
    }

    /// Draws the newest piece of a pen stroke and nothing else: this must keep up with the hand.
    pub fn extend_stroke(&mut self, from: (i32, i32), to: (i32, i32)) {
        let (area, color) = (self.area(), ink::rgb(self.pen_color()));
        let (Some(g), Some(doc)) = (self.geometry(), &self.doc) else { return };
        let Some(p) = self.placed().into_iter().find(|p| p.page == doc.page) else { return };
        let width = ink::WIDTH * p.dpi / 72.0;
        let c = &mut self.main.canvas;
        let clip = clip(p.rect, Rect::new(area.x, area.y, g.view.0, g.view.1));
        Target { px: &mut c.px, w: c.w, clip }.line(pixel(from), pixel(to), width, color);
        let edge = width as i32 / 2 + 3;
        let (x0, y0) = (from.0.min(to.0) - edge, from.1.min(to.1) - edge);
        let (x1, y1) = (from.0.max(to.0) + edge, from.1.max(to.1) + edge);
        self.wet = Some(match self.wet {
            None => Rect::new(x0, y0, x1 - x0, y1 - y0),
            Some(w) => {
                let (x, y) = (x0.min(w.x), y0.min(w.y));
                Rect::new(x, y, x1.max(w.x + w.w) - x, y1.max(w.y + w.h) - y)
            }
        });
    }

    /// The marks just written become part of the bitmaps, which saves drawing the pages again.
    /// What only MuPDF can draw makes its page stale instead.
    pub fn settle_marks(&mut self) {
        let Some(doc) = &mut self.doc else { return };
        for m in self.marks.iter().filter(|m| m.sent) {
            let size = doc.sizes[m.page];
            for d in doc.cache.iter_mut().filter(|d| d.key.page == m.page) {
                if !ink::paintable(m.annotation.kind) {
                    d.stale = true;
                    continue;
                }
                let dpi = d.key.dpi as f32 / 1000.0;
                let whole = view::pixels(view::turned(size, d.key.rotate), dpi).1;
                let top = view::rows(whole, d.key.part, d.key.heavy).0 as f32;
                let (w, h) = (d.bitmap.w as i32, d.bitmap.h as i32);
                let mut target = Target { px: &mut d.bitmap.px, w, clip: Rect::new(0, 0, w, h) };
                ink::paint(&mut target, &m.annotation, dpi / 72.0, |q| {
                    let q = on_page(size, d.key.rotate, dpi, q);
                    [q[0], q[1] - top]
                });
            }
        }
        self.marks.retain(|m| !m.sent);
    }
}

fn pixel(p: (i32, i32)) -> [f32; 2] {
    [p.0 as f32 + 0.5, p.1 as f32 + 0.5]
}

/// The part of `r` inside `view`.
fn clip(r: Rect, view: Rect) -> Rect {
    let (x, y) = (r.x.max(view.x), r.y.max(view.y));
    let (w, h) = ((r.x + r.w).min(view.x + view.w) - x, (r.y + r.h).min(view.y + view.h) - y);
    Rect::new(x, y, w.max(0), h.max(0))
}

/// Paints one page, as far as it has been drawn. `seen` is its part inside the view.
fn paint_page(c: &mut Canvas, fonts: &mut Fonts, doc: &Doc, p: &Placed, seen: Rect) {
    let mut blank = true;
    let heavy = doc.heavy.contains(&p.page);
    for part in 0..view::parts(p.rect.h, heavy) {
        let (from, to) = view::rows(p.rect.h, part, heavy);
        let r = clip(Rect::new(p.rect.x, p.rect.y + from, p.rect.w, to - from), seen);
        if r.h == 0 {
            continue;
        }
        let wanted = key(p.page, part, heavy, p.dpi, doc.rotate);
        if let Some(d) = doc.cache.iter().find(|d| d.key == wanted) {
            paste(c, r, p.rect.x, p.rect.y + from, &d.bitmap);
            blank = false;
            continue;
        }
        c.fill(r, LIGHT);
        // While the wanted resolution is being drawn, another one stands in.
        let other = doc.cache.iter().find(|d| (d.key.page, d.key.rotate) == (p.page, doc.rotate) && d.key.dpi != wanted.dpi);
        if let Some(dpi) = other.map(|d| d.key.dpi) {
            let scale = dpi as f32 / 1000.0 / p.dpi;
            let whole = view::pixels(doc.size(p.page), dpi as f32 / 1000.0).1;
            for d in doc.cache.iter().filter(|d| (d.key.page, d.key.rotate, d.key.dpi) == (p.page, doc.rotate, dpi)) {
                stretch(c, r, p.rect, scale, view::rows(whole, d.key.part, d.key.heavy).0, &d.bitmap);
            }
            blank = false;
        }
    }
    if !blank || seen.h < 60 {
        return;
    }
    let text = match doc.failed.iter().find(|f| f.0.page == p.page) {
        Some((_, why)) => {
            format!("{}\n{why}", tr("Halaman ini tidak dapat ditampilkan", "This page cannot be shown"))
        }
        None => format!("{} {}...", tr("Memuat halaman", "Loading page"), p.page + 1),
    };
    panel(c, fonts, seen, &text);
}

/// Copies the part of a bitmap that falls inside `r`, which lies inside the canvas.
pub fn paste(c: &mut Canvas, r: Rect, left: i32, top: i32, bitmap: &Bitmap) {
    let r = clip(clip(r, Rect::new(0, 0, c.w, c.h)), Rect::new(left, top, bitmap.w as i32, bitmap.h as i32));
    for y in r.y..r.y + r.h {
        let from = (y - top) as usize * bitmap.w + (r.x - left) as usize;
        let to = (y * c.w + r.x) as usize;
        c.px[to..to + r.w as usize].copy_from_slice(&bitmap.px[from..from + r.w as usize]);
    }
}

/// Like `paste` for a bitmap drawn at another resolution, whose first row is row `first` of
/// the page there. `scale` is its number of pixels per pixel here.
fn stretch(c: &mut Canvas, r: Rect, page: Rect, scale: f32, first: i32, bitmap: &Bitmap) {
    let r = clip(r, Rect::new(0, 0, c.w, c.h));
    let columns: Vec<usize> = (r.x..r.x + r.w)
        .map(|x| (((x - page.x) as f32 * scale) as usize).min(bitmap.w.saturating_sub(1)))
        .collect();
    for y in r.y..r.y + r.h {
        let row = ((y - page.y) as f32 * scale) as i32 - first;
        if row < 0 || row >= bitmap.h as i32 {
            continue;
        }
        let from = &bitmap.px[row as usize * bitmap.w..][..bitmap.w];
        let to = (y * c.w + r.x) as usize;
        for (px, &x) in c.px[to..].iter_mut().zip(&columns) {
            *px = from[x];
        }
    }
}
