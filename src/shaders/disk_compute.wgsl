// GPU compute shader advancing 16k-131k protoplanetary dust, pebble, ice, and ejecta particles.
// Fixes:
// - Fused inner substeps (eliminates queue.write_buffer race that dropped giant-impact ejecta!)
// - Right-handed +Y prograde velocities & tangential basis t_hat = (+r_hat.y, -r_hat.x)
// - Exact exponential-integrated Omega_K / St aerodynamic drag toward live DiskGrid eta(r)
// - Ornstein-Uhlenbeck vertical turbulent diffusion maintaining physical dust scale height H_p
// - Trojan-preserving planet softening & M_star-scaled debris belts

struct SimUniforms {
    // x = dt_orb_total (code time), y = dt_myr_total, z = star_mass_solar, w = gas_fraction
    dt_and_star: vec4<f32>,
    // x = snow_line_au, y = r_in_au, z = r_out_au, w = particle_count (as f32)
    disk_and_time: vec4<f32>,
    // x = grav_body_count, y = impact_active (0 or 1), z = substeps (2..16), w = frame_index
    counts: vec4<u32>,
    // Active giant-impact burst site (xyz = pos AU, w = intensity)
    impact_pos: vec4<f32>,
    // Active giant-impact burst velocity (xyz = vel AU/code, w = star_luminosity)
    impact_vel: vec4<f32>,
};

struct GravBody {
    // xyz = pos (AU), w = mass_solar
    pos_mass: vec4<f32>,
    // x = capture_radius_au, y = hill_radius_au, z = total_mass_me, w = softening_sq
    radii: vec4<f32>,
};

struct Particle {
    // xyz = position (AU), w = heat/temperature indicator
    pos_temp: vec4<f32>,
    // xyz = velocity (AU / code_time), w = visual size
    vel_size: vec4<f32>,
    // x = comp (0=silicate, 1=ice, 2=magma ejecta), y = stokes number, z = brightness, w = seed
    props: vec4<f32>,
};

@group(0) @binding(0) var<uniform> sim: SimUniforms;
@group(0) @binding(1) var<storage, read> bodies: array<GravBody>;
// Precomputed DiskGrid bins: x = sigma_eff_norm, y = pressure_rim, z = eta, w = gap_factor
@group(0) @binding(2) var<storage, read> disk_bins: array<vec4<f32>>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;

fn hash11(p: f32) -> f32 {
    var x = fract(p * 0.1031);
    x *= x + 33.33;
    x *= x + x;
    return fract(x);
}

fn sample_disk_bin(r_au: f32) -> vec4<f32> {
    let r_in = sim.disk_and_time.y;
    let r_out = sim.disk_and_time.z;
    let rc = clamp(r_au, r_in, r_out);
    let u = (log(rc) - log(r_in)) / max(log(r_out) - log(r_in), 1e-4) * 127.0;
    let i0 = min(u32(floor(u)), 126u);
    let frac = u - f32(i0);
    return mix(disk_bins[i0], disk_bins[i0 + 1u], frac);
}

