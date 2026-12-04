use crate::config::{collapse_home, expand_tilde, AtlasConfig, RepoConfig, RepoRole};
use crate::ui;
use dialoguer::{theme::ColorfulTheme, Input, MultiSelect, Select};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct DiscoveredProject {
    pub name: String,
    pub display_path: String,
    pub stack: String,
    pub suggested_verify: Option<String>,
}

pub fn detect_project_stack(dir: &Path) -> Option<(String, Option<String>)> {
    if dir.join("astro.config.mjs").exists()
        || dir.join("astro.config.ts").exists()
        || dir.join("astro.config.js").exists()
    {
        return Some(("Astro".to_string(), Some("npm run build".to_string())));
    }
    if dir.join("next.config.js").exists()
        || dir.join("next.config.mjs").exists()
        || dir.join("next.config.ts").exists()
    {
        return Some(("Next.js".to_string(), Some("npm run build".to_string())));
    }
    if dir.join("vite.config.ts").exists()
        || dir.join("vite.config.js").exists()
        || dir.join("vite.config.mjs").exists()
    {
        return Some(("Vite/TS".to_string(), Some("npm run build".to_string())));
    }
    if dir.join("package.json").exists() {
        let has_build = fs::read_to_string(dir.join("package.json"))
            .ok()
            .map(|s| s.contains("\"build\""))
            .unwrap_or(false);
        let verify = if has_build {
            Some("npm run build".to_string())
        } else {
            None
        };
        let label = if dir.join("tsconfig.json").exists() {
            "Node/TS"
        } else {
            "Node/JS"
        };
        return Some((label.to_string(), verify));
    }
    if dir.join("Cargo.toml").exists() {
        return Some(("Rust".to_string(), Some("cargo check".to_string())));
    }
    if dir.join("pyproject.toml").exists() || dir.join("requirements.txt").exists() {
        return Some(("Python".to_string(), None));
    }
    if dir.join("go.mod").exists() {
        return Some(("Go".to_string(), Some("go build ./...".to_string())));
    }
    if dir.join("svelte.config.js").exists() || dir.join("svelte.config.ts").exists() {
        return Some(("Svelte".to_string(), Some("npm run build".to_string())));
    }
    if dir.join("nuxt.config.ts").exists() || dir.join("vue.config.js").exists() {
        return Some(("Vue/Nuxt".to_string(), Some("npm run build".to_string())));
    }
    if dir.join("composer.json").exists() {
        return Some(("PHP/WP".to_string(), None));
    }
    if dir.join("pubspec.yaml").exists() {
        return Some(("Flutter/Dart".to_string(), Some("flutter analyze".to_string())));
    }
    if dir.join("pom.xml").exists() || dir.join("build.gradle").exists() || dir.join("build.gradle.kts").exists() {
        return Some(("Java/Kotlin".to_string(), None));
    }
    if dir.join("CMakeLists.txt").exists() || dir.join("Makefile").exists() {
        return Some(("C/C++".to_string(), None));
    }
    if dir.join("Gemfile").exists() {
        return Some(("Ruby".to_string(), None));
    }
    if dir.join("Package.swift").exists() {
        return Some(("Swift".to_string(), Some("swift build".to_string())));
    }
    if dir.join(".git").exists() {
        return Some(("Git Repo".to_string(), None));
    }
    None
}

pub fn discover_projects(scan_root: &Path, max_depth: usize, filter: &str) -> Vec<DiscoveredProject> {
    let skip: HashSet<&str> = [
        "node_modules",
        ".git",
        "target",
        "dist",
        "build",
        ".next",
        ".nuxt",
        "coverage",
        "__pycache__",
        ".venv",
        "venv",
        "atlas",
        ".atlas",
        "Library",
        "Applications",
        "Movies",
        "Music",
        "Pictures",
        "Public",
        "Downloads",
        ".Trash",
        ".cargo",
        ".rustup",
        ".npm",
        ".cache",
        ".vscode",
        "Pods",
        "vendor",
    ]
    .into_iter()
    .collect();

    let filter_low = filter.trim().to_lowercase();
    let mut found: Vec<DiscoveredProject> = Vec::new();
    let mut queue: VecDeque<(PathBuf, usize)> = VecDeque::new();
    queue.push_back((scan_root.to_path_buf(), 0));

    while let Some((dir, depth)) = queue.pop_front() {
        if depth > 0 {
            if let Some((stack, verify)) = detect_project_stack(&dir) {
                let name = dir
                    .file_name()
                    .and_then(|n| n.to_str())
                    .unwrap_or("project")
                    .to_string();
                let display_path = collapse_home(&dir);
                let matches = filter_low.is_empty()
                    || name.to_lowercase().contains(&filter_low)
                    || display_path.to_lowercase().contains(&filter_low);
                if matches {
                    found.push(DiscoveredProject {
                        name,
                        display_path,
                        stack,
                        suggested_verify: verify,
                    });
                }
                continue;
            }
        }

        if depth >= max_depth {
            continue;
        }

        let Ok(entries) = fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            let path = entry.path();
            if !path.is_dir() {
                continue;
            }
            if entry.file_type().map(|t| t.is_symlink()).unwrap_or(false) {
                continue;
            }
            let Some(name) = path.file_name().and_then(|n| n.to_str()) else {
                continue;
            };
            if name.starts_with('.') || skip.contains(name) {
                continue;
            }
            queue.push_back((path, depth + 1));
        }
    }

    found.sort_by(|a, b| a.name.to_lowercase().cmp(&b.name.to_lowercase()));
    found
}

