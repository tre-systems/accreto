# Reproduce the research

Run commands from the repository root with [the development tools](../CONTRIBUTING.md), uv and Python 3.11+. The population studies use the browser’s release WebAssembly in Node workers. Native benchmarks and independent integrations answer different questions.

[Planet census](#reproducing-the-planet-census) · [Formation](#reproducing-the-formation-experiments) · [Surveys](#reproducing-the-population-study) · [Migration and dust](#reproducing-the-migration-and-dust-study) · [Orbit tests](#reproducing-the-independent-orbit-tests) · [Native benchmarks](#native-benchmarks) · [Migration](#reproducing-the-migration-experiments)

## Check seeded replays

After `npm run build`, run `node scripts/check-replays.mjs native` and `node scripts/check-replays.mjs wasm`. CI checks the same [reference cases](../scripts/check-replays.mjs) on macOS, Linux and the release WebAssembly build. The checks compare planet and impact counts plus a fingerprint of both clocks, gas and pebble densities, stellar and live body trajectories, core and envelope masses and impact records. The fingerprint uses exact binary values, including bodies below the chart threshold. It excludes camera motion and GPU dust.

The formation solver uses the pinned Rust `libm` functions for transcendental operations. The five studies, physics guide and census runner use V2. Replay links specify `physics=2`. Seed links without a version open with V1. For a separate V1 experiment set `"physics": "1"` on each job. The publication reports require V2 inputs.

V1 represents the browser model with the component-sum isolation test. It cannot recreate every historical build or platform-specific native trajectory. V2 checks the amount of solids delivered against the mass still needed for isolation. Exact agreement on the reference cases tests reproducibility. It does not measure physical accuracy or convergence, and different inputs, step settings or manual encounters can change later outcomes.

## Run one population study

The block runs the census. For another study, replace its first line with the shell settings from the table. Reduce the worker count from eight on smaller machines. The surveys alone cover over 5,000 stars. For a quick check, use the [Firefox replays](#check-a-replay-in-firefox) instead.

| Study | Shell settings | Additional outputs |
| --- | --- | --- |
| [Census](https://accreto.tre.systems/census) | `study=census report=census_report` | |
| [Formation](https://accreto.tre.systems/growth) | `study=growth report=growth_report` | `growth-tracks.json` |
| [Surveys](https://accreto.tre.systems/frontiers) | `study=frontiers report=frontiers` | `frontiers-inventory.csv`, `frontiers-signals.csv`, `frontiers-survey.json` |
| [Migration and dust](https://accreto.tre.systems/balance) | `study=balance report=balance` | `balance-chart.json` |

```bash
study=census report=census_report
npm run build:wasm
uv run python "scripts/$report.py" --plan > "target/$study.json"
node scripts/census.mjs "target/$study.json" 8 > "target/$study.ndjson"
uv run python "scripts/$report.py" "target/$study.ndjson"
if [ "$study" = frontiers ]; then node scripts/survey.mjs .; fi
cmp "$study.csv" "static/data/$study.csv"
cmp "$study-bodies.csv" "static/data/$study-bodies.csv"
```

Reports write to the working directory. Compare additional files with their namesakes in [static/data](../static/data). The formation reference uses Rust 1.96.0, wasm-pack 0.15.0 and Node 26.7.0.

### Read the tables

- Join system and body records on `row` for a single snapshot. Track a planet’s `id` only within the same run, matching phase, profile, level and seed.
- `age` and `actual` are target and reached system ages in Myr. `years` counts orbital years. `post` and `hits` count orbital years and impacts since the gas fraction fell to 0.003. A blank `post` means gas remains above the cutoff.
- Count rows with positive `hz_size`, `hz_full`, `earth`, `dry` or `separated` to count hosts. Summing a column counts planets. Projected host probabilities (`hot`, `jupiter`) differ from projected planet counts per star (`cls2`, `cls8`).
- `replay` opens the initial conditions and pauses at the first step reaching the target age. [Example at 5.55 Myr](https://accreto.tre.systems/?scenario=discovery&seed=183000031&age=5.55&view=analysis&physics=2). Use `model` for the profile, `d` and `mig` for disk and migration overrides, and `fine=1` for shorter post-gas steps. **Share Seed** omits the pause.

### Check a replay in Firefox

Build once with `npm run build:wasm`, then serve the replay page locally.

```bash
mkdir -p target/replay/pkg
cp scripts/census-firefox.html target/replay/index.html
cp static/playback.js static/orbit-worker.js target/replay/
cp pkg/accreto.js pkg/accreto_bg.wasm target/replay/pkg/
cp static/data/census.csv static/data/growth.csv static/data/frontiers.csv static/data/balance.csv target/replay/
node scripts/serve-static.mjs --dir target/replay --port 8794
```

Open [census](http://127.0.0.1:8794/), [formation](http://127.0.0.1:8794/?growth), [surveys](http://127.0.0.1:8794/?frontiers) or [migration and dust](http://127.0.0.1:8794/?balance) in Firefox with WebGPU. The page compares SHA-256 fingerprints of [numeric measurements](https://accreto.tre.systems/census#data) packed as little-endian doubles in chart order. Append `&worker` to a study link or use [the worker census](http://127.0.0.1:8794/?worker) to require background integration during the replay.

For a [100× playback benchmark](http://127.0.0.1:8794/?benchmark), keep the tab visible and use the same display and power settings across builds. Three fixed seeds run to matched ages in 3D and Analysis. The page measures orbital years per wall second relative to 1× (2.6 yr/s), frame rate and the 99th-percentile frame interval. It checks that both views produce identical fingerprints. The 960 × 540 canvas uses the app's playback controller and telemetry without the surrounding interface. Compare [main-thread playback](http://127.0.0.1:8794/?benchmark&local) on the same display. The counts distinguish worker results, local steps and draws waiting for physics.

## Reproducing the planet census

The pilot keeps bodies from 0.12 Earth masses for giant tests. The remaining phases include bound chart bodies from 0.015 Earth masses.

`uv run python scripts/catalogue.py` refreshes six examples from the NASA Exoplanet Archive and the California Legacy Survey stellar table. The [published sample](../static/data/exoplanet-reference.csv) uses the 15 December 2026 snapshot. The [Solar System reference](../static/data/solar-reference.csv) pairs JPL masses in 10²⁴ kg with J2000 elements from Table 1, using the Earth–Moon barycentre for Earth.

## Reproducing the formation experiments

Compare [Standard](https://accreto.tre.systems/?scenario=discovery&seed=189000001&age=5.55&view=analysis) and [Pressure ring](https://accreto.tre.systems/?scenario=discovery&seed=189000001&age=5.55&view=analysis&model=ring) on the same disk. Level 0 uses browser steps. Nine level 1 runs halve the formation and orbital intervals and have no replay URL.

| Phase | Selection |
| --- | --- |
| `pilot`, `drift` | First 24 census seeds for embryo tests, FGK draws from the first 18 for migration. Four compact systems continue to 22.2 Myr. |
| `dust`, `cores`, `extent` | Disjoint sets of 16 pilot FGK disks, 20 disks with an outer body of at least 10 Earth masses in Standard, and 300 remaining FGK disks. Select `ring` across all three for the paired comparison. All 20 ring systems with early distant giants continue to 22.2 Myr. |
| `check` | Same 48 fresh FGK disks per profile. Seed 189000001 continues to 22.2 Myr with the ring. |
| `long`, `wide` | First 18 census seeds and all five distant-giant hosts in Standard, each through 55.5 Myr. |
| `fine` | Four compact pilot systems to 5.55 Myr and five Standard distant-giant hosts to 22.2 Myr at half steps. |

For periods under 50 days, `short` counts all sizes, `tiny` counts radii below 1 Earth radius, `close` counts 1–4.5 and `small` counts 1–2 with periods of at least five days. `wide` counts planets of 30–6,000 Earth masses at 8–32 AU. `max_outer` is in Earth masses. `min_hill` and `overlap` measure closest mutual Hill spacing and overlapping adjacent orbit ranges above the 0.12 Earth-mass threshold.

## Reproducing the population study

See [disk transport](disk.md) for `structured`, [local torques](migration.md) for `gradient`, `trapped`, `receding` and `balanced`, and [interiors and escape](evolution.md) for `evolution`. The report checks the published follow-up sample against the screening run.

- `screen` covers 5,004 consecutive Discovery seeds at 1.85 Myr. The last 120 also supply `holdout` at 5.55 Myr. Standard and Structured share all 120 stars, Trapped uses the 80 FGK draws.
- `survival` follows every early Standard host of a 30–6,000 Earth mass body at 8–32 AU to 5.55 and 22.2 Myr. Use the Standard holdout row at 5.55 Myr where samples overlap. The independent `rings` follow-up selects every Structured host with a distant giant in the 5.55 Myr holdout and runs to 22.2 Myr. The two selection ages give different conditional samples.
- `migration`, `moderate`, `outer` and `compare` reuse the formation study’s drift, core and check panels. Keep these development runs separate from the holdout.
- Join CSVs by `row`, then `id` for planets. Inventory covers the comparison and holdout panels. Signals cover counted planets in the holdout. The small survey JSON contains expected planet counts per radius bin, before division by stars. Empty signal cells mark invalid geometry. The survey shares its selection function with Analysis.

## Reproducing the migration and dust study

Pebble masses integrate partial grid cells in each radial band. The first 16 FGK early distant-giant hosts from the population screen form `outer`. The first 16 FGK stars of its holdout supply `pilot`. The `validation` phase uses 120 new FGK seeds chosen by index. A `slow-` prefix denotes the 0.3 migration test, which reuses the same stars. The `normal` and `fine` phases compare 26 orbital years after the seven reference cutoffs.

After the population run, compare the gravity controls and merger outcomes.

```bash
cargo test --release late_gravity_tracks -- --nocapture
node scripts/balance-orbits.mjs precision > target/balance-fine.json
node scripts/balance-orbits.mjs disks > target/balance-disks.json
node scripts/balance-orbits.mjs followup > target/balance-followup.json
uv run scripts/balance-gravity.py precision target/balance-fine.json
uv run scripts/balance-gravity.py disks target/balance-disks.json
uv run scripts/balance-gravity.py followup target/balance-followup.json
uv run scripts/balance-mergers.py target/balance-followup.json
```

`precision` verifies exact cutoff states and compares with the independent orbit controls below. `disks` takes the first three seeds in each pilot group. `followup` pairs every moderate-model distant-giant host at 5.55 Myr in validation with Standard. For the orbit integrations alone, replace `target/` with `static/data/` to use the published inputs. Each gravity command writes a CSV in the working directory. An empty steps field indicates adaptive IAS15. Integrations with fewer than two planets above the mass cut are omitted. The separate perfect-merger test tracks the four original moderate-model giants. Compare detection times and outcomes across solvers, especially near close encounters.

## Reproducing the independent orbit tests

The [stability study](https://accreto.tre.systems/stability) transfers browser states to REBOUND 4.6.0. Use `--verify` to replay each gas cutoff and check the short browser controls. The integrations read frozen states from `static/data` unless you supply a state file as the second argument. Compare outcomes and conservation errors across solvers. Numerical precision can shift encounter times.

The [original edition](https://accreto.tre.systems/archive/2026-12-15/stability) has its own [frozen data](../static/archive/2026-12-15/data). For exact original orbits, use those Cartesian states. To regenerate them, run the [original verification instructions](https://github.com/tre-systems/accreto/blob/d41d6422083ba00282c027ca8dcd0a7b0e229f32/studies/README.md#reproducing-the-independent-orbit-tests) with the scripts and data from that source tree. The following commands use the current V2 solver.

```bash
npm run build:wasm
mkdir -p target
node scripts/stability.mjs --verify
node scripts/stability.mjs > target/stability.ndjson
uv run scripts/stability.py export target/stability.ndjson
cmp stability-states.json static/data/stability-states.json
uv run scripts/stability.py controls
uv run scripts/stability.py long
uv run scripts/stability.py adaptive
uv run scripts/stability.py tolerances
```

The tolerance test repeats three Standard cutoffs and all four matched cutoffs at IAS15 tolerances from 10⁻⁹ to 10⁻¹². Every run starts from the frozen state and stops at its first event or 10,000 years.

The four-model experiment follows one seed from the population study. It integrates bodies of at least 0.12 Earth masses for up to 10,000 years from gas cutoff. Run `uv run scripts/stability.py matched` to use the frozen states directly.

```bash
node scripts/stability.mjs --matched > target/matched.ndjson
uv run scripts/stability.py matched target/matched.ndjson
cmp stability-matched.json static/data/stability-matched.json
node scripts/stability.mjs --matched --verify
```

## Native benchmarks

The [population audit](https://accreto.tre.systems/physics#audit) includes stars without giants. The [convergence tests](https://accreto.tre.systems/physics#convergence) compare matched seeds. Commands with `--control` reproduce the reference dynamics in the guide. Omit that option to use the simulator settings.

```bash
cargo run --release --example population_benchmark -- --probe
# Check all ten presets and 180 independent Discovery draws at 45 Myr
cargo run --release --example population_benchmark -- --audit
# Use the reference disk distribution and dynamics for the physics guide's audit
cargo run --release --example population_benchmark -- --audit --control
# Export one CSV row per Discovery draw with projected counts per 100 stars
cargo run --release --example population_benchmark -- --audit --control --per-star > population-audit.csv
cmp population-audit.csv static/data/population-audit.csv

# Run 42 preset and 60 population simulations plus speed and deep-time checks
cargo run --release --example population_benchmark -- --control

# Repeat the same systems with lighter disks and compare three timestep resolutions
cargo run --release --example population_benchmark -- --sensitivity --control
cargo run --release --example convergence -- --control
# Compare disk and orbit refinement separately on matched seeds
cargo run --release --example convergence -- --ensemble --control
# Compare default and quarter steps for 24 additional compact systems
cargo run --release --example convergence -- --compact --control
# Test sensitivity to the stellar mass mix of the California Legacy Survey
cargo run --release --example population_benchmark -- --host-mix --control

# Fit five disk multipliers on 120 seeds and test the best on 180 independent seeds
cargo run --release --example population_benchmark -- --calibrate --control
```

## Reproducing the migration experiments

The [analysis guide](https://accreto.tre.systems/physics#analysis) explains how to read the plots.

- The [Fogg–Nelson test](https://accreto.tre.systems/physics#fogg-nelson) prescribes one or two giant orbits through a synthetic disk based on [Scenario I](https://arxiv.org/pdf/0707.2674#page=5). Solids experience gravity, impacts and gas forces. Compressed orbital time, a fixed gas profile outside gaps and no new grid accretion limit the comparison.
- The [giant survival test](https://accreto.tre.systems/physics#post-migration) follows six Hot Jupiter seeds to 40 Myr. It halves orbital steps from seeding or from a shared gas cutoff state and checks quarter steps at 10 Myr. `--early` halves only the disk interval for those six and refines orbital steps on twelve more disks. The CSV pairs giant IDs with axes and eccentricities by position in each pipe-separated list. IDs follow survivors through mergers.
- The contact test runs velocity Verlet with physical radii to 100 Myr. Three controls run to 40 Myr with enlarged radii, the formation clock ratio or half orbital steps. The CSV reports integrated orbital years separately.
- The [paired audit](https://accreto.tre.systems/physics#migration-audit) varies migration on 1,002 disks over 3,000 ticks (5.55 Myr). Migration trials follow six Hot Jupiter seeds per condition to 40 Myr.

The audit, trials and prescribed sweeps use reference dynamics unless specified. These include a fixed clock ratio, softened gravity, synthetic stirring and enlarged contact radii. `--control` adds tangential relaxation to the cavity’s radial damping. The browser uses radial damping alone for this term. Use `--control` for the reference survey and convergence tables.

To sample the sweep, run `cargo run --release --example migration_audit -- 3 3000` or `cargo run --release --example fogg_nelson -- 114 64 48 1`.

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

## Reproducing the Solar Analog Kanagawa comparison

See [Why does the Solar System Analog preset over-migrate?](solar-analog.md) for the paired 12-seed test (`186000000–186000011` at `5.55`, `11.1`, and `16.65 Myr`) comparing `Standard`, `Moderate + inertia`, and `Kanagawa + rings` (`model=kanagawa`).

```bash
npm run build:wasm
node scripts/solar-kanagawa.mjs 12 static/data/solar-kanagawa.csv
```
