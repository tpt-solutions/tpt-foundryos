# foundryos-io-core

Transport-agnostic IO trait boundary: `IoSource`, `IoSink`, `Subscribe`, the tag/
address model, and a common error type. Both `foundryos-sim-plant` (permanent
simulated backend) and the real `ethercat`/`opcua` backends implement these traits,
so the rest of the system is backend-agnostic.
