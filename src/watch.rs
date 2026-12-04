use crate::config::{collapse_home, resolve_repo_path, AtlasConfig};
use crate::telemetry::{estimate_tokens, format_num};
use crate::ui::{self, ChangeKind};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread;
use std::time::{Duration, SystemTime};

#[derive(Clone)]
struct FileSnap {
    modified: SystemTime,
    len: u64,
    lines: usize,
    scope: String,
    display_key: String,
}

fn current_time_hms() -> String {
    Command::new("date")
        .arg("+%H:%M:%S")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "LIVE    ".to_string())
}

fn count_lines_safe(path: &Path, len: u64) -> usize {
    if len > 512 * 1024 {
        return 0;
    }
    fs::read_to_string(path)
        .map(|s| s.lines().count())
        .unwrap_or(0)
}

fn collect_meta(
    dir: &Path,
    base: &Path,
    scope: &str,
    skip_dirs: &HashSet<String>,
    is_atlas_dir: bool,
    out: &mut HashMap<PathBuf, (SystemTime, u64, String, String)>,
) {
    let Ok(entries) = fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Ok(ft) = entry.file_type() else {
            continue;
        };
        if ft.is_symlink() {
            continue;
        }
        let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
            continue;
        };
        if ft.is_dir() {
            if is_atlas_dir && name == "checkpoints" {
                continue;
            }
            if !is_atlas_dir && (name.starts_with('.') || skip_dirs.contains(name)) {
                continue;
            }
            collect_meta(&path, base, scope, skip_dirs, is_atlas_dir, out);
        } else if ft.is_file() {
            if (is_atlas_dir && (name == "TOKEN_STATS.json" || name == "CACHE.json"))
                || name == ".DS_Store"
            {
                continue;
            }
            let Ok(meta) = entry.metadata() else {
                continue;
            };
            let mtime = meta.modified().unwrap_or(SystemTime::UNIX_EPOCH);
            let len = meta.len();
            let rel = path
                .strip_prefix(base)
                .unwrap_or(&path)
                .to_string_lossy()
                .replace('\\', "/");
            let display_key = if is_atlas_dir {
                format!("atlas/{}", rel)
            } else if scope == "project" {
                rel
            } else {
                format!("{}:{}", scope, rel)
            };
            out.insert(path, (mtime, len, scope.to_string(), display_key));
        }
    }
}

fn snapshot_all(
    hub_root: &Path,
    out_dir: &Path,
    cfg: &AtlasConfig,
    skip_dirs: &HashSet<String>,
) -> HashMap<PathBuf, (SystemTime, u64, String, String)> {
    let mut map = HashMap::new();
    if out_dir.exists() {
        collect_meta(out_dir, out_dir, "atlas", skip_dirs, true, &mut map);
    }
    if cfg.is_workspace() {
        for (alias, rc) in &cfg.repos {
            let repo_root = resolve_repo_path(hub_root, &rc.path);
            if repo_root.exists() {
                collect_meta(
                    &repo_root,
                    &repo_root,
                    alias.as_str(),
                    skip_dirs,
                    false,
                    &mut map,
                );
            }
        }
    } else {
        collect_meta(hub_root, hub_root, "project", skip_dirs, false, &mut map);
    }
    map
}

