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
use tree_sitter::{Node, Parser as TsParser};

const FENCE: &str = "\x60\x60\x60";

#[derive(ClapParser, Debug)]
#[command(
    name = "code-atlas",
    version,
    about = "Deterministic AST Codebase Atlas, Surgical Slicer & AI Patch Bridge"
)]
struct Cli {
    /// Project root directory to scan
    #[arg(short, long, default_value = ".")]
    path: PathBuf,

    /// Output folder for generated files
    #[arg(short, long, default_value = "atlas")]
    out: PathBuf,

    /// Relative file path to build a surgical blast-radius slice
    #[arg(short, long)]
    focus: Option<String>,

    /// Optional line range for --focus (e.g. 120:180) to avoid dumping full large files
    #[arg(long)]
    lines: Option<String>,

    /// Maximum AST symbols per file in CODEBASE_ATLAS.md
    #[arg(long, default_value_t = 12)]
    max_symbols: usize,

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
    circular_dependencies: Vec<Vec<String>>,
    nodes: Vec<FileMeta>,
    edges: Vec<EdgeInfo>,
}

struct PatchBlock {
    file: String,
    search: String,
    replace: String,
}

enum TreeEntry {
    Dir(BTreeMap<String, TreeEntry>),
    File(usize),
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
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

fn insert_tree(node: &mut BTreeMap<String, TreeEntry>, parts: &[&str], lines: usize) {
    if parts.is_empty() {
        return;
    }
    if parts.len() == 1 {
        node.insert(parts[0].to_string(), TreeEntry::File(lines));
        return;
    }
    let entry = node
        .entry(parts[0].to_string())
        .or_insert_with(|| TreeEntry::Dir(BTreeMap::new()));
    if let TreeEntry::Dir(children) = entry {
        insert_tree(children, &parts[1..], lines);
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
            TreeEntry::File(lines) => {
                out.push_str(&format!("{}{}{} ({}L)\n", prefix, branch, name, lines));
            }
        }
    }
}

fn build_project_tree(project_name: &str, files: &[FileMeta]) -> String {
    let mut root_map: BTreeMap<String, TreeEntry> = BTreeMap::new();
    for f in files {
        let parts: Vec<&str> = f.file.split('/').filter(|s| !s.is_empty()).collect();
        insert_tree(&mut root_map, &parts, f.lines);
    }
    let mut out = format!("{}/\n", project_name);
    render_tree(&root_map, "", &mut out);
    out
}

