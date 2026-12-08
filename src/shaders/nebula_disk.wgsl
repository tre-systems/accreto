// Volumetric ray-marched protoplanetary gas/dust disk with:
// - Real 3D flared disk thickness H(r) = 0.055 * r^1.22
// - Live Kanagawa/Crida planetary dark gaps & bright pressure-bump rims (ALMA / HL Tauri style!)
// - Trailing spiral Lindblad wakes driven by active giant planets
// - Radial thermal blackbody color gradient across the live water snow line
// - Collimated T-Tauri bipolar accretion jets during the early Epoch I collapse phase

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    camera_forward: vec4<f32>,
    // x = time_sec, y = age_myr, z = gas_fraction, w = snow_line_au
    time_and_disk: vec4<f32>,
    // xyz = star linear RGB, w = star_visual_radius
    star_color_rad: vec4<f32>,
    // x = star_luminosity, y = star_flare, z = hz_inner, w = hz_outer
    star_and_hz: vec4<f32>,
    // x = show_nebula, y = show_snow_line, z = show_hz, w = giant_count
    flags: vec4<f32>,
};

struct GiantWake {
    // x = pos.x, y = pos.z, z = radius_au, w = mass_me
    pos_r_mass: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(0) @binding(1) var<storage, read> gap_profile: array<f32>;
@group(0) @binding(2) var<storage, read> giants: array<GiantWake>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) ndc: vec2<f32>,
};

@vertex
fn vs_main(@builtin(vertex_index) vi: u32) -> VsOut {
    var verts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = verts[vi];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.5, 1.0);
    out.ndc = p;
    return out;
}

fn sample_gap(r_au: f32) -> f32 {
    let rc = clamp(r_au, 0.15, 50.0);
    let u = (log(rc) - log(0.15)) / (log(50.0) - log(0.15)) * 127.0;
    let i0 = min(u32(floor(u)), 126u);
    let frac = u - f32(i0);
    return mix(gap_profile[i0], gap_profile[i0 + 1u], frac);
}

fn hash21(p: vec2<f32>) -> f32 {
    var q = fract(p * vec2<f32>(123.34, 456.21));
    q += dot(q, q + 45.32);
    return fract(q.x * q.y);
}

fn noise2(p: vec2<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash21(i);
    let b = hash21(i + vec2<f32>(1.0, 0.0));
    let c = hash21(i + vec2<f32>(0.0, 1.0));
    let d = hash21(i + vec2<f32>(1.0, 1.0));
    return mix(mix(a, b, u.x), mix(c, d, u.x), u.y);
}

fn fbm2(p_in: vec2<f32>) -> f32 {
    var p = p_in;
    var s = 0.0;
    var a = 0.5;
    for (var i = 0; i < 3; i = i + 1) {
        s += a * noise2(p);
        p = p * 2.07 + vec2<f32>(7.3, 13.1);
        a *= 0.5;
    }
    return s;
}

