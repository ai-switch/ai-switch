"""Generate an offline ONNX Gather fixture, NOT a trained PII model.
Uses standard protobuf wire encoding so no Python/ONNX runtime is installed.
Run: python <this file>. The Rust real-ORT test validates/exercises this graph.
"""
from pathlib import Path
import json
import struct

def varint(value):
    result = bytearray()
    while value > 127:
        result.append((value & 127) | 128)
        value >>= 7
    return bytes(result) + bytes([value])

def integer(field, value):
    return varint(field << 3) + varint(value)

def data(field, value):
    if isinstance(value, str):
        value = value.encode("utf-8")
    return varint((field << 3) | 2) + varint(len(value)) + value

def value_info(name, dtype, dims):
    shape = b"".join(data(1, data(2, d) if isinstance(d, str) else integer(1, d)) for d in dims)
    return data(1, name) + data(2, data(1, integer(1, dtype) + data(2, shape)))

root = Path(__file__).parent
weights = integer(1, 5) + integer(1, 3) + integer(2, 1) + data(8, "lookup")
weights += data(4, struct.pack("<15f", *[10,0,0, 10,0,0, 0,10,0, 10,0,0, 10,0,0]))
node = data(1, "lookup") + data(1, "input_ids") + data(2, "logits") + data(4, "Gather")
graph = data(1, node) + data(2, "pii-fixture-not-trained") + data(5, weights)
for name in ["input_ids", "attention_mask", "token_type_ids"]:
    graph += data(11, value_info(name, 7, [1, "sequence"]))
graph += data(12, value_info("logits", 1, [1, "sequence", 3]))
model = integer(1, 8) + data(2, "ai-switch-test") + data(7, graph) + data(8, integer(2, 13))
(root / "model_int8.onnx").write_bytes(model)
(root / "labels.json").write_text(json.dumps({"id2label": {"2":"I-NAME", "0":"O", "1":"B-NAME"}}), encoding="utf-8")
(root / "tokenizer.json").write_text(json.dumps({"version":"1.0", "truncation":None,
    "padding":None, "added_tokens":[], "normalizer":None,
    "pre_tokenizer":{"type":"Whitespace"}, "post_processor":None, "decoder":None,
    "model":{"type":"WordLevel", "vocab":{"[UNK]":0,"hello":1,"张三":2,"😀":3,"world":4}, "unk_token":"[UNK]"}},
    ensure_ascii=False), encoding="utf-8")
print("Generated tiny deterministic ONNX/tokenizer/label fixtures")
