//! Physical properties, classification and appearance of a single body.

use super::*;

impl Body {
    pub(super) fn update_elements(&mut self, m_star: f64) -> crate::units::OrbitalElements {
        let el = compute_orbital_elements(self.pos, self.vel, m_star, self.total_mass_solar());
        self.semi_major_axis_au = el.semi_major_axis_au;
        self.resolved_orbit = el.resolved_axis();
        self.eccentricity = el.eccentricity;
        self.inclination_deg = el.inclination_deg;
        self.periapsis_rad = el.periapsis_rad;
        self.true_anomaly_rad = el.true_anomaly_rad;
        el
    }

    // Illustrative visibility window for particulate debris, not vapor lifetime.
    const DEBRIS_WINDOW_MYR: f64 = 0.02;

    pub fn debris_age(&self, age: f64) -> f64 {
        (age - self.debris_epoch_myr) / Self::DEBRIS_WINDOW_MYR
    }

    pub fn display_position(&self, dt: f64) -> DVec3 {
        self.pos + (self.vel + self.acc * (0.5 * dt)) * dt
    }

    pub fn solid_mass_me(&self) -> f64 {
        self.iron_me + self.silicate_me + self.water_me
    }

    pub fn total_mass_me(&self) -> f64 {
        self.solid_mass_me() + self.gas_me
    }

    // Minor bodies still interact with the stars and all larger bodies.
    pub(super) fn is_minor(&self) -> bool {
        !self.is_rogue && self.total_mass_me() < 0.012
    }

    /// A bound semi-major axis is available at the last disk tick.
    pub fn has_resolved_orbit(&self) -> bool {
        self.resolved_orbit
    }

    /// Native planets in the orbit charts and population diagnostics.
    pub fn is_counted_planet(&self) -> bool {
        self.alive && !self.is_rogue && self.resolved_orbit && self.total_mass_me() >= 0.12
    }

    /// Geometric tests against the main-sequence reference band, not climate tests.
    pub fn hz_membership(&self, inner: f64, outer: f64) -> (bool, bool) {
        let a = self.semi_major_axis_au;
        let e = self.eccentricity;
        let axis = self.is_counted_planet()
            && (inner..=outer).contains(&a)
            && matches!(
                self.classify(),
                BodyKind::Terrestrial | BodyKind::OceanWorld | BodyKind::SuperEarth
            );
        (axis, axis && a * (1. - e) >= inner && a * (1. + e) <= outer)
    }

    pub fn total_mass_solar(&self) -> f64 {
        self.total_mass_me() * EARTH_MASS_IN_SOLAR
    }

    pub fn physical_radius_earth(&self) -> f64 {
        if let Some(epoch) = self.envelope_epoch {
            return evolution::radius(self, epoch);
        }
        planet_radius_earth(
            self.iron_me,
            self.silicate_me,
            self.water_me,
            self.gas_me,
            self.eq_temp_k,
            self.age_myr_cache,
        )
    }

    pub fn density_g_cm3(&self) -> f64 {
        self.density_at_radius(self.physical_radius_earth().max(0.05))
    }

    fn density_at_radius(&self, radius_re: f64) -> f64 {
        (5.514 * self.total_mass_me() / radius_re.powi(3)).clamp(0.05, 16.)
    }

    pub fn physical_radius_au(&self) -> f64 {
        self.physical_radius_earth() * EARTH_RADIUS_IN_AU
    }

    pub fn visual_radius(&self) -> f64 {
        visual_radius_au(self.total_mass_me(), self.physical_radius_earth())
    }

    /// Scale-safe 3D display radius in AU at reference scale (`zoom_scale = 1.0`, `Adaptive` mode).
    pub fn display_radius_au(&self, star_vis_rad: f64, has_rings: bool) -> f64 {
        self.display_radius_for_view(
            star_vis_rad,
            has_rings,
            1.0,
            PlanetScaleMode::Adaptive,
            false,
            0.0,
        )
    }

