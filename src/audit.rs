use crate::config::{collapse_home, resolve_repo_path, AtlasConfig, RepoRole};
use crate::parser::{resolve_import, TsAlias};
use crate::telemetry::{estimate_tokens, format_num};
use crate::ui::{self, ChangeKind, Severity};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

pub struct AuditFileRef<'a> {
    pub file: &'a str,
    pub repo: Option<&'a str>,
    pub abs_path: &'a Path,
    pub lang: &'a str,
    pub lines: usize,
    pub raw_imports: &'a [String],
    pub incoming_callers: usize,
}

pub struct AuditFinding {
    pub severity: Severity,
    pub category: String,
    pub file: String,
    pub line: usize,
    pub message: String,
    pub fix_hint: String,
}

fn is_test_or_sample(path: &str) -> bool {
    let low = path.to_lowercase();
    low.contains(".test.")
        || low.contains(".spec.")
        || low.contains("__tests__")
        || low.contains("/test/")
        || low.contains("/tests/")
        || low.contains("mock")
        || low.contains("fixture")
        || low.contains("example")
}

fn collect_env_keys(repo_root: &Path) -> Option<HashSet<String>> {
    let mut keys = HashSet::new();
    let mut found_file = false;
    for name in [".env", ".env.local", ".env.example", ".env.sample"] {
        let p = repo_root.join(name);
        if let Ok(raw) = fs::read_to_string(&p) {
            found_file = true;
            for line in raw.lines() {
                let t = line.trim();
                if t.is_empty() || t.starts_with('#') {
                    continue;
                }
                if let Some((k, _)) = t.split_once('=') {
                    let clean = k.trim().trim_start_matches("export ").trim();
                    if !clean.is_empty() {
                        keys.insert(clean.to_string());
                    }
                }
            }
        }
    }
    if found_file {
        Some(keys)
    } else {
        None
    }
}

fn extract_env_refs(line: &str) -> Vec<String> {
    let mut out = Vec::new();
    for needle in ["process.env.", "import.meta.env."] {
        let mut rest = line;
        while let Some(pos) = rest.find(needle) {
            let after = &rest[pos + needle.len()..];
            let key: String = after
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == '_')
                .collect();
            if !key.is_empty()
                && key.chars().all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
                && !matches!(
                    key.as_str(),
                    "NODE_ENV" | "MODE" | "DEV" | "PROD" | "SSR" | "BASE_URL" | "CI" | "PORT" | "HOST" | "HOME" | "PATH" | "PWD"
                )
            {
                out.push(key);
            }
            rest = after;
        }
    }
    out
}

fn relative_asset_exists(abs_file: &Path, spec: &str) -> bool {
    let clean = spec.split('?').next().unwrap_or(spec);
    let Some(parent) = abs_file.parent() else {
        return false;
    };
    let suffixes = [
        "", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".d.ts", ".astro", ".vue",
        ".svelte", ".css", ".scss", ".json", ".mdx", ".md", "/index.ts", "/index.tsx",
        "/index.js", "/index.jsx",
    ];
    for suf in suffixes {
        if parent.join(format!("{}{}", clean, suf)).exists() {
            return true;
        }
    }
    false
}

fn run_non_interactive_cmd(cwd: &Path, cmd: &str) -> (bool, String) {
    let output = if cfg!(target_os = "windows") {
        Command::new("cmd")
            .args(["/C", cmd])
            .env("CI", "1")
            .stdin(Stdio::null())
            .current_dir(cwd)
            .output()
    } else {
        Command::new("sh")
            .args(["-c", cmd])
            .env("CI", "1")
            .stdin(Stdio::null())
            .current_dir(cwd)
            .output()
    };

    match output {
        Ok(o) => {
            let stdout = String::from_utf8_lossy(&o.stdout);
            let stderr = String::from_utf8_lossy(&o.stderr);
            let combined = format!("{}\n{}", stdout.trim(), stderr.trim());
            let lines: Vec<&str> = combined
                .lines()
                .filter(|l| !l.trim().is_empty())
                .collect();
            let tail = lines[lines.len().saturating_sub(25)..].join("\n");
            (o.status.success(), tail)
        }
        Err(e) => (false, format!("Failed to spawn '{}': {}", cmd, e)),
    }
}

