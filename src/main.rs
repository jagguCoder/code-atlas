mod audit;
mod cache;
mod checkpoint;
mod config;
mod discover;
mod parser;
mod patcher;
mod telemetry;
mod ui;
mod watch;

use audit::AuditFileRef;
use cache::{file_mtime_sec, CachedFile, ScanCache};
use clap::Parser as ClapParser;
use config::{collapse_home, resolve_repo_path, AtlasConfig, RepoRole};
use ignore::WalkBuilder;
use parser::{
    analyze_file, extract_skeleton, extract_symbol_slice, load_tsconfig_aliases, resolve_import,
    should_index_file, SymbolSpan, TsAlias,
};
use petgraph::algo::tarjan_scc;
use petgraph::graph::{DiGraph, NodeIndex};
use petgraph::Direction;
use serde::Serialize;
use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use telemetry::{
    estimate_tokens, format_compact_tokens, format_num, print_cumulative_stats, record_token_run,
    saved_pct,
};
use ui::ChangeKind;

const FENCE: &str = "\x60\x60\x60";
const AI_GUIDE_CONTENT: &str = include_str!("../AI_GUIDE.md");

#[derive(ClapParser, Debug)]
#[command(
    name = "code-atlas",
    version,
    about = "Universal Polyglot AST Slicer, Multi-Repo Workspace Engine, Loophole Auditor & Token Meter"
)]
struct Cli {
    /// Project or workspace hub root directory
    #[arg(short, long, default_value = ".")]
    path: PathBuf,

    /// Output folder for generated atlas files
    #[arg(short, long, default_value = "atlas")]
    out: PathBuf,

    /// Comma-separated targets with optional :START-END or #Symbol
    #[arg(short, long, value_delimiter = ',')]
    focus: Vec<String>,

    /// Fallback line range for a single --focus file (e.g. 120:180)
    #[arg(long)]
    lines: Option<String>,

    /// Output ultra-compact AST skeleton for --focus targets
    #[arg(long)]
    skeleton: bool,

    /// Filter workspace scan/map to specific repo aliases (comma-separated)
    #[arg(long, value_delimiter = ',')]
    scope: Vec<String>,

    /// Auto-focus all currently modified git files
    #[arg(long)]
    diff_focus: bool,

    /// Maximum AST symbols per file in CODEBASE_ATLAS.md
    #[arg(long, default_value_t = 12)]
    max_symbols: usize,

    /// Token warning threshold for FOCUS_SLICE.md / HANDOFF.md
    #[arg(long, default_value_t = 3500)]
    budget: usize,

    /// Interactive setup wizard (Single Folder OR Multi-Folder Product Workspace)
    #[arg(long)]
    init: bool,

    /// Scan system and add more project folders to an existing workspace
    #[arg(long)]
    add_repo: bool,

    /// Create a Playwright visual audit script at atlas/visual-audit.mjs
    #[arg(long)]
    init_audit: bool,

    /// Generate a compact atlas/HANDOFF.md pack for a fresh AI chat
    #[arg(long)]
    handoff: bool,

    /// Apply AI-generated SEARCH/REPLACE patch blocks from a file (auto-checkpoints first)
    #[arg(long)]
    apply: Option<PathBuf>,

    /// Validate --apply patch blocks without modifying any files
    #[arg(long)]
    dry_run: bool,

    /// Roll back the last applied patch across all repos from atlas/checkpoints/
    #[arg(long)]
    undo: bool,

    /// Run Deep Loophole Audit (security, memory leaks, broken imports, coverage, drift) -> atlas/AUDIT_REPORT.md
    #[arg(long)]
    audit: bool,

    /// With --audit: also run real compiler (tsc/cargo), npm test, and npm audit gates
    #[arg(long)]
    runtime: bool,

    /// With --audit: probe a live URL in headless Playwright for runtime console/network/layout errors
    #[arg(long)]
    url: Option<String>,

    /// Live color-coded monitor for real-time file changes & atlas/ AI output updates
    #[arg(long)]
    watch: bool,

    /// Bypass atlas/CACHE.json and force fresh parsing of all files
    #[arg(long)]
    no_cache: bool,

    /// Run a custom build/test command and save compact failure logs to atlas/LAST_ERROR.txt
    #[arg(long)]
    verify: Option<String>,

    /// Show cumulative token usage and savings report
    #[arg(long)]
    stats: bool,

    /// Reset cumulative token statistics
    #[arg(long)]
    reset_stats: bool,
}

#[derive(Serialize, Clone)]
struct FileMeta {
    file: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    repo: Option<String>,
    #[serde(skip_serializing)]
    abs_path: PathBuf,
    lang: String,
    lines: usize,
    tokens: usize,
    raw_imports: Vec<String>,
    symbols: Vec<SymbolSpan>,
}

#[derive(Serialize)]
struct EdgeInfo {
    from: String,
    to: String,
}

#[derive(Serialize)]
struct GraphJson {
    project: String,
    mode: String,
    total_files: usize,
    total_edges: usize,
    total_repo_tokens: usize,
    circular_dependencies: Vec<Vec<String>>,
    nodes: Vec<FileMeta>,
    edges: Vec<EdgeInfo>,
}

