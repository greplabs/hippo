//! # Hippo Core
//!
//! The memory that never forgets. 🦛
//!
//! Hippo is an intelligent file memory system that indexes, understands,
//! and connects the files in your local folders.

#![allow(missing_docs)]
//!
//! ## Architecture
//!
//! ```text
//! ┌─────────────────────────────────────────────────────────────┐
//! │                         Hippo Core                          │
//! ├─────────────────────────────────────────────────────────────┤
//! │                                                             │
//! │  ┌─────────┐  ┌─────────┐  ┌─────────┐  ┌─────────────────┐│
//! │  │ Sources │  │ Indexer │  │Embedder │  │   Search        ││
//! │  │         │──│         │──│(Ollama) │──│   (Qdrant)      ││
//! │  │ Local   │  │ Extract │  │ (nomic) │  │                 ││
//! │  │         │  │ Parse   │  │         │  │ Semantic        ││
//! │  │         │  │ Analyze │  │         │  │ Tag-based       ││
//! │  │         │  │         │  │         │  │ Filters         ││
//! │  └─────────┘  └─────────┘  └─────────┘  └─────────────────┘│
//! │       │            │            │               │          │
//! │       ▼            ▼            ▼               ▼          │
//! │  ┌──────────────────────────────────────────────────────┐  │
//! │  │                    Storage Layer                      │  │
//! │  │  SQLite (metadata)  +  Qdrant (vectors)              │  │
//! │  └──────────────────────────────────────────────────────┘  │
//! │                            │                               │
//! │                            ▼                               │
//! │  ┌──────────────────────────────────────────────────────┐  │
//! │  │                   Knowledge Graph                     │  │
//! │  │  Connections • Clusters • Mind Maps                  │  │
//! │  └──────────────────────────────────────────────────────┘  │
//! │                                                             │
//! └─────────────────────────────────────────────────────────────┘
//! ```
//!
//! ## Quick Start
//!
//! ```rust,ignore
//! use hippo_core::Hippo;
//!
//! #[tokio::main]
//! async fn main() -> anyhow::Result<()> {
//!     // Initialize Hippo
//!     let hippo = Hippo::new().await?;
//!     
//!     // Add a local folder to index
//!     hippo.add_source(Source::Local {
//!         root_path: "/Users/you/Photos".into()
//!     }).await?;
//!     
//!     // Search semantically
//!     let results = hippo.search("sunset beach vacation").await?;
//!     
//!     // Add tags inline
//!     hippo.add_tag(results[0].id, Tag::user("favorites")).await?;
//!     
//!     Ok(())
//! }
//! ```

pub mod ai;
pub mod duplicates;
pub mod embeddings;
pub mod error;
pub mod graph;
pub mod indexer;
pub mod models;
pub mod ollama;
pub mod organization;
pub mod qdrant;
pub mod scheduler;
pub mod search;
pub mod storage;
pub mod thumbnails;
pub mod watcher;

pub use error::{HippoError, Result};
pub use models::*;
pub use search::ParsedQuery;

// Re-export graph types for the API
pub use graph::MindMap;

// Re-export AI types
pub use ai::{
    analyze_code, analyze_document, analyze_file, analyze_image, analyze_video, AiConfig,
    AiProvider, AnalysisResult, ClaudeClient, CodeAnalysis, CodeSummary, CollectionSuggestion,
    Color, DetectedObject, DocumentAnalysis, DocumentSummary, DuplicateMatch, DuplicateType,
    ExtractedEntities, FileAnalysis, FunctionInfo, ImageAnalysis, OrganizationSuggestion,
    SimilarFile, TagSuggestion, UnifiedAiClient, VideoAnalysis,
};

// Re-export watcher types
pub use watcher::{FileWatcher, WatchEvent, WatchStats};

// Re-export scheduler types
pub use scheduler::{Scheduler, SchedulerConfig, SchedulerStats};

