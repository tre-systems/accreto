# How much of a young planet is atmosphere?

The **Interiors + escape** experiment (`model=evolution`) starts with the Standard seeds, disk and migration. It lets the planet's internal composition and the time of gas capture change its physical radius. The same radius enters collisions, irradiation losses and the transit estimate. Artwork has a separate display scale.

## Iron, silicate and water

For dry rock the fit from [Zeng, Sasselov & Jacobsen](https://arxiv.org/abs/1512.08827) gives a radius in Earth units of (1.07 − 0.21 *CMF*) *M*<sup>1/3.7</sup>. Here *M* is solid mass in Earth masses and *CMF* is its iron fraction. One Earth mass with 33% iron gives 1.0007 Earth radii.

The fit has full weight from 1–8 Earth masses and up to 40% iron for a dry, gas-free body. The weight tapers to zero by 0.7 or 12 Earth masses, 50% iron, 10% bulk volatiles or 5% gas. The underlying mixed-composition density law takes over beyond those limits. These transitions are choices for continuity. The volatile reservoir includes other material besides tagged water. H₂O in Analysis counts ice plus vapour, with delivery measured on the surviving merger branch. This is a mass inventory. The model has no surface ocean calculation.

## Capture, cooling and atmospheric loss

Gas accretion and mergers carry forward the mass-weighted mean time of capture of retained gas. Removing part of a well-mixed atmosphere leaves its mean epoch unchanged. This supplies a cooling age to the [envelope prescription](../src/units.rs). The [Lopez & Fortney](https://arxiv.org/abs/1311.0329) term uses a minimum age of 100 Myr. At the 5.55 Myr comparison age its age factor is therefore constant. Young gas giants have a separate empirical 25 Myr contraction timescale. Neither treatment resolves the internal entropy profile.

Exposure to stellar X-rays and extreme ultraviolet radiation removes gas with the [energy-limited approximation](https://arxiv.org/pdf/1501.06572#page=4). The positive loss rate is

**η L<sub>XUV</sub> R³ / [4 G M a² √(1 − e²) K]**.

The model assumes absorption at the planet radius, efficiency η = 0.1 and a saturated XUV fraction of 0.001. The luminosity follows the stellar model until the saturation age, 80 Myr times stellar mass in solar units to the power −1.1, limited to 45–280 Myr. After saturation, XUV luminosity declines as age to the power −1.23. The Roche correction is K = 1 − 1.5 x + 0.5 x³ for the ratio of planet to Hill radius x, capped at 0.5. Disk shielding tapers from full at 35% remaining gas to zero at 15%. The cap on x bounds the extrapolation near overflow. The law omits detailed heating, recombination and hydrodynamic outflow.

For thin atmospheres on rocky bodies the impact calculation uses the interacting mass fraction and density contrast from [Kegerreis et al., equation 1 and appendix B](https://arxiv.org/pdf/2007.04321#page=5). The target has 0.1–3.2 Earth masses of solids. The impactor has at least 0.01 Earth masses and at least 3% of the target's solid mass. Each gas layer is at most 2% of solid mass and each bulk volatile fraction at most 10% of solid mass. We approximate the interacting portions by spherical caps with heights limited to a diameter. Applying the fit to both bodies is an extrapolation. Other impacts use Standard retention.

Run `cargo test --release --lib physics::evolution` for numerical controls. The [population study](https://accreto.tre.systems/frontiers#interiors) compares 48 matched disks and explains why this age cannot validate the exoplanet radius valley.
