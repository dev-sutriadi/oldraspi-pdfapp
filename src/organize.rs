//! What the application does with a document besides showing it: saving, undo, arranging
//! pages, passwords, exports and the annotation tools.

use crate::{
    ink,
    pages::Mark,
    chrome::{tr, Cmd},
    draw::{Canvas, Rect},
    edit::{self, Annotation, Kind, Op, Save},
    engine::{self, PageSize},
    file_name,
    history::{self, Version},
    message,
    view,
    worker::{Change, Edit, Job, Report},
    App, Dialog, Grab, Later, MARK_DELAY,
};
use crate::x::Res;
use ruztpi_dialog::{Answer, FileDialog, FileIcon, MessageBox};
use std::{
    time::{Duration, Instant},
    env, fs,
    path::{Path, PathBuf},
};

/// What a file dialog is open for.
pub enum Purpose {
    Open,
    SaveAs,
    SaveSmall,
    /// Other documents, to be put in before this page.
    Insert(usize),
    Extract(Vec<usize>),
    /// Cut into files of this many pages, in the folder chosen.
    Split(usize),
    ExportImage(usize),
    ExportText,
    Picture,
}

/// What a line of text is asked for.
#[derive(Clone)]
pub enum Ask {
    Find,
    GoTo,
    Password,
    Delete,
    Extract,
    Split,
    MoveTo,
    NewPassword,
    RepeatPassword(String),
    Text([f32; 2]),
    Note([f32; 2]),
}

impl Ask {
    pub fn label(&self) -> &'static str {
        match self {
            Ask::Find => tr("Teks yang dicari:", "Find:"),
            Ask::GoTo => tr("Nomor halaman:", "Page number:"),
            Ask::Password => tr("Dokumen ini dikunci. Kata sandi:", "This document is locked. Password:"),
            Ask::Delete => tr("Halaman yang dihapus (mis. 2,4-6):", "Pages to delete (e.g. 2,4-6):"),
            Ask::Extract => tr("Halaman yang diambil (mis. 1-3,8):", "Pages to take (e.g. 1-3,8):"),
            Ask::Split => tr("Berapa halaman per berkas:", "Pages per file:"),
            Ask::MoveTo => tr("Pindahkan halaman ini ke nomor:", "Move this page to number:"),
            Ask::NewPassword => tr("Kata sandi baru:", "New password:"),
            Ask::RepeatPassword(_) => tr("Ulangi kata sandi baru:", "Repeat the new password:"),
            Ask::Text(_) => tr("Teks yang ditambahkan:", "Text to add:"),
            Ask::Note(_) => tr("Isi catatan:", "Note:"),
        }
    }

    pub fn hidden(&self) -> bool {
        matches!(self, Ask::Password | Ask::NewPassword | Ask::RepeatPassword(_))
    }
}

/// What to do once unsaved changes are dealt with.
pub enum After {
    Open(PathBuf),
    Exit,
}

/// The height of a line of ordinary text, in points.
const LINE: f32 = 12.0;
const BLACK: [f32; 3] = [0.0, 0.0, 0.0];
const RED: [f32; 3] = [0.82, 0.05, 0.12];
const BLUE: [f32; 3] = [0.05, 0.2, 0.8];

/// The document's name without ".pdf", followed by `ending`.
fn named(path: &Path, ending: &str) -> String {
    let stem = path.file_stem().unwrap_or(path.as_os_str()).to_string_lossy();
    format!("{stem}{ending}")
}

fn folder_of(path: &Path) -> PathBuf {
    path.parent().map_or_else(|| PathBuf::from("/"), Path::to_path_buf)
}

fn same_file(a: &Path, b: &Path) -> bool {
    a == b || fs::canonicalize(a).ok().is_some_and(|a| fs::canonicalize(b).ok() == Some(a))
}

fn failed(error: std::io::Error) -> engine::Error {
    engine::Error::Failed(error.to_string())
}

