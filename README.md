# Accreto

**Controls → Privacy** lets you turn off anonymous feature counts for this browser. When privacy signals or storage block counts, the panel explains why instead of offering a switch.
On the production site, a launch counts eight seconds after the first successful frame.
Disk draws, preset changes, applied settings, comparisons and planet follows count separately.
The same-origin endpoint accepts only fixed action names for the private Antenna dashboard,
not identifiers, seeds or settings. Counts default on unless opted out or blocked by browser
privacy preferences. Run `node --test scripts/usage.test.mjs` to check the endpoint.

[![CI](https://github.com/tre-systems/accreto/actions/workflows/ci.yml/badge.svg)](https://github.com/tre-systems/accreto/actions/workflows/ci.yml)
[![License: MIT](https://img.shields.io/badge/License-MIT-blue.svg)](LICENSE)

**Real-time 3D solar system formation simulation in Rust, WebAssembly, and WebGPU.**

Live at **[accreto.tre.systems](https://accreto.tre.systems/)** · Companion science essay at **[accreto.tre.systems/physics](https://accreto.tre.systems/physics)**

![Accreto protoplanetary disk and planetary formation](screenshot.png)

## What Accreto Simulates

Accreto explores how the supply of solids, the lifetime of a gas disk and encounters between young planets can shape a planetary system. Ten presets cover seven single-star disks, a close binary, a wide binary and a hierarchical triple.

### Try an experiment

Compare [half solar metallicity](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&z=0.50) with [1.5 times solar metallicity](https://accreto.tre.systems/?scenario=solar-analog&seed=20260101&z=1.50). Both use the same seed. Which disk builds a core large enough to capture gas first?

- Press **D** or open **Discover** in the controls. Follow the largest planet, the one with the largest orbital shift or the highest volatile fraction. **Draw a new disk** starts a single-star system from the [Discovery population](https://accreto.tre.systems/physics#calibration). **Share Seed** preserves the draw.
- In **Compare**, pin the current system. Choose a metallicity and select **Run to age** to compare two systems at the pinned age within one orbital step. **Repeat original** checks reproducibility. The pin lives in this tab until you clear it or reload. Manual encounters are excluded from replays.
- Press **X** or select **Analysis** on the mass plot or in the controls. Compare planetary mass, eccentricity and remaining small solids on a shared distance scale. Select a point for its orbital range, or enable **All orbital ranges**. **Follow** opens the selected body in the orrery. **Esc** returns without changing the selection.
- Select the epoch clock for the current stage, remaining gas, snow line and elapsed orbital time. Once gas torques end, it also shows orbital time and impacts since the cutoff.
- The logarithmic speed slider runs from 0.00001× to 10×. In follow mode its upper limit adapts to the selected orbit to keep short periods readable. Releasing the planet restores the system speed.
- Select a planet in the bottom lineup, scene or mass plot to follow it. The lineup smooths each semi-major axis and eases crowded planets apart. The inspector gives the current orbital elements, composition, growth history and display scale. Press Esc to release it.
- Open **Nebula & Star** to edit initial conditions. **Apply (Same Seed)** rebuilds the system. **Cancel** discards pending changes. Shared links describe the applied starting conditions. They omit later flybys and other interventions.
- Press **B** in a young disk to compare scattered starlight with a 1.3 mm thermal dust illustration. Press **4** to see the thickness of each layer edge-on.
- Toggle the Solar System reference with **V** or export a 1600 × 540 portrait from the lineup.

### How to read the model

- **Orbits and growth use two clocks.** Each 0.026 years of orbital motion spans 1,850 years of system age until the gas supply falls to 0.3%. After that, it spans 462.5 years. The browser caps work at 240 steps per frame and checks elapsed time every eight steps. Both clocks slow together under load.
- **Single-star gravity uses a fourth-order forward integrator.** Gas acts at the midpoint and growth updates at disk boundaries. Multiple stars and stellar flybys use velocity Verlet. The [accuracy tests](https://accreto.tre.systems/physics#s02) measure phase, precession, energy and angular momentum. A compressed history cannot establish long-term orbital stability.
- **Contact uses estimated physical radii at every display scale.** The engine shortens steps near stars and approaching bodies and tests for contact along each drift. With more than 24 bodies, ordinary seeds below 0.012 Earth masses interact with larger bodies but skip mutual gravity and collisions with one another.
- **Solids come from a 128-bin radial disk.** Up to 141 sub-lunar seeds draw mass from nearby bins. Pebble capture, gas accretion, gap formation, migration, impacts and atmospheric escape use simplified prescriptions. The tens of thousands of visible GPU dust tracers carry no additional mass.
- **The green band is a main-sequence reference.** A young planet in this band can still be hot. The temperature estimate includes disk and growth heating. **Light & heat** lets you try a hypothetical surface with adjustable albedo and a single atmospheric layer. It omits weather, oceans and internal heat.
- **The pictures use illustrative scales.** Adaptive mode enlarges planets. True Scale uses physical radii in the system view. Close-ups can magnify bodies. Moons follow circular Kepler periods and simplified tidal drift between Roche and Hill boundaries. In 3D, moon distances are compressed and phase advances at 1/1,000 of the orbital clock rate.
- **Watch a core grow.** The [envelope cooling model](https://accreto.tre.systems/physics#s05) follows gas capture after solid growth stops. Runaway starts when gas and core masses match, provided the disk still supplies gas.
- **Follow a seed.** Select a planet and open **Formation history** to scrub through mass, orbit, the snow line and composition. Milestones track direct disk gas capture, envelope crossover, the gas giant threshold and the last 32 direct encounters. The water estimate follows ice and vapour through transport, accretion and losses. Choose an impact to replay its approach geometry in the plot. The scene stays at the current age.
- **Check a possible resonance.** At **Now**, the inspector screens nearby 2:1, 3:2 and 4:3 pairs for oscillating resonant angles over 48–96 outer orbits. These candidates are tentative. The compact spacing rule and Grand Tack torque diagnostic are separate.
- **Check the model.** Open the epoch indicator for the mass budget and changes in mechanical energy and angular momentum. The [planet census](https://accreto.tre.systems/census) compares Discovery with the Solar System and exoplanet surveys. The [reference experiments](https://accreto.tre.systems/physics#benchmark) explore sensitivity to the initial conditions and timestep.

## Architecture

| Layer | Technology | Responsibility |
| --- | --- | --- |
| Astrophysics & 1D Disk | Rust (`src/disk.rs`, `src/physics.rs`, `src/physics/forward.rs`, `src/units.rs`) | `f64` force-gradient and Verlet integration, 128-bin `DiskGrid`, accretion, migration, collisions, XUV |
| Diagnostics | Rust (`src/history.rs`, `src/resonance.rs`, `src/diagnostics.rs`) | Sampled planet histories, resonant angles and mass accounting |
| Experiments | Rust (`src/population.rs`, `src/environment.rs`, `src/satellites.rs`) | Discovery populations, radiative balance and model moons |
| GPU Compute & HDR Render | `wgpu` 29 + WGSL (`src/renderer.rs`, `src/postprocess.rs`, `src/shaders/*.wgsl`) | 20k–100k (60k default) tracers, half-res volumetric disk, raycast worlds, Karis bloom, AgX Punchy |
| Minimalist HUD & Docs | Vanilla ES modules + HTML/CSS (`static/`) | Pointer-reveal `⚙` glass drawer, bottom lineup + poster, Mass Plot, `/physics` illustrated article |
| Hosting | Cloudflare Workers Static Assets (`wrangler.jsonc`) | Edge-cached hashed bundles with modulepreload + clean `/physics` routing on `accreto.tre.systems` |

## Development

Prerequisites: Rust (`rustup target add wasm32-unknown-unknown`), `wasm-pack`, Node.js 22+.

```bash
# Run physics, statistics, camera, renderer and WGSL regression tests
npm test

# Check all ten presets and 180 independent Discovery draws at 45 Myr
cargo run --release --example population_benchmark -- --audit
# Use the reference disk distribution and dynamics for the physics guide's audit
cargo run --release --example population_benchmark -- --audit --control
# Export one CSV row per Discovery draw with projected counts per 100 stars
cargo run --release --example population_benchmark -- --audit --per-star > discovery.csv

# Run 42 preset and 60 population simulations plus speed and deep-time checks
cargo run --release --example population_benchmark

# Repeat the same systems with lighter disks and compare three timestep resolutions
cargo run --release --example population_benchmark -- --sensitivity
cargo run --release --example convergence
# Compare disk and orbit refinement separately on matched seeds
cargo run --release --example convergence -- --ensemble
# Compare default and quarter steps for 24 additional compact systems
cargo run --release --example convergence -- --compact
# Test sensitivity to the stellar mass mix of the California Legacy Survey
cargo run --release --example population_benchmark -- --host-mix

# Fit five disk multipliers on 120 seeds and test the best on 180 independent seeds
cargo run --release --example population_benchmark -- --calibrate

# Type-check wasm32 target, run strict Clippy, and run JS syntax + static hygiene checks
npm run check && npm run lint && npm run lint:js

# Build release WASM + content-hashed dist/ bundle
npm run build

# Serve dist/ locally on http://127.0.0.1:8787
npm run serve

# In a second terminal with Firefox and WebGPU available
uv run scripts/qa-firefox.py
```

The [independent sample](https://accreto.tre.systems/physics#audit) tests a fixed disk prior. Projected counts include stars without giants. The sample has more giants at 2–8 AU and fewer at 8–32 AU than the California Legacy Survey. The [timestep checks](https://accreto.tre.systems/physics#convergence) report both signed and absolute differences between matching seeds. The browser check exercises a same-seed replay, narrow and landscape layouts, keyboard navigation, composition history, thermal balance, a rogue encounter, recovery from simulated device loss and article links. It accepts a site URL as its optional argument.

### Reproducing the planet census

The [study](https://accreto.tre.systems/census) uses the release WebAssembly in Node workers. Each job uses the same configuration loader and physical steps as the browser. A link such as [seed 183000031 at 5.55 Myr](https://accreto.tre.systems/?scenario=discovery&seed=183000031&age=5.55&view=analysis) runs at 10× and pauses at the first step reaching the specified age. Add `d` and `mig` for the exact disk and migration overrides of a control or trial. Share Seed copies initial conditions and omits the automatic pause.

Run from the repository root with Python 3.11+ and Node 22+. The complete study is CPU intensive. The last argument of the runner limits parallel workers.

```bash
npm run build:wasm
uv run python scripts/census_report.py --plan > target/census.json
node scripts/census.mjs target/census.json 8 > target/census.ndjson
uv run python scripts/census_report.py target/census.ndjson
cmp census.csv static/data/census.csv
cmp census-bodies.csv static/data/census-bodies.csv
```

Join the two tables on `row`. Each system record represents one run at one age and contains a browser link in `replay`. The pilot retains bodies from 0.12 Earth masses for the giant tests. The other phases include every bound chart body from 0.015 Earth masses. The `hz_size`, `hz_full`, `earth`, `dry` and `separated` columns are counts. Test for a positive count to measure host frequency. The `hot` and `jupiter` columns are projected host probabilities. The `cls2` and `cls8` values are expected projected planet counts. The study defines the other selection rules. The SHA-256 values cover the numeric measurements listed in the study, packed as little-endian doubles in chart order.

To verify a sample in Firefox, serve a temporary directory with the test page, CSV and release files. Open `http://127.0.0.1:8794/` in Firefox with WebGPU enabled.

```bash
mkdir -p target/replay/pkg
cp scripts/census-firefox.html target/replay/index.html
cp pkg/accreto.js pkg/accreto_bg.wasm target/replay/pkg/
cp static/data/census.csv static/data/growth.csv static/data/frontiers.csv static/data/balance.csv target/replay/
node scripts/serve-static.mjs --dir target/replay --port 8794
```

`uv run python scripts/catalogue.py` queries the NASA Exoplanet Archive and the California Legacy Survey stellar table and refreshes the six example systems. The live archive evolves. The study uses the 15 December 2026 snapshot. The Solar System reference combines JPL masses in 10²⁴ kg with the J2000 elements in Table 1, using the Earth–Moon barycentre for Earth.

### Reproducing the formation experiments

The [formation study](https://accreto.tre.systems/growth) compares 796 runs on 392 Discovery seeds, with 1,968 snapshots and 21,649 body records. The job list groups all requested ages of each run. Replaying every job takes substantial CPU time, especially for systems with very short inner periods. Adjust the worker count to suit the machine. The reference build uses Rust 1.96.0, wasm-pack 0.15.0 and Node 26.7.0.

```bash
npm run build:wasm
uv run python scripts/growth_report.py --plan > target/growth.json
node scripts/census.mjs target/growth.json 8 > target/growth.ndjson
uv run python scripts/growth_report.py target/growth.ndjson
cmp growth.csv static/data/growth.csv
cmp growth-bodies.csv static/data/growth-bodies.csv
cmp growth-tracks.json static/data/growth-tracks.json
```

The browser accepts the same `model` parameter as the `profile` column. In Nebula & Star choose Model to run the experiment on a different disk. Standard is the default. The `annulus`, `rocky`, `concentrated` and `icy` profiles change embryo placement or mass. The `ring` and `icy-ring` profiles prescribe a pressure feature. The `reduced`, `linear` and `free` profiles test Type I migration. The `coupled` profile combines the ring with unbraked linear migration. For example, compare [Standard](https://accreto.tre.systems/?scenario=discovery&seed=189000001&age=5.55&view=analysis) and [Pressure ring](https://accreto.tre.systems/?scenario=discovery&seed=189000001&age=5.55&view=analysis&model=ring). To verify the four study replays, open `http://127.0.0.1:8794/?growth` in Firefox using the census setup above.

Join the CSVs on `row`. Identify a run by `phase`, `profile`, `level` and `seed`. Follow `id` within that run. Level 0 uses browser steps. The nine level 1 runs halve the formation step and target orbital interval and omit the replay URL. Each fingerprint uses the same fields and chart order as the census. All phases include bound chart bodies from 0.015 Earth masses.

| Phase | Selection |
| --- | --- |
| `pilot`, `drift` | First 24 census seeds for embryo tests, FGK draws from the first 18 for migration. Four compact systems continue to 22.2 Myr. |
| `dust`, `cores`, `extent` | Disjoint sets of 16 pilot FGK disks, 20 disks with an outer body of at least 10 Earth masses in Standard, and 300 remaining FGK disks. Select `ring` across all three for the paired comparison. All 20 ring systems with early distant giants continue to 22.2 Myr. |
| `check` | Same 48 fresh FGK disks per profile. Seed 189000001 continues to 22.2 Myr with the ring. |
| `long`, `wide` | First 18 census seeds and all five distant-giant hosts in Standard, each through 55.5 Myr. |
| `fine` | Four compact pilot systems to 5.55 Myr and five Standard distant-giant hosts to 22.2 Myr at half steps. |

The `age` target and `actual` disk clock are in Myr. The orbital clock `years` and time since the gas torque cutoff `post` are in years. A blank `post` means the gas fraction has yet to fall to 0.003. The `hits` count starts at that cutoff. The `short`, `tiny`, `close` and `small` columns count planets under 50 days, respectively all chart sizes, below one Earth radius, 1–4.5 Earth radii, and 1–2 Earth radii with periods of at least five days. The `wide` count uses true masses of 30–6,000 Earth masses at 8–32 AU. The `max_outer` mass is in Earth masses. Use `cls2` and `cls8` for projected counts per star and `hot` for a projected host probability. The `min_hill` and `overlap` columns give the closest spacing in mutual Hill radii and the number of adjacent pairs with overlapping orbital ranges among planets of at least 0.12 Earth masses.

### Reproducing the population study

The [population study](https://accreto.tre.systems/frontiers) uses the release build above. [Disk transport](studies/disk.md) explains `structured`. [Local torques](studies/migration.md) describes `gradient`, `trapped`, `receding` and `balanced`. [Interiors and escape](studies/evolution.md) covers `evolution`. In Analysis, expand **Planet record** to explore the selected body and compare its system with the reference periods. Press **B** in the orrery to inspect the 1.3 mm dust proxy.

```bash
uv run python scripts/frontiers.py --plan > target/frontiers.json
node scripts/census.mjs target/frontiers.json 8 > target/frontiers.ndjson
uv run python scripts/frontiers.py target/frontiers.ndjson
node scripts/survey.mjs .
for file in frontiers.csv frontiers-bodies.csv frontiers-inventory.csv frontiers-signals.csv frontiers-survey.json
do
  cmp "$file" "static/data/$file"
done
```

The plan uses the published early wide-giant hosts for follow-up. The report independently checks the selection against the new screen. These are over 5,000 systems and can take a long time. Open `http://127.0.0.1:8794/?frontiers` with the Firefox setup above to compare seven rendered or Analysis replays against the published fingerprints.

- `screen` covers 5,004 consecutive Discovery seeds at 1.85 Myr. The last 120 also supply `holdout` at 5.55 Myr. Standard and Structured share all 120 stars, Trapped uses the 80 FGK draws.
- `survival` follows every early Standard host of a 30–6,000 Earth mass body at 8–32 AU to 5.55 and 22.2 Myr. Use the Standard holdout row at 5.55 Myr where samples overlap. The independent `rings` follow-up selects every Structured host with a distant giant in the 5.55 Myr holdout and runs to 22.2 Myr. The two selection ages give different conditional samples.
- `migration`, `moderate`, `outer` and `compare` reuse the formation study’s drift, core and check panels. Keep these development runs separate from the holdout.
- Join CSVs by `row`, then `id` for planets. Inventory covers the comparison and holdout panels. Signals cover counted planets in the holdout. The small survey JSON contains expected planet counts per radius bin, before division by stars. Empty signal cells mark invalid geometry. The survey shares its selection function with Analysis.

### Reproducing the migration and dust study

The [migration and dust study](https://accreto.tre.systems/balance) has 990 runs and 1,966 checkpoints. The release build supplies both the WebAssembly runner and the browser. Start at the repository root after `npm run build:wasm`. The calculations use several cores and can take substantial time.

```bash
mkdir -p target
uv run python -B scripts/balance.py --plan > target/balance.json
node scripts/census.mjs target/balance.json 8 > target/balance.ndjson
uv run python -B scripts/balance.py target/balance.ndjson
cmp balance.csv static/data/balance.csv
cmp balance-bodies.csv static/data/balance-bodies.csv
cmp balance-chart.json static/data/balance-chart.json
cargo test --release late_gravity_tracks -- --nocapture
```

Join the tables on `row`. Match ID within a given phase, profile and seed. Pebble masses integrate partial grid cells in each radial band. The first 16 FGK early distant-giant hosts from the population screen form `outer`. The first 16 FGK stars of its holdout supply `pilot`. The `validation` phase uses 120 new FGK seeds chosen by index. A `slow-` prefix denotes the 0.3 migration test, which reuses the same stars. The `normal` and `fine` phases compare 26 orbital years after the seven reference cutoffs. Use `?balance` in the Firefox census setup for six exact replay checks. The browser accepts `fine=1` independently of the `model` parameter.

```bash
node scripts/balance-orbits.mjs precision > target/balance-fine.json
node scripts/balance-orbits.mjs disks > target/balance-disks.json
node scripts/balance-orbits.mjs followup > target/balance-followup.json
uv run scripts/balance-gravity.py precision target/balance-fine.json
uv run scripts/balance-gravity.py disks target/balance-disks.json
uv run scripts/balance-gravity.py followup target/balance-followup.json
uv run scripts/balance-mergers.py target/balance-followup.json
```

`precision` verifies exact cutoff states and compares with the independent orbit controls below. `disks` takes the first three seeds in each pilot group. `followup` pairs every moderate-model distant-giant host at 5.55 Myr in validation with Standard. For the orbit integrations alone, replace `target/` with `static/data/` to use the published inputs. Each gravity command writes a CSV in the working directory. An empty steps field indicates adaptive IAS15. Integrations with fewer than two planets above the mass cut are omitted. The separate perfect-merger test tracks the four original moderate-model giants. Compare detection times and outcomes across solvers, especially near close encounters.

### Reproducing the independent orbit tests

The [stability study](https://accreto.tre.systems/stability) transfers browser states to REBOUND 4.6.0. The verification pass compares each gas cutoff against a direct replay and checks the shorter browser controls. The three integrations read the frozen states in `static/data` by default. Supply another state file as the second argument to use different exports. Long runs can take substantial CPU time. Compare event outcomes and conservation errors across solvers. Chaotic encounter times can depend on numerical precision and platform.

```bash
node scripts/stability.mjs --verify > target/stability.ndjson
uv run scripts/stability.py export target/stability.ndjson
cmp stability-states.json static/data/stability-states.json
uv run scripts/stability.py controls
uv run scripts/stability.py long
uv run scripts/stability.py adaptive
```

The additional four-model experiment follows the same seed used in the population study. It exports cutoff states without the short controls and integrates bodies of 0.12 Earth masses and above for up to 10,000 years. Run `uv run scripts/stability.py matched` to use the frozen states directly.

```bash
node scripts/stability.mjs --matched > target/matched.ndjson
uv run scripts/stability.py matched target/matched.ndjson
cmp stability-matched.json static/data/stability-matched.json
node scripts/stability.mjs --matched --verify
```

### Reproducing the migration experiments

The [orbital analysis guide](https://accreto.tre.systems/physics#analysis) explains what the plots count. The native [Fogg–Nelson comparison](https://accreto.tre.systems/physics#fogg-nelson) prescribes one or two giant orbits through a synthetic disk drawn from [Scenario I](https://arxiv.org/pdf/0707.2674#page=5). It uses Accreto’s gravity, impacts and gas forces on the solids. The experiment compresses orbital time, holds the gas profile fixed apart from gaps and omits fresh accretion from the grid. It cannot reproduce the paper's orbital history.

The [giant survival experiment](https://accreto.tre.systems/physics#post-migration) compares six Hot Jupiter seeds to 40 Myr with the browser physics. It halves the orbital step either from seeding or from an identical copy of the state at gas cutoff. It also checks quarter steps at 10 Myr. The `--early` run halves just the disk interval for the original six and tests orbital refinement on twelve additional disks. The CSV lists giant IDs, semi-major axes and eccentricities in the same order, separated by vertical bars. IDs follow surviving bodies through mergers.

The contact experiment uses physical-contact velocity Verlet through 100 Myr of system age. Three controls enlarge contact radii, keep the formation clock ratio or halve orbital steps through 40 Myr. The CSV reports integrated orbital years separately.

The [paired audit](https://accreto.tre.systems/physics#migration-audit), migration trials and prescribed sweeps use reference dynamics with a fixed clock ratio, softened gravity, synthetic stirring and enlarged contact radii unless specified. The audit varies migration across 1,002 disks for 3,000 disk ticks (5.55 Myr). The migration trials follow six Hot Jupiter seeds per condition to 40 Myr. The optional `--control` flag adds tangential relaxation to the extra damping inside the cavity. To reproduce the survey and convergence tables, append `--control` to those examples’ arguments to select this reference model. The browser uses radial damping for that extra term.

Run from the repository root. The full sweep is compute intensive. For a quick check use `cargo run --release --example migration_audit -- 3 3000` or `cargo run --release --example fogg_nelson -- 114 64 48 1`.

```bash
cargo build --release --examples
out=$(mktemp -d)
bin=target/release/examples
"$bin/giant_survival" > "$out/survival.csv"
"$bin/giant_survival" --early > "$out/early.csv"
{
  head -n 1 "$out/survival.csv"
  awk 'FNR > 1' "$out/survival.csv" "$out/early.csv" | LC_ALL=C sort -t, -k1,1n -k2,2 -k4,4n
} > static/data/giant-survival.csv
"$bin/post_migration" > "$out/post-migration.csv"
{ head -n 1 "$out/post-migration.csv"; tail -n +2 "$out/post-migration.csv" | LC_ALL=C sort -t, -k2,2n -k3,3 -k4,4n; } > static/data/post-migration.csv
"$bin/migration_audit" > "$out/updated.csv"
"$bin/migration_audit" --control > "$out/screen.csv"
"$bin/migration_trials" > "$out/radial.csv"
"$bin/migration_trials" --control > "$out/trials.csv"
# Orbital years, number of planetesimals, steps per orbit, paired seeds
"$bin/fogg_nelson" 114 64 48 6 > "$out/run.csv"
"$bin/fogg_nelson" 114 64 96 6 > "$out/refined.csv"
"$bin/fogg_nelson" 1140 64 48 6 > "$out/extended.csv"
"$bin/fogg_nelson" 114 4087 48 1 --control > "$out/resolved.csv"
uv run scripts/migration-report.py "$out"
```

The report checks the matched inputs and mass partitions, prints the group statistics and writes sorted CSVs to `static/data/`. Each population row pairs a seed and torque multiplier with its control. Outcomes count planets. The article counts systems with at least one qualifying planet. Floating point differences between platforms can change individual encounter histories.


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
