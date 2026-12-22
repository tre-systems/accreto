# Changelog

All notable changes to Accreto are documented in this file.

## [Unreleased]

### Researcher Controls, Batch Runner, Impact Optics & Polish (2026-12-20)
- **Unified top-left tabbed control card:** Consolidated playback, views, and settings into one top-left glass card resting on two compact rows (Epoch readout + Play/Pause, Speed slider, and `Controls ▾` toggle) and expanding into 4 accessible tabs (`Run`, `Disk`, `View`, `System`) with scroll-fade cues, one-click `← Formation` exit in `Flow`/`Orrery`, a minimal `Controls` restore chip when hidden (`T`), and a non-intrusive Service Worker update pill.
- **Parallel Batch Runner (`/batch`):** Added a headless WebAssembly parallel batch runner executing 4–24 seeds simultaneously across CPU Web Workers up to `500 Myr` (no WebGPU required) with side-by-side logarithmic distance strips, Solar System/HZ/snow-line markers, interactive planet hover/tap inspection, architecture badges, lost-to-star & ejected counts, aggregate metrics, deterministic CSV export, and one-click `Open 3D ↗` replay links.
- **Epoch loss counters (`ⓘ`) & self-labelled diagnostics:** Surfaced live **Lost to star** (stellar tidal-disruption removals) and **Ejected** body counts inside the epoch readout popover (`#epoch-guide`), and stamped the full initial disk parameters (`M★`, `MMSN`, `Z☉`, lifetime, migration, `α`, `Σ ∝ r⁻p`) into the Orbital Analysis header (`#analysis-disk`), System Poster PNGs (alongside formation model), and CSV export headers (`lt_myr`, `mig`).
- **Pre-run Disk Setup (`P`), Seed Replay & Exports:** Added a modal pre-run setup dialog (`?setup=1` or *Open setup paused on page load*) with live `t = 0` disk summary, **Surface Density Slope (`p`)**, **Viscosity (`α`)**, **Gas:Dust** readouts, optional **Auto-pause at age (Myr)**, bare-seed or full-URL replay inside the UI, **Export CSV**, and **Export to Lab** (`accreto-lab/v1` Z-up barycentric JSON checkpoint).
- **Kanagawa + rings (`model=kanagawa`):** Added a new formation model pairing moderate evolving dust rings with linear-Σ, planet-inertia (`B/(B + M)`), and gap-floor-damped (`√g_self`) Type II migration plus tighter gap-throttled gas delivery (`gap_local^0.50`), validated by a paired 12-seed Solar Analog benchmark (`studies/solar-analog.md`, `static/data/solar-kanagawa.csv`). Set as the default for fresh interactive browser sessions (except *Hot Jupiter Migration*) while keeping shared links without `&model=`, V1/V2 replays, and all headless census/benchmark runs pinned strictly to `Standard` with bit-for-bit identical fingerprints.
- **Orrery telemetry & astronomical 3D axes:** Added live **Mass**, **Semi-major axis**, and **Inclination** to Orrery, plus toggleable crimson astronomical **X, Y, Z axes** (`Z` key) mapped right-handedly via `(X, Y, Z)_astro = (x, −z, y)_internal` with AU ticks and labels.
- **Realistic impact visualizations:** Upgraded close-up Encounter Replays and live 3D system impacts with 5-stop Planckian blackbody color ramps, depth-clipped raymarched pyroclastic plumes with dark silicate-ash absorption, impactor-to-target scaling, dynamic flash lighting, cooling molten crater basins & fracture waves, and 4,800 curved ballistic ejecta fragments — with zero physics changes.
- **Cohesive per-system planet naming collections:** Replaced generic `Accreto b/c/d` labels with 16 curated 24-name collections (384 unique names across Hellenic, Norse, Mesopotamian, Celtic, Egyptian, Astronomers, Polynesian, Japanese, Vedic, Tempest, Starlore, Andean, Slavic, Minerals, Winds, and Mythic Isles — excluding Solar System planet names to avoid ambiguity with the `V` overlay), deterministically chosen per seed with inner/outer snow-line registers, stable across orbit crossings, and carried through the Inspector, Lineup, System Poster, Batch Runner, CSV, and Accreto Lab JSON exports.
- **Reliability, shaders & documentation:** Split legacy native `--control` benchmarks into `/benchmarks`, unified `/physics` citations (`[1]–[61]`) and cross-site navigation/OG metadata, hardened WebGPU-unavailable fallback (linking directly to `/batch` without Popover crashes), guarded WGSL shaders against negative-base `pow(..., 2.0)` and backlit `normalize(0)` NaNs, and verified Setup/Seed/Auto-pause/Export edge cases.