/// The files a split writes, with the pages (from 0) of each.
fn split_plan(document: &Path, folder: &Path, pages: usize, each: usize) -> Vec<(PathBuf, Vec<usize>)> {
    let files = pages.div_ceil(each);
    let width = files.to_string().len().max(2);
    (0..files)
        .map(|i| {
            let name = named(document, &format!("-{:0width$}.pdf", i + 1));
            (folder.join(name), (i * each..((i + 1) * each).min(pages)).collect())
        })
        .collect()
}

impl App {
    /// Whether a change can be made now: not while another one, or another document, is
    /// on the way.
    fn ready(&mut self) -> bool {
        let busy = self.pending.is_some() || self.working.is_some() || self.loading.is_some();
        if busy {
            self.notice = Some(tr("Tunggu, masih bekerja...", "Wait, still working...").into());
        }
        !busy && self.doc.is_some()
    }

    fn start(&mut self, job: Job, doing: &str) {
        self.quiet = false;
        self.pending = Some(job);
        self.working = Some(doing.to_string());
        self.notice = None;
        self.grab = None;
    }

    /// Makes a change to the working copy. `password` is what the result opens with.
    fn change(&mut self, op: Op, save: Save) {
        if !self.ready() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let from = doc.history.current().clone();
        let password = match &save {
            Save::Password(p) => p.clone(),
            _ => from.password.clone(),
        };
        match self.scratch.file() {
            Ok(path) => {
                let to = Version { path, password };
                let edit = Edit { scratch: self.scratch.dir.clone(), from, to, op, save };
                self.start(Job::Edit(Box::new(edit)), tr("Menerapkan perubahan...", "Applying the change..."));
            }
            Err(error) => self.notice = Some(error.to_string()),
        }
    }

    pub(crate) fn step_history(&mut self, forward: bool) {
        if !self.ready() {
            return;
        }
        let Some(version) = self.doc.as_ref().and_then(|d| d.history.neighbour(forward)).cloned() else { return };
        let change = if forward { Change::Redo } else { Change::Undo };
        self.start(Job::Revisit(change, version), tr("Mengembalikan...", "Going back..."));
    }

    /// Writes the document to `target`. Returns whether that worked.
    fn save_to(&mut self, target: &Path) -> bool {
        let Some(doc) = &mut self.doc else { return false };
        match doc.history.save(target, &mut self.scratch) {
            Ok(()) => {
                doc.original = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
                doc.source.path = doc.history.current().path.clone();
                let saved = tr("Disimpan", "Saved");
                self.notice = Some(format!("{saved}: {}", doc.name()));
                true
            }
            Err(error) => {
                let title = tr("Tidak dapat menyimpan", "Cannot save");
                self.inform(title, &format!("{title} {}:\n{error}", file_name(target)));
                false
            }
        }
    }

    pub(crate) fn inform(&mut self, title: &str, text: &str) {
        let message = MessageBox::message(title, text);
        let size = message.size();
        if let Err(error) = self.show_dialog(Dialog::Info(Box::new(message)), size, title) {
            eprintln!("rpdf: {error}");
        }
    }

    /// Opens another document or quits, asking first about changes not saved.
    pub(crate) fn leave(&mut self, after: After) -> Res<()> {
        if (self.working.is_some() || self.pending.is_some()) && !self.quiet {
            self.notice = Some(tr("Tunggu, masih bekerja...", "Wait, still working...").into());
            return Ok(());
        }
        match &self.doc {
            Some(doc) if self.modified() => {
                let question = MessageBox::save_changes(&doc.name());
                let (size, title) = (question.size(), question.title().to_string());
                self.show_dialog(Dialog::Unsaved(Box::new(question), after), size, &title)
            }
            _ => {
                self.go_ahead(after);
                Ok(())
            }
        }
    }

    fn go_ahead(&mut self, after: After) {
        match after {
            After::Open(path) => self.open(&path),
            After::Exit => self.running = false,
        }
    }

