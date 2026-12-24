//! The menus and toolbar of this application, drawn by `ruztpi-ui`.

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
    About,
}

/// What the commands need to know to look enabled or checked.
#[derive(Clone, Copy, Default)]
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
}

impl ruztpi_ui::State<Cmd> for State {
    fn enabled(&self, cmd: Cmd) -> bool {
        match cmd {
            Cmd::Previous | Cmd::First => self.document && !self.first,
            Cmd::Next | Cmd::Last => self.document && !self.last,
            Cmd::GoTo | Cmd::ZoomIn | Cmd::ZoomOut | Cmd::Actual | Cmd::FitWidth | Cmd::FitPage
            | Cmd::RotateLeft | Cmd::RotateRight | Cmd::Find => self.document,
            Cmd::FindNext | Cmd::FindPrevious => self.searched,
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

const MENUS: [(&str, &str, &[Item]); 4] = [
    ("&Berkas", "&File", &[
        Some((Cmd::Open, "&Buka...", "&Open...", "Ctrl+O")),
        None,
        Some((Cmd::Exit, "&Keluar", "E&xit", "Q")),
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
        Some((Cmd::RotateLeft, "Putar ke k&iri", "Rotate l&eft", "L")),
        Some((Cmd::RotateRight, "Putar ke kana&n", "Rotate &right", "R")),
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
    ("Ba&ntuan", "&Help", &[
        Some((Cmd::About, "&Tentang rpdf...", "&About rpdf...", "")),
    ]),
];

/// Toolbar buttons; `None` is a gap between groups.
const TOOLS: [Option<Cmd>; 14] = [
    Some(Cmd::Open), None,
    Some(Cmd::Previous), Some(Cmd::Next), None,
    Some(Cmd::ZoomIn), Some(Cmd::ZoomOut), Some(Cmd::Actual), Some(Cmd::FitWidth), Some(Cmd::FitPage), None,
    Some(Cmd::RotateLeft), Some(Cmd::RotateRight), Some(Cmd::Find),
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
        Cmd::About => tr("Versi dan lisensi", "Version and license"),
    }
}

pub static LAYOUT: ruztpi_ui::Layout<Cmd> = ruztpi_ui::Layout {
    menus: &MENUS,
    tools: &TOOLS,
    icon: icons::tool,
    color: icons::color,
    hint,
    fields: &[96, 52, 72],
};

#[cfg(test)]
mod tests {
    use super::*;
    use crate::draw::Fonts;
    use ruztpi_ui::chrome::access_key;

    const ALL: State = State {
        document: true, first: false, last: false, searched: true, fit_width: false, fit_page: false,
        actual: false, toolbar: true, status: true,
    };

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
        // The separator after the first item is skipped.
        chrome.key(&ALL, 0xff54, false);
        assert_eq!(chrome.key(&ALL, 0xff0d, false), Hit::Run(Cmd::Exit));
        assert_eq!(chrome.open, None);
        chrome.key(&ALL, 0xffc7, false);
        chrome.key(&ALL, 0xff51, false);
        assert_eq!(chrome.key(&ALL, 0xff0d, false), Hit::Run(Cmd::About));
    }

    #[test]
    fn disabled_commands_do_nothing() {
        let mut chrome = Chrome::new(&LAYOUT, &mut Fonts::load());
        let none = State { toolbar: true, ..Default::default() };
        chrome.open_menu(2, true);
        assert_eq!(chrome.key(&none, 0xff0d, false), Hit::Used);
        assert_eq!(chrome.open, Some(2));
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