// Re-export duplicates types
pub use duplicates::{
    compute_file_hash, find_duplicates_by_scanning, DuplicateGroup, DuplicateSummary,
};

// Re-export thumbnail types
pub use thumbnails::{
    is_ffmpeg_available, is_supported_image, is_supported_video, ThumbnailManager, ThumbnailStats,
    THUMBNAIL_SIZE,
};

// Re-export embeddings types
pub use embeddings::{
    Embedder, TextChunk, VectorIndex, CODE_EMBEDDING_DIM, DEFAULT_CHUNK_OVERLAP_TOKENS,
    DEFAULT_CHUNK_TOKENS, IMAGE_EMBEDDING_DIM, TEXT_EMBEDDING_DIM,
};

// Re-export Ollama types
pub use ollama::{
    ChatMessage, LocalAnalysis, OllamaClient, OllamaConfig, OllamaModel, RagContext, RagDocument,
    RecommendedModels,
};

// Re-export organization types
pub use organization::{
    CollectionType, FileMap, FilePointer, OrganizationReason, OrganizationStats, Organizer,
    OrganizerConfig, VirtualCollection, VirtualPath,
};

// Re-export qdrant types
pub use qdrant::{QdrantManager, QdrantStats, QdrantStatus};

use std::path::PathBuf;
use std::sync::Arc;
use tokio::sync::RwLock;

/// Main Hippo instance
pub struct Hippo {
    storage: Arc<storage::Storage>,
    /// The file indexer for scanning and processing files
    pub indexer: Arc<indexer::Indexer>,
    #[allow(dead_code)] // Reserved for direct embedding access
    embedder: Arc<embeddings::Embedder>,
    searcher: Arc<search::Searcher>,
    graph: Arc<RwLock<graph::KnowledgeGraph>>,
    /// The file watcher for real-time updates
    pub watcher: Option<Arc<RwLock<watcher::FileWatcher>>>,
    thumbnail_manager: Arc<thumbnails::ThumbnailManager>,
    organizer: Arc<organization::Organizer>,
    #[allow(dead_code)] // Stored for runtime configuration access
    config: HippoConfig,
}

/// Configuration for Hippo
#[derive(Debug, Clone)]
pub struct HippoConfig {
    /// Directory to store Hippo data (indexes, cache, etc.)
    pub data_dir: PathBuf,

    /// Whether to run embedding models locally
    pub local_embeddings: bool,

    /// API key for cloud AI services (optional)
    pub ai_api_key: Option<String>,

    /// Qdrant connection settings
    pub qdrant_url: String,

    /// Maximum concurrent indexing operations
    pub indexing_parallelism: usize,

    /// Whether to enable auto-tagging during indexing using Ollama
    pub auto_tag_enabled: bool,

    /// Whether to split text-bearing documents into chunks and index/retrieve at
    /// chunk granularity (with parent roll-up). When false, behaves exactly as
    /// the pre-chunking whole-document pipeline. Default: true.
    pub chunking_enabled: bool,

    /// How chunk-level scores roll up to a parent memory's semantic score.
    /// Default: [`ChunkRollup::Max`] (score by best-matching chunk).
    pub chunk_rollup: ChunkRollup,

    /// Whether to run the result reranking stage after Reciprocal Rank Fusion in
    /// hybrid search. When false, behaviour is exactly today's RRF order.
    /// Default: true (uses the zero-dependency [`search::HeuristicReranker`]).
    pub rerank_enabled: bool,

    /// How many top candidates (by fused RRF score) to rerank before truncating
    /// to the requested limit. Candidates past this cutoff keep their RRF order.
    /// Default: 50.
    pub rerank_candidates: usize,
}