    pub(crate) fn answered_unsaved(&mut self, answer: Answer, after: After) {
        match answer {
            Answer::Yes if !self.marks.is_empty() => {
                self.later = Some(Later::Save(after));
                self.write_marks();
            }
            Answer::Yes => {
                let Some(target) = self.doc.as_ref().map(|d| d.original.clone()) else { return };
                if self.save_to(&target) {
                    self.go_ahead(after);
                }
            }
            Answer::No => self.go_ahead(after),
            _ => {}
        }
    }

    fn choose(&mut self, purpose: Purpose, dialog: FileDialog) -> Res<()> {
        let title = dialog.title();
        let size = (ruztpi_dialog::WIDTH, ruztpi_dialog::HEIGHT);
        self.show_dialog(Dialog::File(Box::new(dialog), purpose), size, title)
    }

    pub(crate) fn choose_open(&mut self) -> Res<()> {
        let dir = self.doc.as_ref()
            .map(|d| folder_of(&d.original))
            .or_else(|| env::var_os("HOME").map(PathBuf::from))
            .unwrap_or_else(|| PathBuf::from("/"));
        let dialog = FileDialog::open(&dir).extensions(&["pdf"]).type_label(tr("Dokumen PDF", "PDF documents"));
        self.choose(Purpose::Open, dialog)
    }

    fn save_dialog(&mut self, purpose: Purpose, ending: &str, extension: &str) -> Res<()> {
        let Some(doc) = &self.doc else { return Ok(()) };
        let name = named(&doc.original, ending);
        let dialog = FileDialog::save(folder_of(&doc.original), &name).extensions(&[extension]);
        self.choose(purpose, dialog)
    }

    fn insert_dialog(&mut self, at: usize) -> Res<()> {
        let Some(doc) = &self.doc else { return Ok(()) };
        let dialog = FileDialog::open(folder_of(&doc.original))
            .extensions(&["pdf"])
            .type_label(tr("Dokumen PDF", "PDF documents"))
            .multiple();
        self.choose(Purpose::Insert(at), dialog)
    }

    /// Runs a menu command that concerns changing or writing documents.
    pub(crate) fn organize(&mut self, cmd: Cmd) -> Res<()> {
        if !self.marks.is_empty() && !matches!(cmd, Cmd::Tool(_)) {
            if cmd == Cmd::Undo && self.marks.last().is_some_and(|m| !m.sent) {
                self.marks.pop();
                return Ok(());
            }
            self.later = Some(Later::Run(cmd));
            self.write_marks();
            return Ok(());
        }
        let Some(doc) = &self.doc else { return Ok(()) };
        let (page, pages) = (doc.page, doc.sizes.len());
        let original = doc.original.clone();
        match cmd {
            Cmd::Save => {
                self.save_to(&original);
            }
            Cmd::SaveAs => self.save_dialog(Purpose::SaveAs, ".pdf", "pdf")?,
            Cmd::SaveSmall => self.save_dialog(Purpose::SaveSmall, "-kecil.pdf", "pdf")?,
            Cmd::ExportImage => {
                self.save_dialog(Purpose::ExportImage(page), &format!("-hal{}.png", page + 1), "png")?;
            }
            Cmd::ExportText => self.save_dialog(Purpose::ExportText, ".txt", "txt")?,
            Cmd::SetPassword => self.prompt(Ask::NewPassword, tr("Kata sandi", "Password"))?,
            Cmd::RemovePassword => self.change(Op::Rewrite, Save::Password(String::new())),
            Cmd::Undo => self.step_history(false),
            Cmd::Redo => self.step_history(true),
            Cmd::PageLeft => self.change(Op::Rotate { pages: vec![page], degrees: 270 }, Save::Keep),
            Cmd::PageRight => self.change(Op::Rotate { pages: vec![page], degrees: 90 }, Save::Keep),
            Cmd::DeletePages => self.prompt(Ask::Delete, tr("Hapus halaman", "Delete pages"))?,
            Cmd::MoveUp => self.move_page(page.saturating_sub(1)),
            Cmd::MoveDown => self.move_page(page + 1),
            Cmd::MoveTo => self.prompt(Ask::MoveTo, tr("Pindahkan halaman", "Move page"))?,
            Cmd::BlankPage => self.change(Op::Blank { at: page + 1 }, Save::Keep),
            Cmd::InsertFile => self.insert_dialog(page + 1)?,
            Cmd::AppendFile => self.insert_dialog(pages)?,
            Cmd::Extract => self.prompt(Ask::Extract, tr("Ambil halaman", "Extract pages"))?,
            Cmd::Split => self.prompt(Ask::Split, tr("Pisah dokumen", "Split document"))?,
            Cmd::Tool(kind) => {
                if self.tool == Some(kind) {
                    self.tool = None;
                } else if kind == Kind::Image {
                    let dialog = FileDialog::open(folder_of(&original))
                        .extensions(&["png", "jpg", "jpeg"])
                        .type_label(tr("Gambar PNG atau JPEG", "PNG or JPEG pictures"))
                        .icon(FileIcon::Picture);
                    self.choose(Purpose::Picture, dialog)?;
                } else {
                    self.tool = Some(kind);
                }
                self.notice = None;
            }
            Cmd::ReadNotes => self.read_notes(),
            Cmd::ClearAnnotations => self.change(Op::Clear { page }, Save::Keep),
            _ => {}
        }
        Ok(())
    }

