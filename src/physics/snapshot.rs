//! Read-only system snapshots, formation epochs and belt detection.

use super::*;

impl Simulation {
    pub fn current_epoch(&self) -> FormationEpoch {
        let has_giant = self.bodies.iter().any(|b| {
            b.is_counted_planet() && matches!(b.classify(), BodyKind::GasGiant | BodyKind::IceGiant)
        });
        if self.age_myr < 0.75 && self.gas_fraction > 0.76 {
            FormationEpoch::EarlyDisk
        } else if self.gas_fraction > 0.24 && !has_giant {
            FormationEpoch::PebbleAccretion
        } else if self.gas_fraction > 0.06 && has_giant {
            FormationEpoch::GiantFormation
        } else if self.gas_fraction > 0.06 {
            FormationEpoch::DiskClearing
        } else if self.age_myr < 32.0 || (self.age_myr - self.last_major_impact_myr) < 7.5 {
            FormationEpoch::GiantImpactEra
        } else {
            FormationEpoch::MatureSystem
        }
    }

    /// Group minor bodies between the orbits of counted planets.
    fn detect_belts(&self, axes: &[f64], major_a: &[f64]) -> Vec<BeltSnapshot> {
        if self.gas_fraction > 0.35 {
            return Vec::new();
        }
        let mut minors: Vec<(f64, f64, f64)> = self
            .bodies
            .iter()
            .zip(axes)
            .filter(|(b, a)| {
                b.alive
                    && !b.is_rogue
                    && b.resolved_orbit
                    && b.total_mass_me() < 0.12
                    && **a < self.disk.r_out * 1.4
            })
            .map(|(b, &a)| {
                let m = b.total_mass_me();
                let wf = if m > 0.0 { b.water_me / m } else { 0.0 };
                (a, m, wf)
            })
            .collect();
        if minors.len() < 6 {
            return Vec::new();
        }
        minors.sort_by(|x, y| x.0.total_cmp(&y.0));

        // Split the minor bodies at major orbits, excluding a 9% band around each.
        let mut raw_groups: Vec<Vec<(f64, f64, f64)>> = Vec::new();
        let mut cur: Vec<(f64, f64, f64)> = Vec::new();
        let mut p_idx = 0usize;
        for item in minors {
            while p_idx < major_a.len() && major_a[p_idx] < item.0 {
                if !cur.is_empty() {
                    raw_groups.push(std::mem::take(&mut cur));
                }
                p_idx += 1;
            }
            // Skip bodies sitting right on top of a major planet (co-orbitals / Trojans)
            let too_close = major_a
                .iter()
                .any(|&pa| (item.0 - pa).abs() / pa.max(0.05) < 0.09);
            if !too_close {
                cur.push(item);
            }
        }
        if !cur.is_empty() {
            raw_groups.push(cur);
        }

        // Identify outermost giant/ice-giant orbit (>= 4.0 M_earth) for Asteroid vs Centaur vs Kuiper Belt labeling
        let outermost_giant_a = self
            .bodies
            .iter()
            .zip(axes)
            .filter(|(b, _)| b.is_counted_planet() && b.total_mass_me() >= 4.0)
            .map(|(_, &a)| a)
            .fold(0.0_f64, f64::max);

        let mut belts = Vec::new();
        for g in raw_groups {
            if g.len() < 6 {
                continue;
            }
            // Trim 10th/90th percentile bounds for crisp, non-sprawling visual belts
            let lo = g[g.len() / 10].0;
            let hi = g[(g.len() * 9 / 10).min(g.len() - 1)].0;
            if hi <= lo * 1.06 {
                continue;
            }
            let center = (lo * hi).sqrt();
            let tot_m: f64 = g.iter().map(|x| x.1).sum();
            let icy_frac: f64 = g.iter().map(|x| x.2).sum::<f64>() / g.len() as f64;
            let label = if outermost_giant_a > 1.0 && center > outermost_giant_a * 1.06 {
                "Kuiper Belt"
            } else if center > self.snow_line * 2.2 && icy_frac > 0.35 {
                "Centaur Belt"
            } else if center < 0.45 * self.host_mass_solar().sqrt() {
                "Inner Debris Belt"
            } else {
                "Asteroid Belt"
            };
            belts.push(BeltSnapshot {
                label,
                inner_au: lo,
                outer_au: hi,
                center_au: center,
                count: g.len(),
                total_mass_me: tot_m,
                icy_frac,
            });
        }

        // Keep at most the 3 most prominent belts (sorted by radial distance)
        if belts.len() > 3 {
            belts.sort_by_key(|b| std::cmp::Reverse(b.count));
            belts.truncate(3);
            belts.sort_by(|a, b| a.center_au.total_cmp(&b.center_au));
        }
        belts
    }

