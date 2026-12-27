//! Code parsing using tree-sitter for accurate AST analysis.
//!
//! Parses source files with the real tree-sitter grammars (NOT regex) for the
//! four languages whose grammars are vendored into the build:
//!
//! - **Rust** (`tree-sitter-rust`)
//! - **Python** (`tree-sitter-python`)
//! - **JavaScript / JSX** (`tree-sitter-javascript`)
//! - **TypeScript / TSX** (`tree-sitter-typescript`)
//!
//! For each file it extracts, with correct 1-based line spans taken straight
//! from the AST node ranges:
//!
//! - **Definitions** — functions, methods, and the language's type-level
//!   constructs (Rust struct/enum/trait/impl; Python/JS/TS class; TS
//!   interface/enum/type alias).
//! - **Call sites** — function and method call expressions (plus Rust macro
//!   invocations).
//! - **Imports / exports / dependencies**.
//!
//! Any file in an unsupported language, or a parse that tree-sitter cannot even
//! begin (no language set), degrades gracefully to `None` — the caller keeps the
//! file as a plain code memory (language + line count) and indexing never panics.

use crate::models::CodeSymbol;
use std::path::Path;
use tree_sitter::{Language, Node, Parser};

/// Guard against pathological nesting blowing the stack on adversarial input.
/// Real-world source rarely nests beyond a few dozen levels.
const MAX_DEPTH: usize = 512;

/// Structured result of parsing a single source file.
#[derive(Debug, Default, Clone)]
pub struct ParsedCode {
    /// Raw import statements (one entry per import), as written in the source.
    pub imports: Vec<String>,
    /// Names of exported / publicly-visible definitions.
    pub exports: Vec<String>,
    /// External dependency roots referenced by the imports (deduplicated).
    pub dependencies: Vec<String>,
    /// Every definition and call site discovered, in source order.
    pub symbols: Vec<CodeSymbol>,
}

/// A stateless parser facade. Each [`parse`](CodeParser::parse) call builds its
/// own tree-sitter `Parser`, so the type is cheap to construct and safe to use
/// from the parallel indexing batch (each rayon worker parses independently).
#[derive(Debug, Default)]
pub struct CodeParser;

impl CodeParser {
    pub fn new() -> Self {
        Self
    }

    /// Parse a source file, returning its structural information, or `None` if
    /// the language is unsupported or tree-sitter could not initialise. A
    /// grammar that produces a partial/error tree still yields whatever symbols
    /// were recovered (tree-sitter is error-tolerant) rather than failing.
    pub fn parse(&self, path: &Path, content: &str) -> Option<ParsedCode> {
        let lang = Lang::from_path(path)?;

        let mut parser = Parser::new();
        if parser.set_language(&lang.ts_language()).is_err() {
            tracing::warn!(
                "tree-sitter: failed to set language for {:?}; skipping symbol extraction",
                path
            );
            return None;
        }

        let Some(tree) = parser.parse(content, None) else {
            tracing::warn!("tree-sitter: parse returned no tree for {:?}", path);
            return None;
        };

        let src = content.as_bytes();
        let mut collector = Collector::new(src);
        let root = tree.root_node();
        match lang {
            Lang::Rust => collector.walk_rust(root, false, 0),
            Lang::Python => collector.walk_python(root, false, 0),
            Lang::JavaScript | Lang::TypeScript | Lang::Tsx => collector.walk_js(root, false, 0),
        }
        Some(collector.into_parsed())
    }
}

/// The languages we actually parse, resolved from the file extension (more
/// reliable than a display name for `.jsx`/`.tsx`).
#[derive(Debug, Clone, Copy)]
enum Lang {
    Rust,
    Python,
    JavaScript,
    TypeScript,
    Tsx,
}