    fn move_page(&mut self, to: usize) {
        let Some(doc) = &self.doc else { return };
        let (from, count) = (doc.page, doc.sizes.len());
        let to = to.min(count - 1);
        if to == from || !self.ready() {
            return;
        }
        let mut pages: Vec<usize> = (0..count).filter(|&p| p != from).collect();
        pages.insert(to, from);
        self.change(Op::Arrange { pages }, Save::Keep);
        // Follow the page to its new place.
        if let Some(doc) = &mut self.doc {
            doc.page = to;
        }
    }

    fn read_notes(&mut self) {
        if !self.ready() {
            return;
        }
        let Some(doc) = &self.doc else { return };
        let (scratch, version, page) = (self.scratch.dir.clone(), doc.history.current().clone(), doc.page);
        let task = Box::new(move || edit::notes(&scratch, &version.path, &version.password, page));
        self.start(Job::Task(Report::Notes, task), tr("Membaca catatan...", "Reading the notes..."));
    }

    /// The answer to a question that changes or writes a document.
    pub(crate) fn answer_change(&mut self, ask: Ask, text: String) -> Res<()> {
        let Some(doc) = &self.doc else { return Ok(()) };
        let pages = doc.sizes.len();
        let original = doc.original.clone();
        let wrong = tr("Daftar halaman tidak dikenali", "That is not a list of pages");
        match ask {
            Ask::Delete => match edit::parse_pages(&text, pages) {
                Some(gone) => {
                    let kept: Vec<usize> = (0..pages).filter(|p| !gone.contains(p)).collect();
                    if kept.is_empty() {
                        self.notice = Some(tr("Tidak bisa menghapus semua halaman", "Cannot delete every page").into());
                    } else {
                        self.change(Op::Arrange { pages: kept }, Save::Keep);
                    }
                }
                None => self.notice = Some(wrong.into()),
            },
            Ask::Extract => match edit::parse_pages(&text, pages) {
                Some(list) => self.save_dialog(Purpose::Extract(list), "-halaman.pdf", "pdf")?,
                None => self.notice = Some(wrong.into()),
            },
            Ask::Split => match text.trim().parse::<usize>() {
                Ok(each) if each >= 1 && each < pages => {
                    let dialog = FileDialog::folder(folder_of(&original));
                    self.choose(Purpose::Split(each), dialog)?;
                }
                _ => {
                    let range = tr("Isi angka dari 1 sampai", "Enter a number from 1 to");
                    self.notice = Some(format!("{range} {}", pages - 1));
                }
            },
            Ask::MoveTo => {
                if let Ok(to) = text.trim().parse::<usize>() {
                    self.move_page(to.saturating_sub(1));
                }
            }
            Ask::NewPassword if !text.is_empty() => {
                if edit::password_allowed(&text) {
                    self.prompt(Ask::RepeatPassword(text), tr("Kata sandi", "Password"))?;
                } else {
                    let title = tr("Kata sandi", "Password");
                    self.inform(title, tr(
                        "Kata sandi tidak boleh memuat koma,\ndan paling panjang 127 huruf.",
                        "A password cannot contain a comma\nand is at most 127 letters long.",
                    ));
                }
            }
            Ask::RepeatPassword(first) => {
                if first == text {
                    self.change(Op::Rewrite, Save::Password(text));
                } else {
                    let title = tr("Kata sandi", "Password");
                    self.inform(title, tr("Kedua kata sandi tidak sama.", "The two passwords differ."));
                }
            }
            Ask::Text(at) if !text.is_empty() => self.add_text(at, text),
            Ask::Note(at) if !text.is_empty() => {
                let mut note = self.annotation(Kind::Note);
                note.rect = [at[0], at[1], at[0] + 20.0, at[1] + 20.0];
                note.text = text;
                self.annotate(note);
            }
            _ => {}
        }
        Ok(())
    }

