//! 16x16 pictures, one character per pixel.

use crate::{chrome::Cmd, edit::Kind};
pub use ruztpi_icons::color;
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
        Cmd::Save => &SAVE,
        Cmd::Undo => &UNDO,
        Cmd::Tool(Kind::Text) => &TEXT,
        Cmd::Tool(Kind::Note) => &NOTE,
        Cmd::Tool(Kind::Image) => &IMAGE,
        Cmd::Tool(Kind::Highlight) => &HIGHLIGHT,
        Cmd::Tool(Kind::Ink) => &PEN,
        Cmd::Tool(Kind::Arrow) => &ARROW,
        Cmd::Tool(Kind::Box) => &BOX,
        Cmd::Tool(Kind::Ellipse) => &ELLIPSE,
        Cmd::Tool(Kind::Cover) => &COVER,
        _ => &[],
    }
}

const SAVE: [&str; 16] = [
    "                ",
    "  ############  ",
    "  #b#wwwwww#b#  ",
    "  #b#wwwwww#b#  ",
    "  #b#wwwwww#b#  ",
    "  #b#wwwwww#b#  ",
    "  #bb######bb#  ",
    "  #bbbbbbbbbb#  ",
    "  #bb#######b#  ",
    "  #bb####ww#b#  ",
    "  #bb####ww#b#  ",
    "  #bb####ww#b#  ",
    "   ###########  ",
    "                ",
    "                ",
    "                ",
];
const UNDO: [&str; 16] = [
    "                ",
    "                ",
    "                ",
    "      b         ",
    "     bb         ",
    "    bbbbbbb     ",
    "   bbbbbbbbbb   ",
    "    bbbbbbbbbb  ",
    "     bb    bbb  ",
    "      b     bb  ",
    "            bb  ",
    "           bbb  ",
    "         bbbb   ",
    "                ",
    "                ",
    "                ",
];
const TEXT: [&str; 16] = [
    "                ",
    "                ",
    " ############## ",
    " ##    ##    ## ",
    " #     ##     # ",
    "       ##       ",
    "       ##       ",
    "       ##       ",
    "       ##       ",
    "       ##       ",
    "       ##       ",
    "       ##       ",
    "     ######     ",
    "                ",
    "                ",
    "                ",
];
const HIGHLIGHT: [&str; 16] = [
    "                ",
    "           ###  ",
    "          #tt## ",
    "         #tttt# ",
    "        #tttt#  ",
    "       #tttt#   ",
    "      #wwtt#    ",
    "     #wwww#     ",
    "     #www#      ",
    "    ###         ",
    "   ##           ",
    "                ",
    "  yyyyyyyyyyyy  ",
    "  yyyyyyyyyyyy  ",
    "                ",
    "                ",
];
const PEN: [&str; 16] = [
    "                ",
    "            ##  ",
    "           #tt# ",
    "          #tttt#",
    "         #yytt# ",
    "        #yyyy#  ",
    "       #yyyy#   ",
    "      #yyyy#    ",
    "     #yyyy#     ",
    "    #wyyy#      ",
    "    #wwy#       ",
    "   #####        ",
    "   ##           ",
    "                ",
    "  b  bb  bb  bbb",
    "   bb  bb  bb   ",
];
const BOX: [&str; 16] = [
    "                ",
    "                ",
    " tttttttttttttt ",
    " tttttttttttttt ",
    " tt          tt ",
    " tt          tt ",
    " tt          tt ",
    " tt          tt ",
    " tt          tt ",
    " tt          tt ",
    " tt          tt ",
    " tttttttttttttt ",
    " tttttttttttttt ",
    "                ",
    "                ",
    "                ",
];
const COVER: [&str; 16] = [
    "                ",
    "                ",
    "      #####     ",
    "     #wwwww#    ",
    "    #wwwwww#    ",
    "   #wwwwwww#    ",
    "  ########w#    ",
    " #ttttttt#w#    ",
    " #ttttttt#w#    ",
    " #ttttttt##     ",
    " #########      ",
    "                ",
    "                ",
    " ############## ",
    "                ",
    "                ",
];

const NOTE: [&str; 16] = [
    "                ",
    "                ",
    " ############## ",
    " #yyyyyyyyyyyy# ",
    " #y########yyy# ",
    " #yyyyyyyyyyyy# ",
    " #y##########y# ",
    " #yyyyyyyyyyyy# ",
    " #y##########y# ",
    " #yyyyyyyyyyyy# ",
    " #y######yyyyy# ",
    " #yyyyyyyy##### ",
    " #yyyyyyyy#yy#  ",
    " #########y##   ",
    " ##########     ",
    "                ",
];
const IMAGE: [&str; 16] = [
    "                ",
    "################",
    "#wwwwwwwwwwwwww#",
    "#wccccccccccccw#",
    "#wccccccccyyccw#",
    "#wccccccccyyccw#",
    "#wccccgcccccccw#",
    "#wcccgggccccccw#",
    "#wccgggggccgccw#",
    "#wcgggggggggggw#",
    "#wggggggggggggw#",
    "#wwwwwwwwwwwwww#",
    "################",
    "                ",
    "                ",
    "                ",
];
const ARROW: [&str; 16] = [
    "                ",
    "                ",
    "       ttttttt  ",
    "        tttttt  ",
    "         ttttt  ",
    "        tttttt  ",
    "       ttt ttt  ",
    "      ttt   tt  ",
    "     ttt     t  ",
    "    ttt         ",
    "   ttt          ",
    "  ttt           ",
    " ttt            ",
    " tt             ",
    "                ",
    "                ",
];
const ELLIPSE: [&str; 16] = [
    "                ",
    "                ",
    "     tttttt     ",
    "   tttttttttt   ",
    "  ttt      ttt  ",
    " tt          tt ",
    " tt          tt ",
    " tt          tt ",
    "  ttt      ttt  ",
    "   tttttttttt   ",
    "     tttttt     ",
    "                ",
    "                ",
    "                ",
    "                ",
    "                ",
];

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
            SAVE, UNDO, TEXT, HIGHLIGHT, PEN, BOX, COVER,
            NOTE, IMAGE, ARROW, ELLIPSE,
        ];
        assert!(icons.iter().flatten().all(|row| row.len() == 16));
        assert_eq!(app_icon().len(), 2 + 256 + 2 + 1024);
    }
}
