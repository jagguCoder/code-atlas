use crate::config::{collapse_home, expand_tilde, AtlasConfig, RepoConfig, RepoRole};
use crate::ui;
use dialoguer::{theme::ColorfulTheme, Input, MultiSelect, Select};
use std::collections::{BTreeMap, HashSet, VecDeque};
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Clone)]
pub struct DiscoveredProject {
    pub name: String,
    pub path: PathBuf,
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
    if dir.join("composer.json").exists() {
        return Some(("PHP/WP".to_string(), None));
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
                        path: dir.clone(),
                        display_path,
                        stack,
                        suggested_verify: verify,
                    });
                }
                // Stop diving into already-detected repo roots to keep list clean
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
            // Skip symlinks to avoid loops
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

fn select_repos_interactive(
    theme: &ColorfulTheme,
    current_root: &Path,
) -> Result<Vec<(String, RepoConfig)>, Box<dyn std::error::Error>> {
    let desktop = dirs::home_dir()
        .map(|h| h.join("Desktop"))
        .unwrap_or_else(|| current_root.to_path_buf());
    let home = dirs::home_dir().unwrap_or_else(|| current_root.to_path_buf());
    let parent = current_root
        .parent()
        .map(|p| p.to_path_buf())
        .unwrap_or_else(|| current_root.to_path_buf());

    let scan_choices = vec![
        format!("Desktop ({})", collapse_home(&desktop)),
        format!("Parent folder ({})", collapse_home(&parent)),
        format!("Home directory ({}) [depth 3]", collapse_home(&home)),
        "Custom folder path...".to_string(),
    ];

    let choice = Select::with_theme(theme)
        .with_prompt("System mein kahan folders scan karein?")
        .default(0)
        .items(&scan_choices)
        .interact()?;

    let (scan_root, max_depth) = match choice {
        0 => (desktop, 3),
        1 => (parent, 3),
        2 => (home, 3),
        _ => {
            let raw: String = Input::with_theme(theme)
                .with_prompt("Scan root path (e.g. ~/Projects)")
                .default(collapse_home(current_root))
                .interact_text()?;
            (expand_tilde(raw.trim()), 4)
        }
    };

    let filter: String = Input::with_theme(theme)
        .with_prompt("Quick name filter (optional — e.g. 'flux', Enter for all)")
        .allow_empty(true)
        .interact_text()?;

    let sp = ui::spinner(&format!("Scanning {} for projects...", collapse_home(&scan_root)));
    let discovered = discover_projects(&scan_root, max_depth, &filter);
    sp.finish_and_clear();

    if discovered.is_empty() {
        ui::print_warn(&format!(
            "No project folders found in {} (filter: '{}').",
            collapse_home(&scan_root),
            filter
        ));
        return Ok(Vec::new());
    }

    ui::print_success(&format!(
        "Found {} project folder(s) in {}",
        discovered.len(),
        collapse_home(&scan_root)
    ));

    let display_items: Vec<String> = discovered
        .iter()
        .map(|p| format!("{:<22} {:<10}  {}", p.name, format!("[{}]", p.stack), p.display_path))
        .collect();

    let picked_indices = MultiSelect::with_theme(theme)
        .with_prompt("Space se folders select karein, Enter se confirm karein")
        .items(&display_items)
        .max_length(14)
        .interact()?;

    if picked_indices.is_empty() {
        ui::print_warn("Koi folder select nahi kiya gaya.");
        return Ok(Vec::new());
    }

    let mut repos: Vec<(String, RepoConfig)> = Vec::new();
    ui::print_section("Configure Selected Folders (Alias & Role)");

    for idx in picked_indices {
        let proj = &discovered[idx];
        println!();
        ui::print_info(&format!("Folder: {} ({})", proj.display_path, proj.stack));

        let alias: String = Input::with_theme(theme)
            .with_prompt("Short alias")
            .default(proj.name.clone())
            .interact_text()?;

        let role_choice = Select::with_theme(theme)
            .with_prompt(&format!("Role for '{}'", alias))
            .default(0)
            .items(&[
                "editable  (AI can read + patch this folder)",
                "readonly  (live/reference only — patches BLOCKED)",
            ])
            .interact()?;
        let role = if role_choice == 1 {
            RepoRole::Readonly
        } else {
            RepoRole::Editable
        };

        let verify_default = proj.suggested_verify.clone().unwrap_or_default();
        let verify_cmd = if role == RepoRole::Editable {
            let v: String = Input::with_theme(theme)
                .with_prompt("Verify command (Enter to skip)")
                .default(verify_default)
                .allow_empty(true)
                .interact_text()?;
            if v.trim().is_empty() {
                None
            } else {
                Some(v.trim().to_string())
            }
        } else {
            None
        };

        repos.push((
            alias.trim().to_string(),
            RepoConfig {
                path: proj.display_path.clone(),
                role,
                stack: Some(proj.stack.clone()),
                verify_cmd,
            },
        ));
    }

    Ok(repos)
}

