//! Tests for real tree-sitter code parsing + the indexed symbol store.
//!
//! All deterministic and OFFLINE: the parser is a pure function over source
//! text, and the storage / blocking-index tests use the hash embedder
//! (`local_embeddings = false`) against a temp-dir SQLite database with Qdrant
//! pointed at a closed port, exactly like `chunking_tests`/`storage_correctness_tests`.
//! No network, no Ollama, no live Qdrant.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use hippo_core::embeddings::Embedder;
use hippo_core::indexer::code_parser::{CodeParser, ParsedCode};
use hippo_core::indexer::Indexer;
use hippo_core::models::{CodeSymbol, Source};
use hippo_core::storage::Storage;
use hippo_core::HippoConfig;
use tempfile::TempDir;
use uuid::Uuid;

// ------------------------------------------------------------------ helpers

fn offline_config(data_dir: PathBuf) -> HippoConfig {
    HippoConfig {
        data_dir,
        local_embeddings: false, // hash fallback, no Ollama
        ai_api_key: None,        // → EmbeddingProvider::Local
        qdrant_url: "http://127.0.0.1:59322".to_string(), // closed port → SQLite only
        auto_tag_enabled: false, // no Ollama probe during indexing
        ..HippoConfig::default()
    }
}

async fn make_storage() -> (Storage, TempDir) {
    let tmp = tempfile::tempdir().expect("create temp dir");
    let storage = Storage::new(&offline_config(tmp.path().to_path_buf()))
        .await
        .expect("init storage");
    (storage, tmp)
}

fn parse(file: &str, src: &str) -> ParsedCode {
    CodeParser::new()
        .parse(Path::new(file), src)
        .unwrap_or_else(|| panic!("parser returned None for {file}"))
}

/// 1-based line number of the first source line containing `needle`.
fn line_of(src: &str, needle: &str) -> u32 {
    src.lines()
        .position(|l| l.contains(needle))
        .map(|i| i as u32 + 1)
        .unwrap_or_else(|| panic!("`{needle}` not found in sample"))
}

fn def<'a>(parsed: &'a ParsedCode, name: &str, kind: &str) -> &'a CodeSymbol {
    parsed
        .symbols
        .iter()
        .find(|s| s.is_definition && s.name == name && s.kind == kind)
        .unwrap_or_else(|| panic!("no {kind} definition named `{name}`"))
}

fn has_call(parsed: &ParsedCode, name: &str) -> bool {
    parsed
        .symbols
        .iter()
        .any(|s| !s.is_definition && s.name == name)
}

/// Every symbol must carry a real (non-zero, well-ordered) 1-based span — the
/// whole point of this PR vs the old hardcoded `line_start: 0`.
fn assert_spans_sane(parsed: &ParsedCode) {
    for s in &parsed.symbols {
        assert!(s.line_start >= 1, "zero line_start for {:?}", s);
        assert!(
            s.line_end >= s.line_start,
            "line_end < line_start for {:?}",
            s
        );
    }
}

// --------------------------------------------------------------------- Rust

const RUST_SAMPLE: &str = r#"use std::collections::HashMap;

pub struct Widget {
    pub id: u32,
}

pub trait Draw {
    fn draw(&self);
}

impl Widget {
    pub fn new(id: u32) -> Self {
        Widget { id }
    }

    fn render(&self) {
        println!("{}", self.id);
    }
}

pub fn build() -> Widget {
    let w = Widget::new(1);
    w.render();
    w
}
"#;