fn ensure_gitignore(root: &Path) {
    let gi = root.join(".gitignore");
    let current = fs::read_to_string(&gi).unwrap_or_default();
    if !current.lines().any(|l| l.trim() == "atlas/") {
        let updated = if current.is_empty() || current.ends_with('\n') {
            format!("{}atlas/\n", current)
        } else {
            format!("{}\natlas/\n", current)
        };
        let _ = fs::write(&gi, updated);
    }
}

enum PickerStep {
    ScanLocation,
    Filter,
    MultiPick,
    Configure { idx: usize, field: u8 },
}

/// Returns Ok(None) if the user pressed Back from the first step.
fn select_repos_interactive(
    theme: &ColorfulTheme,
    current_root: &Path,
) -> Result<Option<Vec<(String, RepoConfig)>>, Box<dyn std::error::Error>> {
    let desktop = dirs::home_dir()
        .map(|h| h.join("Desktop"))
        .unwrap_or_else(|| current_root.to_path_buf());
    let home = dirs::home_dir().unwrap_or_else(|| current_root.to_path_buf());
    let parent = current_root
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| current_root.to_path_buf());

    let mut scan_root = desktop.clone();
    let mut max_depth: usize = 3;
    let mut filter = String::new();
    let mut discovered: Vec<DiscoveredProject> = Vec::new();
    let mut picked_paths: HashSet<String> = HashSet::new();
    let mut picked_projects: Vec<DiscoveredProject> = Vec::new();
    let mut configured: Vec<Option<(String, RepoConfig)>> = Vec::new();
    let mut step = PickerStep::ScanLocation;

    loop {
        match step {
            PickerStep::ScanLocation => {
                let scan_choices = vec![
                    format!("Desktop ({})", collapse_home(&desktop)),
                    format!("Parent folder ({})", collapse_home(&parent)),
                    format!("Home directory ({}) [depth 3]", collapse_home(&home)),
                    "Custom folder path...".to_string(),
                    "← Back".to_string(),
                ];

                let choice = Select::with_theme(theme)
                    .with_prompt("System mein kahan folders scan karein? (Esc = back)")
                    .default(0)
                    .items(&scan_choices)
                    .interact_opt()?;

                match choice {
                    None | Some(4) => return Ok(None),
                    Some(0) => {
                        scan_root = desktop.clone();
                        max_depth = 3;
                        step = PickerStep::Filter;
                    }
                    Some(1) => {
                        scan_root = parent.clone();
                        max_depth = 3;
                        step = PickerStep::Filter;
                    }
                    Some(2) => {
                        scan_root = home.clone();
                        max_depth = 3;
                        step = PickerStep::Filter;
                    }
                    Some(3) => {
                        let raw: String = Input::with_theme(theme)
                            .with_prompt("Scan root path (e.g. ~/Projects | '..' = back)")
                            .default(collapse_home(&scan_root))
                            .interact_text()?;
                        if raw.trim() == ".." {
                            continue;
                        }
                        scan_root = expand_tilde(raw.trim());
                        max_depth = 4;
                        step = PickerStep::Filter;
                    }
                    _ => {}
                }
            }

            PickerStep::Filter => {
                let raw: String = Input::with_theme(theme)
                    .with_prompt("Quick name filter (e.g. 'flux', Enter = all, '..' = back)")
                    .default(filter.clone())
                    .allow_empty(true)
                    .interact_text()?;

                if raw.trim() == ".." {
                    step = PickerStep::ScanLocation;
                    continue;
                }
                filter = raw.trim().to_string();

                let sp = ui::spinner(&format!(
                    "Scanning {} for projects...",
                    collapse_home(&scan_root)
                ));
                discovered = discover_projects(&scan_root, max_depth, &filter);
                sp.finish_and_clear();

                if discovered.is_empty() {
                    ui::print_warn(&format!(
                        "Koi project folder nahi mila in {} (filter: '{}'). Dobara try karein ya '..' se back jayein.",
                        collapse_home(&scan_root),
                        filter
                    ));
                    continue;
                }

                ui::print_success(&format!(
                    "Found {} project folder(s) in {}",
                    discovered.len(),
                    collapse_home(&scan_root)
                ));
                step = PickerStep::MultiPick;
            }

            PickerStep::MultiPick => {
                let display_items: Vec<String> = discovered
                    .iter()
                    .map(|p| {
                        format!(
                            "{:<22} {:<10}  {}",
                            p.name,
                            format!("[{}]", p.stack),
                            p.display_path
                        )
                    })
                    .collect();
                let preselected: Vec<bool> = discovered
                    .iter()
                    .map(|p| picked_paths.contains(&p.display_path))
                    .collect();

                let res = MultiSelect::with_theme(theme)
                    .with_prompt("Space = select, Enter = confirm, Esc = back")
                    .items(&display_items)
                    .defaults(&preselected)
                    .max_length(14)
                    .interact_opt()?;

                let Some(indices) = res else {
                    step = PickerStep::Filter;
                    continue;
                };

                if indices.is_empty() {
                    ui::print_warn("Kam se kam 1 folder select karein (Space se tick, Esc se back).");
                    continue;
                }

                picked_paths = indices
                    .iter()
                    .map(|&i| discovered[i].display_path.clone())
                    .collect();
                picked_projects = indices.iter().map(|&i| discovered[i].clone()).collect();
                configured = vec![None; picked_projects.len()];
                ui::print_section("Configure Selected Folders (type '..' or press Esc to go back)");
                step = PickerStep::Configure { idx: 0, field: 0 };
            }

            PickerStep::Configure { idx, field } => {
                if idx >= picked_projects.len() {
                    let out: Vec<(String, RepoConfig)> =
                        configured.into_iter().flatten().collect();
                    return Ok(Some(out));
                }

                let proj = &picked_projects[idx];
                let existing = configured[idx].clone();

                match field {
                    0 => {
                        println!();
                        ui::print_info(&format!(
                            "[{}/{}] Folder: {} ({})",
                            idx + 1,
                            picked_projects.len(),
                            proj.display_path,
                            proj.stack
                        ));
                        let default_alias = existing
                            .as_ref()
                            .map(|(a, _)| a.clone())
                            .unwrap_or_else(|| proj.name.clone());

                        let alias: String = Input::with_theme(theme)
                            .with_prompt("Short alias ('..' = back)")
                            .default(default_alias)
                            .interact_text()?;

                        if alias.trim() == ".." {
                            if idx == 0 {
                                step = PickerStep::MultiPick;
                            } else {
                                step = PickerStep::Configure {
                                    idx: idx - 1,
                                    field: 0,
                                };
                            }
                            continue;
                        }

                        let prev_rc = existing.map(|(_, rc)| rc).unwrap_or(RepoConfig {
                            path: proj.display_path.clone(),
                            role: RepoRole::Editable,
                            stack: Some(proj.stack.clone()),
                            verify_cmd: proj.suggested_verify.clone(),
                        });
                        configured[idx] = Some((alias.trim().to_string(), prev_rc));
                        step = PickerStep::Configure { idx, field: 1 };
                    }
                    1 => {
                        let (alias, mut rc) = configured[idx].clone().unwrap();
                        let default_role = if rc.role == RepoRole::Readonly { 1 } else { 0 };
                        let role_choice = Select::with_theme(theme)
                            .with_prompt(&format!("Role for '{}' (Esc = back)", alias))
                            .default(default_role)
                            .items(&[
                                "editable  (AI can read + patch this folder)",
                                "readonly  (live/reference only — patches BLOCKED)",
                                "← Back",
                            ])
                            .interact_opt()?;

                        match role_choice {
                            None | Some(2) => {
                                step = PickerStep::Configure { idx, field: 0 };
                            }
                            Some(1) => {
                                rc.role = RepoRole::Readonly;
                                rc.verify_cmd = None;
                                configured[idx] = Some((alias, rc));
                                step = PickerStep::Configure {
                                    idx: idx + 1,
                                    field: 0,
                                };
                            }
                            Some(0) => {
                                rc.role = RepoRole::Editable;
                                configured[idx] = Some((alias, rc));
                                step = PickerStep::Configure { idx, field: 2 };
                            }
                            _ => {}
                        }
                    }
                    _ => {
                        let (alias, mut rc) = configured[idx].clone().unwrap();
                        let verify_default = rc
                            .verify_cmd
                            .clone()
                            .or_else(|| proj.suggested_verify.clone())
                            .unwrap_or_default();

                        let v: String = Input::with_theme(theme)
                            .with_prompt("Verify command (Enter = skip, '..' = back)")
                            .default(verify_default)
                            .allow_empty(true)
                            .interact_text()?;

                        if v.trim() == ".." {
                            step = PickerStep::Configure { idx, field: 1 };
                            continue;
                        }

                        rc.verify_cmd = if v.trim().is_empty() {
                            None
                        } else {
                            Some(v.trim().to_string())
                        };
                        configured[idx] = Some((alias, rc));
                        step = PickerStep::Configure {
                            idx: idx + 1,
                            field: 0,
                        };
                    }
                }
            }
        }
    }
}

