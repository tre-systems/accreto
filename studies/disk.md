# Can evolving rings keep solids far from a star?

The Structured and Balanced experiments let two regions of a disk transport gas more slowly for a limited time. Gas collects there. The changing pressure gradient can slow inward pebble drift or reverse it locally. This gives growing planets more time to collect material at large orbital distances.

ALMA images show narrow dust rings consistent with pressure trapping [in the DSHARP sample](https://arxiv.org/abs/1812.04044). [Stadler et al.](https://arxiv.org/pdf/2209.07931#page=3) explore temporary changes in gas transport, including a viscosity depression in their comparison model. The number, positions and lifetimes of the features below are experimental choices. Observations do not uniquely determine them.

## A controlled disk test

The same disk evolves with Standard transport, with temporary structure and with temporary structure at half the timestep. Its star has one solar mass. The disk mass and metallicity controls are both 1, the background viscosity parameter α is 0.0004, the lifetime setting is 3 Myr and the structure seed is 321. This test has no growing bodies or planetary sinks.

| Disk age (Myr) | Standard (M⊕) | Structured (M⊕) | Structured, half step (M⊕) | Structured pressure maxima (AU) |
| ---: | ---: | ---: | ---: | --- |
| 0.185 | 44.99 | 45.45 | 45.45 | 12.7, 26.1 |
| 0.925 | 25.94 | 52.50 | 52.47 | 12.8, 27.4 |
| 1.850 | 9.15 | 55.82 | 55.80 | 12.8, 27.5 |
| 3.700 | 0.42 | 25.85 | 25.84 | 27.4 |
| 5.550 | 0.14 | 7.86 | 7.88 | None |

Each mass is the pebble inventory **between 8 and 32 AU**, weighting boundary cells by the area inside that interval. Solids can drift into this region from farther out. Pressure maxima are estimated by interpolating negative-to-positive crossings of the headwind parameter η in log radius. The smooth disk has no such crossing in this interval at these five ages. The grid has only 128 radial cells, so the quoted positions are approximate.

At 1.85 Myr, a separate copy of the structured disk receives the gap profile of a 300 Earth-mass perturber at the first pressure maximum. The inner maximum shifts from about 12.8 to 15.4 AU and the outer one stays near 27.5 AU. This instantaneous test checks how the two effects combine. [Lau et al.](https://arxiv.org/abs/2406.12340) explore the more demanding question of whether growing giants can promote further planet formation.

## What the simulation solves

1. An independent random stream draws a radius in each of two intervals, 0.45–0.65 and 1.00–1.35 times the disk's characteristic radius. That radius is 24 AU times stellar mass in solar units to the power 0.6, limited to 5.8–38 AU and capped at 85% of a tidal truncation radius when present. A band needs at least one width of clearance from each disk edge.
2. Each band has a unit-height Gaussian profile G in log radius. Its standard deviation is 1.5 times the initial local aspect ratio H/r, with a minimum of two grid spacings. The gas solver uses the background diffusivity divided by **1 + A₁G₁ + A₂G₂**. The same coefficient transports water vapour. Particle fragmentation and settling retain the background turbulence.
3. Each amplitude A grows from 0 to 2 over the local diffusion time (radial width squared divided by the initial background diffusivity), with a minimum of 10,000 years. Fading starts at an independently drawn 0.5–1.25 times the disk lifetime setting and lasts 0.35 times that setting. Both ramps use 3x² − 2x³ for normalized time x between 0 and 1.
4. The solver calculates pressure from the evolving gas column, temperature, scale height and planetary gap factors. Dust drift and simulated particle sizes respond to that gradient. No extra mass enters the disk. The independent [stationary ring trial](https://accreto.tre.systems/growth#wide) prescribes a perturbation to the pressure gradient directly.

## Reproduction and limits

Run from the project root with the native Rust toolchain.

```sh
cargo test --lib disk::tests -- --nocapture
```

The two integration intervals are 1,850 and 925 years. At these five checkpoints halving the interval changes the structured inventory by less than 0.3%. A separate closed-disk test takes the loss timescale to 10¹⁶ Myr and verifies that the transport step conserves both gas and tagged water vapour to a relative tolerance of 10⁻¹⁰ over 100 steps for three stellar masses.

This comparison tests the disk in isolation. The imposed changes in viscosity are a simplified proxy for substructure. The model scales and caps radial drift, and omits explicit turbulent particle diffusion and dust feedback on gas. Trapping can therefore be too efficient. The table measures one disk's supply of solids. Planet occurrence requires an ensemble with accretion, migration and encounters.
