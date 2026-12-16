'use strict';

const fs = require('node:fs');
const path = require('node:path');
const vscode = require('vscode');

let client;
let pending = Promise.resolve();

function executable(context) {
  const setting = vscode.workspace.getConfiguration('wave').get('executable', '').trim();
  if (setting) {
    if (setting.includes('/') && !path.isAbsolute(setting)) {
      throw new Error('Use an absolute path or a command on PATH in wave.executable.');
    }
    return setting;
  }
  if (context.extensionMode !== vscode.ExtensionMode.Production) {
    const launcher = path.resolve(context.extensionPath, '../../wave');
    if (fs.existsSync(launcher)) return launcher;
  }
  return 'wave';
}

async function stop() {
  const old = client;
  client = undefined;
  if (old) await old.dispose();
}

function activate(context) {
  const { workspace, commands, window } = vscode;
  const output = window.createOutputChannel('Wave');
  let watcher;

  function restart() {
    // Serialize settings changes, explicit restarts and trust transitions.
    pending = pending.then(async () => {
      await stop();
      if (!workspace.isTrusted) return;
      if (!watcher) {
        watcher = workspace.createFileSystemWatcher('**/*.{wave,html}');
        context.subscriptions.push(watcher);
      }
      const { LanguageClient } = require('vscode-languageclient/node');
      // Leaving transport unset uses stdio without adding a --stdio argument.
      const next = new LanguageClient('wave', 'Wave', {
        command: executable(context),
        args: ['lsp']
      }, {
        documentSelector: [
          { language: 'wave', scheme: 'file' },
          { language: 'wave', scheme: 'untitled' }
        ],
        synchronize: { fileEvents: watcher },
        outputChannel: output
      });
      // A failed start has no running server to shut down on the next retry.
      await next.start();
      client = next;
    }).catch(error => {
      output.appendLine(String(error));
      void window.showErrorMessage(
        'Could not start Wave. Check wave.executable and the Wave output channel. ' + error.message
      );
    });
    return pending;
  }

  context.subscriptions.push(
    output,
    commands.registerCommand('wave.restartLanguageServer', restart),
    workspace.onDidGrantWorkspaceTrust(restart),
    workspace.onDidChangeConfiguration(event => {
      if (event.affectsConfiguration('wave.executable')) return restart();
    })
  );
  return restart();
}

async function deactivate() {
  await pending;
  await stop();
}

module.exports = { activate, deactivate };
