# ◈ Code Atlas v3.0.0

**Deterministic Polyglot AST Slicer, Multi-Repo Workspace Engine, Deep Loophole Auditor & Token Meter** — built in Rust for AI-assisted coding without context bloat or rate-limit burn.

---

## Why Code Atlas?

- **Cut AI Token Burn Dramatically:** Instead of pasting full repos or 500-line files, send compact AST skeletons (`--skeleton`), exact symbol slices (`#SymbolName`), or line ranges (`:40-105`) with automatic upstream contracts and blast radius.
- **Multi-Folder Product Workspaces:** Manage an entire product suite (e.g., `live` readonly npm package + `engine` dev copy + `docs` Astro site) from one visible `atlas/` hub using `alias:path` syntax.
- **Readonly Live Guard:** Mark production/reference folders `readonly` in `.atlas.json` — AI can read them, but the Rust patcher blocks any write attempt before touching disk.
- **Deep Loophole & Runtime Auditor (`--audit`):** Catch what AI misses across the whole codebase — hardcoded secrets, XSS/SQLi sinks, uncleaned listeners/intervals/RAF/objectURL leaks, broken relative imports, circular dependencies, untested core hubs, cross-repo drift, plus real `--runtime` compiler/test/CVE gates and headless Playwright `--url` probing.
- **Safe Atomic Patching + Checkpoints (`--apply` / `--undo`):** Apply multi-file `SEARCH/REPLACE` blocks across repos with `--dry-run`, smart mismatch line hints, automatic pre-patch checkpoints, and 1-command rollback (`--undo`).
- **Live Colored Terminal UI & `--watch`:** Real-time color-coded file change stream (`CREATED`, `UPDATED`, `PATCHED`, `DELETED`) with per-repo badges and `★ OUTPUT READY FOR AI` destination callouts.

---

## Supported Languages (Universal Polyglot)

- **Tree-Sitter AST:** JavaScript, TypeScript, TSX/JSX, Python, plus frontmatter & `<script>` blocks inside **Astro, Vue, Svelte, HTML**.
- **Native Polyglot Symbols & Imports:** Rust, Go, PHP/WordPress, C/C++, Java, Kotlin, C#, Swift, Dart, Ruby, Elixir, Lua, Zig, Scala, Bash/PowerShell, SQL, GLSL/WGSL, Solidity, Prisma, GraphQL, Protobuf, CSS/SCSS/Less, Markdown/MDX, JSON/YAML/TOML.
- **Universal Fallback:** Any other UTF-8 source/config file (auto-skips binaries, lockfiles, `.map`, `.min.*`, and build caches).

---

## Install

```bash
git clone https://github.com/jagguCoder/code-atlas.git
cd code-atlas
cargo install --path . --force
code-atlas --version
```

---

## Quick Start

### 1. Interactive Setup (Single Repo OR Multi-Folder Workspace)
Run from anywhere in your terminal:
```bash
code-atlas --init
```
- Choose **Single-Folder Project** or **Multi-Folder Product Workspace** (scans your system for projects, lets you multi-select with `Space`, assign aliases, set `editable`/`readonly` roles, and configure `verify_cmd`).
- Press `Esc` on menus or type `..` on inputs anytime to go back.
- Add more folders later with `code-atlas --add-repo`.

### 2. Token-Efficient Slicing
```bash
# 1) Pull compact AST skeleton first for large files
code-atlas --focus docs:src/components/LiveTweaker.astro --skeleton

# 2) Slice exact symbol or line ranges (multi-file supported)
code-atlas --focus engine:src/core/Engine.ts#mount,docs:src/components/LiveTweaker.astro:40-105

# 3) Filter workspace scan to active repos only
code-atlas --scope engine,docs

# 4) Fresh-chat handoff bundle
code-atlas --focus engine:src/index.ts --handoff
```

### 3. Deep Loophole & Runtime Audit
```bash
# Static security, leak, import, hub coverage & cross-repo drift audit -> atlas/AUDIT_REPORT.md
code-atlas --audit

# Add real compiler (tsc / cargo), npm test, and npm audit gates
code-atlas --audit --runtime

# Add live browser console, network & layout probe (requires Playwright)
code-atlas --audit --url http://localhost:4321
```

### 4. Atomic Patching, Checkpoints & Live Monitor
```bash
code-atlas --apply atlas/PATCH.md --dry-run   # Validate without writing
code-atlas --apply atlas/PATCH.md             # Auto-checkpoint + patch + targeted verify
code-atlas --undo                             # Roll back last applied patch across all repos
code-atlas --watch                            # Live color-coded file & atlas/ output monitor
code-atlas --stats                            # Cumulative token usage & savings report
```

---

## Generated `atlas/` Layout

```text
<project-or-workspace-hub>/
├── .atlas.json              # Single or Workspace config (repos, roles, verify_cmd, rules)
└── atlas/                   # Visible folder (auto-added to .gitignore)
    ├── AI_GUIDE.md          # Master AI Driver Rulebook (upload once per chat)
    ├── WORKSPACE_MAP.md     # Multi-repo overview: aliases, roles, stacks, token totals
    ├── PROJECT_TREE.txt     # Compact ASCII tree with line & token counts
    ├── CODEBASE_ATLAS.md    # Module map & AST contracts
    ├── FOCUS_SLICE.md       # Skeleton, #Symbol, or range slice + contracts + blast radius
    ├── AUDIT_REPORT.md      # Deep loophole & runtime audit findings
    ├── HANDOFF.md           # Fresh-chat bundle
    ├── PATCH.md             # Staged SEARCH/REPLACE blocks
    ├── LAST_ERROR.txt       # Smart mismatch hints or compact build/test failure logs
    ├── CACHE.json           # Incremental scan cache
    ├── TOKEN_STATS.json     # Cumulative token telemetry
    └── checkpoints/         # Auto-saved pre-patch snapshots for --undo
```
