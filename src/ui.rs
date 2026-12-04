use console::style;
use indicatif::{ProgressBar, ProgressStyle};
use std::time::Duration;

pub fn print_banner(version: &str, mode_label: &str) {
    let title = format!("◈ CODE ATLAS  v{}   {}", version, mode_label);
    let sub = "AST Slicer · Multi-Repo Workspace · Token Meter";
    let w = title.chars().count().max(sub.chars().count()) + 4;
    let bar = "─".repeat(w);
    let pad_t = " ".repeat(w.saturating_sub(title.chars().count() + 2));
    let pad_s = " ".repeat(w.saturating_sub(sub.chars().count() + 2));

    println!("{}", style(format!("╭{}╮", bar)).cyan());
    println!(
        "{}  {}{}  {}",
        style("│").cyan(),
        style(title).white().bold(),
        pad_t,
        style("│").cyan()
    );
    println!(
        "{}  {}{}  {}",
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
        println!("{}  {}{} {}", style("│").cyan(), l, pad, style("│").cyan());
    }
    println!("{}", style(format!("╰{}╯", "─".repeat(w))).cyan());
}
