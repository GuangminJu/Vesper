use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    fs,
    path::{Path, PathBuf},
};

use chrono::{DateTime, Utc};
use rusqlite::{params, Connection, OpenFlags, OptionalExtension};
use serde::Serialize;
use serde_json::{json, Value};
use zf_core::{Error, Result};

use crate::{storage_error, Storage};

#[derive(Debug, Default, Serialize)]
pub struct ImportReport {
    pub sessions: usize,
    pub messages: usize,
    pub inserted_sessions: usize,
    pub inserted_messages: usize,
    pub nodes: usize,
    pub links: usize,
    pub projects: usize,
    pub members: usize,
}

struct LegacySession {
    title: String,
    created: i64,
    updated: i64,
}

#[derive(Serialize)]
pub struct LegacyMessage {
    id: String,
    role: String,
    content: String,
    created_at: DateTime<Utc>,
    model: Option<String>,
    parent: Option<String>,
}

struct Sources {
    chat: Connection,
    roles: Connection,
    projects: Connection,
    root: PathBuf,
}

impl Sources {
    fn open(root: &Path) -> Result<Self> {
        let root = root.canonicalize()?;
        let directory = root.join("private").join("db");
        let split = directory.join("zf3d_chat.db").is_file();
        let open = |name: &str| {
            let name = if split { name } else { "zf3d_canvas.db" };
            readonly(&root, &directory.join(name))
        };
        Ok(Self {
            chat: open("zf3d_chat.db")?,
            roles: open("zf3d_roles.db")?,
            projects: open("zf3d_projects.db")?,
            root,
        })
    }
}

fn readonly(root: &Path, file: &Path) -> Result<Connection> {
    let path = file.canonicalize()?;
    if !path.starts_with(root) {
        return Err(Error::InvalidRequest(
            "legacy database escaped its source folder".into(),
        ));
    }
    let db = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NO_MUTEX,
    )
    .map_err(storage_error)?;
    db.execute_batch("PRAGMA trusted_schema = OFF; PRAGMA query_only = ON; BEGIN")
        .map_err(storage_error)?;
    Ok(db)
}

