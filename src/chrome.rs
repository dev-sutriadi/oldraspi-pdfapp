//! The menus and toolbar of this application, drawn by `ruztpi-ui`.

use crate::edit::Kind;
use crate::icons;
pub use ruztpi_ui::{tr, Part, ScrollBar, BAR};

pub type Chrome = ruztpi_ui::Chrome<Cmd>;
pub type Hit = ruztpi_ui::Hit<Cmd>;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Cmd {
    Open, Previous, Next, First, Last, GoTo, Exit,
    ZoomIn, ZoomOut, Actual, FitWidth, FitPage, FullScreen, Toolbar, StatusBar,
    RotateLeft, RotateRight,
    Find, FindNext, FindPrevious,
    Save, SaveAs, SaveSmall, ExportImage, ExportText, SetPassword, RemovePassword,
    Undo, Redo, PageLeft, PageRight, DeletePages, MoveUp, MoveDown, MoveTo, BlankPage,
    InsertFile, AppendFile, Extract, Split,
    Tool(Kind), ReadNotes, Black, Red, Blue, Small, Medium, Large,
    ClearAnnotations,
    About,
}

/// What the commands need to know to look enabled or checked.
#[derive(Clone, Copy, PartialEq)]
pub struct State {
    pub document: bool,
    pub first: bool,
    pub last: bool,
    pub searched: bool,
    pub fit_width: bool,
    pub fit_page: bool,
    pub actual: bool,
    pub toolbar: bool,
    pub status: bool,
    pub undo: bool,
    pub redo: bool,
    pub modified: bool,
    pub protected: bool,
    /// The annotation tool in use, its colour and the text size.
    pub tool: Option<Cmd>,
    pub color: Cmd,
    pub size: Cmd,
}

impl ruztpi_ui::State<Cmd> for State {
    fn enabled(&self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Previous | Cmd::First => self.document && !self.first,
            Cmd::Next | Cmd::Last => self.document && !self.last,
            Cmd::GoTo | Cmd::ZoomIn | Cmd::ZoomOut | Cmd::Actual | Cmd::FitWidth | Cmd::FitPage
            | Cmd::RotateLeft | Cmd::RotateRight | Cmd::Find => self.document,
            Cmd::FindNext | Cmd::FindPrevious => self.searched,
            Cmd::Save => self.document && self.modified,
            Cmd::SaveAs | Cmd::SaveSmall | Cmd::ExportImage | Cmd::ExportText | Cmd::SetPassword
            | Cmd::PageLeft | Cmd::PageRight | Cmd::BlankPage | Cmd::InsertFile | Cmd::AppendFile
            | Cmd::Extract | Cmd::Tool(_) | Cmd::ReadNotes | Cmd::ClearAnnotations => self.document,
            Cmd::RemovePassword => self.document && self.protected,
            Cmd::Undo => self.undo,
            Cmd::Redo => self.redo,
            // A document keeps at least one page.
            Cmd::DeletePages | Cmd::MoveTo | Cmd::Split => self.document && !(self.first && self.last),
            Cmd::MoveUp => self.document && !self.first,
            Cmd::MoveDown => self.document && !self.last,
            _ => true,
        }
    }

    fn checked(&self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::FitWidth => self.fit_width,
            Cmd::FitPage => self.fit_page,
            Cmd::Actual => self.actual,
            Cmd::Toolbar => self.toolbar,
            Cmd::StatusBar => self.status,
            Cmd::Tool(_) => self.tool == Some(cmd),
            Cmd::Black | Cmd::Red | Cmd::Blue => self.color == cmd,
            Cmd::Small | Cmd::Medium | Cmd::Large => self.size == cmd,
            _ => false,
        }
    }

    fn toolbar(&self) -> bool {
        self.toolbar
    }

    fn status_bar(&self) -> bool {
        self.status
    }
}

type Item = ruztpi_ui::Item<Cmd>;