struct ArtifactEvent {
    kind: ChangeKind,
    name: String,
    detail: String,
}

fn write_tracked_artifact(
    out_dir: &Path,
    filename: &str,
    content: &str,
    events: &mut Vec<ArtifactEvent>,
) -> Result<(), Box<dyn std::error::Error>> {
    let target = out_dir.join(filename);
    let new_lines = content.lines().count();
    let new_tok = estimate_tokens(content);

    let (kind, detail) = if let Ok(existing) = fs::read_to_string(&target) {
        if existing == content {
            (ChangeKind::Same, format!("~{} tok", format_num(new_tok)))
        } else {
            let old_lines = existing.lines().count();
            let diff = new_lines as isize - old_lines as isize;
            let diff_str = if diff > 0 {
                format!("+{}L", diff)
            } else if diff < 0 {
                format!("{}L", diff)
            } else {
                "±0L".to_string()
            };
            fs::write(&target, content)?;
            (
                ChangeKind::Updated,
                format!(
                    "({}, ~{} tok -> {})",
                    diff_str,
                    format_num(new_tok),
                    collapse_home(&target)
                ),
            )
        }
    } else {
        fs::write(&target, content)?;
        (
            ChangeKind::Created,
            format!(
                "(+{}L, ~{} tok -> {})",
                new_lines,
                format_num(new_tok),
                collapse_home(&target)
            ),
        )
    };

    events.push(ArtifactEvent {
        kind,
        name: format!("atlas/{}", filename),
        detail,
    });
    Ok(())
}

enum TreeEntry {
    Dir(BTreeMap<String, TreeEntry>),
    File(usize, usize),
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

fn build_project_tree(
    project_name: &str,
    cfg: &AtlasConfig,
    files: &[FileMeta],
    total_tokens: usize,
) -> String {
    if !cfg.is_workspace() {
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
        return out;
    }

    let mut out = format!(
        "WORKSPACE: {} ({} repos, {} files, ~{} total)\n\n",
        project_name,
        cfg.repos.len(),
        files.len(),
        format_compact_tokens(total_tokens)
    );
    for (alias, rc) in &cfg.repos {
        let repo_files: Vec<&FileMeta> = files
            .iter()
            .filter(|f| f.repo.as_deref() == Some(alias.as_str()))
            .collect();
        let repo_tok: usize = repo_files.iter().map(|f| f.tokens).sum();
        let role_tag = if rc.role == RepoRole::Readonly {
            "readonly"
        } else {
            "editable"
        };
        let stack_tag = rc.stack.as_deref().unwrap_or("code");
        out.push_str(&format!(
            "{}: [{} | {}] ({} files, ~{})\n",
            alias,
            role_tag,
            stack_tag,
            repo_files.len(),
            format_compact_tokens(repo_tok)
        ));
        let mut root_map: BTreeMap<String, TreeEntry> = BTreeMap::new();
        for f in repo_files {
            let rel = f.file.split_once(':').map(|(_, r)| r).unwrap_or(&f.file);
            let parts: Vec<&str> = rel.split('/').filter(|s| !s.is_empty()).collect();
            insert_tree(&mut root_map, &parts, f.lines, f.tokens);
        }
        render_tree(&root_map, "", &mut out);
        out.push('\n');
    }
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

struct FocusSpec {
    file_key: String,
    range: Option<(usize, usize)>,
    symbol: Option<String>,
}

fn parse_focus_spec(raw: &str, fallback_lines: Option<&str>) -> Result<FocusSpec, String> {
    let cleaned = raw.trim().replace('\\', "/");
    let cleaned = cleaned.trim_start_matches("./");

    let (before_hash, symbol) = match cleaned.split_once('#') {
        Some((left, sym)) if !sym.trim().is_empty() => (left, Some(sym.trim().to_string())),
        _ => (cleaned, None),
    };

    let rev_parts: Vec<&str> = before_hash.rsplitn(3, ':').collect();
    if rev_parts.len() == 3
        && !rev_parts[0].is_empty()
        && !rev_parts[1].is_empty()
        && rev_parts[0].chars().all(|c| c.is_ascii_digit())
        && rev_parts[1].chars().all(|c| c.is_ascii_digit())
    {
        let range = parse_line_range(&format!("{}:{}", rev_parts[1], rev_parts[0]))?;
        return Ok(FocusSpec {
            file_key: rev_parts[2].to_string(),
            range: Some(range),
            symbol,
        });
    }

    if let Some((left, right)) = before_hash.rsplit_once(':') {
        if right.contains('-') {
            if let Ok(range) = parse_line_range(right) {
                return Ok(FocusSpec {
                    file_key: left.to_string(),
                    range: Some(range),
                    symbol,
                });
            }
        }
    }

    let range = match fallback_lines {
        Some(spec) => Some(parse_line_range(spec)?),
        None => None,
    };
    Ok(FocusSpec {
        file_key: before_hash.to_string(),
        range,
        symbol,
    })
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

fn get_git_changed_files(root: &Path, repo_prefix: Option<&str>) -> Vec<String> {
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
            match repo_prefix {
                Some(alias) => out.push(format!("{}:{}", alias, norm)),
                None => out.push(norm),
            }
        }
    }
    out
}

fn run_verify_cmd(
    cwd: &Path,
    out_dir: &Path,
    label: &str,
    cmd_str: &str,
) -> Result<bool, Box<dyn std::error::Error>> {
    let sp = ui::spinner(&format!("Verifying [{}]: {}", label, cmd_str));
    let output = if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/C", cmd_str])
            .env("CI", "1")
            .stdin(Stdio::null())
            .current_dir(cwd)
            .output()?
    } else {
        Command::new("sh")
            .args(["-c", cmd_str])
            .env("CI", "1")
            .stdin(Stdio::null())
            .current_dir(cwd)
            .output()?
    };
    sp.finish_and_clear();