fn run_playwright_url_probe(out_dir: &Path, url: &str) -> Vec<AuditFinding> {
    let mut findings = Vec::new();
    let probe_path = out_dir.join("runtime-probe.mjs");
    let script = r##"import { pathToFileURL } from "node:url";
const target = process.argv[2];
let pw;
try { pw = await import("playwright"); } catch {
  console.log(JSON.stringify({ skipped: true, reason: "playwright not installed in node_modules" }));
  process.exit(0);
}
const browser = await pw.chromium.launch();
const page = await browser.newPage({ viewport: { width: 1440, height: 900 } });
const pageErrors = [];
const consoleErrors = [];
const failedRequests = [];
page.on("pageerror", (e) => pageErrors.push(String(e)));
page.on("console", (m) => { if (m.type() === "error") consoleErrors.push(m.text()); });
page.on("response", (r) => { if (r.status() >= 400) failedRequests.push(`${r.status()} ${r.url()}`); });
try {
  await page.goto(target, { waitUntil: "networkidle", timeout: 15000 });
  await page.waitForTimeout(400);
} catch (e) {
  pageErrors.push("Navigation failed: " + String(e));
}
const dom = await page.evaluate(() => {
  const vw = window.innerWidth;
  const brokenImgs = Array.from(document.querySelectorAll("img"))
    .filter((i) => !i.complete || i.naturalWidth === 0)
    .map((i) => i.getAttribute("src") || "img");
  return {
    overflowPx: Math.max(0, document.documentElement.scrollWidth - vw),
    brokenImgs: brokenImgs.slice(0, 8),
  };
}).catch(() => ({ overflowPx: 0, brokenImgs: [] }));
await browser.close();
console.log(JSON.stringify({ skipped: false, pageErrors, consoleErrors, failedRequests, dom }));
"##;
    let _ = fs::write(&probe_path, script);

    let sp = ui::spinner(&format!("Probing live URL in headless browser: {}", url));
    let cmd = format!("node \"{}\" \"{}\"", probe_path.display(), url);
    let (_, out) = run_non_interactive_cmd(out_dir.parent().unwrap_or(out_dir), &cmd);
    sp.finish_and_clear();

    let json_line = out.lines().rev().find(|l| l.trim().starts_with('{'));
    let Some(raw_json) = json_line else {
        findings.push(AuditFinding {
            severity: Severity::Medium,
            category: "runtime".to_string(),
            file: url.to_string(),
            line: 0,
            message: "Browser probe did not return structured JSON output.".to_string(),
            fix_hint: "Install Playwright (`npm i -D playwright && npx playwright install chromium`) to enable live URL runtime probing.".to_string(),
        });
        return findings;
    };

    if let Ok(v) = serde_json::from_str::<serde_json::Value>(raw_json) {
        if v.get("skipped").and_then(|b| b.as_bool()).unwrap_or(false) {
            ui::print_warn("Browser probe skipped (Playwright not found in local node_modules).");
            return findings;
        }
        if let Some(errs) = v.get("pageErrors").and_then(|a| a.as_array()) {
            for e in errs.iter().take(10) {
                findings.push(AuditFinding {
                    severity: Severity::Critical,
                    category: "browser".to_string(),
                    file: url.to_string(),
                    line: 0,
                    message: format!("Uncaught page error: {}", e.as_str().unwrap_or("")),
                    fix_hint: "Fix runtime exception before shipping.".to_string(),
                });
            }
        }
        if let Some(errs) = v.get("consoleErrors").and_then(|a| a.as_array()) {
            for e in errs.iter().take(10) {
                findings.push(AuditFinding {
                    severity: Severity::High,
                    category: "browser".to_string(),
                    file: url.to_string(),
                    line: 0,
                    message: format!("Console error: {}", e.as_str().unwrap_or("")),
                    fix_hint: "Inspect browser console error and missing resource/API calls.".to_string(),
                });
            }
        }
        if let Some(reqs) = v.get("failedRequests").and_then(|a| a.as_array()) {
            for r in reqs.iter().take(10) {
                findings.push(AuditFinding {
                    severity: Severity::High,
                    category: "network".to_string(),
                    file: url.to_string(),
                    line: 0,
                    message: format!("Failed HTTP request: {}", r.as_str().unwrap_or("")),
                    fix_hint: "Check broken endpoint, CORS, or missing static asset.".to_string(),
                });
            }
        }
        if let Some(ov) = v.pointer("/dom/overflowPx").and_then(|n| n.as_u64()) {
            if ov > 2 {
                findings.push(AuditFinding {
                    severity: Severity::Medium,
                    category: "layout".to_string(),
                    file: url.to_string(),
                    line: 0,
                    message: format!("Horizontal overflow detected at 1440px viewport (+{}px).", ov),
                    fix_hint: "Check wide child elements or add responsive constraints.".to_string(),
                });
            }
        }
        if let Some(imgs) = v.pointer("/dom/brokenImgs").and_then(|a| a.as_array()) {
            if !imgs.is_empty() {
                findings.push(AuditFinding {
                    severity: Severity::Medium,
                    category: "assets".to_string(),
                    file: url.to_string(),
                    line: 0,
                    message: format!("{} broken <img> tag(s) detected on page.", imgs.len()),
                    fix_hint: "Verify image paths and fallback handling.".to_string(),
                });
            }
        }
    }

    findings
}

