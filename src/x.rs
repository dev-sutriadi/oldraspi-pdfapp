//! Windows, properties and pixel output over the X11 connection.

use crate::draw::{Canvas, Rect, FACE};
use rustix::event::{poll, PollFd, PollFlags};
use std::{os::unix::net::UnixStream, time::Instant};
use x11rb::{
    connection::{Connection, RequestConnection},
    properties::{WmSizeHints, WmSizeHintsSpecification},
    protocol::xproto::*,
    rust_connection::RustConnection,
    wrapper::ConnectionExt as _,
};

pub type Res<T> = Result<T, Box<dyn std::error::Error>>;

x11rb::atom_manager! {
    pub Atoms: AtomsCookie {
        UTF8_STRING,
        WM_DELETE_WINDOW,
        WM_PROTOCOLS,
        _NET_WM_ICON,
        _NET_WM_NAME,
        _NET_WM_STATE,
        _NET_WM_STATE_FULLSCREEN,
        _NET_WM_WINDOW_TYPE,
        _NET_WM_WINDOW_TYPE_DIALOG,
    }
}

#[derive(Clone, Copy)]
struct OutputFormat {
    depth: u8,
    bpp: u8,
    pad: u8,
    masks: [u32; 3],
    msb_first: bool,
}

impl OutputFormat {
    fn detect(conn: &impl Connection, screen: &Screen) -> Self {
        let setup = conn.setup();
        let depth = screen.root_depth;
        let (bpp, pad) = setup.pixmap_formats.iter()
            .find(|f| f.depth == depth)
            .map(|f| (f.bits_per_pixel, f.scanline_pad))
            .unwrap_or((32, 32));
        let masks = screen.allowed_depths.iter()
            .flat_map(|d| d.visuals.iter())
            .find(|v| v.visual_id == screen.root_visual)
            .map(|v| [v.red_mask, v.green_mask, v.blue_mask])
            .unwrap_or([0xff0000, 0xff00, 0xff]);
        Self { depth, bpp, pad, masks, msb_first: setup.image_byte_order == ImageOrder::MSB_FIRST }
    }

    fn pixel(&self, rgb: u32) -> u32 {
        let pack = |channel: u32, mask: u32| {
            if mask == 0 {
                return 0;
            }
            ((channel >> (8 - mask.count_ones().min(8))) << mask.trailing_zeros()) & mask
        };
        pack(rgb >> 16 & 255, self.masks[0])
            | pack(rgb >> 8 & 255, self.masks[1])
            | pack(rgb & 255, self.masks[2])
    }

    fn row_bytes(&self, width: usize) -> usize {
        let pad = (self.pad as usize).max(8);
        (width * self.bpp as usize).div_ceil(pad) * pad / 8
    }

    fn convert_row(&self, src: &[u32], out: &mut Vec<u8>) {
        let start = out.len();
        // The two formats nearly every screen has.
        if !self.msb_first && self.bpp == 16 && self.masks == [0xf800, 0x07e0, 0x001f] {
            out.extend(src.iter().flat_map(|&c| {
                ((c >> 8 & 0xf800 | c >> 5 & 0x07e0 | c >> 3 & 0x001f) as u16).to_le_bytes()
            }));
            out.resize(start + self.row_bytes(src.len()), 0);
            return;
        }
        if !self.msb_first && self.bpp == 32 && self.masks == [0xff0000, 0xff00, 0xff] {
            out.extend(src.iter().flat_map(|&c| c.to_le_bytes()));
            return;
        }
        let bytes = (self.bpp as usize / 8).clamp(1, 4);
        for &rgb in src {
            let value = self.pixel(rgb);
            if self.msb_first {
                out.extend_from_slice(&value.to_be_bytes()[4 - bytes..]);
            } else {
                out.extend_from_slice(&value.to_le_bytes()[..bytes]);
            }
        }
        out.resize(start + self.row_bytes(src.len()), 0);
    }
}

/// A window with its drawing and what the server already shows of it.
pub struct Surface {
    pub win: Window,
    pub canvas: Canvas,
    shown: Option<Canvas>,
}

