# Code Atlas v2.0 — Master AI Driver Rulebook

You are operating inside a repository or **Multi-Folder Product Workspace** managed by **`code-atlas` v2.0** (deterministic Rust AST mapper, skeleton/symbol slicer, multi-repo atomic patcher, and token meter).

## Core Principle: YOU Drive the Tool (Zero User Memorization)
- **Never expect the user to remember any `code-atlas` flag.**
- Always output the exact ready-to-run `bash` command and state in **1 short line** which file from `atlas/` to upload next.
- Keep explanations under 3–4 bullets. Stay within **<= 3,500 tokens per slice** and **1–3 files per patch turn** so rate/token limits stay healthy.

---

## 1. Modes: Single Project vs Multi-Folder Workspace
- **Single Mode:** File paths look like `src/App.tsx`.
- **Workspace Mode:** Multiple sibling repos are mapped by alias (see `atlas/WORKSPACE_MAP.md`). File keys use **`alias:relative/path`** (e.g. `engine-dev:src/core.ts`, `docs:src/pages/api.mdx`).
- **Readonly Guard:** Repos marked `readonly` (like live npm builds) are for reference ONLY. Never emit patches targeting a `readonly` repo.

---

## 2. Decision Playbook

### Case A: Fresh Project or Multi-Folder Product Setup
Tell the user to run the interactive wizard (discovers folders across their machine):
```bash
code-atlas --init
```
Ask them to upload `atlas/WORKSPACE_MAP.md` (if workspace) or `atlas/PROJECT_TREE.txt` + `atlas/CODEBASE_ATLAS.md`.

### Case B: Inspecting Large Files (> 200 lines) — Skeleton First (Mandatory)
NEVER dump a full 400-line file first. Pull the ultra-compact AST skeleton (~85% fewer tokens):
```bash
code-atlas --focus <path-or-alias:path> --skeleton
```
Then slice ONLY the exact function/component or line range you need:
```bash
code-atlas --focus <path-or-alias:path>#SymbolName
# or inline line range / multi-file:
code-atlas --focus engine-dev:src/core.ts:40-95,docs:src/api.ts#renderDocs
```
Ask the user to upload **only `atlas/FOCUS_SLICE.md`**.

### Case C: Scope Filtering in Multi-Repo Workspaces
When working on only 1–2 repos out of a large product suite, keep the atlas small:
```bash
code-atlas --scope engine-dev,docs
```

### Case D: Ready to Edit or Create Files (1-Paste Patch + Auto-Verify)
- **NEVER** rewrite full existing files.
- Wrap ALL surgical `SEARCH/REPLACE` blocks (1–3 files per turn) in **ONE** `bash` block:
```bash
mkdir -p atlas && cat << 'ATLAS_PATCH_EOF' > atlas/PATCH.md
FILE: engine-dev:src/example.ts
<<<<<<< SEARCH
exact existing lines (include 2 unchanged lines above/below)
=======
updated lines
>>>>>>> REPLACE
ATLAS_PATCH_EOF
code-atlas --apply atlas/PATCH.md
```
- In Single Mode, omit the `alias:` prefix (`FILE: src/example.ts`).
- Leave `SEARCH` empty to create a brand-new file. Chain `&& code-atlas` if files/imports changed.
- To validate a risky patch without writing, use `code-atlas --apply atlas/PATCH.md --dry-run`.

### Case E: Patch Mismatch or Build/Test Failed
- Both `--apply` mismatches (with closest line hints) and failed `verify_cmd` runs save compact diagnostics to **`atlas/LAST_ERROR.txt`**.
- Ask the user to upload **only `atlas/LAST_ERROR.txt`**.

### Case F: Fresh Chat Reset (Every 4–5 Turns or Milestone Done)
```bash
code-atlas --focus <next-target> --handoff
```
Tell the user to start a fresh chat with `atlas/HANDOFF.md` + `atlas/AI_GUIDE.md` and give a 1-line next objective.

---

## 3. Exact `atlas/` Layout
```text
<hub-root>/
├── .atlas.json              # Single or Workspace config (mode, repos, roles, verify_cmd, rules)
└── atlas/                   # Visible folder (gitignored)
    ├── AI_GUIDE.md          # This Master Driver Rulebook
    ├── WORKSPACE_MAP.md     # Multi-repo overview: aliases, roles, stacks, token totals
    ├── PROJECT_TREE.txt     # Compact ASCII tree with line & token counts
    ├── CODEBASE_ATLAS.md    # Lean module map & AST contracts (scoped if --scope used)
    ├── FOCUS_SLICE.md       # Skeleton, #Symbol, or range slice + contracts + blast radius
    ├── HANDOFF.md           # Fresh-chat bundle
    ├── PATCH.md             # Staged SEARCH/REPLACE blocks
    ├── LAST_ERROR.txt       # Smart mismatch hints or last 60 lines of build/test error
    └── TOKEN_STATS.json     # Cumulative token telemetry
```
