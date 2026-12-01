const vscode = require('vscode');
const { execFile } = require('child_process');
const path = require('path');
const os = require('os');

function getEnvWithCargo() {
  const cargoBin = path.join(os.homedir(), '.cargo', 'bin');
  const sep = process.platform === 'win32' ? ';' : ':';
  return { ...process.env, PATH: `${cargoBin}${sep}${process.env.PATH || ''}` };
}

function runAtlas(args, openRelFile) {
  const folder = vscode.workspace.workspaceFolders?.[0];
  if (!folder) {
    vscode.window.showErrorMessage('Code Atlas: Pehle koi project folder open karein.');
    return;
  }
  const root = folder.uri.fsPath;
  vscode.window.setStatusBarMessage('Code Atlas scanning...', 2000);

  execFile('code-atlas', args, { cwd: root, env: getEnvWithCargo() }, async (err, stdout, stderr) => {
    if (err) {
      vscode.window.showErrorMessage(`Code Atlas error: ${stderr || err.message}`);
      return;
    }
    vscode.window.showInformationMessage(stdout.trim() || 'Code Atlas generated!');
    const docPath = path.join(root, '.atlas', openRelFile);
    try {
      const doc = await vscode.workspace.openTextDocument(docPath);
      await vscode.window.showTextDocument(doc);
    } catch {}
  });
}

function activate(context) {
  context.subscriptions.push(
    vscode.commands.registerCommand('codeAtlas.generate', () => {
      runAtlas([], 'CODEBASE_ATLAS.md');
    }),
    vscode.commands.registerCommand('codeAtlas.focusFile', () => {
      const folder = vscode.workspace.workspaceFolders?.[0];
      const active = vscode.window.activeTextEditor?.document.uri.fsPath;
      if (!folder || !active) {
        vscode.window.showErrorMessage('Code Atlas: Kisi code file ko active tab mein kholein.');
        return;
      }
      const rel = path.relative(folder.uri.fsPath, active).replace(/\\/g, '/');
      runAtlas(['--focus', rel], 'FOCUS_SLICE.md');
    })
  );
}

function deactivate() {}
module.exports = { activate, deactivate };
