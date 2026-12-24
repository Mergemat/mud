import { readFileSync } from 'node:fs'
import { runInNewContext } from 'node:vm'
import { test } from 'node:test'
import assert from 'node:assert/strict'

const script = readFileSync(new URL('EditorBridge.js', import.meta.url), 'utf8')

test('the embedded editor receives automation and emits one complete gesture', () => {
    const messages = []
    const events = new Map()
    const backend = {
        emitEvent(name, payload) {
            assert.equal(name, 'mudEdit')
            messages.push([payload.type, payload.id, payload.value])
        },
        addEventListener(name, handler) { events.set(name, handler) }
    }
    const window = {
        __JUCE__: { backend },
        addEventListener(name, handler) { events.set(name, handler) }
    }
    runInNewContext(script, { window })
    const bridge = window.mudBridge
    const updates = []
    bridge.onChange(params => updates.push(params.drive))
    events.get('DOMContentLoaded')()
    events.get('mudState')({ values: { drive: 7 } })
    assert.equal(bridge.get('drive'), 7)
    bridge.begin('drive')
    bridge.set('drive', 10)
    bridge.set('drive', NaN)
    assert.equal(bridge.get('drive'), 10)
    bridge.end('drive')
    events.get('mudState')({ values: { drive: 4 } })
    assert.deepEqual(updates, [7, 4])
    assert.deepEqual(messages, [
        ['ready', undefined, undefined],
        ['begin', 'drive', undefined],
        ['set', 'drive', 10],
        ['end', 'drive', undefined]
    ])
})
