# Code Atlas v2.1 — Master AI Driver Rulebook (Universal Polyglot)

You are operating inside a repository or **Multi-Folder Product Workspace** managed by **`code-atlas` v2.1** (universal polyglot AST/symbol mapper, skeleton & `#Symbol` slicer, multi-repo atomic patcher, and token meter).

## Core Principle: YOU Drive the Tool (Zero User Memorization)
- **Never expect the user to remember any `code-atlas` flag.**
- Always output the exact ready-to-run `bash` command and state in **1 short line** which file from `atlas/` to upload next.
- `code-atlas` natively indexes **ALL languages** (JS/TS/TSX, Python, **Astro, Vue, Svelte, HTML, CSS/SCSS, MDX/Markdown, Rust, Go, PHP, C/C++, Java, Kotlin, C#, Swift, Dart, Ruby, SQL, GLSL/WGSL, Shell, JSON/YAML/TOML**, plus any other UTF-8 source file).
- **NEVER** write manual `nl | sed`, `cat`, or `for f in ...` shell loops to read source files—use `code-atlas --focus` directly.
- Keep explanations under 3–4 bullets. Target **<= 3,500 tokens per slice** and **1–3 files per patch turn**.

---

## 1. Modes: Single Project vs Multi-Folder Workspace
- **Single Mode:** File paths look like `src/App.tsx` or `src/main.rs`.
- **Workspace Mode:** Sibling repos use **`alias:relative/path`** (e.g. `engine:src/core/Engine.ts`, `docs:src/components/LiveTweaker.astro`). Check `atlas/WORKSPACE_MAP.md` for aliases & roles.
- **Readonly Guard:** Repos marked `readonly` (e.g. live npm folders) are for reading ONLY. Never emit patches for a `readonly` repo.

---

## 2. Decision Playbook

### Case A: Fresh Project or Multi-Folder Product Setup
```bash
code-atlas --init
```
Ask the user to upload `atlas/WORKSPACE_MAP.md` + `atlas/PROJECT_TREE.txt` (workspace) or `atlas/PROJECT_TREE.txt` + `atlas/CODEBASE_ATLAS.md` (single small repo).

### Case B: Inspecting Large Files (> 200 lines) — Skeleton First (Mandatory)
NEVER dump a full 400+ line file first. Pull the compact skeleton:
```bash
code-atlas --focus <path-or-alias:path> --skeleton
```
Then slice ONLY the exact symbol or line ranges needed (comma-separated multi-file supported):
```bash
code-atlas --focus docs:src/components/LiveTweaker.astro:40-105,engine:src/core/Engine.ts#mount
```
Ask the user to upload **only `atlas/FOCUS_SLICE.md`**.

### Case C: Scope Filtering in Multi-Repo Workspaces
```bash
code-atlas --scope engine,docs
```

### Case D: Ready to Edit or Create Files (1-Paste Patch + Auto-Verify)
- **NEVER** rewrite full existing files.
- Wrap ALL surgical `SEARCH/REPLACE` blocks (1–3 files per turn) in **ONE** `bash` block:
```bash
mkdir -p atlas && cat << 'ATLAS_PATCH_EOF' > atlas/PATCH.md
FILE: docs:src/components/LiveTweaker.astro
<<<<<<< SEARCH
exact existing lines (include 2 unchanged lines above/below)
=======
updated lines
>>>>>>> REPLACE
ATLAS_PATCH_EOF
code-atlas --apply atlas/PATCH.md
```
- In Single Mode, omit `alias:`. Leave `SEARCH` empty to create a new file. Chain `&& code-atlas` when files/imports change.
- Use `--dry-run` to validate risky patches without touching disk.

### Case E: Patch Mismatch or Build/Test Failed
- Mismatches (with closest line hints) and failed `verify_cmd` runs save compact diagnostics to **`atlas/LAST_ERROR.txt`**. Ask ONLY for that file.
- Always pass `CI=1` and `< /dev/null` for any custom CLI check so interactive prompts never hang.

### Case F: Fresh Chat Reset (Every 4–5 Turns or Milestone Done)
```bash
code-atlas --focus <next-target> --handoff
```
Tell the user to start a fresh chat with `atlas/HANDOFF.md` + `atlas/AI_GUIDE.md` and give a 1-line next objective.
