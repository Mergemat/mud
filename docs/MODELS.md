# Audio models

A `model` declaration gives a local set of trained weights a callable name.
The compiler checks the layer dimensions, emits fixed-size C++ calculations
and embeds the weights in the kernel. The same kernel runs native renders,
plugins, the standalone app and the offline Web Audio player. No framework,
weight loader or inference service runs in the audio callback.

## Use a model

Try [Neural](../examples/Neural.mud), a recurrent saturator with drive, mix
and output trim. Its [eight-unit GRU](../examples/neural/memory.json) learned
a synthetic feedback stage. The input is clipped to its training range.

```sh
./mud check examples/Neural.mud
./mud test examples/Neural.mud
./mud render examples/Neural.mud --signal demo --tap learned --out learned.wav
./mud bench examples/Neural.mud --rate 48000 --block 128 --automate
```

In another project, put the JSON file beside the declaration or in a
subdirectory. A minimal two-input effect looks like this.

```mud
plugin Blend "Nbl1" {
    model stage "stage.json";
    param amount: Float = 0.3 in 0..1 smooth 5ms;
    process { output = stage(input, amount); }
}
```

For this small example save the following as `stage.json`. It computes
`tanh(1.5 * input + 0.2 * amount)`.

```json
{
  "version": 1,
  "inputs": 2,
  "layers": [
    {"type": "linear", "weight": [[1.5, 0.2]], "bias": [0.0]},
    {"type": "tanh"}
  ]
}
```

Pass one `Float` for each input feature in training order. Supply any input
gain, scaling, DC removal and control conditioning explicitly in MUD. The
single result is a `Float`. A `model` needs a sample-mode `process` block and
can also be called in helpers used by that block.

Every expanded call site has its own history on each channel, even if the
arguments are constant. Bind a result with `let` to share one evaluation.
Both arms of `select` run. The hidden state starts at zero and resets with
the processor. A change of oversampling quality copies it into the
crossfading voice. A model ticks once per **internal** sample. The runtime
does no automatic sample-rate conversion. Listen and measure at every
supported rate, especially when a recurrence was trained at a single rate.
The model adds no buffering latency. Declare any audible tail in MUD.

## Export from PyTorch

Use [export.py](../verification/models/export.py) with trained modules in
forward order. It handles omitted biases by writing zeros and expands each
recurrent stack into individual layers. Put the network in evaluation mode.
Skip training-only layers such as dropout. The export function reads the
module parameters without tracing a Python program.

```python
from pathlib import Path
import sys
sys.path.insert(0, "verification/models")
from export import export

# memory is a trained torch.nn.GRU(1, 8), head is torch.nn.Linear(8, 1).
export(Path("stage.json"), 1, memory.eval(), head.eval())
```

For other training tools use the same version 1 JSON layout. The order of
`layers` is the order of execution. Matrices are row-major arrays of arrays,
with one row per output. All tensors must contain finite float32 values.

| Type | Required fields | Operation |
| --- | --- | --- |
| `linear` | `weight` [O,I], `bias` [O] | Affine transform from I inputs to O outputs. |
| `tanh`, `sigmoid`, `relu` | None | Elementwise activation preserving the current width. |
| `gru` | `weight_ih` [3H,I], `weight_hh` [3H,H], `bias_ih` and `bias_hh` [3H] | Gates in reset, update, candidate order. Reset multiplies the *recurrent projection including bias*. |
| `lstm` | Same fields as GRU, with 4H rows | Gates in input, forget, candidate, output order. The state holds H hidden values and H cell values. |

Only forward, unprojected recurrent layers are supported. A final width of
one is required. Input width is 1–16. There are 1–16 layers, each with up to
64 outputs or recurrent units. JSON files share the 1 MiB source budget.
The 2,048 state limit includes all expanded hidden and cell values per
channel. Each invocation counts the layer coefficients including biases,
one operation per explicit activation element and 12 additional operations
per recurrent unit toward the 65,536 instruction budget. Oversampling
multiplies the cost. Benchmark the actual model to check callback deadlines.

The compiler resolves paths relative to the declaring file and confines them
to the plugin directory. `mud emit` includes each source path, BLAKE3 hash,
input count, coefficient count and state width in `metadata.json`. Replacing
the weights changes the generated kernel hash and invalidates compiled
kernel caches.

## Reproduce the example

[train.py](../verification/models/train.py) generates paired signals from
random pitches, amplitudes and noise. Its target is a waveshaper with a
one-pole nonlinear feedback path. It trains a bias-free GRU and scalar
projection to keep silence exact from reset. Training rewrites the example
asset. The checked-in run reached 0.00537 RMS error on a separate batch of
256 sequences of 256 samples.

```sh
uv run --no-project --python 3.12 --with torch==2.8.0 --with numpy python -B verification/models/train.py
uv run --no-project --python 3.12 --with torch==2.8.0 --with numpy python -B verification/models/verify.py
cargo test --locked --lib model_tests
```

[verify.py](../verification/models/verify.py) compares actual render samples
with PyTorch over 4,097 stereo frames at block sizes 1, 37 and 512. It tests
the trained asset and a conditioned network combining dense layers, two GRU
layers, LSTM and activations. The Rust tests also evaluate hand-derived
scalar recurrences, guard against allocations in processing, and exercise
reset, state isolation, oversampling and invalid weights.
