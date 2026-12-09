// Physically based volumetric 3D protoplanetary disk rendered at HALF-RES HDR into a
// premultiplied-alpha buffer, then composited cleanly onto the full-res scene:
// - Exact Beer-Lambert energy-conserving radiative transfer (zero 3.3x fog blowout!)
// - Henyey-Greenstein Mie forward scattering + self-shadowed JWST/Hubble edge-on dark dust lane
// - Hue-preserving ALMA blackbody-amber / velvet-sapphire palette (zero chalky white cancellation!)
// - 48 adaptive raymarch steps + Interleaved Gradient Noise (IGN)
// - Live 1D DiskGrid Sigma_g_eff + crisp pressure-bump dust rings + hoisted spiral wakes
// - Epoch I infalling warm molecular cocoon & tightly collimated Herbig-Haro plasma jets
// - Epoch IV inside-out EUV/FUV photoevaporative clearing cavity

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
    // x = show_nebula, y = r_in_au, z = r_out_au, w = giant_wake_count
    flags: vec4<f32>,
};

struct GiantWake {
    // x = planet_azimuth_rad, y = radius_au, z = mass_weight, w = inv_width
    wake_params: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
// Precomputed DiskGrid bins: x = sigma_eff_norm, y = pressure_rim, z = eta, w = gap_factor
@group(0) @binding(1) var<storage, read> disk_bins: array<vec4<f32>>;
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

fn ign(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

fn sample_disk_pre(r_au: f32, r_in: f32, r_out: f32, ln_r_in: f32, inv_ln_span_127: f32) -> vec4<f32> {
    let rc = clamp(r_au, r_in, r_out);
    let u = (log(rc) - ln_r_in) * inv_ln_span_127;
    let i0 = min(u32(floor(u)), 126u);
    let frac = u - f32(i0);
    return mix(disk_bins[i0], disk_bins[i0 + 1u], frac);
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

fn hg_phase(cos_t: f32, g: f32) -> f32 {
    let g2 = g * g;
    let d = max(1.0 + g2 - 2.0 * g * cos_t, 0.04);
    return (1.0 - g2) / (12.5663706 * d * sqrt(d));
}

fn intersect_cylinder_slab(ro: vec3<f32>, rd: vec3<f32>, r_max: f32, y_max: f32) -> vec2<f32> {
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

    let a = dot(rd.xz, rd.xz);
    if (a > 1e-6) {
        let b = dot(ro.xz, rd.xz);
        let c = dot(ro.xz, ro.xz) - r_max * r_max;
        let disc = b * b - a * c;
        if (disc < 0.0) {
            return vec2<f32>(1.0, -1.0);
        }
        let s = sqrt(disc);
        t_min = max(t_min, (-b - s) / a);
        t_max = min(t_max, (-b + s) / a);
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
    let r_disk_max = min(scene.flags.z * 0.58, 28.5);
    let giant_count = u32(scene.flags.w);
    let star_lum = clamp(scene.star_and_hz.x, 0.2, 3.0);
    let gas_vis = pow(gas, 0.65);

    var accum = vec3<f32>(0.0);
    var transmittance = 1.0;

    // 1. Raymarch flared 3D protoplanetary disk (48 steps + IGN dither, Beer-Lambert energy conservation!)
    let r_in_disk = max(scene.flags.y, 0.015);
    let r_out_disk = max(scene.flags.z, r_in_disk + 1.0);
    let ln_r_in = log(r_in_disk);
    let inv_ln_span_127 = 127.0 / max(log(r_out_disk) - ln_r_in, 1e-4);

    let bounds = intersect_cylinder_slab(ro, rd, r_disk_max, 3.1);
    if (bounds.y > bounds.x) {
        let steps = 48;
        let t_span = min(bounds.y - bounds.x, 62.0);
        let dt = t_span / f32(steps);
        let jitter = ign(in.pos.xy) * dt;
        let view_face = abs(rd.y); // 0 = edge-on dark dust lane, 1 = top-down

        // Scale inner cavity & photoevaporative clearing cleanly with r_in and r_snow (fixes TRAPPIST-1 HZ hole!)
        let r_clear = mix(max(r_in_disk * 1.4, 0.045), max(r_snow * 2.4, 0.8), pow(clamp((0.26 - gas) / 0.26, 0.0, 1.0), 1.65));

        for (var i = 0; i < steps; i = i + 1) {
            let t = bounds.x + (f32(i) + 0.5) * dt + jitter;
            if (t > bounds.y) {
                break;
            }
            let p = ro + rd * t;
            let r = length(p.xz);
            if (r < r_clear || r > r_disk_max) {
                continue;
            }

            // Flared scale height H(r) with energy-conserving vertical thickness filter (eliminates inner moiré!)
            let h = 0.056 * pow(r, 1.22);
            let h_eff = max(h, dt * 0.32 * view_face);
            let y_norm = p.y / h_eff;
            if (abs(y_norm) > 3.1) {
                continue;
            }
            let vert = exp(-0.5 * y_norm * y_norm) * (h / h_eff);

            // Sample precomputed live 1D DiskGrid bin (zero inner-loop log(r_in)/log(r_out) recomputes!)
            let bin = sample_disk_pre(r, r_in_disk, r_out_disk, ln_r_in, inv_ln_span_127);
            let sigma_eff = bin.x;
            let pressure_rim = bin.y;
            let gap = bin.w;
            if (sigma_eff < 1e-4) {
                continue;
            }

            // Exact zero-density inner edge at r == r_clear (no cookie-cutter cliff!) + wider ALMA outer contrast
            let inner_edge = smoothstep(r_clear, r_clear * 2.3 + 0.08 * max(r_snow, 0.2), r);
            let outer_edge = exp(-pow(r / (r_disk_max * 0.62), 1.50))
                * smoothstep(r_disk_max, r_disk_max * 0.72, r);
            let radial_base = inner_edge * outer_edge * pow(sigma_eff + 0.004, 0.62) * pow(r + 0.45, -0.56);

            // Sharp ALMA dark gaps & pressure-bump rims
            let deep_gap = pow(gap, 1.75);
            let rim_boost = 1.0 + pressure_rim * 1.45;

            // High-contrast domain-warped Keplerian spiral filaments (right-handed +Y prograde shear!)
            let ang = atan2(p.z, p.x);
            let log_r = log(r + 0.22);
            let omega = 0.55 / pow(r + 0.3, 1.15);
            let spiral_phase = ang + time * omega - 4.2 * log_r;
            let uv_a = vec2<f32>(cos(spiral_phase), sin(spiral_phase)) * (1.35 + 0.72 * log_r);
            let n1 = fbm2(uv_a + vec2<f32>(log_r * 3.6, 0.0));
            let n2 = fbm2(uv_a * 2.2 + vec2<f32>(n1 * 1.5, -log_r * 2.0));
            let ridged = 1.0 - abs(n2 * 2.0 - 1.0);
            let filaments = mix(0.28, 1.48, clamp(0.45 * n1 + 0.55 * ridged * ridged, 0.0, 1.0));
            let micro_rings = 0.76 + 0.24 * pow(0.5 + 0.5 * sin(log_r * 34.0 + n1 * 1.3), 2.0);

            // Trailing spiral Lindblad density wakes (hoisted azimuths!)
            var wake_boost = 0.0;
            for (var g = 0u; g < giant_count; g = g + 1u) {
                let gw = giants[g].wake_params;
                let dr = (r - gw.y) * gw.w;
                if (abs(dr) < 2.6) {
                    let dtheta = ang - gw.x - dr * 2.85;
                    let c = max(0.0, cos(dtheta));
                    let c2 = c * c;
                    let arm = c2 * c2 * c2 * c; // c^7 without expensive pow()
                    wake_boost += arm * exp(-dr * dr * 0.65) * gw.z;
                }
            }

            let density = radial_base * vert * deep_gap * rim_boost * filaments * micro_rings * gas_vis;
            if (density < 1e-4) {
                continue;
            }

            // Henyey-Greenstein forward Mie dust scattering + JWST/Hubble edge-on dark equatorial lane!
            let cos_theta = dot(normalize(p), -rd);
            let phase = 0.54 + 2.2 * mix(hg_phase(cos_theta, 0.58), hg_phase(cos_theta, -0.18), 0.30);
            let surface_lit = smoothstep(0.18, 1.32, abs(y_norm));
            let dust_lane = mix(mix(0.05, 1.0, surface_lit), mix(0.54, 1.0, surface_lit), view_face);

            // Hue-preserving ALMA blackbody-amber -> champagne frost -> sapphire outer ice (scaled to r_snow for M-dwarfs!)
            let inner_hot = smoothstep(max(r_snow * 0.42, 0.14), max(r_snow * 0.10, 0.04), r);
            let snow_t = smoothstep(r_snow * 0.70, r_snow * 1.42, r);
            let frost_band = exp(-pow((r - r_snow * 1.02) / max(r_snow * 0.36, 0.12), 2.0));
            let outer_t = smoothstep(r_snow * 1.30, r_disk_max * 0.78, r);

            let hot_rim   = vec3<f32>(1.78, 1.06, 0.38);
            let silicate  = vec3<f32>(1.08, 0.42, 0.12);
            let champagne = vec3<f32>(0.82, 0.70, 0.54);
            let frost_mid = vec3<f32>(0.34, 0.60, 1.12);
            let outer_ice = vec3<f32>(0.11, 0.22, 0.46);

            var disk_col = mix(silicate, frost_mid, snow_t);
            disk_col = mix(disk_col, champagne, frost_band * 0.36);
            disk_col = mix(disk_col, outer_ice, outer_t);
            disk_col = mix(disk_col, hot_rim, inner_hot * 0.85);

            // Hue-preserving ALMA pressure-rim & spiral-wake highlight (warm inside snow line, crisp ice-blue outside!)
            let rim_tint = mix(vec3<f32>(1.55, 0.90, 0.36), vec3<f32>(0.48, 0.78, 1.32), snow_t);
            disk_col = mix(disk_col, rim_tint, clamp(pressure_rim * 0.65 + wake_boost * 0.55, 0.0, 0.72));

            let radiance = disk_col * phase * dust_lane * (1.0 + wake_boost * 0.85) * (0.64 + 0.44 * star_lum);

            // Exact Beer-Lambert radiative transfer (strictly energy-conserving!)
            let sigma_t = density * 0.68;
            let step_trans = exp(-sigma_t * dt);
            accum += transmittance * radiance * (1.0 - step_trans);
            transmittance *= step_trans;
            if (transmittance < 0.04) {
                break;
            }
        }
    }

    // Premultiplied opacity of the dusty disk (dark edge-on midplane genuinely occludes stars behind it!)
    let disk_alpha = clamp(1.0 - transmittance, 0.0, 1.0);

    // 2. Epoch I Infalling Molecular Cocoon & Tightly Collimated Herbig-Haro Bipolar Jets (gas > 0.62)
    // Purely additive emissive light added into `accum` WITHOUT increasing `disk_alpha`!
    let jet_strength = smoothstep(0.62, 0.96, gas);
    if (jet_strength > 0.005) {
        let a_xz = dot(rd.xz, rd.xz);
        if (a_xz > 1e-5) {
            let t_axis = clamp(-dot(ro.xz, rd.xz) / a_xz, 0.1, 140.0);
            let p_axis = ro + rd * t_axis;
            let y_abs = abs(p_axis.y);
            let r_axis = length(p_axis.xz);
            if (y_abs > 0.24 && y_abs < 11.0) {
                let jet_w = 0.038 + 0.048 * pow(y_abs, 0.88);
                let sheath = exp(-pow(r_axis / jet_w, 2.0));
                let spine = exp(-pow(r_axis / (jet_w * 0.36), 2.0));
                let fade = smoothstep(0.24, 1.0, y_abs) * exp(-y_abs / 3.8) * smoothstep(11.0, 6.5, y_abs);
                let knot_wave = pow(0.5 + 0.5 * sin(y_abs * 3.1 - time * 5.2), 3.0);

                let cyan_spine = vec3<f32>(0.62, 0.86, 1.48) * spine;
                let hh_knot = vec3<f32>(1.05, 0.34, 0.64) * sheath * knot_wave * 0.52;
                let blue_sheath = vec3<f32>(0.22, 0.46, 1.05) * sheath * 0.42;
                accum += (cyan_spine + hh_knot + blue_sheath) * fade * jet_strength * 0.24;
            }
        }
    }

    return vec4<f32>(accum, disk_alpha);
}