    pub fn snapshot(&self) -> SystemTelemetry {
        let epoch = self.current_epoch();
        let m_star = self.config.star_mass_solar;
        let m_host = self.host_mass_solar();
        let l_eff = self.host_effective_luminosity();
        let t_star = self.host_weighted_temp_k();

        let stars_snap: Vec<StarSnapshot> = self
            .stars
            .iter()
            .map(|s| {
                let s_gas = if s.role == StarRole::OuterCompanion {
                    0.0
                } else {
                    self.gas_fraction
                };
                StarSnapshot {
                    id: s.id,
                    label: ["Star A", "Star B", "Star C"][s.id as usize],
                    role: s.role,
                    mass_solar: s.mass_solar,
                    temp_k: star_effective_temp_k(s.mass_solar, self.age_myr),
                    luminosity_solar: effective_luminosity(s.mass_solar, self.age_myr, s_gas),
                    orbit_au: s.semi_major_axis_au,
                    dist_au: s.pos.length(),
                    eccentricity: s.eccentricity,
                    x: s.pos.x,
                    z: s.pos.z,
                }
            })
            .collect();

        let mut major_indices: Vec<usize> = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| b.is_counted_planet())
            .map(|(idx, _)| idx)
            .collect();
        major_indices.sort_by(|&a, &b| {
            self.bodies[a]
                .semi_major_axis_au
                .total_cmp(&self.bodies[b].semi_major_axis_au)
        });

        let mut planet_count = 0usize;
        let mut gas_giant_count = 0usize;
        let mut ice_giant_count = 0usize;
        let mut sub_neptune_count = 0usize;
        let mut rocky_planet_count = 0usize;

        let (naming_collection, planet_names) =
            naming::assign_planet_names(self.config.seed, &self.bodies, &major_indices);

        let axes: Vec<_> = self.bodies.iter().map(|b| self.guide_axis(b)).collect();
        let make_snapshot =
            |idx: usize, rank: Option<usize>, include_origin: bool| -> PlanetSnapshot {
                let b = &self.bodies[idx];
                let kind = b.classify();
                let total = b.total_mass_me().max(1e-9);
                let designation = if b.is_rogue {
                    None
                } else {
                    rank.and_then(|r| (r < 25).then(|| ((b'b' + r as u8) as char).to_string()))
                };
                let label = if b.is_rogue {
                    "Rogue Intruder".to_string()
                } else if let Some(name) = planet_names.get(&b.id) {
                    name.clone()
                } else if !b.resolved_orbit {
                    format!("Body #{:03}", b.id)
                } else if rank.is_some() {
                    format!("Planet #{:03}", b.id)
                } else if kind == BodyKind::Planetesimal {
                    format!("Planetesimal #{:03}", b.id)
                } else {
                    format!("Embryo #{:03}", b.id)
                };
                // Reference band for solid worlds, independent of their current model temperature.
                let (in_hz, orbit_within_hz) = b.hz_membership(self.hz_inner, self.hz_outer);
                let rings = b.rings(self.gas_fraction, self.age_myr, m_host);
                PlanetSnapshot {
                    id: b.id,
                    label,
                    designation,
                    kind,
                    kind_label: kind.label(),
                    mass_me: b.total_mass_me(),
                    mass_mj: b.total_mass_me() / EARTH_MASSES_PER_JUPITER,
                    radius_re: b.physical_radius_earth(),
                    density_g_cm3: b.density_g_cm3(),
                    semi_major_axis_au: b.semi_major_axis_au,
                    guide_axis_au: axes[idx],
                    birth_a_au: b.birth_a_au,
                    eccentricity: b.eccentricity,
                    inclination_deg: b.inclination_deg,
                    temperature_k: b.temperature_k,
                    excess_heat_k: b.excess_heat_k,
                    iron_pct: 100.0 * b.iron_me / total,
                    silicate_pct: 100.0 * b.silicate_me / total,
                    water_pct: 100.0 * b.water_me / total,
                    gas_pct: 100.0 * b.gas_me / total,
                    photoevap_lost_me: b.photoevap_lost_me,
                    xuv_tail_strength: b.xuv_tail_strength,
                    has_rings: rings.strength.max(0.),
                    synestia_strength: (-rings.strength).max(0.),
                    ring_outer_rp: rings.outer_rp,
                    ring_accreting: rings.accreting,
                    air_weight: b.atmosphere().1,
                    envelope_opacity: b.envelope_opacity(),
                    eq_temp_k: b.eq_temp_k,
                    axial_tilt: b.axial_tilt,
                    seed: b.seed,
                    impact_count: b.impact_count,
                    in_habitable_zone: in_hz,
                    orbit_within_hz,
                    resolved_orbit: b.resolved_orbit,
                    is_rogue: b.is_rogue,
                    origin_summary: if include_origin {
                        Some(b.origin_summary(in_hz, self.disk.r_in))
                    } else {
                        None
                    },
                    moons: b.moons.clone(),
                    x: b.pos.x,
                    z: b.pos.z,
                }
            };

