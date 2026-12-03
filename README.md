# Code Atlas

Deterministic AST-based codebase mapper, dependency graph generator, **multi-file surgical line-range slicer**, **AI Patch & Auto-Verify Bridge**, and **Live Token Savings Calculator** built in Rust (`tree-sitter` + `petgraph`), paired with a lightweight VS Code extension.

Think of it as **Google Maps + X-Ray + Surgical Patcher + Token Meter for your codebase**—giving AI assistants full architectural clarity while cutting token usage by 80–95%.

> **For AI Assistants:** Upload [`AI_GUIDE.md`](./AI_GUIDE.md) (also auto-created inside `atlas/AI_GUIDE.md` in every project) so the AI drives all `code-atlas` commands automatically.

---

## What's New in v1.4.0

- **Live Token Receipt & Savings Tracker (`atlas/TOKEN_STATS.json` + `--stats`):** Every run calculates estimated tokens for the full codebase vs. generated artifacts (`CODEBASE_ATLAS.md`, `FOCUS_SLICE.md`, `HANDOFF.md`, and `PATCH.md` output savings) and logs cumulative session savings.
- **Multi-File + Inline Line-Range `--focus`:** Slice multiple files with exact line ranges in one command (e.g. `code-atlas --focus src/a.ts:10-60,src/b.ts:1-50 --handoff`).
- **Git Diff Auto-Focus (`--diff-focus`):** Automatically slices only currently modified git files.
- **Token Tags in `atlas/PROJECT_TREE.txt`:** Every file shows `(lines, ~tokens)` so AI knows immediately when to slice ranges.
- **Token Budget Guardrail (`--budget <N>`):** Warns whenever `FOCUS_SLICE.md` or `HANDOFF.md` exceeds your target token budget (default `4000`).
- **Leaner `CODEBASE_ATLAS.md`:** Tighter formatting cuts atlas overhead by ~35–40%.

---

## Quick Install (Pick One)

### 1. macOS (No Rust Required)

**For Intel Mac:**
```bash
mkdir -p ~/.local/bin
curl -L https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-macos-intel -o ~/.local/bin/code-atlas
chmod +x ~/.local/bin/code-atlas
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc && source ~/.zshrc
```

**For Apple Silicon (M1 / M2 / M3 / M4):**
```bash
mkdir -p ~/.local/bin
curl -L https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-macos-arm64 -o ~/.local/bin/code-atlas
chmod +x ~/.local/bin/code-atlas
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.zshrc && source ~/.zshrc
```

### 2. Windows (PowerShell — No Rust Required)
```powershell
New-Item -ItemType Directory -Force -Path "$env:USERPROFILE\.cargo\bin" | Out-Null
Invoke-WebRequest -Uri "https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-windows-x64.exe" -OutFile "$env:USERPROFILE\.cargo\bin\code-atlas.exe"
[Environment]::SetEnvironmentVariable("Path", $env:Path + ";$env:USERPROFILE\.cargo\bin", "User")
```

### 3. Linux (No Rust Required)
```bash
mkdir -p ~/.local/bin
curl -L https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-linux-x64 -o ~/.local/bin/code-atlas
chmod +x ~/.local/bin/code-atlas
echo 'export PATH="$HOME/.local/bin:$PATH"' >> ~/.bashrc && source ~/.bashrc
```

### 4. Install via Cargo
```bash
cargo install --git https://github.com/jagguCoder/code-atlas.git
```

---

## Install VS Code Extension (Optional)

**macOS / Linux:**
```bash
curl -L https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.4.0.vsix -o code-atlas.vsix
code --install-extension code-atlas.vsix
rm code-atlas.vsix
```

**Windows (PowerShell):**
```powershell
Invoke-WebRequest -Uri "https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.4.0.vsix" -OutFile "code-atlas.vsix"
code --install-extension code-atlas.vsix
Remove-Item code-atlas.vsix
```

---

## All CLI Flags

| Flag | Description | Default |
| :--- | :--- | :--- |
| `-p, --path <DIR>` | Project root directory to scan | `.` |
| `-o, --out <DIR>` | Output folder for generated files | `atlas` |
| `-f, --focus <SPECS>` | Comma-separated files with optional ranges (`a.ts:10-60,b.ts:1-40`) | None |
| `--lines <START:END>` | Fallback line range for single-file `--focus` | Full file |
| `--diff-focus` | Auto-focus all git-modified files | `false` |
| `--handoff` | Generate `atlas/HANDOFF.md` for a fresh AI chat | `false` |
| `--apply <FILE>` | Atomically apply `SEARCH/REPLACE` blocks & show output tokens saved | None |
| `--verify <CMD>` | Run build/test command & log failures to `atlas/LAST_ERROR.txt` | `verify_cmd` in `.atlas.json` |
| `--budget <N>` | Warn if slice/handoff exceeds estimated token budget | `4000` |
| `--stats` | Display cumulative token usage & savings from `atlas/TOKEN_STATS.json` | `false` |
| `--reset-stats` | Clear `atlas/TOKEN_STATS.json` | `false` |
| `--init` | Generate `.atlas.json` + `atlas/AI_GUIDE.md` | `false` |
| `--init-audit` | Generate `atlas/visual-audit.mjs` Playwright visual auditor | `false` |
| `--max-symbols <N>` | Max AST symbols listed per file | `12` |

## VS Code Commands (`Cmd+Shift+P` / `Ctrl+Shift+P`)

- `Code Atlas: Generate Full Atlas & Tree`
- `Code Atlas: Slice Active File (Blast Radius)`
- `Code Atlas: Fresh Chat Handoff (Active File)`
- `Code Atlas: Fresh Chat Handoff (Selected Lines - Low Token)`
- `Code Atlas: Apply AI Patch (atlas/PATCH.md)`
- `Code Atlas: Show Token Savings Stats`
