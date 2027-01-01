mod chrome;
mod edit;
mod engine;
mod history;
mod organize;
mod icons;
mod ink;
mod pages;
mod reader;
mod recent;
mod ruztpi;
mod text;
mod view;
mod worker;
mod x;

use chrome::{tr, Chrome, Cmd, Hit, Part, ScrollBar, State, BAR};
use ruztpi_dialog::MessageBox;
use ruztpi_ui::State as _;
use ruztpi_ui::draw;
use draw::{Canvas, Fonts, Rect, DARK, FACE, LIGHT, LINE_H};
use edit::Kind;
use engine::{Error, PageSize};
use history::{History, Scratch};
use organize::{After, Ask, Purpose};
use ruztpi_dialog::{FileDialog, Outcome};
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    env, fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, Instant},
};
use pages::{Drawn, FlowKey, Frame, Mark};
use view::{Flow, Zoom, BACKGROUND, MARGIN};
use worker::{Done, Job, Key, Report, Source, Worker};
use x::{Res, Surface, X};
use x11rb::{
    connection::Connection,
    protocol::{xproto::*, Event},
};

/// Room for the taskbar and the window frame.
const DESKTOP: (i32, i32) = (20, 60);
const MAX_WIDTH: i32 = 820;
/// Still time after resizing before the page is drawn again.
const RESIZE_DELAY: Duration = Duration::from_millis(200);
const REPEAT_DELAY: Duration = Duration::from_millis(400);
const REPEAT_INTERVAL: Duration = Duration::from_millis(60);
/// Still time before pages are drawn while the scroll bar is dragged past many.
const SETTLE_DELAY: Duration = Duration::from_millis(120);
/// Still time before new annotations are written: the strokes of a word go together.
const MARK_DELAY: Duration = Duration::from_millis(1500);
const DOUBLE_CLICK: u32 = 400;
/// Pixels per scroll bar arrow.
const LINE: i32 = 32;
/// Page pixels kept for turning pages without waiting: about 32 MB.
const CACHE_PIXELS: usize = 8_000_000;
/// Pages whose text one search job reads.
const SEARCH_PAGES: usize = 8;
const PROMPT: (i32, i32) = (340, 112);
const PROMPT_FIELD: Rect = Rect { x: 12, y: 34, w: 316, h: 22 };
const PROMPT_OK: Rect = Rect { x: 80, y: 76, w: 80, h: 24 };
const PROMPT_CANCEL: Rect = Rect { x: 180, y: 76, w: 80, h: 24 };
const MATCH: u32 = 0xffe040;
const CURRENT_MATCH: u32 = 0xff8020;

struct Doc {
    /// The user's file.
    original: PathBuf,
    /// Its changed copies; `source` is the current one.
    history: History,
    source: Source,
    sizes: Vec<PageSize>,
    page: usize,
    rotate: u16,
    scroll: (i32, i32),
    cache: Vec<Drawn>,
    failed: Vec<(Key, String)>,
    /// Pages that take long to draw.
    heavy: HashSet<usize>,
    /// Different for every list of page sizes.
    revision: u64,
}

/// A new number for `Doc::revision`.
fn revision() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

impl Doc {
    fn size(&self, page: usize) -> PageSize {
        view::turned(self.sizes[page], self.rotate)
    }

    fn name(&self) -> String {
        file_name(&self.original)
    }

    fn cached(&self, key: Key) -> bool {
        self.cache.iter().any(|d| d.key == key && !d.stale)
    }
}

fn file_name(path: &Path) -> String {
    path.file_name().unwrap_or(path.as_os_str()).to_string_lossy().into_owned()
}

fn message(error: &Error) -> String {
    match error {
        Error::Password => tr("Kata sandi diperlukan", "A password is needed").into(),
        Error::Missing => tr(
            "mutool tidak ditemukan (Alpine: apk add mupdf-tools)",
            "mutool not found (Alpine: apk add mupdf-tools)",
        ).into(),
        Error::Interrupted | Error::Heavy => tr("Dihentikan", "Called off").into(),
        Error::Failed(text) => text.clone(),
    }
}

/// A search over the pages still to be read.
struct Seek {
    page: usize,
    forward: bool,
    tried: usize,
}

#[derive(Default)]
struct Search {
    query: String,
    /// Matches of every page read so far.
    found: HashMap<usize, Vec<[f32; 4]>>,
    current: Option<(usize, usize)>,
    seek: Option<Seek>,
}

struct Prompt {
    ask: Ask,
    text: String,
    held: Option<Rect>,
}

enum Dialog {
    File(Box<FileDialog>, Purpose),
    Prompt(Prompt),
    Unsaved(Box<MessageBox>, After),
    /// About, notes and errors: read and close.
    Info(Box<MessageBox>),
}

/// What the pointer drags or holds in the workspace.
#[derive(Clone)]
enum Grab {
    Page(i32, i32),
    /// The positions passed while a tool is held on the page.
    Draw(Vec<(i32, i32)>),
    Bar { vertical: bool, part: Part, offset: i32 },
}

/// Numbers of the pages as they should be on screen now.
struct Geometry {
    /// Resolution of the current page.
    dpi: f32,
    /// Size of all that can be scrolled.
    all: (i32, i32),
    /// Where the current page begins in that.
    start: i32,
    view: (i32, i32),
    across: bool,
    down: bool,
}