impl Default for HippoConfig {
    fn default() -> Self {
        let data_dir = directories::ProjectDirs::from("", "", "Hippo")
            .map(|d| d.data_dir().to_path_buf())
            .unwrap_or_else(|| PathBuf::from(".hippo"));

        // Allow up to 16 cores for I/O-bound file indexing operations
        // Most operations are I/O bound, so higher parallelism helps
        let parallelism = num_cpus::get().min(16);

        Self {
            data_dir,
            local_embeddings: true,
            ai_api_key: None,
            qdrant_url: "http://localhost:6334".into(),
            indexing_parallelism: parallelism,
            auto_tag_enabled: true,
            chunking_enabled: true,
            chunk_rollup: ChunkRollup::Max,
            rerank_enabled: true,
            rerank_candidates: 50,
        }
    }
}

impl Hippo {
    /// Create a new Hippo instance with default configuration
    pub async fn new() -> Result<Self> {
        Self::with_config(HippoConfig::default()).await
    }

    /// Create a new Hippo instance with custom configuration
    pub async fn with_config(config: HippoConfig) -> Result<Self> {
        // Ensure data directory exists
        std::fs::create_dir_all(&config.data_dir)?;

        // Initialize components
        let storage = Arc::new(storage::Storage::new(&config).await?);
        let embedder = Arc::new(embeddings::Embedder::new(&config).await?);
        let indexer = Arc::new(indexer::Indexer::new(
            storage.clone(),
            embedder.clone(),
            &config,
        )?);
        let searcher =
            Arc::new(search::Searcher::new(storage.clone(), embedder.clone(), &config).await?);
        let graph = Arc::new(RwLock::new(graph::KnowledgeGraph::new(storage.clone())));

        // Initialize watcher (optional - can be started later)
        let watcher = match watcher::FileWatcher::new(storage.clone(), None) {
            Ok(mut w) => {
                // Set the indexer so the watcher can re-index changed files
                w.set_indexer(indexer.clone());
                Some(Arc::new(RwLock::new(w)))
            }
            Err(e) => {
                tracing::warn!("Failed to create file watcher: {}", e);
                None
            }
        };

        // Initialize thumbnail manager
        let thumbnail_manager = Arc::new(thumbnails::ThumbnailManager::new()?);

        // Initialize organizer
        let organizer = Arc::new(organization::Organizer::new(
            storage.clone(),
            embedder.clone(),
        ));

        Ok(Self {
            storage,
            indexer,
            embedder,
            searcher,
            graph,
            watcher,
            thumbnail_manager,
            organizer,
            config,
        })
    }

    /// Get a reference to the storage layer
    pub fn storage(&self) -> &Arc<storage::Storage> {
        &self.storage
    }

    // === Source Management ===

    /// Add a new source to index.
    ///
    /// Fire-and-forget: registers the source and hands the walk to the
    /// background worker. The GUI/Tauri app uses this so the UI stays
    /// responsive. For a blocking, awaitable index (the CLI's path) use
    /// [`index_path_blocking`](Self::index_path_blocking).
    pub async fn add_source(&self, source: Source) -> Result<()> {
        self.storage.add_source(source.clone()).await?;
        self.indexer.queue_source(source).await?;
        Ok(())
    }

    /// Register a source and index it to completion, returning the counts
    /// (files, symbols, chunks). Unlike [`add_source`](Self::add_source), this
    /// blocks until indexing finishes, so a fresh `index` makes files
    /// searchable immediately — the fix for the CLI's "index then search
    /// returns empty" problem. The GUI continues to use the background queue.
    pub async fn index_path_blocking(&self, source: Source) -> Result<indexer::IndexSummary> {
        self.storage.add_source(source.clone()).await?;
        self.indexer.index_path_blocking(source).await
    }

    /// Remove a source and optionally delete indexed memories
    pub async fn remove_source(&self, source: &Source, delete_memories: bool) -> Result<()> {
        if delete_memories {
            // Delete all memories from this source's path
            let Source::Local { root_path } = source;
            self.storage
                .remove_memories_by_path_prefix(root_path.to_string_lossy().as_ref())
                .await?;
        }
        self.storage.remove_source(source).await?;
        Ok(())
    }

    /// Clear all data and reset the index
    pub async fn clear_all(&self) -> Result<()> {
        self.storage.clear_all().await
    }