    /// The file a dialog ended with.
    pub(crate) fn chosen(&mut self, purpose: Purpose, path: PathBuf, all: Vec<PathBuf>) -> Res<()> {
        if let Purpose::Open = purpose {
            return self.leave(After::Open(path));
        }
        let Some(doc) = &self.doc else { return Ok(()) };
        let version = doc.history.current().clone();
        let original = doc.original.clone();
        let pages = doc.sizes.len();
        // Writing something else over the open document would pull it from under the undo list.
        let overwrites = matches!(purpose, Purpose::SaveSmall | Purpose::Extract(_) | Purpose::ExportImage(_) | Purpose::ExportText)
            && same_file(&path, &original);
        if overwrites {
            let title = tr("Nama berkas", "File name");
            self.inform(title, tr("Pilih nama lain dari dokumen yang sedang dibuka.", "Choose a name other than the open document's."));
            return Ok(());
        }
        let written = format!("{}: {}", tr("Disimpan", "Saved"), file_name(&path));
        match purpose {
            Purpose::Open => {}
            Purpose::SaveAs => {
                self.save_to(&path);
            }
            Purpose::Picture => {
                self.picture = path;
                self.tool = Some(Kind::Image);
            }
            Purpose::Insert(at) => {
                let files = if all.is_empty() { vec![path] } else { all };
                self.change(Op::Insert { at, files }, Save::Keep);
            }
            Purpose::SaveSmall | Purpose::Extract(_) => {
                let (op, save) = match purpose {
                    Purpose::Extract(pages) => (Op::Arrange { pages }, Save::Keep),
                    _ => (Op::Rewrite, Save::Small),
                };
                if !self.ready() {
                    return Ok(());
                }
                let temporary = match self.scratch.file() {
                    Ok(file) => file,
                    Err(error) => {
                        self.notice = Some(error.to_string());
                        return Ok(());
                    }
                };
                let scratch = self.scratch.dir.clone();
                let task = Box::new(move || {
                    edit::apply(&scratch, &version.path, &version.password, &temporary, &op, &save)?;
                    let size = |p: &Path| fs::metadata(p).map_or(0, |m| m.len().div_ceil(1024));
                    let (before, after) = (size(&version.path), size(&temporary));
                    let result = history::write_over(&temporary, &path).map_err(failed);
                    let _ = fs::remove_file(&temporary);
                    result?;
                    Ok(match save {
                        Save::Small => format!("{written} ({before} KB -> {after} KB)"),
                        _ => written,
                    })
                });
                self.start(Job::Task(Report::Status, task), tr("Menyimpan...", "Saving..."));
            }
            Purpose::Split(each) => {
                if !self.ready() {
                    return Ok(());
                }
                let plan = split_plan(&original, &path, pages, each);
                if let Some((taken, _)) = plan.iter().find(|p| p.0.exists()) {
                    let title = tr("Pisah dokumen", "Split document");
                    let exists = tr("Sudah ada berkas bernama", "There is already a file named");
                    self.inform(title, &format!("{exists} {}", file_name(taken)));
                    return Ok(());
                }
                if let Err(error) = self.scratch.file() {
                    self.notice = Some(error.to_string());
                    return Ok(());
                }
                let scratch = self.scratch.dir.clone();
                let done = format!("{} {} {}", tr("Dibuat", "Made"), plan.len(), tr("berkas", "files"));
                let task = Box::new(move || {
                    for (target, pages) in plan {
                        let temporary = scratch.join("part.pdf");
                        let op = Op::Arrange { pages };
                        edit::apply(&scratch, &version.path, &version.password, &temporary, &op, &Save::Keep)?;
                        history::write_over(&temporary, &target).map_err(failed)?;
                    }
                    Ok(done)
                });
                self.start(Job::Task(Report::Status, task), tr("Memisah...", "Splitting..."));
            }
            Purpose::ExportImage(page) => {
                if !self.ready() {
                    return Ok(());
                }
                let task = Box::new(move || {
                    edit::export_image(&version.path, &version.password, page, 150, &path)?;
                    Ok(written)
                });
                self.start(Job::Task(Report::Status, task), tr("Mengekspor...", "Exporting..."));
            }
            Purpose::ExportText => {
                if !self.ready() {
                    return Ok(());
                }
                let task = Box::new(move || {
                    edit::export_text(&version.path, &version.password, &path)?;
                    Ok(written)
                });
                self.start(Job::Task(Report::Status, task), tr("Mengekspor...", "Exporting..."));
            }
        }
        Ok(())
    }

