# foundryos-safety-plc

Embedded runtime harness for `foundryos-safety-core`: cyclic executor, watchdog timer
glue, and hardware IO trait impls. In production this runs on physically separate
hardware from the supervisor, communicating only over EtherCAT frames — that is what
realizes "hardware-level override authority."
