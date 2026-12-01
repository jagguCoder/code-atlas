# Code Atlas

Deterministic AST-based codebase mapper, dependency graph generator, and surgical blast-radius slicer built in Rust (`tree-sitter` + `petgraph`), paired with a lightweight VS Code extension.

Think of it as **Google Maps + X-Ray for your codebase**—giving AI coding assistants (like Gemini, Claude, or ChatGPT) full architectural clarity and exact dependency impact without blowing up token limits.

---

## Why Code Atlas? (The Problem It Solves)

Working on real multi-file repositories with AI assistants usually breaks down in three ways:

1. **Token Limits & Context Bloat:** You cannot paste 50–100+ files into a prompt, and pasting random files causes hallucinations and hits context limits fast.
2. **Blind Edits (Fix One File, Break Five):** When you ask an AI to modify a core file (like a shared types or API module), it has no visibility into which downstream files import it—leading to broken builds and silent regressions.
3. **Zero Context in New Chats:** Every new chat requires re-explaining your folder structure, architecture, hub files, and project rules.

**Code Atlas solves this** by compressing your entire repository into a lightweight, deterministic architectural map and dependency graph. Instead of pasting 5,000+ lines of raw code, you hand the AI a compact `.atlas/CODEBASE_ATLAS.md` or a surgical `.atlas/FOCUS_SLICE.md`.

---

## How It Works (Under the Hood)

Code Atlas uses **zero AI or LLM calls at runtime**. It is a 100% deterministic Rust engine that runs locally in milliseconds across 4 stages:

1. **Smart Scanning (`ignore`):** Walks your repository while automatically skipping heavy/irrelevant folders (`node_modules`, `.next`, `dist`, `target`, `.git`, `__pycache__`, etc.) and any custom ignores in `.atlas.json`.
2. **AST Parsing (`tree-sitter`):** Parses JavaScript, TypeScript, TSX, Python, and CSS/SCSS into real Abstract Syntax Trees to extract exact imports, exports, functions, classes, types, and interfaces.
3. **Dependency Graph Analysis (`petgraph`):** Models every file as a node and every resolved import as a directed edge to compute:
   - **Core Hub Ranking:** Highlights high-impact files imported across the codebase.
   - **Circular Dependency Detection:** Flags cyclic imports using Tarjan's SCC (`tarjan_scc`).
   - **Transitive Blast-Radius Slicing (`--focus`):** Traces both upstream contracts and every direct + indirect downstream caller of a target file.
4. **AI-Ready Artifacts (`.atlas/`):** Outputs clean Markdown, Mermaid, and JSON files inside `.atlas/` so your project root stays spotless. The VS Code extension acts as a lightweight 1-click bridge to trigger the Rust CLI and open the generated files directly in your editor.

---

## Quick Install (Pick One)

### 1. macOS (No Rust Required)

**For Intel Mac:**
```bash
mkdir -p ~/.local/bin
curl -L [https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-macos-intel](https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-macos-intel) -o ~/.local/bin/code-atlas
chmod +x ~/.local/bin/code-atlas
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc && source ~/.zshrc
```

**For Apple Silicon (M1 / M2 / M3 / M4):**
```bash
mkdir -p ~/.local/bin
curl -L [https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-macos-arm64](https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-macos-arm64) -o ~/.local/bin/code-atlas
chmod +x ~/.local/bin/code-atlas
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc && source ~/.zshrc
```

### 2. Windows (PowerShell — No Rust Required)
```powershell
New-Item -ItemType Directory -Force -Path "$env:USERPROFILE\.cargo\bin" | Out-Null
Invoke-WebRequest -Uri "[https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-windows-x64.exe](https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-windows-x64.exe)" -OutFile "$env:USERPROFILE\.cargo\bin\code-atlas.exe"
[Environment]::SetEnvironmentVariable("Path", $env:Path + ";$env:USERPROFILE\.cargo\bin", "User")
```
*(Restart PowerShell after running the commands above.)*

### 3. Linux (No Rust Required)
```bash
mkdir -p ~/.local/bin
curl -L [https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-linux-x64](https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-linux-x64) -o ~/.local/bin/code-atlas
chmod +x ~/.local/bin/code-atlas
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc && source ~/.bashrc
```

### 4. Install via Cargo (If Rust Is Installed)
```bash
cargo install --git [https://github.com/jagguCoder/code-atlas.git](https://github.com/jagguCoder/code-atlas.git)
```

### Verify Installation
```bash
code-atlas --version
```

---

## Install VS Code Extension (Optional)

Run `code-atlas` directly from the VS Code Command Palette (`Cmd+Shift+P` / `Ctrl+Shift+P`):

**macOS / Linux:**
```bash
curl -L [https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.0.0.vsix](https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.0.0.vsix) -o code-atlas.vsix
code --install-extension code-atlas.vsix
rm code-atlas.vsix
```

**Windows (PowerShell):**
```powershell
Invoke-WebRequest -Uri "[https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.0.0.vsix](https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.0.0.vsix)" -OutFile "code-atlas.vsix"
code --install-extension code-atlas.vsix
Remove-Item code-atlas.vsix
```

*(Or download the `.vsix` file manually from [Releases](https://github.com/jagguCoder/code-atlas/releases), then in VS Code go to **Extensions** -> `...` -> **Install from VSIX...**)*

---

## How to Use

Open any project folder in your terminal and run:

### 1. Generate Full Codebase Atlas & Dependency Graph
```bash
code-atlas
```
Creates `.atlas/CODEBASE_ATLAS.md`, `.atlas/DEPENDENCY_GRAPH.mmd`, and `.atlas/DEPENDENCY_GRAPH.json`.

### 2. Slice a Specific File (Surgical Blast-Radius Mode)
Before editing a file, extract its full code, upstream contracts, and every file that depends on it:
```bash
code-atlas --focus src/App.tsx
```
Creates `.atlas/FOCUS_SLICE.md`.

### 3. Add Locked Project Rules & Custom Ignores
Create a starter `.atlas.json` file in your project root:
```bash
code-atlas --init
```

### 4. Using Inside VS Code
Press `Cmd+Shift+P` (Mac) or `Ctrl+Shift+P` (Windows/Linux) and run:
- `Code Atlas: Generate Full Atlas & Graph`
- `Code Atlas: Slice Active File (Blast Radius)`

---

## All CLI Flags

| Flag | Description | Default |
| :--- | :--- | :--- |
| `-p, --path <DIR>` | Project root directory to scan | `.` |
| `-o, --out <DIR>` | Output folder for generated files | `.atlas` |
| `-f, --focus <FILE>` | Relative path of file for blast-radius slice | None |
| `--max-symbols <N>` | Max AST symbols listed per file | `25` |
| `--init` | Generate a starter `.atlas.json` config | `false` |

---

## Generated Files (`.atlas/`)

- `CODEBASE_ATLAS.md` — Module map, AST symbols, high-impact hub files, circular dependencies, and recent git activity.
- `DEPENDENCY_GRAPH.mmd` — Mermaid flowchart of internal file dependencies.
- `DEPENDENCY_GRAPH.json` — Machine-readable graph (nodes, edges, cycles).
- `FOCUS_SLICE.md` — Targeted context file generated when using `--focus`.