impl Surface {
    /// The server lost the contents, for example because another window covered them.
    pub fn expose(&mut self) {
        self.shown = None;
    }

    /// The parts of the drawing that the server does not show yet.
    fn damage(&self) -> Vec<Rect> {
        let c = &self.canvas;
        let Some(old) = self.shown.as_ref().filter(|o| (o.w, o.h) == (c.w, c.h)) else {
            return vec![Rect::new(0, 0, c.w, c.h)];
        };
        let w = c.w as usize;
        let mut found: Vec<Rect> = Vec::new();
        for (i, (a, b)) in c.px.chunks(w * BLOCK).zip(old.px.chunks(w * BLOCK)).enumerate() {
            let (mut x0, mut x1, mut y0, mut y1) = (w, 0, 0, 0);
            for (y, (a, b)) in a.chunks_exact(w).zip(b.chunks_exact(w)).enumerate() {
                if a == b {
                    continue;
                }
                x0 = a[..x0].iter().zip(b).position(|(a, b)| a != b).unwrap_or(x0);
                x1 = (x1..w).rev().find(|&x| a[x] != b[x]).map_or(x1, |x| x + 1);
                if y1 == 0 {
                    y0 = y;
                }
                y1 = y + 1;
            }
            if y1 == 0 {
                continue;
            }
            let r = Rect::new(x0 as i32, (i * BLOCK + y0) as i32, (x1 - x0) as i32, (y1 - y0) as i32);
            match found.last_mut() {
                Some(l) if (l.x, l.w, l.y + l.h) == (r.x, r.w, r.y) => l.h += r.h,
                _ => found.push(r),
            }
        }
        found
    }
}

/// Rows looked at together when searching for changes.
const BLOCK: usize = 16;

pub struct X {
    pub conn: RustConnection,
    pub root: Window,
    pub screen: (i32, i32),
    pub a: Atoms,
    gc: Gcontext,
    /// Reports parts that could not be copied because another window covered them.
    copy_gc: Gcontext,
    format: OutputFormat,
    max_request: usize,
    busy: Cursor,
    cross: Cursor,
    first_key: u8,
    /// Plain and shifted symbol of every key.
    keys: Vec<[u32; 2]>,
    second: Vec<[u32; 2]>,
}

impl X {
    pub fn open() -> Res<Self> {
        let (conn, n) = RustConnection::connect(None)
            .map_err(|e| format!("Cannot connect to X11 (DISPLAY): {e}"))?;
        let screen = &conn.setup().roots[n];
        let root = screen.root;
        let size = (i32::from(screen.width_in_pixels), i32::from(screen.height_in_pixels));
        let format = OutputFormat::detect(&conn, screen);
        let a = Atoms::new(&conn)?.reply()?;
        let gc = conn.generate_id()?;
        conn.create_gc(gc, root, &CreateGCAux::new().graphics_exposures(0))?;
        let copy_gc = conn.generate_id()?;
        conn.create_gc(copy_gc, root, &CreateGCAux::new().graphics_exposures(1))?;
        // The hourglass or watch of the standard cursor font.
        let (font, busy) = (conn.generate_id()?, conn.generate_id()?);
        conn.open_font(font, b"cursor")?;
        conn.create_glyph_cursor(busy, font, font, 150, 151, 0, 0, 0, 0xffff, 0xffff, 0xffff)?;
        let cross = conn.generate_id()?;
        conn.create_glyph_cursor(cross, font, font, 34, 35, 0, 0, 0, 0xffff, 0xffff, 0xffff)?;
        conn.close_font(font)?;
        let max_request = conn.maximum_request_bytes().min(1 << 18);
        let mut x = X {
            conn, root, screen: size, a, gc, copy_gc, format, max_request, busy, cross, first_key: 0, keys: Vec::new(), second: Vec::new(),
        };
        // Without this the server leaves the number of the keyboard layout out of key events.
        let _ = x11rb::protocol::xkb::ConnectionExt::xkb_use_extension(&x.conn, 1, 0)?.reply();
        x.load_keys()?;
        Ok(x)
    }

