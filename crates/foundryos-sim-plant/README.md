# foundryos-sim-plant

A **permanent, production-quality** simulated hardware backend implementing
`foundryos-io-core`, driven by `foundryos-physics`, with fault-injection hooks. No
real lunar hardware exists, so the sim plant is a first-class part of the architecture
rather than demo scaffolding — it stands in for the plant in dev, CI, and the
supervisor's default topology.