/// What the menus, buttons and status bar depend on: state, status texts, window size, hint.
type Frames = (State, [String; 4], (i32, i32), Option<&'static str>);

/// Something that waits until new annotations are written.
enum Later {
    Run(Cmd),
    Save(After),
}

struct App {
    x: X,
    fonts: Fonts,
    main: Surface,
    chrome: Chrome,
    worker: Worker,
    doc: Option<Doc>,
    /// A document asked for and not yet sent to the worker.
    opening: Option<Source>,
    /// The document being read by the worker or waiting for its password.
    loading: Option<PathBuf>,
    /// What went wrong, shown in the workspace or the status bar.
    error: Option<String>,
    notice: Option<String>,
    zoom: Zoom,
    search: Search,
    dialog: Option<(Surface, Dialog)>,
    grab: Option<Grab>,
    repeat_at: Option<Instant>,
    resize_at: Option<Instant>,
    click: (u32, i32, i32),
    fullscreen: bool,
    toolbar: bool,
    status: bool,
    busy: bool,
    title: String,
    running: bool,
    scratch: Scratch,
    /// A change or export not yet sent to the worker.
    pending: Option<Job>,
    /// What the worker is doing to the document, said in the status bar.
    working: Option<String>,
    tool: Option<Kind>,
    color: Cmd,
    size: Cmd,
    /// The picture the image tool places.
    picture: PathBuf,
    cross: bool,
    flow: RefCell<(Option<FlowKey>, Flow)>,
    frame: Option<Frame>,
    /// The reader scrolls towards the beginning.
    backwards: bool,
    /// New annotations, shown by this program until they are in the document.
    marks: Vec<Mark>,
    marks_at: Option<Instant>,
    later: Option<Later>,
    /// The worker writes annotations; that needs no hourglass.
    quiet: bool,
    settle_at: Option<Instant>,
    /// When to look whether a page takes too long.
    look_at: Option<Instant>,
    /// Something changed that has to be painted.
    dirty: bool,
    /// Only this part was painted since.
    wet: Option<Rect>,
    /// What the menus, buttons and status bar show; `None` after they were used.
    shown: Option<Frames>,
    /// The pointer was last over the pages.
    over_pages: bool,
}

impl App {
    fn new(argument: Option<&Path>) -> Res<Self> {
        let x = X::open()?;
        let mut fonts = Fonts::load();
        let size = (
            (x.screen.0 - DESKTOP.0).clamp(x::MIN_W, MAX_WIDTH),
            (x.screen.1 - DESKTOP.1).clamp(x::MIN_H, 1000),
        );
        let main = x.window(size.0, size.1, "Ruztpi PDF", &icons::app_icon(), None)?;
        let chrome = Chrome::new(&chrome::LAYOUT, &mut fonts);
        let scratch = Scratch::new();
        let worker = Worker::start(scratch.dir.clone())?;
        let mut app = App {
            x, fonts, main, chrome,
            worker,
            doc: None,
            opening: None,
            loading: None,
            error: None,
            notice: None,
            zoom: Zoom::Width,
            search: Search::default(),
            dialog: None,
            grab: None,
            repeat_at: None,
            resize_at: None,
            click: (0, 0, 0),
            fullscreen: false,
            toolbar: true,
            status: true,
            busy: false,
            title: String::new(),
            running: true,
            scratch,
            pending: None,
            working: None,
            tool: None,
            color: Cmd::Black,
            size: Cmd::Medium,
            picture: PathBuf::new(),
            cross: false,
            flow: RefCell::default(),
            frame: None,
            backwards: false,
            marks: Vec::new(),
            marks_at: None,
            later: None,
            quiet: false,
            settle_at: None,
            look_at: None,
            dirty: true,
            wet: None,
            shown: None,
            over_pages: false,
        };
        if let Some(path) = argument {
            app.open(path);
        }
        Ok(app)
    }

    fn open(&mut self, path: &Path) {
        self.error = None;
        self.notice = None;
        // MuPDF would take a relative name that starts with "-" for an option.
        match fs::canonicalize(path) {
            Ok(path) if path.is_file() => {
                self.loading = Some(path.clone());
                self.opening = Some(Source { path, password: String::new() });
            }
            result => {
                let why = result.err().map_or_else(|| "not a regular file".into(), |e| e.to_string());
                self.fail(path, &why);
            }
        }
    }

    fn fail(&mut self, path: &Path, why: &str) {
        self.close_document();
        self.loading = None;
        let title = tr("Tidak dapat membuka", "Cannot open");
        eprintln!("rpdf: {}: {why}", path.display());
        self.error = Some(format!("{title} {}\n{why}", file_name(path)));
    }

    fn close_document(&mut self) {
        if let Some(doc) = self.doc.take() {
            recent::remember(&doc.original, doc.page);
        }
        self.tool = None;
        self.search = Search::default();
        self.grab = None;
        self.marks.clear();
        self.marks_at = None;
        self.later = None;
    }

    fn modified(&self) -> bool {
        self.doc.as_ref().is_some_and(|d| d.history.modified()) || !self.marks.is_empty()
    }

    fn state(&self) -> State {
        let doc = self.doc.as_ref();
        State {
            document: doc.is_some(),
            first: doc.is_some_and(|d| d.page == 0),
            last: doc.is_some_and(|d| d.page + 1 >= d.sizes.len()),
            searched: doc.is_some() && !self.search.query.is_empty(),
            fit_width: self.zoom == Zoom::Width,
            fit_page: self.zoom == Zoom::Page,
            actual: self.zoom == Zoom::Fixed(1.0),
            toolbar: self.toolbar,
            status: self.status,
            undo: doc.is_some_and(|d| d.history.can_undo()) || !self.marks.is_empty(),
            redo: doc.is_some_and(|d| d.history.can_redo()),
            modified: self.modified(),
            protected: doc.is_some_and(|d| !d.source.password.is_empty()),
            tool: self.tool.map(Cmd::Tool),
            color: self.color,
            size: self.size,
        }
    }

    /// Area for the page and its scroll bars.
    fn area(&self) -> Rect {
        let (w, h) = (self.main.canvas.w, self.main.canvas.h);
        if self.fullscreen {
            return Rect::new(0, 0, w, h);
        }
        let r = Chrome::workspace(w, h, &self.state());
        Rect::new(r.x + 2, r.y + 2, (r.w - 4).max(1), (r.h - 4).max(1))
    }

    /// Keeps the position within its limits after something else has changed.
    fn stay(&mut self) {
        if let Some((x, y)) = self.doc.as_ref().map(|d| d.scroll) {
            self.clamp_to(x, y);
        }
    }

    fn pan(&mut self, dx: i32, dy: i32) {
        if let Some(&(x, y)) = self.doc.as_ref().map(|d| &d.scroll) {
            if dy != 0 {
                self.backwards = dy < 0;
            }
            self.scroll_to(x + dx, y + dy);
        }
    }

    /// Shows a page, at its top or at its bottom.
    fn go(&mut self, page: usize, bottom: bool) {
        let Some(doc) = &mut self.doc else { return };
        let page = page.min(doc.sizes.len() - 1);
        if page == doc.page {
            return;
        }
        self.backwards = page < doc.page;
        doc.page = page;
        doc.failed.clear();
        self.notice = None;
        self.grab = None;
        let x = doc.scroll.0;
        self.clamp_to(x, if bottom { i32::MAX / 2 } else { 0 });
    }

    /// Scrolls down or up. When pages are shown one at a time, it turns them at their ends.
    fn advance(&mut self, dy: i32) {
        if !self.single() {
            return self.pan(0, dy);
        }
        let (Some(g), Some(doc)) = (self.geometry(), &self.doc) else { return };
        let (page, last) = (doc.page, doc.sizes.len() - 1);
        let at = doc.scroll.1;
        if dy > 0 && at >= g.all.1 - g.view.1 {
            if page < last {
                self.go(page + 1, false);
            }
        } else if dy < 0 && at <= 0 {
            if page > 0 {
                self.go(page - 1, true);
            }
        } else {
            self.pan(0, dy);
        }
    }

    fn set_zoom(&mut self, zoom: Zoom) {
        let before = self.geometry().map(|g| g.dpi);
        self.zoom = zoom;
        // Keep roughly the same spot at the top left.
        if let (Some(before), Some(after), Some(doc)) = (before, self.geometry().map(|g| g.dpi), &self.doc) {
            let scale = |v: i32| (v as f32 * after / before).round() as i32;
            let (x, y) = doc.scroll;
            self.scroll_to(scale(x), scale(y));
        }
    }

    fn rotate(&mut self, degrees: u16) {
        if let Some(doc) = &mut self.doc {
            doc.rotate = (doc.rotate + degrees) % 360;
            doc.scroll = (0, 0);
            doc.failed.clear();
        }
    }

    fn find(&mut self, query: String) {
        let Some(doc) = &self.doc else { return };
        self.search = Search {
            query,
            seek: Some(Seek { page: doc.page, forward: true, tried: 0 }),
            ..Default::default()
        };
        self.notice = None;
        self.seek();
    }

    fn find_next(&mut self, forward: bool) {
        let Some(doc) = &self.doc else { return };
        let (page, pages) = (doc.page, doc.sizes.len());
        if self.search.query.is_empty() || self.search.seek.is_some() {
            return;
        }
        self.notice = None;
        let mut start = page;
        if let Some((p, i)) = self.search.current.filter(|c| c.0 == page) {
            let count = self.search.found.get(&p).map_or(0, Vec::len);
            let next = if forward { i + 1 } else { i.wrapping_sub(1) };
            if next < count {
                self.search.current = Some((p, next));
                self.show_match();
                return;
            }
            start = if forward { (page + 1) % pages } else { (page + pages - 1) % pages };
        }
        self.search.seek = Some(Seek { page: start, forward, tried: 0 });
        self.seek();
    }

    /// Carries the search on as far as the pages already read allow.
    fn seek(&mut self) {
        let Some(doc) = &self.doc else { return };
        let pages = doc.sizes.len();
        let Some(seek) = &mut self.search.seek else { return };
        while let Some(boxes) = self.search.found.get(&seek.page) {
            if !boxes.is_empty() {
                let i = if seek.forward { 0 } else { boxes.len() - 1 };
                let page = seek.page;
                self.search.current = Some((page, i));
                self.search.seek = None;
                self.notice = None;
                self.go(page, false);
                self.show_match();
                return;
            }
            seek.tried += 1;
            if seek.tried >= pages {
                self.search.seek = None;
                self.search.current = None;
                let not_found = tr("Tidak ditemukan", "Not found");
                self.notice = Some(format!("{not_found}: {}", self.search.query));
                return;
            }
            seek.page = (seek.page + if seek.forward { 1 } else { pages - 1 }) % pages;
        }
        self.notice = Some(format!("{} {} / {pages}...", tr("Mencari di halaman", "Searching page"), seek.page + 1));
    }

    /// Scrolls so that the current match can be seen.
    fn show_match(&mut self) {
        let (Some(g), Some(doc), Some((page, i))) = (self.geometry(), &self.doc, self.search.current) else {
            return;
        };
        let Some(&found) = self.search.found.get(&page).and_then(|b| b.get(i)) else { return };
        let b = view::turn_box(found, doc.sizes[page], doc.rotate);
        let at = |v: f32| (v * g.dpi / 72.0) as i32 + MARGIN;
        let axis = |low: i32, high: i32, scroll: i32, view: i32| {
            if low >= scroll && high <= scroll + view { scroll } else { low - view / 3 }
        };
        let (sx, sy) = doc.scroll;
        self.scroll_to(
            axis(at(b[0]), at(b[2]), sx, g.view.0),
            axis(at(b[1]), at(b[3]), sy, g.view.1),
        );
    }

    fn set_fullscreen(&mut self, on: bool) -> Res<()> {
        self.fullscreen = on;
        self.chrome.close();
        self.grab = None;
        self.x.set_fullscreen(self.main.win, on)?;
        Ok(())
    }

    fn show_dialog(&mut self, dialog: Dialog, size: (i32, i32), title: &str) -> Res<()> {
        self.close_dialog()?;
        let surface = self.x.window(size.0, size.1, title, &icons::app_icon(), Some(self.main.win))?;
        self.dialog = Some((surface, dialog));
        self.grab = None;
        self.chrome.leave();
        Ok(())
    }

    fn take_dialog(&mut self) -> Res<Option<Dialog>> {
        self.repeat_at = None;
        let Some((surface, dialog)) = self.dialog.take() else { return Ok(None) };
        self.x.conn.destroy_window(surface.win)?;
        Ok(Some(dialog))
    }

    fn close_dialog(&mut self) -> Res<()> {
        self.take_dialog().map(drop)
    }

    fn prompt(&mut self, ask: Ask, title: &str) -> Res<()> {
        let page = self.doc.as_ref().map_or(1, |d| d.page + 1);
        let text = match ask {
            Ask::Find => self.search.query.clone(),
            Ask::Delete | Ask::Extract => page.to_string(),
            _ => String::new(),
        };
        self.show_dialog(Dialog::Prompt(Prompt { ask, text, held: None }), PROMPT, title)
    }

    fn answer(&mut self, ask: Ask, text: String) {
        match ask {
            Ask::Find if !text.is_empty() => self.find(text),
            Ask::GoTo => {
                if let Ok(page) = text.trim().parse::<usize>() {
                    self.go(page.saturating_sub(1), false);
                }
            }
            Ask::Password => {
                if let Some(path) = self.loading.clone() {
                    self.opening = Some(Source { path, password: text });
                }
            }
            _ => {
                if let Err(error) = self.answer_change(ask, text) {
                    eprintln!("rpdf: {error}");
                }
            }
        }
    }

    fn cancel(&mut self) -> Res<()> {
        if let Some((_, Dialog::Prompt(Prompt { ask: Ask::Password, .. }))) = &self.dialog {
            if let Some(path) = self.loading.clone() {
                self.fail(&path, &message(&Error::Password));
            }
        }
        self.close_dialog()
    }

    fn run(&mut self, cmd: Cmd) -> Res<()> {
        if !self.state().enabled(cmd) {
            return Ok(());
        }
        let page = self.doc.as_ref().map_or(0, |d| d.page);
        match cmd {
            Cmd::Open => self.choose_open()?,
            Cmd::Previous => self.go(page.saturating_sub(1), false),
            Cmd::Next => self.go(page + 1, false),
            Cmd::First => self.go(0, false),
            Cmd::Last => self.go(usize::MAX, false),
            Cmd::GoTo => self.prompt(Ask::GoTo, tr("Ke halaman", "Go to page"))?,
            Cmd::Find => self.prompt(Ask::Find, tr("Cari teks", "Find text"))?,
            Cmd::FindNext => self.find_next(true),
            Cmd::FindPrevious => self.find_next(false),
            Cmd::Exit => self.leave(After::Exit)?,
            Cmd::ZoomIn | Cmd::ZoomOut => {
                if let Some(g) = self.geometry() {
                    self.set_zoom(view::step(g.dpi, cmd == Cmd::ZoomIn));
                }
            }
            Cmd::Actual => self.set_zoom(Zoom::Fixed(1.0)),
            Cmd::FitWidth => self.set_zoom(Zoom::Width),
            Cmd::FitPage => self.set_zoom(Zoom::Page),
            Cmd::FullScreen => self.set_fullscreen(!self.fullscreen)?,
            Cmd::Toolbar => self.toolbar = !self.toolbar,
            Cmd::StatusBar => self.status = !self.status,
            Cmd::RotateLeft => self.rotate(270),
            Cmd::RotateRight => self.rotate(90),
            Cmd::About => {
                let lines = [
                    "Ruztpi PDF",
                    concat!("rpdf ", env!("CARGO_PKG_VERSION")),
                    tr("Halaman digambar oleh MuPDF (mutool)", "Pages are drawn by MuPDF (mutool)"),
                    tr("Lisensi MIT", "MIT license"),
                ];
                let about = MessageBox::about(tr("Tentang rpdf", "About rpdf"), &lines, &icons::app_icon());
                let size = about.size();
                self.show_dialog(Dialog::Info(Box::new(about)), size, tr("Tentang rpdf", "About rpdf"))?;
            }
            Cmd::Black | Cmd::Red | Cmd::Blue => self.color = cmd,
            Cmd::Small | Cmd::Medium | Cmd::Large => self.size = cmd,
            Cmd::Save | Cmd::SaveAs | Cmd::SaveSmall | Cmd::ExportImage | Cmd::ExportText | Cmd::SetPassword
            | Cmd::RemovePassword | Cmd::Undo | Cmd::Redo | Cmd::PageLeft | Cmd::PageRight | Cmd::DeletePages
            | Cmd::MoveUp | Cmd::MoveDown | Cmd::MoveTo | Cmd::BlankPage | Cmd::InsertFile | Cmd::AppendFile
            | Cmd::Extract | Cmd::Split | Cmd::Tool(_) | Cmd::ReadNotes | Cmd::ClearAnnotations => {
                self.organize(cmd)?;
            }
        }
        Ok(())
    }

    fn key(&mut self, key: &KeyPressEvent) -> Res<()> {
        let symbol = self.x.symbol(key);
        let has = |m: ModMask| u16::from(key.state) & u16::from(m) != 0;
        let (shift, ctrl, alt) = (has(ModMask::SHIFT), has(ModMask::CONTROL), has(ModMask::M1));
        if !self.fullscreen {
            match self.chrome.key(&self.state(), symbol, alt) {
                Hit::Outside => {}
                Hit::Used => return Ok(()),
                Hit::Run(cmd) => return self.run(cmd),
            }
        }
        if alt {
            return Ok(());
        }
        if ctrl {
            return match symbol {
                0x6f | 0x4f => self.run(Cmd::Open),
                0x66 | 0x46 => self.run(Cmd::Find),
                0x67 | 0x47 => self.run(Cmd::GoTo),
                0x71 | 0x51 => self.run(Cmd::Exit),
                0x2b | 0x3d => self.run(Cmd::ZoomIn),
                0x2d => self.run(Cmd::ZoomOut),
                0x73 | 0x53 if shift => self.run(Cmd::SaveAs),
                0x73 | 0x53 => self.run(Cmd::Save),
                0x7a | 0x5a => self.run(Cmd::Undo),
                0x79 | 0x59 => self.run(Cmd::Redo),
                0x6c | 0x4c => self.run(Cmd::PageLeft),
                0x72 | 0x52 => self.run(Cmd::PageRight),
                _ => Ok(()),
            };
        }
        let Some(g) = self.geometry() else {
            return match symbol {
                0x71 | 0x51 => self.run(Cmd::Exit),
                0xffc8 => self.run(Cmd::FullScreen),
                0xff1b if self.fullscreen => self.set_fullscreen(false),
                _ => Ok(()),
            };
        };
        let screenful = (g.view.1 - LINE).max(LINE);
        let wide = g.all.0 > g.view.0;
        let across = self.doc.as_ref().map_or(0, |d| d.scroll.0);
        match symbol {
            0xff51 if wide => self.pan(-2 * LINE, 0),
            0xff53 if wide => self.pan(2 * LINE, 0),
            0xff51 => self.run(Cmd::Previous)?,
            0xff53 => self.run(Cmd::Next)?,
            0xff52 => self.advance(-2 * LINE),
            0xff54 => self.advance(2 * LINE),
            0xff55 | 0xff08 => self.advance(-screenful),
            0x20 if shift => self.advance(-screenful),
            0xff56 | 0x20 => self.advance(screenful),
            0xff50 if !self.single() => self.scroll_to(across, i32::MIN / 2),
            0xff57 if !self.single() => self.scroll_to(across, i32::MAX / 2),
            0xff50 => self.run(Cmd::First)?,
            0xff57 => self.run(Cmd::Last)?,
            0x2b | 0x3d => self.run(Cmd::ZoomIn)?,
            0x2d => self.run(Cmd::ZoomOut)?,
            0x31 => self.run(Cmd::Actual)?,
            0x77 | 0x57 => self.run(Cmd::FitWidth)?,
            0x66 | 0x46 => self.run(Cmd::FitPage)?,
            0x6c | 0x4c => self.run(Cmd::RotateLeft)?,
            0x72 | 0x52 => self.run(Cmd::RotateRight)?,
            0x2f => self.run(Cmd::Find)?,
            0xffc0 if shift => self.run(Cmd::FindPrevious)?,
            0xffc0 => self.run(Cmd::FindNext)?,
            0xffc8 => self.run(Cmd::FullScreen)?,
            0xff1b if self.tool.is_some() => self.tool = None,
            0xffff => self.run(Cmd::DeletePages)?,
            0xff1b if !self.search.query.is_empty() => {
                self.search = Search::default();
                self.notice = None;
            }
            0xff1b if self.fullscreen => self.set_fullscreen(false)?,
            0x71 | 0x51 => self.run(Cmd::Exit)?,
            _ => {
                let kind = match char::from_u32(symbol).map(|c| c.to_ascii_lowercase()) {
                    Some('t') => Kind::Text,
                    Some('n') => Kind::Note,
                    Some('g') => Kind::Image,
                    Some('s') => Kind::Highlight,
                    Some('u') => Kind::Underline,
                    Some('d') => Kind::StrikeOut,
                    Some('p') => Kind::Ink,
                    Some('i') => Kind::Line,
                    Some('a') => Kind::Arrow,
                    Some('k') => Kind::Box,
                    Some('e') => Kind::Ellipse,
                    Some('x') => Kind::Cover,
                    _ => return Ok(()),
                };
                self.run(Cmd::Tool(kind))?;
            }
        }
        Ok(())
    }

    fn is_double(&mut self, e: &ButtonPressEvent) -> bool {
        let (x, y) = (i32::from(e.event_x), i32::from(e.event_y));
        let (time, px, py) = self.click;
        let double = e.time.wrapping_sub(time) < DOUBLE_CLICK && (x - px).abs() < 4 && (y - py).abs() < 4;
        // A third click starts over.
        self.click = if double { (0, i32::MIN / 2, 0) } else { (e.time, x, y) };
        double
    }

    fn scroll_bar(&self, vertical: bool) -> Option<ScrollBar> {
        let g = self.geometry()?;
        if !(if vertical { g.down } else { g.across }) {
            return None;
        }
        let area = self.area();
        let (x, y) = self.doc.as_ref()?.scroll;
        Some(if vertical {
            let rect = Rect::new(area.x + g.view.0, area.y, BAR, g.view.1);
            ScrollBar { rect, vertical, total: g.all.1, page: g.view.1, pos: g.start + y }
        } else {
            let rect = Rect::new(area.x, area.y + g.view.1, g.view.0, BAR);
            ScrollBar { rect, vertical, total: g.all.0, page: g.view.0, pos: x }
        })
    }

    fn scroll_bar_to(&mut self, vertical: bool, to: i32) {
        let to = if vertical { to - self.geometry().map_or(0, |g| g.start) } else { to };
        if let Some(&(x, y)) = self.doc.as_ref().map(|d| &d.scroll) {
            if vertical {
                self.backwards = to < y;
                if matches!(self.grab, Some(Grab::Bar { part: Part::Thumb, .. })) {
                    self.settle_at = Some(Instant::now() + SETTLE_DELAY);
                }
            }
            if vertical { self.scroll_to(x, to) } else { self.scroll_to(to, y) }
        }
    }

    fn press(&mut self, e: &ButtonPressEvent) -> Res<()> {
        let (x, y) = (i32::from(e.event_x), i32::from(e.event_y));
        match e.detail {
            1 => {}
            4..=7 if self.chrome.open.is_none() => {
                let has = |m: ModMask| u16::from(e.state) & u16::from(m) != 0;
                let step = if e.detail % 2 == 1 { 3 * LINE } else { -3 * LINE };
                if has(ModMask::CONTROL) {
                    return self.run(if step > 0 { Cmd::ZoomOut } else { Cmd::ZoomIn });
                }
                if e.detail > 5 || has(ModMask::SHIFT) {
                    self.pan(step, 0);
                } else {
                    self.advance(step);
                }
                return Ok(());
            }
            _ => return Ok(()),
        }
        if !self.fullscreen {
            let state = self.state();
            if self.chrome.press(&mut self.fonts, &state, self.main.canvas.w, x, y) == Hit::Used {
                return Ok(());
            }
        }
        for vertical in [false, true] {
            let Some(bar) = self.scroll_bar(vertical) else { continue };
            if let Some(part) = bar.hit(x, y) {
                self.grab = Some(Grab::Bar { vertical, part, offset: bar.grab(x, y) });
                self.scroll_bar_to(vertical, bar.stepped(part, LINE));
                self.repeat_at = Some(Instant::now() + REPEAT_DELAY);
                return Ok(());
            }
        }
        if self.tool.is_some() && self.area().contains(x, y) && self.focus(x, y) {
            self.grab = Some(Grab::Draw(vec![(x, y)]));
            return Ok(());
        }
        if self.area().contains(x, y) {
            if self.is_double(e) {
                return self.run(Cmd::FullScreen);
            }
            self.grab = Some(Grab::Page(x, y));
        }
        Ok(())
    }

    fn motion(&mut self, x: i32, y: i32) {
        if let Some(Grab::Draw(path)) = &mut self.grab {
            let last = path.last().copied().unwrap_or((x, y));
            if last == (x, y) || path.len() >= 20_000 {
                return;
            }
            path.push((x, y));
            if self.tool == Some(Kind::Ink) {
                self.extend_stroke(last, (x, y));
            } else {
                self.dirty = true;
            }
            return;
        }
        match self.grab.clone() {
            Some(Grab::Page(px, py)) => {
                self.pan(px - x, py - y);
                self.grab = Some(Grab::Page(x, y));
            }
            Some(Grab::Bar { vertical, part: Part::Thumb, offset }) => {
                if let Some(bar) = self.scroll_bar(vertical) {
                    self.scroll_bar_to(vertical, bar.dragged(x, y, offset));
                }
            }
            Some(_) => {}
            None if !self.fullscreen => {
                let state = self.state();
                self.chrome.motion(&mut self.fonts, &state, self.main.canvas.w, x, y);
            }
            None => {}
        }
    }

    fn release(&mut self, x: i32, y: i32) -> Res<()> {
        self.repeat_at = None;
        if let Some(grab) = self.grab.take() {
            if let Grab::Draw(mut path) = grab {
                path.push((x, y));
                self.drawn(&path)?;
            }
            return Ok(());
        }
        if self.fullscreen {
            return Ok(());
        }
        let state = self.state();
        match self.chrome.release(&mut self.fonts, &state, self.main.canvas.w, x, y) {
            Hit::Run(cmd) => self.run(cmd),
            _ => Ok(()),
        }
    }

    fn dialog_event(&mut self, event: &Event) -> Res<()> {
        let double = match event {
            Event::ButtonPress(e) if e.detail == 1 => self.is_double(e),
            _ => false,
        };
        let symbol = match event {
            Event::KeyPress(e) => self.x.symbol(e),
            _ => 0,
        };
        let Some((surface, dialog)) = &mut self.dialog else { return Ok(()) };
        let mut outcome = Outcome::Stay;
        let mut answered = None;
        let mut replied = None;
        let held = |state: KeyButMask, mask: KeyButMask| u16::from(state) & u16::from(mask) != 0;
        let ctrl_or_alt = |state: KeyButMask| held(state, KeyButMask::CONTROL | KeyButMask::MOD1);
        match (event, dialog) {
            (Event::Expose(_), _) => surface.expose(),
            (Event::ClientMessage(_), _) => outcome = Outcome::Cancel,
            (Event::KeyPress(e), Dialog::File(d, _)) => {
                let ctrl = ctrl_or_alt(e.state);
                let typed = if ctrl { symbol } else { self.x.typed_symbol(e) };
                outcome = d.key_with(typed, ctrl, held(e.state, KeyButMask::SHIFT));
            }
            (Event::KeyPress(e), Dialog::Prompt(p)) => {
                let ctrl = ctrl_or_alt(e.state);
                match symbol {
                    0xff1b => outcome = Outcome::Cancel,
                    0xff0d => answered = Some((p.ask.clone(), std::mem::take(&mut p.text))),
                    0xff08 => {
                        p.text.pop();
                    }
                    0x75 if ctrl => p.text.clear(),
                    _ if ctrl => {}
                    _ if p.text.chars().count() < 200 => p.text.push_str(&typed(self.x.typed_symbol(e))),
                    _ => {}
                }
            }
            (Event::KeyPress(_), Dialog::Unsaved(b, _) | Dialog::Info(b)) => replied = b.key(symbol),
            (Event::ButtonPress(e), Dialog::File(d, _)) => match e.detail {
                1 => {
                    outcome = d.press_with(
                        e.event_x.into(), e.event_y.into(), double,
                        held(e.state, KeyButMask::CONTROL), held(e.state, KeyButMask::SHIFT),
                    );
                    self.repeat_at = Some(Instant::now() + REPEAT_DELAY);
                }
                4 | 5 => d.wheel(e.detail == 5),
                _ => {}
            },
            (Event::ButtonPress(e), Dialog::Prompt(p)) if e.detail == 1 => {
                let (x, y) = (e.event_x.into(), e.event_y.into());
                p.held = [PROMPT_OK, PROMPT_CANCEL].into_iter().find(|r| r.contains(x, y));
            }
            (Event::ButtonPress(e), Dialog::Unsaved(b, _) | Dialog::Info(b)) if e.detail == 1 => {
                b.press(e.event_x.into(), e.event_y.into());
            }
            (Event::MotionNotify(e), Dialog::File(d, _)) => d.motion(e.event_x.into(), e.event_y.into()),
            (Event::ButtonRelease(e), dialog) if e.detail == 1 => {
                self.repeat_at = None;
                let (x, y) = (e.event_x.into(), e.event_y.into());
                match dialog {
                    Dialog::File(d, _) => outcome = d.release(x, y),
                    Dialog::Prompt(p) => match p.held.take().filter(|r| r.contains(x, y)) {
                        Some(PROMPT_OK) => answered = Some((p.ask.clone(), std::mem::take(&mut p.text))),
                        Some(_) => outcome = Outcome::Cancel,
                        None => {}
                    },
                    Dialog::Unsaved(b, _) | Dialog::Info(b) => replied = b.release(x, y),
                }
            }
            _ => {}
        }
        if let Some((ask, text)) = answered {
            self.close_dialog()?;
            self.answer(ask, text);
            return Ok(());
        }
        if let Some(answer) = replied {
            if let Some(Dialog::Unsaved(_, after)) = self.take_dialog()? {
                self.answered_unsaved(answer, after);
            }
            return Ok(());
        }
        match outcome {
            Outcome::Stay => Ok(()),
            Outcome::Cancel => self.cancel(),
            Outcome::Accept(path) => match self.take_dialog()? {
                Some(Dialog::File(d, purpose)) => {
                    let all = d.chosen().to_vec();
                    self.chosen(purpose, path, all)
                }
                _ => Ok(()),
            },
        }
    }

    fn event(&mut self, event: Event) -> Res<()> {
        let window = match &event {
            Event::KeyPress(e) => e.event,
            Event::ButtonPress(e) | Event::ButtonRelease(e) => e.event,
            Event::MotionNotify(e) => e.event,
            Event::LeaveNotify(e) => e.event,
            Event::Expose(e) => e.window,
            Event::ConfigureNotify(e) => e.window,
            Event::ClientMessage(e) if e.data.as_data32()[0] == self.x.a.WM_DELETE_WINDOW => e.window,
            Event::MappingNotify(_) => return self.x.load_keys(),
            // Another window covered a part of what was to be moved.
            Event::GraphicsExposure(e) if e.drawable == self.main.win => {
                self.main.expose();
                self.dirty = true;
                return Ok(());
            }
            // For example a window that vanished while a request was on its way.
            Event::Error(e) => {
                eprintln!("rpdf: X11 {:?}", e.error_kind);
                return Ok(());
            }
            _ => return Ok(()),
        };
        // Moving over the pages or drawing with the pen does not change the rest of the window.
        if let (Event::MotionNotify(e), None) = (&event, &self.dialog) {
            let (x, y) = (e.event_x.into(), e.event_y.into());
            let over = self.area().contains(x, y) && self.chrome.open.is_none();
            let idle = over && std::mem::replace(&mut self.over_pages, over) && self.grab.is_none();
            self.over_pages = over;
            if !idle && !matches!(self.grab, Some(Grab::Draw(_))) {
                self.dirty = true;
            }
        } else {
            self.dirty = true;
        }
        let wheel = matches!(&event, Event::ButtonPress(e) if (4..=7).contains(&e.detail));
        let drag = matches!(event, Event::MotionNotify(_)) && self.grab.is_some();
        if !wheel && !drag && !matches!(event, Event::Expose(_)) {
            self.shown = None;
        }
        if window != self.main.win {
            if self.dialog.as_ref().is_some_and(|d| d.0.win == window) {
                return self.dialog_event(&event);
            }
            return Ok(());
        }
        match event {
            Event::Expose(_) => self.main.expose(),
            Event::ConfigureNotify(e) => {
                let (w, h) = (i32::from(e.width), i32::from(e.height));
                if (w, h) != (self.main.canvas.w, self.main.canvas.h) {
                    self.main.canvas = Canvas::new(w, h);
                    self.resize_at = Some(Instant::now() + RESIZE_DELAY);
                    self.stay();
                }
            }
            // The main window waits while a dialog is open.
            _ if self.dialog.is_some() => {
                if let (Event::ButtonPress(_), Some((dialog, _))) = (&event, &self.dialog) {
                    let raise = ConfigureWindowAux::new().stack_mode(StackMode::ABOVE);
                    self.x.conn.configure_window(dialog.win, &raise)?;
                }
            }
            Event::ClientMessage(_) => self.leave(After::Exit)?,
            Event::KeyPress(e) => self.key(&e)?,
            Event::ButtonPress(e) => self.press(&e)?,
            Event::MotionNotify(e) => self.motion(e.event_x.into(), e.event_y.into()),
            Event::ButtonRelease(e) if e.detail == 1 => self.release(e.event_x.into(), e.event_y.into())?,
            Event::LeaveNotify(_) => self.chrome.leave(),
            _ => {}
        }
        Ok(())
    }

    /// Takes in what the worker has finished.
    fn collect(&mut self) -> Res<()> {
        let Some(done) = self.worker.finished() else { return Ok(()) };
        self.dirty = true;
        let current = self.doc.as_ref().map(|d| d.source.path.clone());
        match done {
            // Another document was asked for meanwhile.
            Done::Open(source, _) if self.loading.as_ref() != Some(&source.path) || self.opening.is_some() => {}
            Done::Open(source, Ok(sizes)) => {
                self.close_document();
                self.loading = None;
                self.notice = None;
                let page = recent::page(&source.path).unwrap_or(0).min(sizes.len() - 1);
                self.doc = Some(Doc {
                    original: source.path.clone(),
                    history: History::new(source.path.clone(), source.password.clone()),
                    source, sizes, page, rotate: 0, scroll: (0, 0), cache: Vec::new(),
                    failed: Vec::new(), heavy: HashSet::new(), revision: revision(),
                });
                if page > 0 {
                    let resumed = tr("Dilanjutkan di halaman", "Resumed at page");
                    self.notice = Some(format!("{resumed} {}", page + 1));
                }
            }
            Done::Open(source, Err(Error::Password)) => {
                if !source.password.is_empty() {
                    self.notice = Some(tr("Kata sandi salah", "Wrong password").into());
                }
                let title = if source.password.is_empty() {
                    tr("Kata sandi", "Password")
                } else {
                    tr("Kata sandi salah, coba lagi", "Wrong password, try again")
                };
                self.prompt(Ask::Password, title)?;
            }
            Done::Open(source, Err(error)) => self.fail(&source.path, &message(&error)),
            Done::Version(change, version, result) => self.changed(change, version, result),
            Done::Task(report, result) => {
                self.working = None;
                match (report, result) {
                    (Report::Status, Ok(text)) => self.notice = Some(text),
                    (Report::Notes, Ok(text)) => {
                        let title = tr("Catatan di halaman ini", "Notes on this page");
                        let none = tr("Tidak ada catatan di halaman ini.", "There are no notes on this page.");
                        self.inform(title, if text.is_empty() { none } else { &text });
                    }
                    (_, Err(error)) => {
                        let title = tr("Gagal", "Failed");
                        let why = message(&error);
                        eprintln!("rpdf: {why}");
                        self.inform(title, &why);
                    }
                }
            }
            Done::Render(source, key, result) => {
                if current.as_ref() != Some(&source.path) {
                    return Ok(());
                }
                match result {
                    Ok(bitmap) => self.store(key, bitmap),
                    Err(Error::Interrupted) => {}
                    Err(Error::Heavy) => {
                        if let Some(doc) = &mut self.doc {
                            doc.heavy.insert(key.page);
                        }
                    }
                    Err(error) => {
                        eprintln!("rpdf: page {}: {}", key.page + 1, message(&error));
                        if let Some(doc) = &mut self.doc {
                            doc.failed.push((key, message(&error)));
                        }
                    }
                }
            }
            Done::Text(source, first, count, result) => {
                if current.as_ref() != Some(&source.path) || self.search.query.is_empty() {
                    return Ok(());
                }
                match result {
                    Ok(pages) => {
                        for i in 0..count {
                            let boxes = pages.get(i).map_or_else(Vec::new, |l| engine::find(l, &self.search.query));
                            self.search.found.insert(first + i, boxes);
                        }
                        self.seek();
                    }
                    Err(error) => {
                        self.search = Search::default();
                        self.notice = Some(message(&error));
                    }
                }
            }
        }
        Ok(())
    }

    /// Gives the idle worker the most urgent thing to do.
    fn pump(&mut self) {
        self.look_at = None;
        if self.worker.busy {
            // Something more urgent does not wait for a page that takes long.
            let urgent = self.opening.is_some() || self.pending.is_some();
            if urgent {
                self.look_at = self.worker.call_off(|_| false);
            } else if self.settle_at.is_none() && self.missing(false).is_some() {
                let (pieces, now) = self.pieces();
                self.look_at = self.worker.call_off(|key| pieces[..now].iter().any(|p| p.key == key));
            }
            return;
        }
        if let Some(source) = self.opening.take() {
            self.worker.send(Job::Open(source));
            return;
        }
        if self.loading.is_some() {
            return;
        }
        if let Some(job) = self.pending.take() {
            self.worker.send(job);
            return;
        }
        if self.resize_at.is_some() || self.settle_at.is_some() || self.working.is_some() {
            return;
        }
        let missing = self.missing(false);
        let Some(doc) = &self.doc else { return };
        let pages = doc.sizes.len();
        if let Some(piece) = missing {
            self.worker.send(Job::Render(doc.source.clone(), piece));
            return;
        }
        if let Some(seek) = &self.search.seek {
            let (first, count) = if seek.forward {
                (seek.page, SEARCH_PAGES.min(pages - seek.page))
            } else {
                let first = seek.page.saturating_sub(SEARCH_PAGES - 1);
                (first, seek.page - first + 1)
            };
            self.worker.send(Job::Text(doc.source.clone(), first, count));
            return;
        }
        if !self.search.query.is_empty() && !self.search.found.contains_key(&doc.page) {
            self.worker.send(Job::Text(doc.source.clone(), doc.page, 1));
            return;
        }
        if let Some(piece) = self.missing(true) {
            self.worker.send(Job::Render(doc.source.clone(), piece));
        }
    }

    /// The window title and the hourglass follow what is on screen.
    fn follow(&mut self) -> Res<()> {
        let title = self.doc.as_ref().map_or_else(
            || "Ruztpi PDF".to_string(),
            |d| format!("{}{} - Ruztpi PDF", if self.modified() { "*" } else { "" }, d.name()),
        );
        if title != self.title {
            self.x.set_title(self.main.win, &title)?;
            self.title = title;
        }
        let waiting = self.missing(false).is_some();
        let busy = waiting || self.working.is_some() && !self.quiet || self.loading.is_some() && self.dialog.is_none();
        let cross = self.tool.is_some();
        if (busy, cross) != (self.busy, self.cross) {
            self.x.set_pointer(self.main.win, busy, cross)?;
            (self.busy, self.cross) = (busy, cross);
        }
        Ok(())
    }

    fn draw(&mut self) {
        let area = self.area();
        let state = self.state();
        let geometry = self.geometry();
        let bars = [self.scroll_bar(false), self.scroll_bar(true)];
        // Menus and buttons cost more than a page to paint, so they are left alone if possible.
        let now = (state, self.status_texts(), (self.main.canvas.w, self.main.canvas.h), self.chrome.hint());
        let frame = self.fullscreen || self.chrome.open.is_some() || self.shown.as_ref() != Some(&now);
        if frame && !self.fullscreen {
            self.main.canvas.field(Rect::new(area.x - 2, area.y - 2, area.w + 4, area.h + 4), FACE);
        }
        if self.doc.is_some() {
            self.paint_pages();
        } else {
            let c = &mut self.main.canvas;
            c.fill(area, if self.fullscreen { DARK } else { BACKGROUND });
            if self.loading.is_some() {
                panel(c, &mut self.fonts, area, tr("Membuka dokumen...", "Opening document..."));
            } else if let Some(error) = &self.error {
                panel(c, &mut self.fonts, area, error);
            }
        }
        if self.fullscreen {
            self.shown = None;
            return;
        }
        let c = &mut self.main.canvas;
        for bar in bars.iter().flatten() {
            let pressed = match self.grab {
                Some(Grab::Bar { vertical, part, .. }) if vertical == bar.vertical => Some(part),
                _ => None,
            };
            bar.draw(c, pressed);
        }
        if let Some(g) = &geometry {
            if g.across && g.down {
                c.fill(Rect::new(area.x + g.view.0, area.y + g.view.1, BAR, BAR), FACE);
            }
        }
        if frame {
            self.chrome.draw(c, &mut self.fonts, &state, &now.1.each_ref().map(String::as_str));
        }
        // An open menu covers the pages and has to be painted over once it is gone.
        self.shown = self.chrome.open.is_none().then_some(now);
    }

    fn status_texts(&self) -> [String; 4] {
        let geometry = self.geometry();
        let mut status = [String::new(), String::new(), String::new(), String::new()];
        status[0] = match (self.working.as_ref().filter(|_| !self.quiet).or(self.notice.as_ref()), &self.doc) {
            (Some(notice), _) => notice.clone(),
            (None, Some(doc)) if self.modified() => format!("*{}", doc.name()),
            (None, Some(doc)) => doc.name(),
            (None, None) => tr("Ctrl+O untuk membuka dokumen", "Ctrl+O opens a document").into(),
        };
        if let (Some(doc), Some(g)) = (&self.doc, &geometry) {
            status[1] = match self.zoom {
                Zoom::Width => tr("Paskan lebar", "Fit width"),
                Zoom::Page => tr("Satu halaman", "Fit page"),
                Zoom::Fixed(_) => "",
            }.into();
            status[2] = format!("{:.0}%", view::percent(g.dpi));
            status[3] = format!("{} / {}", doc.page + 1, doc.sizes.len());
        }
        status
    }

    fn draw_dialog(&mut self) {
        let Some((surface, dialog)) = &mut self.dialog else { return };
        let (c, f) = (&mut surface.canvas, &mut self.fonts);
        match dialog {
            Dialog::File(d, _) => c.px.copy_from_slice(d.render()),
            Dialog::Prompt(p) => {
                c.fill(Rect::new(0, 0, c.w, c.h), FACE);
                f.text(c, 12, 12, p.ask.label(), DARK);
                c.field(PROMPT_FIELD, LIGHT);
                let mut shown: String = if p.ask.hidden() {
                    p.text.chars().map(|_| '*').collect()
                } else {
                    p.text.clone()
                };
                while f.width(&shown) > PROMPT_FIELD.w - 14 {
                    shown.remove(0);
                }
                f.text(c, PROMPT_FIELD.x + 6, PROMPT_FIELD.y + 4, &shown, DARK);
                // Right-to-left text ends at its left.
                let right = shown.chars().find(|c| c.is_alphabetic()).is_some_and(|c| ('\u{590}'..='\u{8ff}').contains(&c));
                let caret = PROMPT_FIELD.x + 6 + if right { 0 } else { f.width(&shown) };
                c.fill(Rect::new(caret, PROMPT_FIELD.y + 4, 1, 14), DARK);
                draw::button(c, f, PROMPT_OK, "OK", p.held == Some(PROMPT_OK));
                draw::button(c, f, PROMPT_CANCEL, tr("Batal", "Cancel"), p.held == Some(PROMPT_CANCEL));
            }
            Dialog::Unsaved(b, _) | Dialog::Info(b) => c.px.copy_from_slice(b.render()),
        }
    }

    /// Runs what is due and returns when to wake up next.
    fn timers(&mut self) -> Option<Instant> {
        let now = Instant::now();
        let due = |at: Option<Instant>| at.is_some_and(|at| at <= now);
        if due(self.resize_at) {
            self.resize_at = None;
            self.stay();
            self.dirty = true;
        }
        if due(self.settle_at) {
            self.settle_at = None;
        }
        if due(self.marks_at) {
            self.write_marks();
        }
        if due(self.repeat_at) {
            let held = match (&mut self.dialog, self.grab.clone()) {
                (Some((_, Dialog::File(d, _))), _) => d.repeat(),
                (None, Some(Grab::Bar { vertical, part, .. })) if part != Part::Thumb => {
                    if let Some(bar) = self.scroll_bar(vertical) {
                        self.scroll_bar_to(vertical, bar.stepped(part, LINE));
                    }
                    true
                }
                _ => false,
            };
            self.dirty = true;
            self.repeat_at = held.then(|| now + REPEAT_INTERVAL);
        }
        [self.resize_at, self.repeat_at, self.settle_at, self.marks_at, self.look_at].into_iter().flatten().min()
    }

    fn main_loop(&mut self) -> Res<()> {
        while self.running {
            while let Some(event) = self.x.conn.poll_for_event()? {
                self.event(event)?;
            }
            self.collect()?;
            self.timers();
            self.pump();
            let wake = self.timers();
            self.follow()?;
            if self.dirty {
                self.draw();
                self.shift()?;
                self.x.present(&mut self.main)?;
                self.draw_dialog();
                if let Some((surface, _)) = &mut self.dialog {
                    self.x.present(surface)?;
                }
                (self.dirty, self.wet) = (false, None);
            } else if let Some(part) = self.wet.take() {
                self.x.send(&mut self.main, part)?;
            }
            self.x.conn.flush()?;
            if !self.running {
                break;
            }
            // Sleeps in the kernel until something happens: no CPU use while idle.
            match self.x.conn.poll_for_event()? {
                Some(event) => self.event(event)?,
                None => self.x.wait(&self.worker.bell, wake),
            }
        }
        self.close_document();
        Ok(())
    }
}

/// What a key symbol types: Latin-1 symbols equal their character, the Arabic, Russian and
/// Greek ones have a table, and others carry the character in the low 24 bits.
fn typed(symbol: u32) -> String {
    ruztpi_bidi::keys::text(symbol).unwrap_or_else(|| match symbol {
        0x20..=0x7e | 0xa0..=0xff => char::from_u32(symbol).map(String::from).unwrap_or_default(),
        _ => String::new(),
    })
}

/// Tints a box like a marker pen, so the black text stays readable.
fn mark(c: &mut Canvas, view: Rect, r: Rect, color: u32) {
    for y in r.y.max(view.y).max(0)..(r.y + r.h).min(view.y + view.h).min(c.h) {
        for x in r.x.max(view.x).max(0)..(r.x + r.w).min(view.x + view.w).min(c.w) {
            let px = &mut c.px[(y * c.w + x) as usize];
            let mix = |shift: u32| ((*px >> shift & 255) * (color >> shift & 255) / 255) << shift;
            *px = mix(16) | mix(8) | mix(0);
        }
    }
}

/// A raised box with a message in the middle of the workspace.
fn panel(c: &mut Canvas, fonts: &mut Fonts, area: Rect, text: &str) {
    let lines = fonts.wrap(text, (area.w - 48).max(32));
    let widest = lines.iter().map(|l| fonts.width(l)).max().unwrap_or(0);
    let (w, h) = (widest + 32, lines.len() as i32 * (LINE_H + 2) + 24);
    let r = Rect::new(area.x + (area.w - w) / 2, area.y + ((area.h - h) / 2).max(0), w, h);
    c.fill(r, FACE);
    c.raised(r);
    for (i, line) in lines.iter().enumerate() {
        fonts.text(c, r.x + 16, r.y + 12 + i as i32 * (LINE_H + 2), line, DARK);
    }
}

fn main() {
    let argument = env::args_os().nth(1).map(PathBuf::from);
    if argument.as_deref().is_some_and(|a| a.as_os_str() == "--version") {
        println!("rpdf {}", env!("CARGO_PKG_VERSION"));
        return;
    }
    if let Err(error) = App::new(argument.as_deref()).and_then(|mut app| app.main_loop()) {
        eprintln!("rpdf: {error}");
        std::process::exit(1);
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use engine::Bitmap;

    #[test]
    fn pasting_and_marking_stay_inside_the_view() {
        let mut c = Canvas::new(10, 10);
        let view = Rect::new(2, 2, 6, 6);
        let page = Bitmap { w: 20, h: 20, px: vec![0xffffff; 400] };
        pages::paste(&mut c, view, -5, -5, &page);
        assert_eq!(c.px.iter().filter(|&&p| p == 0xffffff).count(), 36);
        mark(&mut c, view, Rect::new(0, 0, 100, 100), MATCH);
        assert_eq!(c.px.iter().filter(|&&p| p == MATCH).count(), 36);
        pages::paste(&mut c, view, 50, 50, &page);
    }
}