#[test]
fn parses_rust_symbols() {
    let parsed = parse("widget.rs", RUST_SAMPLE);
    assert_spans_sane(&parsed);

    // Definitions with correct kinds.
    let build = def(&parsed, "build", "function");
    assert_eq!(build.line_start, line_of(RUST_SAMPLE, "pub fn build"));
    assert!(build.line_end > build.line_start, "multi-line fn span");

    def(&parsed, "Widget", "struct");
    def(&parsed, "Draw", "trait");
    def(&parsed, "Widget", "impl");
    let new = def(&parsed, "new", "method");
    assert_eq!(new.line_start, line_of(RUST_SAMPLE, "pub fn new"));
    def(&parsed, "render", "method");

    // Call sites: free call (`Widget::new`), method call (`w.render`), macro.
    assert!(has_call(&parsed, "new"), "Widget::new call");
    assert!(has_call(&parsed, "render"), "w.render() call");
    assert!(has_call(&parsed, "println"), "println! macro");

    // Per-symbol export flag: `pub fn build` is exported, private `render` is not.
    assert!(def(&parsed, "build", "function").is_exported);
    assert!(!def(&parsed, "render", "method").is_exported);

    // Imports / exports / dependencies.
    assert!(parsed.exports.contains(&"Widget".to_string()));
    assert!(parsed.exports.contains(&"build".to_string()));
    assert!(parsed.imports.iter().any(|i| i.contains("HashMap")));
    // `std` is a standard crate → not reported as an external dependency.
    assert!(!parsed.dependencies.contains(&"std".to_string()));
}

// ------------------------------------------------------------------- Python

const PY_SAMPLE: &str = r#"import os
from collections import OrderedDict


class Animal:
    def speak(self):
        return make_sound()


def make_sound():
    return "woof"


def main():
    a = Animal()
    a.speak()
"#;

#[test]
fn parses_python_symbols() {
    let parsed = parse("zoo.py", PY_SAMPLE);
    assert_spans_sane(&parsed);

    let main = def(&parsed, "main", "function");
    assert_eq!(main.line_start, line_of(PY_SAMPLE, "def main"));
    assert!(main.line_end > main.line_start);

    def(&parsed, "make_sound", "function");
    def(&parsed, "Animal", "class");
    def(&parsed, "speak", "method");

    assert!(has_call(&parsed, "make_sound"), "make_sound() call");
    assert!(has_call(&parsed, "Animal"), "Animal() call");
    assert!(has_call(&parsed, "speak"), "a.speak() call");

    assert!(parsed.exports.contains(&"Animal".to_string()));
    assert!(parsed.dependencies.contains(&"os".to_string()));
    assert!(parsed.dependencies.contains(&"collections".to_string()));
}

// --------------------------------------------------------------- JavaScript

const JS_SAMPLE: &str = r#"import { foo } from "./foo";
import React from "react";

export function greet(name) {
    return build(name);
}

export const double = (x) => x * 2;

class Box {
    open() {
        return greet("hi");
    }
}

function build(n) {
    return n;
}
"#;

#[test]
fn parses_javascript_symbols() {
    let parsed = parse("app.js", JS_SAMPLE);
    assert_spans_sane(&parsed);

    let greet = def(&parsed, "greet", "function");
    assert_eq!(
        greet.line_start,
        line_of(JS_SAMPLE, "export function greet")
    );
    assert!(greet.line_end > greet.line_start);

    def(&parsed, "double", "function"); // arrow function assigned to const
    def(&parsed, "Box", "class");
    def(&parsed, "open", "method");
    def(&parsed, "build", "function");

    assert!(has_call(&parsed, "build"), "build() call");
    assert!(has_call(&parsed, "greet"), "greet() call");

    assert!(parsed.exports.contains(&"greet".to_string()));
    assert!(parsed.exports.contains(&"double".to_string()));
    // External dep reported; relative import is not.
    assert!(parsed.dependencies.contains(&"react".to_string()));
    assert!(!parsed.dependencies.iter().any(|d| d.contains("foo")));
}

// --------------------------------------------------------------- TypeScript

const TS_SAMPLE: &str = r#"import { Thing } from "./thing";

export interface Shape {
    area(): number;
}

export type ID = string;

export enum Color {
    Red,
    Green,
}

export class Circle implements Shape {
    radius: number;

    constructor(r: number) {
        this.radius = r;
    }

    area(): number {
        return compute(this.radius);
    }
}

function compute(r: number): number {
    return r * r;
}
"#;

