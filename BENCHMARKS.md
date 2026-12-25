# Hippo Performance Notes

> **Status: no published, reproducible benchmark suite yet.**
>
> Earlier versions of this file contained detailed throughput, latency, and memory
> tables. Those numbers were **not** produced by a repeatable harness in this repo and
> have been removed rather than presented as fact. Some even contradicted the code
> (e.g. "no full-text index yet" when FTS5 is used, a BLAKE3 + perceptual-hash
> duplicate finder that does not exist, and a Claude-API cost table with no
> corresponding cost-tracking code).
>
> This document now describes **only** what can actually be run and measured today.
> If you benchmark Hippo on real hardware, please contribute your numbers (see below).

## The one benchmark that exists

`hippo-core/benches/ai_tagging_benchmark.rs` is the only benchmark in the repo. It is a
plain `#[tokio::main]` program (`harness = false`), not a Criterion suite.

**What it measures:** end-to-end latency (avg/min/max, in ms) of a few auto-tagging
prompts against local Ollama models (`qwen2:0.5b`, `llama3.2:1b`, `gemma2:2b`).

**What it requires:** a running Ollama server at `http://localhost:11434`. If Ollama
is not running it prints a message and exits; models that are not installed are
reported as "Not installed" and skipped.

**Run it:**

```bash
ollama serve                       # in another terminal, if not already running
ollama pull qwen2:0.5b             # pull whichever of the three you want to compare
cargo bench -p hippo-core --bench ai_tagging_benchmark
```

**How to read the results:** the numbers are Ollama inference round-trips on *your*
machine. They depend on your CPU/GPU, which models are installed, and Ollama's own
configuration — they are not a property of Hippo itself and are not comparable across
machines.

## Qualitative performance characteristics

These are design facts (verifiable in the source), not measured figures:

- **Keyword search** uses SQLite **FTS5** with BM25 ranking
  (`hippo-core/src/storage/mod.rs`), so text queries do not scan the full table. This
  is the fast path and needs no external services.
- **Indexing** runs in parallel batches with a configurable batch size, and a default
  **fast mode** that skips embedding generation entirely — embeddings (and therefore
  Ollama) are only involved when you opt into semantic features.
- **Smart re-indexing** skips unchanged files by comparing mtime, so re-indexing an
  existing source is much cheaper than a cold index.
- **Thumbnails** use a two-tier cache (in-memory LRU + disk), so repeat loads avoid
  regeneration.
- **Duplicate detection** uses **SHA-256** content hashing; files larger than ~100 MB
  are hashed by a sampled prefix plus length for speed. There is no perceptual hashing.
- **Semantic search** latency, when enabled, is dominated by the Ollama embedding call
  (per query) and the Qdrant/SQLite vector lookup — again, host- and model-dependent.

## Measuring it yourself

There is no `scripts/` harness or `generate-benchmark-data` helper in this repo. To get
a rough feel for indexing throughput on your own data, time the CLI directly:

```bash
# Cold index of a folder
time cargo run --release -p hippo-cli -- chomp /path/to/folder

# Re-index (should be much faster thanks to mtime skipping)
time cargo run --release -p hippo-cli -- splash

# Keyword search timing
time cargo run --release -p hippo-cli -- sniff "your query"
```

Use `--release` for anything performance-related; debug builds are far slower and not
representative.

## Contributing benchmark numbers

Measured results from real hardware are welcome. When you submit numbers, please
include:

- Exact hardware (CPU model + core count, RAM, storage type) and OS version.
- Rust version and whether the build was `--release`.
- The dataset (file count and rough type mix) and the exact command(s) you ran.
- Whether Ollama/Qdrant were involved, and which models/collections.

Open a PR or issue with that context so the numbers are reproducible and attributable.
Until a committed, repeatable harness exists, treat any single figure as indicative of
one machine, not a guarantee.