## [0.6.1] — 2026-12-18

### Physics V2, Research Studies & Interactive Views
- **Physics V2 & cross-target reproducibility:** Fixed the pebble-isolation check (`physics=2`), pinned `libm` math across native and WebAssembly builds, added binary replay fingerprint verification (`scripts/check-replays.mjs`), and archived the complete V1 edition under `/archive/2026-12-15/`.
- **Five interactive browser V2 studies:** Published `/census` (504-star Planet census), `/growth` (Formation experiments), `/frontiers` (Population & surveys with transit/RV observability), `/balance` (Migration & dust with 100 kyr REBOUND tracking), and `/stability` (Orbital stability via MERCURIUS & IAS15), alongside supporting notes in `studies/`.
- **Interactive exploration & playback:** Added **Orrery** (gravity-only orbital preview with **Follow one orbit**), **Flow** (interactive pebble-transport inspection), **Planet history** & WebGPU **Encounter replays**, **Analysis (`X`)** orbital diagnostics, **Discover / Compare (`D`)**, **Web Worker 100× playback** with resumable checkpoints, and offline PWA installation (`static/sw.js`).
- **Multiple stars & encounter physics:** Added hierarchical Close Circumbinary (`Kepler-47`), Wide Binary (`Alpha Cen`), and Hierarchical Triple presets, physical-radius swept contact & stellar-crossing detection, 4th-order forward symplectic single-star integration with optional post-gas **Fine steps**, and radial inner-cavity damping.

### Visualization & Multiscale Rendering
- Added **sublinear distance-adaptive semantic zoom** (`r_vis ∝ d^0.80` in free-cam, smooth handoff to true perspective close-up on planet focus) and an opt-in **1:1 True Scale** mode with telescope-style photometric glints, optical stellar corona, and live magnification badges inside the Planet Inspector.
- **Photorealistic Planetary & System Optics Pass:** Added analytic equatorial oblateness for gas/ice giants (`6.2%–9.2%`), 3D cellular impact craters with raised rims, bright ray ejecta & terminator normal relief, Oren–Nayar/Lommel–Seeliger regolith photometry, Minnaert gaseous limb shading, Great Red Spot & Saturnian polar hexagon, shadowed Neptunian methane cirrus, domain-warped continents with Coriolis clouds & GGX ocean sun-glint, Rayleigh aerial perspective & Cassini backlit crescents, aperiodic planetary ring optical depth, T-Tauri starspots with Claret limb darkening, host-star-tinted flared protoplanetary disk scattering (28–40 steps half-res) + inner sublimation wall glow, HR-diagram 3-layer spectral starfield, and post-curve AgX Punchy chroma preservation.

## [0.6.0] — 2026-12-09

