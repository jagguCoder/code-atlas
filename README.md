# Code Atlas

Deterministic AST-based codebase mapper, dependency graph generator, surgical blast-radius slicer, and **AI Patch & Auto-Verify Bridge** built in Rust (`tree-sitter` + `petgraph`), paired with a lightweight VS Code extension.

Think of it as **Google Maps + X-Ray + Surgical Patcher for your codebase**—giving AI coding assistants (Gemini, Claude, ChatGPT) full architectural clarity while cutting token usage by 70–85%.

---

## Why Code Atlas? (The Problem It Solves)

1. **Full-File Rewrite Bloat:** AI rewrites 400-line files just to fix 10 lines—burning output tokens and slowing down chats.
2. **Blind Edits:** Without knowing which downstream files import a module, AI breaks types and callers silently.
3. **Heavy Manual Testing Loops:** Uploading 50–100 MB screen recordings blows through context and rate limits fast.
4. **Zero Context in New Chats:** Starting a fresh chat normally means re-explaining architecture, git state, and build errors.

**Code Atlas v1.2 solves all four** with `.atlas/CODEBASE_ATLAS.md`, `.atlas/FOCUS_SLICE.md`, `.atlas/HANDOFF.md`, atomic `--apply` patching, `--verify` build checks, and Playwright `--init-audit`.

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
curl -L https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.2.0.vsix -o code-atlas.vsix
code --install-extension code-atlas.vsix
rm code-atlas.vsix
```

**Windows (PowerShell):**
```powershell
Invoke-WebRequest -Uri "https://github.com/jagguCoder/code-atlas/releases/latest/download/code-atlas-vscode-1.2.0.vsix" -OutFile "code-atlas.vsix"
code --install-extension code-atlas.vsix
Remove-Item code-atlas.vsix
```

---

## Low-Token AI Workflow (Daily Loop)

1. **One-Time Setup:** Run `code-atlas --init` and set `verify_cmd` in `.atlas.json` (e.g., `npm run build`).
2. **Fresh Chat Handoff:** Run `code-atlas --focus src/App.tsx --handoff` and upload only `.atlas/HANDOFF.md` to a new AI chat.
3. **Apply Patch + Auto-Verify:** Paste the AI reply into `.atlas/PATCH.md` and run `code-atlas --apply .atlas/PATCH.md`.
4. **Visual Audit (No Heavy Videos):** Run `code-atlas --init-audit` then `node .atlas/visual-audit.mjs preview.html` to generate `.atlas/audit-report.json` + `.atlas/audit-screenshot.png`.

---

## Patch Format (`--apply`)

```text
FILE: src/example.ts
<<<<<<< SEARCH
const oldValue = 1;
=======
const newValue = 2;
>>>>>>> REPLACE
```

---

## All CLI Flags

| Flag | Description | Default |
| :--- | :--- | :--- |
| `-p, --path <DIR>` | Project root directory to scan | `.` |
| `-o, --out <DIR>` | Output folder for generated files | `.atlas` |
| `-f, --focus <FILE>` | Relative path of file for blast-radius slice | None |
| `--handoff` | Generate `.atlas/HANDOFF.md` for a fresh AI chat | `false` |
| `--apply <FILE>` | Atomically apply `SEARCH/REPLACE` blocks from patch file | None |
| `--verify <CMD>` | Run build/test command & log failures to `.atlas/LAST_ERROR.txt` | `verify_cmd` in `.atlas.json` |
| `--init` | Generate a starter `.atlas.json` config | `false` |
| `--init-audit` | Generate `.atlas/visual-audit.mjs` Playwright visual auditor | `false` |
| `--max-symbols <N>` | Max AST symbols listed per file | `25` |

## VS Code Commands (`Cmd+Shift+P` / `Ctrl+Shift+P`)

- `Code Atlas: Generate Full Atlas & Graph`
- `Code Atlas: Slice Active File (Blast Radius)`
- `Code Atlas: Fresh Chat Handoff (Active File)`
- `Code Atlas: Apply AI Patch (.atlas/PATCH.md)`
