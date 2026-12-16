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
    '  oversample 4;',
    '  fn quarter() -> ms { return select(hasTempo, beat, 500ms); }',
    '  fn tempo() -> Float { return bpm; }',
    '  param time: ms = .24s in 1ms..900ms smooth 20ms;',
    '  fn scale(x: Float) -> Float { return x * 3e-3; }',
    '  view "ui//test.html";',
    '  process { observe wet = scale(gain(gain) * input); output = wet; } // input',
    '}',
    'plugin Prism "Wpri" {',
    '  fn linked(k: Float) -> Float { return max(binMag(k), otherBinMag(k)); }',
    '  spectral 2048 {',
    '    let angle = atan2(imag, real); // } mask',
    '    let near = binMag(bin + 0.5) + otherBinMag(bin);',
    '    let msPassed = hop;',
    '    let center = frequency / resolution;',
    '    let peaks = max(magnitude, otherMagnitude);',
    '    realOut = (binReal(1) + otherBinReal(1) + otherReal) / 3;',
    '    imagOut = (binImag(1) + otherBinImag(1) + otherImag) / 3;',
    '  }',
    '}',
    'plugin Unity "Wunt" { spectral 128 { mask = 1; } }',
    'plugin Tone "Wton" {',
    '  param beat: Float = 0.5 in 0..1;',
    '  fn old(bpm: Float) -> Float { return bpm; }',
    '  param frequency: Hz = 440Hz in 20Hz..2000Hz;',
    '  fn binReal(real: Float) -> Float { return real; }',
    '  process { output = binReal(phasor(frequency)); }',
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
    ['observe', 'storage.type'], ['wet', 'variable.other.definition'],
    ['.24', 'constant.numeric'], ['s', 'keyword.other.unit'], ['..', 'keyword.operator'],
    ['900', 'constant.numeric'], ['3e-3', 'constant.numeric'], ['ms', 'storage.type.primitive'],
    ['scale', 'entity.name.function.wave'], ['scale', 'entity.name.function.call'],
    ['gain', 'support.function.builtin'], ['// input', 'comment'], ['ui//test.html', 'string'],
    ['spectral', 'keyword.control'], ['2048', 'constant.numeric'], ['// } mask', 'comment'],
    ['oversample', 'keyword.control'], ['4', 'constant.numeric'], ['bpm', 'variable.parameter'],
    ['beat', 'variable.other.definition'], ['beat', 'variable.language'], ['bpm', 'variable.language'],
    ['hasTempo', 'variable.language'],
    ['binReal', 'entity.name.function.call'], ['frequency', 'variable.other.definition'],
    ['linked', 'entity.name.function.wave'], ['otherBinMag', 'entity.name.function.call'],
    ...['bin', 'hop', 'frequency', 'resolution', 'magnitude', 'real', 'imag', 'otherMagnitude',
      'otherReal', 'otherImag', 'mask', 'realOut', 'imagOut'].map(k => [k, 'variable.language']),
    ...['atan2', 'binMag', 'binReal', 'binImag', 'otherBinMag', 'otherBinReal', 'otherBinImag']
      .map(k => [k, 'support.function.builtin'])
  ]) {
    assert.ok(tokens.some(([text, kind]) => text === word && kind.startsWith(scope)),
      'Expected ' + scope + ' on ' + word);
  }
  assert.equal(tokens.filter(([word, kind]) => word === 'gain' && kind.startsWith('support.')).length, 1);
  assert.equal(tokens.filter(([word, kind]) => word === 'frequency' && kind === 'variable.language.wave').length, 1);
  assert.equal(tokens.filter(([word, kind]) => word === 'binReal' && kind.startsWith('support.')).length, 1);
  const mapping = manifest.contributes.semanticTokenScopes.find(m => m.language === 'wave').scopes;
  assert.deepEqual(mapping['variable.readonly.defaultLibrary'], ['variable.language.wave']);
  assert.deepEqual(mapping['function.defaultLibrary'], ['support.function.builtin.wave']);
  registry.dispose();
  console.log('Wave TextMate grammar passed');
}

test().catch(error => {
  console.error(error);
  process.exitCode = 1;
});
