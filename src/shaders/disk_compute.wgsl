// GPU compute shader advancing 32k-131k protoplanetary dust, pebble, ice, and ejecta particles.
// Runs in 2D workgroup dispatch for arbitrary particle counts within WebGPU limits.

struct SimUniforms {
    // x = dt_orb (code time), y = dt_myr, z = star_mass_solar, w = gas_fraction
    dt_and_star: vec4<f32>,
    // x = snow_line_au, y = disk_mass_mmsn, z = time_sec, w = particle_count (bitcast/float)
    disk_and_time: vec4<f32>,
    // x = grav_body_count, y = impact_active (0 or 1), z = impact_radius, w = frame_index
    counts: vec4<u32>,
    // Active giant-impact burst site (xyz = pos AU, w = intensity)
    impact_pos: vec4<f32>,
    // Active giant-impact burst velocity (xyz = vel AU/code, w = ejecta_quota)
    impact_vel: vec4<f32>,
};

struct GravBody {
    // xyz = pos (AU), w = mass_solar
    pos_mass: vec4<f32>,
    // x = capture_radius_au, y = hill_radius_au, z = total_mass_me, w = flags
    radii: vec4<f32>,
};

struct Particle {
    // xyz = position (AU), w = heat/temperature indicator
    pos_temp: vec4<f32>,
    // xyz = velocity (AU / code_time), w = visual size
    vel_size: vec4<f32>,
    // x = composition (0=silicate, 1=ice, 2=magma ejecta), y = stokes drag, z = brightness, w = seed
    props: vec4<f32>,
};

@group(0) @binding(0) var<uniform> sim: SimUniforms;
@group(0) @binding(1) var<storage, read> bodies: array<GravBody>;
@group(0) @binding(2) var<storage, read> gap_profile: array<f32>;
@group(0) @binding(3) var<storage, read_write> particles: array<Particle>;

fn hash11(p: f32) -> f32 {
    var x = fract(p * 0.1031);
    x *= x + 33.33;
    x *= x + x;
    return fract(x);
}

fn sample_gap(r_au: f32) -> f32 {
    // Matches GAP_R_MIN = 0.15, GAP_R_MAX = 50.0, GAP_BINS = 128
    let r_clamped = clamp(r_au, 0.15, 50.0);
    let u = (log(r_clamped) - log(0.15)) / (log(50.0) - log(0.15)) * 127.0;
    let i0 = min(u32(floor(u)), 126u);
    let frac = u - f32(i0);
    return mix(gap_profile[i0], gap_profile[i0 + 1u], frac);
}

