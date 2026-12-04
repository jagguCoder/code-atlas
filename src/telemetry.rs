use crate::ui;
use serde::{Deserialize, Serialize};
use std::fs;
use std::path::Path;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Serialize, Deserialize, Default, Clone)]
pub struct TokenRun {
    pub timestamp_sec: u64,
    pub mode: String,
    pub artifact: String,
    pub tokens_used: usize,
    pub baseline_tokens: usize,
    pub tokens_saved: usize,
    pub saved_pct: f64,
}

#[derive(Serialize, Deserialize, Default)]
pub struct TokenStats {
    pub total_runs: usize,
    pub total_tokens_used: usize,
    pub total_baseline_tokens: usize,
    pub total_tokens_saved: usize,
    pub recent_runs: Vec<TokenRun>,
}

pub fn format_num(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::new();
    let len = s.len();
    for (i, ch) in s.chars().enumerate() {
        if i > 0 && (len - i) % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

pub fn format_compact_tokens(t: usize) -> String {
    if t >= 1000 {
        format!("{:.1}kt", t as f64 / 1000.0)
    } else {
        format!("{}t", t)
    }
}

pub fn saved_pct(used: usize, baseline: usize) -> f64 {
    if baseline == 0 {
        return 0.0;
    }
    let saved = baseline.saturating_sub(used);
    (saved as f64 / baseline as f64) * 100.0
}

pub fn estimate_tokens(text: &str) -> usize {
    if text.is_empty() {
        return 0;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut tokens: usize = 0;
    let mut i = 0;

    while i < chars.len() {
        let c = chars[i];
        if c == '\n' {
            let start = i;
            while i < chars.len() && chars[i] == '\n' {
                i += 1;
            }
            if i - start > 1 {
                tokens += (i - start) - 1;
            }
        } else if c.is_whitespace() {
            let start = i;
            while i < chars.len() && chars[i].is_whitespace() && chars[i] != '\n' {
                i += 1;
            }
            let run = i - start;
            if run >= 4 {
                tokens += run / 4;
            }
        } else if c.is_alphanumeric() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let len = i - start;
            if len <= 6 {
                tokens += 1;
            } else {
                tokens += (len + 3) / 4;
            }
        } else {
            let start = i;
            while i < chars.len()
                && !chars[i].is_whitespace()
                && !chars[i].is_alphanumeric()
                && chars[i] != '_'
                && (i - start) < 2
            {
                i += 1;
            }
            tokens += 1;
        }
    }
    tokens.max(1)
}

fn now_unix_sec() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

pub fn load_token_stats(out_dir: &Path) -> TokenStats {
    let p = out_dir.join("TOKEN_STATS.json");
    if let Ok(raw) = fs::read_to_string(&p) {
        serde_json::from_str(&raw).unwrap_or_default()
    } else {
        TokenStats::default()
    }
}

pub fn record_token_run(
    out_dir: &Path,
    mode: &str,
    artifact: &str,
    tokens_used: usize,
    baseline_tokens: usize,
) -> TokenStats {
    let mut stats = load_token_stats(out_dir);
    let tokens_saved = baseline_tokens.saturating_sub(tokens_used);
    let pct = saved_pct(tokens_used, baseline_tokens);

    stats.total_runs += 1;
    stats.total_tokens_used += tokens_used;
    stats.total_baseline_tokens += baseline_tokens;
    stats.total_tokens_saved += tokens_saved;
    stats.recent_runs.push(TokenRun {
        timestamp_sec: now_unix_sec(),
        mode: mode.to_string(),
        artifact: artifact.to_string(),
        tokens_used,
        baseline_tokens,
        tokens_saved,
        saved_pct: (pct * 10.0).round() / 10.0,
    });
    if stats.recent_runs.len() > 30 {
        let drop_n = stats.recent_runs.len() - 30;
        stats.recent_runs.drain(0..drop_n);
    }

    if let Ok(json) = serde_json::to_string_pretty(&stats) {
        let _ = fs::write(out_dir.join("TOKEN_STATS.json"), json);
    }
    stats
}

pub fn print_cumulative_stats(out_dir: &Path) {
    let stats = load_token_stats(out_dir);
    if stats.total_runs == 0 {
        ui::print_warn("No token telemetry recorded yet. Run `code-atlas` first.");
        return;
    }
    let avg = stats.total_tokens_used / stats.total_runs.max(1);
    let pct = saved_pct(stats.total_tokens_used, stats.total_baseline_tokens);
    let mut lines = vec![
        format!("Runs recorded:       {}", stats.total_runs),
        format!("Total tokens used:   ~{}", format_num(stats.total_tokens_used)),
        format!(
            "Total baseline size: ~{}",
            format_num(stats.total_baseline_tokens)
        ),
        format!(
            "Total tokens saved:  ~{} ({:.1}%)",
            format_num(stats.total_tokens_saved),
            pct
        ),
        format!("Avg tokens per run:  ~{}", format_num(avg)),
    ];
    lines.push("─".repeat(52));
    let start = stats.recent_runs.len().saturating_sub(8);
    for r in &stats.recent_runs[start..] {
        lines.push(format!(
            "[{:<8}] {:<22} ~{:>6} tok ({:.1}% saved)",
            r.mode,
            r.artifact,
            format_num(r.tokens_used),
            r.saved_pct
        ));
    }
    ui::print_box("TOKEN TELEMETRY", &lines);
}
