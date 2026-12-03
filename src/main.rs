use clap::Parser as ClapParser;
use ignore::WalkBuilder;
use petgraph::algo::tarjan_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::Direction;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Component, Path, PathBuf};
use std::process::Command;
use std::time::{SystemTime, UNIX_EPOCH};
use tree_sitter::{Node, Parser as TsParser};

const FENCE: &str = "\x60\x60\x60";

#[derive(ClapParser, Debug)]
#[command(
    name = "code-atlas",
    version,
    about = "Deterministic AST Codebase Atlas, Multi-File Slicer, AI Patch Bridge & Token Meter"
)]
struct Cli {
    /// Project root directory to scan
    #[arg(short, long, default_value = ".")]
    path: PathBuf,

    /// Output folder for generated files
    #[arg(short, long, default_value = "atlas")]
    out: PathBuf,

    /// Comma-separated file paths with optional inline line ranges (e.g. src/a.ts:10-60,src/b.ts)
    #[arg(short, long, value_delimiter = ',')]
    focus: Vec<String>,

    /// Fallback line range for a single --focus file (e.g. 120:180)
    #[arg(long)]
    lines: Option<String>,

    /// Auto-focus all currently modified git files
    #[arg(long)]
    diff_focus: bool,

    /// Maximum AST symbols per file in CODEBASE_ATLAS.md
    #[arg(long, default_value_t = 12)]
    max_symbols: usize,

    /// Token warning threshold for FOCUS_SLICE.md / HANDOFF.md
    #[arg(long, default_value_t = 4000)]
    budget: usize,

    /// Create starter .atlas.json and atlas/AI_GUIDE.md in the project
    #[arg(long)]
    init: bool,

    /// Create a Playwright visual audit script at atlas/visual-audit.mjs
    #[arg(long)]
    init_audit: bool,

    /// Generate a compact atlas/HANDOFF.md pack for a fresh AI chat
    #[arg(long)]
    handoff: bool,

    /// Apply AI-generated SEARCH/REPLACE patch blocks from a file (e.g. atlas/PATCH.md)
    #[arg(long)]
    apply: Option<PathBuf>,

    /// Run a build/test command and save compact failure logs to atlas/LAST_ERROR.txt
    #[arg(long)]
    verify: Option<String>,

    /// Show cumulative token usage and savings report from atlas/TOKEN_STATS.json
    #[arg(long)]
    stats: bool,

    /// Reset cumulative token statistics in atlas/TOKEN_STATS.json
    #[arg(long)]
    reset_stats: bool,
}

#[derive(Deserialize, Default)]
struct AtlasConfig {
    project: Option<String>,
    verify_cmd: Option<String>,
    #[serde(default)]
    rules: Vec<String>,
    #[serde(default)]
    ignore: Vec<String>,
}

#[derive(Serialize, Clone)]
struct FileMeta {
    file: String,
    lang: String,
    lines: usize,
    tokens: usize,
    raw_imports: Vec<String>,
    symbols: Vec<String>,
}

#[derive(Serialize)]
struct EdgeInfo {
    from: String,
    to: String,
}

#[derive(Serialize)]
struct GraphJson {
    project: String,
    total_files: usize,
    total_edges: usize,
    total_repo_tokens: usize,
    circular_dependencies: Vec<Vec<String>>,
    nodes: Vec<FileMeta>,
    edges: Vec<EdgeInfo>,
}

#[derive(Serialize, Deserialize, Default, Clone)]
struct TokenRun {
    timestamp_sec: u64,
    mode: String,
    artifact: String,
    tokens_used: usize,
    baseline_tokens: usize,
    tokens_saved: usize,
    saved_pct: f64,
}

#[derive(Serialize, Deserialize, Default)]
struct TokenStats {
    total_runs: usize,
    total_tokens_used: usize,
    total_baseline_tokens: usize,
    total_tokens_saved: usize,
    recent_runs: Vec<TokenRun>,
}

struct PatchBlock {
    file: String,
    search: String,
    replace: String,
}

enum TreeEntry {
    Dir(BTreeMap<String, TreeEntry>),
    File(usize, usize),
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn format_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    let len = s.len();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

fn format_compact_tokens(t: usize) -> String {
    if t >= 1000 {
        format!("{:.1}kt", t as f64 / 1000.0)
    } else {
        format!("{}t", t)
    }
}

fn saved_pct(used: usize, baseline: usize) -> f64 {
    if baseline == 0 {
        return 0.0;
    }
    let saved = baseline.saturating_sub(used);
    (saved as f64 / baseline as f64) * 100.0
}

fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut tokens: usize = 0;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            let start = i;
            while i < chars.len() && chars[i] == '\n' {
                i += 1;
            }
            if i - start > 1 {
                tokens += (i - start) - 1;
            }
        } else if c.is_whitespace() {
            let start = i;
            while i < chars.len() && chars[i].is_whitespace() && chars[i] != '\n' {
                i += 1;
            }
            let run = i - start;
            if run >= 4 {
                tokens += run / 4;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let len = i - start;
            if len <= 6 {
                tokens += 1;
            } else {
                tokens += (len + 3) / 4;
            }
        } else {
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !chars[i].is_alphanumeric()
                && chars[i] != '_'
                && (i - start) < 2
            {
                i += 1;
            }
            tokens += 1;
        }
    }
    tokens.max(1)
}

fn now_unix_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

fn load_token_stats(out_dir: &Path) -> TokenStats {
    let p = out_dir.join("TOKEN_STATS.json");
    if let Ok(raw) = fs::read_to_string(&p) {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        TokenStats::default()
    }
}

fn record_token_run(
    out_dir: &Path,
    mode: &str,
    artifact: &str,
    tokens_used: usize,
    baseline_tokens: usize,
) -> TokenStats {
    let mut stats = load_token_stats(out_dir);
    let tokens_saved = baseline_tokens.saturating_sub(tokens_used);
    let pct = saved_pct(tokens_used, baseline_tokens);

    stats.total_runs += 1;
    stats.total_tokens_used += tokens_used;
    stats.total_baseline_tokens += baseline_tokens;
    stats.total_tokens_saved += tokens_saved;
    stats.recent_runs.push(TokenRun {
        timestamp_sec: now_unix_sec(),
        mode: mode.to_string(),
        artifact: artifact.to_string(),
        tokens_used,
        baseline_tokens,
        tokens_saved,
        saved_pct: (pct * 10.0).round() / 10.0,
    });
    if stats.recent_runs.len() > 30 {
        let drop_n = stats.recent_runs.len() - 30;
        stats.recent_runs.drain(0..drop_n);
    }

    if let Ok(json) = serde_json::to_string_pretty(&stats) {
        let _ = fs::write(out_dir.join("TOKEN_STATS.json"), json);
    }
    stats
}

