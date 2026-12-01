# Code Atlas

Deterministic AST-based codebase mapper, dependency graph generator, and surgical blast-radius slicer built in Rust (`tree-sitter` + `petgraph`), paired with a lightweight VS Code extension.

It gives AI coding assistants (like Gemini) your full project architecture and exact dependency impact without blowing up token limits.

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

Run `code-atlas` directly from VS Code Command Palette (`Cmd+Shift+P` / `Ctrl+Shift+P`):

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

*(Or download the `.vsix` file manually from [Releases](https://github.com/jagguCoder/code-atlas/releases), open VS Code Extensions -> `...` -> **Install from VSIX...**)*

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

### 3. Add Project Rules & Custom Ignores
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
