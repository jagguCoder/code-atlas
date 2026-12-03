const vscode = require("vscode");
const { execFile } = require("child_process");
const fs = require("fs");
const os = require("os");
const path = require("path");

function resolveBinary() {
  const binName = process.platform === "win32" ? "code-atlas.exe" : "code-atlas";
  const candidates = [
    path.join(os.homedir(), ".cargo", "bin", binName),
    path.join(os.homedir(), ".local", "bin", binName),
  ];
  for (const c of candidates) {
    if (fs.existsSync(c)) return c;
  }
  return binName;
}

function getWorkspaceRoot() {
  const folders = vscode.workspace.workspaceFolders;
  if (!folders || folders.length === 0) {
    vscode.window.showErrorMessage("Code Atlas: Pehle koi project folder open karein.");
    return null;
  }
  return folders[0].uri.fsPath;
}

function runAtlas(args, cwd, openFileRel, doneLabel, showFullOutput = false) {
  const bin = resolveBinary();
  vscode.window.withProgress(
    {
      location: vscode.ProgressLocation.Notification,
      title: `Code Atlas: ${doneLabel}...`,
      cancellable: false,
    },
    () =>
      new Promise((resolve) => {
        execFile(bin, args, { cwd, maxBuffer: 10 * 1024 * 1024 }, async (err, stdout, stderr) => {
          if (err) {
            const msg = (stderr || stdout || err.message || "").trim();
            vscode.window.showErrorMessage(`Code Atlas Error: ${msg.slice(0, 300)}`);
            resolve();
            return;
          }
          if (showFullOutput) {
            const outChannel = vscode.window.createOutputChannel("Code Atlas Telemetry");
            outChannel.clear();
            outChannel.appendLine(stdout.trim());
            outChannel.show(true);
          }
          if (openFileRel) {
            const target = path.join(cwd, openFileRel);
            if (fs.existsSync(target)) {
              const doc = await vscode.workspace.openTextDocument(target);
              await vscode.window.showTextDocument(doc, { preview: false });
            }
          }
          vscode.window.showInformationMessage(
            stdout.trim().split("\n").pop() || `Code Atlas: ${doneLabel} complete.`
          );
          resolve();
        });
      })
  );
}

function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand("codeAtlas.generate", () => {
      const root = getWorkspaceRoot();
      if (!root) return;
      runAtlas(["--path", root, "--out", "atlas"], root, "atlas/CODEBASE_ATLAS.md", "Generating Atlas & Tree");
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("codeAtlas.focusActive", () => {
      const root = getWorkspaceRoot();
      if (!root) return;
      const editor = vscode.window.activeTextEditor;
      if (!editor) {
        vscode.window.showErrorMessage("Code Atlas: Pehle koi target file open karein.");
        return;
      }
      const rel = path.relative(root, editor.document.uri.fsPath).replace(/\\/g, "/");
      runAtlas(
        ["--path", root, "--out", "atlas", "--focus", rel],
        root,
        "atlas/FOCUS_SLICE.md",
        `Slicing ${rel}`
      );
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("codeAtlas.handoffActive", () => {
      const root = getWorkspaceRoot();
      if (!root) return;
      const editor = vscode.window.activeTextEditor;
      const args = ["--path", root, "--out", "atlas", "--handoff"];
      if (editor) {
        const rel = path.relative(root, editor.document.uri.fsPath).replace(/\\/g, "/");
        if (!rel.startsWith("..")) {
          args.push("--focus", rel);
        }
      }
      runAtlas(args, root, "atlas/HANDOFF.md", "Building Fresh Chat Handoff");
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("codeAtlas.handoffSelection", () => {
      const root = getWorkspaceRoot();
      if (!root) return;
      const editor = vscode.window.activeTextEditor;
      if (!editor) {
        vscode.window.showErrorMessage("Code Atlas: Pehle koi file open karein.");
        return;
      }
      const rel = path.relative(root, editor.document.uri.fsPath).replace(/\\/g, "/");
      if (rel.startsWith("..")) {
        vscode.window.showErrorMessage("Code Atlas: File current workspace ke andar honi chahiye.");
        return;
      }
      const args = ["--path", root, "--out", "atlas", "--handoff"];
      const sel = editor.selection;
      let label = `Building Handoff (${rel})`;
      if (sel && !sel.isEmpty) {
        const startLine = sel.start.line + 1;
        const endLine =
          sel.end.character === 0 && sel.end.line > sel.start.line
            ? sel.end.line
            : sel.end.line + 1;
        args.push("--focus", `${rel}:${startLine}-${endLine}`);
        label = `Low-Token Handoff (${rel}:${startLine}-${endLine})`;
      } else {
        args.push("--focus", rel);
      }
      runAtlas(args, root, "atlas/HANDOFF.md", label);
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("codeAtlas.applyPatch", async () => {
      const root = getWorkspaceRoot();
      if (!root) return;
      const patchFile = path.join(root, "atlas", "PATCH.md");
      if (!fs.existsSync(patchFile)) {
        fs.mkdirSync(path.dirname(patchFile), { recursive: true });
        fs.writeFileSync(
          patchFile,
          "FILE: src/example.ts\n<<<<<<< SEARCH\n// paste old lines here\n=======\n// paste new lines here\n>>>>>>> REPLACE\n"
        );
        const doc = await vscode.workspace.openTextDocument(patchFile);
        await vscode.window.showTextDocument(doc, { preview: false });
        vscode.window.showInformationMessage(
          "Created atlas/PATCH.md — AI ka patch paste karke save karein, phir dobara Apply chalayein."
        );
        return;
      }
      runAtlas(
        ["--path", root, "--out", "atlas", "--apply", "atlas/PATCH.md"],
        root,
        null,
        "Applying AI Patch",
        true
      );
    })
  );

  context.subscriptions.push(
    vscode.commands.registerCommand("codeAtlas.showStats", () => {
      const root = getWorkspaceRoot();
      if (!root) return;
      runAtlas(["--path", root, "--out", "atlas", "--stats"], root, null, "Loading Token Stats", true);
    })
  );
}

function deactivate() {}

module.exports = { activate, deactivate };