        let mut rank_map = std::collections::HashMap::with_capacity(major_indices.len());
        for (rank, &idx) in major_indices.iter().enumerate() {
            let b = &self.bodies[idx];
            rank_map.insert(b.id, rank);
            planet_count += 1;
            match b.classify() {
                BodyKind::GasGiant => gas_giant_count += 1,
                BodyKind::IceGiant => ice_giant_count += 1,
                BodyKind::SubNeptune => sub_neptune_count += 1,
                BodyKind::Terrestrial
                | BodyKind::OceanWorld
                | BodyKind::SuperEarth
                | BodyKind::MagmaWorld => {
                    rocky_planet_count += 1;
                }
                _ => {}
            }
        }

        let mut chart_bodies: Vec<PlanetSnapshot> = self
            .bodies
            .iter()
            .enumerate()
            .filter(|(_, b)| {
                b.alive && !b.is_rogue && b.resolved_orbit && b.total_mass_me() >= 0.015
            })
            .map(|(idx, b)| make_snapshot(idx, rank_map.get(&b.id).copied(), false))
            .collect();
        chart_bodies.sort_by(|a, b| a.semi_major_axis_au.total_cmp(&b.semi_major_axis_au));

        let selected_body = self
            .selected_body_id
            .and_then(|id| self.bodies.iter().position(|b| b.alive && b.id == id))
            .map(|idx| make_snapshot(idx, rank_map.get(&self.bodies[idx].id).copied(), true));

        let mut major_a: Vec<f64> = major_indices.iter().map(|&idx| axes[idx]).collect();
        major_a.sort_by(f64::total_cmp);
        let belts = self.detect_belts(&axes, &major_a);
        let impacts: Vec<ImpactSnapshot> = self
            .impact_events
            .iter()
            .map(|ev| {
                let a_au = self
                    .body_by_id(ev.survivor_id)
                    .map(|b| b.semi_major_axis_au)
                    .unwrap_or_else(|| ev.pos.length().max(self.disk.r_in));
                ImpactSnapshot {
                    semi_major_axis_au: a_au,
                    age_t: ev.age_t.clamp(0.0, 1.0),
                    intensity: ev.intensity,
                    regime: ev.regime.label(),
                    peak_temp_k: ev.peak_temp_k,
                    ice_fraction: ev.ice_fraction,
                    survivor_id: ev.survivor_id,
                    seed: ev.seed,
                }
            })
            .collect();

        let rogue_body = self.bodies.iter().find(|b| b.alive && b.is_rogue);
        let rogue_active = rogue_body.is_some();
        let rogue_id = rogue_body.map(|b| b.id);
        let rogue_dist_au = rogue_body.map(|b| b.pos.length()).unwrap_or(0.0);

        SystemTelemetry {
            scenario: self.config.scenario,
            scenario_label: self.config.scenario.label(),
            physics_version: self.config.physics_version,
            profile: self.config.profile,
            fine_orbits: self.config.fine_orbits,
            star_architecture: self.config.star_architecture,
            star_architecture_label: self.config.star_architecture.label(),
            seed_str: self.config.seed.to_string(),
            naming_collection,
            epoch,
            epoch_label: epoch.roman_label(),
            epoch_summary: epoch.summary(),
            age_myr: self.age_myr,
            orbital_years: self.orbital_years,
            post_gas_years: self.post_gas_years(),
            gas_fraction: self.gas_fraction,
            gas_mass_me: self.disk.total_gas_mass_me,
            pebble_mass_me: self.disk.total_pebble_mass_me,
            snow_line_au: self.snow_line,
            co2_line_au: self.disk.r_co2,
            hz_inner_au: self.hz_inner,
            hz_outer_au: self.hz_outer,
            current_flux_au: {
                let (masses, n) = self.host_star_masses();
                crate::units::weighted_flux_distances(&masses[..n], |m| {
                    effective_luminosity(m, self.age_myr, self.gas_fraction)
                })
            },
            inner_cavity_au: self.disk.inner_cavity_au,
            outer_trunc_au: self.disk.outer_trunc_au,
            star_mass_solar: m_star,
            host_mass_solar: m_host,
            star_temp_k: t_star,
            star_luminosity_solar: l_eff,
            stars: stars_snap,
            active_bodies: self.bodies.iter().filter(|b| b.alive).count(),
            planet_count,
            gas_giant_count,
            ice_giant_count,
            sub_neptune_count,
            rocky_planet_count,
            total_impacts: self.total_impacts,
            post_gas_impacts: self.post_gas_impacts(),
            giant_mergers: self.giant_mergers,
            hit_and_run_count: self.hit_and_run_count,
            ejected_count: self.ejected_count,
            accreted_by_star_count: self.accreted_by_star_count,
            flyby_active: self.flyby_star.active,
            flyby_dist_au: if self.flyby_star.active {
                self.flyby_star.pos.length()
            } else {
                0.0
            },
            flyby_mass_solar: if self.flyby_star.active {
                self.flyby_star.mass_solar
            } else {
                0.0
            },
            rogue_active,
            rogue_id,
            rogue_dist_au,
            selected_id: self.selected_body_id,
            selection_merger: self.selection_merger,
            selected_body,
            planet_scale_mode: PlanetScaleMode::Adaptive,
            selected_visual_scale: None,
            chart_bodies,
            belts,
            impacts,
        }
    }
}