enum InitStep {
    Mode,
    SingleName,
    SingleVerify,
    WorkspaceName,
    WorkspacePickRepos,
    WorkspaceHub,
}

pub fn run_init_wizard(
    current_root: &Path,
    out_rel: &Path,
    ai_guide_content: &str,
) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    ui::print_banner(env!("CARGO_PKG_VERSION"), "Interactive Setup Wizard");
    ui::print_info("Tip: Press Esc on menus or type '..' on inputs anytime to go back.");
    let theme = ColorfulTheme::default();

    let mut single_name = current_root
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or("my-project")
        .to_string();
    let mut single_verify = detect_project_stack(current_root)
        .and_then(|(_, v)| v)
        .unwrap_or_else(|| "npm run build".to_string());

    let mut ws_name = "my-product-workspace".to_string();
    let mut ws_selected: Vec<(String, RepoConfig)> = Vec::new();
    let mut step = InitStep::Mode;

    loop {
        match step {
            InitStep::Mode => {
                let mode = Select::with_theme(&theme)
                    .with_prompt("Setup mode select karein (Esc = cancel)")
                    .default(0)
                    .items(&[
                        "Single-Folder Project          (current directory)",
                        "Multi-Folder Product Workspace (scan system & select multiple repos)",
                        "✕ Exit",
                    ])
                    .interact_opt()?;

                match mode {
                    None | Some(2) => {
                        ui::print_info("Setup cancelled.");
                        return Ok(None);
                    }
                    Some(0) => step = InitStep::SingleName,
                    Some(1) => step = InitStep::WorkspaceName,
                    _ => {}
                }
            }

            InitStep::SingleName => {
                let raw: String = Input::with_theme(&theme)
                    .with_prompt("Project name ('..' = back)")
                    .default(single_name.clone())
                    .interact_text()?;
                if raw.trim() == ".." {
                    step = InitStep::Mode;
                    continue;
                }
                single_name = raw.trim().to_string();
                step = InitStep::SingleVerify;
            }

            InitStep::SingleVerify => {
                let raw: String = Input::with_theme(&theme)
                    .with_prompt("Verify command (Enter = skip, '..' = back)")
                    .default(single_verify.clone())
                    .allow_empty(true)
                    .interact_text()?;
                if raw.trim() == ".." {
                    step = InitStep::SingleName;
                    continue;
                }
                single_verify = raw.trim().to_string();

                let cfg = AtlasConfig {
                    mode: Some("single".to_string()),
                    project: Some(single_name.clone()),
                    verify_cmd: if single_verify.is_empty() {
                        None
                    } else {
                        Some(single_verify.clone())
                    },
                    repos: BTreeMap::new(),
                    rules: vec![
                        "Use --skeleton before requesting files > 200 lines".to_string(),
                        "Output surgical SEARCH/REPLACE blocks in ONE bash command targeting atlas/PATCH.md".to_string(),
                    ],
                    ignore: vec!["legacy".to_string(), "tmp".to_string()],
                };

                let out_dir = if out_rel.is_absolute() {
                    out_rel.to_path_buf()
                } else {
                    current_root.join(out_rel)
                };
                fs::create_dir_all(&out_dir)?;
                cfg.save(current_root)?;
                fs::write(out_dir.join("AI_GUIDE.md"), ai_guide_content)?;
                ensure_gitignore(current_root);
                ui::print_success(&format!(
                    "Initialized Single-Folder project in {}",
                    collapse_home(current_root)
                ));
                return Ok(Some(current_root.to_path_buf()));
            }

            InitStep::WorkspaceName => {
                let raw: String = Input::with_theme(&theme)
                    .with_prompt("Product / Workspace name (e.g. fluxfx-suite | '..' = back)")
                    .default(ws_name.clone())
                    .interact_text()?;
                if raw.trim() == ".." {
                    step = InitStep::Mode;
                    continue;
                }
                ws_name = raw.trim().to_string();
                step = InitStep::WorkspacePickRepos;
            }

            InitStep::WorkspacePickRepos => {
                match select_repos_interactive(&theme, current_root)? {
                    Some(repos) if !repos.is_empty() => {
                        ws_selected = repos;
                        step = InitStep::WorkspaceHub;
                    }
                    _ => {
                        step = InitStep::WorkspaceName;
                    }
                }
            }

            InitStep::WorkspaceHub => {
                let default_hub = dirs::home_dir()
                    .map(|h| h.join("Desktop").join(format!("{}-atlas", ws_name)))
                    .unwrap_or_else(|| current_root.join(format!("{}-atlas", ws_name)));

                let hub_choices = vec![
                    format!("Create dedicated hub folder ({})", collapse_home(&default_hub)),
                    format!("Use current folder ({})", collapse_home(current_root)),
                    "Custom hub folder path...".to_string(),
                    "← Back (re-pick folders)".to_string(),
                ];

                let hub_pick = Select::with_theme(&theme)
                    .with_prompt("Workspace hub (.atlas.json + atlas/) kahan save karein? (Esc = back)")
                    .default(0)
                    .items(&hub_choices)
                    .interact_opt()?;

                let hub_root = match hub_pick {
                    None | Some(3) => {
                        step = InitStep::WorkspacePickRepos;
                        continue;
                    }
                    Some(0) => default_hub,
                    Some(1) => current_root.to_path_buf(),
                    Some(2) => {
                        let custom: String = Input::with_theme(&theme)
                            .with_prompt("Hub folder path ('..' = back)")
                            .default(collapse_home(&default_hub))
                            .interact_text()?;
                        if custom.trim() == ".." {
                            continue;
                        }
                        expand_tilde(custom.trim())
                    }
                    _ => continue,
                };

                fs::create_dir_all(&hub_root)?;
                let out_dir = if out_rel.is_absolute() {
                    out_rel.to_path_buf()
                } else {
                    hub_root.join(out_rel)
                };
                fs::create_dir_all(&out_dir)?;

                let mut repos_map = BTreeMap::new();
                let mut readonly_names = Vec::new();
                for (alias, rc) in ws_selected {
                    if rc.role == RepoRole::Readonly {
                        readonly_names.push(alias.clone());
                    }
                    repos_map.insert(alias, rc);
                }

                let mut rules = vec![
                    "Use alias:path syntax for all --focus and FILE: patch targets".to_string(),
                    "Use --skeleton before requesting files > 200 lines; keep slices <= 3,500 tokens".to_string(),
                ];
                if !readonly_names.is_empty() {
                    rules.push(format!(
                        "NEVER emit patches for readonly repos: {}",
                        readonly_names.join(", ")
                    ));
                }

                let cfg = AtlasConfig {
                    mode: Some("workspace".to_string()),
                    project: Some(ws_name.clone()),
                    verify_cmd: None,
                    repos: repos_map,
                    rules,
                    ignore: vec!["legacy".to_string(), "tmp".to_string()],
                };

                cfg.save(&hub_root)?;
                fs::write(out_dir.join("AI_GUIDE.md"), ai_guide_content)?;
                ensure_gitignore(&hub_root);

                ui::print_success(&format!(
                    "Workspace '{}' ready at {}",
                    ws_name,
                    collapse_home(&hub_root)
                ));
                if hub_root != current_root {
                    ui::print_info(&format!(
                        "Next time run commands inside: cd {}",
                        collapse_home(&hub_root)
                    ));
                }
                return Ok(Some(hub_root));
            }
        }
    }
}

pub fn run_add_repo_wizard(hub_root: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    ui::print_banner(env!("CARGO_PKG_VERSION"), "Add Folders to Workspace");
    ui::print_info("Tip: Press Esc on menus or type '..' on inputs anytime to go back.");
    let theme = ColorfulTheme::default();
    let mut cfg = AtlasConfig::load(hub_root);
    let Some(selected) = select_repos_interactive(&theme, hub_root)? else {
        ui::print_info("Cancelled.");
        return Ok(false);
    };
    if selected.is_empty() {
        return Ok(false);
    }
    cfg.mode = Some("workspace".to_string());
    for (alias, rc) in selected {
        cfg.repos.insert(alias, rc);
    }
    cfg.save(hub_root)?;
    ui::print_success("Updated .atlas.json with newly selected folder(s).");
    Ok(true)
}
