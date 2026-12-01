# Code Atlas

Deterministic AST-based codebase mapper, dependency graph generator, and surgical blast-radius slicer built in Rust (`tree-sitter` + `petgraph`), paired with a lightweight VS Code extension.

Designed to give AI coding assistants (like Gemini) full architectural context and exact dependency impact without blowing up token limits.

## Features
- **Multi-Language AST Parsing:** Indexes JavaScript, TypeScript, TSX, Python, and CSS/SCSS files with zero runtime AI calls.
- **Architectural Atlas & Graphs:** Generates `.atlas/CODEBASE_ATLAS.md`, `.atlas/DEPENDENCY_GRAPH.mmd` (Mermaid), and `.atlas/DEPENDENCY_GRAPH.json`.
- **Core Hub & Cycle Detection:** Ranks high-impact hub files by incoming dependents and detects circular dependencies using `tarjan_scc`.
- **Surgical Blast-Radius Mode (`--focus`):** Packs a target file's full source, upstream symbol contracts, direct callers, and full transitive blast radius into `.atlas/FOCUS_SLICE.md`.
- **Project Rules Config (`--init`):** Generates `.atlas.json` to inject locked architectural rules and custom ignore folders into every atlas run.
- **VS Code Extension:** Trigger full atlas generation or active-file slicing directly from the Command Palette.

## Installation

### Option 1: Prebuilt Binaries (No Rust Required)
1. Download the binary for your OS and the `.vsix` extension from the [Releases](https://github.com/jagguCoder/code-atlas/releases) page.
2. Rename the binary to `code-atlas` (or `code-atlas.exe` on Windows) and place it in a folder in your system `PATH` (e.g., `~/.cargo/bin/`).
3. In VS Code, open **Extensions** (`Cmd+Shift+X` / `Ctrl+Shift+X`) -> **`...`** menu -> **Install from VSIX...** -> select the downloaded `.vsix` file.

### Option 2: Install CLI via Cargo
```bash
cargo install --git [https://github.com/jagguCoder/code-atlas](https://github.com/jagguCoder/code-atlas)
