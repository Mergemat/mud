// Installed by JUCE before the embedded editor document runs.
(() => {
    const backend = window.__JUCE__.backend
    const send = (type, id, value) => backend.emitEvent('mudEdit', { type, id, value })
    const listeners = new Set()
    let values = Object.create(null)
    window.mudBridge = {
        get: id => values[id],
        set(id, value) {
            if (!Number.isFinite(value)) return
            values[id] = value
            send('set', id, value)
        },
        begin: id => send('begin', id),
        end: id => send('end', id),
        onChange(fn) { listeners.add(fn) }
    }
    backend.addEventListener('mudState', state => {
        values = state.values
        for (const fn of listeners) fn(values)
    })
    window.addEventListener('DOMContentLoaded', () => send('ready'), { once: true })
})()