pub fn run_audit(
    hub_root: &Path,
    out_dir: &Path,
    cfg: &AtlasConfig,
    files: &[AuditFileRef<'_>],
    all_files_set: &HashSet<String>,
    pkg_entries: &HashMap<String, String>,
    ts_aliases: &[TsAlias],
    cycles: &[Vec<String>],
    run_runtime: bool,
    probe_url: Option<&str>,
) -> Result<usize, Box<dyn std::error::Error>> {
    let sp = ui::spinner("Running Deep Loophole & Structural Audit...");
    let mut findings: Vec<AuditFinding> = Vec::new();

    // Load known .env keys per repo
    let mut repo_env_keys: HashMap<Option<String>, Option<HashSet<String>>> = HashMap::new();
    if cfg.is_workspace() {
        for (alias, rc) in &cfg.repos {
            let repo_root = resolve_repo_path(hub_root, &rc.path);
            repo_env_keys.insert(Some(alias.clone()), collect_env_keys(&repo_root));
        }
    } else {
        repo_env_keys.insert(None, collect_env_keys(hub_root));
    }

    // Collect test file stems to check hub test coverage
    let mut test_stems: HashSet<String> = HashSet::new();
    for f in files {
        if is_test_or_sample(f.file) {
            if let Some(fname) = Path::new(f.file).file_name().and_then(|n| n.to_str()) {
                let stem = fname
                    .replace(".test.", ".")
                    .replace(".spec.", ".")
                    .split('.')
                    .next()
                    .unwrap_or("")
                    .to_lowercase();
                if !stem.is_empty() {
                    test_stems.insert(stem);
                }
            }
        }
    }

    for f in files {
        let is_code = !matches!(f.lang, "json" | "jsonc" | "yaml" | "yml" | "toml" | "md" | "text");
        let is_test = is_test_or_sample(f.file);

        // 1. Oversized God File check
        if is_code && !is_test && f.lines > 500 {
            findings.push(AuditFinding {
                severity: Severity::Medium,
                category: "maintain".to_string(),
                file: f.file.to_string(),
                line: 1,
                message: format!("Large file ({} lines) increases bug surface & token cost.", f.lines),
                fix_hint: "Inspect with `--skeleton` first or split into focused modules.".to_string(),
            });
        }

        // 2. Untested Core Hub check
        if is_code
            && !is_test
            && f.incoming_callers >= 3
            && !f.file.ends_with("types.ts")
            && !f.file.ends_with("index.ts")
            && !f.file.ends_with("index.tsx")
        {
            let stem = Path::new(f.file)
                .file_stem()
                .and_then(|s| s.to_str())
                .unwrap_or("")
                .to_lowercase();
            if !stem.is_empty() && !test_stems.contains(&stem) {
                findings.push(AuditFinding {
                    severity: Severity::Medium,
                    category: "testing".to_string(),
                    file: f.file.to_string(),
                    line: 1,
                    message: format!("Core hub ({} callers) has no matching unit test file.", f.incoming_callers),
                    fix_hint: format!("Add `{}.test.ts` covering edge cases & contracts.", stem),
                });
            }
        }

        // 3. Broken relative imports check
        if matches!(
            f.lang,
            "javascript" | "typescript" | "tsx" | "astro" | "vue" | "svelte" | "css" | "scss"
        ) {
            for spec in f.raw_imports {
                if spec.starts_with('.')
                    && resolve_import(f.file, f.lang, spec, all_files_set, pkg_entries, ts_aliases)
                        .is_none()
                    && !relative_asset_exists(f.abs_path, spec)
                {
                    findings.push(AuditFinding {
                        severity: Severity::High,
                        category: "imports".to_string(),
                        file: f.file.to_string(),
                        line: 1,
                        message: format!("Unresolved relative import '{}'.", spec),
                        fix_hint: "Verify target file exists or fix renamed/deleted import path.".to_string(),
                    });
                }
            }
        }

        let Ok(content) = fs::read_to_string(f.abs_path) else {
            continue;
        };

        // 4. Line-by-line security, env, and silent-error checks
        let env_set_opt = repo_env_keys
            .get(&f.repo.map(|s| s.to_string()))
            .and_then(|o| o.as_ref());

        let mut has_add_listener = 0usize;
        let mut first_add_listener_line = 0usize;
        let mut has_set_interval = 0usize;
        let mut first_interval_line = 0usize;
        let mut has_raf = 0usize;
        let mut first_raf_line = 0usize;
        let mut has_obj_url = 0usize;
        let mut first_obj_url_line = 0usize;

        for (idx, raw_line) in content.lines().enumerate() {
            let line_no = idx + 1;
            let t = raw_line.trim();
            if t.starts_with("//") || t.starts_with('*') || t.starts_with("/*") {
                continue;
            }
            let low = t.to_lowercase();

            // Hardcoded secrets
            if !is_test {
                if t.contains("AKIA") && t.len() > 20
                    || t.contains("ghp_")
                    || t.contains("github_pat_")
                    || t.contains("sk_live_")
                    || t.contains("sk-proj-")
                    || t.contains("-----BEGIN PRIVATE KEY")
                    || t.contains("-----BEGIN RSA PRIVATE KEY")
                {
                    findings.push(AuditFinding {
                        severity: Severity::Critical,
                        category: "security".to_string(),
                        file: f.file.to_string(),
                        line: line_no,
                        message: "Potential hardcoded secret/API key or private key literal.".to_string(),
                        fix_hint: "Move secret to `.env` and rotate exposed credential.".to_string(),
                    });
                }

                // Unsafe eval / Function / XSS sinks
                if is_code
                    && (t.contains("eval(")
                        || t.contains("new Function(")
                        || t.contains("document.write("))
                {
                    findings.push(AuditFinding {
                        severity: Severity::High,
                        category: "security".to_string(),
                        file: f.file.to_string(),
                        line: line_no,
                        message: "Dynamic code execution (`eval`/`new Function`/`document.write`) detected.".to_string(),
                        fix_hint: "Replace with safe deterministic parsing or structured DOM APIs.".to_string(),
                    });
                }

                if is_code
                    && (t.contains("dangerouslySetInnerHTML")
                        || (t.contains(".innerHTML") && t.contains('=')))
                    && !low.contains("sanitize")
                    && !low.contains("dompurify")
                {
                    findings.push(AuditFinding {
                        severity: Severity::High,
                        category: "xss".to_string(),
                        file: f.file.to_string(),
                        line: line_no,
                        message: "Unsanitized HTML injection sink (`innerHTML` / `dangerouslySetInnerHTML`).".to_string(),
                        fix_hint: "Use `textContent`, declarative templates, or sanitize via DOMPurify.".to_string(),
                    });
                }

                if is_code
                    && (low.contains("rejectunauthorized: false")
                        || low.contains("dangerouslyallowbrowser: true")
                        || low.contains("origin: '*'")
                        || low.contains("origin: \"*\""))
                {
                    findings.push(AuditFinding {
                        severity: Severity::High,
                        category: "security".to_string(),
                        file: f.file.to_string(),
                        line: line_no,
                        message: "Permissive security setting (wildcard CORS, TLS disabled, or browser secret flag).".to_string(),
                        fix_hint: "Restrict allowed origins and keep TLS verification enabled.".to_string(),
                    });
                }

                // Raw SQL template interpolation
                if is_code
                    && t.contains("${")
                    && (low.contains("select ")
                        || low.contains("insert into ")
                        || low.contains("update ")
                        || low.contains("delete from "))
                {
                    findings.push(AuditFinding {
                        severity: Severity::Critical,
                        category: "sqli".to_string(),
                        file: f.file.to_string(),
                        line: line_no,
                        message: "String interpolation (`${...}`) inside SQL query statement.".to_string(),
                        fix_hint: "Use parameterized placeholders (`?` or `$1`) instead of template strings.".to_string(),
                    });
                }
            }

            // Empty catch blocks swallowing errors
            if is_code && (t.contains("catch {}") || t.contains("catch () {}") || t.contains("catch (e) {}") || t.contains("catch (_) {}") || t.contains("catch(e){}")) {
                findings.push(AuditFinding {
                    severity: Severity::Medium,
                    category: "reliability".to_string(),
                    file: f.file.to_string(),
                    line: line_no,
                    message: "Empty `catch {}` block silently swallows runtime errors.".to_string(),
                    fix_hint: "Log, surface, or intentionally handle the failure state.".to_string(),
                });
            }

            // Missing .env variables
            if is_code {
                if let Some(env_set) = env_set_opt {
                    for key in extract_env_refs(t) {
                        if !env_set.contains(&key) {
                            findings.push(AuditFinding {
                                severity: Severity::Medium,
                                category: "env".to_string(),
                                file: f.file.to_string(),
                                line: line_no,
                                message: format!("Env var `{}` referenced in code but not found in `.env`/`.env.example`.", key),
                                fix_hint: format!("Define `{}` in `.env.example` and verify deployment secrets.", key),
                            });
                        }
                    }
                }
            }

            // Track resource/leak pairs
            if is_code && !is_test {
                if t.contains("addEventListener(") {
                    has_add_listener += 1;
                    if first_add_listener_line == 0 {
                        first_add_listener_line = line_no;
                    }
                }
                if t.contains("setInterval(") {
                    has_set_interval += 1;
                    if first_interval_line == 0 {
                        first_interval_line = line_no;
                    }
                }
                if t.contains("requestAnimationFrame(") {
                    has_raf += 1;
                    if first_raf_line == 0 {
                        first_raf_line = line_no;
                    }
                }
                if t.contains("createObjectURL(") {
                    has_obj_url += 1;
                    if first_obj_url_line == 0 {
                        first_obj_url_line = line_no;
                    }
                }
            }
        }

        // 5. File-level Memory & WebGL Leak Traps
        if is_code && !is_test {
            if has_add_listener > 0
                && !content.contains("removeEventListener")
                && !content.contains("AbortController")
                && !content.contains("once: true")
            {
                findings.push(AuditFinding {
                    severity: Severity::High,
                    category: "leak".to_string(),
                    file: f.file.to_string(),
                    line: first_add_listener_line,
                    message: format!("{} `addEventListener` call(s) without `removeEventListener` or `AbortController` cleanup.", has_add_listener),
                    fix_hint: "Remove listeners in destroy/unmount hook or use an `AbortController` signal.".to_string(),
                });
            }
            if has_set_interval > 0 && !content.contains("clearInterval") {
                findings.push(AuditFinding {
                    severity: Severity::High,
                    category: "leak".to_string(),
                    file: f.file.to_string(),
                    line: first_interval_line,
                    message: format!("{} `setInterval` timer(s) with no matching `clearInterval`.", has_set_interval),
                    fix_hint: "Store interval ID and call `clearInterval` on teardown.".to_string(),
                });
            }
            if has_raf > 0 && !content.contains("cancelAnimationFrame") {
                findings.push(AuditFinding {
                    severity: Severity::High,
                    category: "leak".to_string(),
                    file: f.file.to_string(),
                    line: first_raf_line,
                    message: format!("{} `requestAnimationFrame` loop(s) with no `cancelAnimationFrame`.", has_raf),
                    fix_hint: "Track RAF handle and cancel on destroy/visibility pause.".to_string(),
                });
            }
            if has_obj_url > 0 && !content.contains("revokeObjectURL") {
                findings.push(AuditFinding {
                    severity: Severity::High,
                    category: "leak".to_string(),
                    file: f.file.to_string(),
                    line: first_obj_url_line,
                    message: "`URL.createObjectURL` used without `URL.revokeObjectURL` (blob memory leak).".to_string(),
                    fix_hint: "Revoke previous blob URLs on replacement, reset, or unmount.".to_string(),
                });
            }
        }
    }

    // 6. Circular Dependencies
    for cycle in cycles {
        findings.push(AuditFinding {
            severity: Severity::High,
            category: "graph".to_string(),
            file: cycle.first().cloned().unwrap_or_default(),
            line: 1,
            message: format!("Circular dependency cycle: {}", cycle.join(" <-> ")),
            fix_hint: "Extract shared types/helpers into a leaf module to break the cycle.".to_string(),
        });
    }

    // 7. Cross-Repo Live vs Editable Drift Detection (Workspace Mode)
    let mut drift_section = String::new();
    if cfg.is_workspace() {
        let readonly_repos: Vec<&String> = cfg
            .repos
            .iter()
            .filter(|(_, rc)| rc.role == RepoRole::Readonly)
            .map(|(a, _)| a)
            .collect();
        let editable_repos: Vec<&String> = cfg
            .repos
            .iter()
            .filter(|(_, rc)| rc.role == RepoRole::Editable)
            .map(|(a, _)| a)
            .collect();

        for ro in &readonly_repos {
            let ro_map: BTreeMap<String, PathBuf> = files
                .iter()
                .filter(|f| f.repo == Some(ro.as_str()))
                .filter_map(|f| {
                    f.file
                        .split_once(':')
                        .map(|(_, r)| (r.to_string(), f.abs_path.to_path_buf()))
                })
                .collect();

            for ed in &editable_repos {
                let ed_map: BTreeMap<String, PathBuf> = files
                    .iter()
                    .filter(|f| f.repo == Some(ed.as_str()))
                    .filter_map(|f| {
                        f.file
                            .split_once(':')
                            .map(|(_, r)| (r.to_string(), f.abs_path.to_path_buf()))
                    })
                    .collect();

                let shared: Vec<&String> = ro_map.keys().filter(|k| ed_map.contains_key(*k)).collect();
                if shared.len() < 3 {
                    continue;
                }

                let mut modified = Vec::new();
                for rel in &shared {
                    let a = fs::read(&ro_map[*rel]).ok();
                    let b = fs::read(&ed_map[*rel]).ok();
                    if a != b {
                        modified.push((*rel).clone());
                    }
                }
                let only_in_ed: Vec<String> = ed_map
                    .keys()
                    .filter(|k| !ro_map.contains_key(*k))
                    .cloned()
                    .collect();
                let only_in_ro: Vec<String> = ro_map
                    .keys()
                    .filter(|k| !ed_map.contains_key(*k))
                    .cloned()
                    .collect();

                if !modified.is_empty() || !only_in_ed.is_empty() || !only_in_ro.is_empty() {
                    drift_section.push_str(&format!(
                        "## Cross-Repo Drift: `{}` (readonly) vs `{}` (editable)\n",
                        ro, ed
                    ));
                    drift_section.push_str(&format!(
                        "- Modified shared files: **{}** | Only in `{}`: **{}** | Only in `{}`: **{}**\n",
                        modified.len(),
                        ed,
                        only_in_ed.len(),
                        ro,
                        only_in_ro.len()
                    ));
                    for m in modified.iter().take(20) {
                        drift_section.push_str(&format!("  - `DIFF` `{}`\n", m));
                    }
                    for m in only_in_ed.iter().take(15) {
                        drift_section.push_str(&format!("  - `ONLY_IN_{}` `{}`\n", ed, m));
                    }
                    for m in only_in_ro.iter().take(15) {
                        drift_section.push_str(&format!("  - `MISSING_IN_{}` `{}`\n", ed, m));
                    }
                    drift_section.push('\n');
                }
            }
        }
    }

    sp.finish_and_clear();

    // 8. Real Compiler, Test & Security Runtime Gate (--runtime)
    let mut runtime_logs = String::new();
    if run_runtime {
        ui::print_section("Running Real Compiler, Test & Security Gates (--runtime)");
        let mut targets: Vec<(String, PathBuf)> = Vec::new();
        if cfg.is_workspace() {
            for (alias, rc) in &cfg.repos {
                if rc.role == RepoRole::Editable {
                    targets.push((alias.clone(), resolve_repo_path(hub_root, &rc.path)));
                }
            }
        } else {
            targets.push(("project".to_string(), hub_root.to_path_buf()));
        }

        for (label, dir) in targets {
            if !dir.exists() {
                continue;
            }
            // TypeScript type-check
            if dir.join("tsconfig.json").exists() {
                let sp_r = ui::spinner(&format!("[{}] Type-checking (tsc --noEmit)...", label));
                let (ok, tail) = run_non_interactive_cmd(&dir, "npx --no-install tsc --noEmit");
                sp_r.finish_and_clear();
                if ok {
                    ui::print_success(&format!("[{}] tsc --noEmit PASSED", label));
                } else {
                    ui::print_error(&format!("[{}] tsc --noEmit FAILED", label));
                    findings.push(AuditFinding {
                        severity: Severity::Critical,
                        category: "typecheck".to_string(),
                        file: label.clone(),
                        line: 0,
                        message: "TypeScript type-check (`tsc --noEmit`) failed.".to_string(),
                        fix_hint: "See Runtime Gate Logs below in AUDIT_REPORT.md.".to_string(),
                    });
                    runtime_logs.push_str(&format!("### [{}] tsc --noEmit FAILED\n```text\n{}\n```\n\n", label, tail));
                }
            }

            // Rust check
            if dir.join("Cargo.toml").exists() {
                let sp_r = ui::spinner(&format!("[{}] Running cargo check...", label));
                let (ok, tail) = run_non_interactive_cmd(&dir, "cargo check");
                sp_r.finish_and_clear();
                if ok {
                    ui::print_success(&format!("[{}] cargo check PASSED", label));
                } else {
                    ui::print_error(&format!("[{}] cargo check FAILED", label));
                    findings.push(AuditFinding {
                        severity: Severity::Critical,
                        category: "compiler".to_string(),
                        file: label.clone(),
                        line: 0,
                        message: "Rust `cargo check` failed.".to_string(),
                        fix_hint: "See Runtime Gate Logs in AUDIT_REPORT.md.".to_string(),
                    });
                    runtime_logs.push_str(&format!("### [{}] cargo check FAILED\n```text\n{}\n```\n\n", label, tail));
                }
            }

            // Real npm test (skip default placeholder)
            if let Ok(pkg_raw) = fs::read_to_string(dir.join("package.json")) {
                if let Ok(val) = serde_json::from_str::<serde_json::Value>(&pkg_raw) {
                    if let Some(test_cmd) = val.pointer("/scripts/test").and_then(|s| s.as_str()) {
                        if !test_cmd.contains("no test specified") && !test_cmd.trim().is_empty() {
                            let sp_r = ui::spinner(&format!("[{}] Running test suite...", label));
                            let (ok, tail) = run_non_interactive_cmd(&dir, "npm test");
                            sp_r.finish_and_clear();
                            if ok {
                                ui::print_success(&format!("[{}] npm test PASSED", label));
                            } else {
                                ui::print_error(&format!("[{}] npm test FAILED", label));
                                findings.push(AuditFinding {
                                    severity: Severity::Critical,
                                    category: "tests".to_string(),
                                    file: label.clone(),
                                    line: 0,
                                    message: "Unit test suite (`npm test`) failed.".to_string(),
                                    fix_hint: "See Runtime Gate Logs in AUDIT_REPORT.md.".to_string(),
                                });
                                runtime_logs.push_str(&format!("### [{}] npm test FAILED\n```text\n{}\n```\n\n", label, tail));
                            }
                        }
                    }
                }
            }

            // npm audit (high/critical CVEs)
            if dir.join("package-lock.json").exists() {
                let sp_r = ui::spinner(&format!("[{}] Scanning npm CVEs (high/critical)...", label));
                let (ok, tail) = run_non_interactive_cmd(&dir, "npm audit --omit=dev --audit-level=high");
                sp_r.finish_and_clear();
                if ok {
                    ui::print_success(&format!("[{}] npm audit (high+) CLEAN", label));
                } else {
                    ui::print_warn(&format!("[{}] npm audit found high/critical vulnerabilities", label));
                    findings.push(AuditFinding {
                        severity: Severity::High,
                        category: "cve".to_string(),
                        file: format!("{}:package-lock.json", label),
                        line: 1,
                        message: "High/critical dependency vulnerability reported by `npm audit`.".to_string(),
                        fix_hint: "Run `npm audit` and upgrade vulnerable packages.".to_string(),
                    });
                    runtime_logs.push_str(&format!("### [{}] npm audit\n```text\n{}\n```\n\n", label, tail));
                }
            }
        }
    }

    if let Some(url) = probe_url {
        findings.extend(run_playwright_url_probe(out_dir, url));
    }

    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| a.file.cmp(&b.file))
            .then_with(|| a.line.cmp(&b.line))
    });

    let crit = findings.iter().filter(|f| f.severity == Severity::Critical).count();
    let high = findings.iter().filter(|f| f.severity == Severity::High).count();
    let med = findings.iter().filter(|f| f.severity == Severity::Medium).count();

    ui::print_section(&format!(
        "Audit Findings ({} critical · {} high · {} medium)",
        crit, high, med
    ));
    if findings.is_empty() {
        ui::print_success("No loopholes detected across scanned files!");
    } else {
        for f in findings.iter().take(40) {
            let loc = if f.line > 0 {
                format!("{}:{}", f.file, f.line)
            } else {
                f.file.clone()
            };
            ui::log_finding(f.severity, &f.category, &loc, &f.message);
        }
        if findings.len() > 40 {
            ui::print_info(&format!(
                "...and {} more finding(s) saved in atlas/AUDIT_REPORT.md",
                findings.len() - 40
            ));
        }
    }

    // Write ultra-compact atlas/AUDIT_REPORT.md
    let mut rep = format!(
        "# CODE ATLAS AUDIT REPORT\n> Scanned: {} files | Critical: **{}** | High: **{}** | Medium: **{}**\n\n",
        files.len(),
        crit,
        high,
        med
    );
    if findings.is_empty() {
        rep.push_str("All static loophole checks passed cleanly.\n\n");
    } else {
        rep.push_str("## Detected Loopholes\n");
        for f in &findings {
            let sev = match f.severity {
                Severity::Critical => "CRITICAL",
                Severity::High => "HIGH",
                Severity::Medium => "MEDIUM",
            };
            let loc = if f.line > 0 {
                format!("`{}:{}`", f.file, f.line)
            } else {
                format!("`{}`", f.file)
            };
            rep.push_str(&format!(
                "- **[{} | {}]** {} — {} *(Fix: {})*\n",
                sev, f.category, loc, f.message, f.fix_hint
            ));
        }
        rep.push('\n');
    }

    if !drift_section.is_empty() {
        rep.push_str(&drift_section);
    }
    if !runtime_logs.is_empty() {
        rep.push_str("## Runtime Gate Failure Logs\n");
        rep.push_str(&runtime_logs);
    }

    let rep_path = out_dir.join("AUDIT_REPORT.md");
    let rep_tok = estimate_tokens(&rep);
    fs::write(&rep_path, &rep)?;
    ui::log_file_change(
        ChangeKind::Updated,
        "atlas",
        "atlas/AUDIT_REPORT.md",
        &format!("(~{} tok -> {})", format_num(rep_tok), collapse_home(&rep_path)),
    );
    ui::print_output_banner(
        "AUDIT REPORT READY FOR AI",
        &collapse_home(&rep_path),
        &format!("(~{} tok | {} total findings)", format_num(rep_tok), findings.len()),
    );

    Ok(crit)
}
