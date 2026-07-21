## Summary

<!-- What does this PR do? One sentence is fine. -->

## Related issue

<!-- Link to the issue this PR addresses, e.g. Fixes #42 -->

## Checklist

- [ ] `cargo fmt --check` passes
- [ ] `cargo clippy --workspace --all-targets --all-features -- -D warnings` passes
- [ ] `cargo test --workspace` passes
- [ ] `cargo check --target thumbv7em-none-eabihf -p foundryos-units -p foundryos-types -p foundryos-safety-core` passes (if touching no_std crates)
- [ ] New/changed code has tests (unit tests, proptests, or integration tests as appropriate)
- [ ] `SAFETY.md` updated if safety-critical code changed
- [ ] `CHANGELOG.md` updated in affected crates (Conventional Commits format)

## Notes

<!-- Anything reviewers should know: design decisions, trade-offs, follow-up work needed. -->
