use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Component, Path, PathBuf};
use tree_sitter::{Node, Parser as TsParser};

#[derive(Serialize, Deserialize, Clone)]
pub struct SymbolSpan {
    pub name: String,
    pub signature: String,
    pub start_line: usize,
    pub end_line: usize,
}

#[derive(Clone, Debug)]
pub struct TsAlias {
    pub repo: Option<String>,
    pub prefix: String,
    pub target: String,
}

fn truncate(s: &str, max_chars: usize) -> String {
    s.chars().take(max_chars).collect()
}

fn normalize_path(path: &Path) -> String {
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

fn strip_jsonc_comments(raw: &str) -> String {
    let mut out = String::new();
    for line in raw.lines() {
        let t = line.trim();
        if t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            continue;
        }
        out.push_str(line);
        out.push('\n');
    }
    out
}

pub fn load_tsconfig_aliases(scan_root: &Path, repo_alias: Option<&str>) -> Vec<TsAlias> {
    let mut aliases = Vec::new();
    for fname in ["tsconfig.json", "jsconfig.json"] {
        let p = scan_root.join(fname);
        let Ok(raw) = fs::read_to_string(&p) else {
            continue;
        };
        let cleaned = strip_jsonc_comments(&raw);
        let Ok(val) = serde_json::from_str::<serde_json::Value>(&cleaned) else {
            continue;
        };
        let base_url = val
            .pointer("/compilerOptions/baseUrl")
            .and_then(|v| v.as_str())
            .unwrap_or(".");
        let Some(paths_obj) = val
            .pointer("/compilerOptions/paths")
            .and_then(|v| v.as_object())
        else {
            continue;
        };

        for (k, v) in paths_obj {
            let prefix = k.trim_end_matches('*').to_string();
            let Some(first_target) = v
                .as_array()
                .and_then(|a| a.first())
                .and_then(|s| s.as_str())
            else {
                continue;
            };
            let clean_t = first_target.trim_end_matches('*');
            let joined = normalize_path(&Path::new(base_url).join(clean_t));
            if !prefix.is_empty() {
                aliases.push(TsAlias {
                    repo: repo_alias.map(|s| s.to_string()),
                    prefix,
                    target: joined,
                });
            }
        }
        break;
    }
    aliases
}

pub fn should_index_file(path: &Path) -> bool {
    let Some(name) = path.file_name().and_then(|s| s.to_str()) else {
        return false;
    };
    let low_name = name.to_lowercase();

    if matches!(
        low_name.as_str(),
        "package-lock.json" | "pnpm-lock.yaml" | "yarn.lock" | "bun.lock" | "bun.lockb"
            | "cargo.lock" | "composer.lock" | "poetry.lock" | "gemfile.lock"
            | "go.sum" | "pipfile.lock" | ".ds_store"
    ) {
        return false;
    }
    if low_name.ends_with(".min.js")
        || low_name.ends_with(".min.css")
        || low_name.ends_with(".map")
        || low_name.ends_with(".snap")
    {
        return false;
    }

    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();

    if matches!(
        ext.as_str(),
        "png" | "jpg" | "jpeg" | "gif" | "webp" | "avif" | "ico" | "bmp" | "svg"
            | "pdf" | "zip" | "tar" | "gz" | "bz2" | "xz" | "rar" | "7z"
            | "mp4" | "mov" | "webm" | "avi" | "mkv" | "mp3" | "wav" | "ogg" | "flac"
            | "ttf" | "otf" | "woff" | "woff2" | "eot" | "wasm" | "exe" | "dll"
            | "so" | "dylib" | "bin" | "db" | "sqlite" | "sqlite3" | "pyc" | "pyo"
            | "class" | "o" | "a" | "glb" | "gltf" | "fbx" | "obj" | "psd" | "ai"
            | "fig" | "vsix" | "jar" | "apk" | "ipa" | "lock" | "log" | "csv" | "tsv"
    ) {
        return false;
    }

    if ext.is_empty() {
        return matches!(
            low_name.as_str(),
            "dockerfile" | "makefile" | "procfile" | "gemfile" | "rakefile" | "vagrantfile" | "justfile"
        );
    }
    true
}