fn parse_line_range(spec: &str) -> Result<(usize, usize), String> {
    let sep = if spec.contains(':') { ':' } else { '-' };
    let parts: Vec<&str> = spec.split(sep).collect();
    if parts.len() != 2 {
        return Err(format!(
            "Invalid --lines format '{}'. Use START:END (e.g. --lines 120:180).",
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

fn write_ai_guide(out_dir: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
    let guide_path = out_dir.join("AI_GUIDE.md");
    let content = format!(
        "# Code Atlas — AI Operating Manual\n\n\
You are working inside a repository indexed by `code-atlas` (a deterministic Rust AST & dependency mapper).\n\
Follow this protocol strictly to minimize token usage and prevent broken edits.\n\n\
## 1. Cold-Start Protocol (If You Are New to This Project)\n\n\
If this is a fresh chat and you know nothing about the repo yet, DO NOT ask for raw source files blindly.\n\
1. **Inspect Folder & File Tree First:** Read `atlas/PROJECT_TREE.txt` and `.atlas.json` (locked rules + `verify_cmd`).\n\
2. **Read the Architectural Map:** Read `atlas/CODEBASE_ATLAS.md` for AST symbols, hub files, and dependency links.\n\
3. **Slice Only What You Need:** Read `atlas/FOCUS_SLICE.md` or `atlas/HANDOFF.md`. For files >250 lines, request only the needed line range (`code-atlas --focus <file> --lines START:END --handoff`).\n\
4. **Check Blast Radius:** Inspect Direct Callers & Transitive Blast Radius before changing any exported type or signature.\n\n\
## 2. Exact `atlas/` Directory Structure\n\n\
{f}text\n\
<project-root>/\n\
├── .atlas.json                  # Config: project, verify_cmd, locked rules, custom ignores\n\
└── atlas/\n\
    ├── AI_GUIDE.md              # This operating manual\n\
    ├── PROJECT_TREE.txt         # Ultra-compact folder/file tree with line counts\n\
    ├── CODEBASE_ATLAS.md        # Module map, AST symbols, hubs, cycles, recent git log\n\
    ├── DEPENDENCY_GRAPH.json    # Machine-readable nodes, imports, edges, cycles\n\
    ├── DEPENDENCY_GRAPH.mmd     # Mermaid flowchart of internal dependencies\n\
    ├── FOCUS_SLICE.md           # Target file (or --lines slice) + contracts + blast radius\n\
    ├── HANDOFF.md               # Fresh-chat bundle (protocol + rules + errors + tree + slice)\n\
    ├── PATCH.md                 # AI SEARCH/REPLACE blocks input for --apply\n\
    ├── LAST_ERROR.txt           # Last 60 lines of failed --verify command\n\
    ├── visual-audit.mjs         # Playwright layout audit script (--init-audit)\n\
    ├── audit-report.json        # Overflow & broken-image metrics JSON\n\
    └── audit-screenshot.png     # Single lightweight full-page PNG\n\
{f}\n\n\
## 3. Mandatory Output Format (1-Paste Terminal Patch Only)\n\n\
- NEVER rewrite full source files.\n\
- ALWAYS wrap all surgical SEARCH/REPLACE blocks in ONE copy-pasteable bash command that writes `atlas/PATCH.md` and runs `code-atlas --apply atlas/PATCH.md`:\n\n\
{f}bash\n\
mkdir -p atlas && cat << 'ATLAS_PATCH_EOF' > atlas/PATCH.md\n\
FILE: src/example.ts\n\
<<<<<<< SEARCH\n\
exact existing lines (include 2 unchanged lines for uniqueness)\n\
=======\n\
updated lines\n\
>>>>>>> REPLACE\n\
ATLAS_PATCH_EOF\n\
code-atlas --apply atlas/PATCH.md\n\
{f}\n\n\
- Relative paths only. Each SEARCH block must match exactly once (atomic apply).\n\
- Leave SEARCH empty to create a brand-new file.\n\
- Keep explanations short (2-4 bullets); rely on `atlas/LAST_ERROR.txt` and `atlas/audit-report.json` instead of full logs or videos.\n",
        f = FENCE
    );
    fs::write(&guide_path, content)?;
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

fn apply_patch_file(root: &Path, patch_path: &Path) -> Result<(usize, usize), String> {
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
    for rel in &touched {
        let target = root.join(rel);
        if let Some(parent) = target.parent() {
            fs::create_dir_all(parent).map_err(|e| e.to_string())?;
        }
        fs::write(&target, &staged[rel]).map_err(|e| e.to_string())?;
        println!("Patched: {}", rel);
    }

    Ok((touched.len(), blocks.len()))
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
            "Verify FAILED (saved compact log to {}):\n{}",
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
            symbols.push(format!("L{}: {}", line_no, truncate(first_line, 160)));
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
            symbols.push(format!("L{}: {}", line_no, truncate(first_line, 160)));
        } else if kind == "lexical_declaration"
            && node.parent().map(|p| p.kind()) == Some("export_statement")
        {
            symbols.push(format!("L{}: export {}", line_no, truncate(first_line, 155)));
        } else if kind == "variable_declarator"
            && first_line.contains("=>")
            && node
                .parent()
                .and_then(|p| p.parent())
                .map(|gp| gp.kind())
                != Some("export_statement")
        {
            symbols.push(format!("L{}: const {}", line_no, truncate(first_line, 155)));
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
    if let Some(patch_path) = &cli.apply {
        match apply_patch_file(&root, patch_path) {
            Ok((file_count, block_count)) => {
                println!(
                    "Applied {} surgical patch block(s) across {} file(s).",
                    block_count, file_count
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
        if !cli.handoff && cli.focus.is_none() {
            if verify_failed {
                std::process::exit(1);
            }
            return Ok(());
        }
    } else if let Some(cmd) = &cli.verify {
        if !run_verify_cmd(&root, &out_dir, cmd)? {
            verify_failed = true;
        }
        if !cli.handoff && cli.focus.is_none() {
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
            raw_imports: imports,
            symbols,
        });
    }

    files.sort_by(|a, b| a.file.cmp(&b.file));
    let all_files_set: HashSet<String> = files.iter().map(|f| f.file.clone()).collect();
    let meta_map: HashMap<String, &FileMeta> =
        files.iter().map(|f| (f.file.clone(), f)).collect();

    let project_tree = build_project_tree(&project_name, &files);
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
        circular_dependencies: cycles.clone(),
        nodes: files.clone(),
        edges: edges_out,
    };
    fs::write(
        out_dir.join("DEPENDENCY_GRAPH.json"),
        serde_json::to_string_pretty(&json_out)?,
    )?;

    let mut md = format!(
        "# CODEBASE ATLAS: {}\nFiles Indexed: {} | Internal Dependency Links: {}\n\n",
        project_name,
        files.len(),
        json_out.total_edges
    );

    if !cfg.rules.is_empty() {
        md.push_str("## Locked Project Rules (.atlas.json)\n");
        for r in &cfg.rules {
            md.push_str(&format!("- {}\n", r));
        }
        md.push('\n');
    }

    md.push_str(&format!(
        "## Project Folder Tree\n{}text\n{}{}\n\n",
        FENCE,
        project_tree.trim_end(),
        format!("\n{}", FENCE)
    ));

    md.push_str(&format!(
        "## Recent Git Activity\n{}text\n{}\n{}\n\n",
        FENCE,
        run_git(&root, &["log", "-n", "5", "--oneline"]),
        FENCE
    ));

    if !hubs.is_empty() {
        md.push_str("## Core Hub Files (High Impact - Edit Carefully)\n");
        for (file, deg) in hubs.iter().take(10) {
            md.push_str(&format!("- `{}` — imported by **{}** files\n", file, deg));
        }
        md.push('\n');
    }

    if !cycles.is_empty() {
        md.push_str("## Circular Dependencies Detected\n");
        for c in &cycles {
            md.push_str(&format!("- {}\n", c.join(" <-> ")));
        }
        md.push('\n');
    }

    md.push_str("## Module Map & AST Contracts\n");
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

        md.push_str(&format!("### `{}` ({} lines)\n", f.file, f.lines));
        md.push_str(&format!(
            "- **Depends on:** {}\n",
            if deps.is_empty() {
                "None".to_string()
            } else {
                deps.iter()
                    .map(|d| format!("`{}`", d))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ));
        md.push_str(&format!(
            "- **Used by:** {}\n",
            if callers.is_empty() {
                "None".to_string()
            } else {
                callers
                    .iter()
                    .map(|c| format!("`{}`", c))
                    .collect::<Vec<_>>()
                    .join(", ")
            }
        ));
        md.push_str("- **AST Symbols:**\n");
        if f.symbols.is_empty() {
            md.push_str("  - None\n");
        } else {
            for s in f.symbols.iter().take(cli.max_symbols) {
                md.push_str(&format!("  - `{}`\n", s));
            }
        }
        md.push('\n');
    }
    fs::write(out_dir.join("CODEBASE_ATLAS.md"), md)?;

    let mut focus_slice_content: Option<String> = None;
    if let Some(focus_raw) = &cli.focus {
        let focus_rel = focus_raw
            .replace('\\', "/")
            .trim_start_matches("./")
            .to_string();
        if let Some(&target_idx) = idx_map.get(&focus_rel) {
            let full_code = fs::read_to_string(root.join(&focus_rel)).unwrap_or_default();
            let all_lines: Vec<&str> = full_code.lines().collect();
            let total_lines = all_lines.len();

            let (code_heading, code_body) = if let Some(spec) = &cli.lines {
                match parse_line_range(spec) {
                    Ok((start, end)) => {
                        if total_lines == 0 {
                            ("1. TARGET FILE SLICE (empty file)".to_string(), String::new())
                        } else {
                            let s = start.min(total_lines);
                            let e = end.min(total_lines);
                            (
                                format!("1. TARGET FILE SLICE (Lines {}-{} of {})", s, e, total_lines),
                                all_lines[s - 1..e].join("\n"),
                            )
                        }
                    }
                    Err(err) => {
                        eprintln!("{}", err);
                        std::process::exit(1);
                    }
                }
            } else {
                (
                    format!("1. TARGET FILE FULL CODE ({} lines)", total_lines),
                    full_code,
                )
            };

            let direct_deps: Vec<String> = graph
                .neighbors_directed(target_idx, Direction::Outgoing)
                .map(|n| graph[n].clone())
                .collect();
            let direct_callers: Vec<String> = graph
                .neighbors_directed(target_idx, Direction::Incoming)
                .map(|n| graph[n].clone())
                .collect();
            let blast_radius = transitive_callers(&graph, target_idx);

            let mut slice = format!(
                "# SURGICAL FOCUS SLICE: `{}`\nProject: {}\n\n",
                focus_rel, project_name
            );
            slice.push_str(&format!(
                "## {}\n{}{}\n{}\n{}\n\n",
                code_heading, FENCE, meta_map[&focus_rel].lang, code_body, FENCE
            ));
            slice.push_str("## 2. UPSTREAM DEPENDENCIES (Contracts Only)\n");
            for d in &direct_deps {
                slice.push_str(&format!("### `{}`\n", d));
                if let Some(m) = meta_map.get(d) {
                    for sym in m.symbols.iter().take(cli.max_symbols) {
                        slice.push_str(&format!("- `{}`\n", sym));
                    }
                }
            }
            slice.push_str("\n## 3. DIRECT CALLERS (Must Not Break)\n");
            for c in &direct_callers {
                slice.push_str(&format!("- `{}`\n", c));
            }
            slice.push_str(&format!(
                "\n## 4. FULL TRANSITIVE BLAST RADIUS ({} files)\n",
                blast_radius.len()
            ));
            for b in &blast_radius {
                slice.push_str(&format!("- `{}`\n", b));
            }
            fs::write(out_dir.join("FOCUS_SLICE.md"), &slice)?;
            println!(
                "Generated surgical slice: {}",
                out_dir.join("FOCUS_SLICE.md").display()
            );
            focus_slice_content = Some(slice);
        } else {
            eprintln!("Focus file not found in indexed graph: {}", focus_rel);
        }
    }

    if cli.handoff {
        let mut h = format!("# FRESH CHAT HANDOFF: {}\n\n", project_name);
        h.push_str("## STRICT AI OUTPUT PROTOCOL (FOLLOW EXACTLY)\n");
        h.push_str("- Cold-start rule: use the Project Folder Tree below first; never ask for full files when a line range (`--lines START:END`) is enough.\n");
        h.push_str("- NEVER rewrite full source files. Output ONLY surgical SEARCH/REPLACE blocks.\n");
        h.push_str("- Wrap all patch blocks inside ONE ready-to-run bash command so the user pastes once in terminal to write `atlas/PATCH.md` and auto-apply:\n");
        h.push_str(&format!(
            "{}bash\nmkdir -p atlas && cat << 'ATLAS_PATCH_EOF' > atlas/PATCH.md\nFILE: path/to/file.ts\n<<<<<<< SEARCH\nexact existing lines (include 2 unchanged lines for uniqueness)\n=======\nupdated lines\n>>>>>>> REPLACE\nATLAS_PATCH_EOF\ncode-atlas --apply atlas/PATCH.md\n{}\n",
            FENCE, FENCE
        ));
        h.push_str("- Leave SEARCH empty to create a new file. Full tool guide: `atlas/AI_GUIDE.md`.\n\n");

        if !cfg.rules.is_empty() {
            h.push_str("## LOCKED PROJECT RULES\n");
            for r in &cfg.rules {
                h.push_str(&format!("- {}\n", r));
            }
            h.push('\n');
        }

        let err_path = out_dir.join("LAST_ERROR.txt");
        if err_path.exists() {
            if let Ok(err_txt) = fs::read_to_string(&err_path) {
                if !err_txt.trim().is_empty() {
                    h.push_str(&format!(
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
                    h.push_str(&format!(
                        "## LATEST VISUAL AUDIT REPORT (atlas/audit-report.json)\n{}json\n{}\n{}\n\n",
                        FENCE,
                        audit_txt.trim(),
                        FENCE
                    ));
                }
            }
        }

        h.push_str(&format!(
            "## WORKING TREE STATUS\n{}text\n{}\n---\n{}\n{}\n\n",
            FENCE,
            run_git(&root, &["status", "-s"]),
            run_git(&root, &["diff", "--stat"]),
            FENCE
        ));

        h.push_str(&format!(
            "## COMPACT PROJECT TREE ({} files, {} links)\n{}text\n{}\n{}\n\n",
            files.len(),
            json_out.total_edges,
            FENCE,
            project_tree.trim_end(),
            FENCE
        ));

        if let Some(slice) = focus_slice_content {
            h.push_str("---\n\n");
            h.push_str(&slice);
        }

        fs::write(out_dir.join("HANDOFF.md"), h)?;
        println!(
            "Generated fresh-chat handoff: {}",
            out_dir.join("HANDOFF.md").display()
        );
    }

    println!(
        "Code Atlas v1.3 complete: {} files, {} links -> {}",
        files.len(),
        json_out.total_edges,
        out_dir.display()
    );

    if verify_failed {
        std::process::exit(1);
    }
    Ok(())
}
