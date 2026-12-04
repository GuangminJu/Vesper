use std::{path::Path, sync::Arc};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use zf_core::{Error, Result};

#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct Memory {
    pub id: String,
    pub content: String,
    pub tags: Vec<String>,
    pub metadata: Value,
    pub created_at: DateTime<Utc>,
}

#[derive(Clone)]
pub struct MemoryStore {
    connection: Arc<std::sync::Mutex<Connection>>,
}

impl MemoryStore {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        let connection =
            Connection::open(path).map_err(|error| Error::Storage(error.to_string()))?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS memories (
                    id TEXT PRIMARY KEY,
                    content TEXT NOT NULL,
                    tags TEXT NOT NULL,
                    metadata TEXT NOT NULL,
                    created_at TEXT NOT NULL
                );
                CREATE VIRTUAL TABLE IF NOT EXISTS memories_fts USING fts5(
                    content, tags, content='memories', content_rowid='rowid'
                );
                CREATE TRIGGER IF NOT EXISTS memories_ai AFTER INSERT ON memories BEGIN
                    INSERT INTO memories_fts(rowid, content, tags)
                    VALUES (new.rowid, new.content, new.tags);
                END;
                CREATE TRIGGER IF NOT EXISTS memories_ad AFTER DELETE ON memories BEGIN
                    INSERT INTO memories_fts(memories_fts, rowid, content, tags)
                    VALUES ('delete', old.rowid, old.content, old.tags);
                END;",
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(Self {
            connection: Arc::new(std::sync::Mutex::new(connection)),
        })
    }

    pub fn add(&self, content: String, tags: Vec<String>, metadata: Value) -> Result<Memory> {
        if content.trim().is_empty() {
            return Err(Error::InvalidRequest(
                "memory content cannot be empty".into(),
            ));
        }
        let memory = Memory {
            id: uuid::Uuid::new_v4().to_string(),
            content,
            tags,
            metadata,
            created_at: Utc::now(),
        };
        let connection = self.lock();
        connection
            .execute(
                "INSERT INTO memories (id, content, tags, metadata, created_at)
                 VALUES (?1, ?2, ?3, ?4, ?5)",
                params![
                    memory.id,
                    memory.content,
                    serde_json::to_string(&memory.tags)?,
                    serde_json::to_string(&memory.metadata)?,
                    memory.created_at.to_rfc3339()
                ],
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(memory)
    }

    pub fn get(&self, id: &str) -> Result<Memory> {
        let connection = self.lock();
        connection
            .query_row("SELECT * FROM memories WHERE id = ?1", [id], row_to_memory)
            .optional()
            .map_err(|error| Error::Storage(error.to_string()))?
            .ok_or_else(|| Error::NotFound(format!("memory {id}")))
    }

    pub fn search(&self, query: &str, limit: i64) -> Result<Vec<Memory>> {
        let connection = self.lock();
        let mut statement = connection
            .prepare(
                "SELECT m.* FROM memories m
                 JOIN memories_fts f ON f.rowid = m.rowid
                 WHERE memories_fts MATCH ?1
                 ORDER BY rank LIMIT ?2",
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        let rows = statement
            .query_map(params![query, limit], row_to_memory)
            .map_err(|error| Error::Storage(error.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| Error::Storage(error.to_string()))
    }

    pub fn delete(&self, id: &str) -> Result<bool> {
        let connection = self.lock();
        let affected = connection
            .execute("DELETE FROM memories WHERE id = ?1", [id])
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(affected > 0)
    }

    pub fn list(&self, limit: i64) -> Result<Vec<Memory>> {
        let connection = self.lock();
        let mut statement = connection
            .prepare("SELECT * FROM memories ORDER BY created_at DESC LIMIT ?1")
            .map_err(|error| Error::Storage(error.to_string()))?;
        let rows = statement
            .query_map([limit], row_to_memory)
            .map_err(|error| Error::Storage(error.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| Error::Storage(error.to_string()))
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn row_to_memory(row: &rusqlite::Row<'_>) -> rusqlite::Result<Memory> {
    Ok(Memory {
        id: row.get(0)?,
        content: row.get(1)?,
        tags: serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or_default(),
        metadata: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or(Value::Null),
        created_at: DateTime::parse_from_rfc3339(&row.get::<_, String>(4)?)
            .map(|value| value.with_timezone(&Utc))
            .unwrap_or_else(|_| Utc::now()),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn full_text_search_returns_memory() {
        let directory = tempfile::tempdir().unwrap();
        let store = MemoryStore::open(directory.path().join("memory.db")).unwrap();
        store
            .add(
                "Rust ownership rules".into(),
                vec!["rust".into()],
                serde_json::json!({}),
            )
            .unwrap();
        let found = store.search("ownership", 10).unwrap();
        assert_eq!(found.len(), 1);
    }
}