fn get_ts_parser(ext: &str) -> Option<(TsParser, &'static str)> {
    let mut parser = TsParser::new();
    match ext {
        "js" | "jsx" | "mjs" | "cjs" => {
            parser.set_language(&tree_sitter_javascript::LANGUAGE.into()).ok()?;
            Some((parser, "javascript"))
        }
        "ts" | "mts" | "cts" => {
            parser.set_language(&tree_sitter_typescript::LANGUAGE_TYPESCRIPT.into()).ok()?;
            Some((parser, "typescript"))
        }
        "tsx" => {
            parser.set_language(&tree_sitter_typescript::LANGUAGE_TSX.into()).ok()?;
            Some((parser, "tsx"))
        }
        "py" | "pyi" => {
            parser.set_language(&tree_sitter_python::LANGUAGE.into()).ok()?;
            Some((parser, "python"))
        }
        _ => None,
    }
}

fn extract_quoted(text: &str) -> Vec<String> {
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
    if text.is_empty() { None } else { Some(text.to_string()) }
}

fn walk_ast(
    node: Node,
    src: &str,
    lang: &str,
    line_offset: usize,
    imports: &mut Vec<String>,
    symbols: &mut Vec<SymbolSpan>,
) {
    let kind = node.kind();
    let raw = src.get(node.byte_range()).unwrap_or("");
    let first_line = raw.lines().next().unwrap_or("").trim();
    let start_line = node.start_position().row + 1 + line_offset;
    let end_line = node.end_position().row + 1 + line_offset;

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
            "function_declaration" | "class_declaration" | "method_definition"
                | "interface_declaration" | "type_alias_declaration"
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
                    let s_l = span_node.start_position().row + 1 + line_offset;
                    let e_l = span_node.end_position().row + 1 + line_offset;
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
        walk_ast(child, src, lang, line_offset, imports, symbols);
    }
}

fn find_brace_end_line(lines: &[&str], start_idx: usize) -> usize {
    let mut depth: i32 = 0;
    let mut opened = false;
    for i in start_idx..lines.len() {
        for ch in lines[i].chars() {
            if ch == '{' {
                depth += 1;
                opened = true;
            } else if ch == '}' {
                depth -= 1;
            }
        }
        if opened && depth <= 0 {
            return i + 1;
        }
        if !opened && i >= start_idx + 4 {
            return start_idx + 1;
        }
    }
    start_idx + 1
}

fn find_indent_end_line(lines: &[&str], start_idx: usize) -> usize {
    let base_indent = lines[start_idx].chars().take_while(|c| c.is_whitespace()).count();
    let mut last_non_empty = start_idx + 1;
    for i in (start_idx + 1)..lines.len() {
        let t = lines[i].trim();
        if t.is_empty() {
            continue;
        }
        let indent = lines[i].chars().take_while(|c| c.is_whitespace()).count();
        if indent <= base_indent {
            if t == "end" || t == "}" || t == "fi" || t == "done" {
                return i + 1;
            }
            return last_non_empty;
        }
        last_non_empty = i + 1;
    }
    last_non_empty
}

fn first_ident(s: &str) -> String {
    let cleaned = s.trim_start_matches(|c: char| !c.is_alphanumeric() && c != '_');
    let ident: String = cleaned
        .chars()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '-' || *c == '$')
        .collect();
    if ident.is_empty() { "item".to_string() } else { ident }
}

fn extract_after_keyword(line: &str, kw: &str) -> Option<String> {
    let idx = line.find(kw)?;
    if idx > 0 {
        let prev = line[..idx].chars().last()?;
        if prev.is_alphanumeric() || prev == '_' {
            return None;
        }
    }
    let after = &line[idx + kw.len()..];
    let first = after.chars().next()?;
    if !first.is_whitespace() && first != '(' && first != '<' {
        return None;
    }
    let name = first_ident(after);
    if name == "item" { None } else { Some(name) }
}

