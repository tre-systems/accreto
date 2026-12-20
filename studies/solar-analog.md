# Why does the Solar System Analog preset over-migrate?

This note accompanies the **Kanagawa + rings** (`model=kanagawa`) formation model and the paired 12-seed benchmark in [`static/data/solar-kanagawa.csv`](../static/data/solar-kanagawa.csv), prompted by Martyn Fogg’s observations of `SolarAnalog` runs in December 2026.

## Why Standard over-migrates

Accreto’s V2 [planet census](https://accreto.tre.systems/census#solar) showed that across 120 seeds of the `SolarAnalog` preset (`1.25× MMSN`, `1.15 Z☉`, `4.8 Myr`, `0.55×` migration, `α = 4×10⁻⁴`, `model=standard`), only 9/120 meet the broad Solar pattern at `5.55 Myr`, and 0/18 retain it at `11.1 Myr`. Three mechanisms drive this in `src/physics/`:

1. **Unattenuated Type II migration (`Standard`)**: In [`migration.rs`](../src/physics/migration.rs), the `Standard` Type II rate scales as `Σ^0.45` with no planet-inertia factor `B/(B + M)` (Syer & Clarke 1995; Duffell et al. 2014) and no Kanagawa et al. (2018) gap-floor slowdown (`1 / (1 + 0.04 K)`). Even when 80–90% of disk gas has dispersed, massive giants keep migrating inward at 35–50% of peak speed and sweep through `1–2 AU`.
2. **Shallow gap throttling on runaway gas accretion**: In [`growth.rs`](../src/physics/growth.rs), the runaway gas-supply rate (`tt_rate`) scales as `gap_local^0.35` (where `gap_local` is the local gap-floor fraction of unperturbed gas density), allowing two or three outer cores to saturate at nearly equal `~350–450 M⊕` masses rather than a hierarchical Jupiter + Saturn mass ratio. Equal-mass pairs bunch up and scatter instead of establishing a Masset–Snellgrove (2001) outward-migrating resonant lock.
3. **Gas-phase clock compression**: During the gas phase, `1 Myr` covers ~14 orbital years (`56 orbital yr/Myr` after `0.3%` gas cutoff). At `5 AU`, a giant completes only ~6 orbits over `4.8 Myr`, leaving too few adiabatic synodic periods for clean 3:2 or 2:1 resonant capture. (Use [Accreto Lab](https://accreto-lab.tre.systems/) for un-compressed double-precision N-body dynamics.)

## What `model=kanagawa` changes

`FormationModel::Kanagawa` (**Kanagawa + rings**) leaves Physics V1 and V2 bit-for-bit untouched for existing replays and adds three physical changes on top of the moderate evolving rings validated in [Migration and dust](https://accreto.tre.systems/balance):

- **Linear-Σ, inertia- and gap-floor-damped Type II migration**: Replaces `Σ^0.45` in the gap-opening term with linear local gas column (`sigma_local_rel.min(2.5)`), planet inertia `B / (B + M)` where `B = 4πΣr²`, and gap-floor factor `√g_self` (where `g_self = 1 / (1 + 0.04 K)` is the Kanagawa self-gap factor), with normalized torque direction clamped to `[-1, 1]`.
- **Tighter gap-floor gas delivery**: Uses `gap_local^0.50` instead of `gap_local^0.35` in the runaway gas-supply rate (`tt_rate`) so outer giants naturally cap closer to `~1 M_J` rather than overshooting to `1.2–1.5 M_J` twins.
- **Moderate evolving dust rings (`A = 1`)**: Retains outer pebbles long enough to avoid the smooth-disk "no giants + hot Neptune" starvation mode.

## Paired 12-seed comparison (`186000000–186000011`)

All four rows share the exact same 12 starting seeds from the V2 Solar preset series. `kanagawa-1mmsn` additionally tests a lighter, lower-viscosity disk (`1.0× MMSN`, `1.0 Z☉`, `4.0 Myr`, `α = 3×10⁻⁴`). Median max giant mass is the exact arithmetic median across all 12 seeds (mean of the 6th and 7th sorted values).

| Age | Model | Broad Solar | Mixed inner + outer | Warm giant (<2 AU) | Hot giant (<10 d) | 2–8 AU giant | 8–32 AU giant | HZ solid hosts | Strict Earth-like | Median max giant (M⊕) |
| ---: | :--- | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: | ---: |
| 5.55 Myr | `standard` | 2/12 | 12/12 | 10/12 | 0/12 | 12/12 | 0/12 | 1/12 | 0/12 | 300.15 |
| 5.55 Myr | `moderate` | 0/12 | 12/12 | 12/12 | 0/12 | 12/12 | 5/12 | 0/12 | 0/12 | 235.55 |
| 5.55 Myr | `kanagawa` | **7/12** | 12/12 | **5/12** | 0/12 | 11/12 | **6/12** | 0/12 | 0/12 | 237.60 |
| 5.55 Myr | `kanagawa-1mmsn` | 0/12 | 7/12 | 10/12 | 0/12 | 6/12 | 1/12 | **8/12** | **5/12** | 64.05 |
| 11.1 Myr | `standard` | 0/12 | 7/12 | 12/12 | **10/12** | 8/12 | 0/12 | 0/12 | 0/12 | 357.85 |
| 11.1 Myr | `moderate` | 0/12 | 11/12 | 12/12 | 0/12 | 11/12 | 5/12 | 0/12 | 0/12 | 301.65 |
| 11.1 Myr | `kanagawa` | **4/12** | **12/12** | **7/12** | **0/12** | 11/12 | **6/12** | 0/12 | 0/12 | **299.35** |
| 11.1 Myr | `kanagawa-1mmsn` | 0/12 | 7/12 | 10/12 | 0/12 | 6/12 | 1/12 | **5/12** | **2/12** | 85.95 |
| 16.65 Myr | `standard` | 0/12 | 7/12 | 12/12 | **10/12** | 8/12 | 0/12 | 0/12 | 0/12 | 361.00 |
| 16.65 Myr | `moderate` | 0/12 | 11/12 | 12/12 | 0/12 | 11/12 | 5/12 | 1/12 | 0/12 | 303.15 |
| 16.65 Myr | `kanagawa` | **1/12** | **12/12** | **7/12** | **0/12** | **12/12** | **6/12** | 0/12 | 0/12 | **300.60** |
| 16.65 Myr | `kanagawa-1mmsn` | 0/12 | 7/12 | 10/12 | 0/12 | 6/12 | 1/12 | **5/12** | 0/12 | 90.85 |

### Takeaways
- `kanagawa` eliminates the `10/12` Hot Jupiter failure mode seen in `standard`, cuts `< 2 AU` warm-giant invasion from `12/12` to `7/12`, keeps `12/12` systems with mixed inner rocky worlds + outer giants (`6/12` retaining `8–32 AU` giants), and centers the largest giant right around Jupiter’s mass (`300.6 M⊕ ≈ 0.95 M_J`).
- Even with slower Type II migration, exact Solar System architectures remain a minority after post-gas dynamical relaxation (consistent with Bitsch et al. 2019 and Raymond & Morbidelli 2022), while lighter `~1.0 MMSN` disks shift the outcome toward quiescent HZ terrestrial worlds with Saturn-class outer giants.
- **Kanagawa + rings** is the default model for fresh interactive browser sessions (except the *Hot Jupiter Migration* preset, which keeps `Standard` to demonstrate unbraked inward migration), while shared links without `&model=`, V1/V2 replays, and all headless census/benchmark scripts remain strictly pinned to `Standard`. Switch models any time in **Setup (`P`)**, **Controls → Disk → Model**, or the [Parallel Batch Runner](https://accreto.tre.systems/batch?scenario=solar-analog&model=kanagawa&seed=186000000&count=12&age=16.65).

## Reproduction

See [Reproducing the Solar Analog Kanagawa comparison](README.md#reproducing-the-solar-analog-kanagawa-comparison) to rebuild the WebAssembly bundle and regenerate `static/data/solar-kanagawa.csv`.
