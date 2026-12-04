use serde::{Deserialize, Serialize};
use zf_core::{Error, Result};

use crate::{EmbeddingProvider, VectorIndex};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Document {
    pub id: String,
    pub title: String,
    pub content: String,
    pub metadata: serde_json::Value,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Chunk {
    pub document_id: String,
    pub index: usize,
    pub content: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetrievalHit {
    pub chunk: Chunk,
    pub score: f32,
}

#[derive(Default)]
pub struct KnowledgeBase {
    pub index: VectorIndex,
}

impl KnowledgeBase {
    pub async fn ingest(
        &self,
        document: &Document,
        provider: &dyn EmbeddingProvider,
    ) -> Result<Vec<Chunk>> {
        let chunks = chunk_document(document, 800, 120);
        for chunk in &chunks {
            let id = format!("{}:{}", document.id, chunk.index);
            self.index
                .embed_and_insert(provider, id, chunk.content.clone())
                .await?;
        }
        Ok(chunks)
    }

    pub async fn retrieve(
        &self,
        query: &str,
        provider: &dyn EmbeddingProvider,
        limit: usize,
    ) -> Result<Vec<RetrievalHit>> {
        let embedding = provider
            .embed(&[query.to_string()])
            .await?
            .into_iter()
            .next()
            .ok_or_else(|| Error::Provider("embedding provider returned no vector".into()))?;
        let mut hits = Vec::new();
        for (entry, score) in self.index.search(&embedding, limit)? {
            let mut parts = entry.id.split(':');
            let document_id = parts.next().unwrap_or("").to_string();
            let index = parts
                .next()
                .and_then(|value| value.parse::<usize>().ok())
                .unwrap_or(0);
            hits.push(RetrievalHit {
                chunk: Chunk {
                    document_id,
                    index,
                    content: entry.text,
                },
                score,
            });
        }
        hits.sort_by(|left, right| right.score.total_cmp(&left.score));
        hits.truncate(limit);
        Ok(hits)
    }
}

pub fn chunk_document(document: &Document, chunk_chars: usize, overlap_chars: usize) -> Vec<Chunk> {
    assert!(chunk_chars > 0);
    assert!(overlap_chars < chunk_chars);
    let chars = document.content.chars().collect::<Vec<_>>();
    if chars.is_empty() {
        return Vec::new();
    }
    let step = chunk_chars - overlap_chars;
    let mut chunks = Vec::new();
    let mut start = 0;
    while start < chars.len() {
        let end = (start + chunk_chars).min(chars.len());
        chunks.push(Chunk {
            document_id: document.id.clone(),
            index: chunks.len(),
            content: chars[start..end].iter().collect(),
        });
        if end == chars.len() {
            break;
        }
        start += step;
    }
    chunks
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chunking_preserves_overlap() {
        let document = Document {
            id: "doc".into(),
            title: "title".into(),
            content: "abcdefghij".into(),
            metadata: serde_json::json!({}),
        };
        let chunks = chunk_document(&document, 6, 2);
        assert_eq!(chunks.len(), 2);
        assert_eq!(chunks[0].content, "abcdef");
        assert_eq!(chunks[1].content, "efghij");
    }
}
