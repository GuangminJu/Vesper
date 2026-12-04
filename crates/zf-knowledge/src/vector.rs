use std::{collections::HashMap, sync::Mutex};

use zf_core::{Error, Result};

use crate::EmbeddingProvider;

#[derive(Debug, Clone)]
pub struct VectorEntry {
    pub id: String,
    pub text: String,
    pub embedding: Vec<f32>,
}

#[derive(Default)]
pub struct VectorIndex {
    entries: Mutex<HashMap<String, VectorEntry>>,
}

impl VectorIndex {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, entry: VectorEntry) -> Result<()> {
        if entry.embedding.is_empty() {
            return Err(Error::InvalidRequest("embedding cannot be empty".into()));
        }
        self.entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner)
            .insert(entry.id.clone(), entry);
        Ok(())
    }

    pub fn search(&self, query: &[f32], limit: usize) -> Result<Vec<(VectorEntry, f32)>> {
        let entries = self
            .entries
            .lock()
            .unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut scored = entries
            .values()
            .filter_map(|entry| {
                cosine_similarity(query, &entry.embedding)
                    .ok()
                    .map(|score| (entry.clone(), score))
            })
            .collect::<Vec<_>>();
        scored.sort_by(|left, right| right.1.total_cmp(&left.1));
        scored.truncate(limit);
        Ok(scored)
    }

    pub async fn embed_and_insert(
        &self,
        provider: &dyn EmbeddingProvider,
        id: String,
        text: String,
    ) -> Result<()> {
        let embeddings = provider.embed(std::slice::from_ref(&text)).await?;
        let embedding = embeddings
            .into_iter()
            .next()
            .ok_or_else(|| Error::Provider("embedding provider returned no vector".into()))?;
        self.insert(VectorEntry {
            id,
            text,
            embedding,
        })
    }
}

pub fn cosine_similarity(left: &[f32], right: &[f32]) -> Result<f32> {
    if left.len() != right.len() || left.is_empty() {
        return Err(Error::InvalidRequest(
            "vector dimensions must match and be non-zero".into(),
        ));
    }
    let mut dot = 0.0_f64;
    let mut left_norm = 0.0_f64;
    let mut right_norm = 0.0_f64;
    for (left, right) in left.iter().zip(right) {
        dot += f64::from(*left) * f64::from(*right);
        left_norm += f64::from(*left).powi(2);
        right_norm += f64::from(*right).powi(2);
    }
    if left_norm == 0.0 || right_norm == 0.0 {
        return Ok(0.0);
    }
    Ok((dot / (left_norm.sqrt() * right_norm.sqrt())) as f32)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cosine_handles_matching_and_orthogonal_vectors() {
        assert!((cosine_similarity(&[1.0, 0.0], &[1.0, 0.0]).unwrap() - 1.0).abs() < 1e-6);
        assert_eq!(cosine_similarity(&[1.0, 0.0], &[0.0, 1.0]).unwrap(), 0.0);
        assert!(cosine_similarity(&[1.0], &[1.0, 2.0]).is_err());
    }
}
