use crate::parser::SymbolSpan;
use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;
use std::time::UNIX_EPOCH;

#[derive(Serialize, Deserialize, Clone)]
pub struct CachedFile {
    pub len: u64,
    pub mtime_sec: u64,
    pub lang: String,
    pub lines: usize,
    pub tokens: usize,
    pub raw_imports: Vec<String>,
    pub symbols: Vec<SymbolSpan>,
}

#[derive(Serialize, Deserialize, Default)]
pub struct ScanCache {
    pub version: u32,
    pub entries: HashMap<String, CachedFile>,
}

impl ScanCache {
    pub fn load(out_dir: &Path) -> Self {
        let p = out_dir.join("CACHE.json");
        if let Ok(raw) = fs::read_to_string(&p) {
            if let Ok(parsed) = serde_json::from_str::<ScanCache>(&raw) {
                if parsed.version == 3 {
                    return parsed;
                }
            }
        }
        Self::default()
    }

    pub fn save(&self, out_dir: &Path) {
        if let Ok(json) = serde_json::to_string(self) {
            let _ = fs::write(out_dir.join("CACHE.json"), json);
        }
    }
}

pub fn file_mtime_sec(meta: &fs::Metadata) -> u64 {
    meta.modified()
        .ok()
        .and_then(|t| t.duration_since(UNIX_EPOCH).ok())
        .map(|d| d.as_secs())
        .unwrap_or(0)
}
