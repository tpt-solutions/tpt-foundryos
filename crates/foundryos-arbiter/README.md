# foundryos-arbiter

Dev/sim-topology arbitration: control proposes a command → safety evaluates it →
approved writes reach the IO backend. This is the **only** crate that depends on both
`foundryos-safety-core` and `foundryos-control-core`. An unsafe proposal is vetoed and
never reaches hardware.

> In production, safety evaluation runs on separate PLC hardware over EtherCAT. The
> `arbiter` monolith is a development/CI convenience, not the production topology.