    /// Semantic-zoom 3D display radius (AU) unifying:
    /// - `PlanetScaleMode::Adaptive`: sublinear distance-adaptive sizing in free-cam (shrinking toward
    ///   physical AU as the camera zooms in so planets keep a clean, readable screen size) with a
    ///   smooth handoff (`focus_blend`: `0 -> 1`) to full close-up inspection radius when focused.
    /// - `PlanetScaleMode::TrueScale`: exact 1:1 physical AU radius in free-cam (assisted by starlit
    ///   photometric glints in `planets.wgsl`), smoothly transitioning into inspection view when focused.
    pub fn display_radius_for_view(
        &self,
        star_vis_rad: f64,
        has_rings: bool,
        free_zoom_scale: f64,
        scale_mode: PlanetScaleMode,
        is_focused: bool,
        focus_blend: f64,
    ) -> f64 {
        let phys = self.physical_radius_au().max(1e-6);
        // Use stable Keplerian periapsis for bound orbits so eccentric inner planets never
        // pulse in apparent diameter or zoom-floor clearance around their orbit!
        let r = if !self.is_rogue && self.eccentricity < 0.92 && self.semi_major_axis_au > 0.01 {
            (self.semi_major_axis_au * (1.0 - self.eccentricity.min(0.85))).max(0.015)
        } else {
            self.pos.length().max(0.015)
        };
        let clearance = (r - star_vis_rad).max(0.004);
        let frac = if has_rings { 0.32 } else { 0.48 };
        let t = if is_focused {
            let c = focus_blend.clamp(0.0, 1.0);
            c * c * (3.0 - 2.0 * c)
        } else {
            0.0
        };

        match scale_mode {
            PlanetScaleMode::TrueScale => {
                if !is_focused || t <= 1e-4 {
                    phys
                } else {
                    let focus_r = self.visual_radius().min(clearance * frac).max(phys);
                    (phys + (focus_r - phys) * t).max(phys)
                }
            }
            PlanetScaleMode::Adaptive => {
                let eff_scale = free_zoom_scale + (1.0 - free_zoom_scale) * t;
                let scaled = (self.visual_radius() * eff_scale).max(phys);
                scaled
                    .min(clearance * frac)
                    .min(star_vis_rad * 0.66)
                    .max(phys)
            }
        }
    }

    /// Isothermal H/R = kT R/(mu m_u G M). Bulk inventories constrain an
    /// illustrative molecular weight and opacity, not a measured atmosphere.
    pub fn atmosphere(&self) -> (f32, f32) {
        let mass = self.total_mass_me().max(1e-9);
        let envelope = (self.gas_me / mass / 0.018).clamp(0., 1.);
        let volatile = (self.water_me / mass / 0.01).clamp(0., 1.);
        let vapor = ((self.excess_heat_k - 700.) / 1000.).clamp(0., 1.);
        let mu = (32. - 14. * volatile) * (1. - envelope) + 2.3 * envelope;
        let h = 1.33e-4 * self.temperature_k.max(1.) * self.physical_radius_earth() / (mu * mass);
        let bound = ((1. / h - 8.) / 32.).clamp(0., 1.);
        let column = envelope.max(volatile).max(vapor);
        (h as f32, (bound * column) as f32)
    }

    /// Illustrative grey extinction through the radial gas column.
    /// M_earth/(4 pi R_earth²) = 1.17e10 kg/m². Use an effective mass
    /// opacity of 1e-6 m²/kg. Cloud chemistry is unresolved.
    pub fn envelope_opacity(&self) -> f32 {
        let tau = 1.17e4 * self.gas_me / self.physical_radius_earth().max(0.01).powi(2);
        (-libm::expm1(-tau)) as f32
    }

    pub fn has_visible_rings(&self, sim: &Simulation) -> bool {
        self.rings(sim.gas_fraction, sim.age_myr, sim.host_mass_solar())
            .strength
            .abs()
            > 0.05
    }

    /// Compact display of a young accretion disk, a particulate ring or
    /// short-lived debris. Use physical radii throughout, including at zoom.
    pub fn rings(&self, gas: f64, age: f64, host: f64) -> RingProfile {
        let mass = self.total_mass_me();
        let debris_age = self.debris_age(age);
        let debris = (0.0..1.0).contains(&debris_age) && self.gas_me < 0.12 * mass;
        if self.is_rogue || (!debris && (mass < 7. || self.eq_temp_k >= 460.)) {
            return RingProfile::default();
        }
        let peri = self.semi_major_axis_au * (1. - self.eccentricity);
        if peri <= 0. {
            return RingProfile::default();
        }
        let radius = self.physical_radius_earth().max(0.05);
        let stable = 0.3 * hill_radius_au(peri, mass, host) / (radius * EARTH_RADIUS_IN_AU);
        let ice = if debris {
            0.
        } else {
            ((175. - self.eq_temp_k) / 45.).clamp(0., 1.)
        };
        // Fluid Roche approximation for strengthless icy or rocky particles.
        let density = self.density_at_radius(radius);
        let roche = 2.44 * libm::cbrt(density / (3.0 - 2.1 * ice));
        let variety = 0.5 + 0.5 * libm::sin(self.seed as f64 * 17.31);
        let mature_edge = roche.min(2.1 + 0.56 * variety).min(stable);
        let width = ((mature_edge - 1.30) / 0.42).clamp(0., 1.);
        let t = ((gas - 0.04) / 0.40).clamp(0., 1.);
        let young = t * t * (3. - 2. * t);
        let (strength, outer, accreting) = if debris {
            let fading = (1. - debris_age).powi(2);
            (
                -fading * width * (self.excess_heat_k / 1400.).clamp(0., 1.),
                mature_edge,
                0.,
            )
        } else {
            let cool = ((460. - self.eq_temp_k) / 140.).clamp(0., 1.);
            let grow = ((mass - 7.) / 16.).clamp(0., 1.);
            let dust = young * ((stable - 1.30) / 1.2).clamp(0., 1.);
            let particles = (1. - young) * width * (0.15 + 0.85 * variety);
            let fraction = dust / (dust + particles).max(1e-9);
            let edge = mature_edge + (stable.min(3.05) - mature_edge) * fraction;
            (cool * grow * (dust + particles), edge, fraction)
        };
        RingProfile {
            strength: strength as f32,
            outer_rp: outer as f32,
            accreting: accreting as f32,
            ice: ice as f32,
        }
    }

