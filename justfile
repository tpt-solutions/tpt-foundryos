# FoundryOS — CI gate commands in a single `just` invocation.
# Install: cargo install just (https://just.systems)

# Default: run the full CI gate
default: fmt clippy test-all

# Check formatting
fmt:
    cargo fmt --check

# Clippy with all warnings as errors
clippy:
    cargo clippy --workspace --all-targets --all-features -- -D warnings

# Run all tests
test-all:
    cargo test --workspace --all-features

# Build the workspace
build:
    cargo build --workspace

# Build no_std crates against the embedded target
no-std-check:
    cargo check --target thumbv7em-none-eabihf -p foundryos-units -p foundryos-types -p foundryos-safety-core

# Generate docs (catches broken intra-doc links)
doc:
    cargo doc --workspace --no-deps

# Run cargo-deny checks (licenses, advisories, bans, sources)
deny:
    cargo deny check

# Run cargo-audit for known vulnerabilities
audit:
    cargo audit

# Dry-run publish for every crate
publish-check:
    cargo publish --dry-run --allow-dirty -p foundryos-units
    cargo publish --dry-run --allow-dirty -p foundryos-types
    cargo publish --dry-run --allow-dirty -p foundryos-io-core
    cargo publish --dry-run --allow-dirty -p foundryos-safety-core
    cargo publish --dry-run --allow-dirty -p foundryos-safety-plc
    cargo publish --dry-run --allow-dirty -p foundryos-control-core
    cargo publish --dry-run --allow-dirty -p foundryos-physics
    cargo publish --dry-run --allow-dirty -p foundryos-sim-plant
    cargo publish --dry-run --allow-dirty -p foundryos-digital-twin
    cargo publish --dry-run --allow-dirty -p foundryos-ethercat
    cargo publish --dry-run --allow-dirty -p foundryos-opcua
    cargo publish --dry-run --allow-dirty -p foundryos-control-feedforward
    cargo publish --dry-run --allow-dirty -p foundryos-arbiter
    cargo publish --dry-run --allow-dirty -p foundryos-supervisor

# Run the supervisor (simulated plant, 1000 cycles)
run:
    cargo run -p foundryos-supervisor

# Run the hello-world safety example
hello:
    cargo run --example hello_safety -p foundryos-safety-core

# Full CI gate: everything a PR must pass
ci: fmt clippy test-all no-std-check doc deny publish-check
