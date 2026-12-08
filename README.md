# Accreto

A real-time 3D **solar system formation simulation** in **Rust**, **WebAssembly**, and **WebGPU** — following our contemporary scientific understanding of protoplanetary disk collapse, pebble accretion, core accretion, disk gap carving, planetary migration, and the terrestrial giant impact era.

**Live:** [accreto.tre.systems](https://accreto.tre.systems/) *(requires a WebGPU-capable browser such as Chrome, Edge, or Safari 26+)*

![Accreto Epoch III — Giant Planet Growth: glowing protostar with T-Tauri bipolar jet, warm inner dust disk, snow line, concentric ALMA dark gaps carved by ringed gas giants, and live Mass vs. Distance diagram](screenshot.png)

## Astrophysical Model

Accreto couples a **double-precision (`f64`) symplectic N-body macro-engine** with a **WebGPU compute particle swarm** (49,152 dust, pebble, icy grain, and ejecta particles by default, adjustable up to 131,072) and a **3D volumetric ray-marched protoplanetary disk**:

1. **Protostellar Collapse & Condensation Fronts (Epoch I)**
   - A young T-Tauri protostar launches collimated bipolar accretion jets while stellar irradiation ($L \propto M_\star^4$ plus pre-main-sequence Hayashi luminosity) and viscous heating establish a live midplane temperature profile $T(r, t)$.
   - As the protostar contracts and disk accretion subsides, the **170 K water snow line** migrates inward. Beyond the snow line, water ice condenses and raises solid surface density ~3×.
2. **Aerodynamic Pebble Accretion & the Jupiter Barrier (Epoch II)**
   - Gas orbits slightly sub-Keplerian due to outward radial pressure support; pebbles lose angular momentum to headwind drag and drift inward onto growing planetary embryos via Hill-regime pebble accretion.
   - Once the first outer giant core reaches the **pebble isolation mass**, it opens a pressure bump that traps incoming icy pebbles outside its orbit — preserving a dry, rocky inner terrestrial zone while outer cores surge.
3. **Core Accretion, Runaway Gas Capture & ALMA Disk Gaps (Epoch III)**
   - Solid cores crossing critical mass (~6.5–12 $M_\oplus$) while nebular gas remains trigger Kelvin-Helmholtz envelope contraction followed by hydrodynamic runaway H₂/He accretion.
   - Massive growing giants carve live **Kanagawa/Crida concentric dark gaps** and **spiral Lindblad density wakes** directly into both the volumetric gas nebula and GPU particle swarm while migrating via Type I and Type II disk torques.
4. **Photoevaporation & the Giant Impact Era (Epoch IV)**
   - Stellar FUV/EUV photoevaporation clears the gas disk over the configured disk lifetime ($\tau_{\text{gas}}$). Without gas eccentricity damping, giant-planet perturbations excite inner-disk eccentricities and drive momentum-conserving **giant impacts**.
   - Collisions track differentiated bulk composition (**Iron**, **Silicate**, **Water Ice**, **H₂/He Gas**), deposit impact energy into incandescent **molten magma-ocean worlds** that cool radiatively, and inject glowing **GPU ejecta plumes** and expanding shockwave rings.
5. **Mature Planetary Architecture (Epoch V)**
   - Settled differentiated worlds — iron-rich inner terrestrials, habitable-zone ocean worlds, super-Earths, ringed gas giants, methane ice giants, asteroid belt, and outer Kuiper debris — evolve in Keplerian equilibrium alongside a live **log-log Mass vs. Semi-Major Axis diagram** overlaid with our Solar System for comparison.

## Scenarios

- **Solar System Analog** — 1.0 $M_\odot$ star, nominal MMSN disk: dry inner rocky planets, snow-line Jupiter/Saturn gas giants, outer ice giants.
- **Compact Super-Earths (M-Dwarf)** — 0.35 $M_\odot$ red dwarf with an inward snow line and tight resonant chain of rocky and oceanic worlds.
- **Hot Jupiter Migration** — Heavy, metal-rich nebula with strong Type II torques driving a newborn giant planet deep into the inner system.
- **Heavy Metal-Rich Disk** — 1.35 $M_\odot$ star and dense nebula forming multiple massive giants and dramatic multi-ring ALMA gaps.
- **Metal-Poor Terrestrial Disk** — Low metallicity (`0.35× Z☉`) and short gas lifetime where gas clears before runaway gas capture can ignite.
- **Grand Tack Resonance** — Resonant Jupiter-Saturn migration reversal that sculpts the inner disk and asteroid belt.

## Architecture

- **Pure Rust + `wgpu` 29** single-crate architecture compiled to `wasm32-unknown-unknown` via `wasm-pack`.
- **7 WGSL shaders** (`disk_compute`, `backdrop`, `nebula_disk`, `particles`, `planets`, `overlays`, `post`) statically validated in `cargo test` via `naga`.
- **Analytic ray-cast 3D spheres & shadowed planetary rings** in `planets.wgsl` — smooth at every zoom level from 50 AU down to hovering beside a molten protoplanet.
- **HDR `Rgba16Float` pipeline** with soft-knee bright-pass, separable Gaussian bloom, and ACES Filmic tonemapping.
- **Deployed on Cloudflare Workers Static Assets** at `accreto.tre.systems`.

## Development

```bash
# Run astrophysics unit tests + naga WGSL shader validation
npm test

# Type-check WASM target and run strict clippy lints
npm run check
npm run lint

# Build release WASM + dist/ bundle and serve locally on http://127.0.0.1:8787
npm run dev

# Dry-run or deploy to Cloudflare Workers (accreto.tre.systems)
npm run deploy:dry-run
npm run deploy
```

## Controls

| Input | Action |
| --- | --- |
| **Drag** | Orbit 3D camera |
| **Scroll** | Zoom in / out |
| **Click planet** (3D or chart) | Inspect composition & follow with camera |
| **Space** | Pause / resume |
| **R** | Reset camera to oblique disk view |
| **C** | Toggle Astrophysics controls panel |
| **M** | Toggle Mass vs. Distance log-log diagram |
| **Esc** | Clear planet selection / unfollow |

## License

MIT