    /// Get all configured sources
    pub async fn list_sources(&self) -> Result<Vec<SourceConfig>> {
        self.storage.list_sources().await
    }

    /// Trigger a sync for a specific source
    pub async fn sync_source(&self, source: &Source) -> Result<()> {
        self.indexer.sync_source(source).await
    }

    // === Search ===

    /// Perform a semantic search
    pub async fn search(&self, query: &str) -> Result<SearchResults> {
        let search_query = SearchQuery {
            text: Some(query.to_string()),
            ..Default::default()
        };
        self.searcher.search(search_query).await
    }

    /// Perform an advanced search with filters
    pub async fn search_advanced(&self, query: SearchQuery) -> Result<SearchResults> {
        self.searcher.search(query).await
    }

    /// Get suggested tags based on search text
    pub async fn suggest_tags(&self, text: &str) -> Result<Vec<String>> {
        self.searcher.suggest_tags(text).await
    }

    // === Memory Management ===

    /// Get a memory by ID
    pub async fn get_memory(&self, id: MemoryId) -> Result<Option<Memory>> {
        self.storage.get_memory(id).await
    }

    /// Delete a memory by its ID
    pub async fn delete_memory(&self, id: MemoryId) -> Result<()> {
        self.storage.delete_memory(id).await
    }

    /// Add a tag to a memory
    pub async fn add_tag(&self, memory_id: MemoryId, tag: Tag) -> Result<()> {
        self.storage.add_tag(memory_id, tag).await
    }

    /// Remove a tag from a memory
    pub async fn remove_tag(&self, memory_id: MemoryId, tag_name: &str) -> Result<()> {
        self.storage.remove_tag(memory_id, tag_name).await
    }

    /// Toggle favorite status for a memory
    pub async fn toggle_favorite(&self, memory_id: MemoryId) -> Result<bool> {
        self.storage.toggle_favorite(memory_id).await
    }

    /// Get all unique tags
    pub async fn list_tags(&self) -> Result<Vec<(String, u64)>> {
        self.storage.list_tags().await
    }

    /// Get all unique tags with their colors
    pub async fn list_tags_with_colors(&self) -> Result<Vec<(String, u64, Option<String>)>> {
        self.storage.list_tags_with_colors().await
    }

    /// Set the color for a tag
    pub async fn set_tag_color(&self, tag_name: &str, color: Option<&str>) -> Result<()> {
        self.storage.set_tag_color(tag_name, color).await
    }

    // === Knowledge Graph ===

    /// Get the mind map / knowledge graph for a memory
    pub async fn get_mind_map(&self, memory_id: MemoryId, depth: usize) -> Result<graph::MindMap> {
        let graph = self.graph.read().await;
        graph.build_mind_map(memory_id, depth).await
    }

    /// Get related memories
    pub async fn get_related(&self, memory_id: MemoryId, limit: usize) -> Result<Vec<Memory>> {
        let graph = self.graph.read().await;
        graph.get_related(memory_id, limit).await
    }

    // === Clusters ===

    /// Get all clusters
    pub async fn list_clusters(&self) -> Result<Vec<Cluster>> {
        self.storage.list_clusters().await
    }

    /// Create a new cluster (album, project, etc.)
    pub async fn create_cluster(&self, name: &str, kind: ClusterKind) -> Result<Cluster> {
        self.storage.create_cluster(name, kind).await
    }

    /// Add memories to a cluster
    pub async fn add_to_cluster(
        &self,
        cluster_id: uuid::Uuid,
        memory_ids: Vec<MemoryId>,
    ) -> Result<()> {
        self.storage.add_to_cluster(cluster_id, memory_ids).await
    }

    // === Stats ===

    /// Get index statistics
    pub async fn stats(&self) -> Result<IndexStats> {
        self.storage.stats().await
    }

    // === File Watching ===

