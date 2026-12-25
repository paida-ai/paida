//! Private storage per settings test. Never change global configuration paths.
use paida_generation::Catalogue;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicU64, Ordering},
};

static SEQ: AtomicU64 = AtomicU64::new(0);

pub(super) struct TestDevice {
    pub dir: PathBuf,
    pub path: PathBuf,
}

impl TestDevice {
    pub fn new(tag: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "paida-settings-{}-{}-{tag}",
            std::process::id(),
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&dir).unwrap();
        let path = dir.join("generation.json");
        Self { dir, path }
    }
}

impl Drop for TestDevice {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.dir);
    }
}

pub(super) fn bind_fixture(catalogue: Catalogue, dir: &Path) -> Catalogue {
    if catalogue.managed || catalogue.issue.is_some() {
        return catalogue;
    }
    let mut file = dir.join("generation.json");
    // A test may launch several independent UI instances in a single fixture.
    if file.exists() {
        file = dir.join(format!(
            "fixture-{}.json",
            SEQ.fetch_add(1, Ordering::Relaxed)
        ));
    }
    catalogue.for_new_file(&file).unwrap()
}
