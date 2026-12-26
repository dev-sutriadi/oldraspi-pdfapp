//! The versions of a changed document: copies in a private folder, so that every change can
//! be undone and the user's file is only written on "Save". Knows nothing about X11.

use std::{
    env, fs, io,
    os::unix::fs::{DirBuilderExt, PermissionsExt},
    path::{Path, PathBuf},
    process,
};

/// Changes that can be undone.
const KEEP: usize = 10;

/// The private folder of this run, removed again when it ends.
pub struct Scratch {
    pub dir: PathBuf,
    next: u32,
}

impl Scratch {
    pub fn new() -> Self {
        let base = env::var_os("XDG_CACHE_HOME")
            .map(PathBuf::from)
            .filter(|p| p.is_absolute())
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".cache")))
            .unwrap_or_else(env::temp_dir)
            .join("rpdf");
        remove_stale(&base);
        Scratch { dir: base.join(process::id().to_string()), next: 0 }
    }

    /// Name for a new version. Creates the folder on the first use.
    pub fn file(&mut self) -> io::Result<PathBuf> {
        fs::DirBuilder::new().recursive(true).mode(0o700).create(&self.dir)?;
        self.next += 1;
        Ok(self.dir.join(format!("{}.pdf", self.next)))
    }

    pub fn owns(&self, path: &Path) -> bool {
        path.starts_with(&self.dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

/// Folders left behind by runs that were killed.
fn remove_stale(base: &Path) {
    let Ok(list) = fs::read_dir(base) else { return };
    for entry in list.flatten() {
        let name = entry.file_name();
        let Some(pid) = name.to_str().and_then(|n| n.parse::<u32>().ok()) else { continue };
        if !Path::new(&format!("/proc/{pid}")).exists() {
            let _ = fs::remove_dir_all(entry.path());
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub struct Version {
    pub path: PathBuf,
    pub password: String,
}

pub struct History {
    versions: Vec<Version>,
    at: usize,
    /// The version that equals the user's file, if it is still kept.
    saved: Option<usize>,
}

impl History {
    pub fn new(path: PathBuf, password: String) -> Self {
        History { versions: vec![Version { path, password }], at: 0, saved: Some(0) }
    }

    pub fn current(&self) -> &Version {
        &self.versions[self.at]
    }

    pub fn modified(&self) -> bool {
        self.saved != Some(self.at)
    }

    pub fn can_undo(&self) -> bool {
        self.at > 0
    }

    pub fn can_redo(&self) -> bool {
        self.at + 1 < self.versions.len()
    }

    /// The version one step back or forward, without going there yet.
    pub fn neighbour(&self, forward: bool) -> Option<&Version> {
        let at = if forward { self.at.checked_add(1)? } else { self.at.checked_sub(1)? };
        self.versions.get(at)
    }

    pub fn step(&mut self, forward: bool) {
        if self.neighbour(forward).is_some() {
            self.at = if forward { self.at + 1 } else { self.at - 1 };
        }
    }

    /// Adds the result of a change and returns the files that are no longer needed.
    pub fn push(&mut self, version: Version) -> Vec<PathBuf> {
        let mut dropped: Vec<PathBuf> = self.versions.drain(self.at + 1..).map(|v| v.path).collect();
        if self.saved.is_some_and(|s| s > self.at) {
            self.saved = None;
        }
        self.versions.push(version);
        self.at += 1;
        if self.versions.len() > KEEP + 1 {
            dropped.push(self.versions.remove(0).path);
            self.at -= 1;
            self.saved = self.saved.and_then(|s| s.checked_sub(1));
        }
        dropped
    }

    /// Writes the current version to `target`. Versions that are `target` itself are first
    /// copied aside, so that undoing still finds what was there.
    pub fn save(&mut self, target: &Path, scratch: &mut Scratch) -> io::Result<()> {
        let same = |a: &Path| a == target || fs::canonicalize(a).ok().is_some_and(|a| fs::canonicalize(target).ok() == Some(a));
        if same(&self.current().path) {
            self.saved = Some(self.at);
            return Ok(());
        }
        for version in &mut self.versions {
            if same(&version.path) {
                let copy = scratch.file()?;
                fs::copy(&version.path, &copy)?;
                version.path = copy;
            }
        }
        write_over(&self.current().path, target)?;
        self.saved = Some(self.at);
        Ok(())
    }
}

/// Copies `source` to `target` so that `target` is never left half written.
pub fn write_over(source: &Path, target: &Path) -> io::Result<()> {
    // Writing through a link keeps the link.
    let target = fs::canonicalize(target).unwrap_or_else(|_| target.to_path_buf());
    let folder = target.parent().filter(|p| !p.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let temporary = folder.join(format!(".rpdf-save-{}", process::id()));
    let mode = fs::metadata(&target).ok().map(|m| m.permissions().mode());
    let result = fs::copy(source, &temporary)
        .and_then(|_| {
            // A new file gets the usual rights, not those of the private copy.
            fs::set_permissions(&temporary, fs::Permissions::from_mode(mode.unwrap_or(0o644)))?;
            fs::File::open(&temporary)?.sync_all()
        })
        .and_then(|()| fs::rename(&temporary, &target));
    if result.is_err() {
        let _ = fs::remove_file(&temporary);
    }
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saving_over_the_original_keeps_undo() {
        let root = env::temp_dir().join(format!("rpdf-history-{}", process::id()));
        let _ = fs::remove_dir_all(&root);
        fs::create_dir_all(&root).unwrap();
        let file = root.join("a.pdf");
        fs::write(&file, "one").unwrap();
        let mut scratch = Scratch { dir: root.join("scratch"), next: 0 };
        let mut history = History::new(file.clone(), String::new());
        assert!(!history.modified() && !history.can_undo());
        let second = scratch.file().unwrap();
        fs::write(&second, "two").unwrap();
        history.push(Version { path: second, password: "p".into() });
        assert!(history.modified() && history.can_undo() && !history.can_redo());
        history.save(&file, &mut scratch).unwrap();
        assert!(!history.modified());
        assert_eq!(fs::read_to_string(&file).unwrap(), "two");
        history.step(false);
        assert!(history.modified() && history.can_redo());
        assert_eq!(fs::read_to_string(&history.current().path).unwrap(), "one");
        history.save(&root.join("b.pdf"), &mut scratch).unwrap();
        assert_eq!(fs::read_to_string(root.join("b.pdf")).unwrap(), "one");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn old_versions_are_dropped() {
        let mut history = History::new("/0".into(), String::new());
        let mut dropped = Vec::new();
        for i in 1..=KEEP + 2 {
            dropped.extend(history.push(Version { path: i.to_string().into(), password: String::new() }));
        }
        assert_eq!(dropped, [PathBuf::from("/0"), PathBuf::from("1")]);
        history.step(false);
        history.step(false);
        let gone = history.push(Version { path: "x".into(), password: String::new() });
        assert_eq!(gone.len(), 2);
    }
}