fn columns(db: &Connection, table: &str) -> Result<HashSet<String>> {
    let mut statement = db
        .prepare(&format!("PRAGMA table_info({table})"))
        .map_err(storage_error)?;
    let rows = statement
        .query_map([], |row| row.get(1))
        .map_err(storage_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(storage_error)
}

fn records<T, F>(db: &Connection, sql: &str, bind: F) -> Result<Vec<T>>
where
    F: FnMut(&rusqlite::Row<'_>) -> rusqlite::Result<T>,
{
    let mut stmt = db.prepare(sql).map_err(storage_error)?;
    let rows = stmt.query_map([], bind).map_err(storage_error)?;
    rows.collect::<rusqlite::Result<_>>().map_err(storage_error)
}

fn date(value: i64) -> DateTime<Utc> {
    DateTime::from_timestamp_millis(value).unwrap_or_default()
}

fn legacy_id(id: &str) -> String {
    format!("legacy:{id}")
}

pub(crate) fn import(storage: &Storage, root: &Path) -> Result<ImportReport> {
    let sources = Sources::open(root)?;
    let mut sessions = BTreeMap::new();
    for (id, title, created, updated) in records(&sources.chat,
        "SELECT id, COALESCE(name, ''), COALESCE(created_at,0), COALESCE(updated_at,0) FROM sessions",
        |row| Ok((row.get::<_, String>(0)?, row.get(1)?, row.get(2)?, row.get(3)?)))?
    {
        sessions.insert(id, LegacySession { title, created, updated });
    }
    let mut messages = Vec::new();
    let mut active_items = HashSet::new();
    for (table, archive) in [("chat_history", false), ("chat_history_archive", true)] {
        let available = columns(&sources.chat, table)?;
        if archive && available.is_empty() {
            continue;
        }
        let model = if available.contains("model_id") {
            "model_id"
        } else {
            "NULL"
        };
        let parent = if available.contains("parent_id") {
            "CAST(parent_id AS TEXT)"
        } else {
            "NULL"
        };
        let name = if archive {
            "COALESCE(session_name, '')"
        } else {
            "''"
        };
        let sql = format!("SELECT id, session_id, COALESCE(role,''), COALESCE(content,''), COALESCE(created_at,0), {model}, {parent}, {name} FROM {table} ORDER BY id");
        for (id, session, role, content, time, model, parent, name) in
            records(&sources.chat, &sql, |row| {
                Ok((
                    row.get::<_, i64>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, String>(3)?,
                    row.get(4)?,
                    row.get(5)?,
                    row.get(6)?,
                    row.get(7)?,
                ))
            })?
        {
            let key = (session.clone(), role.clone(), time, content.clone());
            if archive && active_items.contains(&key) {
                continue;
            }
            if !archive {
                active_items.insert(key);
            }
            let entry = sessions.entry(session.clone()).or_insert(LegacySession {
                title: name,
                created: time,
                updated: time,
            });
            entry.updated = entry.updated.max(time);
            messages.push((
                session,
                LegacyMessage {
                    id: format!("{table}:{id}"),
                    role,
                    content,
                    created_at: date(time),
                    model,
                    parent,
                },
                archive,
                id,
            ));
        }
    }
    let (layout, nodes, links, projects, members) = canvas(&sources, &mut sessions)?;
    let mut report = ImportReport {
        sessions: sessions.len(),
        messages: messages.len(),
        nodes,
        links,
        projects,
        members,
        ..Default::default()
    };
    let mut db = storage.lock();
    let tx = db.transaction().map_err(storage_error)?;
    for (id, session) in sessions {
        let title = if session.title.trim().is_empty() {
            "旧版会话"
        } else {
            &session.title
        };
        report.inserted_sessions += tx.execute(
            "INSERT OR IGNORE INTO sessions(id,title,created_at,updated_at,metadata) VALUES(?1,?2,?3,?4,?5)",
            params![legacy_id(&id), title, date(session.created).to_rfc3339(), date(session.updated).to_rfc3339(),
                json!({"source":"legacy","legacy_id":id}).to_string()],
        ).map_err(storage_error)?;
    }
    for (session, message, archive, ordinal) in messages {
        report.inserted_messages += tx.execute(
            "INSERT OR IGNORE INTO legacy_messages(session_id,id,role,content,created_at,model,parent,archive,ordinal)
             VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9)",
            params![legacy_id(&session),message.id,message.role,message.content,message.created_at.to_rfc3339(),
                message.model,message.parent,archive,ordinal],
        ).map_err(storage_error)?;
    }
    // A new snapshot adds records while the UI keeps existing positions and deletions.
    tx.execute(
        "INSERT INTO legacy_canvas(id, document) VALUES(1, ?1)
        ON CONFLICT(id) DO UPDATE SET document = excluded.document",
        [layout.to_string()],
    )
    .map_err(storage_error)?;
    tx.commit().map_err(storage_error)?;
    Ok(report)
}

fn extras(available: &HashSet<String>, names: &[&str]) -> String {
    names
        .iter()
        .map(|name| {
            if available.contains(*name) {
                *name
            } else {
                "NULL"
            }
        })
        .collect::<Vec<_>>()
        .join(",")
}

fn canvas(
    sources: &Sources,
    sessions: &mut BTreeMap<String, LegacySession>,
) -> Result<(Value, usize, usize, usize, usize)> {
    let cols = columns(&sources.roles, "canvas_nodes")?;
    let mut nodes = Vec::new();
    let mut inferred = Vec::new();
    let mut project_count = 0;
    if !cols.is_empty() {
        let options = extras(
            &cols,
            &[
                "project_id",
                "sub_role",
                "role_status",
                "collab_identity",
                "model_id_override",
                "scroll_pos",
            ],
        );
        let sql = format!("SELECT id, COALESCE(title,''), COALESCE(x,0), COALESCE(y,0), COALESCE(w,320), COALESCE(h,420),
            COALESCE(collapsed,0), COALESCE(z_index,50), COALESCE(created_at,0), COALESCE(updated_at,0), model_id,{options}
            FROM canvas_nodes ORDER BY z_index,id");
        nodes = records(&sources.roles, &sql, |row| {
            let id: String = row.get(0)?;
            let title: String = row.get(1)?;
            let project: Option<String> = row.get(11)?;
            let decode = |index| -> rusqlite::Result<Value> {
                Ok(row
                    .get::<_, Option<String>>(index)?
                    .and_then(|text| serde_json::from_str(&text).ok())
                    .unwrap_or(Value::Null))
            };
            let role = decode(12)?;
            if let Some(src) = role.get("srcId").and_then(Value::as_str) {
                inferred.push((
                    id.clone(),
                    src.to_owned(),
                    role["role"].as_str().unwrap_or("").to_owned(),
                ));
            }
            sessions
                .entry(id.clone())
                .and_modify(|entry| {
                    if entry.title.trim().is_empty() && !title.trim().is_empty() {
                        entry.title = title.clone();
                    }
                })
                .or_insert(LegacySession {
                    title: title.clone(),
                    created: row.get(8)?,
                    updated: row.get(9)?,
                });
            Ok(
                json!({"id":legacy_id(&id),"ref":legacy_id(&id),"kind":"chat","title":title,
                "x":row.get::<_,f64>(2)?,"y":row.get::<_,f64>(3)?,"w":row.get::<_,f64>(4)?,"h":row.get::<_,f64>(5)?,
                "collapsed":row.get::<_,i64>(6)? != 0,"z":row.get::<_,i64>(7)?,"project":project.map(|id|legacy_id(&id)),
                "team":decode(14)?,"role":role,"roleStatus":decode(13)?,
                "legacyModel":row.get::<_,Option<String>>(15)?.or(row.get(10)?),"legacyScroll":row.get::<_,Option<f64>>(16)?}),
            )
        })?;
    }
    let camera = if columns(&sources.roles, "canvas_view")?.is_empty() {
        None
    } else {
        records(&sources.roles, "SELECT x,y,scale FROM canvas_view ORDER BY id LIMIT 1", |row|
            Ok(json!({"x":row.get::<_,Option<f64>>(0)?.unwrap_or(42.0),"y":row.get::<_,Option<f64>>(1)?.unwrap_or(42.0),
                "zoom":row.get::<_,Option<f64>>(2)?.unwrap_or(1.0)})))?.pop()
    };
    let mut edges = Vec::new();
    if !columns(&sources.roles, "canvas_edge")?.is_empty() {
        edges = records(
            &sources.roles,
            "SELECT id,src,dst,kind,label FROM canvas_edge ORDER BY id",
            |row| {
                Ok(
                    json!({"id":legacy_id(&row.get::<_,String>(0)?),"from":legacy_id(&row.get::<_,String>(1)?),
                "to":legacy_id(&row.get::<_,String>(2)?),"kind":row.get::<_,Option<String>>(3)?,"label":row.get::<_,Option<String>>(4)?}),
                )
            },
        )?;
    }
    for (id, origin, role) in inferred {
        let from = legacy_id(&origin);
        let to = legacy_id(&id);
        if !edges
            .iter()
            .any(|edge| edge["from"] == from && edge["to"] == to)
        {
            edges.push(json!({"id":format!("legacy:role:{origin}:{id}"),"from":from,"to":to,"kind":"kite","label":role}));
        }
    }
    let mut projects = Vec::new();
    if !columns(&sources.projects, "projects")?.is_empty() {
        projects = records(
            &sources.projects,
            "SELECT id,name FROM projects ORDER BY id",
            |row| {
                Ok(json!({"id":legacy_id(&row.get::<_,String>(0)?),"name":row.get::<_,String>(1)?}))
            },
        )?;
        project_count = projects.len();
    }
    let members = members(&sources.root)?;
    let (node_count, edge_count, member_count) = (nodes.len(), edges.len(), members.len());
    Ok((
        json!({"nodes":nodes,"edges":edges,"camera":camera,"projects":projects,"members":members}),
        node_count,
        edge_count,
        project_count,
        member_count,
    ))
}

fn members(root: &Path) -> Result<Vec<Value>> {
    let mut result = Vec::new();
    let mut identities = BTreeSet::new();
    for (relative, collection, group) in [
        ("private/roles_db.json", "roles", "旧版角色库"),
        ("private/butler/team.json", "", "旧版管家"),
    ] {
        let path = root.join(relative);
        if !path.is_file() {
            continue;
        }
        let path = path.canonicalize()?;
        if !path.starts_with(root) {
            return Err(Error::InvalidRequest(
                "legacy role file escaped source folder".into(),
            ));
        }
        if fs::metadata(&path)?.len() > 8 * 1024 * 1024 {
            return Err(Error::InvalidRequest(
                "legacy role library is too large".into(),
            ));
        }
        let bytes = fs::read(path)?;
        let value: Value =
            serde_json::from_slice(bytes.strip_prefix(&[0xef, 0xbb, 0xbf]).unwrap_or(&bytes))?;
        let rows = if collection.is_empty() {
            value.as_array()
        } else {
            value[collection].as_array()
        };
        let Some(rows) = rows else {
            continue;
        };
        for row in rows {
            let Some(name) = row["name"]
                .as_str()
                .filter(|value| !value.trim().is_empty())
            else {
                continue;
            };
            let group = row["group"]
                .as_str()
                .filter(|value| !value.trim().is_empty())
                .unwrap_or(group);
            let id = row["id"].as_str().unwrap_or(name);
            if identities.insert((relative, id.to_owned())) {
                result.push(
                    json!({"id":format!("legacy:{relative}:{id}"),"name":name,"group":group}),
                );
            }
        }
    }
    Ok(result)
}

impl Storage {
    pub fn import_legacy(&self, root: &Path) -> Result<ImportReport> {
        import(self, root)
    }

    pub fn legacy_layout(&self) -> Result<Value> {
        let database = self.lock();
        let row = database
            .query_row("SELECT document FROM legacy_canvas WHERE id = 1", [], |r| {
                r.get::<_, String>(0)
            })
            .optional()
            .map_err(storage_error)?;
        row.map_or(Ok(Value::Null), |text| Ok(serde_json::from_str(&text)?))
    }

    pub fn legacy_history(&self, id: &str, limit: i64, offset: i64) -> Result<Vec<LegacyMessage>> {
        let database = self.lock();
        let mut stmt = database.prepare(
            "SELECT id,role,content,created_at,model,parent FROM legacy_messages WHERE session_id=?1
             ORDER BY created_at DESC, archive ASC, ordinal DESC LIMIT ?2 OFFSET ?3"
        ).map_err(storage_error)?;
        let rows = stmt
            .query_map(params![id, limit, offset], |row| {
                let timestamp: String = row.get(3)?;
                Ok(LegacyMessage {
                    id: row.get(0)?,
                    role: row.get(1)?,
                    content: row.get(2)?,
                    created_at: DateTime::parse_from_rfc3339(&timestamp)
                        .map(|value| value.with_timezone(&Utc))
                        .unwrap_or_default(),
                    model: row.get(4)?,
                    parent: row.get(5)?,
                })
            })
            .map_err(storage_error)?;
        let mut rows = rows
            .collect::<rusqlite::Result<Vec<_>>>()
            .map_err(storage_error)?;
        rows.reverse();
        Ok(rows)
    }
}

impl LegacyMessage {
    pub fn chat_message(self) -> Option<zf_core::Message> {
        match self.role.as_str() {
            "user" => Some(zf_core::Message::user(self.content)),
            "assistant" => Some(zf_core::Message::assistant(self.content, Vec::new())),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn import_is_repeatable_and_keeps_history_bound_to_cards() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join("private/db");
        fs::create_dir_all(&base).unwrap();
        let old = base.join("zf3d_canvas.db");
        let db = Connection::open(&old).unwrap();
        db.execute_batch(
            r#"CREATE TABLE sessions(id TEXT,name TEXT,created_at INT,updated_at INT);
             INSERT INTO sessions VALUES ('one','Source',1,3),('two','Team',1,3);
             CREATE TABLE chat_history(id INT,session_id TEXT,role TEXT,content TEXT,created_at INT);
             INSERT INTO chat_history VALUES (1,'one','user','Question',1),(2,'one','assistant','Answer',2);
             CREATE TABLE chat_history_archive(id INT,session_id TEXT,session_name TEXT,role TEXT,content TEXT,created_at INT);
             INSERT INTO chat_history_archive VALUES (5,'one','Source','user','Question',1);
             CREATE TABLE canvas_nodes(id TEXT,title TEXT,x REAL,y REAL,w REAL,h REAL,z_index INT,collapsed INT,created_at INT,updated_at INT,model_id TEXT,sub_role TEXT);
             INSERT INTO canvas_nodes VALUES ('one','Source',10,20,230,240,50,0,1,3,NULL,NULL);
             INSERT INTO canvas_nodes VALUES ('two','Team',260,20,230,240,50,0,1,3,NULL,'{"srcId":"one","role":"review"}');
             CREATE TABLE canvas_view(id INT,x REAL,y REAL,scale REAL);
             INSERT INTO canvas_view VALUES (1,42,56,0.9);"#,
        ).unwrap();
        drop(db);
        let checksum = fs::read(&old).unwrap();
        let storage = Storage::open(dir.path().join("new.db")).unwrap();
        let report = storage.import_legacy(dir.path()).unwrap();
        assert_eq!(
            (
                report.inserted_sessions,
                report.inserted_messages,
                report.links
            ),
            (2, 2, 1)
        );
        let repeat = storage.import_legacy(dir.path()).unwrap();
        assert_eq!((repeat.inserted_sessions, repeat.inserted_messages), (0, 0));
        assert_eq!(
            storage.legacy_history("legacy:one", 1, 0).unwrap()[0].content,
            "Answer"
        );
        assert_eq!(
            storage.legacy_history("legacy:one", 1, 1).unwrap()[0].content,
            "Question"
        );
        assert_eq!(
            storage.legacy_layout().unwrap()["edges"][0]["to"],
            "legacy:two"
        );
        assert_eq!(fs::read(old).unwrap(), checksum);
    }
}
