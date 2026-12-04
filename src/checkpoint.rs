use crate::config::collapse_home;
use crate::ui::{self, ChangeKind};
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Clone)]
pub struct CheckpointEntry {
    pub display_key: String,
    pub abs_path: String,
    pub scope: String,
    pub existed: bool,
    pub content: Option<String>,
}

#[derive(Serialize, Deserialize)]
struct CheckpointFile {
    timestamp_ms: u128,
    patch_source: String,
    entries: Vec<CheckpointEntry>,
}

pub fn save_checkpoint(
    out_dir: &Path,
    patch_source: &str,
    entries: Vec<CheckpointEntry>,
) -> Result<PathBuf, String> {
    let dir = out_dir.join("checkpoints");
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;

    let ts = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis())
        .unwrap_or(0);

    let cp = CheckpointFile {
        timestamp_ms: ts,
        patch_source: patch_source.to_string(),
        entries,
    };

    let path = dir.join(format!("cp-{:016}.json", ts));
    let json = serde_json::to_string_pretty(&cp).map_err(|e| e.to_string())?;
    fs::write(&path, json).map_err(|e| e.to_string())?;

    // Keep latest 10 checkpoints only
    if let Ok(rd) = fs::read_dir(&dir) {
        let mut files: Vec<PathBuf> = rd
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
            .collect();
        files.sort();
        if files.len() > 10 {
            for old in &files[..files.len() - 10] {
                let _ = fs::remove_file(old);
            }
        }
    }

    Ok(path)
}

pub fn undo_last_patch(out_dir: &Path) -> Result<(), String> {
    let dir = out_dir.join("checkpoints");
    if !dir.exists() {
        return Err("No checkpoints found in atlas/checkpoints/. Apply a patch first.".to_string());
    }

    let mut files: Vec<PathBuf> = fs::read_dir(&dir)
        .map_err(|e| e.to_string())?
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("json"))
        .collect();
    files.sort();

    let Some(latest) = files.pop() else {
        return Err("No remaining checkpoints to undo.".to_string());
    };

    let raw = fs::read_to_string(&latest).map_err(|e| e.to_string())?;
    let cp: CheckpointFile = serde_json::from_str(&raw).map_err(|e| e.to_string())?;

    ui::print_section(&format!(
        "Rolling Back Patch ({} file(s) from {})",
        cp.entries.len(),
        cp.patch_source
    ));

    for entry in &cp.entries {
        let target = PathBuf::from(&entry.abs_path);
        if entry.existed {
            if let Some(old_content) = &entry.content {
                if let Some(parent) = target.parent() {
                    let _ = fs::create_dir_all(parent);
                }
                fs::write(&target, old_content).map_err(|e| e.to_string())?;
                ui::log_file_change(
                    ChangeKind::Updated,
                    &entry.scope,
                    &entry.display_key,
                    &format!("(restored -> {})", collapse_home(&target)),
                );
            }
        } else if target.exists() {
            fs::remove_file(&target).map_err(|e| e.to_string())?;
            ui::log_file_change(
                ChangeKind::Deleted,
                &entry.scope,
                &entry.display_key,
                &format!("(removed newly created file -> {})", collapse_home(&target)),
            );
        }
    }

    let _ = fs::remove_file(&latest);
    ui::print_success(&format!(
        "Rollback complete ({} earlier checkpoint(s) still available).",
        files.len()
    ));
    Ok(())
}
