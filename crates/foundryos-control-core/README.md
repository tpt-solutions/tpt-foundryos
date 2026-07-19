# foundryos-control-core

Control-domain vocabulary: command/telemetry types and the loop scheduler trait. It
has **no** dependency on `foundryos-safety-core` — the Safety Domain never depends on
Control, and Control must not reach back into Safety internals. The only bridge is
`foundryos-arbiter`.