impl Lang {
    fn from_path(path: &Path) -> Option<Self> {
        let ext = path.extension()?.to_str()?.to_ascii_lowercase();
        match ext.as_str() {
            "rs" => Some(Lang::Rust),
            "py" | "pyi" => Some(Lang::Python),
            "js" | "mjs" | "cjs" | "jsx" => Some(Lang::JavaScript),
            "ts" | "mts" | "cts" => Some(Lang::TypeScript),
            "tsx" => Some(Lang::Tsx),
            _ => None,
        }
    }

    fn ts_language(self) -> Language {
        match self {
            Lang::Rust => tree_sitter_rust::LANGUAGE.into(),
            Lang::Python => tree_sitter_python::LANGUAGE.into(),
            Lang::JavaScript => tree_sitter_javascript::LANGUAGE.into(),
            Lang::TypeScript => tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into(),
            Lang::Tsx => tree_sitter_typescript::LANGUAGE_TSX.into(),
        }
    }
}

/// Accumulates symbols/imports/exports while walking an AST.
struct Collector<'a> {
    src: &'a [u8],
    imports: Vec<String>,
    exports: Vec<String>,
    deps: Vec<String>,
    symbols: Vec<CodeSymbol>,
}

impl<'a> Collector<'a> {
    fn new(src: &'a [u8]) -> Self {
        Self {
            src,
            imports: Vec::new(),
            exports: Vec::new(),
            deps: Vec::new(),
            symbols: Vec::new(),
        }
    }

    fn into_parsed(self) -> ParsedCode {
        ParsedCode {
            imports: self.imports,
            exports: self.exports,
            dependencies: self.deps,
            symbols: self.symbols,
        }
    }

    fn add_def(&mut self, name: String, kind: &str, node: Node, is_exported: bool) {
        if name.is_empty() {
            return;
        }
        self.symbols.push(CodeSymbol {
            name,
            kind: kind.to_string(),
            line_start: line_start(node),
            line_end: line_end(node),
            is_definition: true,
            is_exported,
        });
    }

    fn add_call(&mut self, name: String, kind: &str, node: Node) {
        if name.is_empty() {
            return;
        }
        self.symbols.push(CodeSymbol {
            name,
            kind: kind.to_string(),
            line_start: line_start(node),
            line_end: line_end(node),
            is_definition: false,
            is_exported: false,
        });
    }

    fn push_dep(&mut self, dep: &str) {
        if !dep.is_empty() && !self.deps.iter().any(|d| d == dep) {
            self.deps.push(dep.to_string());
        }
    }

    fn push_export(&mut self, name: &str) {
        if !name.is_empty() && !self.exports.iter().any(|e| e == name) {
            self.exports.push(name.to_string());
        }
    }

    // ------------------------------------------------------------------- Rust

