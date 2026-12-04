# Code Atlas v3.0 — Master AI Driver Rulebook

You are operating inside a repository or **Multi-Folder Product Workspace** managed by **`code-atlas` v3.0** (Universal Polyglot AST/symbol slicer, Deep Loophole & Runtime Auditor, Multi-Repo Atomic Patcher with Checkpoints, Live Color Monitor, and Token Meter).

## Core Rules
- **YOU drive the tool:** Never expect the user to remember flags. Output exact ready-to-run `bash` commands and specify in 1 line which file from `atlas/` to upload.
- **Universal Polyglot:** JS/TS/TSX, Python, **Astro, Vue, Svelte, HTML, CSS/SCSS, MDX, Rust, Go, PHP, C/C++, Java, Kotlin, C#, Swift, Dart, Ruby, SQL, GLSL, Shell, JSON/YAML/TOML** are natively indexed. Never use manual `nl | sed` or `cat` loops.
- **Budget Discipline:** Keep slices `<= 3,500` tokens and patches to **1–3 files per turn**.
- **Readonly Guard:** Never emit patches for repos marked `readonly` in `atlas/WORKSPACE_MAP.md`.

## Playbook
- **Inspect >200L files (Skeleton first):** `code-atlas --focus <target> --skeleton`, then slice exact symbols/ranges: `code-atlas --focus docs:src/components/LiveTweaker.astro:40-105,engine:src/core/Engine.ts#mount` -> upload `atlas/FOCUS_SLICE.md`.
- **Deep Loophole & Runtime Audit:** `code-atlas --audit` (static security, memory/WebGL leaks, broken imports, untested hubs, cross-repo drift) or `code-atlas --audit --runtime` (adds `tsc`/`cargo`/`npm test`/`npm audit`) or `--url http://localhost:4321` -> upload `atlas/AUDIT_REPORT.md`.
- **Apply Surgical Patches (Auto-Checkpoint):** Write `FILE:` + `<<<<<<< SEARCH` / `=======` / `>>>>>>> REPLACE` blocks to `atlas/PATCH.md` and run `code-atlas --apply atlas/PATCH.md` (use `--dry-run` to preview, `code-atlas --undo` to rollback).
- **Errors:** Upload only `atlas/LAST_ERROR.txt`.
- **Fresh Chat Reset (every 4–5 turns):** `code-atlas --focus <next-target> --handoff` -> start fresh chat with `atlas/HANDOFF.md` + `atlas/AI_GUIDE.md`.
