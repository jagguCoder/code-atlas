# Code Atlas

Deterministic AST-based codebase mapper, dependency graph generator, **surgical line-range slicer**, and **AI Patch & Auto-Verify Bridge** built in Rust (`tree-sitter` + `petgraph`), paired with a lightweight VS Code extension.

Think of it as **Google Maps + X-Ray + Surgical Patcher for your codebase**—giving AI assistants full architectural clarity while cutting token usage by 75–90%.

> **For AI Assistants:** Read [`AI_GUIDE.md`](./AI_GUIDE.md) (also auto-created inside `.atlas/AI_GUIDE.md` in every project).

---

## What's New in v1.3.0

- **Cold-Start Folder Tree (`.atlas/PROJECT_TREE.txt`):** Ultra-compact ASCII directory tree with line counts so a new AI understands the full repo layout in ~30 lines.
- **Line-Range Slicing (`--lines START:END`):** Slice only the exact lines you want to edit (e.g. `code-atlas --focus src/code.ts --lines 120:180 --handoff`) instead of dumping 500-line files.
- **Auto `.atlas/AI_GUIDE.md`:** Automatically generated on `--init` and first run so every repo carries its own AI operating manual.
- **VS Code Selected-Lines Handoff:** Highlight lines in VS Code -> run `Code Atlas: Fresh Chat Handoff (Selected Lines - Low Token)`.
- **Leaner Default Atlas:** `--max-symbols` defaults to `12` to keep `CODEBASE_ATLAS.md` compact.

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
curl -L https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.3.0.vsix -o code-atlas.vsix
code --install-extension code-atlas.vsix
rm code-atlas.vsix
```

**Windows (PowerShell):**
```powershell
Invoke-WebRequest -Uri "https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.3.0.vsix" -OutFile "code-atlas.vsix"
code --install-extension code-atlas.vsix
Remove-Item code-atlas.vsix
```

---

## Ultra Low-Token Daily Loop

1. **One-Time Setup:** `code-atlas --init` (creates `.atlas.json` + `.atlas/AI_GUIDE.md`).
2. **Cold-Start / Full Overview:** `code-atlas` -> share `.atlas/PROJECT_TREE.txt` or `.atlas/CODEBASE_ATLAS.md`.
3. **Surgical Edit (Low Token):** `code-atlas --focus src/code.ts --lines 120:180 --handoff` (or highlight lines in VS Code -> `Fresh Chat Handoff (Selected Lines - Low Token)`) -> upload only `.atlas/HANDOFF.md`.
4. **Apply Patch + Auto-Verify:** Paste AI reply into `.atlas/PATCH.md` -> run `code-atlas --apply .atlas/PATCH.md`.
5. **Visual Audit (No Videos):** `code-atlas --init-audit` then `node .atlas/visual-audit.mjs preview.html`.

---

## All CLI Flags

| Flag | Description | Default |
| :--- | :--- | :--- |
| `-p, --path <DIR>` | Project root directory to scan | `.` |
| `-o, --out <DIR>` | Output folder for generated files | `.atlas` |
| `-f, --focus <FILE>` | Relative path of file for blast-radius slice | None |
| `--lines <START:END>` | Slice only a specific line range of `--focus` | Full file |
| `--handoff` | Generate `.atlas/HANDOFF.md` for a fresh AI chat | `false` |
| `--apply <FILE>` | Atomically apply `SEARCH/REPLACE` blocks from patch file | None |
| `--verify <CMD>` | Run build/test command & log failures to `.atlas/LAST_ERROR.txt` | `verify_cmd` in `.atlas.json` |
| `--init` | Generate `.atlas.json` + `.atlas/AI_GUIDE.md` | `false` |
| `--init-audit` | Generate `.atlas/visual-audit.mjs` Playwright visual auditor | `false` |
| `--max-symbols <N>` | Max AST symbols listed per file | `12` |

## VS Code Commands (`Cmd+Shift+P` / `Ctrl+Shift+P`)

- `Code Atlas: Generate Full Atlas & Tree`
- `Code Atlas: Slice Active File (Blast Radius)`
- `Code Atlas: Fresh Chat Handoff (Active File)`
- `Code Atlas: Fresh Chat Handoff (Selected Lines - Low Token)`
- `Code Atlas: Apply AI Patch (.atlas/PATCH.md)`