const MENUS: [(&str, &str, &[Item]); 7] = [
    ("&Berkas", "&File", &[
        Some((Cmd::Open, "&Buka...", "&Open...", "Ctrl+O")),
        Some((Cmd::Save, "&Simpan", "&Save", "Ctrl+S")),
        Some((Cmd::SaveAs, "Simpan seba&gai...", "Save &as...", "")),
        Some((Cmd::SaveSmall, "Simpan salinan diper&kecil...", "Save s&maller copy...", "")),
        None,
        Some((Cmd::ExportImage, "Ekspor halaman ke g&ambar...", "Export page as &image...", "")),
        Some((Cmd::ExportText, "Ekspor &teks...", "Export &text...", "")),
        None,
        Some((Cmd::SetPassword, "Kata sa&ndi...", "Set &password...", "")),
        Some((Cmd::RemovePassword, "&Hapus kata sandi", "&Remove password", "")),
        None,
        Some((Cmd::Exit, "Ke&luar", "E&xit", "Q")),
    ]),
    ("&Ubah", "&Edit", &[
        Some((Cmd::Undo, "&Urungkan", "&Undo", "Ctrl+Z")),
        Some((Cmd::Redo, "U&langi", "&Redo", "Ctrl+Y")),
        None,
        Some((Cmd::PageLeft, "Putar halaman ke k&iri", "Turn page &left", "Ctrl+L")),
        Some((Cmd::PageRight, "Putar halaman ke ka&nan", "Turn page righ&t", "Ctrl+R")),
        Some((Cmd::DeletePages, "&Hapus halaman...", "&Delete pages...", "Del")),
        Some((Cmd::MoveUp, "Pindah ke &depan", "Move &earlier", "")),
        Some((Cmd::MoveDown, "Pindah ke &belakang", "Move l&ater", "")),
        Some((Cmd::MoveTo, "Pindah ke n&omor...", "&Move to number...", "")),
        Some((Cmd::BlankPage, "Sisipkan halaman &kosong", "Insert blan&k page", "")),
        None,
        Some((Cmd::InsertFile, "&Sisipkan PDF di sini...", "&Insert PDF here...", "")),
        Some((Cmd::AppendFile, "&Gabungkan PDF di akhir...", "Appe&nd PDF at the end...", "")),
        Some((Cmd::Extract, "&Ambil halaman ke berkas...", "Extract pa&ges to file...", "")),
        Some((Cmd::Split, "&Pisah dokumen...", "Split d&ocument...", "")),
    ]),
    ("&Tampilan", "&View", &[
        Some((Cmd::Toolbar, "Bilah &alat", "&Toolbar", "")),
        Some((Cmd::StatusBar, "Bilah &status", "&Status bar", "")),
        None,
        Some((Cmd::ZoomIn, "Per&besar", "Zoom &in", "+")),
        Some((Cmd::ZoomOut, "Per&kecil", "Zoom &out", "-")),
        Some((Cmd::Actual, "&Ukuran asli", "&Actual size", "1")),
        Some((Cmd::FitWidth, "Paskan &lebar", "Fit &width", "W")),
        Some((Cmd::FitPage, "Paskan &halaman", "Fit &page", "F")),
        None,
        Some((Cmd::RotateLeft, "Putar tampilan ke k&iri", "Rotate view l&eft", "L")),
        Some((Cmd::RotateRight, "Putar tampilan ke ka&nan", "Rotate view &right", "R")),
        None,
        Some((Cmd::FullScreen, "La&yar penuh", "F&ull screen", "F11")),
    ]),
    ("&Halaman", "&Page", &[
        Some((Cmd::Previous, "&Sebelumnya", "&Previous", "Page Up")),
        Some((Cmd::Next, "&Berikutnya", "&Next", "Page Down")),
        Some((Cmd::First, "&Pertama", "&First", "Home")),
        Some((Cmd::Last, "Ter&akhir", "&Last", "End")),
        Some((Cmd::GoTo, "&Ke halaman...", "&Go to page...", "Ctrl+G")),
        None,
        Some((Cmd::Find, "&Cari teks...", "Find &text...", "Ctrl+F")),
        Some((Cmd::FindNext, "Cari ber&ikutnya", "F&ind next", "F3")),
        Some((Cmd::FindPrevious, "Cari sebelum&nya", "Find pre&vious", "Shift+F3")),
    ]),
    ("&Anotasi", "&Annotate", &[
        Some((Cmd::Tool(Kind::Text), "&Teks", "&Text", "T")),
        Some((Cmd::Tool(Kind::Note), "&Catatan tempel", "Sticky &note", "N")),
        Some((Cmd::Tool(Kind::Image), "&Gambar / cap...", "I&mage / stamp...", "G")),
        None,
        Some((Cmd::Tool(Kind::Highlight), "&Stabilo", "&Highlight", "S")),
        Some((Cmd::Tool(Kind::Underline), "Garis &bawah", "&Underline", "U")),
        Some((Cmd::Tool(Kind::StrikeOut), "Cor&et teks", "&Strike out", "D")),
        None,
        Some((Cmd::Tool(Kind::Ink), "Co&retan bebas", "&Pen", "P")),
        Some((Cmd::Tool(Kind::Line), "Gar&is", "&Line", "I")),
        Some((Cmd::Tool(Kind::Arrow), "Pana&h", "&Arrow", "A")),
        Some((Cmd::Tool(Kind::Box), "Kota&k", "B&ox", "K")),
        Some((Cmd::Tool(Kind::Ellipse), "Eli&ps", "&Ellipse", "E")),
        Some((Cmd::Tool(Kind::Cover), "Tip-e&x (tutup putih)", "&White-out", "X")),
        None,
        Some((Cmd::ReadNotes, "Baca catatan hala&man ini", "&Read the notes of this page", "")),
        Some((Cmd::ClearAnnotations, "Hapus anotasi ha&laman ini", "&Clear page annotations", "")),
    ]),
    ("Ga&ya", "St&yle", &[
        Some((Cmd::Black, "&Hitam", "Blac&k", "")),
        Some((Cmd::Red, "&Merah", "&Red", "")),
        Some((Cmd::Blue, "&Biru", "&Blue", "")),
        None,
        Some((Cmd::Small, "Huruf k&ecil", "&Small text", "")),
        Some((Cmd::Medium, "Huruf seda&ng", "&Medium text", "")),
        Some((Cmd::Large, "Huruf besa&r", "&Large text", "")),
    ]),
    ("Ba&ntuan", "He&lp", &[
        Some((Cmd::About, "&Tentang rpdf...", "&About rpdf...", "")),
    ]),
];