fn print_cumulative_stats(out_dir: &Path) {
    let stats = load_token_stats(out_dir);
    if stats.total_runs == 0 {
        println!("No token telemetry recorded yet. Run `code-atlas` or `code-atlas --focus ...` first.");
        return;
    }
    let avg = stats.total_tokens_used / stats.total_runs.max(1);
    let pct = saved_pct(stats.total_tokens_used, stats.total_baseline_tokens);
    println!("=== Code Atlas Token Telemetry ({} runs) ===", stats.total_runs);
    println!("  Total tokens used:    ~{}", format_num(stats.total_tokens_used));
    println!("  Total baseline size:  ~{}", format_num(stats.total_baseline_tokens));
    println!(
        "  Total tokens saved:   ~{} ({:.1}%)",
        format_num(stats.total_tokens_saved),
        pct
    );
    println!("  Avg tokens per run:   ~{}", format_num(avg));
    println!("\nRecent runs (latest 8):");
    let start = stats.recent_runs.len().saturating_sub(8);
    for r in &stats.recent_runs[start..] {
        println!(
            "  [{:<7}] {:<24} ~{:>6} tok (baseline ~{:>7} | saved {:.1}%)",
            r.mode,
            r.artifact,
            format_num(r.tokens_used),
            format_num(r.baseline_tokens),
            r.saved_pct
        );
    }
}

fn normalize_path(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
            _ => {}
        }
    }
    parts.join("/")
}

fn insert_tree(node: &mut BTreeMap<String, TreeEntry>, parts: &[&str], lines: usize, tokens: usize) {
    if parts.is_empty() {
        return;
    }
    if parts.len() == 1 {
        node.insert(parts[0].to_string(), TreeEntry::File(lines, tokens));
        return;
    }
    let entry = node
        .entry(parts[0].to_string())
        .or_insert_with(|| TreeEntry::Dir(BTreeMap::new()));
    if let TreeEntry::Dir(children) = entry {
        insert_tree(children, &parts[1..], lines, tokens);
    }
}

fn render_tree(node: &BTreeMap<String, TreeEntry>, prefix: &str, out: &mut String) {
    let mut items: Vec<(&String, &TreeEntry)> = node.iter().collect();
    items.sort_by(|a, b| {
        let a_is_dir = matches!(a.1, TreeEntry::Dir(_));
        let b_is_dir = matches!(b.1, TreeEntry::Dir(_));
        b_is_dir.cmp(&a_is_dir).then_with(|| a.0.cmp(b.0))
    });
    let total = items.len();
    for (idx, (name, entry)) in items.into_iter().enumerate() {
        let is_last = idx + 1 == total;
        let branch = if is_last { "└── " } else { "├── " };
        let next_prefix = format!("{}{}", prefix, if is_last { "    " } else { "│   " });
        match entry {
            TreeEntry::Dir(children) => {
                out.push_str(&format!("{}{}{}/\n", prefix, branch, name));
                render_tree(children, &next_prefix, out);
            }
            TreeEntry::File(lines, tokens) => {
                out.push_str(&format!(
                    "{}{}{} ({}L, ~{})\n",
                    prefix,
                    branch,
                    name,
                    lines,
                    format_compact_tokens(*tokens)
                ));
            }
        }
    }
}

fn build_project_tree(project_name: &str, files: &[FileMeta], total_tokens: usize) -> String {
    let mut root_map: BTreeMap<String, TreeEntry> = BTreeMap::new();
    for f in files {
        let parts: Vec<&str> = f.file.split('/').filter(|s| !s.is_empty()).collect();
        insert_tree(&mut root_map, &parts, f.lines, f.tokens);
    }
    let mut out = format!(
        "{}/ ({} files, ~{} total)\n",
        project_name,
        files.len(),
        format_compact_tokens(total_tokens)
    );
    render_tree(&root_map, "", &mut out);
    out
}

fn parse_line_range(spec: &str) -> Result<(usize, usize), String> {
    let sep = if spec.contains(':') { ':' } else { '-' };
    let parts: Vec<&str> = spec.split(sep).collect();
    if parts.len() != 2 {
        return Err(format!(
            "Invalid line range '{}'. Use START-END or START:END (e.g. 120-180).",
            spec
        ));
    }
    let start: usize = parts[0]
        .trim()
        .parse()
        .map_err(|_| format!("Invalid start line in '{}'", spec))?;
    let end: usize = parts[1]
        .trim()
        .parse()
        .map_err(|_| format!("Invalid end line in '{}'", spec))?;
    if start == 0 || end < start {
        return Err(format!(
            "Invalid line range '{}': start must be >= 1 and end >= start.",
            spec
        ));
    }
    Ok((start, end))
}

fn parse_focus_spec(
    raw: &str,
    fallback_lines: Option<&str>,
) -> Result<(String, Option<(usize, usize)>), String> {
    let cleaned = raw.trim().replace('\\', "/");
    let cleaned = cleaned.trim_start_matches("./");
    let colon_parts: Vec<&str> = cleaned.split(':').collect();

    if colon_parts.len() == 3
        && !colon_parts[1].trim().is_empty()
        && !colon_parts[2].trim().is_empty()
        && colon_parts[1].trim().chars().all(|c| c.is_ascii_digit())
        && colon_parts[2].trim().chars().all(|c| c.is_ascii_digit())
    {
        let range = parse_line_range(&format!("{}:{}", colon_parts[1], colon_parts[2]))?;
        return Ok((colon_parts[0].to_string(), Some(range)));
    }

    if colon_parts.len() == 2 && colon_parts[1].contains('-') {
        if let Ok(range) = parse_line_range(colon_parts[1]) {
            return Ok((colon_parts[0].to_string(), Some(range)));
        }
    }

    let range = match fallback_lines {
        Some(spec) => Some(parse_line_range(spec)?),
        None => None,
    };
    Ok((cleaned.to_string(), range))
}