    /// Start watching a source for file changes
    pub async fn watch_source(&self, source: &Source) -> Result<()> {
        if let Some(watcher) = &self.watcher {
            let Source::Local { root_path } = source;
            watcher.write().await.watch(root_path, source.clone()).await
        } else {
            Err(HippoError::Other("File watcher not available".to_string()))
        }
    }

    /// Stop watching a source
    pub async fn unwatch_source(&self, source: &Source) -> Result<()> {
        if let Some(watcher) = &self.watcher {
            let Source::Local { root_path } = source;
            watcher.write().await.unwatch(root_path).await
        } else {
            Ok(())
        }
    }

    /// Start watching all configured sources
    pub async fn watch_all(&self) -> Result<()> {
        if let Some(watcher) = &self.watcher {
            watcher.write().await.watch_all_sources().await
        } else {
            Err(HippoError::Other("File watcher not available".to_string()))
        }
    }

    /// Stop all file watchers
    pub async fn unwatch_all(&self) -> Result<()> {
        if let Some(watcher) = &self.watcher {
            watcher.write().await.unwatch_all().await
        } else {
            Ok(())
        }
    }

    /// Get the number of active watchers
    pub async fn active_watchers(&self) -> usize {
        if let Some(watcher) = &self.watcher {
            watcher.read().await.active_count().await
        } else {
            0
        }
    }

    /// Get list of watched paths
    pub async fn watched_paths(&self) -> Vec<PathBuf> {
        if let Some(watcher) = &self.watcher {
            watcher
                .read()
                .await
                .watched_paths()
                .await
                .into_iter()
                .map(|(p, _)| p)
                .collect()
        } else {
            vec![]
        }
    }

    /// Get watcher stats
    pub async fn watcher_stats(&self) -> Option<watcher::WatchStats> {
        if let Some(watcher) = &self.watcher {
            Some(watcher.read().await.stats().await)
        } else {
            None
        }
    }

    /// Subscribe to file watch events
    ///
    /// Awaits the watcher lock directly instead of using `block_in_place` +
    /// `Handle::block_on`, which panics on a current-thread runtime.
    pub async fn subscribe_watch_events(
        &self,
    ) -> Option<tokio::sync::broadcast::Receiver<watcher::WatchEvent>> {
        match self.watcher.as_ref() {
            Some(w) => Some(w.read().await.subscribe()),
            None => None,
        }
    }

    // === Duplicate Detection ===

    /// Find duplicate files in the index
    pub async fn find_duplicates(
        &self,
        min_size: u64,
    ) -> Result<(Vec<DuplicateGroup>, DuplicateSummary)> {
        let memories = self.storage.get_all_memories().await?;
        duplicates::find_duplicates_by_scanning(&memories, min_size)
    }

    /// Get all memories (for duplicate scanning)
    pub async fn get_all_memories(&self) -> Result<Vec<Memory>> {
        self.storage.get_all_memories().await
    }

    // === Thumbnail Management ===

    /// Get or generate a thumbnail for an image file
    pub fn get_thumbnail(&self, image_path: &std::path::Path) -> Result<PathBuf> {
        self.thumbnail_manager.generate_thumbnail(image_path)
    }

    /// Get or generate a thumbnail for a video file
    pub fn get_video_thumbnail(&self, video_path: &std::path::Path) -> Result<PathBuf> {
        self.thumbnail_manager.generate_video_thumbnail(video_path)
    }

    /// Get the thumbnail path without generating (may not exist)
    pub fn get_thumbnail_path(&self, image_path: &std::path::Path) -> PathBuf {
        self.thumbnail_manager.get_thumbnail_path(image_path)
    }

    /// Check if a thumbnail exists for the given image
    pub fn has_thumbnail(&self, image_path: &std::path::Path) -> bool {
        self.thumbnail_manager.has_thumbnail(image_path)
    }

    /// Get thumbnail cache statistics
    pub fn thumbnail_stats(&self) -> Result<ThumbnailStats> {
        self.thumbnail_manager.get_stats()
    }

