# Accreto

**Real-time 3D solar system formation simulation in Rust, WebAssembly, and WebGPU.**

Live at **[accreto.tre.systems](https://accreto.tre.systems/)** · Companion science essay at **[accreto.tre.systems/physics](https://accreto.tre.systems/physics)**

![Accreto protoplanetary disk and planetary formation](screenshot.png)

## What Accreto Simulates

Accreto evolves a young star and its protoplanetary nebula from dust and millimeter pebbles to fully formed planetary systems in real time — using one unified physics engine across all six scenarios:

- **Exact Barycentric *N*-Body Gravity (`f64`):** All-pairs Newtonian gravity with the stellar indirect reflex term, right-handed `+Y` prograde coordinates, and adaptive symplectic Velocity Verlet substepping (Δ*t* ≤ *P*<sub>min</sub>/22).
- **Conservative 128-Bin 1D `DiskGrid`:** Implicit Thomas-tridiagonal viscous gas diffusion (Lynden-Bell & Pringle), Owen–Clarke–Ercolano inside-out EUV/FUV photoevaporation, optical-depth-blended Chiang–Goldreich + Bitsch thermodynamics, four live condensation fronts (silicates, H₂O snow line, CO₂, CO), and Kopparapu habitable zone bounds.
- **Birnstiel Pebble Drift & Automatic Kanagawa Traps:** Finite-difference midplane pressure gradient η(*r*) with fragmentation/drift Stokes numbers — gap-opening giants automatically flip η < 0 along their outer gap rim to create bright ALMA dust rings.
- **Core Accretion & Emergent Migration:** Ormel–Liu 2D/3D pebble capture up to Bitsch *M*<sub>iso</sub>, Ikoma Kelvin–Helmholtz contraction, Tanigawa–Tanaka gap-limited runaway gas capture, and live inner-vs-outer gap Lindblad torques plus a universal magnetospheric cavity trap (yielding Hot Jupiters and Grand Tack outward reversals without scenario-specific hacks).
- **Giant Impacts & XUV Radius Valley:** Hill-bounded Leinhardt–Stewart mergers and grazing hit-and-run mantle stripping (producing magma oceans and iron-enriched Mercury analogs), continuous Zeng + Lopez–Fortney planetary radii, and Owen–Wu XUV photoevaporation.
- **WebGPU HDR Rendering:** 60,000–100,000 compute-shader dust tracers with Ω<sub>K</sub>/St Stokes drag and giant-impact ejecta bursts, half-resolution Beer–Lambert volumetric gas scattering with Henyey–Greenstein phase function and edge-on dust lanes, raycast planetary spheres with warm circumplanetary sub-disks that cool into icy rings, 3-level progressive Karis bloom, and AgX filmic tone mapping.
- **Zero-Clutter Interface:** Full-bleed cosmos on load with gentle Autopilot drift, pointer-reveal corner `⚙` settings drawer, draggable handle, anchored `?` explanations, optional Mass–Distance plot and epoch clock, and click-to-inspect planet telemetry.

## Architecture

| Layer | Technology | Responsibility |
| --- | --- | --- |
| Astrophysics & 1D Disk | Rust (`src/disk.rs`, `src/physics.rs`, `src/units.rs`) | `f64` N-body Verlet, 128-bin `DiskGrid`, accretion, migration, collisions, XUV |
| GPU Compute & HDR Render | `wgpu` 29 + WGSL (`src/renderer.rs`, `src/postprocess.rs`, `src/shaders/*.wgsl`) | 60k–100k tracer swarm, half-res volumetric disk, raycast worlds, Karis bloom, AgX |
| Minimalist HUD & Docs | Vanilla ES modules + HTML/CSS (`static/`) | Pointer-reveal `⚙` glass drawer, HiDPI Mass Plot, `/physics` illustrated article |
| Hosting | Cloudflare Workers Static Assets (`wrangler.jsonc`) | Edge-cached hashed bundles + clean `/physics` routing on `accreto.tre.systems` |

## Development

Prerequisites: Rust (`rustup target add wasm32-unknown-unknown`), `wasm-pack`, Node.js 22+.

```bash
# Run all 25 physics, conservation, DiskGrid, camera, and strict core-WebGPU WGSL tests
npm test

# Type-check wasm32 target, run strict Clippy, and check JS syntax
npm run check && npm run lint && npm run lint:js

# Build release WASM + content-hashed dist/ bundle
npm run build

# Serve dist/ locally on http://127.0.0.1:8787
npm run serve
```

## Deploying

```bash
npm run build
npx wrangler deploy --dry-run
npx wrangler deploy
```

## License

MIT — Total Reality Engineering (`tre.systems`)
