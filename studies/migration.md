# Can disk gradients slow or reverse migration?

Gas exchanges angular momentum with a growing planet. Waves in the disk usually take angular momentum away from a low-mass planet. Gas near the same orbit can give some back. If a planet just inside a radius migrates outward and one just outside migrates inward, the two drifts converge. [Masset et al.](https://arxiv.org/abs/astro-ph/0601222) explore this mechanism at a surface density transition.

Accreto tests four choices in [Population & surveys](https://accreto.tre.systems/frontiers). Compare each setting on the same seed, without changing the disk mass or the migration multiplier.

| Link parameter | Physical assumption |
| --- | --- |
| `model=gradient` | Corotation torque is fully saturated. Only the wave term contributes to the experimental Type I rate. |
| `model=trapped` | Viscous and thermal diffusion can sustain corotation torque. A change in sign is possible. |
| `model=balanced` | The same diffusive prescription acts in a [structured disk](disk.md). The background viscosity parameter still sets local torque saturation. Transport bands change the gas and temperature gradients. |
| `model=receding` | The diffusive model moves the inner torque taper outward as gas disperses. |

## Where does the disk end?

In the [magnetospheric rebound model of Liu et al.](https://arxiv.org/abs/1702.02059), a falling stellar accretion rate allows the magnetospheric boundary to move outward. Receding uses the fraction of disk gas remaining as an accretion-rate proxy. The torque radius is the initial inner radius multiplied by this fraction raised to −2/7, with the fraction restricted to 0.1–1. The maximum shift is a factor of 1.93. The gas grid still has a fixed inner edge. The prescription omits magnetic field evolution and does not apply at a circumbinary cavity. A moving taper can change where inward migration stops. It does not force a planet to follow the boundary.

## What determines the torque?

The [implementation](../src/physics/torques.rs) measures the local slopes *s* = −d ln Σ/d ln r and *β* = −d ln T/d ln r across two log-grid spacings on each side of the planet. At a disk boundary the interval shortens. The density is the gas column before the planetary gap filter. To bound extrapolation near a sharp clearing front the ranges are −2 to 3 for *s* and −0.5 to 1.5 for *β*.

We use the fit of [Paardekooper, Baruteau & Kley](https://arxiv.org/pdf/1007.4964) for a low-mass planet on a circular orbit, with γ = 1.4, smoothing length 0.4 H and thermal diffusivity equal to kinematic viscosity. Here *q* is the planet-to-star mass ratio, *h* = H/r is the aspect ratio and Ω is orbital angular frequency.

- The normalized wave torque is (−2.5 − 1.7 β + 0.1 s)/γ.
- The diffusive models add barotropic and entropy terms from equations 4–7 and 52–53. Their strength depends on the entropy slope β − (γ − 1)s and the flow of gas across the orbit. The dimensionless half-width of the horseshoe region is 1.1 γ<sup>−1/4</sup> √(q/h). Equations 19, 23, 30, 31 and 40 specify the saturation and diffusion factors.
- For total normalized torque *C*, the experimental fractional inward drift rate is −2 C q (Σr²/M★) Ω/h². The factor of two comes from the square-root dependence of circular angular momentum on orbital radius. Negative *C* drives inward drift.

The experimental rate replaces a fraction of the standard Type I term. Its weight outside the inner rim is 1 / [(1 + (q/h³)²)(1 + (e/h)²)], where *e* is eccentricity. This smooth taper is a modelling choice for large masses and eccentricities. At the cavity the weight rises smoothly from zero at the standard stopping radius to its full value at the outer edge of the stopping region. For single stars these radii are 1.25 and 1.95 times the inner disk radius. The standard mass threshold, gap weight, Type II term, overall migration multiplier and step limits remain active.

## A reproducible sign check

For the parameters of Figure 5 in the paper, *s* = 0.5, *β* = 1, *q* = 0.0000126 and *h* = 0.05. These are evaluations of the analytic fit before the taper or cavity treatment.

| Background viscosity parameter | Wave torque | Wave + corotation torque | Direction with diffusion |
| --- | ---: | ---: | --- |
| 0.0004 | −2.9643 | −0.2046 | Inward |
| 0.0010 | −2.9643 | +0.5785 | Outward |

Run `cargo test --release --lib physics::torques` to check both values, the low-diffusion limit, the power-law slopes and the actual direction of the velocity impulse for a closely spaced pair. A sign change between two viscosity choices illustrates sensitivity. Demonstrating a trap in a single disk also requires opposite, convergent drift on either side of a radius at the same epoch.

## Interpretation

All four experiments disable the artificial period-ratio brake. Gravity, growth and gas forces determine the spacing. A close pair alone does not demonstrate resonance. Accreto tracks [resonant angles](../src/resonance.rs) over a limited number of orbits, and the growth and orbital clocks run at different rates. The model prescribes diffusivity, uses an instantaneous radius in a one-dimensional disk and does not solve multidimensional radiative gas dynamics. The experiments test whether these assumptions help compact planets coexist with planets farther out. No torque depends on where the habitable zone lies.
