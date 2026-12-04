use console::style;
use indicatif::{ProgressBar, ProgressStyle};
use std::time::Duration;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum ChangeKind {
    Created,
    Updated,
    Patched,
    Deleted,
    Same,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Severity {
    Critical,
    High,
    Medium,
}

fn truncate_tag(s: &str, max_len: usize) -> String {
    let mut out: String = s.chars().take(max_len).collect();
    if out.is_empty() {
        out = "root".to_string();
    }
    out
}

pub fn repo_badge(scope: &str) -> String {
    let tag = format!("[{:^8}]", truncate_tag(scope, 8));
    if scope == "atlas" {
        return format!("{}", style(tag).cyan().bold());
    }
    let hash: usize = scope.bytes().map(|b| b as usize).sum();
    match hash % 4 {
        0 => format!("{}", style(tag).magenta().bold()),
        1 => format!("{}", style(tag).blue().bold()),
        2 => format!("{}", style(tag).green().bold()),
        _ => format!("{}", style(tag).yellow().bold()),
    }
}

pub fn log_file_change(kind: ChangeKind, scope: &str, path: &str, detail: &str) {
    let badge = repo_badge(scope);
    let action = match kind {
        ChangeKind::Created => format!("{}", style("CREATED").green().bold()),
        ChangeKind::Updated => format!("{}", style("UPDATED").yellow().bold()),
        ChangeKind::Patched => format!("{}", style("PATCHED").magenta().bold()),
        ChangeKind::Deleted => format!("{}", style("DELETED").red().bold()),
        ChangeKind::Same => format!("{}", style("SAME   ").dim()),
    };
    let path_styled = if scope == "atlas" {
        format!("{}", style(path).cyan().bold())
    } else {
        format!("{}", style(path).white().bold())
    };
    if detail.is_empty() {
        println!("  {} {}  {}", badge, action, path_styled);
    } else {
        println!(
            "  {} {}  {}  {}",
            badge,
            action,
            path_styled,
            style(detail).dim()
        );
    }
}

pub fn log_live_event(ts: &str, kind: ChangeKind, scope: &str, path: &str, detail: &str) {
    let badge = repo_badge(scope);
    let action = match kind {
        ChangeKind::Created => format!("{}", style("CREATED").green().bold()),
        ChangeKind::Updated => format!("{}", style("UPDATED").yellow().bold()),
        ChangeKind::Patched => format!("{}", style("PATCHED").magenta().bold()),
        ChangeKind::Deleted => format!("{}", style("DELETED").red().bold()),
        ChangeKind::Same => format!("{}", style("SAME   ").dim()),
    };
    let path_styled = if scope == "atlas" {
        format!("{}", style(path).cyan().bold())
    } else {
        format!("{}", style(path).white().bold())
    };
    println!(
        "  {} {} {}  {}  {}",
        style(ts).dim(),
        badge,
        action,
        path_styled,
        style(detail).dim()
    );
}

pub fn log_finding(sev: Severity, category: &str, location: &str, message: &str) {
    let sev_badge = match sev {
        Severity::Critical => format!("{}", style("CRITICAL").red().bold()),
        Severity::High => format!("{}", style("HIGH    ").yellow().bold()),
        Severity::Medium => format!("{}", style("MEDIUM  ").blue().bold()),
    };
    let cat = format!("[{:^10}]", truncate_tag(category, 10));
    println!(
        "  {} {}  {}\n             {}",
        sev_badge,
        style(cat).cyan(),
        style(location).white().bold(),
        style(message).dim()
    );
}

pub fn print_output_banner(label: &str, dest_path: &str, detail: &str) {
    println!(
        "\n{} {}  {}  {}",
        style("★").cyan().bold(),
        style(label).cyan().bold(),
        style(dest_path).green().bold().underlined(),
        style(detail).dim()
    );
}

pub fn print_banner(version: &str, mode_label: &str) {
    let title = format!("◈ CODE ATLAS  v{}   {}", version, mode_label);
    let sub = "Polyglot AST · Loophole Auditor · Multi-Repo · Live Tracker";
    let w = title.chars().count().max(sub.chars().count()) + 4;
    let bar = "─".repeat(w);
    let pad_t = " ".repeat(w.saturating_sub(title.chars().count() + 2));
    let pad_s = " ".repeat(w.saturating_sub(sub.chars().count() + 2));

    println!("{}", style(format!("╭{}╮", bar)).cyan());
    println!(
        "{}  {}{}{}",
        style("│").cyan(),
        style(title).white().bold(),
        pad_t,
        style("│").cyan()
    );
    println!(
        "{}  {}{}{}",
        style("│").cyan(),
        style(sub).dim(),
        pad_s,
        style("│").cyan()
    );
    println!("{}", style(format!("╰{}╯", bar)).cyan());
}

pub fn print_section(title: &str) {
    println!("\n{} {}", style("▸").cyan().bold(), style(title).bold());
}

pub fn print_success(msg: &str) {
    println!("{} {}", style("✓").green().bold(), msg);
}

pub fn print_warn(msg: &str) {
    println!("{} {}", style("▲").yellow().bold(), style(msg).yellow());
}

pub fn print_error(msg: &str) {
    eprintln!("{} {}", style("✗").red().bold(), style(msg).red());
}

pub fn print_info(msg: &str) {
    println!("{} {}", style("•").cyan(), style(msg).dim());
}

pub fn spinner(msg: &str) -> ProgressBar {
    let pb = ProgressBar::new_spinner();
    pb.set_style(
        ProgressStyle::with_template("{spinner:.cyan.bold} {msg}")
            .unwrap()
            .tick_strings(&["⠋", "⠙", "⠹", "⠸", "⠼", "⠴", "⠦", "⠧", "⠇", "⠏"]),
    );
    pb.enable_steady_tick(Duration::from_millis(80));
    pb.set_message(msg.to_string());
    pb
}

pub fn print_box(title: &str, lines: &[String]) {
    let mut max_w = title.chars().count() + 2;
    for l in lines {
        max_w = max_w.max(l.chars().count());
    }
    let w = max_w + 4;
    let top_dash = "─".repeat(w.saturating_sub(title.chars().count() + 3));
    println!(
        "{} {} {}",
        style("╭─").cyan(),
        style(title).cyan().bold(),
        style(format!("{}╮", top_dash)).cyan()
    );
    for l in lines {
        let pad = " ".repeat(w.saturating_sub(l.chars().count() + 2));
        println!("{}  {}{}{}", style("│").cyan(), l, pad, style("│").cyan());
    }
    println!("{}", style(format!("╰{}╯", "─".repeat(w))).cyan());
}