    fn walk_rust(&mut self, node: Node, in_impl: bool, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match node.kind() {
            "function_item" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let nm = text(name, self.src).to_string();
                    let kind = if in_impl { "method" } else { "function" };
                    let exported = rust_is_pub(node);
                    if exported {
                        self.push_export(&nm);
                    }
                    self.add_def(nm, kind, node, exported);
                }
                // A function body opens a fresh scope: nested fns are functions.
                for child in children(node) {
                    self.walk_rust(child, false, depth + 1);
                }
                return;
            }
            "struct_item" | "enum_item" | "trait_item" | "union_item" => {
                let kind = match node.kind() {
                    "struct_item" => "struct",
                    "enum_item" => "enum",
                    "trait_item" => "trait",
                    _ => "union",
                };
                if let Some(name) = node.child_by_field_name("name") {
                    let nm = text(name, self.src).to_string();
                    let exported = rust_is_pub(node);
                    if exported {
                        self.push_export(&nm);
                    }
                    self.add_def(nm, kind, node, exported);
                }
                // Methods declared in a trait body are methods.
                let inner_impl = node.kind() == "trait_item";
                for child in children(node) {
                    self.walk_rust(child, inner_impl, depth + 1);
                }
                return;
            }
            "impl_item" => {
                if let Some(ty) = node.child_by_field_name("type") {
                    self.add_def(text(ty, self.src).to_string(), "impl", node, false);
                }
                for child in children(node) {
                    self.walk_rust(child, true, depth + 1);
                }
                return;
            }
            "use_declaration" => self.rust_import(node),
            "macro_invocation" => {
                if let Some(mac) = node.child_by_field_name("macro") {
                    self.add_call(rust_path_last(mac, self.src), "macro", node);
                }
            }
            "call_expression" => {
                if let Some(func) = node.child_by_field_name("function") {
                    if let Some(nm) = rust_call_name(func, self.src) {
                        self.add_call(nm, "call", node);
                    }
                }
            }
            _ => {}
        }
        for child in children(node) {
            self.walk_rust(child, in_impl, depth + 1);
        }
    }

    fn rust_import(&mut self, node: Node) {
        let arg = node
            .child_by_field_name("argument")
            .map(|n| text(n, self.src).to_string())
            .unwrap_or_else(|| {
                text(node, self.src)
                    .trim_start_matches("use ")
                    .trim_end_matches(';')
                    .trim()
                    .to_string()
            });
        let root: String = arg
            .chars()
            .take_while(|c| c.is_alphanumeric() || *c == '_')
            .collect();
        if !matches!(
            root.as_str(),
            "" | "std" | "core" | "alloc" | "crate" | "self" | "super"
        ) {
            self.push_dep(&root);
        }
        self.imports.push(arg);
    }

    // ----------------------------------------------------------------- Python

    fn walk_python(&mut self, node: Node, in_class: bool, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match node.kind() {
            "function_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let nm = text(name, self.src).to_string();
                    let kind = if in_class { "method" } else { "function" };
                    let exported = !in_class && py_top_level(node) && !nm.starts_with('_');
                    if exported {
                        self.push_export(&nm);
                    }
                    self.add_def(nm, kind, node, exported);
                }
                for child in children(node) {
                    self.walk_python(child, false, depth + 1);
                }
                return;
            }
            "class_definition" => {
                if let Some(name) = node.child_by_field_name("name") {
                    let nm = text(name, self.src).to_string();
                    let exported = py_top_level(node) && !nm.starts_with('_');
                    if exported {
                        self.push_export(&nm);
                    }
                    self.add_def(nm, "class", node, exported);
                }
                for child in children(node) {
                    self.walk_python(child, true, depth + 1);
                }
                return;
            }
            "import_statement" | "import_from_statement" => self.py_import(node),
            "call" => {
                if let Some(func) = node.child_by_field_name("function") {
                    if let Some(nm) = py_call_name(func, self.src) {
                        self.add_call(nm, "call", node);
                    }
                }
            }
            _ => {}
        }
        for child in children(node) {
            self.walk_python(child, in_class, depth + 1);
        }
    }

    fn py_import(&mut self, node: Node) {
        self.imports.push(text(node, self.src).to_string());
        match node.kind() {
            "import_statement" => {
                for child in children(node) {
                    let name_node = match child.kind() {
                        "dotted_name" => Some(child),
                        "aliased_import" => child.child_by_field_name("name"),
                        _ => None,
                    };
                    if let Some(nn) = name_node {
                        let root = text(nn, self.src).split('.').next().unwrap_or("");
                        self.push_dep(root);
                    }
                }
            }
            "import_from_statement" => {
                if let Some(module) = node.child_by_field_name("module_name") {
                    let module_text = text(module, self.src);
                    // Relative imports (`from . import x`, `from .foo import y`,
                    // `from ..pkg.sub import z`) are local, NOT external deps —
                    // the module text is a `relative_import` starting with '.'.
                    if !module_text.starts_with('.') {
                        let root = module_text.split('.').next().unwrap_or("");
                        self.push_dep(root);
                    }
                }
            }
            _ => {}
        }
    }

    // ----------------------------------------------------------- JavaScript/TS

    fn walk_js(&mut self, node: Node, exported: bool, depth: usize) {
        if depth > MAX_DEPTH {
            return;
        }
        match node.kind() {
            "function_declaration" | "generator_function_declaration" | "function_signature" => {
                self.js_named_def(node, "function", exported);
                for child in children(node) {
                    self.walk_js(child, false, depth + 1);
                }
                return;
            }
            "method_definition" => {
                self.js_named_def(node, "method", false);
                for child in children(node) {
                    self.walk_js(child, false, depth + 1);
                }
                return;
            }
            "class_declaration" | "abstract_class_declaration" => {
                self.js_named_def(node, "class", exported);
                for child in children(node) {
                    self.walk_js(child, false, depth + 1);
                }
                return;
            }
            "interface_declaration" => self.js_named_def(node, "interface", exported),
            "enum_declaration" => self.js_named_def(node, "enum", exported),
            "type_alias_declaration" => self.js_named_def(node, "type", exported),
            "variable_declarator" => {
                // `const foo = () => {}` / `const bar = function () {}`
                if let Some(value) = node.child_by_field_name("value") {
                    if matches!(value.kind(), "arrow_function" | "function_expression") {
                        if let Some(name) = node.child_by_field_name("name") {
                            let nm = text(name, self.src).to_string();
                            if exported {
                                self.push_export(&nm);
                            }
                            self.add_def(nm, "function", node, exported);
                        }
                    }
                }
            }
            "import_statement" => self.js_import(node),
            "export_statement" => {
                // Record `export { a, b }` names, then descend into any inline
                // declaration (`export function f`, `export const g = ...`) with
                // the exported flag set so the definition is marked public.
                self.js_export_clause(node);
                for child in children(node) {
                    self.walk_js(child, true, depth + 1);
                }
                return;
            }
            "call_expression" => {
                if let Some(func) = node.child_by_field_name("function") {
                    if let Some(nm) = js_call_name(func, self.src) {
                        self.add_call(nm, "call", node);
                    }
                }
            }
            _ => {}
        }
        for child in children(node) {
            self.walk_js(child, exported, depth + 1);
        }
    }

    fn js_named_def(&mut self, node: Node, kind: &str, exported: bool) {
        if let Some(name) = node.child_by_field_name("name") {
            let nm = text(name, self.src).to_string();
            if exported {
                self.push_export(&nm);
            }
            self.add_def(nm, kind, node, exported);
        }
    }

    fn js_export_clause(&mut self, node: Node) {
        for child in children(node) {
            if child.kind() == "export_clause" {
                for spec in children(child) {
                    if spec.kind() == "export_specifier" {
                        // The externally visible name is the alias when present
                        // (`export { foo as bar }` exports `bar`, not `foo`).
                        let name = spec
                            .child_by_field_name("alias")
                            .or_else(|| spec.child_by_field_name("name"))
                            .map(|n| text(n, self.src).to_string());
                        if let Some(nm) = name {
                            self.push_export(&nm);
                        }
                    }
                }
            }
        }

        // `export default <expr>`: the default value sits in the `value` field.
        // Record the identifier name (or a named function/class expression); a
        // truly anonymous default is recorded as "default".
        if let Some(value) = node.child_by_field_name("value") {
            let name = if value.kind() == "identifier" {
                text(value, self.src).to_string()
            } else {
                value
                    .child_by_field_name("name")
                    .map(|n| text(n, self.src).to_string())
                    .unwrap_or_else(|| "default".to_string())
            };
            self.push_export(&name);
        }
    }

    fn js_import(&mut self, node: Node) {
        self.imports.push(text(node, self.src).to_string());
        if let Some(source) = node.child_by_field_name("source") {
            let raw = text(source, self.src).trim_matches(|c| c == '"' || c == '\'' || c == '`');
            if raw.starts_with('.') || raw.is_empty() {
                return; // relative import, not an external dependency
            }
            let dep = if let Some(scoped) = raw.strip_prefix('@') {
                let mut parts = scoped.splitn(3, '/');
                let org = parts.next().unwrap_or("");
                match parts.next() {
                    Some(pkg) if !pkg.is_empty() => format!("@{org}/{pkg}"),
                    _ => format!("@{org}"),
                }
            } else {
                raw.split('/').next().unwrap_or("").to_string()
            };
            self.push_dep(&dep);
        }
    }
}

