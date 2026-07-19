# foundryos-ethercat

A native Rust EtherCAT master: frame construction, PDO cyclic exchange, SDO mailbox,
and the slave state machine (INIT → PREOP → SAFEOP → OP). This is the transport the
production Safety Domain uses to exert hardware-level override authority over valves
and motors. Scoped to the core binary protocol + real interop, not exhaustive IEC 61158
coverage.