    let err_log = out_dir.join("LAST_ERROR.txt");
    if output.status.success() {
        if err_log.exists() {
            let _ = fs::remove_file(&err_log);
        }
        ui::print_success(&format!("Verify PASSED [{}]: {}", label, cmd_str));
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
            "TARGET: {}\nCOMMAND: {}\nEXIT CODE: {:?}\n\n{}",
            label,
            cmd_str,
            output.status.code(),
            trimmed
        );
        fs::write(&err_log, &report)?;
        ui::print_error(&format!("Verify FAILED [{}]", label));
        ui::log_file_change(
            ChangeKind::Updated,
            "atlas",
            "atlas/LAST_ERROR.txt",
            &format!(
                "(~{} tok -> {})",
                format_num(estimate_tokens(&report)),
                collapse_home(&err_log)
            ),
        );
        ui::print_output_banner(
            "ERROR LOG READY FOR AI",
            &collapse_home(&err_log),
            "(upload this file to AI)",
        );
        eprintln!("{}", trimmed);
        Ok(false)
    }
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

fn scan_directory(
    scan_root: &Path,
    repo_alias: Option<&str>,
    skip_dirs: &HashSet<String>,
    use_cache: bool,
    old_cache: &ScanCache,
    new_cache: &mut ScanCache,
    cache_hits: &mut usize,
    files_out: &mut Vec<FileMeta>,
    pkg_entries: &mut HashMap<String, String>,
    ts_aliases: &mut Vec<TsAlias>,
) {
    ts_aliases.extend(load_tsconfig_aliases(scan_root, repo_alias));

    let pkg_path = scan_root.join("package.json");
    if let Ok(raw) = fs::read_to_string(&pkg_path) {
        if let Ok(val) = serde_json::from_str::<serde_json::Value>(&raw) {
            if let Some(pkg_name) = val.get("name").and_then(|v| v.as_str()) {
                for cand in [
                    "src/index.ts",
                    "src/index.tsx",
                    "src/index.js",
                    "index.ts",
                    "index.js",
                ] {
                    if scan_root.join(cand).exists() {
                        let key = match repo_alias {
                            Some(a) => format!("{}:{}", a, cand),
                            None => cand.to_string(),
                        };
                        pkg_entries.insert(pkg_name.to_string(), key);
                        break;
                    }
                }
            }
        }
    }

    let skip_clone = skip_dirs.clone();
    for entry in WalkBuilder::new(scan_root)
        .hidden(true)
        .filter_entry(move |e| {
            let name = e.file_name().to_string_lossy();
            !skip_clone.contains(name.as_ref())
        })
        .build()
        .flatten()
    {
        if !entry.file_type().map(|t| t.is_file()).unwrap_or(false) {
            continue;
        }
        let path = entry.path();
        if !should_index_file(path) {
            continue;
        }
        let Ok(fs_meta) = fs::metadata(path) else {
            continue;
        };
        let len = fs_meta.len();
        if len > 512 * 1024 {
            continue;
        }
        let mtime = file_mtime_sec(&fs_meta);
        let abs_key = path.to_string_lossy().to_string();

        let rel = path
            .strip_prefix(scan_root)
            .unwrap_or(path)
            .to_string_lossy()
            .replace('\\', "/");
        let file_key = match repo_alias {
            Some(a) => format!("{}:{}", a, rel),
            None => rel,
        };

        if use_cache {
            if let Some(hit) = old_cache.entries.get(&abs_key) {
                if hit.len == len && hit.mtime_sec == mtime {
                    *cache_hits += 1;
                    new_cache.entries.insert(abs_key, hit.clone());
                    files_out.push(FileMeta {
                        file: file_key,
                        repo: repo_alias.map(|s| s.to_string()),
                        abs_path: path.to_path_buf(),
                        lang: hit.lang.clone(),
                        lines: hit.lines,
                        tokens: hit.tokens,
                        raw_imports: hit.raw_imports.clone(),
                        symbols: hit.symbols.clone(),
                    });
                    continue;
                }
            }
        }

        let Ok(content) = fs::read_to_string(path) else {
            continue;
        };
        if content.as_bytes().iter().take(1024).any(|&b| b == 0) {
            continue;
        }
        let Some((lang, imports, symbols)) = analyze_file(path, &content) else {
            continue;
        };
        let lines = content.lines().count();
        let tokens = estimate_tokens(&content);

        new_cache.entries.insert(
            abs_key,
            CachedFile {
                len,
                mtime_sec: mtime,
                lang: lang.clone(),
                lines,
                tokens,
                raw_imports: imports.clone(),
                symbols: symbols.clone(),
            },
        );

        files_out.push(FileMeta {
            file: file_key,
            repo: repo_alias.map(|s| s.to_string()),
            abs_path: path.to_path_buf(),
            lang,
            lines,
            tokens,
            raw_imports: imports,
            symbols,
        });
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
try { playwright = await import("playwright"); } catch {
  console.error("Run once: npm i -D playwright && npx playwright install chromium");
  process.exit(1);
}
const targetUrl = /^https?:\/\//i.test(input) ? input : pathToFileURL(path.resolve(input)).href;
const outDir = path.resolve("atlas");
fs.mkdirSync(outDir, { recursive: true });
const browser = await playwright.chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
await page.goto(targetUrl, { waitUntil: "networkidle" });
await page.waitForTimeout(300);
const report = await page.evaluate(() => {
  const vw = window.innerWidth;
  const brokenImages = Array.from(document.querySelectorAll("img"))
    .filter((i) => !i.complete || i.naturalWidth === 0)
    .map((i) => i.getAttribute("src")?.slice(0, 80) || "inline-img");
  return {
    viewport: { width: vw, height: window.innerHeight },
    horizontalOverflowPx: Math.max(0, document.documentElement.scrollWidth - vw),
    brokenImageCount: brokenImages.length,
    brokenImages: brokenImages.slice(0, 10),
  };
});
await page.screenshot({ path: path.join(outDir, "audit-screenshot.png"), fullPage: true });
fs.writeFileSync(path.join(outDir, "audit-report.json"), JSON.stringify(report, null, 2));
await browser.close();
console.log("Visual audit complete -> atlas/audit-report.json + atlas/audit-screenshot.png");
"##;
    fs::write(&script_path, script)?;
    Ok(script_path)
}

fn main() -> Result<(), Box<dyn std::error::Error>> {
    let cli = Cli::parse();
    let mut root = fs::canonicalize(&cli.path)?;

    if cli.init {
        match discover::run_init_wizard(&root, &cli.out, AI_GUIDE_CONTENT)? {
            Some(new_hub) => {
                root = fs::canonicalize(new_hub)?;
            }
            None => return Ok(()),
        }
    } else if cli.add_repo {
        if !discover::run_add_repo_wizard(&root)? {
            return Ok(());
        }
    }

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
        ui::print_success("Reset token telemetry.");
        return Ok(());
    }

    if cli.stats {
        ui::print_banner(env!("CARGO_PKG_VERSION"), "Token Telemetry");
        print_cumulative_stats(&out_dir);
        return Ok(());
    }

    if cli.undo {
        ui::print_banner(env!("CARGO_PKG_VERSION"), "Checkpoint Rollback");
        if let Err(err) = checkpoint::undo_last_patch(&out_dir) {
            ui::print_error(&err);
            std::process::exit(1);
        }
        return Ok(());
    }

    if cli.init_audit {
        let p = write_visual_audit_script(&out_dir)?;
        ui::print_success(&format!("Created visual audit script: {}", p.display()));
        return Ok(());
    }

    let cfg = AtlasConfig::load(&root);
    let mode_label = if cli.audit {
        "Loophole & Testing Auditor"
    } else if cfg.is_workspace() {
        "Multi-Repo Workspace"
    } else {
        "Single-Repo Engine"
    };

    if cli.watch {
        ui::print_banner(env!("CARGO_PKG_VERSION"), "Live Change Monitor");
        watch::run_watch(&root, &out_dir, &cfg)?;
        return Ok(());
    }

    if !cli.init && !cli.add_repo {
        ui::print_banner(env!("CARGO_PKG_VERSION"), mode_label);
    }

    let mut verify_failed = false;
    let has_focus = !cli.focus.is_empty() || cli.diff_focus;

    if let Some(patch_path) = &cli.apply {
        match patcher::apply_patch_file(&root, &out_dir, &cfg, patch_path, cli.dry_run) {
            Ok(res) => {
                let saved = res.full_rewrite_tokens.saturating_sub(res.patch_tokens);
                let pct = saved_pct(res.patch_tokens, res.full_rewrite_tokens);
                if !cli.dry_run {
                    let stats = record_token_run(
                        &out_dir,
                        "apply",
                        &patch_path.to_string_lossy(),
                        res.patch_tokens,
                        res.full_rewrite_tokens,
                    );
                    println!();
                    ui::print_box(
                        "PATCH RECEIPT",
                        &[
                            format!(
                                "Applied:        {} block(s) across {} file(s)",
                                res.blocks_applied, res.files_touched
                            ),
                            format!("Patch output:   ~{} tokens", format_num(res.patch_tokens)),
                            format!(
                                "Full rewrite:   ~{} tokens (avoided)",
                                format_num(res.full_rewrite_tokens)
                            ),
                            format!("Output saved:   ~{} tokens ({:.1}%)", format_num(saved), pct),
                            format!(
                                "Cumulative ({}): ~{} used | ~{} saved ({:.1}%)",
                                stats.total_runs,
                                format_num(stats.total_tokens_used),
                                format_num(stats.total_tokens_saved),
                                saved_pct(stats.total_tokens_used, stats.total_baseline_tokens)
                            ),
                        ],
                    );

                    if let Some(cmd) = &cli.verify {
                        if !run_verify_cmd(&root, &out_dir, "custom", cmd)? {
                            verify_failed = true;
                        }
                    } else if cfg.is_workspace() {
                        for alias in &res.touched_repos {
                            if let Some(rc) = cfg.repos.get(alias) {
                                if let Some(cmd) = &rc.verify_cmd {
                                    let repo_cwd = resolve_repo_path(&root, &rc.path);
                                    if !run_verify_cmd(&repo_cwd, &out_dir, alias, cmd)? {
                                        verify_failed = true;
                                    }
                                }
                            }
                        }
                    } else if let Some(cmd) = &cfg.verify_cmd {
                        if !run_verify_cmd(&root, &out_dir, "project", cmd)? {
                            verify_failed = true;
                        }
                    }
                } else {
                    ui::print_success(&format!(
                        "Dry-run PASSED: {} block(s) across {} file(s) matched cleanly.",
                        res.blocks_applied, res.files_touched
                    ));
                }
            }
            Err(err) => {
                let err_p = out_dir.join("LAST_ERROR.txt");
                let _ = fs::write(&err_p, &err);
                ui::print_error(&err);
                ui::log_file_change(
                    ChangeKind::Updated,
                    "atlas",
                    "atlas/LAST_ERROR.txt",
                    &format!("-> {}", collapse_home(&err_p)),
                );
                ui::print_output_banner(
                    "PATCH MISMATCH LOG",
                    &collapse_home(&err_p),
                    "(upload this file to AI)",
                );
                std::process::exit(1);
            }
        }
        if !cli.handoff && !has_focus && !cli.audit {
            if verify_failed {
                std::process::exit(1);
            }
            return Ok(());
        }
    } else if let Some(cmd) = &cli.verify {
        if !run_verify_cmd(&root, &out_dir, "verify", cmd)? {
            verify_failed = true;
        }
        if !cli.handoff && !has_focus && !cli.audit {
            if verify_failed {
                std::process::exit(1);
            }
            return Ok(());
        }
    }

    if !out_dir.join("AI_GUIDE.md").exists() {
        let _ = fs::write(out_dir.join("AI_GUIDE.md"), AI_GUIDE_CONTENT);
    }

    let project_name = cfg.project.clone().unwrap_or_else(|| {
        root.file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("project")
            .to_string()
    });

    let mut skip_dirs: HashSet<String> = [
        "node_modules", "target", ".next", ".astro", ".svelte-kit", ".nuxt", ".output",
        ".vercel", "vendor", "Pods", "dist", "build", "coverage", "__pycache__",
        ".venv", "venv", ".atlas", "atlas", ".git",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for extra in &cfg.ignore {
        skip_dirs.insert(extra.clone());
    }

    let scope_set: HashSet<String> = cli.scope.iter().cloned().collect();
    let old_cache = if cli.no_cache {
        ScanCache::default()
    } else {
        ScanCache::load(&out_dir)
    };
    let mut new_cache = ScanCache {
        version: 3,
        entries: HashMap::new(),
    };
    let mut cache_hits = 0usize;

    let sp = ui::spinner("Indexing polyglot AST & dependency graph...");
    let mut files: Vec<FileMeta> = Vec::new();
    let mut pkg_entries: HashMap<String, String> = HashMap::new();
    let mut ts_aliases: Vec<TsAlias> = Vec::new();

    if cfg.is_workspace() {
        for (alias, rc) in &cfg.repos {
            if !scope_set.is_empty() && !scope_set.contains(alias) {
                continue;
            }
            let repo_root = resolve_repo_path(&root, &rc.path);
            if repo_root.exists() {
                scan_directory(
                    &repo_root,
                    Some(alias.as_str()),
                    &skip_dirs,
                    !cli.no_cache,
                    &old_cache,
                    &mut new_cache,
                    &mut cache_hits,
                    &mut files,
                    &mut pkg_entries,
                    &mut ts_aliases,
                );
            } else {
                sp.suspend(|| {
                    ui::print_warn(&format!(
                        "Repo '{}' path not found: {}",
                        alias,
                        repo_root.display()
                    ));
                });
            }
        }
    } else {
        scan_directory(
            &root,
            None,
            &skip_dirs,
            !cli.no_cache,
            &old_cache,
            &mut new_cache,
            &mut cache_hits,
            &mut files,
            &mut pkg_entries,
            &mut ts_aliases,
        );
    }

    new_cache.save(&out_dir);
    files.sort_by(|a, b| a.file.cmp(&b.file));
    let total_repo_tokens: usize = files.iter().map(|f| f.tokens).sum();
    let all_files_set: HashSet<String> = files.iter().map(|f| f.file.clone()).collect();
    let meta_map: HashMap<String, &FileMeta> = files.iter().map(|f| (f.file.clone(), f)).collect();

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
            if let Some(target) = resolve_import(
                &f.file,
                &f.lang,
                spec,
                &all_files_set,
                &pkg_entries,
                &ts_aliases,
            ) {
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

    // If --audit requested, run Deep Loophole Auditor directly on the built graph
    if cli.audit {
        sp.finish_and_clear();
        let audit_refs: Vec<AuditFileRef<'_>> = files
            .iter()
            .map(|f| {
                let incoming = graph
                    .neighbors_directed(idx_map[&f.file], Direction::Incoming)
                    .count();
                AuditFileRef {
                    file: f.file.as_str(),
                    repo: f.repo.as_deref(),
                    abs_path: f.abs_path.as_path(),
                    lang: f.lang.as_str(),
                    lines: f.lines,
                    raw_imports: f.raw_imports.as_slice(),
                    incoming_callers: incoming,
                }
            })
            .collect();
        let crit = audit::run_audit(
            &root,
            &out_dir,
            &cfg,
            &audit_refs,
            &all_files_set,
            &pkg_entries,
            &ts_aliases,
            &cycles,
            cli.runtime,
            cli.url.as_deref(),
        )?;
        if crit > 0 || verify_failed {
            std::process::exit(1);
        }
        return Ok(());
    }

    let mut artifact_events: Vec<ArtifactEvent> = Vec::new();
    let project_tree = build_project_tree(&project_name, &cfg, &files, total_repo_tokens);
    let tree_tokens = estimate_tokens(&project_tree);
    write_tracked_artifact(&out_dir, "PROJECT_TREE.txt", &project_tree, &mut artifact_events)?;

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

    let mut workspace_map_tokens: Option<usize> = None;
    if cfg.is_workspace() {
        let mut wm = format!(
            "# WORKSPACE MAP: {}\n> Repos: {} | Indexed Files: {} | Total Raw Code: ~{} tok\n\n",
            project_name,
            cfg.repos.len(),
            files.len(),
            format_num(total_repo_tokens)
        );
        wm.push_str("| Alias | Role | Stack | Files | Est. Tokens | Path |\n");
        wm.push_str("| :--- | :--- | :--- | ---: | ---: | :--- |\n");
        for (alias, rc) in &cfg.repos {
            let rf: Vec<&FileMeta> = files
                .iter()
                .filter(|f| f.repo.as_deref() == Some(alias.as_str()))
                .collect();
            let rt: usize = rf.iter().map(|f| f.tokens).sum();
            let role = if rc.role == RepoRole::Readonly {
                "readonly"
            } else {
                "editable"
            };
            wm.push_str(&format!(
                "| `{}` | **{}** | {} | {} | ~{} | `{}` |\n",
                alias,
                role,
                rc.stack.as_deref().unwrap_or("-"),
                rf.len(),
                format_compact_tokens(rt),
                rc.path
            ));
        }
        if !cfg.rules.is_empty() {
            wm.push_str("\n## Locked Workspace Rules\n");
            for r in &cfg.rules {
                wm.push_str(&format!("- {}\n", r));
            }
        }
        if !hubs.is_empty() {
            wm.push_str("\n## Top Cross-Workspace Hubs\n");
            for (file, deg) in hubs.iter().take(10) {
                wm.push_str(&format!("- `{}` ({} callers)\n", file, deg));
            }
        }
        workspace_map_tokens = Some(estimate_tokens(&wm));
        write_tracked_artifact(&out_dir, "WORKSPACE_MAP.md", &wm, &mut artifact_events)?;
    }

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
    write_tracked_artifact(&out_dir, "DEPENDENCY_GRAPH.mmd", &mmd, &mut artifact_events)?;

    let json_out = GraphJson {
        project: project_name.clone(),
        mode: if cfg.is_workspace() {
            "workspace".to_string()
        } else {
            "single".to_string()
        },
        total_files: files.len(),
        total_edges: edges_out.len(),
        total_repo_tokens,
        circular_dependencies: cycles.clone(),
        nodes: files.clone(),
        edges: edges_out,
    };
    let graph_json_str = serde_json::to_string_pretty(&json_out)?;
    write_tracked_artifact(
        &out_dir,
        "DEPENDENCY_GRAPH.json",
        &graph_json_str,
        &mut artifact_events,
    )?;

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
    if !hubs.is_empty() {
        md_body.push_str("## Core Hubs\n");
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
            md_body.push_str(&format!("- `{}`\n", s.signature));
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
    write_tracked_artifact(&out_dir, "CODEBASE_ATLAS.md", &md, &mut artifact_events)?;

    let mut focus_targets: Vec<FocusSpec> = Vec::new();
    let fallback_lines = if cli.focus.len() == 1 && !cli.diff_focus {
        cli.lines.as_deref()
    } else {
        None
    };
    for raw in &cli.focus {
        match parse_focus_spec(raw, fallback_lines) {
            Ok(parsed) => focus_targets.push(parsed),
            Err(err) => {
                sp.finish_and_clear();
                ui::print_error(&err);
                std::process::exit(1);
            }
        }
    }
    if cli.diff_focus {
        let mut seen: HashSet<String> = focus_targets.iter().map(|t| t.file_key.clone()).collect();
        if cfg.is_workspace() {
            for (alias, rc) in &cfg.repos {
                let repo_root = resolve_repo_path(&root, &rc.path);
                for ch in get_git_changed_files(&repo_root, Some(alias.as_str())) {
                    if idx_map.contains_key(&ch) && seen.insert(ch.clone()) {
                        focus_targets.push(FocusSpec {
                            file_key: ch,
                            range: None,
                            symbol: None,
                        });
                    }
                }
            }
        } else {
            for ch in get_git_changed_files(&root, None) {
                if idx_map.contains_key(&ch) && seen.insert(ch.clone()) {
                    focus_targets.push(FocusSpec {
                        file_key: ch,
                        range: None,
                        symbol: None,
                    });
                }
            }
        }
    }

    let mut focus_slice_content: Option<String> = None;
    let mut focus_tokens: Option<usize> = None;

    if !focus_targets.is_empty() {
        let target_set: HashSet<String> =
            focus_targets.iter().map(|t| t.file_key.clone()).collect();
        let mut slice_body = String::new();
        let mut upstream_deps: BTreeMap<String, ()> = BTreeMap::new();
        let mut direct_callers: BTreeMap<String, ()> = BTreeMap::new();
        let mut blast_radius: BTreeMap<String, ()> = BTreeMap::new();
        let mut found_any = false;

        slice_body.push_str(if cli.skeleton {
            "## 1. TARGET SKELETONS (Low-Token AST Overview)\n\n"
        } else {
            "## 1. TARGET CODE\n\n"
        });

        for spec in &focus_targets {
            let Some(&target_idx) = idx_map.get(&spec.file_key) else {
                sp.suspend(|| {
                    ui::print_warn(&format!(
                        "Focus target not in indexed graph: {}",
                        spec.file_key
                    ));
                });
                continue;
            };
            found_any = true;
            let meta = meta_map[&spec.file_key];
            let full_code = fs::read_to_string(&meta.abs_path).unwrap_or_default();
            let all_lines: Vec<&str> = full_code.lines().collect();
            let total_lines = all_lines.len();

            let (label, code_body) = if cli.skeleton {
                (
                    format!("`{}` [SKELETON of {} lines]", spec.file_key, total_lines),
                    extract_skeleton(&full_code, &meta.lang, &meta.symbols),
                )
            } else if let Some(sym_q) = &spec.symbol {
                if let Some((sym_label, sym_code)) =
                    extract_symbol_slice(&full_code, &meta.symbols, sym_q)
                {
                    (format!("`{}` {}", spec.file_key, sym_label), sym_code)
                } else {
                    sp.suspend(|| {
                        ui::print_warn(&format!(
                            "Symbol '{}' not found in '{}' — falling back to skeleton.",
                            sym_q, spec.file_key
                        ));
                    });
                    (
                        format!("`{}` [SKELETON — #{} not found]", spec.file_key, sym_q),
                        extract_skeleton(&full_code, &meta.lang, &meta.symbols),
                    )
                }
            } else if let Some((start, end)) = spec.range {
                if total_lines == 0 {
                    (format!("`{}` (empty)", spec.file_key), String::new())
                } else {
                    let s = start.min(total_lines);
                    let e = end.min(total_lines);
                    (
                        format!("`{}` (Lines {}-{} of {})", spec.file_key, s, e, total_lines),
                        all_lines[s - 1..e].join("\n"),
                    )
                }
            } else {
                (
                    format!("`{}` ({} lines)", spec.file_key, total_lines),
                    full_code,
                )
            };

            let chunk_tok = estimate_tokens(&code_body);
            slice_body.push_str(&format!(
                "### {} [~{}]\n{}{}\n{}\n{}\n\n",
                label,
                format_compact_tokens(chunk_tok),
                FENCE,
                meta.lang,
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
                            slice_body.push_str(&format!("- `{}`\n", sym.signature));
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
            let slice = format!(
                "# SURGICAL FOCUS SLICE ({})\n> Project: {} | Slice: ~{} tok vs Full Repo: ~{} tok ({:.1}% saved)\n\n{}",
                if cli.skeleton { "SKELETON" } else { "CODE" },
                project_name,
                format_num(approx_slice_tok),
                format_num(total_repo_tokens),
                saved_pct(approx_slice_tok, total_repo_tokens),
                slice_body
            );
            let tok = estimate_tokens(&slice);
            write_tracked_artifact(&out_dir, "FOCUS_SLICE.md", &slice, &mut artifact_events)?;
            focus_tokens = Some(tok);
            focus_slice_content = Some(slice);
        }
    }

    let mut handoff_tokens: Option<usize> = None;
    if cli.handoff {
        let mut h_body = String::new();
        h_body.push_str("## COMPACT AI DRIVER PROTOCOL\n");
        h_body.push_str("- Never rewrite full files. Output 1–3 file surgical patches in ONE bash block targeting `atlas/PATCH.md` + `code-atlas --apply atlas/PATCH.md`.\n");
        h_body.push_str("- Use `--skeleton` first for files > 200L, then `#Symbol` or `:START-END`. Use `--audit` for loopholes, `--undo` to rollback. Never patch `readonly` repos.\n\n");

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
                        "## LAST ERROR\n{}text\n{}\n{}\n\n",
                        FENCE,
                        err_txt.trim(),
                        FENCE
                    ));
                }
            }
        }

        if !cfg.is_workspace() {
            let gs = run_git(&root, &["status", "-s"]);
            if gs != "N/A" {
                h_body.push_str(&format!("## GIT STATUS\n{}text\n{}\n{}\n\n", FENCE, gs, FENCE));
            }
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
        write_tracked_artifact(&out_dir, "HANDOFF.md", &h, &mut artifact_events)?;
        handoff_tokens = Some(tok);
    }

    sp.finish_and_clear();

    let (primary_mode, primary_artifact, primary_tokens) = if let Some(ht) = handoff_tokens {
        ("handoff", "atlas/HANDOFF.md", ht)
    } else if let Some(ft) = focus_tokens {
        (
            if cli.skeleton { "skeleton" } else { "focus" },
            "atlas/FOCUS_SLICE.md",
            ft,
        )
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

    ui::print_section(&format!(
        "Live Atlas Updates ({}/{} cached)",
        cache_hits,
        files.len()
    ));
    let mut unchanged_cnt = 0usize;
    for ev in &artifact_events {
        if ev.kind == ChangeKind::Same {
            unchanged_cnt += 1;
        } else {
            ui::log_file_change(ev.kind, "atlas", &ev.name, &ev.detail);
        }
    }
    if unchanged_cnt > 0 {
        ui::print_info(&format!("{} atlas file(s) unchanged", unchanged_cnt));
    }
    println!();

    let mut receipt = vec![
        format!(
            "Workspace:        {} ({} files, {} links)",
            project_name,
            files.len(),
            json_out.total_edges
        ),
        format!("Full Raw Code:    ~{} tokens", format_num(total_repo_tokens)),
    ];
    if let Some(wt) = workspace_map_tokens {
        receipt.push(format!(
            "WORKSPACE_MAP.md: ~{} tokens ({:.1}% saved)",
            format_num(wt),
            saved_pct(wt, total_repo_tokens)
        ));
    }
    receipt.push(format!(
        "PROJECT_TREE.txt: ~{} tokens ({:.1}% saved)",
        format_num(tree_tokens),
        saved_pct(tree_tokens, total_repo_tokens)
    ));
    receipt.push(format!(
        "CODEBASE_ATLAS:   ~{} tokens ({:.1}% saved)",
        format_num(atlas_tokens),
        saved_pct(atlas_tokens, total_repo_tokens)
    ));
    if let Some(ft) = focus_tokens {
        receipt.push(format!(
            "FOCUS_SLICE.md:   ~{} tokens ({:.1}% saved)",
            format_num(ft),
            saved_pct(ft, total_repo_tokens)
        ));
    }
    if let Some(ht) = handoff_tokens {
        receipt.push(format!(
            "HANDOFF.md:       ~{} tokens ({:.1}% saved)",
            format_num(ht),
            saved_pct(ht, total_repo_tokens)
        ));
    }
    receipt.push(format!(
        "Cumulative ({}):   ~{} used | ~{} saved ({:.1}%)",
        stats.total_runs,
        format_num(stats.total_tokens_used),
        format_num(stats.total_tokens_saved),
        saved_pct(stats.total_tokens_used, stats.total_baseline_tokens)
    ));
    receipt.push(format!("Output dir:       {}", collapse_home(&out_dir)));

    ui::print_box("TOKEN RECEIPT", &receipt);

    let primary_dest = out_dir.join(primary_artifact.trim_start_matches("atlas/"));
    ui::print_output_banner(
        "OUTPUT READY FOR AI",
        &collapse_home(&primary_dest),
        &format!(
            "(~{} tok | mode: {})",
            format_num(primary_tokens),
            primary_mode
        ),
    );

    if let Some(check_tok) = handoff_tokens.or(focus_tokens) {
        if check_tok > cli.budget {
            ui::print_warn(&format!(
                "Budget Alert: {} is ~{} tokens (budget: {}). Use --skeleton or #Symbol / :START-END.",
                primary_artifact,
                format_num(check_tok),
                format_num(cli.budget)
            ));
        }
    }

    if verify_failed {
        std::process::exit(1);
    }
    Ok(())
}