    pub fn load_keys(&mut self) -> Res<()> {
        let (min, max) = (self.conn.setup().min_keycode, self.conn.setup().max_keycode);
        let map = self.conn.get_keyboard_mapping(min, max - min + 1)?.reply()?;
        self.first_key = min;
        self.keys = map
            .keysyms
            .chunks(usize::from(map.keysyms_per_keycode).max(1))
            .map(|c| [c[0], c.get(1).copied().filter(|&s| s != 0).unwrap_or(c[0])])
            .collect();
        // A second keyboard layout sits in columns 2 and 3.
        self.second = map
            .keysyms
            .chunks(usize::from(map.keysyms_per_keycode).max(1))
            .map(|c| [c.get(2).copied().unwrap_or(0), c.get(3).copied().unwrap_or(0)])
            .collect();
        Ok(())
    }

    /// The key symbol of a press in the keyboard layout that is active, for typing text.
    /// [`Self::symbol`] stays on the first layout, so that shortcuts keep their letters.
    pub fn typed_symbol(&self, e: &KeyPressEvent) -> u32 {
        let index = usize::from(e.detail.saturating_sub(self.first_key));
        let [plain, shifted] = self.second.get(index).copied().unwrap_or([0, 0]);
        if ruztpi_bidi::keys::group(e.state.into()) == 0 || plain == 0 {
            return self.symbol(e);
        }
        let shift = u16::from(e.state) & u16::from(ModMask::SHIFT) != 0;
        if shift && shifted != 0 { shifted } else { plain }
    }

    /// Key symbol of a key press. Keypad keys become their ordinary counterparts.
    pub fn symbol(&self, e: &KeyPressEvent) -> u32 {
        let has = |m: ModMask| u16::from(e.state) & u16::from(m) != 0;
        let index = usize::from(e.detail.saturating_sub(self.first_key));
        let [plain, shifted] = self.keys.get(index).copied().unwrap_or([0, 0]);
        let keypad = (0xff80..=0xffbf).contains(&plain);
        let shift = has(ModMask::SHIFT) != (keypad && has(ModMask::M2));
        let caps = has(ModMask::LOCK) && (0x61..=0x7a).contains(&plain);
        let symbol = if shift != caps { shifted } else { plain };
        match symbol {
            0xff8d => 0xff0d,
            0xff95 => 0xff50,
            0xff96..=0xff99 => symbol - 0xff96 + 0xff51,
            0xff9a | 0xff9b => symbol - 0xff9a + 0xff55,
            0xff9c => 0xff57,
            0xffaa..=0xffb9 => symbol - 0xff80,
            _ => symbol,
        }
    }