fn sample_gap_grad(r_au: f32) -> f32 {
    let dr = max(r_au * 0.04, 0.03);
    let g_hi = sample_gap(r_au + dr);
    let g_lo = sample_gap(max(r_au - dr, 0.15));
    return (g_hi - g_lo) / (2.0 * dr);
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

    let dt_orb = sim.dt_and_star.x;
    let dt_myr = sim.dt_and_star.y;
    let m_star = sim.dt_and_star.z;
    let gas = sim.dt_and_star.w;
    let r_snow = sim.disk_and_time.x;
    let grav_count = sim.counts.x;

    var p = particles[idx];

    // Optional ejecta injection slice right when a giant impact occurs!
    let impact_active = sim.counts.y;
    if (impact_active != 0u) {
        let burst_stride = max(count / 420u, 1u);
        let phase = (idx + sim.counts.w * 37u) % burst_stride;
        if (phase == 0u) {
            let h1 = hash11(f32(idx) * 0.73 + f32(sim.counts.w) * 1.13);
            let h2 = hash11(f32(idx) * 1.37 + f32(sim.counts.w) * 0.61);
            let h3 = hash11(f32(idx) * 2.11 + f32(sim.counts.w) * 2.41);
            let theta = h1 * 6.2831853;
            let phi = (h2 - 0.5) * 1.15;
            let dir = vec3<f32>(cos(theta) * cos(phi), sin(phi), sin(theta) * cos(phi));
            let spread_r = 0.04 + 0.14 * h3;
            let eject_speed = (0.08 + 0.34 * h3) * max(sim.impact_pos.w, 0.5);

            p.pos_temp = vec4<f32>(sim.impact_pos.xyz + dir * spread_r, 1.0);
            p.vel_size = vec4<f32>(sim.impact_vel.xyz + dir * eject_speed, 0.032 + 0.030 * h2);
            p.props = vec4<f32>(2.0, 0.08, 1.45, h1);
            particles[idx] = p;
            return;
        }
    }

    if (dt_orb <= 0.0) {
        return;
    }

    var pos = p.pos_temp.xyz;
    var vel = p.vel_size.xyz;
    var heat = p.pos_temp.w;
    var comp = p.props.x;
    let stokes = p.props.y;
    var bright = p.props.z;
    let seed = p.props.w;

    // 1. Gravitational acceleration: central star + top massive planets/embryos
    let r2_star = dot(pos, pos) + 0.004;
    let r_star = sqrt(r2_star);
    var acc = (-m_star / (r2_star * r_star)) * pos;

    var captured = false;
    var shock_heat = 0.0;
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
        // Soften near planet core to prevent extreme slingshot NaNs
        let soft = max(r_cap * r_cap * 1.8, 0.0025);
        let denom = d2 + soft;
        let inv_d3 = 1.0 / (denom * sqrt(denom));
        acc += (b.pos_mass.w * inv_d3) * diff;

        // Tidal / spiral wake heating near growing giant planets
        if (d2 < r_hill * r_hill * 3.5 && b.radii.z > 8.0) {
            shock_heat = max(shock_heat, 0.55 * (1.0 - sqrt(d2) / max(r_hill * 1.9, 0.05)));
        }
    }

    // Leapfrog / symplectic semi-implicit update
    vel += acc * dt_orb;

    // 2. Aerodynamic gas drag, radial pebble drift, and pressure-bump trapping at gap edges!
    let r_xz = max(length(pos.xz), 0.10);
    if (gas > 0.005) {
        let inv_r = 1.0 / r_xz;
        let r_hat = pos.xz * inv_r;
        let t_hat = vec2<f32>(-r_hat.y, r_hat.x);
        let v_k = sqrt(m_star * inv_r);

        // Local pressure gradient: normally negative (headwind -> inward drift),
        // but REVERSES outside planetary gaps (dSigma/dr > 0 -> pebble trap ring!).
        let gap_val = sample_gap(r_xz);
        let gap_grad = sample_gap_grad(r_xz);
        let pressure_eta = 0.0038 - clamp(gap_grad * r_xz * 0.012, -0.012, 0.022);
        let v_gas_t = v_k * (1.0 - pressure_eta);
        let v_gas = vec3<f32>(t_hat.x * v_gas_t, 0.0, t_hat.y * v_gas_t);

        let drag_coeff = gas * gap_val * stokes * (1.8 / pow(r_xz, 0.45));
        let drag_frac = clamp(drag_coeff * dt_myr * 2.4, 0.0, 0.35);
        vel = mix(vel, v_gas, drag_frac);

        // Subtle radial drift toward pressure maxima (pebble drift)
        let drift_v = -pressure_eta * v_k * stokes * gas * 3.2;
        vel.x += r_hat.x * drift_v * min(dt_orb * 0.8, 0.15);
        vel.z += r_hat.y * drift_v * min(dt_orb * 0.8, 0.15);

        // Damp vertical motion toward flared disk scale height
        vel.y *= exp(-drag_frac * 1.6);
    }

    pos += vel * dt_orb;

    // 3. Thermal & ejecta evolution
    if (comp > 1.5) {
        // Magma ejecta cools down smoothly into rocky dust
        heat = max(heat - dt_orb * 0.16, 0.0);
        bright = max(bright - dt_orb * 0.14, 0.65);
        if (heat < 0.08) {
            comp = select(0.0, 1.0, r_xz > r_snow);
        }
    } else {
        // Phase transition across the live water snow line!
        let target_comp = select(0.0, 1.0, r_xz > r_snow);
        comp = mix(comp, target_comp, clamp(dt_myr * 2.0, 0.0, 1.0));
        // Thermal glow rises close to the star and in planet-driven shock wakes
        let radial_heat = clamp(pow(0.55 / max(r_xz, 0.14), 1.35), 0.0, 1.0);
        heat = clamp(radial_heat + shock_heat, 0.0, 1.25);
    }

    // 4. Respawn captured / fallen / escaped dust particles cleanly
    let r_new = length(pos);
    let lost = captured || r_new < 0.16 || r_new > 62.0 || any(pos != pos);
    if (lost) {
        let h1 = hash11(seed * 91.7 + f32(sim.counts.w) * 0.0173 + f32(idx) * 0.00013);
        let h2 = hash11(seed * 47.3 + f32(sim.counts.w) * 0.0291 + f32(idx) * 0.00029);
        let h3 = hash11(seed * 19.9 + f32(sim.counts.w) * 0.0117);
        let angle = h1 * 6.2831853;

        // While gas exists, replenish across the outer protoplanetary disk;
        // once gas disperses, park long-lived dust in Asteroid Belt (~2.2-3.4 AU) or Kuiper Belt (~28-44 AU).
        var spawn_r: f32;
        if (gas > 0.06) {
            spawn_r = exp(mix(log(0.45), log(38.0), pow(h2, 0.88)));
        } else if (h3 < 0.35) {
            spawn_r = mix(2.0, 3.4, h2);
        } else {
            spawn_r = mix(27.0, 44.0, h2);
        }

        let v_k = sqrt(m_star / spawn_r);
        let y_h = (h3 - 0.5) * 0.055 * pow(spawn_r, 1.18);
        pos = vec3<f32>(spawn_r * cos(angle), y_h, spawn_r * sin(angle));
        vel = vec3<f32>(-v_k * sin(angle), 0.0, v_k * cos(angle));
        comp = select(0.0, 1.0, spawn_r > r_snow);
        heat = clamp(pow(0.55 / max(spawn_r, 0.14), 1.35), 0.0, 1.0);
        bright = 0.55 + 0.55 * h3;
    }

    particles[idx].pos_temp = vec4<f32>(pos, heat);
    particles[idx].vel_size = vec4<f32>(vel, p.vel_size.w);
    particles[idx].props = vec4<f32>(comp, stokes, bright, seed);
}