### Astrophysics & Performance
- Upgraded viscous disk heating to a Bell–Lin opacity-thermostat + Alcalá `Ṁ ∝ M★^1.8` law with a Lambrechts–Johansen outward pebble production front, `1450 K` silicate sublimation, coupled Thomas-tridiagonal boundary bins, and smooth magnetospheric cavity bounds (`0.017–0.085 AU`).
- Replaced outward periapsis kicks with an Oberth-free circularizing Masset cavity trap; added Pierens–Raymond viscous Grand-Tack gating, 4:3/3:2 compact-chain resonant braking, and 4-tier energy-neutral post-gas stirring.
- Improved impact thermodynamics (mass-weighted H₂/silicate specific heat and `T^4` radiative combination), Fortney giant degeneracy compression, Earth-matched `0.05%` inner water fraction, isolated hyperbolic rogues, exact flyby star back-reaction + tidal disk truncation, and Domingos Hill-stability pruning for volcanic Io / hazy Titan / icy / rocky moons.
- Added minor-body gravity/collision partitioning (`< 0.012 M⊕`), single-`ln(r)` `DiskGrid::sample_all(r)`, and `max_substeps = 180` exact symplectic Verlet — achieving a ~5× benchmark speedup (102 runs in 74.7 s).

### Graphics, Shaders & WebGPU
- Upgraded tone mapping to **AgX Punchy** with 5-tap bilinear-folded bloom and zero `unsafe` code in WebGPU render passes.
- Added clip-space billboard frustum culling, 360°-occluded IGN-dithered violet-indigo XUV cometary tails, edge-on HH 30 dark midplane dust absorption across the protostar, obsidian-crimson Hot Jupiters with eastward substellar hotspots, deep Cassini nightsides, orthonormal tangent-space surface relief, equatorial ring/moon alignment with opposition surge, and ridged synestia vapor rings.
- Lowered close-up zoom floor to `0.028 AU`, added star-mass-scaled camera framing for `0.12 M☉` TRAPPIST-1 systems, workgroup-aligned GPU particle counts (`60,032` default), and filtered `< 0.05 M⊕` embryos out of compute gravity.

### UI, Accessibility & Documentation
- Fixed shareable `?scenario=&seed=` URL hydration TDZ bug and added custom physics parameter URL serialization (`m, d, z, lt, mig`) plus same-seed `Apply (Same Seed)`.
- Hoisted `#lineup-tooltip` to top-level fixed (`z-index: 220`) with card dodging and safe `textContent` updates, kept `#status-toast` permanently mounted for `aria-live`, collapsed `Nebula & Star` in `<details>`, added live `#encounter-pill` for Cosmic Events, and added a 1-click `View 3D Moons (0.10×)` ↔ `Restore` pill inside the Planet Inspector.
- Overhauled the 2D lineup (2-pass monotonic ring-aware non-overlap, cached backdrop, synestia/PDS 70c rings) and async `1600×540` poster exporter (3-tier staggered captions).
- Updated `/physics` equations, Figures 3/4/6, v0.6.0 102-run observational benchmark summary, and all 41 references.

## [0.5.0] — 2026-12-09
- Added `0.12 M☉` TRAPPIST-1 Resonant Chain scenario, 3D Keplerian orbiting moons (slow-mo/paused), transient molten post-impact synestia rings, anti-stellar XUV photoevaporation tails, smooth glint-to-sphere emergence, Solar System reference overlay (`V`), `1600×540` poster export, Rogue Planet & Passing Star Flyby sandbox events, and emergent planet origin biographies.

## [0.4.0] — 2026-12-09
- Added bottom log-scale solar system lineup strip with planets, rings, moons, belts, and live collision shockwaves; calibrated zero-planet initialization (`t = 0.00 Myr`), Bondi-to-Hill pebble accretion, and 96-run observational population synthesis.

## [0.3.0] — 2026-12-09
- Set serene `0.30×` default playback speed, added 3D volumetric blackbody giant-impact plumes and anisotropic Keplerian-sheared ejecta bursts, and introduced four-regime Leinhardt–Stewart collisions.

## [0.2.0] — 2026-12-09
- Introduced conservative 128-bin `DiskGrid`, Birnstiel pebble drift, Kanagawa gaps, emergent Lindblad migration & Grand Tack, half-res Beer–Lambert volumetric gas disk, 3-level Karis bloom + AgX tone mapping, pointer-reveal minimalist HUD, and `/physics` companion essay.

## [0.1.0] — 2026-12-08
- Initial Rust + WebAssembly + WebGPU solar system formation simulator deployed to `accreto.tre.systems`.