fn intersect_cylinder_slab(ro: vec3<f32>, rd: vec3<f32>, r_max: f32, y_max: f32) -> vec2<f32> {
    // Intersect slab |y| <= y_max
    var t_min = 0.05;
    var t_max = 220.0;
    if (abs(rd.y) > 1e-5) {
        let ty1 = (-y_max - ro.y) / rd.y;
        let ty2 = (y_max - ro.y) / rd.y;
        t_min = max(t_min, min(ty1, ty2));
        t_max = min(t_max, max(ty1, ty2));
    } else if (abs(ro.y) > y_max) {
        return vec2<f32>(1.0, -1.0);
    }

    // Intersect vertical cylinder x^2 + z^2 <= r_max^2
    let a = dot(rd.xz, rd.xz);
    if (a > 1e-6) {
        let b = dot(ro.xz, rd.xz);
        let c = dot(ro.xz, ro.xz) - r_max * r_max;
        let disc = b * b - a * c;
        if (disc < 0.0) {
            return vec2<f32>(1.0, -1.0);
        }
        let s = sqrt(disc);
        let tc1 = (-b - s) / a;
        let tc2 = (-b + s) / a;
        t_min = max(t_min, tc1);
        t_max = min(t_max, tc2);
    } else if (dot(ro.xz, ro.xz) > r_max * r_max) {
        return vec2<f32>(1.0, -1.0);
    }
    return vec2<f32>(t_min, t_max);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let gas = scene.time_and_disk.z;
    let show_nebula = scene.flags.x;
    if (show_nebula < 0.5 || gas < 0.004) {
        return vec4<f32>(0.0);
    }

    let far_clip = scene.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world_far = far_clip.xyz / far_clip.w;
    let ro = scene.camera_pos.xyz;
    let rd = normalize(world_far - ro);

    let time = scene.time_and_disk.x;
    let r_snow = scene.time_and_disk.w;
    let giant_count = u32(scene.flags.w);

    var accum = vec3<f32>(0.0);
    var transmittance = 1.0;

    // 1. Raymarch volumetric protoplanetary gas & dust disk
    let bounds = intersect_cylinder_slab(ro, rd, 44.0, 4.4);
    if (bounds.y > bounds.x) {
        let steps = 28;
        let t_span = min(bounds.y - bounds.x, 85.0);
        let dt = t_span / f32(steps);
        // Subtle per-pixel jitter to eliminate any step banding
        let jitter = hash21(in.pos.xy) * dt;

        for (var i = 0; i < steps; i = i + 1) {
            let t = bounds.x + (f32(i) + 0.5) * dt + jitter * 0.45;
            if (t > bounds.y) {
                break;
            }
            let p = ro + rd * t;
            let r = length(p.xz);
            if (r < 0.24 || r > 43.0) {
                continue;
            }

            // Flared disk scale height H(r)
            let h = 0.062 * pow(r, 1.22);
            let y_norm = p.y / h;
            if (abs(y_norm) > 3.2) {
                continue;
            }
            let vert = exp(-0.5 * y_norm * y_norm);

            // Inner sublimation rim + smooth outer exponential taper
            let inner_edge = smoothstep(0.24, 0.52, r);
            let outer_edge = exp(-r / 20.5) * smoothstep(43.0, 31.0, r);
            let radial_base = inner_edge * outer_edge * pow(r + 0.45, -0.78);

            // Live Kanagawa planetary gaps + bright pressure-bump dust rings at gap edges (ALMA HL Tauri look!)
            let gap = sample_gap(r);
            let gap_inner_nb = sample_gap(r * 0.84);
            let gap_outer_nb = sample_gap(r * 1.18);
            let pressure_rim = max(gap - gap_inner_nb, 0.0) + max(gap - gap_outer_nb, 0.0);
            let rim_boost = 1.0 + clamp(pressure_rim * 2.4, 0.0, 1.85);
            let deep_gap = pow(gap, 1.35);

            // Keplerian sheared spiral FBM filament structure
            let ang = atan2(p.z, p.x);
            let omega = 0.55 / pow(r + 0.3, 1.15);
            let spiral_phase = ang - time * omega + 3.4 * log(r + 0.35);
            let turb_uv = vec2<f32>(cos(spiral_phase), sin(spiral_phase)) * (1.2 + 0.55 * log(r + 1.0));
            let filaments = 0.58 + 0.55 * fbm2(turb_uv + vec2<f32>(log(r + 0.5) * 3.1, 0.0));

            // Fine concentric ALMA micro-rings
            let micro_rings = 0.86 + 0.14 * sin(log(r + 0.2) * 26.0);

            // Spiral Lindblad density wakes around massive planets
            var wake_boost = 0.0;
            for (var g = 0u; g < giant_count; g = g + 1u) {
                let gw = giants[g].pos_r_mass;
                let rp = gw.z;
                let dr = (r - rp) / max(rp * 0.35, 0.35);
                if (abs(dr) < 2.6) {
                    let pang = atan2(gw.y, gw.x);
                    // Logarithmic trailing spiral arm
                    let dtheta = ang - pang + dr * 2.85;
                    let arm = pow(max(0.0, cos(dtheta)), 7.0);
                    let mass_w = clamp(log(1.0 + gw.w * 0.05) * 0.32, 0.0, 1.15);
                    wake_boost += arm * exp(-dr * dr * 0.65) * mass_w;
                }
            }

            let density = radial_base * vert * deep_gap * rim_boost * filaments * micro_rings * pow(gas, 0.72);
            if (density < 1e-4) {
                continue;
            }

            // Physically inspired thermal continuum + scattered light color across the snow line!
            let inner_hot = smoothstep(1.45, 0.28, r);
            let snow_t = smoothstep(r_snow * 0.68, r_snow * 1.48, r);

            let hot_rim_col = vec3<f32>(1.85, 1.18, 0.60);
            let warm_silicate_col = vec3<f32>(1.08, 0.48, 0.18);
            let frost_ring_col = vec3<f32>(0.38, 0.68, 1.08);
            let outer_ice_col = vec3<f32>(0.14, 0.30, 0.68);

            var disk_col = mix(warm_silicate_col, frost_ring_col, snow_t);
            disk_col = mix(disk_col, outer_ice_col, smoothstep(r_snow * 1.35, 22.0, r));
            disk_col = mix(disk_col, hot_rim_col, inner_hot);

            // Subtle icy glint right at the snow-line condensation front
            let snow_band = exp(-pow((r - r_snow) / max(r_snow * 0.14, 0.18), 2.0));
            disk_col += vec3<f32>(0.22, 0.44, 0.72) * snow_band * 0.55;

            // Spiral wake shock heating & gap-rim pebble pileup glow warmer
            disk_col += vec3<f32>(1.25, 0.74, 0.34) * (wake_boost * 0.65 + clamp(pressure_rim * 0.8, 0.0, 0.6));

            // Flared surface catches brighter starlight; dense equatorial midplane looks slightly darker when edge-on
            let edge_dark = mix(0.55, 1.0, smoothstep(0.0, 0.9, abs(y_norm)));
            let emissive = disk_col * (1.0 + wake_boost * 1.15) * edge_dark * (0.58 + 0.52 * scene.star_and_hz.x);

            let step_alpha = clamp(density * dt * 0.68, 0.0, 0.38);
            accum += transmittance * emissive * step_alpha * 2.15;
            transmittance *= (1.0 - step_alpha * 0.65);
            if (transmittance < 0.08) {
                break;
            }
        }
    }

    // 2. Early Epoch I T-Tauri Bipolar Accretion Jets along the +/- Y spin axis!
    let jet_strength = smoothstep(0.28, 0.92, gas);
    if (jet_strength > 0.01) {
        // Closest point on the Y axis to the camera ray
        let a_xz = dot(rd.xz, rd.xz);
        if (a_xz > 1e-5) {
            let t_axis = clamp(-dot(ro.xz, rd.xz) / a_xz, 0.1, 140.0);
            let p_axis = ro + rd * t_axis;
            let y_abs = abs(p_axis.y);
            let r_axis = length(p_axis.xz);
            if (y_abs > 0.25 && y_abs < 24.0) {
                let jet_width = 0.09 + 0.078 * pow(y_abs, 0.88);
                let core = exp(-pow(r_axis / jet_width, 2.0));
                let fade = smoothstep(0.25, 1.1, y_abs) * exp(-y_abs / 8.5);
                let knot = 0.72 + 0.28 * sin(y_abs * 2.6 - time * 5.2);
                let jet_col = mix(
                    vec3<f32>(0.55, 0.82, 1.45),
                    vec3<f32>(0.24, 0.45, 1.15),
                    clamp(y_abs / 12.0, 0.0, 1.0),
                );
                accum += jet_col * core * fade * knot * jet_strength * 0.38;
            }
        }
    }

    return vec4<f32>(accum, 1.0);
}
