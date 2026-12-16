class WaveProcessor extends AudioWorkletProcessor {
  constructor(options) {
    super();
    this.engine = new WaveEngine(options.processorOptions, sampleRate,
      frame => this.port.postMessage(frame));
    this.port.onmessage = event => this.engine.update(event.data);
    this.port.postMessage('ready');
  }

  process(inputs, outputs) {
    const input = inputs[0], output = outputs[0];
    if (input.length && output.length === 2) {
      this.engine.render(input[0], input[1] || input[0], output[0], output[1]);
    }
    return true;
  }
}
registerProcessor('wave-preview', WaveProcessor);