fn get_git_changed_files(root: &Path) -> Vec<String> {
    let Ok(output) = Command::new("git")
        .args(["status", "--porcelain"])
        .current_dir(root)
        .output()
    else {
        return Vec::new();
    };
    if !output.status.success() {
        return Vec::new();
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut out = Vec::new();
    for line in text.lines() {
        if line.len() < 4 {
            continue;
        }
        let path_part = line[3..].trim();
        let rel = if let Some((_, new_path)) = path_part.split_once(" -> ") {
            new_path.trim()
        } else {
            path_part
        };
        let norm = rel.trim_matches('"').replace('\\', "/");
        if !norm.is_empty() {
            out.push(norm);
        }
    }
    out
}

fn write_ai_guide(out_dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let guide_path = out_dir.join("AI_GUIDE.md");
    fs::write(&guide_path, include_str!("../AI_GUIDE.md"))?;
    Ok(guide_path)
}

fn parse_patch_blocks(raw: &str) -> Result<Vec<PatchBlock>, String> {
    let normalized = raw.replace("\r\n", "\n");
    let lines: Vec<&str> = normalized.lines().collect();
    let mut blocks = Vec::new();
    let mut current_file: Option<String> = None;
    let mut i = 0;

    while i < lines.len() {
        let trimmed = lines[i].trim();
        if let Some(rest) = trimmed.strip_prefix("FILE:") {
            let f = rest
                .trim()
                .trim_matches('\x60')
                .replace('\\', "/")
                .trim_start_matches("./")
                .to_string();
            if !f.is_empty() {
                current_file = Some(f);
            }
            i += 1;
            continue;
        }

        if trimmed == "<<<<<<< SEARCH" {
            let file = current_file.clone().ok_or_else(|| {
                format!(
                    "Line {}: Found '<<<<<<< SEARCH' without a preceding 'FILE: <path>' header.",
                    i + 1
                )
            })?;
            i += 1;
            let mut search_lines: Vec<&str> = Vec::new();
            while i < lines.len() && lines[i].trim() != "=======" {
                search_lines.push(lines[i]);
                i += 1;
            }
            if i >= lines.len() {
                return Err(format!("Unterminated SEARCH block for '{}'", file));
            }
            i += 1;
            let mut replace_lines: Vec<&str> = Vec::new();
            while i < lines.len() && lines[i].trim() != ">>>>>>> REPLACE" {
                replace_lines.push(lines[i]);
                i += 1;
            }
            if i >= lines.len() {
                return Err(format!("Unterminated REPLACE block for '{}'", file));
            }
            i += 1;

            blocks.push(PatchBlock {
                file,
                search: search_lines.join("\n"),
                replace: replace_lines.join("\n"),
            });
            continue;
        }

        i += 1;
    }

    if blocks.is_empty() {
        return Err(
            "No valid FILE + <<<<<<< SEARCH / ======= / >>>>>>> REPLACE blocks found.".to_string(),
        );
    }
    Ok(blocks)
}

fn is_safe_relative_path(rel: &str) -> bool {
    let p = Path::new(rel);
    if p.is_absolute() {
        return false;
    }
    for c in p.components() {
        if matches!(c, Component::ParentDir | Component::RootDir | Component::Prefix(_)) {
            return false;
        }
    }
    true
}

fn apply_patch_file(
    root: &Path,
    patch_path: &Path,
) -> Result<(usize, usize, usize, usize), String> {
    let resolved = if patch_path.is_absolute() {
        patch_path.to_path_buf()
    } else {
        root.join(patch_path)
    };
    let raw = fs::read_to_string(&resolved)
        .map_err(|e| format!("Could not read patch file '{}': {}", resolved.display(), e))?;

    let blocks = parse_patch_blocks(&raw)?;
    let mut staged: HashMap<String, String> = HashMap::new();

    for (idx, block) in blocks.iter().enumerate() {
        if !is_safe_relative_path(&block.file) {
            return Err(format!(
                "Unsafe path rejected in block #{}: '{}'",
                idx + 1,
                block.file
            ));
        }
        let target = root.join(&block.file);

        if block.search.is_empty() {
            staged.insert(block.file.clone(), block.replace.clone());
            continue;
        }

        let current = if let Some(existing) = staged.get(&block.file) {
            existing.clone()
        } else {
            fs::read_to_string(&target)
                .map_err(|_| {
                    format!(
                        "Block #{} failed: target file '{}' does not exist.",
                        idx + 1,
                        block.file
                    )
                })?
                .replace("\r\n", "\n")
        };

        let count = current.matches(&block.search).count();
        if count == 0 {
            return Err(format!(
                "Block #{} failed: SEARCH snippet not found in '{}'. No files were modified.",
                idx + 1,
                block.file
            ));
        }
        if count > 1 {
            return Err(format!(
                "Block #{} failed: SEARCH snippet matched {} times in '{}' (ambiguous). Include 2 more context lines. No files were modified.",
                idx + 1,
                count,
                block.file
            ));
        }

        let updated = current.replacen(&block.search, &block.replace, 1);
        staged.insert(block.file.clone(), updated);
    }

    let mut touched: Vec<String> = staged.keys().cloned().collect();
    touched.sort();
    let mut full_rewrite_tokens: usize = 0;
    for rel in &touched {
        let target = root.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        full_rewrite_tokens += estimate_tokens(&staged[rel]);
        fs::write(&target, &staged[rel]).map_err(|e| e.to_string())?;
        println!("Patched: {}", rel);
    }

    let patch_tokens = estimate_tokens(&raw);
    Ok((touched.len(), blocks.len(), patch_tokens, full_rewrite_tokens))
}

fn run_verify_cmd(
    root: &Path,
    out_dir: &Path,
    cmd_str: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    println!("Running verify: {}", cmd_str);
    let output = if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/C", cmd_str])
            .current_dir(root)
            .output()?
    } else {
        Command::new("sh")
            .args(["-c", cmd_str])
            .current_dir(root)
            .output()?
    };

    let err_log = out_dir.join("LAST_ERROR.txt");
    if output.status.success() {
        if err_log.exists() {
            let _ = fs::remove_file(&err_log);
        }
        println!("Verify PASSED: {}", cmd_str);
        Ok(true)
    } else {
        let stdout = String::from_utf8_lossy(&output.stdout);
        let stderr = String::from_utf8_lossy(&output.stderr);
        let combined = format!("{}\n{}", stdout.trim(), stderr.trim());
        let lines: Vec<&str> = combined
            .lines()
            .filter(|l| !l.trim().is_empty())
            .collect();
        let start = lines.len().saturating_sub(60);
        let trimmed = lines[start..].join("\n");
        let report = format!(
            "COMMAND: {}\nEXIT CODE: {:?}\n\n{}",
            cmd_str,
            output.status.code(),
            trimmed
        );
        fs::write(&err_log, &report)?;
        eprintln!(
            "Verify FAILED (saved ~{} tok log to {}):\n{}",
            format_num(estimate_tokens(&report)),
            err_log.display(),
            trimmed
        );
        Ok(false)
    }
}