/// Toolbar buttons; `None` is a gap between groups.
const TOOLS: [Option<Cmd>; 22] = [
    Some(Cmd::Open), Some(Cmd::Save), Some(Cmd::Undo), None,
    Some(Cmd::Previous), Some(Cmd::Next), None,
    Some(Cmd::ZoomIn), Some(Cmd::ZoomOut), Some(Cmd::FitWidth), Some(Cmd::FitPage), Some(Cmd::Find), None,
    Some(Cmd::Tool(Kind::Text)), Some(Cmd::Tool(Kind::Note)), Some(Cmd::Tool(Kind::Image)),
    Some(Cmd::Tool(Kind::Highlight)), Some(Cmd::Tool(Kind::Ink)), Some(Cmd::Tool(Kind::Arrow)),
    Some(Cmd::Tool(Kind::Box)), Some(Cmd::Tool(Kind::Ellipse)), Some(Cmd::Tool(Kind::Cover)),
];

/// Explanation shown in the status bar.
fn hint(cmd: Cmd) -> &'static str {
    match cmd {
        Cmd::Open => tr("Membuka dokumen PDF", "Opens a PDF document"),
        Cmd::Previous => tr("Halaman sebelumnya", "Previous page"),
        Cmd::Next => tr("Halaman berikutnya", "Next page"),
        Cmd::First => tr("Halaman pertama", "First page"),
        Cmd::Last => tr("Halaman terakhir", "Last page"),
        Cmd::GoTo => tr("Melompat ke nomor halaman", "Jumps to a page number"),
        Cmd::Exit => tr("Menutup rpdf", "Closes rpdf"),
        Cmd::ZoomIn => tr("Memperbesar tampilan", "Enlarges the view"),
        Cmd::ZoomOut => tr("Memperkecil tampilan", "Shrinks the view"),
        Cmd::Actual => tr("Menampilkan ukuran asli (100%)", "Shows the actual size (100%)"),
        Cmd::FitWidth => tr("Memaskan lebar halaman ke jendela", "Fits the page width to the window"),
        Cmd::FitPage => tr("Menampilkan seluruh halaman", "Shows the whole page"),
        Cmd::FullScreen => tr("Memakai seluruh layar; Esc untuk kembali", "Uses the whole screen; Esc returns"),
        Cmd::Toolbar => tr("Menampilkan atau menyembunyikan bilah alat", "Shows or hides the toolbar"),
        Cmd::StatusBar => tr("Menampilkan atau menyembunyikan bilah status", "Shows or hides the status bar"),
        Cmd::RotateLeft => tr("Memutar 90 derajat ke kiri", "Rotates 90 degrees left"),
        Cmd::RotateRight => tr("Memutar 90 derajat ke kanan", "Rotates 90 degrees right"),
        Cmd::Find => tr("Mencari teks dalam dokumen", "Searches the text of the document"),
        Cmd::FindNext => tr("Hasil pencarian berikutnya", "Next match"),
        Cmd::FindPrevious => tr("Hasil pencarian sebelumnya", "Previous match"),
        Cmd::Save => tr("Menyimpan perubahan", "Saves the changes"),
        Cmd::SaveAs => tr("Menyimpan ke berkas lain", "Saves to another file"),
        Cmd::SaveSmall => tr("Menyimpan salinan yang dipadatkan", "Saves a compressed copy"),
        Cmd::ExportImage => tr("Menyimpan halaman ini sebagai PNG", "Saves this page as a PNG"),
        Cmd::ExportText => tr("Menyimpan teks dokumen", "Saves the text of the document"),
        Cmd::SetPassword => tr("Mengunci dokumen dengan kata sandi", "Locks the document with a password"),
        Cmd::RemovePassword => tr("Membuang kata sandi dokumen", "Removes the password"),
        Cmd::Undo => tr("Membatalkan perubahan terakhir", "Takes back the last change"),
        Cmd::Redo => tr("Mengulang perubahan", "Makes the change again"),
        Cmd::PageLeft => tr("Memutar halaman ini di dalam berkas", "Turns this page in the file"),
        Cmd::PageRight => tr("Memutar halaman ini di dalam berkas", "Turns this page in the file"),
        Cmd::DeletePages => tr("Membuang halaman", "Removes pages"),
        Cmd::MoveUp => tr("Menukar dengan halaman sebelumnya", "Swaps with the page before"),
        Cmd::MoveDown => tr("Menukar dengan halaman sesudahnya", "Swaps with the page after"),
        Cmd::MoveTo => tr("Memindahkan halaman ini", "Moves this page"),
        Cmd::BlankPage => tr("Menambah halaman kosong sesudah ini", "Adds an empty page after this one"),
        Cmd::InsertFile => tr("Menambah PDF lain sesudah halaman ini", "Adds other PDFs after this page"),
        Cmd::AppendFile => tr("Menambah PDF lain di akhir", "Adds other PDFs at the end"),
        Cmd::Extract => tr("Menyalin halaman pilihan ke berkas baru", "Copies chosen pages to a new file"),
        Cmd::Split => tr("Memecah menjadi beberapa berkas", "Cuts into several files"),
        Cmd::Tool(Kind::Text) => tr("Klik halaman untuk menulis teks; Esc selesai", "Click the page to write; Esc ends"),
        Cmd::Tool(Kind::Note) => tr("Klik halaman untuk menempel catatan", "Click the page to stick a note"),
        Cmd::Tool(Kind::Image) => tr("Pilih gambar, lalu klik atau seret di halaman", "Choose a picture, then click or drag"),
        Cmd::Tool(Kind::Highlight) => tr("Seret di halaman untuk menyorot", "Drag on the page to highlight"),
        Cmd::Tool(Kind::Underline) => tr("Seret di atas teks untuk garis bawah", "Drag over text to underline it"),
        Cmd::Tool(Kind::StrikeOut) => tr("Seret di atas teks untuk mencoretnya", "Drag over text to strike it out"),
        Cmd::Tool(Kind::Ink) => tr("Seret untuk mencoret atau tanda tangan", "Drag to draw or sign"),
        Cmd::Tool(Kind::Line) => tr("Seret untuk menarik garis", "Drag to draw a line"),
        Cmd::Tool(Kind::Arrow) => tr("Seret untuk membuat panah", "Drag to draw an arrow"),
        Cmd::Tool(Kind::Box) => tr("Seret untuk membuat kotak", "Drag to draw a box"),
        Cmd::Tool(Kind::Ellipse) => tr("Seret untuk membuat elips", "Drag to draw an ellipse"),
        Cmd::Tool(Kind::Cover) => tr("Menutup dengan putih (isi asli tetap ada)", "Covers in white (content stays in the file)"),
        Cmd::ReadNotes => tr("Menampilkan isi catatan di halaman ini", "Shows what the notes of this page say"),
        Cmd::Black | Cmd::Red | Cmd::Blue => tr("Warna teks, coretan, dan kotak", "Colour of text, pen and box"),
        Cmd::Small | Cmd::Medium | Cmd::Large => tr("Ukuran huruf anotasi", "Size of annotation text"),
        Cmd::ClearAnnotations => tr("Membuang semua anotasi di halaman ini", "Removes the annotations of this page"),
        Cmd::About => tr("Versi dan lisensi", "Version and license"),
    }
}

