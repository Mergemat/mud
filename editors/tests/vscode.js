'use strict';

// Loaded by the VS Code Extension Development Host via --extensionTestsPath.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const vscode = require('vscode');

async function eventually(check, message) {
  const deadline = Date.now() + 15000;
  while (Date.now() < deadline) {
    if (await check()) return;
    await new Promise(resolve => setTimeout(resolve, 100));
  }
  assert.fail(message);
}

exports.run = async () => {
  const base = path.resolve(__dirname, '../../.tools/editor');
  fs.mkdirSync(base, { recursive: true });
  const folder = fs.mkdtempSync(path.join(base, 'extension test '));
  const file = path.join(folder, 'Control.wave');
  const source = [
    'plugin Control "Wctl" {',
    '  param trim: dB = -6dB in -48dB..12dB smooth 8ms;',
    '  process { output = input * gain(trim); }',
    '}'
  ].join('\n');
  fs.writeFileSync(file, source);
  try {
    console.log('Wave test started, trusted workspace = ' + vscode.workspace.isTrusted);
    const doc = await vscode.workspace.openTextDocument(
      vscode.workspace.isTrusted ? file : { language: 'wave', content: source }
    );
    assert.equal(doc.languageId, 'wave');
    const ext = vscode.extensions.getExtension('wave-lang.wave-language');
    assert.ok(ext, 'Wave extension missing from the test host');
    await eventually(() => ext.isActive, 'Opening a Wave file did not activate the extension');
    const position = doc.positionAt(source.lastIndexOf('trim'));
    const at = (name, pos = position) => vscode.commands.executeCommand('vscode.execute' + name + 'Provider', doc.uri, pos);
    if (!vscode.workspace.isTrusted) {
      assert.equal((await at('Hover')).length, 0);
      console.log('Wave passed Restricted Mode checks');
      return;
    }
    const hover = async () => (await at('Hover')).some(h =>
      h.contents.some(m => (m.value || '').includes('smooth 8ms')));
    await eventually(hover, 'Expected a compiler-backed parameter hover');
    const completion = await at('CompletionItem');
    for (const value of ['bpm', 'beat', 'hasTempo']) {
      assert.ok(completion.items.some(item => item.label === value), 'Missing ' + value);
    }
    const phasor = completion.items.find(item => item.label === 'phasor');
    assert.ok(phasor && phasor.insertText instanceof vscode.SnippetString);
    assert.match(phasor.insertText.value, /^phasor\(.*frequency.*\)/);
    const definitions = await at('Definition');
    assert.equal(definitions.length, 1);
    assert.equal((definitions[0].range || definitions[0].targetRange).start.line, 1);
    assert.equal((await at('Reference')).length, 2);
    const symbols = await vscode.commands.executeCommand('vscode.executeDocumentSymbolProvider', doc.uri);
    assert.ok(symbols.some(s => s.name === 'Control'));
    const replace = async (before, after) => {
      const start = doc.getText().lastIndexOf(before);
      const edit = new vscode.WorkspaceEdit();
      edit.replace(doc.uri, new vscode.Range(doc.positionAt(start), doc.positionAt(start + before.length)), after);
      assert.ok(await vscode.workspace.applyEdit(edit));
    };
    const diagnostics = () => vscode.languages.getDiagnostics(doc.uri).filter(d => d.source === 'wave');
    await replace('trim', 'missingValue');
    await eventually(() => diagnostics().some(d => d.code === 'UNKNOWN_NAME'), 'Missing live diagnostic');
    await replace('missingValue', 'trim');
    await eventually(() => diagnostics().length === 0, 'Diagnostic did not clear');
    const process = 'process { output = input * gain(trim); }';
    const locate = word => doc.positionAt(doc.getText().indexOf(word));
    const drive = 'oversample 2; process { observe wet = tanh(input * gain(trim) * (beat / 500ms)); output = wet; }';
    await replace(process, drive);
    await eventually(async () => (await at('Hover', locate('oversample'))).some(h =>
      h.contents.some(m => (m.value || '').includes('samples of latency'))), 'Missing oversampling latency');
    assert.ok((await at('Hover', locate('beat'))).some(h =>
      h.contents.some(m => (m.value || '').includes('quarter note'))));
    assert.ok((await at('CompletionItem', locate('output'))).items.some(item => item.label === 'wet'));
    assert.ok((await at('Hover', locate('wet'))).some(h =>
      h.contents.some(m => (m.value || '').includes('--tap wet'))));
    await replace('oversample 2', 'oversample 3');
    await eventually(() => diagnostics().some(d => d.code === 'OVERSAMPLE'), 'Missing factor diagnostic');
    const spectral = [
      'fn linked(k: Float) -> Float { return max(binMag(k), otherBinMag(k)); }',
      '  spectral 1024 { let phase = atan2(imag, real); mask = gain(trim) * linked(bin); }'
    ].join('\n');
    await replace(drive.replace('oversample 2', 'oversample 3'), spectral);
    await eventually(async () => (await at('Hover', locate('spectral'))).some(h =>
      h.contents.some(m => (m.value || '').includes('1024 samples of latency'))), 'Missing spectral latency');
    const inBin = await at('CompletionItem', locate('mask'));
    const read = inBin.items.find(item => item.label === 'otherBinMag');
    assert.ok(read && read.insertText instanceof vscode.SnippetString);
    assert.match(read.insertText.value, /^otherBinMag\(.*index.*\)/);
    assert.ok(!inBin.items.some(item => item.label === 'phasor'));
    const helper = await at('CompletionItem', locate('return'));
    assert.ok(helper.items.some(item => item.label === 'binMag' && item.insertText instanceof vscode.SnippetString));
    assert.ok((await at('Hover', locate('otherBinMag'))).some(h =>
      h.contents.some(m => (m.value || '').includes('opposite channel'))));
    await replace('1024', '1000');
    await eventually(() => diagnostics().some(d => d.code === 'FFT_SIZE'), 'Missing FFT size diagnostic');
    await replace(spectral.replace('1024', '1000'), process);
    await eventually(() => diagnostics().length === 0, 'Spectral diagnostic did not clear');
    assert.equal(doc.getText(), source);
    assert.equal(fs.readFileSync(file, 'utf8'), source);
    await vscode.commands.executeCommand('wave.restartLanguageServer');
    await eventually(hover, 'Restart did not replay the open document');
    console.log('Wave passed VS Code activation, hover, completion, navigation, symbols, diagnostics and restart');
  } finally {
    fs.rmSync(folder, { recursive: true, force: true });
  }
};
