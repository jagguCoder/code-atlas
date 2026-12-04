use crate::checkpoint::{save_checkpoint, CheckpointEntry};
use crate::config::{collapse_home, resolve_repo_path, AtlasConfig, RepoRole};
use crate::telemetry::estimate_tokens;
use crate::ui::{self, ChangeKind};
use std::collections::{BTreeSet, HashMap};
use std::fs;
use std::path::{Component, Path, PathBuf};

pub struct PatchBlock {
    pub file: String,
    pub search: String,
    pub replace: String,
}

pub struct PatchResult {
    pub files_touched: usize,
    pub blocks_applied: usize,
    pub patch_tokens: usize,
    pub full_rewrite_tokens: usize,
    pub touched_repos: Vec<String>,
}

struct FilePatchMeta {
    existed: bool,
    old_lines: usize,
    old_content: Option<String>,
    blocks: usize,
    scope: String,
}

pub fn parse_patch_blocks(raw: &str) -> Result<Vec<PatchBlock>, String> {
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
                    "Line {}: Found SEARCH marker without a preceding 'FILE: <path>' header.",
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
        return Err("No valid FILE + SEARCH / REPLACE blocks found.".to_string());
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

fn resolve_patch_target(
    hub_root: &Path,
    cfg: &AtlasConfig,
    raw_file: &str,
) -> Result<(PathBuf, Option<String>), String> {
    if cfg.is_workspace() {
        let Some((alias, rel)) = raw_file.split_once(':') else {
            return Err(format!(
                "Workspace mode requires 'FILE: <repo-alias>:<relative/path>' (got '{}').",
                raw_file
            ));
        };
        let Some(rc) = cfg.repos.get(alias) else {
            let known: Vec<&str> = cfg.repos.keys().map(|k| k.as_str()).collect();
            return Err(format!(
                "Unknown workspace repo alias '{}' in '{}'. Known aliases: {}",
                alias,
                raw_file,
                known.join(", ")
            ));
        };
        if rc.role == RepoRole::Readonly {
            return Err(format!(
                "BLOCKED: Repo '{}' is marked readonly in .atlas.json. Refusing to modify '{}'.",
                alias, raw_file
            ));
        }
        let clean_rel = rel.trim_start_matches("./");
        if !is_safe_relative_path(clean_rel) {
            return Err(format!("Unsafe relative path rejected: '{}'", raw_file));
        }
        let repo_root = resolve_repo_path(hub_root, &rc.path);
        Ok((repo_root.join(clean_rel), Some(alias.to_string())))
    } else {
        if !is_safe_relative_path(raw_file) {
            return Err(format!("Unsafe path rejected: '{}'", raw_file));
        }
        Ok((hub_root.join(raw_file), None))
    }
}

fn find_closest_snippet_hint(content: &str, search: &str) -> String {
    let file_lines: Vec<&str> = content.lines().collect();
    if file_lines.is_empty() {
        return "File is empty.".to_string();
    }
    let anchor = search
        .lines()
        .map(|l| l.trim())
        .find(|l| !l.is_empty())
        .unwrap_or("");
    if anchor.is_empty() {
        return String::new();
    }

    let mut best_idx: Option<usize> = file_lines
        .iter()
        .position(|l| l.trim() == anchor || l.contains(anchor));

    if best_idx.is_none() {
        let anchor_words: Vec<&str> = anchor.split_whitespace().filter(|w| w.len() >= 3).collect();
        let mut best_score = 0usize;
        for (idx, line) in file_lines.iter().enumerate() {
            let score = anchor_words.iter().filter(|w| line.contains(**w)).count();
            if score > best_score {
                best_score = score;
                best_idx = Some(idx);
            }
        }
    }

    if let Some(hit) = best_idx {
        let start = hit.saturating_sub(2);
        let end = (hit + 5).min(file_lines.len());
        let mut out = format!("Closest lines in file (around L{}):\n", hit + 1);
        for i in start..end {
            out.push_str(&format!("  L{}: {}\n", i + 1, file_lines[i]));
        }
        out
    } else {
        "No similar anchor line found in file.".to_string()
    }
}

pub fn apply_patch_file(
    hub_root: &Path,
    out_dir: &Path,
    cfg: &AtlasConfig,
    patch_path: &Path,
    dry_run: bool,
) -> Result<PatchResult, String> {
    let resolved = if patch_path.is_absolute() {
        patch_path.to_path_buf()
    } else {
        hub_root.join(patch_path)
    };
    let raw = fs::read_to_string(&resolved)
        .map_err(|e| format!("Could not read patch file '{}': {}", resolved.display(), e))?;

    let blocks = parse_patch_blocks(&raw)?;
    let mut staged: HashMap<String, (PathBuf, String)> = HashMap::new();
    let mut meta_map: HashMap<String, FilePatchMeta> = HashMap::new();
    let mut touched_repos: BTreeSet<String> = BTreeSet::new();

    for (idx, block) in blocks.iter().enumerate() {
        let (target, repo_alias) = resolve_patch_target(hub_root, cfg, &block.file)?;
        let scope = repo_alias.clone().unwrap_or_else(|| "project".to_string());
        if let Some(a) = repo_alias {
            touched_repos.insert(a);
        }

        if block.search.is_empty() {
            if !meta_map.contains_key(&block.file) {
                let existed = target.exists();
                let old_content = if existed {
                    fs::read_to_string(&target).ok()
                } else {
                    None
                };
                let old_lines = old_content.as_deref().map(|s| s.lines().count()).unwrap_or(0);
                meta_map.insert(
                    block.file.clone(),
                    FilePatchMeta {
                        existed,
                        old_lines,
                        old_content,
                        blocks: 0,
                        scope,
                    },
                );
            }
            meta_map.get_mut(&block.file).unwrap().blocks += 1;
            staged.insert(block.file.clone(), (target, block.replace.clone()));
            continue;
        }

        let current = if let Some((_, existing)) = staged.get(&block.file) {
            existing.clone()
        } else {
            let disk = fs::read_to_string(&target).map_err(|_| {
                format!(
                    "Block #{} failed: target file '{}' does not exist at '{}'.",
                    idx + 1,
                    block.file,
                    target.display()
                )
            })?;
            let norm = disk.replace("\r\n", "\n");
            meta_map.insert(
                block.file.clone(),
                FilePatchMeta {
                    existed: true,
                    old_lines: norm.lines().count(),
                    old_content: Some(disk),
                    blocks: 0,
                    scope,
                },
            );
            norm
        };

        meta_map.get_mut(&block.file).unwrap().blocks += 1;

        let count = current.matches(&block.search).count();
        if count == 0 {
            let hint = find_closest_snippet_hint(&current, &block.search);
            return Err(format!(
                "Block #{} failed: SEARCH snippet not found in '{}'. No files were modified.\n{}",
                idx + 1,
                block.file,
                hint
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
        staged.insert(block.file.clone(), (target, updated));
    }

    let mut touched: Vec<String> = staged.keys().cloned().collect();
    touched.sort();

    if !dry_run {
        let mut cp_entries = Vec::new();
        for key in &touched {
            let (target, _) = &staged[key];
            let meta = &meta_map[key];
            cp_entries.push(CheckpointEntry {
                display_key: key.clone(),
                abs_path: target.to_string_lossy().to_string(),
                scope: meta.scope.clone(),
                existed: meta.existed,
                content: meta.old_content.clone(),
            });
        }
        if let Ok(cp_path) = save_checkpoint(out_dir, &patch_path.to_string_lossy(), cp_entries) {
            ui::print_info(&format!(
                "Checkpoint saved -> {} (run `code-atlas --undo` to revert)",
                collapse_home(&cp_path)
            ));
        }
    }

    let mut full_rewrite_tokens: usize = 0;

    ui::print_section(if dry_run {
        "Live Patch Dry-Run Stream"
    } else {
        "Live File Changes (Patch Applied)"
    });

    for key in &touched {
        let (target, content) = &staged[key];
        let meta = &meta_map[key];
        let new_lines = content.lines().count();
        let diff = new_lines as isize - meta.old_lines as isize;
        let diff_str = if !meta.existed {
            format!("+{}L", new_lines)
        } else if diff > 0 {
            format!("+{}L", diff)
        } else if diff < 0 {
            format!("{}L", diff)
        } else {
            "±0L".to_string()
        };
        let dest = collapse_home(target);
        let detail = format!("({}, {} blk -> {})", diff_str, meta.blocks, dest);
        let kind = if !meta.existed {
            ChangeKind::Created
        } else {
            ChangeKind::Patched
        };

        full_rewrite_tokens += estimate_tokens(content);
        if dry_run {
            ui::log_file_change(
                kind,
                &meta.scope,
                key,
                &format!("[DRY-RUN OK] {}", detail),
            );
        } else {
            if let Some(parent) = target.parent() {
                fs::create_dir_all(parent).map_err(|e| e.to_string())?;
            }
            fs::write(target, content).map_err(|e| e.to_string())?;
            ui::log_file_change(kind, &meta.scope, key, &detail);
        }
    }

    Ok(PatchResult {
        files_touched: touched.len(),
        blocks_applied: blocks.len(),
        patch_tokens: estimate_tokens(&raw),
        full_rewrite_tokens,
        touched_repos: touched_repos.into_iter().collect(),
    })
}
