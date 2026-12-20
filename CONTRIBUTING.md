# Contributing to Accreto

## Run the site

Install [rustup](https://rustup.rs/), Node.js 22+ and wasm-pack (`cargo install wasm-pack`). [rust-toolchain.toml](rust-toolchain.toml) selects stable Rust, rustfmt, Clippy and the WebAssembly target. The frontend has no npm dependencies.

`npm run dev` builds the release bundle and serves it at [127.0.0.1:8787](http://127.0.0.1:8787/). To rebuild while the server runs, use `npm run build` in another terminal.

The [build](scripts/assemble-dist.mjs) pins the [offline cache](static/sw.js) to one release. After rebuilding, reload to check for an update, then close all tabs for that origin and reopen. To test offline, wait for the ready message in Controls, stop the server and open a fresh seed link.

## Where to make changes

- [Simulation](src/physics.rs) schedules the two clocks. [Physics modules](src/physics) handle seeding, migration, growth, collisions and snapshots.
- [Browser startup](static/app.js) connects the frame loop to [controls](static/controls.js), [panels](static/panels.js) and [Analysis](static/analysis.js).
- The [lineup](static/lineup.js) and [poster](static/poster.js) share [layout](static/layout.js) and [planet drawing](static/portraits.js). Keep smoothing in the live lineup so exports retain measured orbits.

## Verify changes

```bash
cargo fmt --check
npm run lint
npm run check
RUSTDOCFLAGS="-D warnings" cargo doc --no-deps
npm test
npm run lint:js
ruff check scripts/
npm run build
```

With the server running, use `uv run scripts/qa-firefox.py` to test WebGPU, playback, replay, portrait export, layouts and device recovery in Firefox. Pass a site URL to check a deployment. The [research replays](studies/README.md#check-a-replay-in-firefox) also compare fast playback with the published measurements.

- Keep Rust free of unsafe code. The shader tests validate the [assembled WGSL](src/shaders.rs) against core WebGPU.
- Use native browser APIs and ES modules. Keep the [physics guide](static/physics.html) and [native benchmarks](static/benchmarks.html) in sync with equations, thresholds and approximations.
- For changes to dynamics or growth, run `cargo run --release --example population_benchmark -- --probe` first. The [research guide](studies/README.md) covers the full benchmark, matched seeds and timestep checks.

## Deploy

Run `npm run deploy:dry-run` to rebuild and inspect the release. After CI passes, an authorised maintainer can publish the tested `dist/` with `wrangler deploy` and verify it with `uv run scripts/qa-firefox.py https://accreto.tre.systems`.

Contributions use the [MIT licence](LICENSE). Report [security issues](SECURITY.md) privately.
