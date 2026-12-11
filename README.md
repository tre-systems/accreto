# Accreto

[![CI](https://github.com/tre-systems/accreto/actions/workflows/ci.yml/badge.svg)](https://github.com/tre-systems/accreto/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Real-time 3D solar system formation simulation in Rust, WebAssembly, and WebGPU.**

Live at **[accreto.tre.systems](https://accreto.tre.systems/)** · Companion science essay at **[accreto.tre.systems/physics](https://accreto.tre.systems/physics)**

![Accreto protoplanetary disk and planetary formation](screenshot.png)

## What Accreto Simulates

Accreto evolves young single, binary, and trinary star systems from dust and millimeter pebbles to fully formed planetary systems in real time — using one unified physics engine across ten presets (seven single-star disks including an ultra-cool `0.12 M☉` **TRAPPIST-1 Resonant Chain**, plus **Circumbinary**, **Wide Binary**, and **Hierarchical Trinary** star systems):

- **Exact Multi-Star & Planetary *N*-Body Gravity (`f64`):** Symplectic Velocity Verlet for 1–3 bound stars, planets, and passing field stars in the disk-host coordinate frame with exact indirect reflex (−*a*<sub>origin</sub>), minor-body gravity partitioning (`< 0.012 M⊕`), right-handed `+Y` prograde coordinates, and adaptive substepping (Δ*t* ≤ min(*P*<sub>min</sub>/18, *P*<sub>bin</sub>/40), up to 240 substeps).
- **Conservative 128-Bin 1D `DiskGrid`:** Coupled implicit Thomas-tridiagonal viscous gas diffusion (Lynden-Bell & Pringle), Owen–Clarke–Ercolano inside-out photoevaporation, optical-depth-blended Chiang–Goldreich + Alcalá-scaled viscous thermodynamics, Artymowicz–Lubow / Pichardo circumbinary tidal cavities and wide-companion outer truncation, Holman–Wiegert P/S-type stability radii, Mardling–Aarseth hierarchical bounds, Lambrechts–Johansen pebble production front, silicate sublimation, flyby tidal truncation, four live condensation fronts (silicates, H₂O snow line, CO₂, CO), and Kopparapu / Haghighipour–Kaltenegger spectrally weighted habitable zones across `0.10–2.00 M☉`.
- **Birnstiel Pebble Drift & Automatic Kanagawa Traps:** Finite-difference midplane pressure gradient η(*r*) with fragmentation/drift Stokes numbers — gap-opening giants and circumbinary tidal cavity rims automatically flip η < 0 to trap pebbles in bright ALMA dust rings.
- **Zero Pre-Formed Planets & Bondi-to-Hill Core Accretion:** Every scenario starts at `t = 0.00 Myr` with zero planets (`141` Ceres-to-sub-Lunar `< 0.011 M⊕` streaming-instability planetesimals and `97.4%–99.96%` of solid mass inside `DiskGrid`); Bondi-to-Hill 3D/2D pebble capture up to Bitsch *M*<sub>iso</sub> plus Lissauer-isolated inner oligarchic growth organically builds snow-line icy cores, inner rocky embryos, Ikoma Kelvin–Helmholtz contraction (`10.2 M⊕`, τ<sub>KH</sub> ∝ *M*<sub>core</sub><sup>−2.8</sup>), Tanigawa–Tanaka gap-limited runaway gas capture, and emergent Lindblad migration, 4:3/3:2 resonant braking, and magnetospheric/circumbinary cavity parking.
- **Giant Impacts, Moons, Belts & XUV Radius Valley:** Four-regime Hill-bounded Leinhardt–Stewart collisions (accretion, oblique Moon-forming synestia forging rocky moons, hit-and-run mantle stripping, and continuous erosive shatter) with H₂/silicate heat capacity, Canup–Ward circumplanetary giant moons pruned by per-moon Domingos Hill stability, Asteroid & Kuiper Belt clustering, energy-neutral Chambers–Wetherill post-gas stirring, continuous Zeng + Lopez–Fortney + Fortney degeneracy radii, and continuous Owen–Wu PMS-saturated XUV photoevaporation.
- **WebGPU HDR Rendering (zero `unsafe`):** 20,000–100,000 (default `60,032` desktop / `28,032` tablet, 64-aligned) SIMD-coherent compute-shader dust tracers with workgroup-cached top-32 massive planet + 1–3 bound star (with exact −*a*<sub>origin</sub> reflex) + passing-star gravity, Ω<sub>K</sub>/St Stokes drag, gap- and cavity-aware respawns, and multi-impact Keplerian-sheared ejecta; opportunistic `Rg11b10ufloat` HDR pipeline with pre-baked Milky Way LUT, half-resolution stratified Beer–Lambert volumetric gas scattering (28–40 tight flared-envelope steps) with an edge-on HH 30 dark equatorial dust lane; frustum-culled raycast worlds with **multi-star illumination** (up to 3 luminous stars per fragment for multi-star crescents, spectral tints, twin GGX ocean glints, separate Cassini ring shadows, and moon eclipses), **distance-adaptive semantic zoom** (plus opt-in **1:1 True Scale**), continuous **glint-to-sphere emergence**, tangent-space relief, opposition-surged icy rings, transient ridged **molten post-impact synestia rings**, 360°-occluded anti-stellar **XUV cometary tails**, **3D Keplerian orbiting moons** (gated to paused or `< 0.18×`, with a 1-click `View 3D Moons (0.10×)` button in the Inspector), 5-pass Karis/tent progressive bloom, **AgX Punchy** filmic tone mapping, and a rolling-EMA dynamic resolution governor for smooth tablet/iPad performance.
- **Discovery, Sandbox & Sharing:** Full-bleed cosmos at serene `0.30×` orbital pace (`0.05×–10×`) with a top-right live epoch clock and synced speed/play-pause pill; locked-scale bottom logarithmic planetary lineup showing twin circumbinary limbs, tidal cavities, outer companion stars, live expanding collision shockwave flashes, toggleable **Solar System Reference** (`V`), and one-click `1600×540` **System Portrait PNG** export; on-demand scrollable Planet Inspector with bulk density and **emergent formation origin biographies**; shareable `?scenario=&seed=` (plus custom multi-star & disk parameter) URLs; interactive **Rogue Planet Intruder** (`~1.2 M♃`) and **Passing Star Flyby** (`0.45–0.75 M☉` M/K-dwarf) sandbox triggers; pointer-reveal `⚙` settings drawer with custom **Star System** hierarchy controls (`Single`, `Close Binary`, `Wide Binary`, `Hierarchical Trinary`) inside collapsible `Nebula & Star`; and click-to-inspect close-up follow-cam down to `0.028 AU`.

## Architecture

| Layer | Technology | Responsibility |
| --- | --- | --- |
| Astrophysics & 1D Disk | Rust (`src/disk.rs`, `src/physics.rs`, `src/units.rs`) | `f64` N-body Verlet, 128-bin `DiskGrid`, accretion, migration, collisions, XUV |
| GPU Compute & HDR Render | `wgpu` 29 + WGSL (`src/renderer.rs`, `src/postprocess.rs`, `src/shaders/*.wgsl`) | 20k–100k (60k default) tracers, half-res volumetric disk, raycast worlds, Karis bloom, AgX Punchy |
| Minimalist HUD & Docs | Vanilla ES modules + HTML/CSS (`static/`) | Pointer-reveal `⚙` glass drawer, bottom lineup + poster, Mass Plot, `/physics` illustrated article |
| Hosting | Cloudflare Workers Static Assets (`wrangler.jsonc`) | Edge-cached hashed bundles with modulepreload + clean `/physics` routing on `accreto.tre.systems` |

## Development

Prerequisites: Rust (`rustup target add wasm32-unknown-unknown`), `wasm-pack`, Node.js 22+.

```bash
# Run all 48 physics, multi-star conservation/formation, DiskGrid, moons/belts, rogue/flyby, TRAPPIST-1, camera, renderer, and strict core-WebGPU WGSL/smoothstep tests
npm test

# Run the full 102-run 40-100 Myr observational population-synthesis benchmark (~75s release)
cargo run --release --example population_benchmark

# Type-check wasm32 target, run strict Clippy, and run JS syntax + static hygiene checks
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

## Contributing & Security

- Contributions are welcome — see [CONTRIBUTING.md](CONTRIBUTING.md) for local setup, verification commands, and astrophysics benchmark guidelines.
- Release history is tracked in [CHANGELOG.md](CHANGELOG.md).
- To report a security issue privately, see [SECURITY.md](SECURITY.md).

## License

[MIT](LICENSE) — Total Reality Engineering (`tre.systems`)
