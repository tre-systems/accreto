# Accreto

[![CI](https://github.com/tre-systems/accreto/actions/workflows/ci.yml/badge.svg)](https://github.com/tre-systems/accreto/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

[Open Accreto](https://accreto.tre.systems/) to watch planets grow from a disk of gas and solids. Change the disk, replay the same starting conditions and follow individual planets through encounters. The simulation runs in your browser using Rust, WebAssembly and WebGPU.

![Accreto showing planets forming in a disk](screenshot.png)

## Install and use offline

On iPad or iPhone, open Accreto in Safari, tap **Share** and choose **Add to Home Screen**. Enable **Open as Web App** and tap **Add**. Other browsers offer installation through their menus where supported.

Open the installed app once while connected. Check **Controls → System → Install & offline use** for offline readiness and the optional **Keep screen awake during playback** switch. The simulator, reference systems and guides work offline while the browser retains the files. Large research downloads need a connection. WebGPU is required for the 3D view; the [Parallel Batch Runner](https://accreto.tre.systems/batch) runs the same Rust/WebAssembly physics on CPU Web Workers without WebGPU.

## Quick start, seeds and physics versions

Try the [guided metallicity comparison](https://accreto.tre.systems/physics#experiment) ([0.50× solar](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&physics=2&z=0.50) vs. [1.50× solar](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&physics=2&z=1.50)) or jump straight into [Solar Analog at 5 Myr](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&physics=2&age=5.00) to inspect **Planet history** and **Replays**.

**Share Seed** copies a link with the starting conditions and physics version; paste either a bare seed or a full link into the **Seed** box or **Setup (`P`)** to replay from `t = 0`. New runs and the five web studies use **Physics V2** (the [original V1 edition](https://accreto.tre.systems/archive/2026-12-15/census) stays archived, and versionless links open in V1—see [Replaying a shared seed](https://accreto.tre.systems/physics#versions) for the pebble-isolation change).

## Explore a system

| Control | What to look for |
| --- | --- |
| **P** · Setup | Configure preset, seed/URL, optional auto-pause age, disk mass, surface-density slope *p* (in Σ ∝ r⁻ᵖ), metallicity (gas:dust ratio), turbulent viscosity *α*, lifetime and formation model with a live `t = 0` disk summary before pressing **Run Simulation ▶** (with an optional *Open setup paused on page load* switch). |
| **D** · Discover | Draw a disk or find the planet that migrated farthest. Ten presets cover single stars, binaries and a triple. |
| **X** · Analysis | Compare masses, eccentricities and remaining solids. The lineup smooths and separates crowded planets. Analysis shows their measured orbits. |
| Select a planet · **Esc** to release | Inspect growth, impacts and composition. Follow mode limits playback to keep the orbit readable. Releasing restores the system speed. |
| Speed slider | Set a target from 0.00001× to 100×. Above 1×, open the epoch readout (**ⓘ**) to see the measured rate. Fast playback runs more steps while keeping the same accuracy settings. |
| **Flow** | Slide the dashed ring across the disk to read pebble transport. Cyan moves inward, orange moves outward and gold rings mark traps. |
| **Orrery** | Hold formation and explore orbits under gravity with live mass, semi-major axis, inclination, period, speed, eccentricity and closest/farthest distances (apsides). Pick a body, choose **Follow one orbit**, or toggle **Axes** (**Z**) for right-handed astronomical X–Y (disk plane) / Z (polar) axes. |
| **History** | Choose a surviving seed. Play its growth, scrub by sample or jump to a milestone. The gold trace shows log mass. Compare the orbit in cyan with the dashed snow line. |
| **Replays** | Filter close passes and impacts. Jump to the closest sample or contact. The encounter clock counts orbital time. Motion after impact is illustrative. |
| **Batch Runner** ([`/batch`](https://accreto.tre.systems/batch)) | Run 4–24 seeds in parallel across CPU Web Workers (no WebGPU required), compare systems on a shared logarithmic distance axis, inspect planets, export CSV or open any seed live in 3D. |
| **Export CSV / Lab** | Download surviving chart bodies (≥ 0.015 M⊕) as CSV, or export bound single-star bodies (≥ 0.015 M⊕) as a Z-up barycentric `accreto-lab/v1` JSON checkpoint for [Accreto Lab](https://accreto-lab.tre.systems/). |
| Epoch readout (**ⓘ**) | Compare system age with elapsed orbital years. Accreto accelerates growth relative to orbits, so a run spanning millions of years cannot establish long-term stability. |
| **B** then **4** | Compare scattered light and a 1.3 mm dust illustration edge-on. Visible grains are tracers. Impacts use physical radii even when planets look larger. |
| **V** | Compare the lineup with the Solar System. |

The [physics guide](https://accreto.tre.systems/physics) explains the model and its limits. The green band is a main-sequence reference; it cannot establish whether a young planet has liquid water.

## Research

| Question | Study | Reproduce |
| --- | --- | --- |
| Can Accreto form a Solar System? | [Planet census](https://accreto.tre.systems/census) | [504 systems](studies/README.md#reproducing-the-planet-census) |
| Where do compact planets and distant giants go? | [Formation](https://accreto.tre.systems/growth) | [Growth histories](studies/README.md#reproducing-the-formation-experiments) |
| Which planets would a survey detect? | [Population & surveys](https://accreto.tre.systems/frontiers) | [Selection effects](studies/README.md#reproducing-the-population-study) |
| How much material stays in the outer disk? | [Migration & dust](https://accreto.tre.systems/balance) | [Paired disks](studies/README.md#reproducing-the-migration-and-dust-study) |
| What survives after the gas clears? | [Orbital stability](https://accreto.tre.systems/stability) | [Independent integrations](studies/README.md#reproducing-the-independent-orbit-tests) |
| Why does the Solar Analog over-migrate? | [Kanagawa + rings note](studies/solar-analog.md) | [Paired 12-seed benchmark](studies/README.md#reproducing-the-solar-analog-kanagawa-comparison) |
| What do the native solver controls show? | [Native benchmarks](https://accreto.tre.systems/benchmarks) | [Migration & native tests](studies/README.md#native-benchmarks) |

## Run locally

Install Rust via rustup, wasm-pack and Node.js 22+. Run `npm run dev` and open [localhost](http://127.0.0.1:8787/) in a WebGPU browser. See [Contributing](CONTRIBUTING.md) for checks and deployment.

The [simulation](src/physics.rs) draws solids and gas from the [radial disk](src/disk.rs). The [renderer](src/renderer.rs) draws the result with [WGSL shaders](src/shaders). The [browser interface](static/app.js) and articles use plain JavaScript, HTML and CSS.

## Privacy

**Controls → System → Privacy** turns off anonymous feature counts in this browser. The site respects Do Not Track and Global Privacy Control and skips counts when storage is unavailable. On the production site a launch counts eight seconds after the first frame. The [worker](worker.js) records fixed action names for launches, disk draws, preset changes, applied settings, comparisons and follows. These counts contain no identifiers, seeds or parameter values.

[Security](SECURITY.md) · [Release notes](CHANGELOG.md) · [MIT licence](LICENSE) · Total Reality Engineering