    /// Summarize the planet’s tracked history and model classifications.
    pub fn origin_summary(&self, in_hz: bool, r_mag: f64) -> String {
        if self.is_rogue {
            return "Injected giant. Excluded from the native planet count and orbital charts."
                .into();
        }
        if !self.resolved_orbit {
            return "No reliable semi-major axis at this step. Excluded from the orbital charts."
                .into();
        }
        let kind = self.classify();
        let a = self.semi_major_axis_au;
        let birth = self.birth_a_au.max(0.01);
        let total = self.total_mass_me().max(1e-9);
        let fe_pct = 100.0 * self.iron_me / total;

        let mut parts: Vec<String> = Vec::with_capacity(3);

        if self.migration.reversal_au >= 0.5 {
            parts.push(format!(
                "Born at {birth:.1} AU · disk torque shifted from inward to outward · now at {a:.1} AU"
            ));
        } else if birth > a * 1.45 && (birth - a) > 0.15 {
            let zone = if self.birth_beyond_snow {
                "icy outer"
            } else {
                "inner"
            };
            parts.push(format!(
                "Born in {zone} disk at {birth:.2} AU · now closer in at {a:.2} AU"
            ));
        } else if a > birth * 1.45 && (a - birth) > 0.25 {
            parts.push(format!(
                "Born at {birth:.2} AU · now farther out at {a:.2} AU"
            ));
        } else if self.birth_beyond_snow {
            parts.push(format!("Condensed beyond the snow line near {birth:.1} AU"));
        } else {
            parts.push(format!(
                "Accreted in the warm inner disk near {birth:.2} AU"
            ));
        }

        // 2. Dominant evolutionary event
        if kind == BodyKind::GasGiant && a < (r_mag * 2.1).max(0.11) {
            parts.push("gas giant near the inner disk edge".into());
        } else if kind == BodyKind::GasGiant {
            parts.push(format!("retains {:.0} M⊕ of gas", self.gas_me));
        } else if self.photoevap_lost_me >= 0.008 && self.gas_me < 0.02 {
            parts.push(format!(
                "lost {:.2} M⊕ of gas to XUV heating",
                self.photoevap_lost_me
            ));
        } else if self.giant_impact_count >= 1 {
            let s = if self.giant_impact_count == 1 {
                ""
            } else {
                "s"
            };
            if self
                .moons
                .iter()
                .any(|m| m.origin == MoonOrigin::ImpactForged)
            {
                parts.push(format!(
                    "impact moon assigned after {} giant impact{s}",
                    self.giant_impact_count
                ));
            } else if fe_pct >= 37.5 && total < 1.8 {
                parts.push(format!(
                    "{fe_pct:.0}% iron by mass after {} giant impact{s}",
                    self.giant_impact_count
                ));
            } else {
                parts.push(format!(
                    "forged through {} giant impact{s}",
                    self.giant_impact_count
                ));
            }
        } else if in_hz && kind == BodyKind::OceanWorld {
            parts.push("volatile-rich body in the main-sequence HZ".into());
        } else if kind == BodyKind::IceGiant {
            parts.push(format!(
                "{:.1}% bulk volatiles by mass",
                100. * self.water_me / total
            ));
        } else if self.xuv_tail_strength > 0.15 {
            parts.push("actively losing H₂/He under stellar XUV radiation".into());
        }

        // 3. Regular moon highlight if not already mentioned
        if !self.moons.is_empty() && !parts.iter().any(|p| p.contains("impact moon")) {
            let n = self.moons.len();
            parts.push(format!(
                "{n} illustrative moon{}",
                if n == 1 { "" } else { "s" }
            ));
        }

        parts.join(" · ")
    }

