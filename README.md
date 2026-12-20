# Accreto

[![CI](https://github.com/tre-systems/accreto/actions/workflows/ci.yml/badge.svg)](https://github.com/tre-systems/accreto/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

[Open Accreto](https://accreto.tre.systems/) to watch planets grow from a disk of gas and solids. Change the disk, replay the same starting conditions and follow individual planets through encounters. The simulation runs in your browser using Rust, WebAssembly and WebGPU.

![Accreto showing planets forming in a disk](screenshot.png)

## Install and use offline

On iPad or iPhone, open Accreto in Safari, tap **Share** and choose **Add to Home Screen**. Enable **Open as Web App** and tap **Add**. Other browsers offer installation through their menus where supported.

Open the installed app once while connected. Check **Controls → App settings** for offline readiness and the optional **Keep screen awake during playback** switch. The simulator, reference systems and guides work offline while the browser retains the files. Large research downloads need a connection. WebGPU is required for the simulation.

## Which disk grows a giant first?

Compare [half solar metallicity](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&physics=2&z=0.50) with [1.5 times solar](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&physics=2&z=1.50). Both start with seed 20260101.

1. Pause the first run near 5 Myr. In **Compare**, pin the system, choose 1.5× solar and select **Run to age**.
2. Compare the planet masses. Select a planet and open **Formation history** to see when it first captured gas.
3. Use **Repeat original** to check the replay. Try another seed to see whether the pattern holds.

**Share Seed** saves the starting conditions and physics version in a link. It opens the share sheet on supported touch devices or copies the link. Paste either a bare seed or a full copied link into the **Seed** box (or **Setup**, key **P**) to replay from `t = 0`. Manual encounters and comparisons stay in the current tab.

New systems and all five studies use **V2**. The [original studies and downloads](https://accreto.tre.systems/archive/2026-12-15/census) remain available. Seed links without a version open with the **V1** browser rules. To see how the [pebble isolation check](https://accreto.tre.systems/physics#versions) affects later encounters, compare the same disk at 5 Myr in [V1](https://accreto.tre.systems/?scenario=solar-analog&seed=20260103&physics=1&age=5) and [V2](https://accreto.tre.systems/?scenario=solar-analog&seed=20260103&physics=2&age=5). Open the controls to see the impact count. Under **Nebula & Star → Physics**, you can switch versions and apply the change to the same seed.

## Explore a system

| Control | What to look for |
| --- | --- |
| **P** · Setup | Configure preset, seed/URL, optional auto-pause age, disk mass, surface-density slope *p*, metallicity (gas:dust), viscosity *α*, lifetime and formation model with a live `t = 0` disk summary before pressing **Run** (with an optional *Open setup paused on page load* switch). |
| **D** · Discover | Draw a disk or find the planet that migrated farthest. Ten presets cover single stars, binaries and a triple. |
| **X** · Analysis | Compare masses, eccentricities and remaining solids. The lineup smooths and separates crowded planets. Analysis shows their measured orbits. |
| Select a planet · **Esc** to release | Inspect growth, impacts and composition. Follow mode limits playback to keep the orbit readable. Releasing restores the system speed. |
| Speed slider | Set a target from 0.00001× to 100×. Above 1×, open the clock to see the measured rate. Fast playback runs more steps while keeping the same accuracy settings. |
| **Flow** | Slide the dashed ring across the disk to read pebble transport. Cyan moves inward, orange moves outward and gold rings mark traps. |
| **Orrery** | Hold formation and explore orbits under gravity with live mass, semi-major axis, inclination, period, speed, eccentricity and apsides. Pick a body, choose **Follow one orbit**, or toggle **Axes** (**Z**) for right-handed astronomical X–Y (disk plane) / Z (polar) axes. |
| **Planet history** | Choose a surviving seed. Play its growth, scrub by sample or jump to a milestone. The gold trace shows log mass. Compare the orbit in cyan with the dashed snow line. |
| **Replays** | Filter close passes and impacts. Jump to the closest sample or contact. The encounter clock counts orbital time. Motion after impact is illustrative. |
| **Export CSV / Lab** | Download surviving planet elements and composition as CSV, or export a single-star system as a Z-up barycentric `accreto-lab/v1` JSON checkpoint for [Accreto Lab](https://accreto-lab.tre.systems/). |
| Epoch clock | Compare system age with elapsed orbital years. Accreto accelerates growth relative to orbits, so a run spanning millions of years cannot establish long-term stability. |
| **B** then **4** | Compare scattered light and a 1.3 mm dust illustration edge-on. Visible grains are tracers. Impacts use physical radii even when planets look larger. |
| **V** | Compare the lineup with the Solar System. |

Try the [Solar Analog at 5 Myr](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&physics=2&age=5.00). In **Planet history**, choose an impact in the milestone list and select **Replay this impact**. **Esc** returns you to the same simulation and playback settings. Recordings stay in this run and clear on reset.

The [physics guide](https://accreto.tre.systems/physics) explains the model and its limits. The green band is a main-sequence reference. It cannot tell you whether a young planet has liquid water.

## Research

| Question | Study | Reproduce |
| --- | --- | --- |
| Can Accreto form a Solar System? | [Planet census](https://accreto.tre.systems/census) | <a name="reproducing-the-planet-census"></a>[504 systems](studies/README.md#reproducing-the-planet-census) |
| Where do compact planets and distant giants go? | [Formation](https://accreto.tre.systems/growth) | <a name="reproducing-the-formation-experiments"></a>[Growth histories](studies/README.md#reproducing-the-formation-experiments) |
| Which planets would a survey detect? | [Observability](https://accreto.tre.systems/frontiers) | <a name="reproducing-the-population-study"></a>[Selection effects](studies/README.md#reproducing-the-population-study) |
| How much material stays in the outer disk? | [Migration and dust](https://accreto.tre.systems/balance) | <a name="reproducing-the-migration-and-dust-study"></a>[Paired disks](studies/README.md#reproducing-the-migration-and-dust-study) |
| What survives after the gas clears? | [Orbital stability](https://accreto.tre.systems/stability) | <a name="reproducing-the-independent-orbit-tests"></a>[Independent integrations](studies/README.md#reproducing-the-independent-orbit-tests) |
| What survives a migrating giant? | [Fogg–Nelson comparison](https://accreto.tre.systems/physics#fogg-nelson) | <a name="reproducing-the-migration-experiments"></a>[Migration experiments](studies/README.md#reproducing-the-migration-experiments) |
| Why does the Solar Analog over-migrate? | [Kanagawa + rings note](studies/solar-analog.md) | [Paired 12-seed benchmark](studies/README.md#reproducing-the-solar-analog-kanagawa-comparison) |

## Run locally

Install Rust via rustup, wasm-pack and Node.js 22+. Run `npm run dev` and open [localhost](http://127.0.0.1:8787/) in a WebGPU browser. See [Contributing](CONTRIBUTING.md) for checks and deployment.

The [simulation](src/physics.rs) draws solids and gas from the [radial disk](src/disk.rs). The [renderer](src/renderer.rs) draws the result with [WGSL shaders](src/shaders). The [browser interface](static/app.js) and articles use plain JavaScript, HTML and CSS.

## Privacy

**Controls → Privacy** turns off anonymous feature counts in this browser. The site respects Do Not Track and Global Privacy Control and skips counts when storage is unavailable. On the production site a launch counts eight seconds after the first frame. The [worker](worker.js) records fixed action names for launches, disk draws, preset changes, applied settings, comparisons and follows. These counts contain no identifiers, seeds or parameter values.

[Security](SECURITY.md) · [Release notes](CHANGELOG.md) · [MIT licence](LICENSE) · Total Reality Engineering