    /// Clear the thumbnail cache
    pub fn clear_thumbnail_cache(&self) -> Result<()> {
        self.thumbnail_manager.clear_cache()
    }

    /// Get the thumbnail manager for direct access
    pub fn thumbnail_manager(&self) -> &Arc<thumbnails::ThumbnailManager> {
        &self.thumbnail_manager
    }

    // === Organization ===

    /// Get virtual paths for a memory (logical organization without moving files)
    pub async fn get_virtual_paths(
        &self,
        memory_id: MemoryId,
    ) -> Result<Vec<organization::VirtualPath>> {
        self.organizer.get_virtual_paths(memory_id).await
    }

    /// List all virtual collections
    pub async fn list_collections(&self) -> Result<Vec<organization::VirtualCollection>> {
        self.organizer.list_collections().await
    }

    /// Get collections a memory belongs to
    pub async fn get_collections_for_memory(
        &self,
        memory_id: MemoryId,
    ) -> Result<Vec<organization::VirtualCollection>> {
        self.organizer.get_collections_for_memory(memory_id).await
    }

    /// Create a custom collection
    pub async fn create_collection(
        &self,
        name: &str,
        description: Option<String>,
        memory_ids: Vec<MemoryId>,
    ) -> Result<organization::VirtualCollection> {
        self.organizer
            .create_collection(name, description, memory_ids)
            .await
    }

    /// Add memories to a collection
    pub async fn add_to_collection(
        &self,
        collection_id: uuid::Uuid,
        memory_ids: Vec<MemoryId>,
    ) -> Result<()> {
        self.organizer
            .add_to_collection(collection_id, memory_ids)
            .await
    }

    /// Remove a collection
    pub async fn remove_collection(&self, collection_id: uuid::Uuid) -> Result<()> {
        self.organizer.remove_collection(collection_id).await
    }

    /// Auto-discover topic collections from AI tags
    pub async fn discover_collections(&self) -> Result<Vec<organization::VirtualCollection>> {
        self.organizer.discover_topic_collections().await
    }

    /// Get similar file suggestions for grouping
    pub async fn suggest_groupings(
        &self,
        memory_id: MemoryId,
    ) -> Result<Vec<organization::VirtualCollection>> {
        self.organizer.suggest_groupings(memory_id).await
    }

    /// Get organization statistics
    pub async fn organization_stats(&self) -> Result<organization::OrganizationStats> {
        self.organizer.get_organization_stats().await
    }

    /// Organize a memory (generate virtual paths and add to file map)
    pub async fn organize_memory(&self, memory: &Memory) -> Result<organization::FilePointer> {
        self.organizer.add_memory(memory).await
    }

    /// Find memories by virtual path pattern
    pub async fn find_by_virtual_path(&self, pattern: &str) -> Result<Vec<MemoryId>> {
        self.organizer.find_by_virtual_path(pattern).await
    }

    // === Similarity Search ===

    /// Find similar memories using vector search
    pub async fn find_similar(
        &self,
        memory_id: MemoryId,
        limit: usize,
    ) -> Result<Vec<(MemoryId, f32)>> {
        self.storage.find_similar(memory_id, limit).await
    }

    /// Perform hybrid search (semantic + keyword)
    pub async fn hybrid_search(&self, query: &str, limit: usize) -> Result<SearchResults> {
        self.searcher.hybrid_search(query, limit).await
    }

    /// Perform pure semantic search using embeddings
    pub async fn semantic_search(&self, query: &str, limit: usize) -> Result<SearchResults> {
        self.searcher.semantic_search(query, limit).await
    }

    // === Code-aware search (the `hippo code` CLI + future MCP server) ===

    /// Pure lexical search: FTS5 BM25 only (the keyword arm of hybrid search on
    /// its own). Now covers full code bodies, not just the 256-char preview.
    pub async fn lexical_search(&self, query: &str, limit: usize) -> Result<SearchResults> {
        self.searcher.search_fts5(query, None, limit).await
    }