fn analyze_component_or_html(
    content: &str,
    ext: &str,
    imports: &mut Vec<String>,
    symbols: &mut Vec<SymbolSpan>,
) {
    let lines: Vec<&str> = content.lines().collect();
    let mut script_blocks: Vec<(usize, String)> = Vec::new();
    let mut idx = 0;

    if ext == "astro" {
        while idx < lines.len() && lines[idx].trim().is_empty() {
            idx += 1;
        }
        if idx < lines.len() && lines[idx].trim() == "---" {
            let start = idx + 1;
            let mut end = start;
            while end < lines.len() && lines[end].trim() != "---" {
                end += 1;
            }
            if end < lines.len() {
                script_blocks.push((start, lines[start..end].join("\n")));
                idx = end + 1;
            }
        }
    }

    let mut i = idx;
    while i < lines.len() {
        let trimmed = lines[i].trim();
        let low = trimmed.to_lowercase();

        if low.contains("<link") && low.contains("href=") {
            for q in extract_quoted(trimmed) {
                if q.ends_with(".css") || q.ends_with(".scss") || q.starts_with('.') || q.starts_with('/') {
                    imports.push(q);
                }
            }
        }
        if low.starts_with("@import") || low.starts_with("@use") {
            imports.extend(extract_quoted(trimmed));
        }

        if low.contains("<script") {
            if low.contains("src=") {
                for q in extract_quoted(trimmed) {
                    if q.contains('/') || q.contains('.') {
                        imports.push(q);
                    }
                }
                i += 1;
                continue;
            }
            if let Some(gt) = trimmed.find('>') {
                if let Some(close_pos) = low.find("</script>") {
                    if close_pos > gt + 1 {
                        script_blocks.push((i, trimmed[gt + 1..close_pos].to_string()));
                    }
                    i += 1;
                    continue;
                }
                let start_line = i + 1;
                let mut end_line = start_line;
                while end_line < lines.len()
                    && !lines[end_line].to_lowercase().contains("</script>")
                {
                    end_line += 1;
                }
                if end_line > start_line {
                    script_blocks.push((start_line, lines[start_line..end_line].join("\n")));
                }
                i = end_line + 1;
                continue;
            }
        }

        if (low.starts_with("<section") || low.starts_with("<main") || low.starts_with("<template"))
            && low.contains("id=")
        {
            if let Some(id_pos) = low.find("id=") {
                if let Some(id_val) = extract_quoted(&trimmed[id_pos..]).into_iter().next() {
                    symbols.push(SymbolSpan {
                        name: format!("#{}", id_val),
                        signature: format!("L{}: {}", i + 1, truncate(trimmed, 100)),
                        start_line: i + 1,
                        end_line: i + 1,
                    });
                }
            }
        }
        i += 1;
    }

    let mut ts_parser = TsParser::new();
    if ts_parser
        .set_language(&tree_sitter_typescript::LANGUAGE_TSX.into())
        .is_ok()
    {
        for (line_offset, code) in script_blocks {
            if let Some(tree) = ts_parser.parse(&code, None) {
                walk_ast(tree.root_node(), &code, "tsx", line_offset, imports, symbols);
            }
        }
    }
}

