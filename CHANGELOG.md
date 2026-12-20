# Changelog

All notable changes to Accreto are documented in this file.

## [Unreleased]

### Researcher Controls, Orrery & Solar Analog Migration (2026-12-20)
- **Orrery telemetry & astronomical 3D axes:** Added live **Mass**, **Semi-major axis**, and **Inclination** to the Orrery target readout, plus toggleable thin crimson astronomical **X, Y, Z axes** (`Z` key, Orrery **Axes** button, and `Overlays & Graphics` switch) mapped right-handedly from internal Y-up via `(X, Y, Z)_astro = (x, −z, y)_internal` with AU ticks and camera-aligned labels.
- **Pre-run Disk & Run Setup (`P`):** Added a native modal setup dialog (`?setup=1` or persisted *Open setup paused on page load* preference) exposing **Surface Density Slope (`p`)**, **Viscosity (`α`)**, live **Gas : Dust** ratio readouts, optional **Auto-pause at age (Myr)** (up to `1,000 Myr`), and a live `t = 0` initial disk summary before pressing **Run Simulation**.
- **In-app Seed/URL replay & data exports:** Added a **Seed / Share URL** replay input accepting either bare seed integers or pasted `Share Seed` links directly inside the UI, plus **Export CSV** (planet table) and **Export to Lab** (`accreto-lab/v1` Z-up barycentric JSON checkpoint).
- **Kanagawa + rings (`model=kanagawa`):** Added a new formation model combining moderate evolving dust rings, linear-Σ planet-inertia & gap-floor-damped Type II migration, and tighter gap-floor gas delivery, backed by a paired 12-seed Solar Analog benchmark (`studies/solar-analog.md`, `static/data/solar-kanagawa.csv`) while preserving V1/V2 replay fingerprints bit-for-bit.
- **UI polish:** Fixed 2-line wrapping on the `Analysis ↗` chart header button and kept the collapsed top-left `⚙` cog subtly visible so touch/iPad users don’t lose controls.

### Visualization & Multiscale Rendering
- Added **sublinear distance-adaptive semantic zoom** (`r_vis ∝ d^0.80` in free-cam, smooth handoff to true perspective close-up on planet focus) so planets keep a clean, comfortable screen size across zoom while shrinking toward true physical AU to reveal inner orbits and dust wakes.
- Added an opt-in **1:1 True Scale** mode (`Scale: Adaptive | True Scale` in the `⚙` drawer) rendering exact physical planetary and stellar radii with telescope-style photometric glints and optical stellar corona at system scale, plus seamless close-up inspection on click.
- Added an unobtrusive live visual magnification badge (`Visual ×N` / `Close-up ×N`) inside the Planet Inspector and synced `/physics` documentation.
- **Photorealistic Planetary & System Optics Pass:** Added analytic equatorial oblateness for gas/ice giants (`6.2%–9.2%` on Jupiter/Saturn-class), 3D cellular impact craters with raised rims, bright ray ejecta & terminator normal relief on rocky worlds and moons, physically based Oren–Nayar/Lommel–Seeliger regolith photometry, Minnaert gaseous limb shading, anticyclonic swirling Great Red Spot & Saturnian polar hexagon, shadowed Neptunian methane cirrus, domain-warped continents with Coriolis clouds & GGX microfacet ocean sun-glint, Beer–Lambert Rayleigh aerial perspective & Cassini backlit atmospheric crescents, shared aperiodic C/B/Cassini/A/Encke/Keeler/F ring optical-depth profile, T-Tauri starspots with Claret limb darkening, host-star-tinted flared protoplanetary disk scattering (56 steps) + inner sublimation wall glow, HR-diagram 3-layer spectral starfield, and corrected post-curve AgX Punchy chroma preservation.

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
