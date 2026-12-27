//! End-to-end tests for PR-2's code-aware search surface: the symbol-index
//! queries behind `hippo code def`/`refs`, FTS over full code BODIES (not just
//! the 256-char preview), and the hybrid path reordering via the code-aware
//! reranker.
//!
//! All OFFLINE and DETERMINISTIC, exactly like `code_parsing_tests`: hash
//! embedder (`local_embeddings = false`), a temp-dir SQLite database, and Qdrant
//! pointed at a closed port so the SQLite fallback is used. No network, no
//! Ollama, no live Qdrant.

use std::path::PathBuf;
use std::sync::Arc;

use hippo_core::embeddings::Embedder;
use hippo_core::indexer::Indexer;
use hippo_core::models::{DocumentFormat, Memory, MemoryKind, Source};
use hippo_core::search::Searcher;
use hippo_core::storage::Storage;
use hippo_core::HippoConfig;
use tempfile::TempDir;

// ------------------------------------------------------------------ helpers

fn offline_config(data_dir: PathBuf) -> HippoConfig {
    HippoConfig {
        data_dir,
        local_embeddings: false,
        ai_api_key: None,
        qdrant_url: "http://127.0.0.1:59323".to_string(), // closed port → SQLite only
        auto_tag_enabled: false,
        ..HippoConfig::default()
    }
}

/// Write `files` into a fresh (non-dotted) project dir and index it to
/// completion, returning the storage + searcher over that index plus the temp
/// dirs (kept alive by the caller).
async fn index_project(files: &[(&str, &str)]) -> (Arc<Storage>, Searcher, TempDir, TempDir) {
    // Visible prefix: the walker skips dot-directories, and tempfile's default
    // name is dotted (which would skip the walk root itself).
    let proj = tempfile::Builder::new()
        .prefix("hippoproj")
        .tempdir()
        .expect("project dir");
    for (name, body) in files {
        std::fs::write(proj.path().join(name), body).expect("write source file");
    }

    let data = tempfile::tempdir().expect("data dir");
    let config = offline_config(data.path().to_path_buf());
    let storage = Arc::new(Storage::new(&config).await.expect("storage"));
    let embedder = Arc::new(Embedder::new(&config).await.expect("embedder"));
    let indexer = Indexer::new(storage.clone(), embedder.clone(), &config).expect("indexer");
    let searcher = Searcher::new(storage.clone(), embedder.clone(), &config)
        .await
        .expect("searcher");

    indexer
        .index_path_blocking(Source::Local {
            root_path: proj.path().to_path_buf(),
        })
        .await
        .expect("blocking index");

    (storage, searcher, proj, data)
}

const RUST_SAMPLE: &str = r#"pub fn build() -> u32 {
    helper(1)
}

fn helper(n: u32) -> u32 {
    n + 1
}

pub fn run() {
    let _ = build();
    let _ = helper(2);
}
"#;

const PY_SAMPLE: &str = r#"def make_sound():
    return "woof"


def main():
    return make_sound()
"#;

const JS_SAMPLE: &str = r#"export function greet(name) {
    return name;
}

function caller() {
    return greet("hi");
}
"#;

const TS_SAMPLE: &str = r#"export function compute(r: number): number {
    return r * r;
}

function driver(): number {
    return compute(3);
}
"#;

// ------------------------------------------- `code def`: non-zero path:line

#[tokio::test]
async fn def_returns_nonzero_path_line_per_language() {
    let (storage, _s, _proj, _data) = index_project(&[
        ("widget.rs", RUST_SAMPLE),
        ("zoo.py", PY_SAMPLE),
        ("app.js", JS_SAMPLE),
        ("shape.ts", TS_SAMPLE),
    ])
    .await;

    // (query, language, expected kind)
    let cases = [
        ("build", "rust", "function"),
        ("make_sound", "python", "function"),
        ("greet", "javascript", "function"),
        ("compute", "typescript", "function"),
    ];
    for (name, lang, kind) in cases {
        let defs = storage
            .find_definitions(name, Some(lang))
            .await
            .unwrap_or_else(|e| panic!("find_definitions({name}): {e}"));
        assert_eq!(defs.len(), 1, "exactly one definition of {name}");
        let d = &defs[0];
        assert_eq!(d.kind, kind, "kind for {name}");
        assert!(
            d.line_start >= 1,
            "NON-ZERO line for {name}, got {}",
            d.line_start
        );
        assert!(d.line_end >= d.line_start, "well-ordered span for {name}");
        // path:line must point at the real file.
        assert!(
            d.path.to_string_lossy().ends_with(match lang {
                "rust" => "widget.rs",
                "python" => "zoo.py",
                "javascript" => "app.js",
                _ => "shape.ts",
            }),
            "path points at the defining file for {name}"
        );
    }

    // --lang filtering is exact on the canonical language: `build` is Rust-only.
    assert!(storage
        .find_definitions("build", Some("python"))
        .await
        .unwrap()
        .is_empty());
}

