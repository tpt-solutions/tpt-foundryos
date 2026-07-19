# foundryos-supervisor

Composition root: wires `foundryos-arbiter` + control + safety + digital-twin + IO
backends into a running process, with a config/feature-flag switch between the real and
simulated IO backend, and hosts an OPC-UA server for external HMI. This is the first
fully runnable, testable milestone once Phase 2 lands.