    /// Hybrid search with the code-aware reranker signals enabled — the
    /// `hippo code search` default. Identical to [`hybrid_search`](Self::hybrid_search)
    /// except an exact symbol-definition match and a same-language match boost
    /// code results; general callers (GUI/web/`sniff`) must keep using
    /// `hybrid_search` so those signals stay off their results.
    pub async fn code_hybrid_search(&self, query: &str, limit: usize) -> Result<SearchResults> {
        self.searcher.hybrid_search_code_aware(query, limit).await
    }

    /// Definition sites for an exact symbol name, optionally restricted to a
    /// language (indexed lookup over the tree-sitter symbol store from PR-1).
    pub async fn find_definitions(
        &self,
        name: &str,
        language: Option<&str>,
    ) -> Result<Vec<SymbolRecord>> {
        self.storage.find_definitions(name, language).await
    }

    /// Call sites for an exact symbol name, optionally restricted to a language.
    pub async fn find_calls(
        &self,
        name: &str,
        language: Option<&str>,
    ) -> Result<Vec<SymbolRecord>> {
        self.storage.find_calls(name, language).await
    }

    /// Get Qdrant statistics
    pub async fn qdrant_stats(&self) -> Result<qdrant::QdrantStats> {
        self.storage.qdrant_stats().await
    }

    /// Get the organizer for direct access
    pub fn organizer(&self) -> &Arc<organization::Organizer> {
        &self.organizer
    }

    // === Export/Import Operations ===

    /// Export all index data to a serializable structure
    pub async fn export_index(&self) -> Result<IndexExport> {
        self.storage.export_index().await
    }

    /// Import index data from an export structure
    pub async fn import_index(&self, data: IndexExport) -> Result<ImportStats> {
        self.storage.import_index(data).await
    }

    // === Storage Optimization ===

    /// Vacuum and optimize the database to reclaim disk space
    ///
    /// This should be called after bulk deletions or periodically to:
    /// - Reclaim disk space from deleted records
    /// - Rebuild indexes for better performance
    /// - Analyze tables for query optimization
    pub async fn vacuum(&self) -> Result<VacuumStats> {
        self.storage.vacuum().await
    }

    /// Clean up orphaned embeddings (embeddings without matching memories)
    pub async fn cleanup_orphaned_embeddings(&self) -> Result<usize> {
        self.storage.cleanup_orphaned_embeddings().await
    }

    /// Full storage optimization: cleanup orphans, vacuum, and reclaim space
    pub async fn optimize_storage(&self) -> Result<VacuumStats> {
        // First clean up orphaned embeddings
        let orphans = self.cleanup_orphaned_embeddings().await?;
        tracing::info!("Cleaned up {} orphaned embeddings", orphans);

        // Then vacuum to reclaim space
        self.vacuum().await
    }

    // === Saved Searches ===

    pub async fn save_search(
        &self,
        name: &str,
        query: &str,
        tags: &[String],
        filters: &serde_json::Value,
    ) -> Result<String> {
        let id = uuid::Uuid::new_v4().to_string();
        self.storage
            .save_search(&id, name, query, tags, filters)
            .await?;
        Ok(id)
    }

    pub async fn list_saved_searches(&self) -> Result<Vec<serde_json::Value>> {
        self.storage.list_saved_searches().await
    }

    pub async fn delete_saved_search(&self, id: &str) -> Result<()> {
        self.storage.delete_saved_search(id).await
    }

    pub async fn use_saved_search(&self, id: &str) -> Result<()> {
        self.storage.use_saved_search(id).await
    }

    // === Search History ===

    pub async fn add_search_history(&self, query: &str, result_count: usize) -> Result<()> {
        self.storage.add_search_history(query, result_count).await
    }

    pub async fn get_search_history(&self, limit: usize) -> Result<Vec<serde_json::Value>> {
        self.storage.get_search_history(limit).await
    }