    /// The new version of the document is ready.
    pub(crate) fn changed(&mut self, change: Change, version: Version, result: Result<Vec<PageSize>, engine::Error>) {
        self.working = None;
        self.quiet = false;
        let Some(doc) = &mut self.doc else { return };
        let sizes = match result {
            Ok(sizes) => sizes,
            Err(error) => {
                self.later = None;
                for m in &mut self.marks {
                    m.sent = false;
                }
                if !matches!(change, Change::Undo | Change::Redo) {
                    let _ = fs::remove_file(&version.path);
                }
                let title = tr("Perubahan gagal", "The change failed");
                let why = message(&error);
                eprintln!("rpdf: {why}");
                self.inform(title, &format!("{title}:\n{why}"));
                return;
            }
        };
        match change {
            Change::Edit(_) | Change::Marks | Change::Clear(_) => {
                for gone in doc.history.push(version.clone()) {
                    if self.scratch.owns(&gone) {
                        let _ = fs::remove_file(gone);
                    }
                }
                if let Change::Edit(page @ 0..usize::MAX) = change {
                    doc.page = page;
                }
            }
            Change::Undo => doc.history.step(false),
            Change::Redo => doc.history.step(true),
        }
        // What was drawn before stands in until the pages are drawn again.
        let moved = matches!(change, Change::Edit(_)) || doc.sizes != sizes;
        for d in &mut doc.cache {
            d.stale |= match change {
                Change::Marks => false,
                Change::Clear(page) => d.key.page == page,
                _ => true,
            };
        }
        doc.page = doc.page.min(sizes.len() - 1);
        if moved {
            doc.cache.clear();
            doc.heavy.clear();
            doc.revision = crate::revision();
            doc.sizes = sizes;
        }
        doc.source.path = version.path;
        doc.source.password = version.password;
        doc.failed.clear();
        if change == Change::Marks {
            self.settle_marks();
            self.go_on();
            return;
        }
        self.search = Default::default();
        self.stay();
        if self.modified() {
            self.notice = Some(tr("Diubah, belum disimpan (Ctrl+S)", "Changed, not saved yet (Ctrl+S)").into());
        }
    }

    /// The point of the current page, in points from its top left as the file has it, nearest
    /// to a window position.
    pub(crate) fn page_point(&self, x: i32, y: i32) -> Option<[f32; 2]> {
        let doc = self.doc.as_ref()?;
        let p = self.placed().into_iter().find(|p| p.page == doc.page)?;
        let shown = doc.size(doc.page);
        let at = |v: i32, side: f32| ((v as f32 + 0.5) * 72.0 / p.dpi).clamp(0.0, side);
        let (x, y) = (at(x - p.rect.x, shown.w), at(y - p.rect.y, shown.h));
        // Undo the turn of the view.
        let back = view::turn_box([x, y, x, y], shown, (360 - doc.rotate) % 360);
        Some([back[0], back[1]])
    }