#[test]
fn parses_typescript_symbols() {
    let parsed = parse("shape.ts", TS_SAMPLE);
    assert_spans_sane(&parsed);

    def(&parsed, "Shape", "interface");
    def(&parsed, "ID", "type");
    def(&parsed, "Color", "enum");
    let circle = def(&parsed, "Circle", "class");
    assert_eq!(circle.line_start, line_of(TS_SAMPLE, "export class Circle"));
    def(&parsed, "area", "method");
    let compute = def(&parsed, "compute", "function");
    assert!(compute.line_end > compute.line_start);

    assert!(has_call(&parsed, "compute"), "compute() call inside area()");

    assert!(parsed.exports.contains(&"Shape".to_string()));
    assert!(parsed.exports.contains(&"Circle".to_string()));
}

#[test]
fn unsupported_language_returns_none() {
    assert!(CodeParser::new()
        .parse(Path::new("notes.md"), "# hello")
        .is_none());
    // A parse of a syntactically broken Rust file still returns Some (tree-sitter
    // is error-tolerant) and never panics.
    let parsed = CodeParser::new().parse(Path::new("broken.rs"), "fn oops( {");
    assert!(parsed.is_some());
}

// --------------------------------------------------- review regression tests

#[test]
fn relative_imports_are_not_dependencies() {
    // Python: relative `from .x import y` / `from ..p.s import z` are local.
    let py = "from .models import User\n\
              from ..pkg.sub import thing\n\
              from collections import OrderedDict\n\
              import os\n";
    let parsed = parse("rel.py", py);
    assert!(
        !parsed.dependencies.contains(&"models".to_string()),
        "relative `from .models` must not be an external dependency"
    );
    assert!(!parsed.dependencies.contains(&"pkg".to_string()));
    // Absolute imports are still reported.
    assert!(parsed.dependencies.contains(&"collections".to_string()));
    assert!(parsed.dependencies.contains(&"os".to_string()));

    // Rust: crate-local roots are never external dependencies.
    let rs = "use crate::foo::Bar;\nuse super::baz;\nuse self::inner::X;\nuse serde::Serialize;\n";
    let parsed = parse("rel.rs", rs);
    for local in ["crate", "super", "self"] {
        assert!(
            !parsed.dependencies.contains(&local.to_string()),
            "`{local}` must not be a dependency"
        );
    }
    assert!(parsed.dependencies.contains(&"serde".to_string()));
}

#[test]
fn javascript_export_aliases_and_default() {
    // `export { build as makeWidget, helper }` → the EXTERNAL names are the
    // alias `makeWidget` and the plain `helper`; the local `build` is not an
    // export name.
    let aliased = "function build(n) { return n; }\n\
                   function helper() {}\n\
                   export { build as makeWidget, helper };\n";
    let parsed = parse("aliased.js", aliased);
    assert!(parsed.exports.contains(&"makeWidget".to_string()));
    assert!(parsed.exports.contains(&"helper".to_string()));
    assert!(
        !parsed.exports.contains(&"build".to_string()),
        "the local name behind an alias is not the export name"
    );

    // `export default <identifier>` records the identifier name.
    let default_export = "function thing() {}\nexport default thing;\n";
    let parsed = parse("default.js", default_export);
    assert!(parsed.exports.contains(&"thing".to_string()));
}

#[test]
fn python_decorated_top_level_def_is_exported() {
    // Decorated top-level defs are wrapped in `decorated_definition`; they must
    // still be recognized as top-level exports.
    let py = "import flask\n\napp = flask.Flask(__name__)\n\n\
              @app.route(\"/\")\n\
              def handler():\n    return \"ok\"\n";
    let parsed = parse("routes.py", py);
    assert!(
        parsed.exports.contains(&"handler".to_string()),
        "decorated top-level `handler` should be exported"
    );
    // And it is still a definition symbol with a real span.
    let handler = def(&parsed, "handler", "function");
    assert!(handler.is_exported);
    assert!(handler.line_start > 0);
}

// ---------------------------------------------------------- symbol store

