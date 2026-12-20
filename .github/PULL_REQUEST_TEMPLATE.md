## Summary

<!-- Briefly describe what changed and why. -->

## Verification

- [ ] `cargo fmt --check`
- [ ] `npm run lint` (`cargo clippy --all-targets -- -D warnings`)
- [ ] `npm run check` (`wasm32-unknown-unknown`)
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --no-deps`
- [ ] `npm test`
- [ ] `npm run lint:js`
- [ ] `ruff check scripts/`
- [ ] `node scripts/check-replays.mjs native` and `wasm` (if physics or seeding changed)
- [ ] Updated docs (`static/physics.html`, `static/benchmarks.html`, `README.md`, `studies/`, `CHANGELOG.md`) where applicable
