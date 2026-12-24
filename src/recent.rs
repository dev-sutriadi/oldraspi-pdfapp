//! Remembers the page last read of each document, in `~/.config/rpdf/recent`.

use std::{
    env, fs,
    path::{Path, PathBuf},
};

const KEEP: usize = 50;

fn file() -> Option<PathBuf> {
    let config = env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .filter(|p| p.is_absolute())
        .or_else(|| Some(PathBuf::from(env::var_os("HOME")?).join(".config")))?;
    Some(config.join("rpdf/recent"))
}

/// Page (from 0) recorded for `document` in the text of the list.
fn lookup(list: &str, document: &str) -> Option<usize> {
    list.lines().find_map(|l| {
        let (page, path) = l.split_once('\t')?;
        (path == document).then(|| page.parse().ok())?
    })
}

/// The list with `document` moved to the front.
fn update(list: &str, document: &str, page: usize) -> String {
    let others = list.lines().filter(|l| l.split_once('\t').is_some_and(|(_, p)| p != document));
    let mut out = format!("{page}\t{document}\n");
    for line in others.take(KEEP - 1) {
        out.push_str(line);
        out.push('\n');
    }
    out
}

/// Names with a line break or that are not UTF-8 are not remembered.
fn key(document: &Path) -> Option<&str> {
    document.to_str().filter(|p| !p.contains(['\n', '\r']))
}

pub fn page(document: &Path) -> Option<usize> {
    lookup(&fs::read_to_string(file()?).ok()?, key(document)?)
}

/// Failing to remember is not worth bothering the reader about.
pub fn remember(document: &Path, page: usize) {
    let (Some(file), Some(document)) = (file(), key(document)) else { return };
    let list = fs::read_to_string(&file).unwrap_or_default();
    if let Some(dir) = file.parent() {
        let _ = fs::create_dir_all(dir);
    }
    let temporary = file.with_extension("tmp");
    if fs::write(&temporary, update(&list, document, page)).is_ok() {
        let _ = fs::rename(temporary, file);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_the_latest_documents() {
        let mut list = String::new();
        for i in 0..KEEP + 5 {
            list = update(&list, &format!("/a/{i}.pdf"), i);
        }
        assert_eq!(list.lines().count(), KEEP);
        assert_eq!(lookup(&list, "/a/54.pdf"), Some(54));
        assert_eq!(lookup(&list, "/a/0.pdf"), None);
        list = update(&list, "/a/30.pdf", 7);
        assert_eq!(list.lines().next(), Some("7\t/a/30.pdf"));
        assert_eq!(list.lines().count(), KEEP);
        assert_eq!(lookup("junk\nx\t/b.pdf\n", "/b.pdf"), None);
    }
}
