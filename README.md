# Accreto

**Real-time 3D solar system formation simulation in Rust, WebAssembly, and WebGPU.**

Live at **[accreto.tre.systems](https://accreto.tre.systems/)** · Companion science essay at **[accreto.tre.systems/physics](https://accreto.tre.systems/physics)**

![Accreto protoplanetary disk and planetary formation](screenshot.png)

## What Accreto Simulates

Accreto evolves a young star and its protoplanetary nebula from dust and millimeter pebbles to fully formed planetary systems in real time — using one unified physics engine across all seven scenarios (including an ultra-cool `0.12 M☉` **TRAPPIST-1 Resonant Chain**):

- **Exact Barycentric *N*-Body Gravity (`f64`):** All-pairs Newtonian gravity with the stellar indirect reflex term, right-handed `+Y` prograde coordinates, and adaptive symplectic Velocity Verlet substepping (Δ*t* ≤ *P*<sub>min</sub>/22).
- **Conservative 128-Bin 1D `DiskGrid`:** Implicit Thomas-tridiagonal viscous gas diffusion (Lynden-Bell & Pringle), Owen–Clarke–Ercolano inside-out EUV/FUV photoevaporation, optical-depth-blended Chiang–Goldreich + Bitsch thermodynamics, four live condensation fronts (silicates, H₂O snow line, CO₂, CO), and Kopparapu habitable zone bounds.
- **Birnstiel Pebble Drift & Automatic Kanagawa Traps:** Finite-difference midplane pressure gradient η(*r*) with fragmentation/drift Stokes numbers — gap-opening giants automatically flip η < 0 along their outer gap rim to create bright ALMA dust rings.
- **Zero Pre-Formed Planets & Bondi-to-Hill Core Accretion:** Every scenario starts at `t = 0.00 Myr` with zero planets (only Ceres-to-sub-Lunar `< 0.011 M⊕` streaming-instability planetesimals and >99.6% of solid mass in `DiskGrid` pebbles); Ormel–Klahr / Lambrechts–Johansen Bondi-to-Hill 3D/2D pebble capture up to Bitsch *M*<sub>iso</sub> plus Lissauer-isolated inner oligarchic growth organically builds snow-line icy cores (~0.4–1 Myr), inner rocky embryos (~1.4–3 Myr), Ikoma Kelvin–Helmholtz contraction (`10.2 M⊕`), Tanigawa–Tanaka gap-limited runaway gas capture (~2–4 Myr), and emergent Lindblad migration + cavity traps.
- **Giant Impacts, Moons, Belts & XUV Radius Valley:** Four-regime Hill-bounded Leinhardt–Stewart collisions (accretion, oblique Moon-forming synestia forging rocky moons, hit-and-run mantle stripping, and erosive shatter), Canup–Ward circumplanetary giant moons (tidally stripped on Hot Jupiters), Asteroid & Kuiper Belt clustering, Chambers–Wetherill post-gas Hill stirring, continuous Zeng + Lopez–Fortney radii, and Owen–Wu PMS-saturated XUV photoevaporation.
- **WebGPU HDR Rendering:** 20,000–100,000 (default 60,000) compute-shader dust tracers with workgroup-cached top-32 planet (+ passing star) gravity, Ω<sub>K</sub>/St Stokes drag with radial/vertical turbulence, and multi-impact Keplerian-sheared ejecta; half-resolution Beer–Lambert volumetric gas scattering co-rotating on the orbital clock; scale-adaptive star/close-orbit clearance (Hot Jupiters & TRAPPIST-1 worlds never clip the star or carry ice rings); **3D Keplerian orbiting moons** (shown when paused or in slow motion `≤ 0.18×` so moons glide smoothly without strobing) with analytic planetary eclipse shadows and distinct Io/Europa/Titan/Lunar textures; transient **incandescent post-impact molten synestia debris rings**; anti-stellar **XUV atmospheric photoevaporation cometary tails** on scorching close-in worlds; analytic Cassini ring shadows cast across Juno/Saturn/JWST gas giant clouds, Apollo-style coastal Ocean Worlds, and differentiated Mercury/Venus/Mars/Europa surfaces; 3-level progressive Karis bloom and AgX filmic tone mapping.
- **Discovery, Sandbox & Sharing:** Full-bleed cosmos at serene `0.30×` orbital pace (`0.05×–10×`), bottom logarithmic planetary lineup with live expanding collision shockwave flashes, toggleable **Solar System Reference** ghost overlay (`V`), and one-click high-res **System Portrait PNG** export; on-demand Planet Inspector with bulk density and **emergent formation origin biographies**; shareable `?scenario=&seed=` URLs; interactive **Rogue Planet Intruder** (`~1.2 M♃`) and **Passing Star Flyby** (`0.55 M☉` K-dwarf) N-body sandbox triggers; pointer-reveal corner `⚙` settings drawer, optional Mass–Distance plot and epoch clock, and click-to-inspect close-up follow-cam with moon orbital tracks and seamless merger handoff.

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
# Run all 32 physics, conservation, DiskGrid, moons/belts, rogue/flyby, TRAPPIST-1, camera, and strict core-WebGPU WGSL tests
npm test

# Run the multi-seed 40-100 Myr observational population-synthesis benchmark
cargo run --release --example population_benchmark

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