    pub(super) fn mark_impact(&mut self, direction: DVec3, ratio: f64) {
        let Some(axis) = direction.try_normalize() else {
            return;
        };
        // Inverse of the surface transform in planets.wgsl. Size is illustrative.
        let local = glam::DQuat::from_rotation_y(-self.spin_angle)
            * glam::DQuat::from_rotation_x(-f64::from(self.axial_tilt))
            * axis;
        // Tiny later accretions must not overwrite a basin. A resurfacing
        // event erases old relief, otherwise keep the last four significant hits.
        if ratio < 0.001 && self.impact_scars[0][3] > 0. {
            return;
        }
        if ratio >= 0.25 && self.excess_heat_k > 1500. {
            self.impact_scars = [[0.; 4]; 4];
        }
        self.impact_scars.rotate_right(1);
        self.scar_ages_myr.rotate_right(1);
        self.scar_ages_myr[0] = self.last_impact_age_myr;
        self.impact_scars[0] = local
            .as_vec3()
            .extend((0.48 * libm::cbrt(ratio)).clamp(0.045, 0.48) as f32)
            .to_array();
    }

    pub fn classify(&self) -> BodyKind {
        let total = self.total_mass_me();
        let gas_frac = if total > 0.0 {
            self.gas_me / total
        } else {
            0.0
        };
        let water_frac = if total > 0.0 {
            self.water_me / total
        } else {
            0.0
        };

        if total >= 30.0 && gas_frac >= 0.30 {
            BodyKind::GasGiant
        } else if total >= 8.0
            && (gas_frac >= 0.05
                || (water_frac >= 0.25 && gas_frac >= 0.012)
                || (water_frac >= 0.30 && self.eq_temp_k < 210.0))
        {
            BodyKind::IceGiant
        } else if total >= 1.8 && gas_frac >= 0.005 {
            BodyKind::SubNeptune
        } else if total >= 2.2 {
            if self.temperature_k >= 1450.0 {
                BodyKind::MagmaWorld
            } else if water_frac >= 0.05 && (210.0..=285.0).contains(&self.eq_temp_k) {
                // Bulk volatiles and temperature are proxies, not a surface-ocean diagnosis.
                BodyKind::OceanWorld
            } else {
                BodyKind::SuperEarth
            }
        } else if total >= 0.12 {
            if self.temperature_k >= 1450.0 {
                BodyKind::MagmaWorld
            } else if water_frac >= 0.05 && (210.0..=285.0).contains(&self.eq_temp_k) {
                BodyKind::OceanWorld
            } else {
                BodyKind::Terrestrial
            }
        } else if total >= 0.025 {
            BodyKind::Embryo
        } else {
            BodyKind::Planetesimal
        }
    }

    /// Coupling in the spin evolution model, independent of visible ring size.
    pub(super) fn ring_coupling(&self, gas_fraction: f64) -> f32 {
        let m = self.total_mass_me();
        // Scorching close-in giants (< 0.25 AU or T_eq > 460 K, e.g. Hot Jupiters) sublimate ice
        // and rapidly lose rings to Poynting-Robertson drag & stellar tides (Schlichting & Chang 2011).
        // Use stable Keplerian periapsis so eccentric orbits never flicker rings on/off!
        let r_orb = if !self.is_rogue && self.eccentricity < 0.92 && self.semi_major_axis_au > 0.01
        {
            self.semi_major_axis_au * (1.0 - self.eccentricity.min(0.85))
        } else {
            self.pos.length()
        };
        if r_orb < 0.25 || self.eq_temp_k > 460.0 {
            return 0.0;
        }
        let thermal_keep = (((460.0 - self.eq_temp_k) / 140.0).clamp(0.0, 1.0))
            * (((r_orb - 0.25) / 0.20).clamp(0.0, 1.0));
        // Smooth C1 crossfade between young circumplanetary accretion sub-disks (Epoch II-III)
        // and mature icy Cassini ring systems (Epoch IV-V) — zero sudden pop at gas_fraction = 0.10!
        let g_t = ((gas_fraction - 0.06) / 0.24).clamp(0.0, 1.0);
        let gas_w = g_t * g_t * (3.0 - 2.0 * g_t);

        let cpd_raw = if m >= 10.0 {
            let cpd_ramp = ((m - 10.0) / 35.0).clamp(0.0, 1.0);
            cpd_ramp * (0.25 + 0.75 * (m / 85.0).clamp(0.0, 1.0))
        } else {
            0.0
        };
        let icy_raw = if m >= 36.0 {
            let ring_prob = ((self.seed * 17.31).sin() * 0.5 + 0.5).clamp(0.0, 1.0) as f64;
            let mass_ramp = ((m - 36.0) / 34.0).clamp(0.0, 1.0);
            let prob_gate = if ring_prob > 0.45 {
                1.0
            } else {
                ((m - 60.0) / 30.0).clamp(0.0, 1.0)
            };
            mass_ramp * prob_gate * (0.38 + 0.62 * ring_prob).clamp(0.38, 1.0)
        } else {
            0.0
        };
        let raw = cpd_raw * gas_w + icy_raw * (1.0 - gas_w);
        (raw * thermal_keep) as f32
    }
}