// --------------------------------------------------------------------- helpers

fn children<'tree>(node: Node<'tree>) -> Vec<Node<'tree>> {
    let mut cursor = node.walk();
    node.children(&mut cursor).collect()
}

fn text<'a>(node: Node, src: &'a [u8]) -> &'a str {
    node.utf8_text(src).unwrap_or("")
}

fn line_start(node: Node) -> u32 {
    node.start_position().row as u32 + 1
}

fn line_end(node: Node) -> u32 {
    node.end_position().row as u32 + 1
}

fn rust_is_pub(node: Node) -> bool {
    let mut cursor = node.walk();
    let is_pub = node
        .children(&mut cursor)
        .any(|c| c.kind() == "visibility_modifier");
    is_pub
}

/// Last path segment of a Rust path used in call position (`a::b::c` → `c`).
fn rust_path_last(node: Node, src: &[u8]) -> String {
    match node.kind() {
        "scoped_identifier" => node
            .child_by_field_name("name")
            .map(|n| text(n, src).to_string())
            .unwrap_or_default(),
        _ => text(node, src).to_string(),
    }
}

fn rust_call_name(func: Node, src: &[u8]) -> Option<String> {
    match func.kind() {
        "identifier" => Some(text(func, src).to_string()),
        "scoped_identifier" => func
            .child_by_field_name("name")
            .map(|n| text(n, src).to_string()),
        "field_expression" => func
            .child_by_field_name("field")
            .map(|n| text(n, src).to_string()),
        "generic_function" => func
            .child_by_field_name("function")
            .and_then(|f| rust_call_name(f, src)),
        _ => None,
    }
}