pub fn run_init_wizard(
    current_root: &Path,
    out_rel: &Path,
    ai_guide_content: &str,
) -> Result<Option<PathBuf>, Box<dyn std::error::Error>> {
    ui::print_banner(env!("CARGO_PKG_VERSION"), "Interactive Setup Wizard");
    let theme = ColorfulTheme::default();

    let mode = Select::with_theme(&theme)
        .with_prompt("Setup mode select karein")
        .default(0)
        .items(&[
            "Single-Folder Project         (current directory)",
            "Multi-Folder Product Workspace (scan system & select multiple repos)",
        ])
        .interact()?;

    if mode == 0 {
        let default_name = current_root
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("my-project")
            .to_string();
        let detected_verify = detect_project_stack(current_root)
            .and_then(|(_, v)| v)
            .unwrap_or_else(|| "npm run build".to_string());

        let project: String = Input::with_theme(&theme)
            .with_prompt("Project name")
            .default(default_name)
            .interact_text()?;
        let verify: String = Input::with_theme(&theme)
            .with_prompt("Verify command (Enter to skip)")
            .default(detected_verify)
            .allow_empty(true)
            .interact_text()?;

        let cfg = AtlasConfig {
            mode: Some("single".to_string()),
            project: Some(project.trim().to_string()),
            verify_cmd: if verify.trim().is_empty() {
                None
            } else {
                Some(verify.trim().to_string())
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
        ui::print_success(&format!("Initialized Single-Folder project in {}", collapse_home(current_root)));
        return Ok(Some(current_root.to_path_buf()));
    }

    // Multi-Folder Workspace Mode
    let ws_name: String = Input::with_theme(&theme)
        .with_prompt("Product / Workspace name (e.g. fluxfx-suite)")
        .default("my-product-workspace".to_string())
        .interact_text()?;

    let selected = select_repos_interactive(&theme, current_root)?;
    if selected.is_empty() {
        return Ok(None);
    }

    let default_hub = dirs::home_dir()
        .map(|h| h.join("Desktop").join(format!("{}-atlas", ws_name.trim())))
        .unwrap_or_else(|| current_root.join(format!("{}-atlas", ws_name.trim())));

    let hub_choices = vec![
        format!("Create dedicated hub folder ({})", collapse_home(&default_hub)),
        format!("Use current folder ({})", collapse_home(current_root)),
        "Custom hub folder path...".to_string(),
    ];

    let hub_pick = Select::with_theme(&theme)
        .with_prompt("Workspace hub (.atlas.json + visible atlas/) kahan save karein?")
        .default(0)
        .items(&hub_choices)
        .interact()?;

    let hub_root = match hub_pick {
        0 => default_hub,
        1 => current_root.to_path_buf(),
        _ => {
            let custom: String = Input::with_theme(&theme)
                .with_prompt("Hub folder path")
                .default(collapse_home(&default_hub))
                .interact_text()?;
            expand_tilde(custom.trim())
        }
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
    for (alias, rc) in selected {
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
        project: Some(ws_name.trim().to_string()),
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
        ws_name.trim(),
        collapse_home(&hub_root)
    ));
    if hub_root != current_root {
        ui::print_info(&format!(
            "Next time run commands inside: cd {}",
            collapse_home(&hub_root)
        ));
    }
    Ok(Some(hub_root))
}

pub fn run_add_repo_wizard(hub_root: &Path) -> Result<bool, Box<dyn std::error::Error>> {
    ui::print_banner(env!("CARGO_PKG_VERSION"), "Add Folders to Workspace");
    let theme = ColorfulTheme::default();
    let mut cfg = AtlasConfig::load(hub_root);
    let selected = select_repos_interactive(&theme, hub_root)?;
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
