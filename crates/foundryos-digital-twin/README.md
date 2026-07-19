# foundryos-digital-twin

A real-time physics simulation of the plant running in parallel to predict the outcome
of control actions before they are applied. Exposes `predict(horizon)` and
`predict_command_outcome()` over `foundryos-physics`, providing the forecasts that
feed-forward control uses to preempt thermal spikes.