fn write_visual_audit_script(out_dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let script_path = out_dir.join("visual-audit.mjs");
    let script = r##"import fs from "node:fs";
import path from "node:path";
import { pathToFileURL } from "node:url";

const input = process.argv[2];
if (!input) {
  console.error("Usage: node atlas/visual-audit.mjs <path-to-html-or-url>");
  process.exit(1);
}

let playwright;
try {
  playwright = await import("playwright");
} catch {
  console.error("Playwright not installed. Run once: npm i -D playwright && npx playwright install chromium");
  process.exit(1);
}

const targetUrl = /^https?:\/\//i.test(input)
  ? input
  : pathToFileURL(path.resolve(input)).href;

const outDir = path.resolve("atlas");
fs.mkdirSync(outDir, { recursive: true });

const browser = await playwright.chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.goto(targetUrl, { waitUntil: "networkidle" });
await page.waitForTimeout(300);

const report = await page.evaluate(() => {
  const vw = window.innerWidth;
  const docOverflowX = Math.max(0, document.documentElement.scrollWidth - vw);
  const brokenImages = [];
  const clippedOrOverflow = [];

  for (const img of Array.from(document.querySelectorAll("img"))) {
    if (!img.complete || img.naturalWidth === 0) {
      brokenImages.push(img.getAttribute("src")?.slice(0, 80) || "inline-img");
    }
  }

  for (const el of Array.from(document.querySelectorAll("*"))) {
    const r = el.getBoundingClientRect();
    if (r.width === 0 || r.height === 0) continue;
    if (r.right > vw + 2) {
      clippedOrOverflow.push({
        tag: el.tagName.toLowerCase(),
        id: el.id || undefined,
        cls: typeof el.className === "string" ? el.className.slice(0, 60) : undefined,
        right: Math.round(r.right),
        overflowPx: Math.round(r.right - vw),
      });
    }
  }

  return {
    viewport: { width: vw, height: window.innerHeight },
    documentSize: {
      width: document.documentElement.scrollWidth,
      height: document.documentElement.scrollHeight,
    },
    horizontalOverflowPx: docOverflowX,
    brokenImageCount: brokenImages.length,
    brokenImages: brokenImages.slice(0, 10),
    overflowElementsCount: clippedOrOverflow.length,
    overflowElements: clippedOrOverflow.slice(0, 15),
  };
});

await page.screenshot({
  path: path.join(outDir, "audit-screenshot.png"),
  fullPage: true,
});
fs.writeFileSync(
  path.join(outDir, "audit-report.json"),
  JSON.stringify(report, null, 2)
);

await browser.close();
console.log("Visual audit complete -> atlas/audit-report.json + atlas/audit-screenshot.png");
"##;
    fs::write(&script_path, script)?;
    Ok(script_path)
}

fn get_parser(ext: &str) -> Option<(TsParser, &'static str)> {
    let mut parser = TsParser::new();
    match ext {
        "js" | "jsx" | "mjs" | "cjs" => {
            parser
                .set_language(&tree_sitter_javascript::LANGUAGE.into())
                .ok()?;
            Some((parser, "javascript"))
        }
        "ts" => {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
                .ok()?;
            Some((parser, "typescript"))
        }
        "tsx" => {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TSX.into())
                .ok()?;
            Some((parser, "tsx"))
        }
        "py" => {
            parser
                .set_language(&tree_sitter_python::LANGUAGE.into())
                .ok()?;
            Some((parser, "python"))
        }
        _ => None,
    }
}

fn extract_quoted(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' || chars[i] == '"' {
            let quote = chars[i];
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != quote {
                i += 1;
            }
            if i < chars.len() {
                let s: String = chars[start..i].iter().collect();
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        i += 1;
    }
    out
}

fn walk_ast(
    node: Node,
    src: &str,
    lang: &str,
    imports: &mut Vec<String>,
    symbols: &mut Vec<String>,
) {
    let kind = node.kind();
    let raw = src.get(node.byte_range()).unwrap_or("");
    let first_line = raw.lines().next().unwrap_or("").trim();
    let line_no = node.start_position().row + 1;

    if lang == "python" {
        if kind == "import_from_statement" {
            let parts: Vec<&str> = first_line.split_whitespace().collect();
            if parts.len() >= 2 && parts[0] == "from" {
                imports.push(parts[1].to_string());
            }
        } else if kind == "import_statement" {
            if let Some(rest) = first_line.strip_prefix("import ") {
                for item in rest.split(',') {
                    if let Some(mod_name) = item.trim().split_whitespace().next() {
                        imports.push(mod_name.to_string());
                    }
                }
            }
        } else if matches!(kind, "function_definition" | "class_definition") {
            symbols.push(format!("L{}: {}", line_no, truncate(first_line, 110)));
        }
    } else {
        if kind == "import_statement" || kind == "export_statement" {
            if let Some(source_node) = node.child_by_field_name("source") {
                let spec = src
                    .get(source_node.byte_range())
                    .unwrap_or("")
                    .trim_matches(|c| c == '\'' || c == '"');
                if !spec.is_empty() {
                    imports.push(spec.to_string());
                }
            }
        } else if kind == "call_expression"
            && (first_line.starts_with("require(") || first_line.starts_with("import("))
        {
            for q in extract_quoted(first_line) {
                imports.push(q);
            }
        }

        if matches!(
            kind,
            "function_declaration"
                | "class_declaration"
                | "method_definition"
                | "interface_declaration"
                | "type_alias_declaration"
        ) {
            symbols.push(format!("L{}: {}", line_no, truncate(first_line, 110)));
        } else if kind == "lexical_declaration"
            && node.parent().map(|p| p.kind()) == Some("export_statement")
        {
            symbols.push(format!("L{}: export {}", line_no, truncate(first_line, 105)));
        } else if kind == "variable_declarator"
            && first_line.contains("=>")
            && node
                .parent()
                .and_then(|p| p.parent())
                .map(|gp| gp.kind())
                != Some("export_statement")
        {
            symbols.push(format!("L{}: const {}", line_no, truncate(first_line, 105)));
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, src, lang, imports, symbols);
    }
}

