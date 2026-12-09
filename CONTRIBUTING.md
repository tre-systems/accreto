# Contributing to Accreto

Thank you for your interest in contributing to Accreto! Whether you are improving the astrophysics model, refining WGSL shaders, fixing UI/accessibility edge cases, or tightening documentation, pull requests and issues are welcome.

## Prerequisites

- **Rust** (`stable` toolchain with `rustfmt`, `clippy`, and `wasm32-unknown-unknown` target — installed automatically via `rust-toolchain.toml`)
- **`wasm-pack`** (`cargo install wasm-pack`)
- **Node.js 22+** (zero external npm dependencies required for local dev/build)
- A WebGPU-capable browser (Chrome/Edge, Safari 18+, or current Firefox)

## Local Development

```bash
# Build release WASM + content-hashed dist/ and serve locally on http://127.0.0.1:8787
npm run dev

# Or run steps individually:
npm run build
npm run serve
```

## Verification Checklist Before Opening a PR

Please make sure every check passes cleanly:

```bash
# Format & lint Rust
cargo fmt --check
npm run lint

# Type-check WebAssembly target & rustdoc
npm run check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps

# Run all physics, DiskGrid, camera, renderer, and strict core-WebGPU WGSL tests
npm test

# Run JS syntax + static HTML/TDZ/DOM hygiene checks
npm run lint:js

# Verify release WASM + dist/ assembly
npm run build
```

### Astrophysics Changes

If you modify `src/disk.rs`, `src/physics.rs`, `src/units.rs`, or `src/scenarios.rs`, please also run the native multi-seed population benchmark to verify long-term conservation and observational realism:

```bash
# Fast smoke probe (~20-35s)
cargo run --release --example population_benchmark -- --probe

# Full 102-run ensemble (~75s)
cargo run --release --example population_benchmark
```

## Code Standards

- **Zero `unsafe` code** in application Rust modules.
- **Strict core WebGPU WGSL** — all shaders in `src/shaders/*.wgsl` must pass Naga validation with `Capabilities::empty()` (enforced automatically by `npm test`).
- **Zero-dependency frontend** — keep `static/` vanilla ES modules, HTML, and CSS without bundler overhead.
- **Honest physics documentation** — if you change an equation, threshold, or approximation, update `static/physics.html` so the companion essay stays faithful to the code.

## License

By contributing to Accreto, you agree that your contributions will be licensed under the [MIT License](LICENSE).
