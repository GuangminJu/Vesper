mod memory;
mod rag;
mod vector;

pub use memory::{Memory, MemoryStore};
pub use rag::{chunk_document, Chunk, Document, KnowledgeBase, RetrievalHit};
pub use vector::{cosine_similarity, VectorIndex};

use async_trait::async_trait;
use zf_core::Result;

#[async_trait]
pub trait EmbeddingProvider: Send + Sync {
    async fn embed(&self, texts: &[String]) -> Result<Vec<Vec<f32>>>;
}