fn resolve_import(
    src_rel: &str,
    lang: &str,
    spec: &str,
    all_files: &HashSet<String>,
) -> Option<String> {
    let parent = Path::new(src_rel).parent().unwrap_or_else(|| Path::new(""));

    if lang == "python" {
        let dots = spec.chars().take_while(|&c| c == '.').count();
        let rest = &spec[dots..];
        let base_dir = if dots > 0 {
            let mut p = parent.to_path_buf();
            for _ in 1..dots {
                p.pop();
            }
            p
        } else {
            PathBuf::new()
        };
        let joined = if rest.is_empty() {
            base_dir
        } else {
            base_dir.join(rest.replace('.', "/"))
        };
        let norm = normalize_path(&joined);
        for suffix in [".py", "/__init__.py"] {
            let cand = format!("{}{}", norm, suffix);
            if all_files.contains(&cand) {
                return Some(cand);
            }
        }
        return None;
    }

    let mut bases: Vec<String> = Vec::new();
    if spec.starts_with('.') {
        bases.push(normalize_path(&parent.join(spec)));
    } else if let Some(stripped) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
        bases.push(normalize_path(Path::new(stripped)));
        bases.push(normalize_path(&Path::new("src").join(stripped)));
    } else {
        return None;
    }

    let suffixes = [
        "",
        ".ts",
        ".tsx",
        ".js",
        ".jsx",
        ".mjs",
        ".cjs",
        ".css",
        ".scss",
        "/index.ts",
        "/index.tsx",
        "/index.js",
        "/index.jsx",
    ];
    for base in bases {
        for suffix in suffixes {
            let cand = format!("{}{}", base, suffix);
            if all_files.contains(&cand) {
                return Some(cand);
            }
        }
    }
    None
}

fn run_git(root: &Path, args: &[&str]) -> String {
    Command::new("git")
        .args(args)
        .current_dir(root)
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "N/A".to_string())
}

