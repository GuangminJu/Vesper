use std::{
    fs,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

use crate::safe_join;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TrashEntry {
    pub id: String,
    pub original_path: PathBuf,
    pub trashed_at: DateTime<Utc>,
    pub size_bytes: u64,
}

#[derive(Debug, Clone)]
pub struct TrashStore {
    root: PathBuf,
}

impl TrashStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn move_to_trash(&self, path: &Path) -> Result<TrashEntry> {
        if !path.exists() {
            return Err(Error::NotFound(path.display().to_string()));
        }
        fs::create_dir_all(&self.root)?;
        let id = uuid::Uuid::new_v4().to_string();
        let target = self.root.join(&id);
        let size_bytes = if path.is_dir() {
            walkdir::WalkDir::new(path)
                .into_iter()
                .filter_map(|entry| entry.ok())
                .filter(|entry| entry.file_type().is_file())
                .filter_map(|entry| entry.metadata().ok())
                .map(|metadata| metadata.len())
                .sum()
        } else {
            fs::metadata(path)?.len()
        };
        fs::rename(path, &target)?;
        let entry = TrashEntry {
            id,
            original_path: path.to_path_buf(),
            trashed_at: Utc::now(),
            size_bytes,
        };
        fs::write(
            self.root.join(format!("{}.json", entry.id)),
            serde_json::to_vec(&entry)?,
        )?;
        Ok(entry)
    }

    pub fn list(&self) -> Result<Vec<TrashEntry>> {
        if !self.root.exists() {
            return Ok(Vec::new());
        }
        let mut entries = Vec::new();
        for file in fs::read_dir(&self.root)? {
            let file = file?;
            if file.file_type()?.is_file()
                && file.path().extension().is_some_and(|ext| ext == "json")
            {
                entries.push(serde_json::from_slice(&fs::read(file.path())?)?);
            }
        }
        Ok(entries)
    }

    pub fn restore(&self, id: &str) -> Result<PathBuf> {
        let metadata = self.root.join(format!("{id}.json"));
        let entry: TrashEntry = serde_json::from_slice(&fs::read(metadata)?)?;
        let source = self.root.join(&entry.id);
        if let Some(parent) = entry.original_path.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::rename(source, &entry.original_path)?;
        fs::remove_file(self.root.join(format!("{id}.json")))?;
        Ok(entry.original_path)
    }

    pub fn purge(&self, id: &str) -> Result<()> {
        let target = safe_join(&self.root, id)?;
        if target.is_dir() {
            fs::remove_dir_all(target)?;
        } else if target.exists() {
            fs::remove_file(target)?;
        }
        let _ = fs::remove_file(self.root.join(format!("{id}.json")));
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn trash_round_trip_restores_file() {
        let directory = tempfile::tempdir().unwrap();
        let file = directory.path().join("file.txt");
        std::fs::write(&file, "hello").unwrap();
        let store = TrashStore::new(directory.path().join("trash"));
        let entry = store.move_to_trash(&file).unwrap();
        assert!(!file.exists());
        store.restore(&entry.id).unwrap();
        assert_eq!(std::fs::read_to_string(file).unwrap(), "hello");
    }
}
