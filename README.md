<p align="center">
  <img src="assets/hippo-icon.svg" alt="Hippo Logo" width="120" height="120">
</p>

<h1 align="center">Hippo</h1>

<p align="center">
  <strong>A local-first file indexer and search engine for your own machine.</strong>
</p>

<p align="center">
  Index your folders, search them fast, and keep every byte on your computer.
  Local AI is optional and bolt-on, not required.
</p>

<p align="center">
  <a href="#what-works-today">What works</a> •
  <a href="#install">Install</a> •
  <a href="#usage">Usage</a> •
  <a href="#optional-local-ai-ollama">Optional AI</a> •
  <a href="#architecture">Architecture</a> •
  <a href="#contributing">Contributing</a>
</p>

<p align="center">
  <a href="https://github.com/greplabs/hippo/actions/workflows/ci.yml"><img src="https://github.com/greplabs/hippo/actions/workflows/ci.yml/badge.svg" alt="CI"></a>
  <img src="https://img.shields.io/badge/rust-stable-orange.svg" alt="Rust">
  <img src="https://img.shields.io/badge/tauri-2.0-blue.svg" alt="Tauri">
  <img src="https://img.shields.io/badge/license-MIT-green.svg" alt="License">
</p>

---

## What is Hippo?

Hippo indexes files from your local folders, extracts metadata, and gives you fast
search across everything from a command line, an interactive terminal UI, or a
desktop app. It runs entirely on your machine: no account, no cloud, no telemetry.

