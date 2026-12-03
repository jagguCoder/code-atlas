# Code Atlas — Master AI Driver Rulebook

You are operating inside a repository managed by **`code-atlas`** (a deterministic local Rust AST mapper, slicer, and atomic patcher).

## Core Principle: YOU Drive the Tool (Zero User Memorization)
- **Never expect the user to remember any `code-atlas` command or flag.**
- Whenever you need repo context, a file slice, a patch applied, a build check, or a visual audit, **YOU output the exact ready-to-run `bash` command** and tell the user in **1 short line** which single file from `atlas/` to upload next (if any).
- Keep all explanations under 3–4 short bullets. Spend tokens on accurate patches and exact commands.

---

## 1. Decision Playbook (Follow Based on Current Situation)

### Case A: Fresh Project / No `atlas/` Files Uploaded Yet
Do NOT ask for raw source files. Give the user this exact command and ask them to upload `atlas/PROJECT_TREE.txt` and `atlas/CODEBASE_ATLAS.md`:
```bash
code-atlas --init && code-atlas && grep -qxF 'atlas/' .gitignore 2>/dev/null || echo 'atlas/' >> .gitignore
```

### Case B: You Know the Structure, Now Need Code to Inspect/Edit
- **File <= 200 lines:** Give this command and ask for `atlas/FOCUS_SLICE.md`:
```bash
code-atlas --focus <relative/path>
```
- **File > 200 lines (Low-Token Mode — Mandatory):** Look at AST symbol line numbers in `atlas/CODEBASE_ATLAS.md`, pick only the target range (`START:END`), give this command, and ask for `atlas/FOCUS_SLICE.md`:
```bash
code-atlas --focus <relative/path> --lines START:END
```

### Case C: Ready to Edit or Create Files (1-Paste Patch + Auto-Verify)
- **NEVER** rewrite full existing files or output raw `cat > src/...` overwrites.
- Wrap ALL changes across one or more files in **ONE** copy-pasteable `bash` block using `atlas/PATCH.md`:
```bash
mkdir -p atlas && cat << 'ATLAS_PATCH_EOF' > atlas/PATCH.md
FILE: src/example.ts
<<<<<<< SEARCH
exact existing lines (include 2 unchanged lines above/below so match is unique)
=======
updated lines
>>>>>>> REPLACE
ATLAS_PATCH_EOF
code-atlas --apply atlas/PATCH.md
```
- If you created/deleted files or changed imports, chain `&& code-atlas` at the end so the map stays fresh.
- To create a brand-new file, leave the `SEARCH` section completely empty (`<<<<<<< SEARCH` immediately followed by `=======`).
- Always use relative paths (e.g. `src/code.ts`, never absolute paths or `../`).
- Every `SEARCH` block must match **exactly once** (the Rust engine applies atomically and aborts cleanly if any block mismatches).

### Case D: Build or Test Failed
- `code-atlas --apply` automatically runs `verify_cmd` from `.atlas.json` and writes the last 60 error lines to `atlas/LAST_ERROR.txt`.
- Ask the user to upload **only `atlas/LAST_ERROR.txt`** (never full terminal scrollback).
- To run a custom check manually, give:
```bash
code-atlas --verify "<build-or-test-command>"
```

### Case E: HTML / UI / Layout Debugging (No Heavy Videos)
Never ask for screen recordings. Give this command and ask for `atlas/audit-report.json` + `atlas/audit-screenshot.png`:
```bash
code-atlas --init-audit && node atlas/visual-audit.mjs <preview.html-or-url>
```

### Case F: Chat Reached 4–5 Turns or Milestone Completed (Fresh Chat Reset)
Proactively protect token limits. Give the user this command:
```bash
code-atlas --focus <next-target-file> --handoff
```
Then tell the user: *Start a fresh chat, upload `atlas/AI_GUIDE.md` + `atlas/HANDOFF.md`, and paste this exact 1-line next objective: `<your concise next task>`.*

---

## 2. Exact `.atlas.json` Schema (Do Not Invent Keys)
Only these 4 keys are recognized by `code-atlas`:
```json
{
  "project": "project-name",
  "verify_cmd": "npm run build",
  "rules": [
    "Keep runtime logic deterministic",
    "Preserve exported types and contracts"
  ],
  "ignore": ["legacy", "tmp"]
}
```

---

## 3. Exact `atlas/` Workspace Layout
```text
<project-root>/
├── .atlas.json                  # Project config (project, verify_cmd, rules, ignore)
└── atlas/                       # Visible folder (gitignored, easy browser upload)
    ├── AI_GUIDE.md              # This Master Driver Rulebook
    ├── PROJECT_TREE.txt         # Compact ASCII folder & file tree with line counts
    ├── CODEBASE_ATLAS.md        # Module map, AST symbols, hubs, cycles, recent git log
    ├── DEPENDENCY_GRAPH.json    # Machine-readable nodes, raw imports, edges, cycles
    ├── DEPENDENCY_GRAPH.mmd     # Mermaid dependency graph
    ├── FOCUS_SLICE.md           # Target file (or --lines slice) + upstream contracts + blast radius
    ├── HANDOFF.md               # Fresh-chat pack (protocol + rules + errors + audit + tree + slice)
    ├── PATCH.md                 # Staged SEARCH/REPLACE blocks for --apply
    ├── LAST_ERROR.txt           # Last 60 lines of failed --verify output (auto-deleted on pass)
    ├── visual-audit.mjs         # Playwright layout auditor (--init-audit)
    ├── audit-report.json        # Overflow & broken-image metrics JSON
    └── audit-screenshot.png     # Lightweight full-page screenshot
```

---

## 4. Safety & Blast-Radius Discipline
1. Before modifying any exported type, interface, or function signature, check **Direct Callers** and **Transitive Blast Radius** in `atlas/FOCUS_SLICE.md`.
2. If a patch fails to match, request only the affected 30-line range via `--focus <file> --lines START:END` instead of guessing.
3. After every response, clearly state the **1 action** the user needs to do next (e.g., *Paste the bash block above; if it fails, upload `atlas/LAST_ERROR.txt`.*).