pub static LAYOUT: ruztpi_ui::Layout<Cmd> = ruztpi_ui::Layout {
    menus: &MENUS,
    tools: &TOOLS,
    icon: icons::tool,
    color: icons::color,
    hint,
    fields: &[96, 52, 90],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Fonts;
    use ruztpi_ui::chrome::access_key;

    const NONE: State = State {
        document: false, first: false, last: false, searched: false, fit_width: false, fit_page: false,
        actual: false, toolbar: true, status: true, undo: false, redo: false, modified: false,
        protected: false, tool: None, color: Cmd::Black, size: Cmd::Medium,
    };
    const ALL: State = State { document: true, searched: true, undo: true, redo: true, modified: true, protected: true, ..NONE };

    #[test]
    fn access_keys_are_unique() {
        let unique = |labels: Vec<&str>| {
            let mut keys: Vec<_> = labels.iter().map(|l| access_key(l).expect(l)).collect();
            let n = keys.len();
            keys.sort();
            keys.dedup();
            assert_eq!(keys.len(), n, "{labels:?}");
        };
        unique(MENUS.iter().map(|m| m.0).collect());
        unique(MENUS.iter().map(|m| m.1).collect());
        for menu in MENUS {
            unique(menu.2.iter().flatten().map(|i| i.1).collect());
            unique(menu.2.iter().flatten().map(|i| i.2).collect());
        }
    }

    #[test]
    fn menus_fit_in_the_smallest_window() {
        let mut f = Fonts::load();
        let mut chrome = Chrome::new(&LAYOUT, &mut f);
        for menu in 0..MENUS.len() {
            chrome.open_menu(menu, true);
            let (r, _) = chrome.drop_down(&mut f, crate::x::MIN_W).unwrap();
            assert!(r.x + r.w <= crate::x::MIN_W && r.y + r.h <= crate::x::MIN_H, "{r:?}");
        }
        let last = chrome.tool_rects().last().unwrap().1;
        assert!(last.x + last.w <= crate::x::MIN_W);
    }

    #[test]
    fn keyboard_runs_menu_items() {
        let mut chrome = Chrome::new(&LAYOUT, &mut Fonts::load());
        assert_eq!(chrome.key(&ALL, 0xff54, false), Hit::Outside);
        assert_eq!(chrome.key(&ALL, 0xffc7, false), Hit::Used);
        chrome.key(&ALL, 0xff54, false);
        assert_eq!(chrome.key(&ALL, 0xff0d, false), Hit::Run(Cmd::Save));
        assert_eq!(chrome.open, None);
        chrome.key(&ALL, 0xffc7, false);
        chrome.key(&ALL, 0xff51, false);
        assert_eq!(chrome.key(&ALL, 0xff0d, false), Hit::Run(Cmd::About));
    }

    #[test]
    fn disabled_commands_do_nothing() {
        let mut chrome = Chrome::new(&LAYOUT, &mut Fonts::load());
        let none = NONE;
        chrome.open_menu(3, true);
        assert_eq!(chrome.key(&none, 0xff0d, false), Hit::Used);
        assert_eq!(chrome.open, Some(3));
    }

    #[test]
    fn toolbar_button_needs_release_inside() {
        let mut f = Fonts::load();
        let mut chrome = Chrome::new(&LAYOUT, &mut f);
        let r = chrome.tool_rects().next().unwrap().1;
        chrome.press(&mut f, &ALL, 400, r.x + 5, r.y + 5);
        assert_eq!(chrome.release(&mut f, &ALL, 400, 300, 200), Hit::Used);
        chrome.press(&mut f, &ALL, 400, r.x + 5, r.y + 5);
        assert_eq!(chrome.release(&mut f, &ALL, 400, r.x + 6, r.y + 5), Hit::Run(Cmd::Open));
    }
}