fn transitive_callers(graph: &DiGraph<String, ()>, start: NodeIndex) -> Vec<String> {
    let mut visited = HashSet::new();
    let mut queue = VecDeque::new();
    visited.insert(start);
    queue.push_back(start);
    let mut out = Vec::new();

    while let Some(curr) = queue.pop_front() {
        for caller in graph.neighbors_directed(curr, Direction::Incoming) {
            if visited.insert(caller) {
                out.push(graph[caller].clone());
                queue.push_back(caller);
            }
        }
    }
    out.sort();
    out
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let root = fs::canonicalize(&cli.path)?;
    let out_dir = if cli.out.is_absolute() {
        cli.out.clone()
    } else {
        root.join(&cli.out)
    };
    fs::create_dir_all(&out_dir)?;

    if cli.reset_stats {
        let p = out_dir.join("TOKEN_STATS.json");
        if p.exists() {
            fs::remove_file(&p)?;
        }
        println!("Reset token stats: {}", p.display());
        return Ok(());
    }

    if cli.stats {
        print_cumulative_stats(&out_dir);
        return Ok(());
    }

    if cli.init {
        let cfg_file = root.join(".atlas.json");
        if cfg_file.exists() {
            println!(".atlas.json already exists: {}", cfg_file.display());
        } else {
            let starter = serde_json::json!({
                "project": root.file_name().and_then(|n| n.to_str()).unwrap_or("my-project"),
                "verify_cmd": "npm run build",
                "rules": [
                    "Read atlas/PROJECT_TREE.txt and atlas/CODEBASE_ATLAS.md before requesting raw files",
                    "Do not rewrite untouched modules; preserve existing types and exported contracts",
                    "Output surgical SEARCH/REPLACE blocks wrapped in ONE bash command targeting atlas/PATCH.md && code-atlas --apply atlas/PATCH.md"
                ],
                "ignore": ["legacy", "tmp"]
            });
            fs::write(&cfg_file, serde_json::to_string_pretty(&starter)?)?;
            println!("Created starter config: {}", cfg_file.display());
        }
        let guide = write_ai_guide(&out_dir)?;
        println!("Created AI Operating Manual: {}", guide.display());
        return Ok(());
    }

    if cli.init_audit {
        let p = write_visual_audit_script(&out_dir)?;
        println!("Created visual audit script: {}", p.display());
        println!("Run with: node atlas/visual-audit.mjs <path-to-html-or-url>");
        return Ok(());
    }

    let cfg_path = root.join(".atlas.json");
    let cfg: AtlasConfig = if cfg_path.exists() {
        serde_json::from_str(&fs::read_to_string(&cfg_path)?).unwrap_or_default()
    } else {
        AtlasConfig::default()
    };

    let mut verify_failed = false;
    let has_focus = !cli.focus.is_empty() || cli.diff_focus;

    if let Some(patch_path) = &cli.apply {
        match apply_patch_file(&root, patch_path) {
            Ok((file_count, block_count, patch_tok, full_tok)) => {
                println!(
                    "Applied {} surgical patch block(s) across {} file(s).",
                    block_count, file_count
                );
                let saved = full_tok.saturating_sub(patch_tok);
                let pct = saved_pct(patch_tok, full_tok);
                let stats = record_token_run(
                    &out_dir,
                    "apply",
                    &patch_path.to_string_lossy(),
                    patch_tok,
                    full_tok,
                );
                println!("=== Token Receipt (--apply) ===");
                println!("  Patch output:       ~{} tokens", format_num(patch_tok));
                println!("  Full-file rewrite:  ~{} tokens (avoided)", format_num(full_tok));
                println!(
                    "  Output saved:       ~{} tokens ({:.1}%)",
                    format_num(saved),
                    pct
                );
                println!(
                    "  Cumulative ({} runs): ~{} used | ~{} saved ({:.1}%)",
                    stats.total_runs,
                    format_num(stats.total_tokens_used),
                    format_num(stats.total_tokens_saved),
                    saved_pct(stats.total_tokens_used, stats.total_baseline_tokens)
                );
            }
            Err(err) => {
                eprintln!("{}", err);
                std::process::exit(1);
            }
        }
        let verify_cmd = cli.verify.clone().or_else(|| cfg.verify_cmd.clone());
        if let Some(cmd) = verify_cmd {
            if !run_verify_cmd(&root, &out_dir, &cmd)? {
                verify_failed = true;
            }
        }
        if !cli.handoff && !has_focus {
            if verify_failed {
                std::process::exit(1);
            }
            return Ok(());
        }
    } else if let Some(cmd) = &cli.verify {
        if !run_verify_cmd(&root, &out_dir, cmd)? {
            verify_failed = true;
        }
        if !cli.handoff && !has_focus {
            if verify_failed {
                std::process::exit(1);
            }
            return Ok(());
        }
    }

    if !out_dir.join("AI_GUIDE.md").exists() {
        let _ = write_ai_guide(&out_dir);
    }

    let project_name = cfg.project.clone().unwrap_or_else(|| {
        root.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_string()
    });

    let mut skip_dirs: HashSet<String> = [
        "node_modules",
        "target",
        ".next",
        "dist",
        "build",
        "coverage",
        "__pycache__",
        ".venv",
        "venv",
        ".atlas",
        "atlas",
        ".git",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for extra in &cfg.ignore {
        skip_dirs.insert(extra.clone());
    }

    let mut files: Vec<FileMeta> = Vec::new();

    for entry in WalkBuilder::new(&root)
        .hidden(true)
        .filter_entry(move |e| {
            let name = e.file_name().to_string_lossy();
            !skip_dirs.contains(name.as_ref())
        })
        .build()
        .flatten()
    {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();
        let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("");
        let is_style = matches!(ext, "css" | "scss");
        let parser_opt = get_parser(ext);

        if parser_opt.is_none() && !is_style {
            continue;
        }

        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };

        let (imports, symbols, lang) = if let Some((mut parser, lang)) = parser_opt {
            let Some(tree) = parser.parse(&content, None) else {
                continue;
            };
            let mut imports = Vec::new();
            let mut symbols = Vec::new();
            walk_ast(tree.root_node(), &content, lang, &mut imports, &mut symbols);
            imports.sort();
            imports.dedup();
            (imports, symbols, lang.to_string())
        } else {
            let mut imports = Vec::new();
            for line in content.lines() {
                let trimmed = line.trim();
                if trimmed.starts_with("@import") {
                    imports.extend(extract_quoted(trimmed));
                }
            }
            imports.sort();
            imports.dedup();
            (imports, Vec::new(), ext.to_string())
        };

        let rel = path
            .strip_prefix(&root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");

        files.push(FileMeta {
            file: rel,
            lang,
            lines: content.lines().count(),
            tokens: estimate_tokens(&content),
            raw_imports: imports,
            symbols,
        });
    }

    files.sort_by(|a, b| a.file.cmp(&b.file));
    let total_repo_tokens: usize = files.iter().map(|f| f.tokens).sum();
    let all_files_set: HashSet<String> = files.iter().map(|f| f.file.clone()).collect();
    let meta_map: HashMap<String, &FileMeta> =
        files.iter().map(|f| (f.file.clone(), f)).collect();

    let project_tree = build_project_tree(&project_name, &files, total_repo_tokens);
    let tree_tokens = estimate_tokens(&project_tree);
    fs::write(out_dir.join("PROJECT_TREE.txt"), &project_tree)?;

    let mut graph = DiGraph::<String, ()>::new();
    let mut idx_map: HashMap<String, NodeIndex> = HashMap::new();
    for f in &files {
        let idx = graph.add_node(f.file.clone());
        idx_map.insert(f.file.clone(), idx);
    }

    let mut edges_out: Vec<EdgeInfo> = Vec::new();
    for f in &files {
        let u = idx_map[&f.file];
        for spec in &f.raw_imports {
            if let Some(target) = resolve_import(&f.file, &f.lang, spec, &all_files_set) {
                if target != f.file {
                    let v = idx_map[&target];
                    if !graph.contains_edge(u, v) {
                        graph.add_edge(u, v, ());
                        edges_out.push(EdgeInfo {
                            from: f.file.clone(),
                            to: target,
                        });
                    }
                }
            }
        }
    }

    let cycles: Vec<Vec<String>> = tarjan_scc(&graph)
        .into_iter()
        .filter(|scc| scc.len() > 1)
        .map(|scc| scc.into_iter().map(|i| graph[i].clone()).collect())
        .collect();

    let mut hubs: Vec<(&str, usize)> = files
        .iter()
        .map(|f| {
            let deg = graph
                .neighbors_directed(idx_map[&f.file], Direction::Incoming)
                .count();
            (f.file.as_str(), deg)
        })
        .filter(|(_, deg)| *deg > 0)
        .collect();
    hubs.sort_by(|a, b| b.1.cmp(&a.1));

    let mut mmd = String::from("flowchart TD\n");
    let mut mmd_ids: HashMap<&str, String> = HashMap::new();
    for (i, f) in files.iter().enumerate() {
        let id = format!("N{}", i);
        mmd_ids.insert(f.file.as_str(), id.clone());
        mmd.push_str(&format!("  {}[\"{}\"]\n", id, f.file.replace('"', "'")));
    }
    for e in &edges_out {
        mmd.push_str(&format!(
            "  {} --> {}\n",
            mmd_ids[e.from.as_str()],
            mmd_ids[e.to.as_str()]
        ));
    }
    fs::write(out_dir.join("DEPENDENCY_GRAPH.mmd"), mmd)?;

    let json_out = GraphJson {
        project: project_name.clone(),
        total_files: files.len(),
        total_edges: edges_out.len(),
        total_repo_tokens,
        circular_dependencies: cycles.clone(),
        nodes: files.clone(),
        edges: edges_out,
    };
    fs::write(
        out_dir.join("DEPENDENCY_GRAPH.json"),
        serde_json::to_string_pretty(&json_out)?,
    )?;

    // Build lean CODEBASE_ATLAS.md
    let mut md_body = String::new();
    if !cfg.rules.is_empty() {
        md_body.push_str("## Locked Rules (.atlas.json)\n");
        for r in &cfg.rules {
            md_body.push_str(&format!("- {}\n", r));
        }
        md_body.push('\n');
    }

    md_body.push_str(&format!(
        "## Project Tree\n{}text\n{}\n{}\n\n",
        FENCE,
        project_tree.trim_end(),
        FENCE
    ));

    let git_log = run_git(&root, &["log", "-n", "5", "--oneline"]);
    if git_log != "N/A" {
        md_body.push_str(&format!(
            "## Recent Git\n{}text\n{}\n{}\n\n",
            FENCE, git_log, FENCE
        ));
    }

    if !hubs.is_empty() {
        md_body.push_str("## Core Hubs (High Impact)\n");
        for (file, deg) in hubs.iter().take(10) {
            md_body.push_str(&format!("- `{}` ({} callers)\n", file, deg));
        }
        md_body.push('\n');
    }

    if !cycles.is_empty() {
        md_body.push_str("## Circular Dependencies\n");
        for c in &cycles {
            md_body.push_str(&format!("- {}\n", c.join(" <-> ")));
        }
        md_body.push('\n');
    }

    md_body.push_str("## Module Map & AST Contracts\n");
    for f in &files {
        let u = idx_map[&f.file];
        let mut deps: Vec<String> = graph
            .neighbors_directed(u, Direction::Outgoing)
            .map(|n| graph[n].clone())
            .collect();
        deps.sort();
        let mut callers: Vec<String> = graph
            .neighbors_directed(u, Direction::Incoming)
            .map(|n| graph[n].clone())
            .collect();
        callers.sort();

        md_body.push_str(&format!(
            "### `{}` ({}L, ~{})\n",
            f.file,
            f.lines,
            format_compact_tokens(f.tokens)
        ));
        let mut links = Vec::new();
        if !deps.is_empty() {
            links.push(format!(
                "deps: {}",
                deps.iter()
                    .map(|d| format!("`{}`", d))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !callers.is_empty() {
            links.push(format!(
                "used_by: {}",
                callers
                    .iter()
                    .map(|c| format!("`{}`", c))
                    .collect::<Vec<_>>()
                    .join(", ")
            ));
        }
        if !links.is_empty() {
            md_body.push_str(&format!("{}\n", links.join(" | ")));
        }
        for s in f.symbols.iter().take(cli.max_symbols) {
            md_body.push_str(&format!("- `{}`\n", s));
        }
        md_body.push('\n');
    }

    let approx_atlas_tok = estimate_tokens(&md_body) + 24;
    let md = format!(
        "# CODEBASE ATLAS: {}\n> Files: {} | Links: {} | Atlas: ~{} tok vs Full Repo: ~{} tok ({:.1}% saved)\n\n{}",
        project_name,
        files.len(),
        json_out.total_edges,
        format_num(approx_atlas_tok),
        format_num(total_repo_tokens),
        saved_pct(approx_atlas_tok, total_repo_tokens),
        md_body
    );
    let atlas_tokens = estimate_tokens(&md);
    fs::write(out_dir.join("CODEBASE_ATLAS.md"), &md)?;

    // Build multi-file / diff-focus targets
    let mut focus_targets: Vec<(String, Option<(usize, usize)>)> = Vec::new();
    let fallback_lines = if cli.focus.len() == 1 && !cli.diff_focus {
        cli.lines.as_deref()
    } else {
        None
    };

    for raw in &cli.focus {
        match parse_focus_spec(raw, fallback_lines) {
            Ok(parsed) => focus_targets.push(parsed),
            Err(err) => {
                eprintln!("{}", err);
                std::process::exit(1);
            }
        }
    }

    if cli.diff_focus {
        let mut seen: HashSet<String> = focus_targets.iter().map(|(f, _)| f.clone()).collect();
        for changed in get_git_changed_files(&root) {
            if idx_map.contains_key(&changed) && seen.insert(changed.clone()) {
                focus_targets.push((changed, None));
            }
        }
    }

    let mut focus_slice_content: Option<String> = None;
    let mut focus_tokens: Option<usize> = None;

    if !focus_targets.is_empty() {
        let target_set: HashSet<String> = focus_targets.iter().map(|(f, _)| f.clone()).collect();
        let mut slice_body = String::new();
        let mut upstream_deps: BTreeMap<String, ()> = BTreeMap::new();
        let mut direct_callers: BTreeMap<String, ()> = BTreeMap::new();
        let mut blast_radius: BTreeMap<String, ()> = BTreeMap::new();
        let mut found_any = false;

        slice_body.push_str("## 1. TARGET CODE\n\n");
        for (focus_rel, range_opt) in &focus_targets {
            let Some(&target_idx) = idx_map.get(focus_rel) else {
                eprintln!("Focus file not found in indexed graph: {}", focus_rel);
                continue;
            };
            found_any = true;
            let full_code = fs::read_to_string(root.join(focus_rel)).unwrap_or_default();
            let all_lines: Vec<&str> = full_code.lines().collect();
            let total_lines = all_lines.len();

            let (label, code_body) = if let Some((start, end)) = range_opt {
                if total_lines == 0 {
                    (format!("`{}` (empty)", focus_rel), String::new())
                } else {
                    let s = (*start).min(total_lines);
                    let e = (*end).min(total_lines);
                    (
                        format!("`{}` (Lines {}-{} of {})", focus_rel, s, e, total_lines),
                        all_lines[s - 1..e].join("\n"),
                    )
                }
            } else {
                (format!("`{}` ({} lines)", focus_rel, total_lines), full_code)
            };

            let chunk_tok = estimate_tokens(&code_body);
            slice_body.push_str(&format!(
                "### {} [~{}]\n{}{}\n{}\n{}\n\n",
                label,
                format_compact_tokens(chunk_tok),
                FENCE,
                meta_map[focus_rel].lang,
                code_body,
                FENCE
            ));

            for n in graph.neighbors_directed(target_idx, Direction::Outgoing) {
                let d = graph[n].clone();
                if !target_set.contains(&d) {
                    upstream_deps.insert(d, ());
                }
            }
            for n in graph.neighbors_directed(target_idx, Direction::Incoming) {
                let c = graph[n].clone();
                if !target_set.contains(&c) {
                    direct_callers.insert(c, ());
                }
            }
            for b in transitive_callers(&graph, target_idx) {
                if !target_set.contains(&b) {
                    blast_radius.insert(b, ());
                }
            }
        }

        if found_any {
            slice_body.push_str("## 2. UPSTREAM DEPENDENCIES (Contracts Only)\n");
            if upstream_deps.is_empty() {
                slice_body.push_str("- None\n");
            } else {
                for d in upstream_deps.keys() {
                    slice_body.push_str(&format!("### `{}`\n", d));
                    if let Some(m) = meta_map.get(d) {
                        for sym in m.symbols.iter().take(cli.max_symbols) {
                            slice_body.push_str(&format!("- `{}`\n", sym));
                        }
                    }
                }
            }

            slice_body.push_str("\n## 3. DIRECT CALLERS (Must Not Break)\n");
            if direct_callers.is_empty() {
                slice_body.push_str("- None\n");
            } else {
                for c in direct_callers.keys() {
                    slice_body.push_str(&format!("- `{}`\n", c));
                }
            }

            slice_body.push_str(&format!(
                "\n## 4. TRANSITIVE BLAST RADIUS ({} files)\n",
                blast_radius.len()
            ));
            if blast_radius.is_empty() {
                slice_body.push_str("- None\n");
            } else {
                for b in blast_radius.keys() {
                    slice_body.push_str(&format!("- `{}`\n", b));
                }
            }

            let approx_slice_tok = estimate_tokens(&slice_body) + 24;
            let targets_title = focus_targets
                .iter()
                .map(|(f, r)| match r {
                    Some((s, e)) => format!("`{}:{}-{}`", f, s, e),
                    None => format!("`{}`", f),
                })
                .collect::<Vec<_>>()
                .join(", ");

            let slice = format!(
                "# SURGICAL FOCUS SLICE: {}\n> Project: {} | Slice: ~{} tok vs Full Repo: ~{} tok ({:.1}% saved)\n\n{}",
                targets_title,
                project_name,
                format_num(approx_slice_tok),
                format_num(total_repo_tokens),
                saved_pct(approx_slice_tok, total_repo_tokens),
                slice_body
            );
            let tok = estimate_tokens(&slice);
            fs::write(out_dir.join("FOCUS_SLICE.md"), &slice)?;
            focus_tokens = Some(tok);
            focus_slice_content = Some(slice);
        }
    }

    let mut handoff_tokens: Option<usize> = None;
    if cli.handoff {
        let mut h_body = String::new();
        h_body.push_str("## STRICT AI PROTOCOL\n");
        h_body.push_str("- NEVER rewrite full source files. Output ONLY surgical SEARCH/REPLACE blocks in ONE bash command:\n");
        h_body.push_str(&format!(
            "{}bash\nmkdir -p atlas && cat << 'ATLAS_PATCH_EOF' > atlas/PATCH.md\nFILE: path/to/file.ts\n<<<<<<< SEARCH\nexact existing lines (2 unchanged context lines)\n=======\nupdated lines\n>>>>>>> REPLACE\nATLAS_PATCH_EOF\ncode-atlas --apply atlas/PATCH.md\n{}\n",
            FENCE, FENCE
        ));
        h_body.push_str("- Leave SEARCH empty for new files. For more code, give `code-atlas --focus file:START-END`. Full manual: `atlas/AI_GUIDE.md`.\n\n");

        if !cfg.rules.is_empty() {
            h_body.push_str("## LOCKED RULES\n");
            for r in &cfg.rules {
                h_body.push_str(&format!("- {}\n", r));
            }
            h_body.push('\n');
        }

        let err_path = out_dir.join("LAST_ERROR.txt");
        if err_path.exists() {
            if let Ok(err_txt) = fs::read_to_string(&err_path) {
                if !err_txt.trim().is_empty() {
                    h_body.push_str(&format!(
                        "## LAST BUILD / TEST ERROR\n{}text\n{}\n{}\n\n",
                        FENCE,
                        err_txt.trim(),
                        FENCE
                    ));
                }
            }
        }

        let audit_path = out_dir.join("audit-report.json");
        if audit_path.exists() {
            if let Ok(audit_txt) = fs::read_to_string(&audit_path) {
                if !audit_txt.trim().is_empty() && audit_txt.len() <= 4096 {
                    h_body.push_str(&format!(
                        "## VISUAL AUDIT (atlas/audit-report.json)\n{}json\n{}\n{}\n\n",
                        FENCE,
                        audit_txt.trim(),
                        FENCE
                    ));
                }
            }
        }

        let git_status = run_git(&root, &["status", "-s"]);
        let git_diff = run_git(&root, &["diff", "--stat"]);
        if git_status != "N/A" || git_diff != "N/A" {
            h_body.push_str(&format!(
                "## GIT STATUS\n{}text\n{}\n---\n{}\n{}\n\n",
                FENCE, git_status, git_diff, FENCE
            ));
        }

        h_body.push_str(&format!(
            "## PROJECT TREE\n{}text\n{}\n{}\n\n",
            FENCE,
            project_tree.trim_end(),
            FENCE
        ));

        if let Some(slice) = focus_slice_content {
            h_body.push_str("---\n\n");
            h_body.push_str(&slice);
        }

        let approx_h_tok = estimate_tokens(&h_body) + 24;
        let h = format!(
            "# FRESH CHAT HANDOFF: {}\n> Handoff: ~{} tok vs Full Repo: ~{} tok ({:.1}% saved)\n\n{}",
            project_name,
            format_num(approx_h_tok),
            format_num(total_repo_tokens),
            saved_pct(approx_h_tok, total_repo_tokens),
            h_body
        );
        let tok = estimate_tokens(&h);
        fs::write(out_dir.join("HANDOFF.md"), &h)?;
        handoff_tokens = Some(tok);
    }

    // Record primary artifact in telemetry
    let (primary_mode, primary_artifact, primary_tokens) = if let Some(ht) = handoff_tokens {
        ("handoff", "atlas/HANDOFF.md", ht)
    } else if let Some(ft) = focus_tokens {
        ("focus", "atlas/FOCUS_SLICE.md", ft)
    } else {
        ("scan", "atlas/CODEBASE_ATLAS.md", atlas_tokens)
    };

    let stats = record_token_run(
        &out_dir,
        primary_mode,
        primary_artifact,
        primary_tokens,
        total_repo_tokens,
    );

    println!(
        "=== Token Receipt (code-atlas v1.4.0 | {} files, {} links) ===",
        files.len(),
        json_out.total_edges
    );
    println!(
        "  Full Repo (raw code):  ~{} tokens",
        format_num(total_repo_tokens)
    );
    println!(
        "  PROJECT_TREE.txt:      ~{} tokens ({:.1}% saved)",
        format_num(tree_tokens),
        saved_pct(tree_tokens, total_repo_tokens)
    );
    println!(
        "  CODEBASE_ATLAS.md:     ~{} tokens ({:.1}% saved)",
        format_num(atlas_tokens),
        saved_pct(atlas_tokens, total_repo_tokens)
    );
    if let Some(ft) = focus_tokens {
        println!(
            "  FOCUS_SLICE.md:        ~{} tokens ({:.1}% saved)",
            format_num(ft),
            saved_pct(ft, total_repo_tokens)
        );
    }
    if let Some(ht) = handoff_tokens {
        println!(
            "  HANDOFF.md:            ~{} tokens ({:.1}% saved)",
            format_num(ht),
            saved_pct(ht, total_repo_tokens)
        );
    }
    println!(
        "  Cumulative ({} runs):   ~{} used | ~{} saved ({:.1}%)",
        stats.total_runs,
        format_num(stats.total_tokens_used),
        format_num(stats.total_tokens_saved),
        saved_pct(stats.total_tokens_used, stats.total_baseline_tokens)
    );

    if let Some(check_tok) = handoff_tokens.or(focus_tokens) {
        if check_tok > cli.budget {
            println!(
                "  [Budget Alert] {} is ~{} tokens (budget: {}). Trim using --focus file:START-END.",
                primary_artifact,
                format_num(check_tok),
                format_num(cli.budget)
            );
        }
    }

    if verify_failed {
        std::process::exit(1);
    }
    Ok(())
}