pub fn run_watch(
    hub_root: &Path,
    out_dir: &Path,
    cfg: &AtlasConfig,
) -> Result<(), Box<dyn std::error::Error>> {
    let mut skip_dirs: HashSet<String> = [
        "node_modules", "target", ".next", ".astro", ".svelte-kit", ".nuxt", ".output",
        ".vercel", "dist", "build", "coverage", "__pycache__", ".venv", "venv",
        "vendor", "Pods", ".atlas", "atlas", ".git",
    ]
    .iter()
    .map(|s| s.to_string())
    .collect();
    for extra in &cfg.ignore {
        skip_dirs.insert(extra.clone());
    }

    ui::print_section("Watched Targets (Color Legend)");
    println!("  {}  {}", ui::repo_badge("atlas"), collapse_home(out_dir));
    if cfg.is_workspace() {
        for (alias, rc) in &cfg.repos {
            println!("  {}  {}", ui::repo_badge(alias), rc.path);
        }
    } else {
        println!(
            "  {}  {}",
            ui::repo_badge("project"),
            collapse_home(hub_root)
        );
    }
    println!();
    ui::print_info("Live Monitor ON — har file edit aur atlas/ AI output real-time dikhega (Ctrl+C to stop).");
    println!();

    let initial_raw = snapshot_all(hub_root, out_dir, cfg, &skip_dirs);
    let mut prev: HashMap<PathBuf, FileSnap> = HashMap::new();
    for (p, (mtime, len, scope, display_key)) in initial_raw {
        let lines = count_lines_safe(&p, len);
        prev.insert(
            p,
            FileSnap {
                modified: mtime,
                len,
                lines,
                scope,
                display_key,
            },
        );
    }

    loop {
        thread::sleep(Duration::from_millis(700));
        let curr_raw = snapshot_all(hub_root, out_dir, cfg, &skip_dirs);
        let mut next: HashMap<PathBuf, FileSnap> = HashMap::new();
        let mut events: Vec<(ChangeKind, String, String, String, Option<(String, String)>)> =
            Vec::new();

        for (p, (mtime, len, scope, display_key)) in &curr_raw {
            if let Some(old) = prev.get(p) {
                if old.modified != *mtime || old.len != *len {
                    let new_lines = count_lines_safe(p, *len);
                    let diff = new_lines as isize - old.lines as isize;
                    let diff_str = if diff > 0 {
                        format!("+{}L", diff)
                    } else if diff < 0 {
                        format!("{}L", diff)
                    } else {
                        "±0L".to_string()
                    };
                    let mut detail = format!("({} -> {})", diff_str, collapse_home(p));
                    let mut ai_banner = None;
                    if scope == "atlas" {
                        if let Ok(txt) = fs::read_to_string(p) {
                            let tok = estimate_tokens(&txt);
                            detail = format!(
                                "({}, ~{} tok -> {})",
                                diff_str,
                                format_num(tok),
                                collapse_home(p)
                            );
                            if display_key.ends_with("FOCUS_SLICE.md")
                                || display_key.ends_with("HANDOFF.md")
                                || display_key.ends_with("AUDIT_REPORT.md")
                                || display_key.ends_with("LAST_ERROR.txt")
                            {
                                ai_banner = Some((
                                    collapse_home(p),
                                    format!("(~{} tok ready for AI)", format_num(tok)),
                                ));
                            }
                        }
                    }
                    let kind = if scope == "atlas" {
                        ChangeKind::Updated
                    } else {
                        ChangeKind::Patched
                    };
                    events.push((kind, scope.clone(), display_key.clone(), detail, ai_banner));
                    next.insert(
                        p.clone(),
                        FileSnap {
                            modified: *mtime,
                            len: *len,
                            lines: new_lines,
                            scope: scope.clone(),
                            display_key: display_key.clone(),
                        },
                    );
                } else {
                    next.insert(p.clone(), old.clone());
                }
            } else {
                let new_lines = count_lines_safe(p, *len);
                let detail = format!("(+{}L -> {})", new_lines, collapse_home(p));
                events.push((
                    ChangeKind::Created,
                    scope.clone(),
                    display_key.clone(),
                    detail,
                    None,
                ));
                next.insert(
                    p.clone(),
                    FileSnap {
                        modified: *mtime,
                        len: *len,
                        lines: new_lines,
                        scope: scope.clone(),
                        display_key: display_key.clone(),
                    },
                );
            }
        }

        for (p, old) in &prev {
            if !curr_raw.contains_key(p) {
                events.push((
                    ChangeKind::Deleted,
                    old.scope.clone(),
                    old.display_key.clone(),
                    format!("(removed: {})", collapse_home(p)),
                    None,
                ));
            }
        }

        if !events.is_empty() {
            events.sort_by(|a, b| a.2.cmp(&b.2));
            let ts = current_time_hms();
            for (kind, scope, key, detail, ai_banner) in events {
                ui::log_live_event(&ts, kind, &scope, &key, &detail);
                if let Some((dest, info)) = ai_banner {
                    ui::print_output_banner("AI OUTPUT UPDATED", &dest, &info);
                }
            }
        }

        prev = next;
    }
}
