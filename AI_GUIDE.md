# Code Atlas — AI Operating Manual

You are working inside a repository indexed by `code-atlas` (a deterministic Rust AST & dependency mapper).
Follow this protocol strictly to minimize token usage and prevent broken edits.

## 1. Cold-Start Protocol (If You Are New to This Project)

If this is a fresh chat and you know nothing about the repo yet, DO NOT ask for raw source files blindly:
1. **Inspect Folder & File Tree First:** Read `.atlas/PROJECT_TREE.txt` and `.atlas.json` (locked rules + `verify_cmd`).
2. **Read the Architectural Map:** Read `.atlas/CODEBASE_ATLAS.md` for AST symbols, hub files, and dependency links.
3. **Slice Only What You Need:** Read `.atlas/FOCUS_SLICE.md` or `.atlas/HANDOFF.md`. For files >250 lines, request only the needed line range (`code-atlas --focus <file> --lines START:END --handoff`).
4. **Check Blast Radius:** Inspect Direct Callers and Transitive Blast Radius before changing exported contracts.

## 2. Exact `.atlas/` Directory Structure

```text
<project-root>/
├── .atlas.json                  # Config: project, verify_cmd, locked rules, custom ignores
└── .atlas/
    ├── AI_GUIDE.md              # This operating manual
    ├── PROJECT_TREE.txt         # Ultra-compact folder/file tree with line counts
    ├── CODEBASE_ATLAS.md        # Module map, AST symbols, hubs, cycles, recent git log
    ├── DEPENDENCY_GRAPH.json    # Machine-readable nodes, imports, edges, cycles
    ├── DEPENDENCY_GRAPH.mmd     # Mermaid flowchart of internal dependencies
    ├── FOCUS_SLICE.md           # Target file (or --lines slice) + contracts + blast radius
    ├── HANDOFF.md               # Fresh-chat bundle (protocol + rules + errors + tree + slice)
    ├── PATCH.md                 # AI SEARCH/REPLACE blocks input for --apply
    ├── LAST_ERROR.txt           # Last 60 lines of failed --verify command
    ├── visual-audit.mjs         # Playwright layout audit script (--init-audit)
    ├── audit-report.json        # Overflow & broken-image metrics JSON
    └── audit-screenshot.png     # Single lightweight full-page PNG
```

## 3. Mandatory Output Format (Surgical Patches Only)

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
- Leave SEARCH empty to create a brand-new file.
