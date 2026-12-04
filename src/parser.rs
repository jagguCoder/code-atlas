use serde::Serialize;
use std::collections::{HashMap, HashSet};
use std::path::{Component, Path, PathBuf};
use tree_sitter::{Node, Parser as TsParser};

#[derive(Serialize, Clone)]
pub struct SymbolSpan {
    pub name: String,
    pub signature: String,
    pub start_line: usize,
    pub end_line: usize,
}

pub fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

pub fn normalize_path(path: &Path) -> String {
    let mut parts: Vec<String> = Vec::new();
    for comp in path.components() {
        match comp {
            Component::CurDir => {}
            Component::ParentDir => {
                parts.pop();
            }
            Component::Normal(s) => parts.push(s.to_string_lossy().to_string()),
            _ => {}
        }
    }
    parts.join("/")
}

pub fn get_parser(ext: &str) -> Option<(TsParser, &'static str)> {
    let mut parser = TsParser::new();
    match ext {
        "js" | "jsx" | "mjs" | "cjs" => {
            parser
                .set_language(&tree_sitter_javascript::LANGUAGE.into())
                .ok()?;
            Some((parser, "javascript"))
        }
        "ts" => {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into())
                .ok()?;
            Some((parser, "typescript"))
        }
        "tsx" => {
            parser
                .set_language(&tree_sitter_typescript::LANGUAGE_TSX.into())
                .ok()?;
            Some((parser, "tsx"))
        }
        "py" => {
            parser
                .set_language(&tree_sitter_python::LANGUAGE.into())
                .ok()?;
            Some((parser, "python"))
        }
        _ => None,
    }
}

pub fn extract_quoted(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    let chars: Vec<char> = text.chars().collect();
    let mut i = 0;
    while i < chars.len() {
        if chars[i] == '\'' || chars[i] == '"' {
            let quote = chars[i];
            i += 1;
            let start = i;
            while i < chars.len() && chars[i] != quote {
                i += 1;
            }
            if i < chars.len() {
                let s: String = chars[start..i].iter().collect();
                if !s.is_empty() {
                    out.push(s);
                }
            }
        }
        i += 1;
    }
    out
}

fn node_name(node: Node, src: &str) -> Option<String> {
    let n = node.child_by_field_name("name")?;
    let text = src.get(n.byte_range())?.trim();
    if text.is_empty() {
        None
    } else {
        Some(text.to_string())
    }
}

pub fn walk_ast(
    node: Node,
    src: &str,
    lang: &str,
    imports: &mut Vec<String>,
    symbols: &mut Vec<SymbolSpan>,
) {
    let kind = node.kind();
    let raw = src.get(node.byte_range()).unwrap_or("");
    let first_line = raw.lines().next().unwrap_or("").trim();
    let start_line = node.start_position().row + 1;
    let end_line = node.end_position().row + 1;

    if lang == "python" {
        if kind == "import_from_statement" {
            let parts: Vec<&str> = first_line.split_whitespace().collect();
            if parts.len() >= 2 && parts[0] == "from" {
                imports.push(parts[1].to_string());
            }
        } else if kind == "import_statement" {
            if let Some(rest) = first_line.strip_prefix("import ") {
                for item in rest.split(',') {
                    if let Some(mod_name) = item.trim().split_whitespace().next() {
                        imports.push(mod_name.to_string());
                    }
                }
            }
        } else if matches!(kind, "function_definition" | "class_definition") {
            let name = node_name(node, src).unwrap_or_else(|| "anonymous".to_string());
            symbols.push(SymbolSpan {
                name,
                signature: format!("L{}-{}: {}", start_line, end_line, truncate(first_line, 110)),
                start_line,
                end_line,
            });
        }
    } else {
        if kind == "import_statement" || kind == "export_statement" {
            if let Some(source_node) = node.child_by_field_name("source") {
                let spec = src
                    .get(source_node.byte_range())
                    .unwrap_or("")
                    .trim_matches(|c| c == '\'' || c == '"');
                if !spec.is_empty() {
                    imports.push(spec.to_string());
                }
            }
        } else if kind == "call_expression"
            && (first_line.starts_with("require(") || first_line.starts_with("import("))
        {
            for q in extract_quoted(first_line) {
                imports.push(q);
            }
        }

        if matches!(
            kind,
            "function_declaration"
                | "class_declaration"
                | "method_definition"
                | "interface_declaration"
                | "type_alias_declaration"
        ) {
            let name = node_name(node, src).unwrap_or_else(|| "anonymous".to_string());
            symbols.push(SymbolSpan {
                name,
                signature: format!("L{}-{}: {}", start_line, end_line, truncate(first_line, 110)),
                start_line,
                end_line,
            });
        } else if kind == "variable_declarator" {
            let is_exported = node
                .parent()
                .and_then(|p| p.parent())
                .map(|gp| gp.kind() == "export_statement")
                .unwrap_or(false);
            if is_exported || first_line.contains("=>") {
                if let Some(name) = node_name(node, src) {
                    let span_node = node.parent().unwrap_or(node);
                    let s_l = span_node.start_position().row + 1;
                    let e_l = span_node.end_position().row + 1;
                    let prefix = if is_exported { "export const " } else { "const " };
                    symbols.push(SymbolSpan {
                        name,
                        signature: format!("L{}-{}: {}{}", s_l, e_l, prefix, truncate(first_line, 100)),
                        start_line: s_l,
                        end_line: e_l,
                    });
                }
            }
        }
    }

    let mut cursor = node.walk();
    for child in node.children(&mut cursor) {
        walk_ast(child, src, lang, imports, symbols);
    }
}

