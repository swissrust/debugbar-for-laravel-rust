use std::collections::VecDeque;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use crate::entry::{Entry, Summary};
use crate::insights::Limits;

/// The most recent entries. Clones share the same entries.
///
/// With a directory, every entry is also a JSON file there, so entries outlive a restart and the
/// web server shows what a queue worker or a command recorded in its own process.
#[derive(Clone)]
pub struct Store {
    inner: Arc<Inner>,
}

struct Inner {
    capacity: usize,
    limits: Limits,
    directory: Option<PathBuf>,
    entries: Mutex<VecDeque<Entry>>,
}

impl Store {
    /// A store that keeps the newest `capacity` entries, in memory and, with a directory, on disk.
    pub fn new(capacity: usize, limits: Limits, directory: Option<PathBuf>) -> Self {
        Self {
            inner: Arc::new(Inner {
                capacity: capacity.max(1),
                limits,
                directory,
                entries: Mutex::default(),
            }),
        }
    }

    pub(crate) fn limits(&self) -> Limits {
        self.inner.limits
    }

    /// Stores an entry, and drops the oldest one when the store is full.
    pub fn push(&self, entry: Entry) {
        self.write(&entry);

        let mut entries = self.entries();
        entries.push_back(entry);
        self.keep_newest(&mut entries);
    }

    /// The entry with this ID, or the newest one for `latest`.
    pub fn find(&self, id: &str) -> Option<Entry> {
        self.load_from_directory();
        let entries = self.entries();

        if id == "latest" {
            return entries.back().cloned();
        }

        entries.iter().find(|entry| entry.id == id).cloned()
    }

    /// The stored entries, newest first.
    pub fn summaries(&self) -> Vec<Summary> {
        self.load_from_directory();

        self.entries().iter().rev().map(Summary::from).collect()
    }

    /// Changes a stored entry, and looks for its insights again.
    pub(crate) fn amend(&self, id: &str, change: impl FnOnce(&mut Entry)) {
        let mut entries = self.entries();
        let Some(entry) = entries.iter_mut().find(|entry| entry.id == id) else {
            return;
        };

        change(entry);
        entry.insights = crate::insights::find(entry, self.inner.limits);
        self.write(entry);
    }

    fn entries(&self) -> MutexGuard<'_, VecDeque<Entry>> {
        self.inner.entries.lock().unwrap_or_else(PoisonError::into_inner)
    }

    fn keep_newest(&self, entries: &mut VecDeque<Entry>) {
        entries.make_contiguous().sort_by(|a, b| a.id.cmp(&b.id));

        while entries.len() > self.inner.capacity {
            if let (Some(oldest), Some(directory)) = (entries.pop_front(), &self.inner.directory) {
                let _ = fs::remove_file(file_of(directory, &oldest.id));
            }
        }
    }

    // A debugbar that can't write its files still shows the entries it holds in memory...
    fn write(&self, entry: &Entry) {
        let Some(directory) = &self.inner.directory else {
            return;
        };
        let Ok(json) = serde_json::to_vec(entry) else {
            return;
        };

        if !directory.exists() {
            let _ = fs::create_dir_all(directory);
            let _ = fs::write(directory.join(".gitignore"), "*\n");
            only_for_the_owner(directory, 0o700);
        }
        let file = file_of(directory, &entry.id);
        let _ = fs::write(&file, json);
        only_for_the_owner(&file, 0o600);
    }

    /// Picks up the entries that another process wrote, or this one wrote before a restart.
    fn load_from_directory(&self) {
        let Some(directory) = &self.inner.directory else {
            return;
        };
        let Ok(files) = fs::read_dir(directory) else {
            return;
        };

        let mut entries = self.entries();
        let oldest_kept = match entries.front() {
            Some(entry) if entries.len() >= self.inner.capacity => entry.id.clone(),
            _ => String::new(),
        };
        let unknown: Vec<PathBuf> = files
            .filter_map(|file| Some(file.ok()?.path()))
            .filter(|path| path.extension().is_some_and(|extension| extension == "json"))
            .filter(|path| {
                path.file_stem()
                    .and_then(|id| id.to_str())
                    .is_some_and(|id| id > oldest_kept.as_str() && !entries.iter().any(|entry| entry.id == id))
            })
            .collect();

        if unknown.is_empty() {
            return;
        }

        entries.extend(
            unknown
                .iter()
                .filter_map(|path| serde_json::from_slice::<Entry>(&fs::read(path).ok()?).ok()),
        );
        self.keep_newest(&mut entries);
    }
}

fn file_of(directory: &Path, id: &str) -> PathBuf {
    directory.join(format!("{id}.json"))
}

/// The records hold sessions, headers, and queries: nobody else on the machine reads them.
#[cfg(unix)]
fn only_for_the_owner(path: &std::path::Path, mode: u32) {
    use std::os::unix::fs::PermissionsExt;

    let _ = fs::set_permissions(path, fs::Permissions::from_mode(mode));
}

#[cfg(not(unix))]
fn only_for_the_owner(_path: &std::path::Path, _mode: u32) {}