fn analyze_markdown_or_mdx(content: &str, imports: &mut Vec<String>, symbols: &mut Vec<SymbolSpan>) {
    let lines: Vec<&str> = content.lines().collect();
    let mut headings: Vec<(usize, usize, String, String)> = Vec::new();
    let mut in_fence = false;

    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if t.starts_with("import ") && t.contains(" from ") {
            imports.extend(extract_quoted(t));
        }
        if t.starts_with('#') {
            let level = t.chars().take_while(|&c| c == '#').count();
            if level <= 3 && t.chars().nth(level) == Some(' ') {
                let title = t[level..].trim().to_string();
                let slug = title
                    .chars()
                    .map(|c| if c.is_alphanumeric() { c } else { '_' })
                    .collect::<String>()
                    .trim_matches('_')
                    .to_string();
                headings.push((idx + 1, level, slug, truncate(t, 100)));
            }
        }
    }

    for i in 0..headings.len() {
        let (start, level, ref slug, ref sig) = headings[i];
        let mut end = lines.len();
        for j in (i + 1)..headings.len() {
            if headings[j].1 <= level {
                end = headings[j].0.saturating_sub(1).max(start);
                break;
            }
        }
        symbols.push(SymbolSpan {
            name: slug.clone(),
            signature: format!("L{}-{}: {}", start, end, sig),
            start_line: start,
            end_line: end,
        });
    }
}

fn analyze_structured_config(content: &str, ext: &str, symbols: &mut Vec<SymbolSpan>) {
    let lines: Vec<&str> = content.lines().collect();
    if ext == "json" || ext == "jsonc" {
        for (idx, line) in lines.iter().enumerate() {
            let indent = line.chars().take_while(|c| *c == ' ' || *c == '\t').count();
            let t = line.trim();
            if indent <= 2 && t.starts_with('"') && t.contains("\":") {
                if let Some(key) = extract_quoted(t).into_iter().next() {
                    let end = if t.ends_with('{') || t.ends_with('[') {
                        find_brace_end_line(&lines, idx)
                    } else {
                        idx + 1
                    };
                    symbols.push(SymbolSpan {
                        name: key,
                        signature: format!("L{}-{}: {}", idx + 1, end, truncate(t, 100)),
                        start_line: idx + 1,
                        end_line: end,
                    });
                }
            }
        }
    } else if ext == "toml" || ext == "ini" {
        for (idx, line) in lines.iter().enumerate() {
            let t = line.trim();
            if t.starts_with('[') && t.ends_with(']') {
                let name = t.trim_matches(|c| c == '[' || c == ']').to_string();
                symbols.push(SymbolSpan {
                    name,
                    signature: format!("L{}: {}", idx + 1, truncate(t, 100)),
                    start_line: idx + 1,
                    end_line: idx + 1,
                });
            }
        }
    } else {
        for (idx, line) in lines.iter().enumerate() {
            if line.starts_with(' ') || line.starts_with('\t') {
                continue;
            }
            let t = line.trim();
            if t.is_empty() || t.starts_with('#') || t == "---" {
                continue;
            }
            if let Some((k, _)) = t.split_once(':').or_else(|| t.split_once('=')) {
                let key = k.trim().to_string();
                if !key.is_empty() {
                    let end = find_indent_end_line(&lines, idx);
                    symbols.push(SymbolSpan {
                        name: key,
                        signature: format!("L{}-{}: {}", idx + 1, end, truncate(t, 100)),
                        start_line: idx + 1,
                        end_line: end,
                    });
                }
            }
        }
    }
}