pub fn extract_skeleton(src: &str, lang: &str, symbols: &[SymbolSpan]) -> String {
    let mut out = String::new();
    let mut import_lines = Vec::new();
    for (idx, line) in src.lines().enumerate() {
        let t = line.trim();
        let is_imp = if lang == "python" {
            t.starts_with("import ") || t.starts_with("from ")
        } else {
            t.starts_with("import ")
                || (t.starts_with("export ") && t.contains(" from "))
        };
        if is_imp {
            import_lines.push(format!("L{}: {}", idx + 1, t));
        }
    }

    if !import_lines.is_empty() {
        out.push_str("// --- IMPORTS ---\n");
        for l in import_lines.iter().take(25) {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }

    out.push_str("// --- SYMBOLS & LINE RANGES (use #SymbolName or :START-END to inspect body) ---\n");
    if symbols.is_empty() {
        for (idx, line) in src.lines().take(25).enumerate() {
            out.push_str(&format!("L{}: {}\n", idx + 1, line));
        }
    } else {
        for sym in symbols {
            out.push_str(&format!("{}  /* #{} */\n", sym.signature, sym.name));
        }
    }
    out
}

pub fn extract_symbol_slice(
    src: &str,
    symbols: &[SymbolSpan],
    query: &str,
) -> Option<(String, String)> {
    let q_low = query.to_lowercase();
    let matched = symbols
        .iter()
        .find(|s| s.name == query)
        .or_else(|| symbols.iter().find(|s| s.name.to_lowercase() == q_low))
        .or_else(|| {
            symbols
                .iter()
                .find(|s| s.name.to_lowercase().contains(&q_low))
        })?;

    let all_lines: Vec<&str> = src.lines().collect();
    if all_lines.is_empty() {
        return None;
    }
    let s = matched.start_line.max(1).min(all_lines.len());
    let e = matched.end_line.max(s).min(all_lines.len());
    let label = format!(
        "#{} (Lines {}-{} of {})",
        matched.name,
        s,
        e,
        all_lines.len()
    );
    Some((label, all_lines[s - 1..e].join("\n")))
}

pub fn resolve_import(
    src_key: &str,
    lang: &str,
    spec: &str,
    all_files: &HashSet<String>,
    pkg_entries: &HashMap<String, String>,
) -> Option<String> {
    if let Some(entry_key) = pkg_entries.get(spec) {
        if all_files.contains(entry_key) {
            return Some(entry_key.clone());
        }
    }

    let (repo_prefix, rel_path) = match src_key.split_once(':') {
        Some((alias, r)) => (Some(alias), r),
        None => (None, src_key),
    };
    let parent = Path::new(rel_path).parent().unwrap_or_else(|| Path::new(""));

    let qualify = |cand: String| -> String {
        match repo_prefix {
            Some(alias) => format!("{}:{}", alias, cand),
            None => cand,
        }
    };

    if lang == "python" {
        let dots = spec.chars().take_while(|&c| c == '.').count();
        let rest = &spec[dots..];
        let base_dir = if dots > 0 {
            let mut p = parent.to_path_buf();
            for _ in 1..dots {
                p.pop();
            }
            p
        } else {
            PathBuf::new()
        };
        let joined = if rest.is_empty() {
            base_dir
        } else {
            base_dir.join(rest.replace('.', "/"))
        };
        let norm = normalize_path(&joined);
        for suffix in [".py", "/__init__.py"] {
            let cand = qualify(format!("{}{}", norm, suffix));
            if all_files.contains(&cand) {
                return Some(cand);
            }
        }
        return None;
    }

    let mut bases: Vec<String> = Vec::new();
    if spec.starts_with('.') {
        bases.push(normalize_path(&parent.join(spec)));
    } else if let Some(stripped) = spec.strip_prefix("@/").or_else(|| spec.strip_prefix("~/")) {
        bases.push(normalize_path(Path::new(stripped)));
        bases.push(normalize_path(&Path::new("src").join(stripped)));
    } else {
        return None;
    }

    let suffixes = [
        "",
        ".ts",
        ".tsx",
        ".js",
        ".jsx",
        ".mjs",
        ".cjs",
        ".css",
        ".scss",
        "/index.ts",
        "/index.tsx",
        "/index.js",
        "/index.jsx",
    ];
    for base in bases {
        for suffix in suffixes {
            let cand = qualify(format!("{}{}", base, suffix));
            if all_files.contains(&cand) {
                return Some(cand);
            }
        }
    }
    None
}
