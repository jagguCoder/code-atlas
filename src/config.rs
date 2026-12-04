use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fs;
use std::path::{Path, PathBuf};

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq, Debug)]
#[serde(rename_all = "lowercase")]
pub enum RepoRole {
    Editable,
    Readonly,
}

impl Default for RepoRole {
    fn default() -> Self {
        RepoRole::Editable
    }
}

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct RepoConfig {
    pub path: String,
    #[serde(default)]
    pub role: RepoRole,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stack: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verify_cmd: Option<String>,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct AtlasConfig {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub mode: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub project: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub verify_cmd: Option<String>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub repos: BTreeMap<String, RepoConfig>,
    #[serde(default)]
    pub rules: Vec<String>,
    #[serde(default)]
    pub ignore: Vec<String>,
}

impl AtlasConfig {
    pub fn is_workspace(&self) -> bool {
        self.mode.as_deref() == Some("workspace") || !self.repos.is_empty()
    }

    pub fn load(root: &Path) -> Self {
        let p = root.join(".atlas.json");
        if p.exists() {
            fs::read_to_string(&p)
                .ok()
                .and_then(|s| serde_json::from_str(&s).ok())
                .unwrap_or_default()
        } else {
            Self::default()
        }
    }

    pub fn save(&self, root: &Path) -> Result<PathBuf, Box<dyn std::error::Error>> {
        let p = root.join(".atlas.json");
        fs::write(&p, serde_json::to_string_pretty(self)?)?;
        Ok(p)
    }
}

pub fn expand_tilde(raw: &str) -> PathBuf {
    if raw == "~" {
        if let Some(h) = dirs::home_dir() {
            return h;
        }
    }
    if let Some(rest) = raw.strip_prefix("~/") {
        if let Some(h) = dirs::home_dir() {
            return h.join(rest);
        }
    }
    PathBuf::from(raw)
}

pub fn resolve_repo_path(hub_root: &Path, raw: &str) -> PathBuf {
    let expanded = expand_tilde(raw);
    if expanded.is_absolute() {
        expanded
    } else {
        hub_root.join(expanded)
    }
}

pub fn collapse_home(path: &Path) -> String {
    if let Some(home) = dirs::home_dir() {
        if let Ok(rel) = path.strip_prefix(&home) {
            return format!("~/{}", rel.to_string_lossy().replace('\\', "/"));
        }
    }
    path.to_string_lossy().replace('\\', "/")
}
