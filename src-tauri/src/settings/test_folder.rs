//! A folder for one test, removed when the test ends.

use std::{
    env, fs,
    path::PathBuf,
    process,
    sync::atomic::{AtomicU64, Ordering},
};

use super::file::FILE_NAME;

static SEQUENCE: AtomicU64 = AtomicU64::new(0);

pub(super) struct TestFolder(PathBuf);

impl TestFolder {
    pub(super) fn new() -> Self {
        let folder = env::temp_dir().join(format!(
            "prompter-settings-test-{}-{}",
            process::id(),
            SEQUENCE.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir_all(&folder).expect("a test folder should be creatable");
        Self(folder)
    }

    pub(super) fn settings(&self) -> PathBuf {
        self.0.join(FILE_NAME)
    }

    /// The name and the content of every file, in the order of their names.
    pub(super) fn files(&self) -> Vec<(String, String)> {
        let mut files: Vec<_> = fs::read_dir(&self.0)
            .expect("the test folder should be readable")
            .map(|entry| entry.expect("its entries should be readable"))
            .filter(|entry| entry.path().is_file())
            .map(|entry| {
                let content = fs::read(entry.path()).expect("its files should be readable");
                (
                    entry.file_name().to_string_lossy().into_owned(),
                    String::from_utf8_lossy(&content).into_owned(),
                )
            })
            .collect();
        files.sort();
        files
    }
}

impl Drop for TestFolder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
