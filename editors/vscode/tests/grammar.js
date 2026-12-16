'use strict';

// Exercise the same TextMate and Oniguruma engines used in VS Code.
const assert = require('node:assert/strict');
const fs = require('node:fs');
const path = require('node:path');
const onig = require('vscode-oniguruma');
const tm = require('vscode-textmate');
const manifest = require('../package.json');

async function test() {
  const wasm = fs.readFileSync(require.resolve('vscode-oniguruma/release/onig.wasm'));
  await onig.loadWASM(wasm.buffer.slice(wasm.byteOffset, wasm.byteOffset + wasm.byteLength));
  const { path: file, scopeName } = manifest.contributes.grammars[0];
  const grammarPath = path.join(__dirname, '..', file);
  const registry = new tm.Registry({
    onigLib: Promise.resolve({
      createOnigScanner: patterns => new onig.OnigScanner(patterns),
      createOnigString: text => new onig.OnigString(text)
    }),
    loadGrammar: async () => tm.parseRawGrammar(fs.readFileSync(grammarPath, 'utf8'), file)
  });
  const grammar = await registry.loadGrammar(scopeName);
  const lines = [
    'plugin Delay "Wdly" {',
    '  param time: ms = .24s in 1ms..900ms smooth 20ms;',
    '  fn scale(x: Float) -> Float { return x * 3e-3; }',
    '  view "ui//test.html";',
    '  process { output = scale(gain(gain) * input); } // input',
    '}'
  ];
  const tokens = [];
  let ruleStack = tm.INITIAL;
  for (const line of lines) {
    const result = grammar.tokenizeLine(line, ruleStack);
    ruleStack = result.ruleStack;
    for (const token of result.tokens) {
      const word = line.slice(token.startIndex, token.endIndex).trim();
      if (word) tokens.push([word, token.scopes[token.scopes.length - 1]]);
    }
  }
  for (const [word, scope] of [
    ['Delay', 'entity.name.type'], ['time', 'variable.other.definition'],
    ['.24', 'constant.numeric'], ['s', 'keyword.other.unit'], ['..', 'keyword.operator'],
    ['900', 'constant.numeric'], ['3e-3', 'constant.numeric'], ['ms', 'storage.type.primitive'],
    ['scale', 'entity.name.function.wave'], ['scale', 'entity.name.function.call'],
    ['gain', 'support.function.builtin'], ['// input', 'comment'], ['ui//test.html', 'string']
  ]) {
    assert.ok(tokens.some(([text, kind]) => text === word && kind.startsWith(scope)),
      'Expected ' + scope + ' on ' + word);
  }
  assert.equal(tokens.filter(([word, kind]) => word === 'gain' && kind.startsWith('support.')).length, 1);
  registry.dispose();
  console.log('Wave TextMate grammar passed');
}

test().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