    fn annotation(&self, kind: Kind) -> Annotation {
        Annotation {
            kind,
            rect: [0.0; 4],
            points: Vec::new(),
            text: String::new(),
            art: String::new(),
            path: if kind == Kind::Image { self.picture.clone() } else { PathBuf::new() },
            size: match self.size {
                Cmd::Small => 10.0,
                Cmd::Large => 20.0,
                _ => 14.0,
            },
            color: self.pen_color(),
        }
    }

    pub(crate) fn pen_color(&self) -> [f32; 3] {
        match self.color {
            Cmd::Red => RED,
            Cmd::Blue => BLUE,
            _ => BLACK,
        }
    }

    /// Adds an annotation. It shows at once; writing it into the document waits for a pause,
    /// so that the next stroke of a pen does not have to.
    fn annotate(&mut self, annotation: Annotation) {
        let Some(page) = self.doc.as_ref().map(|d| d.page) else { return };
        let delay = if ink::paintable(annotation.kind) { MARK_DELAY } else { Duration::ZERO };
        self.marks.push(Mark { page, annotation, sent: false });
        self.marks_at = Some(Instant::now() + delay);
        self.notice = None;
    }

    /// Hands the new annotations to the worker, or tries again a little later.
    pub(crate) fn write_marks(&mut self) {
        self.marks_at = None;
        if self.marks.iter().all(|m| m.sent) {
            return;
        }
        let occupied = self.pending.is_some() || self.working.is_some() || self.loading.is_some();
        if occupied || matches!(self.grab, Some(Grab::Draw(_))) {
            self.marks_at = Some(Instant::now() + Duration::from_millis(300));
            return;
        }
        for m in &mut self.marks {
            m.sent = true;
        }
        let items = self.marks.iter().map(|m| (m.page, m.annotation.clone())).collect();
        self.change(Op::Annotate(items), Save::Keep);
        self.quiet = self.working.is_some();
        if !self.quiet {
            // There is no room for the new version; the message is in the status bar.
            self.later = None;
            self.marks.iter_mut().for_each(|m| m.sent = false);
        }
    }

    /// The annotations are written: does what waited for that.
    fn go_on(&mut self) {
        if !self.marks.is_empty() {
            self.marks_at.get_or_insert_with(|| Instant::now() + MARK_DELAY);
            if self.later.is_some() {
                self.marks_at = Some(Instant::now());
            }
            return;
        }
        let result = match self.later.take() {
            Some(Later::Run(cmd)) => self.run(cmd),
            Some(Later::Save(after)) => {
                self.answered_unsaved(Answer::Yes, after);
                Ok(())
            }
            None => Ok(()),
        };
        if let Err(error) = result {
            eprintln!("rpdf: {error}");
        }
    }

    fn add_text(&mut self, at: [f32; 2], text: String) {
        let Some(doc) = &self.doc else { return };
        let page = doc.sizes[doc.page];
        let mut note = self.annotation(Kind::Text);
        if crate::text::needed(&text) {
            // A box that runs from right to left ends where the page was clicked.
            let font = crate::text::font();
            let lay = |room| font.as_deref().and_then(|f| crate::text::draw(f, &text, note.size, room, note.color));
            let right = lay(page.w).is_some_and(|art| art.right_to_left);
            let room = if right { at[0] } else { page.w - at[0] };
            if let Some(art) = lay(room.max(note.size * 4.0)) {
                let left = if art.right_to_left { (at[0] - art.width).max(0.0) } else { at[0] };
                note.rect = [left, at[1], left + art.width, at[1] + art.height];
                note.art = art.ops;
                note.text = text;
                self.annotate(note);
                return;
            }
        }
        // The screen font is a little wider than the one in the file, which leaves room.
        let width = self.fonts.width(&text) as f32 * note.size / 12.0 + note.size;
        let room = (page.w - at[0]).max(note.size * 4.0);
        let lines = (width / room).ceil().max(1.0);
        note.rect = [at[0], at[1], at[0] + width.min(room), at[1] + lines * note.size * 1.25 + 4.0];
        note.text = text;
        self.annotate(note);
    }