@compute @workgroup_size(64)
fn main(
    @builtin(global_invocation_id) gid: vec3<u32>,
    @builtin(num_workgroups) num_groups: vec3<u32>,
) {
    let idx = gid.x + gid.y * num_groups.x * 64u;
    let count = u32(sim.disk_and_time.w);
    if (idx >= count) {
        return;
    }

    let dt_orb_total = sim.dt_and_star.x;
    let dt_myr_total = sim.dt_and_star.y;
    let m_star = sim.dt_and_star.z;
    let gas = sim.dt_and_star.w;
    let r_snow = sim.disk_and_time.x;
    let r_in = sim.disk_and_time.y;
    let r_out = sim.disk_and_time.z;
    let grav_count = sim.counts.x;
    let impact_active = sim.counts.y;
    let substeps = max(sim.counts.z, 1u);
    let l_star = max(sim.impact_vel.w, 0.05);

    var p = particles[idx];

    // 1. Giant-impact magma ejecta injection (runs cleanly once per frame BEFORE substeps!)
    if (impact_active != 0u) {
        let burst_stride = max(count / 520u, 1u);
        let phase = (idx + sim.counts.w * 43u) % burst_stride;
        if (phase == 0u) {
            let h1 = hash11(f32(idx) * 0.73 + f32(sim.counts.w) * 1.13);
            let h2 = hash11(f32(idx) * 1.37 + f32(sim.counts.w) * 0.61);
            let h3 = hash11(f32(idx) * 2.11 + f32(sim.counts.w) * 2.41);
            let theta = h1 * 6.2831853;
            let phi = (h2 - 0.5) * 1.10;
            let dir = vec3<f32>(cos(theta) * cos(phi), sin(phi), sin(theta) * cos(phi));
            let spread_r = 0.025 + 0.11 * h3;
            let eject_speed = (0.09 + 0.36 * h3) * max(sim.impact_pos.w, 0.6);

            p.pos_temp = vec4<f32>(sim.impact_pos.xyz + dir * spread_r, 1.35);
            p.vel_size = vec4<f32>(sim.impact_vel.xyz + dir * eject_speed, 0.028 + 0.026 * h2);
            p.props = vec4<f32>(2.0, 0.08, 1.65, h1);
            particles[idx] = p;
            return;
        }
    }

    if (dt_orb_total <= 0.0) {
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
    let r_star_min = max(r_in * 1.1, 0.06);
    let r_escape = r_out * 1.35;

    var captured = false;
    var shock_heat = 0.0;

    for (var s = 0u; s < substeps; s = s + 1u) {
        // Gravitational acceleration: central star (minimal softening 1e-5) + top massive bodies
        let r2_star = dot(pos, pos) + 1.0e-5;
        let r_star = sqrt(r2_star);
        var acc = (-m_star / (r2_star * r_star)) * pos;

        for (var i = 0u; i < grav_count; i = i + 1u) {
            let b = bodies[i];
            let diff = b.pos_mass.xyz - pos;
            let d2 = dot(diff, diff);
            let r_cap = b.radii.x;
            let r_hill = b.radii.y;

            if (d2 < r_cap * r_cap && gas > 0.02) {
                captured = true;
                break;
            }
            let soft = b.radii.w;
            let denom = d2 + soft;
            let inv_d3 = 1.0 / (denom * sqrt(denom));
            acc += (b.pos_mass.w * inv_d3) * diff;

            if (d2 < r_hill * r_hill * 3.8 && b.radii.z > 8.0) {
                shock_heat = max(shock_heat, 0.55 * (1.0 - sqrt(d2) / max(r_hill * 1.95, 0.05)));
            }
        }
        if (captured) {
            break;
        }

        // 1a. Symplectic operator split: apply gentle aerodynamic gas drag BEFORE gravity kick
        // so drag NEVER wipes out the inward centripetal gravity kick `acc * dt_orb`!
        let r_xz = max(length(pos.xz), r_star_min);
        if (gas > 0.005) {
            let bin = sample_disk_bin(r_xz);
            let sigma_norm = bin.x;
            if (sigma_norm > 1.0e-4) {
                let inv_r = 1.0 / r_xz;
                let r_hat = pos.xz * inv_r;
                // Right-handed +Y prograde tangential unit vector: t_hat = (+r_hat.y, -r_hat.x)
                let t_hat = vec2<f32>(r_hat.y, -r_hat.x);
                let v_k = sqrt(m_star * inv_r);
                let omega_k = v_k * inv_r;

                // Live pressure gradient eta from DiskGrid: flips NEGATIVE outside Kanagawa gaps,
                // turning headwind into tailwind and naturally trapping pebbles in bright ALMA rings!
                let eta_local = bin.z;
                let v_gas_t = v_k * (1.0 - eta_local);
                let v_gas = vec3<f32>(t_hat.x * v_gas_t, 0.0, t_hat.y * v_gas_t);

                // Exact inverse-Stokes stopping rate gamma = (Omega_K / St), bounded per substep
                // to stay strictly adiabatic relative to orbital motion!
                let gamma_drag = (omega_k / stokes) * clamp(sigma_norm * 0.35, 0.0, 1.5) * 0.018;
                let drag_alpha = min(1.0 - exp(-gamma_drag * dt_orb), 0.055);
                vel = mix(vel, v_gas, drag_alpha);

                // Ornstein-Uhlenbeck vertical turbulent diffusion maintaining equilibrium dust height H_p!
                let h_over_r = clamp(0.036 * pow(r_xz, 0.22), 0.02, 0.12);
                let c_s = h_over_r * v_k;
                let turb_n = hash11(seed * 53.7 + f32(sim.counts.w) * 0.071 + f32(s) * 1.93) * 2.0 - 1.0;
                let kick_sigma = sqrt(2.0 * drag_alpha * 1.4e-3) * c_s;
                vel.y += turb_n * kick_sigma;
            }
        }

        // 1b. Symplectic semi-implicit gravity kick & drift (100% intact centripetal acceleration!)
        vel += acc * dt_orb;
        pos += vel * dt_orb;
    }

    // 2. Thermal & composition update (scaled by stellar luminosity L^0.25!)
    let r_xz_now = max(length(pos.xz), r_star_min);
    if (comp > 1.5) {
        heat = max(heat - dt_orb_total * 0.11, 0.0);
        bright = max(bright - dt_orb_total * 0.10, 0.65);
        if (heat < 0.08) {
            comp = select(0.0, 1.0, r_xz_now > r_snow);
        }
    } else {
        let target_comp = select(0.0, 1.0, r_xz_now > r_snow);
        comp = mix(comp, target_comp, clamp(dt_myr_total * 2.2, 0.0, 1.0));
        let t_scale = pow(l_star, 0.25) / sqrt(max(r_xz_now, 0.08));
        let radial_heat = clamp(pow(t_scale * 0.62, 1.6), 0.0, 1.15);
        heat = clamp(radial_heat + shock_heat, 0.0, 1.35);
    }

    // 3. Respawn captured / fallen / escaped dust particles cleanly scaled to M_star & r_snow!
    let r_new = length(pos);
    let lost = captured || r_new < r_star_min || r_new > r_escape || any(pos != pos);
    if (lost) {
        let h1 = hash11(seed * 91.7 + f32(sim.counts.w) * 0.0173 + f32(idx) * 0.00013);
        let h2 = hash11(seed * 47.3 + f32(sim.counts.w) * 0.0291 + f32(idx) * 0.00029);
        let h3 = hash11(seed * 19.9 + f32(sim.counts.w) * 0.0117);
        let angle = h1 * 6.2831853;

        var spawn_r: f32;
        if (gas > 0.05) {
            // Replenish across active protoplanetary disk (balanced 50/50 log + power distribution)
            let r_lo = max(r_in * 2.6, 0.18);
            let r_hi = min(r_out * 0.68, 28.0);
            let r_log = exp(mix(log(r_lo), log(r_hi), h2));
            let r_pow = mix(r_lo, r_hi, pow(h2, 1.35));
            spawn_r = mix(r_log, r_pow, 0.5);
        } else if (h3 < 0.35) {
            // Post-gas Asteroid Belt analog scaled to snow line!
            spawn_r = mix(r_snow * 0.78, r_snow * 1.28, h2);
        } else {
            // Post-gas Kuiper Belt analog scaled to outer disk!
            spawn_r = mix(r_out * 0.42, r_out * 0.72, h2);
        }

        let v_k = sqrt(m_star / spawn_r);
        let h_eq = 0.044 * pow(spawn_r, 1.18) * sqrt(1.5e-3 / (1.5e-3 + stokes));
        let y_h = (h3 - 0.5) * 2.2 * h_eq;
        pos = vec3<f32>(spawn_r * cos(angle), y_h, spawn_r * sin(angle));
        // Right-handed +Y prograde velocity!
        vel = vec3<f32>(v_k * sin(angle), 0.0, -v_k * cos(angle));
        comp = select(0.0, 1.0, spawn_r > r_snow);
        let t_scale = pow(l_star, 0.25) / sqrt(max(spawn_r, 0.08));
        heat = clamp(pow(t_scale * 0.62, 1.6), 0.0, 1.15);
        bright = 0.45 + 0.65 * h3;
    }

    particles[idx].pos_temp = vec4<f32>(pos, heat);
    particles[idx].vel_size = vec4<f32>(vel, p.vel_size.w);
    particles[idx].props = vec4<f32>(comp, stokes, bright, seed);
}
