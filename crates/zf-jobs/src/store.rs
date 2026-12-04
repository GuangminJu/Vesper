use std::{path::Path, sync::Arc};

use chrono::{DateTime, Duration, Utc};
use rusqlite::{params, Connection, OptionalExtension};
use serde_json::Value;
use zf_core::{Error, Result};

use crate::{validate_job_name, Job, JobKind, JobState};

#[derive(Clone)]
pub struct JobStore {
    connection: Arc<std::sync::Mutex<Connection>>,
}

impl JobStore {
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
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(|error| Error::Storage(error.to_string()))?;
        connection
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS jobs (
                    id TEXT PRIMARY KEY,
                    name TEXT NOT NULL,
                    kind TEXT NOT NULL,
                    payload TEXT NOT NULL,
                    state TEXT NOT NULL,
                    attempts INTEGER NOT NULL DEFAULT 0,
                    max_attempts INTEGER NOT NULL DEFAULT 1,
                    next_run_at TEXT,
                    last_error TEXT,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL
                );
                CREATE INDEX IF NOT EXISTS idx_jobs_due ON jobs(state, next_run_at);",
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        let store = Self {
            connection: Arc::new(std::sync::Mutex::new(connection)),
        };
        store.recover_running()?;
        Ok(store)
    }

    pub fn add(
        &self,
        name: String,
        kind: JobKind,
        payload: Value,
        max_attempts: u32,
    ) -> Result<Job> {
        validate_job_name(&name)?;
        if max_attempts == 0 {
            return Err(Error::InvalidRequest(
                "max_attempts must be positive".into(),
            ));
        }
        if let JobKind::Interval { seconds } = kind {
            if seconds == 0 {
                return Err(Error::InvalidRequest("interval must be positive".into()));
            }
        }
        if let JobKind::Cron { expression } = &kind {
            expression.parse::<cron::Schedule>().map_err(|error| {
                Error::InvalidRequest(format!("invalid cron expression: {error}"))
            })?;
        }
        let now = Utc::now();
        let job = Job {
            id: uuid::Uuid::new_v4().to_string(),
            name,
            kind,
            payload,
            state: JobState::Pending,
            attempts: 0,
            max_attempts,
            next_run_at: Some(now),
            last_error: None,
            created_at: now,
            updated_at: now,
        };
        let connection = self.lock();
        connection
            .execute(
                "INSERT INTO jobs
                 (id, name, kind, payload, state, attempts, max_attempts, next_run_at,
                  last_error, created_at, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, 0, ?6, ?7, NULL, ?8, ?9)",
                params![
                    job.id,
                    job.name,
                    serde_json::to_string(&job.kind)?,
                    serde_json::to_string(&job.payload)?,
                    state_text(job.state),
                    job.max_attempts,
                    job.next_run_at.map(|value| value.to_rfc3339()),
                    job.created_at.to_rfc3339(),
                    job.updated_at.to_rfc3339()
                ],
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(job)
    }

    pub fn get(&self, id: &str) -> Result<Job> {
        let connection = self.lock();
        connection
            .query_row("SELECT * FROM jobs WHERE id = ?1", [id], row_to_job)
            .optional()
            .map_err(|error| Error::Storage(error.to_string()))?
            .ok_or_else(|| Error::NotFound(format!("job {id}")))
    }

    pub fn list(&self, limit: i64) -> Result<Vec<Job>> {
        let connection = self.lock();
        let mut statement = connection
            .prepare("SELECT * FROM jobs ORDER BY created_at DESC LIMIT ?1")
            .map_err(|error| Error::Storage(error.to_string()))?;
        let rows = statement
            .query_map([limit], row_to_job)
            .map_err(|error| Error::Storage(error.to_string()))?;
        rows.collect::<std::result::Result<Vec<_>, _>>()
            .map_err(|error| Error::Storage(error.to_string()))
    }

    pub fn claim_due(&self) -> Result<Option<Job>> {
        let mut connection = self.lock();
        let transaction = connection
            .transaction()
            .map_err(|error| Error::Storage(error.to_string()))?;
        let now = Utc::now().to_rfc3339();
        let id = transaction
            .query_row(
                "SELECT id FROM jobs
                 WHERE state = 'pending' AND next_run_at IS NOT NULL AND next_run_at <= ?1
                 ORDER BY next_run_at ASC LIMIT 1",
                [&now],
                |row| row.get::<_, String>(0),
            )
            .optional()
            .map_err(|error| Error::Storage(error.to_string()))?;
        let Some(id) = id else {
            return Ok(None);
        };
        transaction
            .execute(
                "UPDATE jobs
                 SET state = 'running', attempts = attempts + 1, updated_at = ?2
                 WHERE id = ?1",
                params![id, now],
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        transaction
            .commit()
            .map_err(|error| Error::Storage(error.to_string()))?;
        drop(connection);
        Ok(Some(self.get(&id)?))
    }

    pub fn finish(&self, id: &str, error: Option<String>) -> Result<Job> {
        let mut job = self.get(id)?;
        let now = Utc::now();
        job.updated_at = now;
        job.last_error = error.clone();
        if error.is_some() {
            if job.attempts < job.max_attempts {
                let backoff = 2_i64.pow(job.attempts.saturating_sub(1)).min(300);
                job.state = JobState::Pending;
                job.next_run_at = Some(now + Duration::seconds(backoff));
            } else {
                job.state = JobState::Failed;
                job.next_run_at = None;
            }
        } else {
            match &job.kind {
                JobKind::Once => {
                    job.state = JobState::Completed;
                    job.next_run_at = None;
                }
                JobKind::Interval { seconds } => {
                    job.state = JobState::Pending;
                    job.next_run_at = Some(now + Duration::seconds(*seconds as i64));
                }
                JobKind::Cron { expression } => {
                    let schedule = expression
                        .parse::<cron::Schedule>()
                        .map_err(|error| Error::InvalidRequest(error.to_string()))?;
                    job.state = JobState::Pending;
                    job.next_run_at = schedule.upcoming(Utc).next();
                }
            }
        }
        if self.save_finished(&job)? {
            Ok(job)
        } else {
            self.get(id)
        }
    }

    pub fn cancel(&self, id: &str) -> Result<bool> {
        let connection = self.lock();
        let affected = connection
            .execute(
                "UPDATE jobs SET state = 'cancelled', next_run_at = NULL, updated_at = ?2
                 WHERE id = ?1 AND state IN ('pending', 'running')",
                params![id, Utc::now().to_rfc3339()],
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(affected > 0)
    }

    fn save_finished(&self, job: &Job) -> Result<bool> {
        let connection = self.lock();
        let updated = connection
            .execute(
                "UPDATE jobs SET state = ?2, next_run_at = ?3, last_error = ?4, updated_at = ?5
                 WHERE id = ?1 AND state = 'running'",
                params![
                    job.id,
                    state_text(job.state),
                    job.next_run_at.map(|value| value.to_rfc3339()),
                    job.last_error,
                    job.updated_at.to_rfc3339()
                ],
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(updated != 0)
    }

    fn recover_running(&self) -> Result<()> {
        let connection = self.lock();
        connection
            .execute(
                "UPDATE jobs SET state = 'pending', next_run_at = ?1, updated_at = ?1
                 WHERE state = 'running'",
                [Utc::now().to_rfc3339()],
            )
            .map_err(|error| Error::Storage(error.to_string()))?;
        Ok(())
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Connection> {
        self.connection
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

fn row_to_job(row: &rusqlite::Row<'_>) -> rusqlite::Result<Job> {
    Ok(Job {
        id: row.get(0)?,
        name: row.get(1)?,
        kind: serde_json::from_str(&row.get::<_, String>(2)?).unwrap_or(JobKind::Once),
        payload: serde_json::from_str(&row.get::<_, String>(3)?).unwrap_or(Value::Null),
        state: parse_state(&row.get::<_, String>(4)?),
        attempts: row.get(5)?,
        max_attempts: row.get(6)?,
        next_run_at: row.get::<_, Option<String>>(7)?.map(parse_time),
        last_error: row.get(8)?,
        created_at: parse_time(row.get(9)?),
        updated_at: parse_time(row.get(10)?),
    })
}

fn parse_time(value: String) -> DateTime<Utc> {
    DateTime::parse_from_rfc3339(&value)
        .map(|value| value.with_timezone(&Utc))
        .unwrap_or_else(|_| Utc::now())
}

fn state_text(state: JobState) -> &'static str {
    match state {
        JobState::Pending => "pending",
        JobState::Running => "running",
        JobState::Completed => "completed",
        JobState::Failed => "failed",
        JobState::Cancelled => "cancelled",
    }
}

fn parse_state(value: &str) -> JobState {
    match value {
        "running" => JobState::Running,
        "completed" => JobState::Completed,
        "failed" => JobState::Failed,
        "cancelled" => JobState::Cancelled,
        _ => JobState::Pending,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn due_jobs_are_claimed_once() {
        let directory = tempfile::tempdir().unwrap();
        let store = JobStore::open(directory.path().join("jobs.db")).unwrap();
        let job = store
            .add("once".into(), JobKind::Once, serde_json::json!({}), 1)
            .unwrap();
        assert!(store.claim_due().unwrap().is_some());
        assert!(store.claim_due().unwrap().is_none());
        assert_eq!(store.get(&job.id).unwrap().attempts, 1);
    }

    #[test]
    fn failed_jobs_retry_with_backoff() {
        let directory = tempfile::tempdir().unwrap();
        let store = JobStore::open(directory.path().join("jobs.db")).unwrap();
        let job = store
            .add("retry".into(), JobKind::Once, serde_json::json!({}), 2)
            .unwrap();
        store.claim_due().unwrap();
        let pending = store.finish(&job.id, Some("boom".into())).unwrap();
        assert_eq!(pending.state, JobState::Pending);
        assert!(pending.next_run_at.is_some());
    }

    #[test]
    fn late_completion_cannot_reschedule_a_cancelled_interval() {
        let directory = tempfile::tempdir().unwrap();
        let store = JobStore::open(directory.path().join("jobs.db")).unwrap();
        let job = store
            .add(
                "interval".into(),
                JobKind::Interval { seconds: 60 },
                serde_json::json!({}),
                1,
            )
            .unwrap();
        assert!(store.claim_due().unwrap().is_some());
        assert!(store.cancel(&job.id).unwrap());

        let finished = store.finish(&job.id, None).unwrap();
        assert_eq!(finished.state, JobState::Cancelled);
        assert!(finished.next_run_at.is_none());
    }
}