fn analyze_polyglot_code(
    content: &str,
    lang: &str,
    imports: &mut Vec<String>,
    symbols: &mut Vec<SymbolSpan>,
) {
    let lines: Vec<&str> = content.lines().collect();
    let indent_based = matches!(lang, "ruby" | "elixir" | "lua" | "bash" | "yaml");

    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") || t.starts_with("/*") || t.starts_with('*') {
            continue;
        }
        if t.starts_with('#') && !matches!(lang, "c" | "cpp") {
            continue;
        }

        match lang {
            "rust" => {
                if let Some(rest) = t.strip_prefix("mod ").or_else(|| t.strip_prefix("pub mod ")) {
                    imports.push(format!("mod:{}", first_ident(rest)));
                } else if t.starts_with("use ") || t.starts_with("pub use ") {
                    let cleaned = t
                        .trim_start_matches("pub ")
                        .trim_start_matches("use ")
                        .trim_end_matches(';')
                        .trim();
                    imports.push(cleaned.to_string());
                }
            }
            "c" | "cpp" => {
                if t.starts_with("#include") {
                    imports.extend(extract_quoted(t));
                }
            }
            "go" => {
                if t.starts_with("import ") || (t.starts_with('"') && t.ends_with('"')) {
                    imports.extend(extract_quoted(t));
                }
            }
            "php" => {
                if t.starts_with("require") || t.starts_with("include") {
                    imports.extend(extract_quoted(t));
                } else if let Some(rest) = t.strip_prefix("use ") {
                    imports.push(rest.trim_end_matches(';').trim().to_string());
                }
            }
            "css" | "scss" | "sass" | "less" => {
                if t.starts_with("@import") || t.starts_with("@use") || t.starts_with("@forward") {
                    imports.extend(extract_quoted(t));
                }
            }
            _ => {
                if t.starts_with("import ")
                    || t.starts_with("using ")
                    || t.starts_with("require ")
                    || t.starts_with("require_relative ")
                    || t.starts_with("source ")
                {
                    let qs = extract_quoted(t);
                    if !qs.is_empty() {
                        imports.extend(qs);
                    } else if let Some(rest) = t.split_whitespace().nth(1) {
                        imports.push(rest.trim_end_matches(';').to_string());
                    }
                }
            }
        }

        let mut sym_name: Option<String> = None;

        if matches!(lang, "css" | "scss" | "sass" | "less") {
            if t.starts_with("@keyframes ")
                || t.starts_with("@mixin ")
                || (t.ends_with('{') && (t.starts_with('.') || t.starts_with('#') || t.starts_with(":root")))
            {
                sym_name = Some(t.split_whitespace().next().unwrap_or("rule").to_string());
            }
        } else if lang == "sql" {
            if t.to_uppercase().starts_with("CREATE ") {
                let parts: Vec<&str> = t.split_whitespace().collect();
                if let Some(last) = parts.iter().find(|p| {
                    let u = p.to_uppercase();
                    !matches!(
                        u.as_str(),
                        "CREATE" | "OR" | "REPLACE" | "TEMP" | "TEMPORARY" | "TABLE" | "VIEW"
                            | "FUNCTION" | "PROCEDURE" | "INDEX" | "TRIGGER" | "IF" | "NOT" | "EXISTS"
                    )
                }) {
                    sym_name = Some(first_ident(last));
                }
            }
        } else if lang == "glsl" {
            if t.contains('(') && t.ends_with('{') && !t.starts_with("if") && !t.starts_with("for") && !t.starts_with("while") {
                if let Some(before_paren) = t.split('(').next() {
                    if let Some(fn_name) = before_paren.split_whitespace().last() {
                        sym_name = Some(first_ident(fn_name));
                    }
                }
            }
        } else {
            let keywords = [
                "fn", "func", "function", "def", "defp", "class", "struct", "enum", "trait",
                "interface", "impl", "type", "module", "namespace", "record", "protocol",
                "extension", "model", "service", "message", "contract",
            ];
            for kw in keywords {
                if let Some(name) = extract_after_keyword(t, kw) {
                    let starts_decl = t.starts_with(kw)
                        || t.starts_with("pub ")
                        || t.starts_with("public ")
                        || t.starts_with("private ")
                        || t.starts_with("protected ")
                        || t.starts_with("export ")
                        || t.starts_with("async ")
                        || t.starts_with("static ")
                        || t.starts_with("abstract ")
                        || t.starts_with("final ")
                        || t.starts_with("override ")
                        || t.starts_with("inline ")
                        || t.starts_with("virtual ")
                        || t.starts_with("extern ")
                        || t.starts_with("template");
                    if starts_decl {
                        sym_name = Some(name);
                        break;
                    }
                }
            }
        }

        if let Some(name) = sym_name {
            let end_line = if indent_based {
                find_indent_end_line(&lines, idx)
            } else {
                find_brace_end_line(&lines, idx)
            };
            symbols.push(SymbolSpan {
                name,
                signature: format!("L{}-{}: {}", idx + 1, end_line, truncate(t, 110)),
                start_line: idx + 1,
                end_line,
            });
        }
    }
}

pub fn analyze_file(path: &Path, content: &str) -> Option<(String, Vec<String>, Vec<SymbolSpan>)> {
    let ext = path
        .extension()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();
    let file_name = path
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or("")
        .to_lowercase();

    let mut imports = Vec::new();
    let mut symbols = Vec::new();

    if let Some((mut parser, lang)) = get_ts_parser(&ext) {
        let tree = parser.parse(content, None)?;
        walk_ast(tree.root_node(), content, lang, 0, &mut imports, &mut symbols);
        imports.sort();
        imports.dedup();
        return Some((lang.to_string(), imports, symbols));
    }

    if matches!(ext.as_str(), "astro" | "vue" | "svelte" | "html" | "htm") {
        analyze_component_or_html(content, &ext, &mut imports, &mut symbols);
        imports.sort();
        imports.dedup();
        return Some((ext, imports, symbols));
    }

    if matches!(ext.as_str(), "md" | "mdx") {
        analyze_markdown_or_mdx(content, &mut imports, &mut symbols);
        imports.sort();
        imports.dedup();
        return Some((ext, imports, symbols));
    }

    if matches!(ext.as_str(), "json" | "jsonc" | "yaml" | "yml" | "toml" | "ini") {
        analyze_structured_config(content, &ext, &mut symbols);
        return Some((ext, imports, symbols));
    }

    let lang = match ext.as_str() {
        "rs" => "rust",
        "go" => "go",
        "php" | "phtml" => "php",
        "c" | "h" => "c",
        "cpp" | "cc" | "cxx" | "hpp" | "hh" | "hxx" => "cpp",
        "java" => "java",
        "kt" | "kts" => "kotlin",
        "cs" => "csharp",
        "swift" => "swift",
        "dart" => "dart",
        "rb" => "ruby",
        "ex" | "exs" => "elixir",
        "lua" => "lua",
        "zig" => "zig",
        "scala" => "scala",
        "sh" | "bash" | "zsh" => "bash",
        "ps1" => "powershell",
        "sql" => "sql",
        "glsl" | "vert" | "frag" | "wgsl" | "hlsl" => "glsl",
        "sol" => "solidity",
        "prisma" => "prisma",
        "graphql" | "gql" => "graphql",
        "proto" => "protobuf",
        "css" => "css",
        "scss" => "scss",
        "sass" => "sass",
        "less" => "less",
        "" => match file_name.as_str() {
            "dockerfile" => "dockerfile",
            "makefile" => "makefile",
            _ => "text",
        },
        other => other,
    };

    analyze_polyglot_code(content, lang, &mut imports, &mut symbols);
    imports.sort();
    imports.dedup();
    Some((lang.to_string(), imports, symbols))
}

pub fn extract_skeleton(src: &str, _lang: &str, symbols: &[SymbolSpan]) -> String {
    let mut out = String::new();
    let mut import_lines = Vec::new();
    for (idx, line) in src.lines().enumerate() {
        let t = line.trim();
        let is_imp = t.starts_with("import ")
            || t.starts_with("from ")
            || t.starts_with("use ")
            || t.starts_with("pub use ")
            || t.starts_with("mod ")
            || t.starts_with("#include")
            || t.starts_with("using ")
            || t.starts_with("require")
            || t.starts_with("@import")
            || t.starts_with("@use")
            || (t.starts_with("export ") && t.contains(" from "));
        if is_imp {
            import_lines.push(format!("L{}: {}", idx + 1, t));
        }
    }

    if !import_lines.is_empty() {
        out.push_str("// --- IMPORTS / INCLUDES ---\n");
        for l in import_lines.iter().take(30) {
            out.push_str(l);
            out.push('\n');
        }
        out.push('\n');
    }

    out.push_str("// --- SYMBOLS & LINE RANGES (use #SymbolName or :START-END to inspect body) ---\n");
    if symbols.is_empty() {
        for (idx, line) in src.lines().take(30).enumerate() {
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
        .or_else(|| symbols.iter().find(|s| s.name.to_lowercase().contains(&q_low)))?;

    let all_lines: Vec<&str> = src.lines().collect();
    if all_lines.is_empty() {
        return None;
    }
    let s = matched.start_line.max(1).min(all_lines.len());
    let e = matched.end_line.max(s).min(all_lines.len());
    let label = format!("#{} (Lines {}-{} of {})", matched.name, s, e, all_lines.len());
    Some((label, all_lines[s - 1..e].join("\n")))
}

pub fn resolve_import(
    src_key: &str,
    lang: &str,
    spec: &str,
    all_files: &HashSet<String>,
    pkg_entries: &HashMap<String, String>,
    ts_aliases: &[TsAlias],
) -> Option<String> {
    let clean_spec = spec.split('?').next().unwrap_or(spec);
    if let Some(entry_key) = pkg_entries.get(clean_spec) {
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

    if lang == "rust" {
        if let Some(m) = clean_spec.strip_prefix("mod:") {
            for cand_rel in [
                normalize_path(&parent.join(format!("{}.rs", m))),
                normalize_path(&parent.join(format!("{}/mod.rs", m))),
            ] {
                let q = qualify(cand_rel);
                if all_files.contains(&q) {
                    return Some(q);
                }
            }
        } else if let Some(rest) = clean_spec.strip_prefix("crate::") {
            let first_mod = rest.split("::").next().unwrap_or("");
            for cand_rel in [
                format!("src/{}.rs", first_mod),
                format!("src/{}/mod.rs", first_mod),
            ] {
                let q = qualify(cand_rel);
                if all_files.contains(&q) {
                    return Some(q);
                }
            }
        }
        return None;
    }

    if matches!(lang, "c" | "cpp") {
        for base in [
            normalize_path(&parent.join(clean_spec)),
            normalize_path(&Path::new("src").join(clean_spec)),
            normalize_path(&Path::new("include").join(clean_spec)),
            normalize_path(Path::new(clean_spec)),
        ] {
            let q = qualify(base);
            if all_files.contains(&q) {
                return Some(q);
            }
        }
        return None;
    }

    if lang == "python" {
        let dots = clean_spec.chars().take_while(|&c| c == '.').count();
        let rest = &clean_spec[dots..];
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
    for al in ts_aliases {
        if al.repo.as_deref() == repo_prefix {
            if let Some(rest) = clean_spec.strip_prefix(&al.prefix) {
                bases.push(normalize_path(&Path::new(&al.target).join(rest)));
            }
        }
    }
    if clean_spec.starts_with('.') {
        bases.push(normalize_path(&parent.join(clean_spec)));
    } else if let Some(stripped) = clean_spec
        .strip_prefix("@/")
        .or_else(|| clean_spec.strip_prefix("~/"))
        .or_else(|| clean_spec.strip_prefix('/'))
    {
        bases.push(normalize_path(Path::new(stripped)));
        bases.push(normalize_path(&Path::new("src").join(stripped)));
    } else if matches!(lang, "php" | "html" | "htm" | "css" | "scss") {
        bases.push(normalize_path(&parent.join(clean_spec)));
        bases.push(normalize_path(Path::new(clean_spec)));
    }

    if bases.is_empty() {
        return None;
    }

    let suffixes = [
        "", ".ts", ".tsx", ".js", ".jsx", ".mjs", ".cjs", ".astro", ".vue", ".svelte",
        ".mdx", ".md", ".css", ".scss", ".php", ".json",
        "/index.ts", "/index.tsx", "/index.js", "/index.jsx",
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