    /// The pointer was let go after being held on the page with a tool.
    pub(crate) fn drawn(&mut self, path: &[(i32, i32)]) -> Res<()> {
        let Some(kind) = self.tool else { return Ok(()) };
        let (Some(&first), Some(&last)) = (path.first(), path.last()) else { return Ok(()) };
        let (Some(a), Some(b)) = (self.page_point(first.0, first.1), self.page_point(last.0, last.1))
        else {
            return Ok(());
        };
        match kind {
            Kind::Text => self.prompt(Ask::Text(a), tr("Tambah teks", "Add text"))?,
            Kind::Note => self.prompt(Ask::Note(a), tr("Catatan", "Note"))?,
            _ => {
                let mut shape = self.annotation(kind);
                shape.rect = [a[0].min(b[0]), a[1].min(b[1]), a[0].max(b[0]), a[1].max(b[1])];
                // A nearly level stroke along a line of text still marks the whole line.
                if matches!(kind, Kind::Highlight | Kind::Underline | Kind::StrikeOut) {
                    let [_, top, _, bottom] = shape.rect;
                    if bottom - top < LINE {
                        let middle = (top + bottom) / 2.0;
                        (shape.rect[1], shape.rect[3]) = (middle - LINE / 2.0, middle + LINE / 2.0);
                    }
                }
                let moved = (first.0 - last.0).abs().max((first.1 - last.1).abs()) > 3;
                match kind {
                    Kind::Line | Kind::Arrow => shape.points = vec![a, b],
                    Kind::Ink => {
                        let path: Vec<_> = path.iter().filter_map(|&(x, y)| self.page_point(x, y)).collect();
                        shape.points = ink::smooth(&path);
                    }
                    _ => {}
                }
                // A click without a drag only means something for a picture.
                let worth = match kind {
                    Kind::Image => true,
                    Kind::Ink => shape.points.len() > 1,
                    _ => moved,
                };
                if worth {
                    self.annotate(shape);
                }
            }
        }
        Ok(())
    }

    /// Shows what is being dragged out, before MuPDF draws it for real.
    pub(crate) fn preview(kind: Kind, path: &[(i32, i32)], c: &mut Canvas, view: Rect) {
        let (Some(&a), Some(&b)) = (path.first(), path.last()) else { return };
        let ink = 0xd01020;
        let mut dot = |x: i32, y: i32| {
            if view.contains(x, y) {
                c.set(x, y, ink);
            }
        };
        let mut line = |a: (i32, i32), b: (i32, i32)| {
            let steps = (b.0 - a.0).abs().max((b.1 - a.1).abs()).max(1);
            for i in 0..=steps {
                dot(a.0 + (b.0 - a.0) * i / steps, a.1 + (b.1 - a.1) * i / steps);
            }
        };
        match kind {
            Kind::Text | Kind::Note => {}
            Kind::Ink => path.windows(2).for_each(|p| line(p[0], p[1])),
            Kind::Line | Kind::Arrow => line(a, b),
            _ => {
                line(a, (b.0, a.1));
                line((b.0, a.1), b);
                line(b, (a.0, b.1));
                line((a.0, b.1), a);
            }
        }
    }

}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_names_and_pages() {
        let plan = split_plan(Path::new("/a/laporan.pdf"), Path::new("/b"), 5, 2);
        let names: Vec<_> = plan.iter().map(|p| p.0.to_str().unwrap()).collect();
        assert_eq!(names, ["/b/laporan-01.pdf", "/b/laporan-02.pdf", "/b/laporan-03.pdf"]);
        assert_eq!(plan[2].1, [4]);
    }
}