// ------------------------------------------- `code refs`: calls, not the def

#[tokio::test]
async fn refs_returns_calls_not_the_definition() {
    let (storage, _s, _proj, _data) = index_project(&[("widget.rs", RUST_SAMPLE)]).await;

    // `helper` is DEFINED on line 5 and CALLED on lines 2 and 11.
    let def_line = storage
        .find_definitions("helper", Some("rust"))
        .await
        .unwrap()[0]
        .line_start;

    let calls = storage.find_calls("helper", Some("rust")).await.unwrap();
    assert!(!calls.is_empty(), "helper() has call sites");
    for c in &calls {
        assert!(!c.is_definition, "refs must be call sites only");
        assert_ne!(
            c.line_start, def_line,
            "a call site must not be the definition line"
        );
        assert!(c.line_start >= 1, "NON-ZERO call line");
    }
    // The definition itself is NOT returned by find_calls.
    assert!(
        calls.iter().all(|c| c.line_start != def_line),
        "the definition line is excluded from refs"
    );
}

// --------------------------------- FTS now indexes full code BODIES, not preview

#[tokio::test]
async fn fts_matches_a_token_deep_in_a_function_body() {
    // A unique token placed PAST the 256-char text_preview cutoff, inside a body.
    let needle = "quokkasentinel";
    let mut src = String::from("pub fn padded() -> u32 {\n    // ");
    src.push_str(&"filler ".repeat(60)); // ~420 chars of comment → pushes needle past 256
    src.push('\n');
    src.push_str(&format!("    let {needle} = 42;\n    {needle}\n}}\n"));

    let (storage, searcher, _proj, _data) = index_project(&[("padded.rs", &src)]).await;

    // Precondition: the needle really is beyond the 256-char preview, so the old
    // (preview-only) FTS could not have matched it.
    let mem = storage
        .get_all_memories()
        .await
        .unwrap()
        .into_iter()
        .find(|m| m.path.to_string_lossy().ends_with("padded.rs"))
        .expect("indexed padded.rs");
    let preview = mem.metadata.text_preview.clone().unwrap_or_default();
    assert!(
        !preview.contains(needle),
        "needle must sit past the 256-char preview (preview len {})",
        preview.len()
    );

    // Full-body FTS finds it anyway.
    let results = searcher.search_fts5(needle, None, 10).await.unwrap();
    assert!(
        results
            .memories
            .iter()
            .any(|r| r.memory.path.to_string_lossy().ends_with("padded.rs")),
        "code_body FTS should match a token deep in the function body"
    );

    // A token that appears NOWHERE still returns nothing (no false positives).
    let empty = searcher
        .search_fts5("zzznotpresentzzz", None, 10)
        .await
        .unwrap();
    assert!(empty.memories.is_empty());
}

// --------------- metadata-only re-upsert must not wipe the indexed code body

/// Regression: a metadata-only re-upsert (tag/favorite toggle, re-index while
/// the file is briefly unavailable) round-trips the memory through the DB, so it
/// carries no in-memory `full_text`. The upsert must PRESERVE the already-indexed
/// `code_body` (COALESCE) rather than overwriting it with NULL — otherwise
/// full-body code search silently goes blind until a full reindex.
#[tokio::test]
async fn metadata_only_reupsert_preserves_code_body() {
    // A token that lives only deep in the body (past the 256-char preview), so a
    // match can only come from code_body, never text_preview.
    let needle = "preservemarker";
    let mut src = String::from("pub fn padded() -> u32 {\n    // ");
    src.push_str(&"filler ".repeat(60));
    src.push('\n');
    src.push_str(&format!("    let {needle} = 7;\n    {needle}\n}}\n"));

    let (storage, searcher, _proj, _data) = index_project(&[("lib.rs", &src)]).await;

    // Body token is findable right after indexing.
    let before = searcher.search_fts5(needle, None, 10).await.unwrap();
    assert!(
        !before.memories.is_empty(),
        "body token indexed to start with"
    );

    // Simulate a tag/favorite re-upsert: the memory loaded from the DB has no
    // in-memory body (full_text is #[serde(skip)]).
    let mem = storage
        .get_all_memories()
        .await
        .unwrap()
        .into_iter()
        .find(|m| m.path.to_string_lossy().ends_with("lib.rs"))
        .expect("indexed lib.rs");
    assert!(
        mem.metadata.full_text.is_none(),
        "a round-tripped memory carries no in-memory body"
    );
    assert!(
        !mem.metadata
            .text_preview
            .clone()
            .unwrap_or_default()
            .contains(needle),
        "needle is past the preview, so only code_body can match it"
    );
    storage.upsert_memory(&mem).await.unwrap();

    // The body FTS must survive the metadata-only re-upsert (COALESCE kept it).
    let after = searcher.search_fts5(needle, None, 10).await.unwrap();
    assert!(
        !after.memories.is_empty(),
        "code_body must be preserved across a metadata-only re-upsert"
    );
}

