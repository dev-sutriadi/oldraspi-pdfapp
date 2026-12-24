//! 16x16 pictures, one character per pixel.

use crate::chrome::Cmd;
pub use ruztpi_icons::color;
pub use ruztpi_icons::CHECK;
use ruztpi_icons::*;


/// Picture of a toolbar button.
pub fn tool(cmd: Cmd) -> &'static [&'static str] {
    match cmd {
        Cmd::Open => &OPEN,
        Cmd::Previous => &PREVIOUS,
        Cmd::Next => &NEXT,
        Cmd::ZoomIn => &ZOOM_IN,
        Cmd::ZoomOut => &ZOOM_OUT,
        Cmd::Actual => &ACTUAL,
        Cmd::FitWidth => &FIT_WIDTH,
        Cmd::FitPage => &FIT_PAGE,
        Cmd::RotateLeft => &ROTATE_LEFT,
        Cmd::RotateRight => &ROTATE_RIGHT,
        Cmd::Find => &FIND,
        _ => &[],
    }
}

/// Application icon as `_NET_WM_ICON` data: 16x16 and 32x32.
pub fn app_icon() -> Vec<u32> {
    crate::ruztpi::net_wm_icon()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icons_are_square() {
        let icons = [
            DOCUMENT, OPEN, PREVIOUS, NEXT, ZOOM_IN, ZOOM_OUT, ACTUAL, FIT_WIDTH, FIT_PAGE, FIND, ROTATE_LEFT, ROTATE_RIGHT,
        ];
        assert!(icons.iter().flatten().all(|row| row.len() == 16));
        assert_eq!(app_icon().len(), 2 + 256 + 2 + 1024);
    }
}
