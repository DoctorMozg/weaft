use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicUsize, Ordering};

pub struct Scratch(pub PathBuf);

impl Scratch {
    pub fn new() -> Self {
        static NEXT_ID: AtomicUsize = AtomicUsize::new(0);
        loop {
            let index = NEXT_ID.fetch_add(1, Ordering::Relaxed);
            let path =
                std::env::temp_dir().join(format!("weaft-zip-{}-{index}", std::process::id()));
            match fs::create_dir(&path) {
                Ok(()) => return Self(path),
                Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => (),
                Err(error) => panic!("creating {}: {error}", path.display()),
            }
        }
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        drop(fs::remove_dir_all(&self.0));
    }
}

pub type Inventory = BTreeMap<String, Option<Vec<u8>>>;

pub fn inventory(root: &Path) -> Inventory {
    let mut entries = Inventory::new();
    inventory_at(root, "", &mut entries);
    entries
}

fn inventory_at(root: &Path, prefix: &str, entries: &mut Inventory) {
    for entry in fs::read_dir(root).unwrap() {
        let entry = entry.unwrap();
        let filename = entry.file_name();
        let name = format!("{prefix}{}", filename.to_str().unwrap());
        if entry.file_type().unwrap().is_dir() {
            let name = format!("{name}/");
            entries.insert(name.clone(), None);
            inventory_at(&entry.path(), &name, entries);
        } else {
            entries.insert(name, Some(fs::read(entry.path()).unwrap()));
        }
    }
}

pub fn materialize(root: &Path, entries: &Inventory) {
    fs::create_dir_all(root).unwrap();
    for (name, contents) in entries {
        let destination = root.join(name);
        if let Some(contents) = contents {
            write(&destination, contents);
        } else {
            fs::create_dir_all(destination).unwrap();
        }
    }
}

pub fn write(path: &Path, bytes: impl AsRef<[u8]>) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, bytes).unwrap();
}
