#![allow(missing_docs)]

mod tui;

use anyhow::Result;
use clap::{Parser, Subcommand};
use colored::Colorize;
use dialoguer::Confirm;
use hippo_core::{
    byte_offset_to_line, lang_matches, ClaudeClient, Hippo, Memory, MemoryKind, OllamaClient,
    SearchQuery, SearchResults, Source, SymbolRecord, Tag, TagFilter, TagFilterMode,
};
use indicatif::{ProgressBar, ProgressStyle};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use tabled::{Table, Tabled};

const HIPPO_ART: &str = r#"
    .-"""-.
   /        \
  /_        _\
 // \      / \\
 |\__\    /__/|
  \    ||    /
   \        /
    \  __  /
     '.__.'
"#;

const HIPPO_TAGLINE: &str = "The Memory That Never Forgets";

#[derive(Parser)]
#[command(name = "hippo")]
#[command(author, version, about = "Hippo - The Memory That Never Forgets")]
#[command(after_help = "Examples:
  hippo chomp ~/Documents           Index a folder
  hippo sniff \"vacation\"            Search for files
  hippo sniff \"photos\" --semantic   AI-powered semantic search
  hippo sniff \"code\" -f json        Export results as JSON
  hippo think \"sunset photos\"       Natural language AI search
  hippo kin \"beach.jpg\"             Find similar files
  hippo chat \"What Rust files do I have?\"  Ask AI about your files
  hippo remember                    List recent files
  hippo twins                       Find duplicate files
  hippo brain                       AI auto-organize
")]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Chomp on some files - index a folder into Hippo's memory
    #[command(alias = "eat", alias = "index", alias = "add")]
    Chomp {
        /// Path to folder to index
        path: PathBuf,
    },

    /// Sniff around - search your memories
    #[command(alias = "search", alias = "find", alias = "s")]
    Sniff {
        /// Search query
        query: String,
        /// Filter by tags
        #[arg(short, long)]
        tags: Vec<String>,
        /// Limit results
        #[arg(short, long, default_value = "20")]
        limit: usize,
        /// Sort by: newest, oldest, name, size
        #[arg(short = 'o', long, default_value = "newest")]
        sort: String,
        /// Use semantic/AI search instead of text search
        #[arg(long)]
        semantic: bool,
        /// Output format: pretty, json, csv
        #[arg(short = 'f', long, default_value = "pretty")]
        format: String,
    },

    /// AI semantic search - find files by meaning
    #[command(alias = "semantic", alias = "ai-search")]
    Think {
        /// Natural language query
        query: String,
        /// Limit results
        #[arg(short, long, default_value = "10")]
        limit: usize,
    },

    /// Code-aware search over the indexed symbol store + full code bodies
    Code {
        #[command(subcommand)]
        command: CodeCommand,
    },

    /// Find similar files - discover related content
    #[command(alias = "similar", alias = "related")]
    Kin {
        /// File path or memory ID to find similar files for
        target: String,
        /// Number of similar files to show
        #[arg(short, long, default_value = "10")]
        limit: usize,
    },

    /// Chat with AI about your files
    #[command(alias = "ask", alias = "rag")]
    Chat {
        /// Your question about the files
        question: String,
        /// Show source files used for context
        #[arg(long)]
        show_sources: bool,
    },

    /// Remember things - list your memories
    #[command(alias = "list", alias = "ls")]
    Remember {
        /// Number of memories to show
        #[arg(short, long, default_value = "20")]
        limit: usize,
        /// Filter by type (image, video, audio, code, document)
        #[arg(short = 't', long)]
        kind: Option<String>,
    },

    /// Check your weight - show index statistics
    #[command(alias = "stats", alias = "info")]
    Weight,

    /// Gather the herd - list all sources (indexed folders)
    #[command(alias = "sources", alias = "folders")]
    Herd,

    /// Mark your territory - add tags to files
    #[command(alias = "tag")]
    Mark {
        /// File path or memory ID
        target: String,
        /// Tags to add
        tags: Vec<String>,
    },

    /// Find your twins - detect duplicate files
    #[command(alias = "duplicates", alias = "dupes")]
    Twins {
        /// Minimum file size to check (bytes)
        #[arg(short, long, default_value = "1024")]
        min_size: u64,
    },

    /// Use your brain - AI auto-organize and tag files
    #[command(alias = "ai", alias = "organize", alias = "auto")]
    Brain {
        /// Anthropic API key (or set ANTHROPIC_API_KEY env var)
        #[arg(short, long, env = "ANTHROPIC_API_KEY")]
        api_key: Option<String>,
        /// Only analyze, don't apply changes
        #[arg(long)]
        dry_run: bool,
    },

    /// Take a big splash - refresh/reindex all sources
    #[command(alias = "refresh", alias = "reindex")]
    Splash,

    /// Stomp it out - remove a source from the index
    #[command(alias = "remove", alias = "rm")]
    Stomp {
        /// Path to remove
        path: PathBuf,
        /// Also delete the memories (not the actual files)
        #[arg(long)]
        delete_memories: bool,
    },

    /// Open wide - reveal file in finder/explorer
    #[command(alias = "open", alias = "reveal")]
    Yawn {
        /// File path or search query
        target: String,
    },

    /// Wade in the water - watch for file changes
    #[command(alias = "watch")]
    Wade {
        /// Paths to watch (defaults to all sources)
        paths: Vec<PathBuf>,
    },

    /// Hippo's home - show config and data locations
    #[command(alias = "config", alias = "home")]
    Den,

    /// Start fresh - reset the entire index
    #[command(alias = "reset", alias = "clear")]
    Forget {
        /// Skip confirmation
        #[arg(long)]
        force: bool,
    },

    /// Launch the interactive TUI - browse and manage files visually
    #[command(alias = "ui", alias = "interactive")]
    Tui,
}

/// Subcommands of `hippo code`: plain verbs over the symbol index + code bodies.
#[derive(Subcommand)]
enum CodeCommand {
    /// Show where a symbol is DEFINED — grep-style `path:line  <kind> <name>`
    Def {
        /// Symbol name (exact match)
        symbol: String,
        /// Restrict to a language: rust|py|js|ts (aliases rs/python/javascript/typescript)
        #[arg(long)]
        lang: Option<String>,
        /// Emit JSON instead of grep-style lines
        #[arg(long)]
        json: bool,
    },

    /// Show CALL SITES of a symbol — `path:line  <tag>  <call line>` (calls, not the def)
    #[command(alias = "callers", alias = "uses")]
    Refs {
        /// Symbol name (exact match)
        symbol: String,
        /// Restrict to a language: rust|py|js|ts
        #[arg(long)]
        lang: Option<String>,
        /// Emit JSON instead of grep-style lines
        #[arg(long)]
        json: bool,
    },

    /// Full-body code search — ranked `path:line  <score>  <snippet>`
    Search {
        /// Search query (keywords, phrases, or a symbol name)
        query: String,
        /// Max number of results
        #[arg(short = 'k', long = "limit", default_value = "10")]
        k: usize,
        /// Context lines to show around the matched line (grep -C)
        #[arg(short = 'C', long = "context", default_value = "0")]
        context: usize,
        /// Ranking mode
        #[arg(long, value_enum, default_value = "hybrid")]
        mode: SearchMode,
        /// Emit JSON
        #[arg(long)]
        json: bool,
        /// Print only `path:line` per hit (for fzf / $EDITOR pipelines)
        #[arg(long = "files-with-lines")]
        files_with_lines: bool,
    },
}

/// Ranking backend for `hippo code search`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, clap::ValueEnum)]
enum SearchMode {
    /// FTS5/BM25 + semantic + RRF + code-aware reranker (recommended default).
    Hybrid,
    /// Pure FTS5/BM25 keyword search. Fully offline, no embeddings.
    Lexical,
    /// Pure vector search over chunk embeddings (best with Ollama running).
    Semantic,
}

#[derive(Tabled)]
struct MemoryRow {
    #[tabled(rename = "Name")]
    name: String,
    #[tabled(rename = "Type")]
    kind: String,
    #[tabled(rename = "Size")]
    size: String,
    #[tabled(rename = "Tags")]
    tags: String,
}

#[derive(Tabled)]
struct SourceRow {
    #[tabled(rename = "Path")]
    path: String,
    #[tabled(rename = "Files")]
    files: String,
}

fn format_bytes(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    if bytes >= GB {
        format!("{:.1} GB", bytes as f64 / GB as f64)
    } else if bytes >= MB {
        format!("{:.1} MB", bytes as f64 / MB as f64)
    } else if bytes >= KB {
        format!("{:.1} KB", bytes as f64 / KB as f64)
    } else {
        format!("{} B", bytes)
    }
}

fn print_hippo() {
    println!("{}", HIPPO_ART.bright_cyan());
    // Print colorful name
    let colors = [
        "H".bright_magenta().bold(),
        "I".bright_blue().bold(),
        "P".bright_cyan().bold(),
        "P".bright_green().bold(),
        "O".bright_yellow().bold(),
    ];
    print!("    ");
    for c in &colors {
        print!("{}", c);
    }
    println!(" 🦛");
    println!("    {}\n", HIPPO_TAGLINE.dimmed().italic());
}

fn print_header(text: &str) {
    println!("\n{} {}", "=>".bright_green(), text.bold());
}

fn print_success(text: &str) {
    println!("{} {}", "✓".bright_green(), text);
}

fn print_error(text: &str) {
    println!("{} {}", "✗".bright_red(), text);
}

fn print_info(text: &str) {
    println!("{} {}", "•".bright_blue(), text);
}

fn format_tags(tags: &[hippo_core::Tag]) -> String {
    if tags.is_empty() {
        return "—".dimmed().to_string();
    }
    tags.iter()
        .map(|t| match t.source {
            hippo_core::TagSource::User => t.name.bright_cyan().to_string(),
            hippo_core::TagSource::Ai => format!("{}{}", t.name.bright_magenta(), "✨".dimmed()),
            hippo_core::TagSource::Imported => t.name.bright_green().to_string(),
            hippo_core::TagSource::System => t.name.dimmed().to_string(),
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn get_kind_icon(kind: &hippo_core::MemoryKind) -> &'static str {
    match kind {
        hippo_core::MemoryKind::Image { .. } => "🖼️ ",
        hippo_core::MemoryKind::Video { .. } => "🎬",
        hippo_core::MemoryKind::Audio { .. } => "🎵",
        hippo_core::MemoryKind::Code { .. } => "💻",
        hippo_core::MemoryKind::Document { .. } => "📄",
        hippo_core::MemoryKind::Spreadsheet { .. } => "📊",
        hippo_core::MemoryKind::Presentation { .. } => "📽️ ",
        hippo_core::MemoryKind::Archive { .. } => "📦",
        hippo_core::MemoryKind::Database => "🗃️ ",
        hippo_core::MemoryKind::Folder => "📁",
        hippo_core::MemoryKind::Unknown => "📎",
    }
}

fn get_kind_string(kind: &hippo_core::MemoryKind) -> String {
    let icon = get_kind_icon(kind);
    match kind {
        hippo_core::MemoryKind::Image { .. } => format!("{} Image", icon),
        hippo_core::MemoryKind::Video { .. } => format!("{} Video", icon),
        hippo_core::MemoryKind::Audio { .. } => format!("{} Audio", icon),
        hippo_core::MemoryKind::Code { language, .. } => format!("{} {}", icon, language),
        hippo_core::MemoryKind::Document { .. } => format!("{} Document", icon),
        hippo_core::MemoryKind::Spreadsheet { .. } => format!("{} Spreadsheet", icon),
        hippo_core::MemoryKind::Presentation { .. } => format!("{} Presentation", icon),
        hippo_core::MemoryKind::Archive { .. } => format!("{} Archive", icon),
        hippo_core::MemoryKind::Database => format!("{} Database", icon),
        hippo_core::MemoryKind::Folder => format!("{} Folder", icon),
        hippo_core::MemoryKind::Unknown => format!("{} File", icon),
    }
}

fn format_bytes_colored(bytes: u64) -> String {
    const KB: u64 = 1024;
    const MB: u64 = KB * 1024;
    const GB: u64 = MB * 1024;

    let formatted = format_bytes(bytes);

    // Color based on size: small=green, medium=yellow, large=red
    if bytes >= GB {
        formatted.bright_red().to_string()
    } else if bytes >= 100 * MB {
        formatted.bright_yellow().to_string()
    } else if bytes >= 10 * MB {
        formatted.yellow().to_string()
    } else {
        formatted.bright_green().to_string()
    }
}

fn print_memory_card(mem: &hippo_core::Memory, index: Option<usize>) {
    let name = mem.metadata.title.clone().unwrap_or_else(|| {
        mem.path
            .file_name()
            .map(|n| n.to_string_lossy().to_string())
            .unwrap_or_else(|| "Unknown".to_string())
    });

    let prefix = match index {
        Some(i) => format!("{}", format!("[{}]", i + 1).dimmed()),
        None => "  ".to_string(),
    };

    // First line: icon + name + size
    println!(
        "{} {} {} {}",
        prefix,
        get_kind_icon(&mem.kind),
        name.bright_white().bold(),
        format!("({})", format_bytes_colored(mem.metadata.file_size)).dimmed()
    );

    // Second line: path (truncated if too long)
    let path_str = mem.path.display().to_string();
    let display_path = if path_str.len() > 60 {
        format!("...{}", &path_str[path_str.len() - 57..])
    } else {
        path_str
    };
    println!("{}   {}", prefix, display_path.dimmed());

    // Third line: tags (if any)
    if !mem.tags.is_empty() {
        println!("{}   {}", prefix, format_tags(&mem.tags));
    }
    println!();
}

#[tokio::main]
async fn main() -> Result<()> {
    let cli = Cli::parse();

    // Initialize Hippo
    let hippo = Hippo::new().await?;

    match cli.command {
        Commands::Chomp { path } => {
            print_header(&format!("Chomping on {}", path.display()));

            if !path.exists() {
                print_error(&format!("Path does not exist: {}", path.display()));
                return Ok(());
            }

            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.green} {msg}")
                    .unwrap(),
            );
            pb.set_message("Indexing files...");
            pb.enable_steady_tick(std::time::Duration::from_millis(100));

            let source = Source::Local {
                root_path: path.clone(),
            };

            // Block until indexing completes so `sniff`/`search` immediately
            // returns results (the GUI keeps using the background queue).
            let started = std::time::Instant::now();
            let summary = hippo.index_path_blocking(source).await?;
            let elapsed = started.elapsed().as_secs_f64();

            pb.finish_and_clear();
            println!(
                "indexed {} files, {} symbols, {} chunks in {:.1}s (offline)",
                summary.files, summary.symbols, summary.chunks, elapsed
            );
        }

        Commands::Sniff {
            query,
            tags,
            limit,
            sort,
            semantic,
            format,
        } => {
            let search_mode = if semantic {
                "🧠 semantic"
            } else {
                "🔍 text"
            };
            print_header(&format!(
                "Sniffing ({}) for \"{}\"",
                search_mode,
                query.bright_yellow()
            ));

            let results = if semantic {
                // Use semantic search
                hippo.semantic_search(&query, limit).await?
            } else {
                // Use text search with sort
                let sort_order = match sort.to_lowercase().as_str() {
                    "oldest" => hippo_core::SortOrder::DateOldest,
                    "name" | "name-asc" => hippo_core::SortOrder::NameAsc,
                    "name-desc" => hippo_core::SortOrder::NameDesc,
                    "size" | "size-desc" => hippo_core::SortOrder::SizeDesc,
                    "size-asc" => hippo_core::SortOrder::SizeAsc,
                    _ => hippo_core::SortOrder::DateNewest,
                };

                let search_query = SearchQuery {
                    text: Some(query.clone()),
                    tags: tags
                        .into_iter()
                        .map(|t| TagFilter {
                            tag: t,
                            mode: TagFilterMode::Include,
                        })
                        .collect(),
                    limit,
                    sort: sort_order,
                    ..Default::default()
                };
                hippo.search_advanced(search_query).await?
            };

            if results.memories.is_empty() {
                print_info("No memories found. Try a different search?");
            } else {
                // Handle different output formats
                match format.to_lowercase().as_str() {
                    "json" => {
                        // JSON output for piping/scripting
                        let json_results: Vec<serde_json::Value> = results
                            .memories
                            .iter()
                            .map(|r| {
                                serde_json::json!({
                                    "id": r.memory.id.to_string(),
                                    "path": r.memory.path.display().to_string(),
                                    "name": r.memory.metadata.title.clone().unwrap_or_else(||
                                        r.memory.path.file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_default()
                                    ),
                                    "kind": format!("{:?}", r.memory.kind),
                                    "size": r.memory.metadata.file_size,
                                    "tags": r.memory.tags.iter().map(|t| &t.name).collect::<Vec<_>>(),
                                    "score": r.score,
                                })
                            })
                            .collect();
                        println!(
                            "{}",
                            serde_json::to_string_pretty(&json_results).unwrap_or_default()
                        );
                    }
                    "csv" => {
                        // CSV output
                        println!("path,name,kind,size,tags,score");
                        for r in &results.memories {
                            let name = r.memory.metadata.title.clone().unwrap_or_else(|| {
                                r.memory
                                    .path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default()
                            });
                            let tags = r
                                .memory
                                .tags
                                .iter()
                                .map(|t| t.name.as_str())
                                .collect::<Vec<_>>()
                                .join(";");
                            println!(
                                "\"{}\",\"{}\",\"{:?}\",{},\"{}\",{:.2}",
                                r.memory.path.display(),
                                name,
                                r.memory.kind,
                                r.memory.metadata.file_size,
                                tags,
                                r.score
                            );
                        }
                    }
                    _ => {
                        // Pretty output (default)
                        println!(
                            "\n🔍 {} {}:\n",
                            results.memories.len().to_string().bright_green().bold(),
                            "memories found".bright_green()
                        );

                        // Use card view for better colors (<=10 results) or table for many
                        if results.memories.len() <= 10 {
                            for (i, r) in results.memories.iter().enumerate() {
                                print_memory_card(&r.memory, Some(i));
                            }
                        } else {
                            let rows: Vec<MemoryRow> = results
                                .memories
                                .iter()
                                .map(|r| {
                                    let mem = &r.memory;
                                    let name = mem.metadata.title.clone().unwrap_or_else(|| {
                                        mem.path
                                            .file_name()
                                            .map(|n| n.to_string_lossy().to_string())
                                            .unwrap_or_default()
                                    });
                                    let kind = get_kind_string(&mem.kind);
                                    let size = format_bytes(mem.metadata.file_size);
                                    let tags = mem
                                        .tags
                                        .iter()
                                        .map(|t| t.name.clone())
                                        .collect::<Vec<_>>()
                                        .join(", ");

                                    MemoryRow {
                                        name,
                                        kind,
                                        size,
                                        tags,
                                    }
                                })
                                .collect();

                            let table = Table::new(rows).to_string();
                            println!("{}", table);
                        }
                    }
                }
            }
        }

        Commands::Remember { limit, kind: _ } => {
            print_header("Remembering...");

            let search_query = SearchQuery {
                limit,
                ..Default::default()
            };

            let results = hippo.search_advanced(search_query).await?;

            if results.memories.is_empty() {
                print_info("No memories yet. Try 'hippo chomp <folder>' to add some!");
            } else {
                println!(
                    "\n📚 {} {}:\n",
                    results.memories.len().to_string().bright_green().bold(),
                    "memories".bright_green()
                );

                // Use card view for better colors (<=10 results) or table for many
                if results.memories.len() <= 10 {
                    for (i, r) in results.memories.iter().enumerate() {
                        print_memory_card(&r.memory, Some(i));
                    }
                } else {
                    let rows: Vec<MemoryRow> = results
                        .memories
                        .iter()
                        .map(|r| {
                            let mem = &r.memory;
                            let name = mem.metadata.title.clone().unwrap_or_else(|| {
                                mem.path
                                    .file_name()
                                    .map(|n| n.to_string_lossy().to_string())
                                    .unwrap_or_default()
                            });
                            let kind = get_kind_string(&mem.kind);
                            let size = format_bytes(mem.metadata.file_size);
                            let tags = mem
                                .tags
                                .iter()
                                .map(|t| t.name.clone())
                                .collect::<Vec<_>>()
                                .join(", ");

                            MemoryRow {
                                name,
                                kind,
                                size,
                                tags,
                            }
                        })
                        .collect();

                    let table = Table::new(rows).to_string();
                    println!("{}", table);
                }
            }
        }

        Commands::Weight => {
            print_hippo();
            print_header("Checking Hippo's weight...");

            let stats = hippo.stats().await?;
            let sources = hippo.list_sources().await?;

            println!("\n{}", "Index Statistics".bold().underline());
            println!(
                "  {} {}",
                "Total Memories:".bright_blue(),
                stats.total_memories.to_string().bright_yellow()
            );
            println!(
                "  {} {}",
                "Total Sources:".bright_blue(),
                sources.len().to_string().bright_yellow()
            );
        }

        Commands::Think { query, limit } => {
            print_header(&format!(
                "🧠 Thinking about \"{}\"...",
                query.bright_yellow()
            ));

            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.magenta} {msg}")
                    .unwrap(),
            );
            pb.set_message("Searching semantically with AI embeddings...");
            pb.enable_steady_tick(std::time::Duration::from_millis(100));

            match hippo.semantic_search(&query, limit).await {
                Ok(results) => {
                    pb.finish_and_clear();

                    if results.memories.is_empty() {
                        print_info("No semantically similar files found.");
                        println!("\n{}", "Tip: Semantic search works best when files have been indexed with embeddings. Make sure Ollama is running.".dimmed());
                    } else {
                        println!(
                            "\n🧠 {} {}:\n",
                            results.memories.len().to_string().bright_magenta().bold(),
                            "semantically relevant files".bright_magenta()
                        );

                        for (i, r) in results.memories.iter().enumerate() {
                            let score_pct = (r.score * 100.0) as u32;
                            let score_color = if score_pct >= 80 {
                                format!("{}%", score_pct).bright_green()
                            } else if score_pct >= 50 {
                                format!("{}%", score_pct).bright_yellow()
                            } else {
                                format!("{}%", score_pct).bright_red()
                            };

                            println!(
                                "{} {} {}",
                                format!("[{}]", i + 1).dimmed(),
                                score_color,
                                "relevance".dimmed()
                            );
                            print_memory_card(&r.memory, None);
                        }
                    }
                }
                Err(e) => {
                    pb.finish_and_clear();
                    print_error(&format!("Semantic search failed: {}", e));
                    println!(
                        "\n{}",
                        "Tip: Make sure Ollama is running with 'ollama serve'".dimmed()
                    );
                }
            }
        }

        Commands::Kin { target, limit } => {
            print_header(&format!(
                "🔗 Finding files similar to \"{}\"...",
                target.bright_cyan()
            ));

            // First, find the target file
            let results = hippo.search(&target).await?;

            if let Some(result) = results.memories.first() {
                let memory = &result.memory;
                println!(
                    "\n  {} {}\n",
                    "Reference file:".dimmed(),
                    memory
                        .path
                        .file_name()
                        .map(|n| n.to_string_lossy().to_string())
                        .unwrap_or_default()
                        .bright_cyan()
                );

                let pb = ProgressBar::new_spinner();
                pb.set_style(
                    ProgressStyle::default_spinner()
                        .template("{spinner:.cyan} {msg}")
                        .unwrap(),
                );
                pb.set_message("Finding similar files via embeddings...");
                pb.enable_steady_tick(std::time::Duration::from_millis(100));

                match hippo.find_similar(memory.id, limit).await {
                    Ok(similar_ids) => {
                        pb.finish_and_clear();

                        if similar_ids.is_empty() {
                            print_info("No similar files found.");
                        } else {
                            println!(
                                "🔗 {} {}:\n",
                                similar_ids.len().to_string().bright_cyan().bold(),
                                "similar files".bright_cyan()
                            );

                            // Fetch the actual memories for the similar IDs
                            for (i, (mem_id, score)) in similar_ids.iter().enumerate() {
                                if let Ok(Some(mem)) = hippo.get_memory(*mem_id).await {
                                    let score_pct = (score * 100.0) as u32;
                                    let score_color = if score_pct >= 80 {
                                        format!("{}%", score_pct).bright_green()
                                    } else if score_pct >= 50 {
                                        format!("{}%", score_pct).bright_yellow()
                                    } else {
                                        format!("{}%", score_pct).bright_red()
                                    };
                                    println!(
                                        "{} {} {}",
                                        format!("[{}]", i + 1).dimmed(),
                                        score_color,
                                        "similarity".dimmed()
                                    );
                                    print_memory_card(&mem, None);
                                }
                            }
                        }
                    }
                    Err(e) => {
                        pb.finish_and_clear();
                        print_error(&format!("Failed to find similar files: {}", e));
                    }
                }
            } else {
                print_error(&format!("No file found matching: {}", target));
            }
        }

        Commands::Chat {
            question,
            show_sources,
        } => {
            print_header(&format!("💬 Asking: \"{}\"", question.bright_yellow()));

            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.blue} {msg}")
                    .unwrap(),
            );
            pb.set_message("Gathering context and thinking...");
            pb.enable_steady_tick(std::time::Duration::from_millis(100));

            // Get relevant context via semantic search
            let context_results = hippo.semantic_search(&question, 10).await;
            let context_files: Vec<String> = match &context_results {
                Ok(results) => results
                    .memories
                    .iter()
                    .map(|r| {
                        r.memory
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()
                    })
                    .collect(),
                Err(_) => vec![],
            };

            // Use Ollama for RAG
            let ollama = hippo_core::OllamaClient::new();

            if !ollama.is_available().await {
                pb.finish_and_clear();
                print_error("Ollama is not available.");
                println!("\n{}", "Tip: Start Ollama with 'ollama serve'".dimmed());
                return Ok(());
            }

            // Build context from search results
            let mut context = String::new();
            if let Ok(results) = context_results {
                for r in results.memories.iter().take(5) {
                    let mem = &r.memory;
                    context.push_str(&format!(
                        "\n---\nFile: {}\nPath: {}\nTags: {}\n",
                        mem.metadata.title.clone().unwrap_or_else(|| mem
                            .path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_default()),
                        mem.path.display(),
                        mem.tags
                            .iter()
                            .map(|t| t.name.as_str())
                            .collect::<Vec<_>>()
                            .join(", ")
                    ));
                    if let Some(preview) = &mem.metadata.text_preview {
                        context.push_str(&format!(
                            "Content preview: {}\n",
                            preview.chars().take(500).collect::<String>()
                        ));
                    }
                }
            }

            let prompt = format!(
                "Based on the following files from the user's collection:\n{}\n\nAnswer this question: {}",
                context,
                question
            );

            pb.set_message("AI is thinking...");

            match ollama.generate(&prompt, Some("You are Hippo, a helpful AI assistant for organizing and finding files. Be concise but helpful.")).await {
                Ok(response) => {
                    pb.finish_and_clear();

                    println!("\n{}", "🦛 Hippo says:".bright_magenta().bold());
                    println!("{}\n", response.bright_white());

                    if show_sources && !context_files.is_empty() {
                        println!("{}", "📚 Sources used:".dimmed());
                        for file in context_files.iter().take(5) {
                            println!("  • {}", file.bright_cyan());
                        }
                        println!();
                    }
                }
                Err(e) => {
                    pb.finish_and_clear();
                    print_error(&format!("AI response failed: {}", e));
                }
            }
        }

        Commands::Herd => {
            print_header("Gathering the herd...");

            let sources = hippo.list_sources().await?;

            if sources.is_empty() {
                print_info("No sources yet. Try 'hippo chomp <folder>' to add one!");
            } else {
                println!("\n{} sources:\n", sources.len());

                let rows: Vec<SourceRow> = sources
                    .iter()
                    .map(|s| {
                        let Source::Local { root_path } = &s.source;
                        let path = root_path.to_string_lossy().to_string();
                        SourceRow {
                            path,
                            files: "-".to_string(),
                        }
                    })
                    .collect();

                let table = Table::new(rows).to_string();
                println!("{}", table);
            }
        }

        Commands::Mark { target, tags } => {
            print_header(&format!("Marking {} with tags", target.bright_cyan()));

            if tags.is_empty() {
                print_error("No tags provided. Usage: hippo mark <file> <tag1> <tag2> ...");
                return Ok(());
            }

            // Search for the file
            let results = hippo.search(&target).await?;

            if let Some(result) = results.memories.first() {
                for tag_name in &tags {
                    // Use Tag::user() which handles hierarchical tags automatically
                    let tag = Tag::user(tag_name);
                    hippo.add_tag(result.memory.id, tag).await?;
                    print_success(&format!("Added tag: {}", tag_name.bright_yellow()));
                }
            } else {
                print_error(&format!("No file found matching: {}", target));
            }
        }

        Commands::Twins { min_size } => {
            print_header("Looking for twins (duplicates)...");

            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.green} {msg}")
                    .unwrap(),
            );
            pb.set_message("Scanning and hashing files...");
            pb.enable_steady_tick(std::time::Duration::from_millis(100));

            // Use real hash-based duplicate detection
            let (duplicate_groups, summary) = hippo.find_duplicates(min_size).await?;

            pb.finish_and_clear();

            if duplicate_groups.is_empty() {
                print_success("No duplicate files found!");
                println!("\n  {} files scanned", summary.files_scanned);
            } else {
                // Print summary
                println!(
                    "\n{} {} duplicate groups ({} duplicate files):\n",
                    "Found".bright_yellow(),
                    summary.duplicate_groups,
                    summary.total_duplicates
                );

                println!(
                    "  {} {} wasted by duplicates\n",
                    "💾".bright_red(),
                    format_bytes(summary.wasted_bytes).bright_red()
                );

                // Print each group
                for (i, group) in duplicate_groups.iter().take(20).enumerate() {
                    println!(
                        "{} {} files × {} = {} wasted",
                        format!("Group {}:", i + 1).bright_cyan(),
                        group.memory_ids.len(),
                        format_bytes(group.size),
                        format_bytes(group.wasted_bytes()).bright_yellow()
                    );

                    // Show hash (truncated)
                    println!("  {} {}", "Hash:".dimmed(), &group.hash[..16]);

                    // List files
                    for path in &group.paths {
                        let name = path
                            .file_name()
                            .map(|n| n.to_string_lossy().to_string())
                            .unwrap_or_else(|| path.display().to_string());
                        println!("  - {}", name.bright_white());
                        println!("    {}", path.display().to_string().dimmed());
                    }
                    println!();
                }

                // Show summary if there are more groups
                if duplicate_groups.len() > 20 {
                    println!(
                        "  {} {} more groups not shown",
                        "...".dimmed(),
                        duplicate_groups.len() - 20
                    );
                }

                // Cleanup suggestion
                println!("\n{}", "Tip: Review duplicates carefully before deleting. Keep the file in the best location.".dimmed());
            }
        }

        Commands::Brain { api_key, dry_run } => {
            print_header("Activating Hippo's brain...");

            let api_key = api_key.or_else(|| std::env::var("ANTHROPIC_API_KEY").ok());

            if api_key.is_none() {
                print_error("No API key provided!");
                println!(
                    "  Set {} or use {}",
                    "ANTHROPIC_API_KEY".bright_yellow(),
                    "--api-key".bright_cyan()
                );
                return Ok(());
            }

            let api_key = api_key.unwrap();

            if dry_run {
                print_info("Dry run mode - no changes will be applied");
            }

            // Create Claude client
            let claude = ClaudeClient::new(api_key);

            let pb = ProgressBar::new_spinner();
            pb.set_style(
                ProgressStyle::default_spinner()
                    .template("{spinner:.green} {msg}")
                    .unwrap(),
            );
            pb.set_message("Finding files to analyze...");
            pb.enable_steady_tick(std::time::Duration::from_millis(100));

            // Get files with few or no tags
            let results = hippo
                .search_advanced(SearchQuery {
                    limit: 100,
                    ..Default::default()
                })
                .await?;

            let untagged: Vec<_> = results
                .memories
                .iter()
                .filter(|r| r.memory.tags.len() < 3) // Files with less than 3 tags
                .collect();

            pb.finish_and_clear();

            if untagged.is_empty() {
                print_success("All files are well-tagged!");
                return Ok(());
            }

            println!(
                "\n{} {} files could use better tagging\n",
                "Found".bright_yellow(),
                untagged.len()
            );

            // Analyze files with Claude
            let analyze_count = std::cmp::min(10, untagged.len());
            println!("Analyzing {} files with Claude AI...\n", analyze_count);

            let mut total_tags_added = 0;

            for (i, r) in untagged.iter().take(analyze_count).enumerate() {
                let mem = &r.memory;
                let name = mem
                    .path
                    .file_name()
                    .map(|n| n.to_string_lossy().to_string())
                    .unwrap_or_default();

                print!(
                    "{} Analyzing {}... ",
                    format!("[{}/{}]", i + 1, analyze_count).dimmed(),
                    name.bright_cyan()
                );

                match claude.analyze_file(mem).await {
                    Ok(analysis) => {
                        if analysis.tags.is_empty() {
                            println!("{}", "no suggestions".dimmed());
                            continue;
                        }

                        let tag_names: Vec<String> = analysis
                            .tags
                            .iter()
                            .map(|t| format!("{} ({}%)", t.name, t.confidence))
                            .collect();

                        println!("{}", tag_names.join(", ").bright_yellow());

                        // Show description if available
                        if let Some(desc) = &analysis.description {
                            println!("    {}", desc.dimmed());
                        }

                        if !dry_run {
                            for tag_suggestion in &analysis.tags {
                                if tag_suggestion.confidence >= 60 {
                                    let tag = tag_suggestion.to_tag();
                                    if hippo.add_tag(mem.id, tag).await.is_ok() {
                                        total_tags_added += 1;
                                    }
                                }
                            }
                        }
                    }
                    Err(e) => {
                        println!("{} {}", "error:".bright_red(), e);
                    }
                }

                // Small delay between API calls
                tokio::time::sleep(tokio::time::Duration::from_millis(300)).await;
            }

            println!();
            if dry_run {
                print_info("Dry run complete - no changes were made");
            } else {
                print_success(&format!("Added {} tags to files!", total_tags_added));
            }
        }

        Commands::Splash => {
            print_header("Making a big splash - reindexing all sources...");

            let sources = hippo.list_sources().await?;

            if sources.is_empty() {
                print_info("No sources to refresh. Add one with 'hippo chomp <folder>'");
                return Ok(());
            }

            for source in &sources {
                let Source::Local { root_path } = &source.source;
                let pb = ProgressBar::new_spinner();
                pb.set_style(
                    ProgressStyle::default_spinner()
                        .template("{spinner:.green} {msg}")
                        .unwrap(),
                );
                pb.set_message(format!("Reindexing {}...", root_path.display()));
                pb.enable_steady_tick(std::time::Duration::from_millis(100));

                hippo.sync_source(&source.source).await?;

                pb.finish_with_message(format!("Done: {}", root_path.display()));
            }

            print_success("All sources refreshed!");
        }

        Commands::Stomp {
            path,
            delete_memories,
        } => {
            print_header(&format!("Stomping out {}", path.display()));

            if Confirm::new()
                .with_prompt("Are you sure you want to remove this source?")
                .default(false)
                .interact()?
            {
                let source = Source::Local { root_path: path };
                hippo.remove_source(&source, delete_memories).await?;
                print_success("Source removed!");
            } else {
                print_info("Cancelled");
            }
        }

        Commands::Yawn { target } => {
            // Search for the file
            let results = hippo.search(&target).await?;

            if let Some(result) = results.memories.first() {
                let path = &result.memory.path;
                print_info(&format!("Opening {}...", path.display()));

                #[cfg(target_os = "macos")]
                {
                    std::process::Command::new("open")
                        .arg("-R")
                        .arg(path)
                        .spawn()?;
                }

                #[cfg(target_os = "linux")]
                {
                    std::process::Command::new("xdg-open")
                        .arg(path.parent().unwrap_or(path))
                        .spawn()?;
                }

                #[cfg(target_os = "windows")]
                {
                    std::process::Command::new("explorer")
                        .arg("/select,")
                        .arg(path)
                        .spawn()?;
                }
            } else {
                print_error(&format!("No file found matching: {}", target));
            }
        }

        Commands::Wade { paths } => {
            print_header("Wading in the water - watching for changes...");

            let sources = hippo.list_sources().await?;
            let watch_paths: Vec<PathBuf> = if paths.is_empty() {
                sources
                    .iter()
                    .map(|s| {
                        let Source::Local { root_path } = &s.source;
                        root_path.clone()
                    })
                    .collect()
            } else {
                paths
            };

            if watch_paths.is_empty() {
                print_error("No paths to watch. Add a source first with 'hippo chomp <folder>'");
                return Ok(());
            }

            // Start watching each path
            let mut watched_count = 0;
            for path in &watch_paths {
                let source = Source::Local {
                    root_path: path.clone(),
                };
                match hippo.watch_source(&source).await {
                    Ok(_) => {
                        watched_count += 1;
                        println!(
                            "  {} {}",
                            "✓".bright_green(),
                            path.display().to_string().bright_cyan()
                        );
                    }
                    Err(e) => {
                        println!("  {} {} - {}", "✗".bright_red(), path.display(), e);
                    }
                }
            }

            if watched_count == 0 {
                print_error("Failed to watch any paths");
                return Ok(());
            }

            println!(
                "\n{}",
                format!("Watching {} path(s) for changes...", watched_count).bright_green()
            );
            println!("{}", "Press Ctrl+C to stop".dimmed());
            println!();

            // Set up Ctrl+C handler
            let running = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
            let r = running.clone();
            ctrlc::set_handler(move || {
                r.store(false, std::sync::atomic::Ordering::SeqCst);
            })
            .expect("Error setting Ctrl-C handler");

            // Keep running and show status
            let mut last_count = hippo.stats().await?.total_memories;
            while running.load(std::sync::atomic::Ordering::SeqCst) {
                tokio::time::sleep(tokio::time::Duration::from_secs(2)).await;

                // Check if anything changed
                let current_count = hippo.stats().await?.total_memories;
                if current_count != last_count {
                    let diff = current_count as i64 - last_count as i64;
                    if diff > 0 {
                        println!("  {} {} new file(s) indexed", "→".bright_blue(), diff);
                    } else {
                        println!("  {} {} file(s) removed", "→".bright_yellow(), -diff);
                    }
                    last_count = current_count;
                }
            }

            // Cleanup
            println!("\n{}", "Stopping watchers...".dimmed());
            hippo.unwatch_all().await?;
            print_success("Stopped watching");
        }

        Commands::Den => {
            print_hippo();
            print_header("Hippo's Den");

            let dirs = directories::ProjectDirs::from("", "", "Hippo")
                .expect("Failed to get project dirs");

            println!("\n{}", "Locations:".bold());
            println!("  {} {}", "Data:".bright_blue(), dirs.data_dir().display());
            println!(
                "  {} {}",
                "Config:".bright_blue(),
                dirs.config_dir().display()
            );
            println!(
                "  {} {}",
                "Cache:".bright_blue(),
                dirs.cache_dir().display()
            );

            println!("\n{}", "Database:".bold());
            println!("  {}", dirs.data_dir().join("hippo.db").display());
        }

        Commands::Forget { force } => {
            print_header("Forgetting everything...");

            let confirm = force
                || Confirm::new()
                    .with_prompt("This will delete ALL indexed data. Are you sure?")
                    .default(false)
                    .interact()?;

            if confirm {
                hippo.clear_all().await?;
                print_success("Index reset. Hippo's memory is now clean.");
            } else {
                print_info("Cancelled");
            }
        }
        Commands::Code { command } => {
            run_code(&hippo, command).await?;
        }
        Commands::Tui => {
            tui::run(&hippo).await?;
        }
    }

    Ok(())
}

// ============================================================================
// `hippo code` — code-aware CLI over the symbol index + full-body FTS.
//
// Output grammar (all verbs lead with `path:line` as the first column so output
// pipes straight into fzf / `$EDITOR +line file`):
//   code def    →  path:line  <kind> <name>
//   code refs   →  path:line  <tag>  <call line text>     (tag: call | test)
//   code search →  path:line  <score>  <matched line>     (+ grep-style -C ctx)
// ============================================================================

async fn run_code(hippo: &Hippo, command: CodeCommand) -> Result<()> {
    match command {
        CodeCommand::Def { symbol, lang, json } => {
            code_def(hippo, &symbol, lang.as_deref(), json).await
        }
        CodeCommand::Refs { symbol, lang, json } => {
            code_refs(hippo, &symbol, lang.as_deref(), json).await
        }
        CodeCommand::Search {
            query,
            k,
            context,
            mode,
            json,
            files_with_lines,
        } => code_search(hippo, &query, k, context, mode, json, files_with_lines).await,
    }
}

/// `hippo code def <symbol>` — where a symbol is DEFINED.
async fn code_def(hippo: &Hippo, symbol: &str, lang: Option<&str>, json: bool) -> Result<()> {
    let mut records = hippo.find_definitions(symbol, None).await?;
    // The storage lookup is exact-name and language-exact; we filter CLI-side on
    // the CANONICAL language so `--lang js` also matches `.jsx` (javascript-react)
    // and `--lang ts` matches `.tsx`. Records already arrive ordered by path/line.
    if let Some(l) = lang {
        records.retain(|r| lang_matches(&r.language, l));
    }

    if json {
        let arr: Vec<_> = records.iter().map(symbol_json).collect();
        println!("{}", serde_json::to_string_pretty(&arr).unwrap_or_default());
        return Ok(());
    }

    if records.is_empty() {
        print_info(&format!("No definitions found for '{}'", symbol));
        return Ok(());
    }
    for r in &records {
        println!(
            "{}  {} {}",
            loc(&r.path, r.line_start),
            r.kind.dimmed(),
            r.name.bright_white()
        );
    }
    Ok(())
}

/// `hippo code refs <symbol>` — call sites (not the definition).
async fn code_refs(hippo: &Hippo, symbol: &str, lang: Option<&str>, json: bool) -> Result<()> {
    let mut records = hippo.find_calls(symbol, None).await?;
    if let Some(l) = lang {
        records.retain(|r| lang_matches(&r.language, l));
    }

    let mut cache = FileCache::default();

    if json {
        let arr: Vec<_> = records
            .iter()
            .map(|r| {
                let text = cache.line(&r.path, r.line_start).unwrap_or_default();
                serde_json::json!({
                    "path": r.path.display().to_string(),
                    "line": r.line_start,
                    "name": r.name,
                    "language": r.language,
                    "tag": ref_tag(&r.path),
                    "text": text.trim(),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&arr).unwrap_or_default());
        return Ok(());
    }

    if records.is_empty() {
        print_info(&format!("No call sites found for '{}'", symbol));
        return Ok(());
    }
    for r in &records {
        let text = cache.line(&r.path, r.line_start).unwrap_or_default();
        let tag = ref_tag(&r.path);
        let tag_c = if tag == "test" {
            tag.bright_yellow()
        } else {
            tag.bright_blue()
        };
        println!("{}  {}  {}", loc(&r.path, r.line_start), tag_c, text.trim());
    }
    Ok(())
}

/// `hippo code search <query>` — full-body code search, ranked.
async fn code_search(
    hippo: &Hippo,
    query: &str,
    k: usize,
    context: usize,
    mode: SearchMode,
    json: bool,
    files_with_lines: bool,
) -> Result<()> {
    // The semantic leg is an optional Ollama boost: warn (don't fail) when it is
    // unavailable so results are understood as keyword-dominant.
    if matches!(mode, SearchMode::Hybrid | SearchMode::Semantic) {
        maybe_notice_ollama(mode).await;
    }

    let results: SearchResults = match mode {
        SearchMode::Lexical => hippo.lexical_search(query, k).await?,
        SearchMode::Semantic => hippo.semantic_search(query, k).await?,
        // Code-aware reranking (symbol/language signals) is scoped to this path.
        SearchMode::Hybrid => hippo.code_hybrid_search(query, k).await?,
    };
    let hits = &results.memories;

    let terms = query_terms(query);
    let mut cache = FileCache::default();

    if json {
        let arr: Vec<_> = hits
            .iter()
            .map(|r| {
                // `line` is null when there is no literal location (a pure
                // semantic/vector hit with no matched term in the body).
                let (line, snippet) = locate_in_memory(&r.memory, query, &terms, &mut cache);
                serde_json::json!({
                    "path": r.memory.path.display().to_string(),
                    "line": line,
                    "score": r.score,
                    "snippet": snippet,
                    "name": r.memory.path.file_name()
                        .map(|f| f.to_string_lossy().to_string()).unwrap_or_default(),
                    "language": code_language(&r.memory),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&arr).unwrap_or_default());
        return Ok(());
    }

    if hits.is_empty() {
        print_info("No code matches found.");
        return Ok(());
    }

    for r in hits {
        let (line, snippet) = locate_in_memory(&r.memory, query, &terms, &mut cache);
        // Omit `:line` when there is no literal match (vector-only hit), so an
        // `$EDITOR +line` / fzf pipeline never jumps to a bogus line 1.
        let location = match line {
            Some(l) => loc(&r.memory.path, l),
            None => r.memory.path.display().to_string(),
        };
        if files_with_lines {
            println!("{}", location);
            continue;
        }
        let score = format!("{:.3}", r.score);
        if context == 0 {
            if snippet.is_empty() {
                println!("{}  {}", location, score.dimmed());
            } else {
                println!("{}  {}  {}", location, score.dimmed(), snippet);
            }
        } else {
            println!("{}  {}", location, score.dimmed());
            if let Some(l) = line {
                print_context(&mut cache, &r.memory.path, l, context);
            }
        }
    }
    Ok(())
}

// --------------------------------------------------------------- code helpers

/// `path:line`, uncolored so it stays a clean first column for pipelines.
fn loc(path: &Path, line: u32) -> String {
    format!("{}:{}", path.display(), line)
}

fn symbol_json(r: &SymbolRecord) -> serde_json::Value {
    serde_json::json!({
        "path": r.path.display().to_string(),
        "line": r.line_start,
        "end_line": r.line_end,
        "kind": r.kind,
        "name": r.name,
        "language": r.language,
    })
}

fn code_language(mem: &Memory) -> Option<String> {
    match &mem.kind {
        MemoryKind::Code { language, .. } => Some(language.clone()),
        _ => None,
    }
}

/// Best-effort "is this a test file" tag for a call site, from the path alone.
fn ref_tag(path: &Path) -> &'static str {
    let in_test_dir = path.components().any(|c| {
        let s = c.as_os_str().to_string_lossy().to_ascii_lowercase();
        matches!(s.as_str(), "test" | "tests" | "__tests__" | "spec")
    });
    let test_filename = path
        .file_name()
        .map(|f| {
            let f = f.to_string_lossy().to_ascii_lowercase();
            f.starts_with("test_")
                || f.contains("_test.")
                || f.contains(".test.")
                || f.contains(".spec.")
        })
        .unwrap_or(false);
    if in_test_dir || test_filename {
        "test"
    } else {
        "call"
    }
}

/// Plain terms for body scanning: drop FTS operators, strip surrounding
/// punctuation/quotes, lowercase, keep tokens of length >= 2.
fn query_terms(query: &str) -> Vec<String> {
    query
        .split_whitespace()
        .filter(|w| !matches!(*w, "AND" | "OR" | "NOT"))
        .map(|w| {
            w.trim_matches(|c: char| !c.is_alphanumeric() && c != '_')
                .to_ascii_lowercase()
        })
        .filter(|w| w.len() >= 2)
        .collect()
}

/// Resolve a result to `(line, snippet)`:
///   1. if the file DEFINES a symbol whose name equals the query, jump to the
///      declaration line (symbol line numbers come straight from the AST);
///   2. else scan the body for the earliest query-term byte offset and convert
///      it to a line via [`byte_offset_to_line`] (the same conversion the
///      chunk `char_start` offsets use);
///   3. else `None` — there is NO literal location (e.g. a pure semantic/vector
///      hit). The caller prints just the path rather than a bogus `:1`.
fn locate_in_memory(
    mem: &Memory,
    query: &str,
    terms: &[String],
    cache: &mut FileCache,
) -> (Option<u32>, String) {
    if let Some(code) = &mem.metadata.code_info {
        let q = query.trim().to_ascii_lowercase();
        if let Some(sym) = code
            .symbols
            .iter()
            .find(|s| s.is_definition && s.name.to_ascii_lowercase() == q)
        {
            let text = cache.line(&mem.path, sym.line_start).unwrap_or_default();
            return (Some(sym.line_start), text.trim().to_string());
        }
    }
    if let Some(body) = cache.body(&mem.path) {
        if let Some((line, text)) = scan_body(body, query, terms) {
            return (Some(line), text);
        }
    }
    (None, String::new())
}

/// Earliest byte offset of the full query or any term in `body`, as a 1-based
/// line + the trimmed matched line text. ASCII-folded search keeps byte offsets
/// aligned with `body` (so slicing stays on char boundaries).
fn scan_body(body: &str, query: &str, terms: &[String]) -> Option<(u32, String)> {
    let hay = body.to_ascii_lowercase();
    let full = query.trim().to_ascii_lowercase();
    let mut needles: Vec<&str> = Vec::with_capacity(terms.len() + 1);
    if full.len() >= 2 {
        needles.push(full.as_str());
    }
    for t in terms {
        if t.len() >= 2 {
            needles.push(t.as_str());
        }
    }
    let mut best: Option<usize> = None;
    for n in needles {
        if let Some(off) = hay.find(n) {
            best = Some(best.map_or(off, |b| b.min(off)));
        }
    }
    let off = best?;
    Some((byte_offset_to_line(body, off), line_text_at(body, off)))
}

/// Trimmed text of the line containing byte offset `off`.
fn line_text_at(body: &str, off: usize) -> String {
    let off = off.min(body.len());
    let start = body[..off].rfind('\n').map_or(0, |i| i + 1);
    let end = body[off..].find('\n').map_or(body.len(), |i| off + i);
    body[start..end].trim().to_string()
}

/// grep-style `-C` context block; the matched line is marked with `>`.
fn print_context(cache: &mut FileCache, path: &Path, matched: u32, context: usize) {
    let body = match cache.body(path) {
        Some(b) => b,
        None => return,
    };
    let lines: Vec<&str> = body.lines().collect();
    let total = lines.len() as u32;
    if total == 0 {
        return;
    }
    let start = matched.saturating_sub(context as u32).max(1);
    let end = (matched + context as u32).min(total);
    for n in start..=end {
        let text = lines[(n - 1) as usize];
        if n == matched {
            println!("{}", format!(" > {:>5}  {}", n, text).bright_white());
        } else {
            println!("{}", format!("   {:>5}  {}", n, text).dimmed());
        }
    }
}

async fn maybe_notice_ollama(mode: SearchMode) {
    let ollama = OllamaClient::new();
    if !ollama.is_available().await {
        let detail = match mode {
            SearchMode::Semantic => {
                "semantic search is using the offline hash fallback (not meaningful vectors)"
            }
            _ => "the semantic leg is degraded to the offline hash fallback; results are keyword-dominant",
        };
        eprintln!(
            "{} Ollama not reachable — {}. Run `ollama serve` for real semantic ranking.",
            "note:".dimmed(),
            detail
        );
    }
}

/// Small per-invocation file reader cache so `refs`/`search` don't re-read the
/// same file for multiple hits. Best-effort: unreadable files cache as `None`.
#[derive(Default)]
struct FileCache {
    files: HashMap<PathBuf, Option<String>>,
}

impl FileCache {
    fn body(&mut self, path: &Path) -> Option<&String> {
        self.files
            .entry(path.to_path_buf())
            .or_insert_with(|| std::fs::read_to_string(path).ok())
            .as_ref()
    }

    fn line(&mut self, path: &Path, lineno: u32) -> Option<String> {
        let body = self.body(path)?;
        let idx = lineno.checked_sub(1)? as usize;
        body.lines().nth(idx).map(|s| s.to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use hippo_core::{CodeInfo, CodeSymbol, DocumentFormat};

    fn code_mem(path: &str, defs: &[(&str, u32)]) -> Memory {
        let mut m = Memory::new(
            PathBuf::from(path),
            Source::Local {
                root_path: PathBuf::from("/x"),
            },
            MemoryKind::Code {
                language: "rust".to_string(),
                lines: 100,
            },
        );
        m.metadata.code_info = Some(CodeInfo {
            language: "rust".to_string(),
            lines_of_code: 100,
            imports: vec![],
            exports: vec![],
            functions: vec![],
            dependencies: vec![],
            symbols: defs
                .iter()
                .map(|(n, line)| CodeSymbol {
                    name: (*n).to_string(),
                    kind: "function".to_string(),
                    line_start: *line,
                    line_end: *line,
                    is_definition: true,
                    is_exported: true,
                })
                .collect(),
        });
        m
    }

    #[test]
    fn query_terms_filters_operators_and_short_tokens() {
        assert_eq!(query_terms("parse_config"), vec!["parse_config"]);
        // FTS boolean operators and 1-char tokens are dropped.
        assert_eq!(query_terms("NOT rust"), vec!["rust"]);
        assert_eq!(query_terms("a OR build"), vec!["build"]);
        // Surrounding quotes/punctuation are stripped.
        assert_eq!(query_terms("\"render\""), vec!["render"]);
    }

    #[test]
    fn scan_body_finds_term_line_and_reports_none_when_absent() {
        let body = "fn a() {}\nfn target() {}\nfn c() {}\n";
        let (line, text) = scan_body(body, "target", &["target".to_string()]).unwrap();
        assert_eq!(line, 2);
        assert_eq!(text, "fn target() {}");
        // A token that appears nowhere yields no location.
        assert!(scan_body(body, "absent", &["absent".to_string()]).is_none());
    }

    #[test]
    fn line_text_at_returns_the_containing_line() {
        let body = "alpha\nbeta\ngamma\n";
        let off = body.find("beta").unwrap();
        assert_eq!(line_text_at(body, off), "beta");
    }

    #[test]
    fn locate_jumps_to_symbol_definition_line() {
        // Even with the file absent on disk, a defined-symbol query resolves to
        // the symbol's declaration line (text is best-effort/empty).
        let mem = code_mem("/nonexistent/foo.rs", &[("foo", 42)]);
        let mut cache = FileCache::default();
        let (line, _text) = locate_in_memory(&mem, "foo", &query_terms("foo"), &mut cache);
        assert_eq!(line, Some(42));
    }

    #[test]
    fn locate_returns_none_when_no_literal_match() {
        // Non-code memory, unreadable path, query not present anywhere: there is
        // no literal location, so the caller must NOT print `:1`.
        let mem = Memory::new(
            PathBuf::from("/nonexistent/notes.txt"),
            Source::Local {
                root_path: PathBuf::from("/x"),
            },
            MemoryKind::Document {
                format: DocumentFormat::PlainText,
                page_count: None,
            },
        );
        let mut cache = FileCache::default();
        let (line, text) = locate_in_memory(&mem, "whatever", &query_terms("whatever"), &mut cache);
        assert_eq!(line, None);
        assert!(text.is_empty());
    }
}