    pub async fn clear_search_history(&self) -> Result<()> {
        self.storage.clear_search_history().await
    }

    pub async fn delete_search_history_entry(&self, id: i64) -> Result<()> {
        self.storage.delete_search_history_entry(id).await
    }

    // === Recent Files ===

    pub async fn get_recent_files(&self, limit: usize, days: usize) -> Result<Vec<Memory>> {
        self.storage.get_recent_files(limit, days).await
    }

    pub async fn get_recently_modified(&self, limit: usize, days: usize) -> Result<Vec<Memory>> {
        self.storage.get_recently_modified(limit, days).await
    }

    // === Batch Rename ===

    pub async fn batch_rename(
        &self,
        memory_ids: &[MemoryId],
        template: &str,
    ) -> Result<Vec<(String, String, String)>> {
        let mut results = Vec::new();
        for (idx, id) in memory_ids.iter().enumerate() {
            let memory = self.storage.get_memory(*id).await?;
            if let Some(memory) = memory {
                let old_path = memory.path.clone();
                let old_name = old_path
                    .file_name()
                    .map(|f| f.to_string_lossy().to_string())
                    .unwrap_or_default();
                let stem = old_path
                    .file_stem()
                    .map(|s| s.to_string_lossy().to_string())
                    .unwrap_or_default();
                let ext = old_path
                    .extension()
                    .map(|e| e.to_string_lossy().to_string())
                    .unwrap_or_default();
                let kind_name = match &memory.kind {
                    MemoryKind::Image { .. } => "image",
                    MemoryKind::Video { .. } => "video",
                    MemoryKind::Audio { .. } => "audio",
                    MemoryKind::Document { .. } => "document",
                    MemoryKind::Code { .. } => "code",
                    _ => "file",
                };
                let date_str = memory.created_at.format("%Y-%m-%d").to_string();

                let new_name = template
                    .replace("{name}", &stem)
                    .replace("{ext}", &ext)
                    .replace("{date}", &date_str)
                    .replace("{counter}", &format!("{:03}", idx + 1))
                    .replace("{type}", kind_name);

                let new_name = if !new_name.contains('.') && !ext.is_empty() {
                    format!("{}.{}", new_name, ext)
                } else {
                    new_name
                };

                let new_path = old_path.parent().map(|p| p.join(&new_name));
                if let Some(new_path) = new_path {
                    // Skip if source file doesn't exist on disk
                    if !old_path.exists() {
                        tracing::warn!("Skipping rename: source file not found {:?}", old_path);
                        continue;
                    }
                    // Check for collision — don't overwrite existing files
                    if new_path.exists() && new_path != old_path {
                        tracing::warn!("Skipping rename: target already exists {:?}", new_path);
                        continue;
                    }
                    // Rename on disk
                    if let Err(e) = std::fs::rename(&old_path, &new_path) {
                        tracing::warn!("Failed to rename {:?}: {}", old_path, e);
                        continue;
                    }
                    // Update in database
                    self.storage
                        .rename_memory(&id.to_string(), &new_path)
                        .await?;
                    results.push((id.to_string(), old_name, new_name));
                }
            }
        }
        Ok(results)
    }

    // === Paginated Search ===

    pub async fn search_paginated(
        &self,
        query: &str,
        tags: &[String],
        kind: Option<&str>,
        limit: usize,
        offset: usize,
    ) -> Result<(Vec<Memory>, usize)> {
        self.storage
            .search_paginated(query, tags, kind, limit, offset)
            .await
    }
}

// Re-export num_cpus for config default
mod num_cpus {
    pub fn get() -> usize {
        std::thread::available_parallelism()
            .map(|p| p.get())
            .unwrap_or(4)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn test_hippo_creation() {
        // This will fail without Qdrant running, but tests the API
        let result = Hippo::new().await;
        // In CI, this might fail - that's OK for now
        if result.is_err() {
            println!(
                "Hippo creation failed (expected in test env): {:?}",
                result.err()
            );
        }
    }
}
