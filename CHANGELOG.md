# Changelog

All notable changes to Hippo will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

> **Note:** This changelog is summary-level. For the authoritative, verified current
> state (modules, what works vs. what is a stub/placeholder), see
> [CLAUDE.md](CLAUDE.md). The `0.1.0`/`0.2.0` sections below are historical and
> predate the `1.x` releases; treat their feature wording as recorded at the time,
> not as a guarantee of current behavior.

## [Unreleased]

Session 16 work merged to `main` (through PR #99), not yet tagged:

- Document chunking + chunk-level retrieval with parent roll-up; a result reranker
  (heuristic default, ONNX-ready); semantic search restored (dim contract, L2-norm,
  RRF fusion).
- Reliability/perf hardening: single-transaction batch upsert; deadlock, tag-count,
  mutex-poison, and embedding-durability fixes; indexer/watcher debounce + concurrency
  fixes.
- CI/security: workspace-wide strict clippy, `cargo deny`/`cargo audit`, a wasm32 job;
  dependency advisory updates.

## [1.2.0] - 2026-02

### Added
- Interactive terminal UI (TUI); desktop notifications.
- SQLite FTS5 full-text search with BM25 ranking.
- Saved searches, search history, recent views, batch rename, paginated search.
- Drag & drop folders, global hotkey (`Cmd+Shift+H`), scheduled auto-indexing.

## [1.1.0] - 2025-12

### Added
- Richer AI content analysis; ultra-fast auto-tagging (`qwen2:0.5b`) in the Ollama path.

## [1.0.0] - 2025-12

### Added
- First GA release: fast indexing path, memory-leak fixes, packaging/icon fixes.

## [0.2.0] - 2024-12-21

### Added
- **Audio Waveform Thumbnails**: Visual waveform previews for audio files
- **AI-Powered Features**:
  - Claude API integration for intelligent file analysis
  - Ollama support for local AI processing
  - Smart tag suggestions with confidence scores
  - File captioning and description generation
  - RAG-based queries over your file collection
- **Duplicate Detection**: Hash-based duplicate file finder with `hippo twins`
- **File Watching**: Real-time file system monitoring with `hippo wade`
- **Colorful CLI**: Enhanced terminal output with icons and colors
- **Dark Mode UI**: Beautiful dark theme support in the desktop app
- **Bulk Operations**: Multi-select files for batch tagging and actions
- **Virtual Paths**: Organize files into virtual collections
- **Search Enhancements**:
  - Natural language search parsing
  - Date range filtering
  - Saved searches
  - Recent search history
- **Knowledge-graph API** (backend only): mind-map/relationship traversal in the core
  library — no visualization UI
- **Code relationship graph** (backend only): built from AST parsing — no visualization UI
- **Code symbol extraction**: AST parser captures imports, functions, and symbols

### Improved
- UI animations and transitions
- Thumbnail caching with smart invalidation
- Progress indicators during indexing
- Error handling and user feedback
- Search performance with better filtering

### Fixed
- CI/CD pipeline stability
- Docker build compatibility
- Cross-platform builds for macOS, Linux, Windows
- Memory usage during large file indexing

## [0.1.0] - 2024-12-01

### Added
- Initial release
- Core indexing functionality for 70+ file types
- SQLite-based local storage
- Basic search with tag filtering
- Tauri desktop application
- CLI tool with fun hippo-themed commands
- EXIF metadata extraction for images
- Code parsing for Rust, Python, JavaScript, Go
- Thumbnail generation for images and videos