// ------------------- re-upsert keeps the external-content FTS index consistent

/// Regression: `memories.id` is a TEXT primary key, so `INSERT OR REPLACE`
/// churned the implicit rowid on every re-upsert and left phantom entries in the
/// external-content FTS index. `snippet()`/`bm25()` then errored on the dangling
/// rows and the snippet search silently returned nothing. Re-upserting the same
/// memory must leave exactly one live, snippet-able FTS row.
#[tokio::test]
async fn repeated_upsert_keeps_snippet_search_consistent() {
    let data = tempfile::tempdir().expect("data dir");
    let storage = Storage::new(&offline_config(data.path().to_path_buf()))
        .await
        .expect("storage");

    let mut mem = Memory::new(
        PathBuf::from("/docs/report.txt"),
        Source::Local {
            root_path: PathBuf::from("/docs"),
        },
        MemoryKind::Document {
            format: DocumentFormat::PlainText,
            page_count: None,
        },
    );
    mem.metadata.title = Some("Quarterly Report".to_string());
    mem.metadata.text_preview = Some("revenue growth exceeded forecasts".to_string());

    // Upsert the SAME memory several times, exactly as indexing does.
    for _ in 0..3 {
        storage.upsert_memory(&mem).await.expect("upsert");
    }

    // The snippet-producing search path (the one hybrid/code-search uses) must
    // return the row exactly once — no "missing row from content table" error,
    // no phantom duplicates.
    let results = storage
        .search_fts5_with_snippets("\"revenue\"*", None, 10, 0)
        .await
        .expect("snippet search must not error on phantom rows");
    assert_eq!(
        results.len(),
        1,
        "exactly one live FTS row after repeated upserts, got {}",
        results.len()
    );
    assert_eq!(results[0].memory.id, mem.id);
}

// ------------------------- hybrid path reorders via the code-aware reranker

#[tokio::test]
async fn hybrid_ranks_the_symbol_definition_first() {
    // `config.rs` DEFINES parse_config once; `app.rs` only CALLS it, repeatedly,
    // so it is the louder lexical (BM25) match. The reranker's exact-symbol
    // boost must still lift the definer above the caller.
    let definer = "pub fn parse_config(input: &str) -> u32 {\n    input.len() as u32\n}\n";
    let caller = "pub fn run() {\n    let _ = parse_config(\"a\");\n    let _ = parse_config(\"b\");\n    let _ = parse_config(\"c\");\n}\n";

    let (_storage, searcher, _proj, _data) =
        index_project(&[("config.rs", definer), ("app.rs", caller)]).await;

    // The CLI `code search` path uses the code-aware hybrid (symbol boost on).
    let results = searcher
        .hybrid_search_code_aware("parse_config", 10)
        .await
        .unwrap();
    let order: Vec<String> = results
        .memories
        .iter()
        .map(|r| {
            r.memory
                .path
                .file_name()
                .map(|f| f.to_string_lossy().to_string())
                .unwrap_or_default()
        })
        .collect();

    let def_pos = order.iter().position(|n| n == "config.rs");
    let call_pos = order.iter().position(|n| n == "app.rs");
    assert!(
        def_pos.is_some() && call_pos.is_some(),
        "both files should be found, got {order:?}"
    );
    assert!(
        def_pos < call_pos,
        "the file DEFINING parse_config must rank above the caller, got {order:?}"
    );
    assert_eq!(order[0], "config.rs", "definer should be the top hit");
}
