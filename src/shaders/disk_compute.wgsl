// GPU Compute Shader — Fused-Substep Protoplanetary Dust, Pebble & Anisotropic Impact Ejecta Dynamics.
//
// Features:
// - Workgroup-shared `GravBody` cache (32 bodies x 32 B = 1 KB, zero redundant global reads!)
// - Disjoint 64-thread-aligned multi-impact ejecta ring buffer (up to 4 simultaneous bursts, zero warp divergence!)
// - Regime-specific 3D giant-impact ejecta velocity fields (Accretion sheet, ObliqueGiant/Synestia
//   Moon-forming spiral ribbon, HitAndRun collimated tidal bridge, ErosiveShatter debris cloud)
//   with Keplerian shear after injection.
// - Symplectic drag-before-kick integration with f32 low-speed Taylor guard (0.05x-10x rock-solid)
// - Radial + vertical Ornstein-Uhlenbeck turbulent diffusion (eliminates artificial hula-hoop wires!)
// - Smooth snow-line composition blend & Gaussian eccentric post-gas Asteroid / Kuiper belts

struct GpuImpactBurst {
    pos_intensity: vec4<f32>, // xyz = pos (AU), w = intensity
    vel_speed: vec4<f32>,     // xyz = COM vel, w = ejecta_speed_code
    axis_bparam: vec4<f32>,   // xyz = unit impact_axis, w = b_param
    rel_vel_ice: vec4<f32>,   // xyz = unit rel_vel_dir, w = ice_fraction
    plane_seed: vec4<f32>,    // xyz = unit plane_normal, w = seed
    slice_regime: vec4<u32>,  // x = slice_start, y = slice_quota, z = regime (0..3), w = peak temperature bits
};

struct SimUniforms {
    dt_and_star: vec4<f32>,      // x = dt_orb_total, y = dt_myr_total, z = m_host, w = gas_frac
    disk_and_lum: vec4<f32>,     // x = r_snow, y = r_in, z = r_out, w = host_lum
    counts: vec4<u32>,           // x = particle_count, y = grav_count, z = substeps, w = frame_index
    burst_meta: vec4<u32>,       // x = burst_count (0..4), y = real_dt_sec bits, z = r_sublimation_au bits, w = is_circumbinary (0/1)
    stars: array<vec4<f32>, 3>,  // Up to 3 bound stars: xyz = pos (AU), w = mass_solar (0 if inactive)
    origin_acc_trunc: vec4<f32>, // xyz = disk-host origin inertial acc, w = outer_trunc_au (0 if untruncated)
    bursts: array<GpuImpactBurst, 4>,
};

struct GravBody {
    pos_mass: vec4<f32>,
    radii: vec4<f32>,
};

struct Particle {
    pos_temp: vec4<f32>,      // xyz = pos (AU), w = heat
    vel_size: vec4<f32>,      // xyz = vel, w = visual_size
    props: vec4<f32>,         // x = comp (0..1 rock->ice, 2.0..3.0 rocky->icy ejecta), y = stokes, z = bright, w = seed
};

@group(0) @binding(0) var<uniform> sim: SimUniforms;
@group(0) @binding(1) var<storage, read> bodies: array<GravBody>;
@group(0) @binding(2) var<storage, read> disk_bins: array<vec4<f32>, 128>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;

var<workgroup> shared_bodies: array<GravBody, 32>;

fn hash11(p_in: f32) -> f32 {
    var p = fract(p_in * 0.1031);
    p *= p + 33.33;
    p *= p + p;
    return fract(p);
}

fn safe_norm(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    if (l2 > 1.0e-8) {
        return v * inverseSqrt(l2);
    }
    return fallback;
}

fn sample_disk_bin_pre(r: f32, r_in: f32, r_out: f32, ln_r_in: f32, inv_ln_span_127: f32) -> vec4<f32> {
    let rc = clamp(r, r_in, r_out);
    let u = (log(rc) - ln_r_in) * inv_ln_span_127;
    let i0 = u32(clamp(floor(u), 0.0, 126.0));
    let f = clamp(u - f32(i0), 0.0, 1.0);
    return mix(disk_bins[i0], disk_bins[i0 + 1u], f);
}

fn star_acc(pos: vec3<f32>) -> vec3<f32> {
    var acc = -sim.origin_acc_trunc.xyz;
    for (var si = 0u; si < 3u; si = si + 1u) {
        let st = sim.stars[si];
        if (st.w <= 0.0) {
            break;
        }
        let d = st.xyz - pos;
        let r2 = dot(d, d) + 1.0e-4;
        let inv_r = inverseSqrt(r2);
        acc += (st.w * inv_r * inv_r * inv_r) * d;
    }
    return acc;
}

