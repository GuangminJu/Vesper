use std::{
    fs::OpenOptions,
    io::{BufRead, BufReader, Write},
    path::Path,
};

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use zf_core::{Error, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditRecord {
    pub timestamp: DateTime<Utc>,
    pub actor: String,
    pub action: String,
    pub target: String,
    pub success: bool,
    pub previous_hash: String,
    pub hash: String,
}

#[derive(Debug, Clone)]
pub struct AuditChain {
    path: std::path::PathBuf,
}

impl AuditChain {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path
            .parent()
            .filter(|parent| !parent.as_os_str().is_empty())
        {
            std::fs::create_dir_all(parent)?;
        }
        Ok(Self {
            path: path.to_path_buf(),
        })
    }

    pub fn append(
        &self,
        actor: &str,
        action: &str,
        target: &str,
        success: bool,
    ) -> Result<AuditRecord> {
        let previous_hash = self.last_hash()?.unwrap_or_else(|| "0".repeat(64));
        let mut record = AuditRecord {
            timestamp: Utc::now(),
            actor: actor.into(),
            action: action.into(),
            target: target.into(),
            success,
            previous_hash,
            hash: String::new(),
        };
        record.hash = hash_record(&record)?;
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.path)?;
        writeln!(file, "{}", serde_json::to_string(&record)?)?;
        file.sync_all()?;
        Ok(record)
    }

    pub fn verify(&self) -> Result<usize> {
        let file = std::fs::File::open(&self.path)?;
        let mut expected = "0".repeat(64);
        let mut count = 0;
        for line in BufReader::new(file).lines() {
            let line = line?;
            let record: AuditRecord = serde_json::from_str(&line)?;
            if record.previous_hash != expected || record.hash != hash_record(&record)? {
                return Err(Error::Tool("audit chain verification failed".into()));
            }
            expected = record.hash;
            count += 1;
        }
        Ok(count)
    }

    fn last_hash(&self) -> Result<Option<String>> {
        if !self.path.exists() {
            return Ok(None);
        }
        let file = std::fs::File::open(&self.path)?;
        let mut last = None;
        for line in BufReader::new(file).lines() {
            let record: AuditRecord = serde_json::from_str(&line?)?;
            last = Some(record.hash);
        }
        Ok(last)
    }
}

fn hash_record(record: &AuditRecord) -> Result<String> {
    let mut copy = record.clone();
    copy.hash.clear();
    let bytes = serde_json::to_vec(&copy)?;
    Ok(hex::encode(Sha256::digest(bytes)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn audit_chain_detects_tampering() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("audit.jsonl");
        let chain = AuditChain::open(&path).unwrap();
        chain.append("kernel", "write", "file", true).unwrap();
        assert_eq!(chain.verify().unwrap(), 1);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("kernel", "tampered");
        std::fs::write(path, text).unwrap();
        assert!(chain.verify().is_err());
    }
}