fn py_call_name(func: Node, src: &[u8]) -> Option<String> {
    match func.kind() {
        "identifier" => Some(text(func, src).to_string()),
        "attribute" => func
            .child_by_field_name("attribute")
            .map(|n| text(n, src).to_string()),
        _ => None,
    }
}

fn js_call_name(func: Node, src: &[u8]) -> Option<String> {
    match func.kind() {
        "identifier" => Some(text(func, src).to_string()),
        "member_expression" => func
            .child_by_field_name("property")
            .map(|n| text(n, src).to_string()),
        _ => None,
    }
}

/// Whether a Python definition node sits directly at module scope.
fn py_top_level(node: Node) -> bool {
    match node.parent() {
        // Plain top-level def/class.
        Some(p) if p.kind() == "module" => true,
        // Decorated top-level def/class (`@app.route(...)\ndef handler(): ...`):
        // tree-sitter wraps it in `decorated_definition`, so check its parent.
        Some(p) if p.kind() == "decorated_definition" => {
            p.parent().map(|pp| pp.kind()) == Some("module")
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::Path;

    #[test]
    fn parses_rust_definitions_and_calls_with_real_lines() {
        let src = "pub fn alpha() {\n    beta();\n}\n\nfn beta() {}\n";
        let parsed = CodeParser::new()
            .parse(Path::new("x.rs"), src)
            .expect("rust parse");

        let alpha = parsed
            .symbols
            .iter()
            .find(|s| s.name == "alpha" && s.is_definition)
            .expect("alpha def");
        assert_eq!(alpha.kind, "function");
        assert_eq!(alpha.line_start, 1);
        assert_eq!(alpha.line_end, 3);
        assert!(parsed.exports.contains(&"alpha".to_string()));

        assert!(parsed
            .symbols
            .iter()
            .any(|s| s.name == "beta" && !s.is_definition));
    }

    #[test]
    fn unsupported_language_returns_none() {
        assert!(CodeParser::new()
            .parse(Path::new("notes.txt"), "hello")
            .is_none());
    }
}