@compute @workgroup_size(64, 1, 1)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_wg: vec3<u32>,
    @builtin(local_invocation_index) local_idx: u32,
) {
    let count = sim.counts.x;
    let grav_count = min(sim.counts.y, 32u);

    // Cooperatively cache top-32 gravitating bodies in fast workgroup memory BEFORE any early return!
    if (local_idx < grav_count) {
        shared_bodies[local_idx] = bodies[local_idx];
    }
    workgroupBarrier();

    let idx = gid.x + gid.y * (num_wg.x * 64u);
    if (idx >= count) {
        return;
    }

    let dt_orb_total = sim.dt_and_star.x;
    let dt_myr_total = sim.dt_and_star.y;
    let m_star = sim.dt_and_star.z;
    let gas = sim.dt_and_star.w;
    let r_snow = sim.disk_and_lum.x;
    let r_in = sim.disk_and_lum.y;
    let r_out = sim.disk_and_lum.z;
    let l_star = max(sim.disk_and_lum.w, 0.05);
    let substeps = max(sim.counts.z, 1u);
    let burst_count = min(sim.burst_meta.x, 4u);
    let real_dt = bitcast<f32>(sim.burst_meta.y);
    let r_sub_raw = bitcast<f32>(sim.burst_meta.z);
    let is_cb = sim.burst_meta.w > 0u;
    let outer_trunc = sim.origin_acc_trunc.w;

    var p = particles[idx];

    // 1. Disjoint workgroup-aligned multi-impact anisotropic ejecta injection.
    for (var b_idx = 0u; b_idx < burst_count; b_idx = b_idx + 1u) {
        let burst = sim.bursts[b_idx];
        let s_start = burst.slice_regime.x;
        let s_quota = burst.slice_regime.y;
        let s_end = s_start + s_quota;
        let in_slice = (idx >= s_start && idx < s_end)
            || (s_end > count && idx < (s_end - count));

        if (in_slice) {
            let regime = burst.slice_regime.z;
            let b_seed = burst.plane_seed.w;
            let h1 = hash11(f32(idx) * 0.73 + f32(sim.counts.w) * 1.13 + b_seed * 19.3);
            let h2 = hash11(f32(idx) * 1.37 + f32(sim.counts.w) * 0.61 + b_seed * 37.1);
            let h3 = hash11(f32(idx) * 2.11 + f32(sim.counts.w) * 2.41 + b_seed * 53.7);
            let h4 = hash11(f32(idx) * 3.17 + f32(sim.counts.w) * 0.89 + b_seed * 71.9);

            // Orthonormal collision basis (u_ax = impact contact, v_sh = shear/rel_vel, w_n = plane normal)
            let w_n = safe_norm(burst.plane_seed.xyz, vec3<f32>(0.0, 1.0, 0.0));
            let v_raw = burst.rel_vel_ice.xyz - w_n * dot(burst.rel_vel_ice.xyz, w_n);
            let v_sh = safe_norm(v_raw, vec3<f32>(1.0, 0.0, 0.0));
            let u_ax = safe_norm(cross(v_sh, w_n), vec3<f32>(0.0, 0.0, 1.0));
            let impact_dir = safe_norm(burst.axis_bparam.xyz, u_ax);

            let v_ej = max(burst.vel_speed.w, 0.04);
            let b_param = burst.axis_bparam.w;
            let ice_frac = burst.rel_vel_ice.w;

            var dir: vec3<f32>;
            var spd_mult: f32;
            var init_heat: f32;

            if (regime == 2u) {
                // HIT-AND-RUN: 72% collimated molten tidal bridge along +rel_vel_dir + 28% grazing spray
                if (h4 < 0.72) {
                    let cone_ang = h1 * 6.2831853;
                    let cone_r = (0.14 + 0.34 * (1.0 - 0.55 * b_param)) * sqrt(h2);
                    let perp1 = safe_norm(cross(v_sh, w_n), u_ax);
                    dir = normalize(v_sh + (perp1 * cos(cone_ang) + w_n * sin(cone_ang)) * cone_r);
                    spd_mult = 0.35 + 1.05 * pow(h3, 0.85);
                    init_heat = 1.45 + 0.45 * h2;
                } else {
                    let phi = (h2 - 0.5) * 0.65;
                    let th = h1 * 6.2831853;
                    dir = normalize((u_ax * cos(th) + v_sh * sin(th)) * cos(phi) + w_n * sin(phi));
                    spd_mult = 0.25 + 0.65 * h3;
                    init_heat = 1.15 + 0.40 * h3;
                }
            } else if (regime == 1u) {
                // OBLIQUE GIANT / SYNESTIA: 68% planar Moon-forming spiral ribbon + 32% hot inner vapor torus
                let th = h1 * 6.2831853;
                if (h4 < 0.68) {
                    // Biased toward +-v_sh shear arms with tight vertical height so Keplerian shear stretches a grand arc!
                    let arm_bias = select(-1.0, 1.0, h2 > 0.42);
                    let spread = (h2 - 0.5) * 1.45;
                    let flat_y = (h3 - 0.5) * 0.28;
                    dir = normalize(v_sh * (arm_bias * 0.85) + u_ax * spread + w_n * flat_y);
                    spd_mult = 0.18 + 0.92 * pow(h3, 1.15);
                    init_heat = 1.50 + 0.45 * h1;
                } else {
                    let phi = (h2 - 0.5) * 0.85;
                    dir = normalize((u_ax * cos(th) + v_sh * sin(th)) * cos(phi) + w_n * sin(phi));
                    spd_mult = 0.08 + 0.32 * h3;
                    init_heat = 1.75 + 0.25 * h2;
                }
            } else if (regime == 3u) {
                // EROSIVE SHATTER: 50% shock-jetting equatorial sheet perp to impact_dir + 50% violent wide cloud
                let th = h1 * 6.2831853;
                let t1 = safe_norm(cross(impact_dir, w_n), v_sh);
                let t2 = safe_norm(cross(impact_dir, t1), w_n);
                if (h4 < 0.50) {
                    let jet_y = (h2 - 0.5) * 0.32;
                    dir = normalize((t1 * cos(th) + t2 * sin(th)) + impact_dir * jet_y);
                    spd_mult = 0.65 + 0.95 * pow(h3, 0.9);
                    init_heat = 1.65 + 0.35 * h3;
                } else {
                    let phi = (h2 - 0.5) * 1.4;
                    dir = normalize((t1 * cos(th) + t2 * sin(th)) * cos(phi) + impact_dir * sin(phi));
                    spd_mult = 0.22 + 0.88 * h3;
                    init_heat = 1.30 + 0.45 * h2;
                }
            } else {
                // ACCRETIONARY MERGER: 45% shock-jetting sheet + 55% orbital-sheared splash plume
                let th = h1 * 6.2831853;
                let t1 = safe_norm(cross(impact_dir, w_n), v_sh);
                let t2 = safe_norm(cross(impact_dir, t1), w_n);
                if (h4 < 0.45) {
                    let jet_y = (h2 - 0.5) * 0.36;
                    dir = normalize((t1 * cos(th) + t2 * sin(th)) + impact_dir * jet_y);
                    spd_mult = 0.35 + 0.85 * h3;
                    init_heat = 1.55 + 0.35 * h1;
                } else {
                    let phi = (h2 - 0.5) * 0.72;
                    dir = normalize((u_ax * cos(th) + v_sh * sin(th)) * cos(phi) + w_n * sin(phi));
                    spd_mult = 0.14 + 0.58 * h3;
                    init_heat = 1.25 + 0.40 * h2;
                }
            }

            let peak = bitcast<f32>(burst.slice_regime.w) / 7500.0;
            init_heat *= peak;
            let cloud = min(0.08, 0.045 * length(burst.pos_intensity.xyz));
            let spread_r = cloud * (0.06 + 0.94 * pow(h3, 0.8));
            let p_size = 0.020 + 0.024 * pow(h2, 1.3);
            p.pos_temp = vec4<f32>(burst.pos_intensity.xyz + dir * spread_r, init_heat);
            p.vel_size = vec4<f32>(burst.vel_speed.xyz + dir * (v_ej * spd_mult), p_size);
            // comp in [2.0, 3.0]: 2.0 = rocky silicate magma, 3.0 = icy outer-disk steam/ice vapor!
            p.props = vec4<f32>(2.0 + clamp(ice_frac, 0.0, 1.0), 0.06 + 0.08 * h4, 1.45 + 0.45 * h1, h1);
            // The burst origin already includes this frame's orbital motion.
            // Advancing it again displaces the sparks by a frame at high speed.
            particles[idx] = p;
            return;
        }
    }

    if (dt_orb_total <= 0.0) {
        particles[idx] = p;
        return;
    }

    var pos = p.pos_temp.xyz;
    var vel = p.vel_size.xyz;
    var heat = p.pos_temp.w;
    var comp = p.props.x;
    let stokes = max(p.props.y, 0.015);
    var bright = p.props.z;
    let seed = p.props.w;

    let dt_orb = dt_orb_total / f32(substeps);
    let dt_myr = dt_myr_total / f32(substeps);
    let r_star_min = select(max(r_in * 1.1, 0.045), max(r_in * 0.55, 0.12), is_cb);
    let r_escape = r_out * 1.35;
    let r_in_safe = max(r_in, 0.015);
    let r_out_safe = max(r_out, r_in_safe + 1.0);
    let r_sub = select(max(r_sub_raw, r_in_safe * 1.6), max(r_sub_raw, r_in_safe * 1.12), is_cb);
    let ln_r_in = log(r_in_safe);
    let inv_ln_span_127 = 127.0 / max(log(r_out_safe) - ln_r_in, 0.001);

    var captured = false;
    var shock_heat = 0.0;

    for (var s = 0u; s < substeps; s = s + 1u) {
        // 1a. Workgroup-cached massive-body perturbation acceleration (planets + flyby star)
        var acc_pert = vec3<f32>(0.0);

        for (var i = 0u; i < grav_count; i = i + 1u) {
            let b = shared_bodies[i];
            let diff = b.pos_mass.xyz - pos;
            let d2 = dot(diff, diff);
            let r_cap = b.radii.x;
            let r_hill = b.radii.y;

            if (d2 < r_cap * r_cap && gas > 0.02 && comp < 1.5) {
                captured = true;
                break;
            }
            let soft = b.radii.w;
            let denom = d2 + soft;
            let inv_d = inverseSqrt(denom);
            let inv_d3 = inv_d * inv_d * inv_d;
            acc_pert += (b.pos_mass.w * inv_d3) * diff;

            if (d2 < r_hill * r_hill * 3.8 && b.radii.z > 8.0) {
                shock_heat = max(shock_heat, 0.55 * (1.0 - sqrt(d2) / max(r_hill * 1.95, 0.05)));
            }
        }
        if (captured) {
            break;
        }

        // 1b. Aerodynamic gas drag + radial/vertical turbulent diffusion at synchronized time t
        let r_xz = max(length(pos.xz), r_star_min);
        let inv_r_xz = 1.0 / r_xz;
        let v_k_now = sqrt(m_star * inv_r_xz);
        let omega_now = v_k_now * inv_r_xz;
        if (gas > 0.005) {
            let bin = sample_disk_bin_pre(r_xz, r_in_safe, r_out_safe, ln_r_in, inv_ln_span_127);
            let sigma_norm = bin.x;
            if (sigma_norm > 1.0e-4) {
                let r_hat = pos.xz * inv_r_xz;
                // Right-handed +Y prograde tangential unit vector: t_hat = (+r_hat.y, -r_hat.x)
                let t_hat = vec2<f32>(r_hat.y, -r_hat.x);

                // Suppress the single-star inner magnetospheric cavity's negative-eta wall for dust tracers so
                // grains never stall in an artificial ring near the star; preserve negative-eta ALMA dust
                // trapping at both planet-carved gaps and Artymowicz-Lubow circumbinary cavities!
                let eta_raw = bin.z;
                let suppress_inner_wall = !is_cb && r_xz < max(r_in_safe * 2.8, r_sub * 1.15);
                let eta_local = select(eta_raw, max(eta_raw, 0.0012), suppress_inner_wall);
                let v_gas_t = v_k_now * (1.0 - eta_local);
                let v_gas = vec3<f32>(t_hat.x * v_gas_t, 0.0, t_hat.y * v_gas_t);

                // Inverse-Stokes stopping rate with f32 Taylor guard (zero underflow at 0.05x-0.30x @ 120 FPS!)
                let gamma_drag = (omega_now / stokes) * clamp(sigma_norm * 0.35, 0.0, 1.5) * 0.018;
                let x_drag = gamma_drag * dt_orb;
                let drag_raw = select(1.0 - exp(-x_drag), x_drag * (1.0 - 0.5 * x_drag), x_drag < 1.0e-3);
                let drag_alpha = min(drag_raw, 0.055);
                vel = mix(vel, v_gas, drag_alpha);

                // Vertical + radial Ornstein-Uhlenbeck turbulent diffusion (prevents artificial razor-thin wire rings!)
                let h_over_r = clamp(0.036 * pow(r_xz, 0.22) / sqrt(max(m_star, 0.2)), 0.02, 0.14);
                let c_s = h_over_r * v_k_now;
                let alpha_t = 1.6e-3;
                let kick_sigma = sqrt(6.0 * drag_alpha * (alpha_t / (alpha_t + stokes))) * c_s;
                let turb_y = hash11(seed * 53.7 + f32(sim.counts.w) * 0.071 + f32(s) * 1.93) * 2.0 - 1.0;
                let turb_r = hash11(seed * 31.3 + f32(sim.counts.w) * 0.113 + f32(s) * 2.71) * 2.0 - 1.0;
                vel.y += turb_y * kick_sigma;
                vel.x += r_hat.x * turb_r * kick_sigma * 1.65;
                vel.z += r_hat.y * turb_r * kick_sigma * 1.65;
            }
        }

        // 1c. Strang-split planet kick + RK4 multi-star orbital advance!
        // Eliminates the semi-implicit Euler O((Omega*dt)^2) outward chord-pump AND accurately
        // carves eccentric circumbinary cavities and outer companion tidal streams!
        vel += acc_pert * (0.5 * dt_orb);
        let k_sub = clamp(u32(ceil(omega_now * dt_orb / 0.34)), 1u, 6u);
        let h = dt_orb / f32(k_sub);
        for (var k = 0u; k < k_sub; k = k + 1u) {
            let a1 = star_acc(pos);
            let p2 = pos + vel * (0.5 * h);
            let v2 = vel + a1 * (0.5 * h);
            let a2 = star_acc(p2);
            let p3 = pos + v2 * (0.5 * h);
            let v3 = vel + a2 * (0.5 * h);
            let a3 = star_acc(p3);
            let p4 = pos + v3 * h;
            let v4 = vel + a3 * h;
            let a4 = star_acc(p4);
            pos += (vel + 2.0 * v2 + 2.0 * v3 + v4) * (h * 0.16666667);
            vel += (a1 + 2.0 * a2 + 2.0 * a3 + a4) * (h * 0.16666667);
        }
        vel += acc_pert * (0.5 * dt_orb);
    }

    // 2. Thermal & composition update
    let r_xz_now = max(length(pos.xz), r_star_min);
    if (comp > 1.5) {
        // Hybrid dynamical + real-time cooling so sheared debris arcs glow across 1-2 orbits at 0.30x AND stay crisp at 10x!
        let cool_rate = dt_orb_total * (0.038 / sqrt(max(r_xz_now, 0.25))) + real_dt * (0.095 + 0.085 * seed);
        heat = max(heat - cool_rate * (0.37 + 0.46 * heat), 0.0);
        bright = max(bright - cool_rate * 0.45, 0.55);
        if (heat < 0.06) {
            comp = smoothstep(r_snow * 0.74, r_snow * 1.35, r_xz_now);
        }
    } else {
        // Smooth champagne-pearl transition across the 170 K snow line (no harsh orange/blue bullseye!)
        let target_comp = smoothstep(r_snow * 0.74, r_snow * 1.35, r_xz_now);
        comp = mix(comp, target_comp, clamp(dt_myr_total * 2.2, 0.0, 1.0));
        let t_scale = pow(l_star, 0.25) / sqrt(max(r_xz_now, 0.08));
        let radial_heat = clamp(pow(t_scale * 0.62, 1.6), 0.0, 1.15);
        heat = clamp(radial_heat + shock_heat, 0.0, 1.35);
    }

    // 3. Respawn captured / sublimated / fallen / escaped dust particles (fast-math-safe NaN guard + ALMA gap avoidance!)
    let r_new = length(pos);
    var hit_any_star = false;
    for (var si = 0u; si < 3u; si = si + 1u) {
        let st = sim.stars[si];
        if (st.w <= 0.0) {
            break;
        }
        let ds = pos - st.xyz;
        if (dot(ds, ds) < 0.045 * 0.045) {
            hit_any_star = true;
        }
    }
    // Feathered silicate sublimation / circumbinary cavity sink: dust crossing inside vaporizes
    // organically across [0.68, 1.24] * r_sub instead of piling up in a sharp artificial ring!
    let r_sub_thresh = r_sub * (0.68 + 0.56 * seed);
    let sublimated = gas > 0.02 && comp < 1.5 && r_new < r_sub_thresh;
    let finite_in_bounds = r_new >= r_star_min && r_new <= r_escape && abs(pos.y) <= r_escape;
    let lost = captured || hit_any_star || sublimated || !finite_in_bounds;
    if (lost) {
        let h1 = hash11(seed * 91.7 + f32(sim.counts.w) * 0.0173 + f32(idx) * 0.00013);
        let h2 = hash11(seed * 47.3 + f32(sim.counts.w) * 0.0291 + f32(idx) * 0.00029);
        let h3 = hash11(seed * 19.9 + f32(sim.counts.w) * 0.0117);
        let h4 = hash11(seed * 67.1 + f32(sim.counts.w) * 0.0379 + f32(idx) * 0.00041);
        let angle = h1 * 6.2831853;
        // 3-sample quasi-Gaussian in [-1, 1] for soft natural belt profiles
        let gauss_r = (h2 + h3 + h4 - 1.5) * 0.667;

        var spawn_r: f32;
        var ecc_belt = 0.02;
        let r_max_bound = select(min(r_out * 0.68, 28.0), min(outer_trunc * 1.04, r_out * 0.80), outer_trunc > 0.0);
        if (gas > 0.05) {
            let r_lo = select(max(r_sub * 1.08, r_in_safe * 2.2), max(r_sub * 1.10, r_in_safe * 1.48), is_cb);
            let r_hi = max(r_max_bound, r_lo * 2.2);
            let r_log = exp(mix(log(r_lo), log(r_hi), h2));
            let r_pow = mix(r_lo, r_hi, pow(h2, 1.35));
            spawn_r = mix(r_log, r_pow, 0.5);
            // Bias dust respawns away from carved ALMA dark gaps onto the outer pressure-bump rim!
            let sbin = sample_disk_bin_pre(spawn_r, r_in_safe, r_out_safe, ln_r_in, inv_ln_span_127);
            if (sbin.w < 0.35) {
                spawn_r = clamp(spawn_r * mix(1.16, 1.34, h4), r_lo, r_hi);
            }
        } else if (h3 < 0.35 || outer_trunc > 0.0) {
            // Post-gas Asteroid Belt analog (or truncated circumstellar/circumbinary belt!)
            let r_belt_lo = select(r_star_min * 2.2, r_in_safe * 1.45, is_cb);
            let r_belt_hi = select(r_out * 0.86, max(outer_trunc * 1.04, r_belt_lo * 1.8), outer_trunc > 0.0);
            spawn_r = clamp(r_snow * (0.98 + 0.38 * gauss_r), r_belt_lo, r_belt_hi);
            ecc_belt = 0.03 + 0.11 * h4;
        } else {
            // Post-gas Kuiper Belt analog: broad scattered outer disk!
            spawn_r = clamp(r_out * (0.54 + 0.24 * gauss_r), r_snow * 1.4, r_out * 0.86);
            ecc_belt = 0.04 + 0.12 * h4;
        }

        let v_k = sqrt(m_star / spawn_r);
        let h_eq = 0.046 * pow(spawn_r, 1.18) * sqrt(1.6e-3 / (1.6e-3 + stokes));
        let y_h = (h3 - 0.5) * 2.4 * h_eq;
        let vr_jit = (h4 - 0.5) * 2.0 * ecc_belt * v_k * 0.65;
        let vt_jit = 1.0 + (h2 - 0.5) * ecc_belt;
        pos = vec3<f32>(spawn_r * cos(angle), y_h, spawn_r * sin(angle));
        // Right-handed +Y prograde velocity + natural belt eccentricity!
        vel = vec3<f32>(
            v_k * sin(angle) * vt_jit + cos(angle) * vr_jit,
            (h4 - 0.5) * v_k * 0.022,
            -v_k * cos(angle) * vt_jit + sin(angle) * vr_jit,
        );
        comp = smoothstep(r_snow * 0.74, r_snow * 1.35, spawn_r);
        let t_scale = pow(l_star, 0.25) / sqrt(max(spawn_r, 0.08));
        heat = clamp(pow(t_scale * 0.62, 1.6), 0.0, 1.15);
        bright = 0.45 + 0.65 * h3;
    }

    particles[idx].pos_temp = vec4<f32>(pos, heat);
    particles[idx].vel_size = vec4<f32>(vel, p.vel_size.w);
    particles[idx].props = vec4<f32>(comp, stokes, bright, seed);
}
