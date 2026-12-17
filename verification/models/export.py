"""Export an ordered PyTorch audio network to the MUD v1 format."""
import json
from pathlib import Path

from torch import nn


def export(path, inputs, *layers):
    def array(tensor):
        return tensor.detach().cpu().float().tolist()

    def bias(tensor, n):
        return [0.0] * n if tensor is None else array(tensor)

    stack = []
    for layer in layers:
        if isinstance(layer, nn.Linear):
            item = dict(type="linear", weight=array(layer.weight),
                        bias=bias(layer.bias, layer.out_features))
        elif isinstance(layer, (nn.GRU, nn.LSTM)):
            if layer.bidirectional or getattr(layer, "proj_size", 0):
                raise ValueError("expected a causal GRU or LSTM without projections")
            for i in range(layer.num_layers):
                wi = getattr(layer, f"weight_ih_l{i}")
                wh = getattr(layer, f"weight_hh_l{i}")
                stack.append(dict(type="gru" if isinstance(layer, nn.GRU) else "lstm",
                                  weight_ih=array(wi), weight_hh=array(wh),
                                  bias_ih=bias(getattr(layer, f"bias_ih_l{i}", None), len(wi)),
                                  bias_hh=bias(getattr(layer, f"bias_hh_l{i}", None), len(wh))))
            continue
        elif isinstance(layer, (nn.Tanh, nn.ReLU, nn.Sigmoid)):
            item = dict(type=type(layer).__name__.lower())
        else:
            raise TypeError(f"unsupported layer {type(layer).__name__}")
        stack.append(item)
    model = dict(version=1, inputs=inputs, layers=stack)
    Path(path).write_text(json.dumps(model, allow_nan=False, indent=2) + "\n")