    /// Creates and shows a window. With a parent it is a fixed-size dialog centred on it.
    pub fn window(&self, w: i32, h: i32, title: &str, icon: &[u32], parent: Option<Window>) -> Res<Surface> {
        let win = self.conn.generate_id()?;
        let (mut px, mut py) = ((self.screen.0 - w) / 2, (self.screen.1 - h) / 2);
        let mut hints = WmSizeHints { min_size: Some((MIN_W, MIN_H)), ..Default::default() };
        if let Some(p) = parent {
            let g = self.conn.get_geometry(p)?.reply()?;
            let o = self.conn.translate_coordinates(p, self.root, 0, 0)?.reply()?;
            px = i32::from(o.dst_x) + (i32::from(g.width) - w) / 2;
            py = i32::from(o.dst_y) + (i32::from(g.height) - h) / 2;
            hints.min_size = Some((w, h));
            hints.max_size = Some((w, h));
        }
        px = px.clamp(0, (self.screen.0 - w).max(0));
        py = py.clamp(0, (self.screen.1 - h).max(0));
        hints.position = Some((WmSizeHintsSpecification::ProgramSpecified, px, py));
        self.conn.create_window(
            x11rb::COPY_DEPTH_FROM_PARENT, win, self.root, px as i16, py as i16, w as u16, h as u16,
            0, WindowClass::INPUT_OUTPUT, x11rb::COPY_FROM_PARENT,
            &CreateWindowAux::new().background_pixel(self.format.pixel(FACE)).event_mask(
                EventMask::EXPOSURE | EventMask::KEY_PRESS | EventMask::STRUCTURE_NOTIFY
                    | EventMask::BUTTON_PRESS | EventMask::BUTTON_RELEASE
                    | EventMask::POINTER_MOTION | EventMask::LEAVE_WINDOW,
            ),
        )?;
        let (c, a) = (&self.conn, &self.a);
        let set32 = |p: Atom, t: AtomEnum, v: &[u32]| c.change_property32(PropMode::REPLACE, win, p, t, v);
        c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_CLASS, AtomEnum::STRING, b"rpdf\0Rpdf\0")?;
        set32(a.WM_PROTOCOLS, AtomEnum::ATOM, &[a.WM_DELETE_WINDOW])?;
        set32(a._NET_WM_ICON, AtomEnum::CARDINAL, icon)?;
        if let Some(p) = parent {
            set32(AtomEnum::WM_TRANSIENT_FOR.into(), AtomEnum::WINDOW, &[p])?;
            set32(a._NET_WM_WINDOW_TYPE, AtomEnum::ATOM, &[a._NET_WM_WINDOW_TYPE_DIALOG])?;
        }
        hints.set_normal_hints(c, win)?;
        self.set_title(win, title)?;
        c.map_window(win)?;
        Ok(Surface { win, canvas: Canvas::new(w, h), shown: None })
    }

    pub fn set_title(&self, win: Window, title: &str) -> Res<()> {
        let c = &self.conn;
        let text = title.as_bytes();
        c.change_property8(PropMode::REPLACE, win, self.a._NET_WM_NAME, self.a.UTF8_STRING, text)?;
        c.change_property8(PropMode::REPLACE, win, AtomEnum::WM_NAME, AtomEnum::STRING, text)?;
        Ok(())
    }

    /// The pointer over a window: an hourglass, a crosshair or the usual arrow.
    pub fn set_pointer(&self, win: Window, busy: bool, cross: bool) -> Res<()> {
        let cursor = if busy { self.busy } else if cross { self.cross } else { x11rb::NONE };
        self.conn.change_window_attributes(win, &ChangeWindowAttributesAux::new().cursor(cursor))?;
        self.conn.flush()?;
        Ok(())
    }

    pub fn set_fullscreen(&self, win: Window, on: bool) -> Res<()> {
        let data = [u32::from(on), self.a._NET_WM_STATE_FULLSCREEN, 0, 1, 0];
        let event = ClientMessageEvent::new(32, win, self.a._NET_WM_STATE, data);
        let mask = EventMask::SUBSTRUCTURE_REDIRECT | EventMask::SUBSTRUCTURE_NOTIFY;
        self.conn.send_event(false, self.root, mask, event)?;
        Ok(())
    }

    /// Lets the server move what it shows inside `r` by (`dx`, `dy`), so that only the rest has
    /// to be sent. The drawing itself is not changed.
    pub fn shift(&self, s: &mut Surface, r: Rect, dx: i32, dy: i32) -> Res<()> {
        let Some(shown) = &mut s.shown else { return Ok(()) };
        let (w, h) = (r.w - dx.abs(), r.h - dy.abs());
        if (dx, dy) == (0, 0) || w <= 0 || h <= 0 || (shown.w, shown.h) != (s.canvas.w, s.canvas.h) {
            return Ok(());
        }
        let (from, to) = ((r.x + (-dx).max(0), r.y + (-dy).max(0)), (r.x + dx.max(0), r.y + dy.max(0)));
        self.conn.copy_area(
            s.win, s.win, self.copy_gc, from.0 as i16, from.1 as i16, to.0 as i16, to.1 as i16, w as u16, h as u16,
        )?;
        for i in 0..h {
            let row = if dy > 0 { h - 1 - i } else { i };
            let at = |p: (i32, i32)| ((p.1 + row) * shown.w + p.0) as usize;
            shown.px.copy_within(at(from)..at(from) + w as usize, at(to));
        }
        Ok(())
    }

    /// Sends the parts of the drawing that the server does not show yet.
    pub fn present(&self, s: &mut Surface) -> Res<()> {
        let damage = s.damage();
        if !s.shown.as_ref().is_some_and(|o| (o.w, o.h) == (s.canvas.w, s.canvas.h)) {
            s.shown = Some(Canvas::new(s.canvas.w, s.canvas.h));
        }
        for r in damage {
            self.send(s, r)?;
        }
        Ok(())
    }

    /// Sends one part of the drawing.
    pub fn send(&self, s: &mut Surface, r: Rect) -> Res<()> {
        let x0 = r.x.max(0);
        let y0 = r.y.max(0);
        let r = Rect::new(x0, y0, (r.x + r.w).min(s.canvas.w) - x0, (r.y + r.h).min(s.canvas.h) - y0);
        let Some(shown) = s.shown.as_mut().filter(|_| r.w > 0 && r.h > 0) else { return Ok(()) };
        let row_bytes = self.format.row_bytes(r.w as usize);
        let max_rows = ((self.max_request - 64) / row_bytes).max(1) as i32;
        let mut data = Vec::with_capacity(row_bytes * max_rows.min(r.h) as usize);
        let mut y = r.y;
        while y < r.y + r.h {
            let rows = max_rows.min(r.y + r.h - y);
            data.clear();
            for j in y..y + rows {
                let i = (j * s.canvas.w + r.x) as usize;
                let row = &s.canvas.px[i..i + r.w as usize];
                self.format.convert_row(row, &mut data);
                shown.px[i..i + r.w as usize].copy_from_slice(row);
            }
            self.conn.put_image(
                ImageFormat::Z_PIXMAP, s.win, self.gc, r.w as u16, rows as u16,
                r.x as i16, y as i16, 0, self.format.depth, &data,
            )?;
            y += rows;
        }
        Ok(())
    }

    /// Sleeps until the server, `bell` or the clock has something.
    pub fn wait(&self, bell: &UnixStream, until: Option<Instant>) {
        let stream = self.conn.stream();
        let mut fds = [PollFd::new(stream, PollFlags::IN), PollFd::new(bell, PollFlags::IN)];
        let left = until.map(|at| at.saturating_duration_since(Instant::now()));
        // An interrupted wait only means one more look around.
        let _ = poll(&mut fds, left.and_then(|d| d.try_into().ok()).as_ref());
    }
}

