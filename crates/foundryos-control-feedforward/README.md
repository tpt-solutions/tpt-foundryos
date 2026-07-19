# foundryos-control-feedforward

Feed-forward controller that uses `foundryos-digital-twin` forecasts to adjust coolant
flow **before** a thermal spike actually occurs. Because chemical processes have large
thermal inertia, feedback alone reacts too late; this controller preempts the trajectory
computed by the twin. It augments/replaces the Phase 2 placeholder optimizer.