The core indexing and search features work **offline with zero external services** —
you only need a Rust toolchain to build it. Semantic/AI features are **optional** and
require you to install [Ollama](https://ollama.com/) and pull a model yourself (see
[Optional: Local AI](#optional-local-ai-ollama)); without it, Hippo falls back to
keyword search.

Three surfaces, one core library:

- **CLI** (`hippo`) — scriptable commands for indexing, search, duplicates, watching.
- **TUI** — an interactive terminal UI (ratatui) for browsing your index.
- **Desktop GUI** — a Tauri 2 app with a no-build-step HTML/JS frontend.

There is also an experimental REST API server (`hippo-web`) and WebAssembly bindings
(`hippo-wasm`); these are less mature than the three surfaces above.

## What works today

Everything in this section works **offline, with no external services** (no Ollama, no
network). It needs only the files on your disk.

- **Local indexing** — walks your folders and indexes 70+ file extensions (images,
  video, audio, documents, spreadsheets, presentations, code, archives). Parallel
  batch processing, progress with ETA, and smart re-indexing that skips unchanged
  files by mtime. Skips `.git`, `node_modules`, `.venv`, `__pycache__`, `target`,
  `build`, `dist`.
- **Fast keyword search** — SQLite **FTS5** full-text index with **BM25** ranking
  (weighted: title > filename > tags > content). Supports `AND`/`OR`/`NOT`, quoted
  phrases, and prefix queries, with cursor-based pagination.
- **Fuzzy search** — Levenshtein-distance matching for typo tolerance.
- **Metadata extraction** — EXIF for images (incl. GPS and dimensions), audio/video
  duration, document info, and tree-sitter AST parsing for Rust/Python/JS/Go (imports,
  functions, symbols).
- **Tags, favorites, collections** — user/system/AI tag kinds, hierarchical tags,
  colors, star/unstar, and virtual collections.
- **Duplicate detection** — SHA-256 content hashing (large files are hashed by a
  sampled prefix for speed) to find exact duplicates.
- **Real-time file watching** — the `notify` crate re-indexes created/modified files
  and removes deleted ones, with debouncing and pause/resume.
- **Thumbnails** — two-tier cache (in-memory LRU + disk) for images; video frames via
  `ffmpeg` and PDFs via `pdfium` when those tools are available.
- **Desktop UI niceties** — grid/list views, type filters, sort, dark mode, bulk
  operations (tag/rename/delete, export to JSON/CSV), saved searches, search history,
  recent views, drag-and-drop folders, a system tray, and a global hotkey
  (`Cmd+Shift+H`).

## Optional: Local AI (Ollama)

These features are **off by default and optional**. They require a separately
installed [Ollama](https://ollama.com/) server and at least one pulled model. Result
quality depends entirely on the model you run. If Ollama is unreachable, Hippo does
**not** error — it silently falls back to a deterministic hash embedding, which keeps
the app working but makes "semantic" results no better than keyword search. Treat
semantic results as meaningful **only** when Ollama is actually running.

With Ollama installed and a model pulled:

- **Semantic & hybrid search** — text embeddings via `nomic-embed-text` (768-dim),
  stored in Qdrant (with a SQLite fallback), combined with keyword search.
- **RAG chat & text generation** — ask questions over your indexed files
  (`gemma2:2b` by default).
- **Document & code analysis** and **image captioning** (`llava`).

```bash
# One-time setup for the optional AI features
ollama pull nomic-embed-text   # embeddings (~274 MB) — required for semantic search
ollama pull gemma2:2b          # chat/generation (~1.6 GB)
ollama pull llava              # optional: image captioning
```

> **Note on `hippo brain`:** the CLI auto-tagging command (`hippo brain`) is the one
> AI feature that is **not** local — it calls the Anthropic **Claude API** and
> requires an `ANTHROPIC_API_KEY`. It sends file content to a third party and may
> incur cost. Everything else above runs locally through Ollama.

## Not yet / experimental

To set expectations honestly, these are **not** working features:

- **Image semantic search is a placeholder.** The "image embedding" is a 16×16 pixel
  downsample written into a vector — it is *not* CLIP and will not find visually
  similar images meaningfully. Duplicate detection for images relies on exact SHA-256
  hashing, not perceptual hashing.
- **Knowledge-graph visualization is backend-only.** A mind-map/graph API exists in
  the core (`get_mind_map`), but there is no D3/force-directed visualization in any
  UI yet.
- **Cloud sources are not implemented.** `GoogleDrive`, `iCloud`, `Dropbox`,
  `OneDrive`, and `S3` exist only as enum variants for display; there is no connector,
  auth, or sync. Only `Local` folders are indexed.
- **Location map, smart collections, face clustering, natural-language file
  operations** — planned, not built.

## Install

**Build from source is the only supported install today. There are no prebuilt,
signed, or notarized binaries.** A tag-triggered release workflow exists but does not
produce signed/notarized installers, so treat anything it builds as unofficial.

### Prerequisites

- [Rust](https://rustup.rs/) — a recent stable toolchain (CI builds on current stable).
- Optional: [Ollama](https://ollama.com/) for the AI features above.
- Optional: `ffmpeg` (video thumbnails) and a `pdfium` library (PDF thumbnails).
- Optional: [Docker](https://www.docker.com/) for the web-server deployment.

### Build and run

```bash
git clone https://github.com/greplabs/hippo.git
cd hippo

# Desktop app (requires the Tauri CLI: cargo install tauri-cli)
cargo tauri dev            # or: cargo run -p hippo-tauri

# CLI
cargo run -p hippo-cli -- --help
```

## Usage

### CLI

Hippo's CLI uses hippo-themed command names (each has plain-English aliases).

```bash
cargo build -p hippo-cli            # binary at ./target/debug/hippo

hippo chomp ~/Documents             # index a folder   (aliases: eat, index, add)
hippo sniff "vacation photos"       # keyword search   (aliases: search, find, s)
hippo weight                        # index stats       (aliases: stats, info)
hippo twins                         # find duplicates   (aliases: duplicates, dupes)
hippo wade ~/Documents              # watch for changes (alias:  watch)
hippo herd                          # list sources      (aliases: sources, folders)
hippo tui                           # interactive terminal UI (alias: ui)
```

Optional AI commands (require Ollama, except `brain` which uses the Claude API):

```bash
hippo think "notes about taxes"     # semantic search   (aliases: semantic, ai-search)
hippo kin <file>                    # find similar files (aliases: similar, related)
hippo chat                          # RAG chat over your index (aliases: ask, rag)
hippo brain ~/Documents             # auto-tag via Claude API (needs ANTHROPIC_API_KEY)
```

Run `hippo --help` for the full command list.

### Web server (Docker)

`hippo-web` exposes a REST API and a web UI. It is the least mature surface; use it if
you want a self-hosted/browser experience.

```bash
cp .env.example .env            # configure ports/paths
docker compose up -d            # starts hippo-web (:3000) + Qdrant (:6333/:6334)
curl http://localhost:3000/health
```

See [DOCKER.md](DOCKER.md) and [DEPLOYMENT.md](DEPLOYMENT.md) for details. A static
demo with **mock** (not live) API responses lives in `demo/` and can be deployed to
Vercel — see [VERCEL-QUICKSTART.md](VERCEL-QUICKSTART.md).

## Architecture

```
┌──────────────┐   ┌──────────────┐   ┌──────────────┐
│  Surfaces    │   │              │   │              │
│  CLI / TUI   │──▶│  hippo-core  │──▶│   SQLite     │  text/FTS5, metadata, tags
│  Desktop GUI │   │   (Rust)     │   │  (+ FTS5)    │
│  Web (REST)  │   │              │   └──────────────┘
└──────────────┘   │              │   ┌──────────────┐
                   │              │──▶│  Qdrant      │  vectors (optional; SQLite
                   │              │   │  (optional)  │  fallback if unavailable)
                   │              │   └──────────────┘
                   │              │   ┌──────────────┐
                   │              │──▶│  Ollama      │  embeddings / chat / vision
                   └──────────────┘   │  (optional)  │  (optional, external)
                                      └──────────────┘
```

| Crate | Role |
|-------|------|
| `hippo-core` | Indexing, storage (SQLite + FTS5), search, embeddings, Ollama/AI, watcher, thumbnails, duplicates |
| `hippo-cli` | Command-line interface + interactive TUI (ratatui) |
| `hippo-tauri` | Desktop app (Tauri 2) with a standalone HTML/JS UI |
| `hippo-web` | REST API server (experimental) |
| `hippo-wasm` | WebAssembly bindings (experimental) |

See [CLAUDE.md](CLAUDE.md) for the module-level map and [docs/](docs/) for deeper
documentation.

## Tech stack

| Component | Technology |
|-----------|------------|
| Core | Rust (stable) |
| Desktop | Tauri 2.0, vanilla HTML/JS/CSS (no build step) |
| Storage | SQLite with FTS5; Qdrant for optional vector search |
| AI (optional) | Ollama (`nomic-embed-text`, `gemma2:2b`, `llava`); Claude API for `hippo brain` |

## Performance

Keyword search is backed by SQLite FTS5, which stays fast on large indexes, and
indexing runs in parallel batches with a fast path that skips embedding generation.
We do **not** publish verified throughput numbers yet. [BENCHMARKS.md](BENCHMARKS.md)
describes the one benchmark that actually exists (local Ollama tagging latency) and how
to measure indexing/search on your own data — any single figure is machine-specific.

## Roadmap & direction

The project is moving toward a **CLI-first, local code-aware search** experience while
keeping the desktop GUI. Today that means fast local indexing plus tree-sitter AST
parsing of code; **code-aware *semantic* search is a goal, not a shipped feature.**

See [ROADMAP.md](ROADMAP.md) for the longer list. Items there are plans, not promises.

## Contributing

Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md).

```bash
git checkout -b feature/your-change
cargo fmt --all
cargo clippy --workspace --all-targets --all-features -- -D warnings
cargo test --workspace
```

CI (`.github/workflows/ci.yml`) runs workspace-wide clippy with `-D warnings`, the full
test suite, a `wasm32-unknown-unknown` check, and `cargo deny`/`cargo audit`. Please
make sure these pass locally before opening a PR.

## License

MIT — see [LICENSE](LICENSE). Copyright (c) 2024–2026 GrepLabs.

---

<p align="center">
  <sub>🦛 Hippos can hold their breath underwater for about five minutes. Hippo (the app) just holds your file index — locally.</sub>
</p>