/// Smallest size of the main window: every menu fits inside it.
pub const MIN_W: i32 = 500;
pub const MIN_H: i32 = 340;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_changed_blocks_are_sent() {
        let mut s = Surface { win: 0, canvas: Canvas::new(100, 64), shown: Some(Canvas::new(100, 64)) };
        assert!(s.damage().is_empty());
        // Something narrow over the whole height and a strip at the bottom.
        s.canvas.fill(Rect::new(90, 0, 5, 64), 0);
        s.canvas.fill(Rect::new(0, 50, 100, 14), 0);
        assert_eq!(s.damage(), [Rect::new(90, 0, 5, 48), Rect::new(0, 48, 100, 16)]);
        s.expose();
        assert_eq!(s.damage(), [Rect::new(0, 0, 100, 64)]);
    }

    #[test]
    fn packs_16_bit_rows_with_padding() {
        let mut format =
            OutputFormat { depth: 16, bpp: 16, pad: 32, masks: [0xf800, 0x07e0, 0x001f], msb_first: false };
        let mut out = Vec::new();
        format.convert_row(&[0xff0000, 0x00ff00, 0x0000ff], &mut out);
        assert_eq!(out, [0x00, 0xf8, 0xe0, 0x07, 0x1f, 0x00, 0, 0]);
        format.msb_first = true;
        out.clear();
        format.convert_row(&[0xff0000], &mut out);
        assert_eq!(out, [0xf8, 0x00, 0, 0]);
    }
}
