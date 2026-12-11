# Exp revision sources

`exp-v0.py` is the rejected first implementation. It was reconstructed by reversing the recorded three changes and verified byte-for-byte by the SHA-256 observed before review: `10677e2a9b4a7f7e746ea165c34404dd63ef18074aedf41409c1516c2aee8e9f`. It intentionally retains the known offline compiler failure.

`exp-v1.py` is the accepted local-demo revision, copied from the current candidate at SHA-256 `6ba8b68663e4f0d93414b79ff489859f3534a6fedf8f6814f6e9c2181095b8be`. Neither snapshot is a target-hardware approval. Production candidate exports come only from `cann_bench/`, not this historical evidence directory.