#[tokio::test]
async fn symbol_store_round_trips() {
    let (storage, _tmp) = make_storage().await;
    let mem_id = Uuid::new_v4();
    let path = PathBuf::from("/proj/src/lib.rs");

    let symbols = vec![
        CodeSymbol {
            name: "alpha".into(),
            kind: "function".into(),
            line_start: 10,
            line_end: 20,
            is_definition: true,
            is_exported: true,
        },
        CodeSymbol {
            name: "Beta".into(),
            kind: "struct".into(),
            line_start: 1,
            line_end: 3,
            is_definition: true,
            is_exported: false,
        },
        CodeSymbol {
            name: "alpha".into(),
            kind: "call".into(),
            line_start: 25,
            line_end: 25,
            is_definition: false,
            is_exported: false,
        },
    ];

    let written = storage
        .upsert_symbols(mem_id, &path, "rust", &symbols)
        .await
        .expect("upsert symbols");
    assert_eq!(written, 3);

    // find_definitions: indexed name lookup, carries memory/path/line span.
    let defs = storage
        .find_definitions("alpha", Some("rust"))
        .await
        .expect("find defs");
    assert_eq!(defs.len(), 1);
    assert_eq!(defs[0].kind, "function");
    assert_eq!(defs[0].line_start, 10);
    assert_eq!(defs[0].line_end, 20);
    assert_eq!(defs[0].memory_id, mem_id);
    assert_eq!(defs[0].path, path);
    assert!(defs[0].is_definition);

    // Language filter excludes other languages; the None variant matches any.
    assert!(storage
        .find_definitions("alpha", Some("python"))
        .await
        .unwrap()
        .is_empty());
    assert_eq!(
        storage.find_definitions("Beta", None).await.unwrap().len(),
        1
    );

    // find_calls returns only call sites.
    let calls = storage.find_calls("alpha", None).await.expect("find calls");
    assert_eq!(calls.len(), 1);
    assert!(!calls[0].is_definition);
    assert_eq!(calls[0].line_start, 25);

    // Re-upsert replaces rather than duplicates (re-index safety).
    storage
        .upsert_symbols(mem_id, &path, "rust", &symbols)
        .await
        .unwrap();
    assert_eq!(
        storage.find_definitions("alpha", None).await.unwrap().len(),
        1
    );

    // Delete clears every row for the memory.
    storage
        .delete_symbols(mem_id)
        .await
        .expect("delete symbols");
    assert!(storage
        .find_definitions("alpha", None)
        .await
        .unwrap()
        .is_empty());
    assert!(storage.find_calls("alpha", None).await.unwrap().is_empty());
}

// ---------------------------------------------------- blocking CLI index path

#[tokio::test]
async fn blocking_index_populates_symbols_and_returns_counts() {
    // Source files live in their own dir, separate from the SQLite data dir.
    // Use a visible prefix: the indexer skips dot-directories, and tempfile's
    // default name starts with `.` (which would make the walk root itself
    // skipped).
    let proj = tempfile::Builder::new()
        .prefix("hippoproj")
        .tempdir()
        .expect("project dir");
    std::fs::write(proj.path().join("widget.rs"), RUST_SAMPLE).unwrap();
    std::fs::write(proj.path().join("zoo.py"), PY_SAMPLE).unwrap();

    let data = tempfile::tempdir().expect("data dir");
    let config = offline_config(data.path().to_path_buf());
    let storage = Arc::new(Storage::new(&config).await.expect("storage"));
    let embedder = Arc::new(Embedder::new(&config).await.expect("embedder"));
    let indexer = Indexer::new(storage.clone(), embedder.clone(), &config).expect("indexer");

    let summary = indexer
        .index_path_blocking(Source::Local {
            root_path: proj.path().to_path_buf(),
        })
        .await
        .expect("blocking index");

    assert!(
        summary.files >= 2,
        "expected >=2 files, got {}",
        summary.files
    );
    assert!(
        summary.symbols > 0,
        "expected symbols to be indexed, got {}",
        summary.symbols
    );
    // Fast/offline mode generates no embeddings, hence no chunks.
    assert_eq!(summary.chunks, 0);

    // The whole point of blocking: symbols are queryable the instant it returns.
    let rust_defs = storage
        .find_definitions("build", Some("rust"))
        .await
        .expect("find build");
    assert!(!rust_defs.is_empty(), "build() should be indexed");
    assert_eq!(rust_defs[0].kind, "function");
    assert!(rust_defs[0].line_start > 0);

    let py_defs = storage
        .find_definitions("make_sound", Some("python"))
        .await
        .expect("find make_sound");
    assert!(!py_defs.is_empty(), "make_sound() should be indexed");
}
