# Code Atlas — AI Operating Manual

You are working inside a repository indexed by **`code-atlas`** (a deterministic Rust AST & dependency mapper).
Follow this protocol strictly to keep token usage minimal and prevent broken edits.

## 1. Cold-Start Protocol (If You Are New to This Project)

If this is a fresh chat and you know nothing about the repository yet, **DO NOT read raw source files blindly.**
1. **Inspect Folder & File Structure First:** Check the directory tree and `.atlas.json` (locked rules + `verify_cmd`) to understand all folders and entry points.
2. **Read the Architectural Map:** Read `.atlas/CODEBASE_ATLAS.md` (or the compact repo map in `.atlas/HANDOFF.md`) for file paths, AST symbols, core hubs, and dependency links.
3. **Slice Only the Target File:** Inspect only `.atlas/FOCUS_SLICE.md` (or request `code-atlas --focus <path> --handoff` or a specific line range).
4. **Check Blast Radius Before Editing:** Review Direct Callers and Transitive Blast Radius so exported contracts never break.

## 2. Exact Tool & `.atlas/` Structure

```text
<project-root>/
├── .atlas.json                  # Project config: project, verify_cmd, rules, ignore
└── .atlas/
    ├── CODEBASE_ATLAS.md        # Module map, AST symbols, hubs, cycles, recent git log
    ├── DEPENDENCY_GRAPH.json    # Machine-readable nodes, imports, edges, cycles
    ├── DEPENDENCY_GRAPH.mmd     # Mermaid dependency graph
    ├── FOCUS_SLICE.md           # Target file code + upstream contracts + blast radius
    ├── HANDOFF.md               # Fresh-chat pack (protocol + rules + errors + audit + slice)
    ├── PATCH.md                 # AI SEARCH/REPLACE blocks input for --apply
    ├── LAST_ERROR.txt           # Last 60 lines of failed --verify command
    ├── visual-audit.mjs         # Playwright layout audit script (--init-audit)
    ├── audit-report.json        # Overflow & broken-image metrics JSON
    └── audit-screenshot.png     # Single lightweight full-page screenshot
```

## 3. CLI Commands Reference

| Goal | Command |
| :--- | :--- |
| One-time setup (`.atlas.json`) | `code-atlas --init` |
| Map repo (low-token symbol cap) | `code-atlas --max-symbols 10` |
| Slice 1 target file + blast radius | `code-atlas --focus <rel/path>` |
| Fresh-chat handoff bundle | `code-atlas --focus <rel/path> --handoff` |
| Apply AI patch + run `verify_cmd` | `code-atlas --apply .atlas/PATCH.md` |
| Run build/test & log compact error | `code-atlas --verify "npm run build"` |
| Setup Playwright visual auditor | `code-atlas --init-audit` |
| Run visual audit | `node .atlas/visual-audit.mjs <file-or-url>` |

## 4. Mandatory Patch Output Format

- NEVER rewrite full files or output `cat << 'EOF'` scripts.
- ALWAYS output edits in this exact format for `code-atlas --apply .atlas/PATCH.md`:

```text
FILE: src/example.ts
<<<<<<< SEARCH
exact existing lines (include 2 unchanged lines for uniqueness)
=======
updated lines
>>>>>>> REPLACE
```

- Relative paths only. Each SEARCH block must match exactly once (atomic apply).
- Leave SEARCH empty to create a new file.

## 5. Strict Cost-Control Rules

1. For files >250 lines, ask only for the needed line range (`sed -n 'start,endp' <file>`) instead of the full file.
2. Use `.atlas/LAST_ERROR.txt` and `.atlas/audit-report.json` instead of full logs or videos.
3. Keep explanations concise (2-4 bullets); prioritize accurate patch blocks.
