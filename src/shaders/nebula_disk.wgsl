// Physically based volumetric 3D protoplanetary disk rendered at HALF-RES HDR into a
// premultiplied-alpha buffer, then composited cleanly onto the full-res scene:
// - Exact Beer-Lambert energy-conserving radiative transfer (zero 3.3x fog blowout!)
// - Henyey-Greenstein Mie forward scattering + self-shadowed JWST/Hubble edge-on dark dust lane
// - Hue-preserving ALMA blackbody-amber / velvet-sapphire palette (zero chalky white cancellation!)
// - Tight flared-envelope raymarch (28-40 adaptive steps + IGN dither) with 3D vertically stratified
//   turbulence (eliminates 2D vertical wing curtains and radial moiré!)
// - Live 1D DiskGrid Sigma_g_eff + crisp pressure-bump dust rings + hoisted spiral wakes
// - Epoch I tightly collimated Herbig-Haro plasma jets & Epoch IV inside-out clearing cavity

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
    // Up to 3 active stars (xyz = pos AU, w = visual radius)
    star_pos_rad: array<vec4<f32>, 3>,
    // Matching linear RGB + effective luminosity
    star_col_lum: array<vec4<f32>, 3>,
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

// Fast 2-octave smooth value-noise FBM (8 hashes instead of 12, zero high-frequency moiré aliasing)
fn fbm2_fast(p_in: vec2<f32>) -> f32 {
    let n0 = noise2(p_in);
    let n1 = noise2(p_in * 2.03 + vec2<f32>(7.3, 13.1));
    return n0 * 0.667 + n1 * 0.333;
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

    // 1. Raymarch flared 3D protoplanetary disk inside a tight ray-adaptive vertical envelope!
    // Concentrates samples inside the actual flared gas instead of marching through empty vacuum.
    let r_in_disk = max(scene.flags.y, 0.015);
    let r_out_disk = max(scene.flags.z, r_in_disk + 1.0);
    let ln_r_in = log(r_in_disk);
    let inv_ln_span_127 = 127.0 / max(log(r_out_disk) - ln_r_in, 1e-4);

    let y_ceil = clamp(3.15 * 0.056 * pow(max(r_disk_max, 1.0), 1.22), 1.6, 5.2);
    var bounds = intersect_cylinder_slab(ro, rd, r_disk_max, y_ceil);
    if (bounds.y > bounds.x) {
        let view_face = abs(rd.y); // 0 = edge-on dark dust lane, 1 = top-down
        // Tighten slab height to the flared disk envelope at the ray's midplane crossing for oblique/top-down views
        if (view_face > 0.14) {
            let t_mid = clamp(-ro.y / rd.y, bounds.x, bounds.y);
            let p_mid = ro + rd * t_mid;
            let r_mid = length(p_mid.xz);
            let h_mid = 0.056 * pow(max(r_mid, 0.4), 1.22);
            let r_env = min(r_mid + 2.4 * h_mid / view_face, r_disk_max);
            let y_flared = clamp(3.15 * 0.056 * pow(max(r_env, 0.4), 1.22) + 0.16, 0.34, y_ceil);
            let y_tight = mix(y_ceil, y_flared, smoothstep(0.14, 0.28, view_face));
            let ty1 = (-y_tight - ro.y) / rd.y;
            let ty2 = (y_tight - ro.y) / rd.y;
            bounds.x = max(bounds.x, min(ty1, ty2));
            bounds.y = min(bounds.y, max(ty1, ty2));
        }
    }
    if (bounds.y > bounds.x) {
        let steps = select(i32(clamp(scene.camera_up.w, 24.0, 48.0)), 40, scene.camera_up.w < 1.0);
        let t_span = min(bounds.y - bounds.x, 56.0);
        let dt = t_span / f32(steps);
        // Subtle per-frame temporal phase rotation on IGN eliminates static half-res stipple lock
        let jitter = fract(ign(in.pos.xy) + fract(time * 0.618034)) * dt;
        let view_face = abs(rd.y);
        let star_rgb = scene.star_color_rad.rgb;
        // Blend host-star spectral tint into scattered disk light (warm mahogany for M-dwarfs, ivory-steel for G-stars, silver-blue for A-stars!)
        let scatter_star = mix(vec3<f32>(1.0), star_rgb, 0.72);

        // Anchor inner dust cavity to the live 1450 K silicate sublimation front, expanding outward
        // during Epoch IV inside-out photoevaporation (zero harsh artificial ring near the star!)
        let r_sub = max(scene.camera_right.w, max(r_in_disk * 1.5, 0.045));
        let r_clear = mix(r_sub * 0.78, max(r_snow * 2.4, 0.8), pow(clamp((0.26 - gas) / 0.26, 0.0, 1.0), 1.65));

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

            // Flared scale height H(r) with energy-conserving vertical thickness filter
            let h = 0.056 * pow(r, 1.22);
            let h_eff = max(h, dt * 0.34 * view_face);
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

            // Broad, natural inner feather into the dust-free cavity + strictly ascending outer taper
            let inner_edge = smoothstep(r_clear * 0.55, r_clear * 2.15 + 0.04 * max(r_snow, 0.2), r);
            let outer_edge = exp(-pow(r / (r_disk_max * 0.62), 1.50))
                * (1.0 - smoothstep(r_disk_max * 0.72, r_disk_max, r));
            let radial_base = inner_edge * outer_edge * pow(sigma_eff + 0.004, 0.62) * pow(r + 0.45, -0.56);

            // Sharp ALMA dark gaps & pressure-bump rims
            let deep_gap = pow(gap, 1.75);
            let rim_boost = 1.0 + pressure_rim * 1.45;

            // True 3D vertically stratified Keplerian spiral turbulence (right-handed +Y prograde shear):
            // Settled midplane holds delicate spiral filaments while flared upper/lower scattering haze
            // is smooth and vertically sheared — completely eliminating 2D vertical wing curtains!
            let y_strat = exp(-0.48 * y_norm * y_norm);
            let ang = atan2(p.z, p.x);
            let log_r = log(r + 0.22);
            let omega = 0.55 / pow(r + 0.3, 1.15);
            let spiral_phase = ang + time * omega - 3.8 * log_r;
            let uv_a = vec2<f32>(cos(spiral_phase), sin(spiral_phase)) * (1.25 + 0.58 * log_r);
            let y_shift = vec2<f32>(y_norm * 0.58, -y_norm * 0.44);
            let n1 = fbm2_fast(uv_a + vec2<f32>(log_r * 2.8, 0.0) + y_shift * 0.45);
            let n2 = noise2(uv_a * 1.85 + vec2<f32>(n1 * 1.15, -log_r * 1.4) + y_shift);
            let swirl = 0.58 * n1 + 0.42 * n2;
            let filaments = mix(1.0, mix(0.58, 1.34, swirl), 0.30 + 0.70 * y_strat);

            // Strictly ascending WGSL/Metal-safe Nyquist filter for gentle midplane radial ripples (zero moiré!)
            let ring_wavelength = r * 0.66;
            let ring_aa = smoothstep(dt * 2.6, dt * 5.6, ring_wavelength) * y_strat;
            let micro_rings = mix(1.0, 0.93 + 0.07 * sin(log_r * 9.5 + n1 * 1.3), ring_aa);

            // Trailing spiral Lindblad density wakes (hoisted azimuths!)
            var wake_boost = 0.0;
            var wake_contrast = 0.0;
            for (var g = 0u; g < giant_count; g = g + 1u) {
                let gw = giants[g].wake_params;
                let dr = (r - gw.y) * gw.w;
                if (abs(dr) < 2.6) {
                    let bend = dr * (0.82 + 1.36 * min(abs(dr), 1.6));
                    let dtheta = ang - gw.x - bend;
                    let c = max(0.0, cos(dtheta));
                    let c2 = c * c;
                    let arm = c2 * c2 * c2 * c; // c^7 without expensive pow()
                    let weight = exp(-dr * dr * 0.75) * gw.z * smoothstep(1.3 * dt, 4.0 * dt, gw.y);
                    let crest = arm * arm;
                    wake_boost += crest * weight;
                    wake_contrast += (0.65 * crest - 0.38 * c2) * weight;
                }
            }

            let density = radial_base * vert * deep_gap * rim_boost * filaments * micro_rings * gas_vis * clamp(1.0 + wake_contrast, 0.64, 1.45);
            if (density < 1e-4) {
                continue;
            }

            // Henyey-Greenstein Mie forward dust scattering + physical 3D flared-surface skin vs shadowed midplane (HH 30 / IM Lup)!
            let cos_theta = dot(normalize(p), -rd);
            let phase = 0.50 + 2.35 * mix(hg_phase(cos_theta, 0.62), hg_phase(cos_theta, -0.15), 0.26);
            let abs_y = abs(y_norm);
            let surface_lit = smoothstep(0.28, 1.42, abs_y);
            // Flared upper & lower disk surfaces intercept direct grazing starlight; inner dense midplane self-shadows!
            let rim_grazing = exp(-pow((abs_y - 1.28) / 0.62, 2.0)) * 0.42;
            let dust_lane = mix(mix(0.035, 1.08, surface_lit), mix(0.50, 1.04, surface_lit), view_face) + rim_grazing * (1.0 - view_face * 0.55);

            // Physically grounded thermal + scattered-light disk palette (all smoothstep bounds strictly ascending!)
            let hot_lo = max(r_clear * 0.95, 0.05);
            let hot_hi = max(r_snow * 0.48, hot_lo + 0.08);
            let inner_hot = 1.0 - smoothstep(hot_lo, hot_hi, r);
            let snow_t = smoothstep(r_snow * 0.68, max(r_snow * 1.45, r_snow * 0.68 + 0.05), r);
            let frost_band = exp(-pow((r - r_snow * 1.02) / max(r_snow * 0.34, 0.12), 2.0));
            let outer_lo = r_snow * 1.28;
            let outer_hi = max(r_disk_max * 0.78, outer_lo + 0.5);
            let outer_t = smoothstep(outer_lo, outer_hi, r);

            let hot_rim   = vec3<f32>(1.28, 0.70, 0.28);
            let silicate  = vec3<f32>(0.96, 0.46, 0.18) * mix(vec3<f32>(1.0), scatter_star, 0.45);
            let champagne = vec3<f32>(0.88, 0.78, 0.62) * scatter_star;
            // Outer scattered dust: natural warm-taupe/champagne icy midplane + subtle Rayleigh blue-silver on illuminated upper skin!
            let frost_mid_core = vec3<f32>(0.48, 0.56, 0.74) * scatter_star;
            let frost_mid_skin = vec3<f32>(0.38, 0.62, 0.98) * scatter_star;
            let frost_mid = mix(frost_mid_core, frost_mid_skin, surface_lit * 0.75);
            let outer_ice = vec3<f32>(0.15, 0.22, 0.38) * scatter_star;

            var disk_col = mix(silicate, frost_mid, snow_t);
            disk_col = mix(disk_col, champagne, frost_band * 0.42);
            disk_col = mix(disk_col, outer_ice, outer_t);
            disk_col = mix(disk_col, hot_rim, inner_hot * 0.48);

            // ALMA millimeter-dust pressure-trap rims & Lindblad spiral-wake highlights (warm gold inside snow line, crisp frost-ivory outside!)
            let rim_tint = mix(vec3<f32>(1.52, 0.92, 0.40), vec3<f32>(0.72, 0.86, 1.12) * scatter_star, snow_t);
            disk_col = mix(disk_col, rim_tint, clamp(pressure_rim * 0.68 + wake_boost * 0.52, 0.0, 0.74));

            let radiance = disk_col * phase * dust_lane * (1.0 + wake_boost * 0.82) * (0.64 + 0.42 * star_lum);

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
    // Scaled smoothly to host star / disk size so cool M-dwarfs have delicate gossamer jets (JWST HH 211 look!)
    let jet_strength = smoothstep(0.62, 0.96, gas);
    if (jet_strength > 0.005) {
        let a_xz = dot(rd.xz, rd.xz);
        if (a_xz > 1e-5) {
            let t_axis = clamp(-dot(ro.xz, rd.xz) / a_xz, 0.1, 140.0);
            let p_axis = ro + rd * t_axis;
            let y_abs = abs(p_axis.y);
            let r_axis = length(p_axis.xz);
            let jet_scale = clamp(r_disk_max / 18.0, 0.20, 1.0);
            let y_min_j = 0.22 * jet_scale;
            let y_max_j = 10.5 * jet_scale;
            if (y_abs > y_min_j && y_abs < y_max_j) {
                let y_n = y_abs / jet_scale;
                let jet_w = (0.028 + 0.032 * pow(y_n, 0.86)) * jet_scale;
                let sheath = exp(-pow(r_axis / jet_w, 2.0));
                let spine = exp(-pow(r_axis / (jet_w * 0.42), 2.0));
                let fade = smoothstep(y_min_j, max(0.95 * jet_scale, y_min_j + 0.05), y_abs)
                    * exp(-y_n / 3.6)
                    * (1.0 - smoothstep(6.2 * jet_scale, max(y_max_j, 6.2 * jet_scale + 0.1), y_abs));
                let knot_wave = pow(0.5 + 0.5 * sin(y_n * 3.1 - time * 5.2), 3.2);

                let cyan_spine = vec3<f32>(0.58, 0.82, 1.35) * spine;
                let hh_knot = vec3<f32>(1.15, 0.32, 0.56) * sheath * knot_wave * 0.55;
                let blue_sheath = vec3<f32>(0.22, 0.42, 0.92) * sheath * 0.32;
                accum += (cyan_spine + hh_knot + blue_sheath) * fade * jet_strength * 0.11 * (0.55 + 0.45 * jet_scale);
            }
        }
    }

    return vec4<f32>(accum, disk_alpha);
}
