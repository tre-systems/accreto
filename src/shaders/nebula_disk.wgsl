// Half-resolution volumetric disk. Sample in a flattened distance metric to
// resolve the midplane and the inner cavity even at grazing angles. Integrate
// premultiplied scattered light and extinction over each world-space interval.

struct GiantWake {
    // x = planet_azimuth_rad, y = radius_au, z = mass_weight, w = inv_width
    wake_params: vec4<f32>,
};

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

struct DiskSample {
    gas: vec4<f32>,
    dust: vec4<f32>,
};

fn sample_disk_pre(r_au: f32, r_in: f32, r_out: f32, ln_r_in: f32, inv_ln_span_127: f32) -> DiskSample {
    let rc = clamp(r_au, r_in, r_out);
    let u = (log(rc) - ln_r_in) * inv_ln_span_127;
    let i0 = min(u32(floor(u)), 126u);
    let frac = u - f32(i0);
    return DiskSample(mix(disk_bins[i0], disk_bins[i0 + 1u], frac),
        mix(disk_bins[i0 + 128u], disk_bins[i0 + 129u], frac));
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

// Two octaves of smooth value noise.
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
    var t_min = 0.001;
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
    let flow = show_nebula > 2.5;
    let millimeter = show_nebula > 1.5 && !flow;
    if (show_nebula < 0.5 || gas < 0.004) {
        return vec4<f32>(0.0);
    }

    // Construct directions without subtracting the camera translation at the far plane.
    let slope = in.ndc * scene.viewport.zw;
    let ro = scene.camera_pos.xyz;
    let rd = normalize(scene.camera_forward.xyz
        + scene.camera_right.xyz * slope.x + scene.camera_up.xyz * slope.y);

    let time = scene.time_and_disk.x;
    let r_snow = scene.time_and_disk.w;
    // In continuum mode the outer dust maximum can be beyond the
    // scattered-light field. Trace the entire simulated radial grid.
    let r_disk_max = select(min(scene.flags.z * 0.58, 28.5), scene.flags.z, millimeter);
    let giant_count = u32(scene.flags.w);
    let gas_vis = pow(gas, 0.65);

    var accum = vec3<f32>(0.0);
    var transmittance = 1.0;

    let r_in_disk = max(scene.flags.y, 0.015);
    let r_out_disk = max(scene.flags.z, r_in_disk + 1.0);
    let ln_r_in = log(r_in_disk);
    let inv_ln_span_127 = 127.0 / max(log(r_out_disk) - ln_r_in, 1e-4);

    let y_ceil = clamp(3.15 * 0.056 * pow(max(r_disk_max, 1.0), 1.22), 1.6, 5.2);
    let bounds = intersect_cylinder_slab(ro, rd, r_disk_max, y_ceil);
    if (bounds.y > bounds.x) {
        let steps = i32(clamp(scene.camera_up.w, 24.0, 48.0)) * select(1, 2, millimeter);
        let view_face = abs(rd.y);
        let pixel_angle = 4.0 * scene.viewport.w / scene.viewport.y;

        // A uniform step in s = asinh((t - pivot) / scale) gives short
        // intervals near the star and disk plane, longer ones in diffuse gas.
        // The vertical stretch approximates the disk's aspect ratio.
        let stretch = vec3<f32>(1.0, 14.0, 1.0);
        let origin = ro * stretch;
        let dir = rd * stretch;
        let inv_speed = inverseSqrt(dot(dir, dir));
        let pivot = -dot(origin, dir) * inv_speed * inv_speed;
        let scale = max(length(origin + pivot * dir), r_in_disk) * inv_speed;
        let limits = (bounds - pivot) / scale;
        let s = sign(limits) * asinh(abs(limits));
        let ds = (s.y - s.x) / f32(steps);
        var front = bounds.x;
        // Anchor inner dust cavity to the live 1450 K silicate sublimation front, expanding outward
        // during Epoch IV inside-out photoevaporation (zero harsh artificial ring near the star!)
        let r_sub = max(scene.camera_right.w, max(r_in_disk * 1.5, 0.045));
        let r_clear = mix(r_sub * 0.78, max(r_snow * 2.4, 0.8), pow(clamp((0.26 - gas) / 0.26, 0.0, 1.0), 1.65));

        for (var i = 0; i < steps; i = i + 1) {
            let back = pivot + scale * sinh(s.x + f32(i + 1) * ds);
            let dt = max(back - front, 0.0);
            let t = 0.5 * (front + back);
            front = back;
            let p = ro + rd * t;
            let r = length(p.xz);
            if (r < r_clear * 0.55 || r > r_disk_max) {
                continue;
            }

            let bin = sample_disk_pre(r, r_in_disk, r_out_disk, ln_r_in, inv_ln_span_127);
            let sigma_eff = bin.gas.x;
            let pressure_rim = bin.gas.y;
            let pixel = t * pixel_angle;
            let h = max(bin.dust.x, 0.008) * r;
            // Convolve the vertical profiles with the sampling interval. Keep
            // their columns constant as the settled layer becomes subpixel.
            let blur = max(dt * view_face, pixel) * 0.34;
            let h_eff = length(vec2<f32>(h, blur));
            let y_norm = p.y / h_eff;
            if ((!millimeter && sigma_eff < 1e-4) || abs(y_norm) > 4.5) {
                continue;
            }
            let h_peb = length(vec2<f32>(h * bin.dust.z, blur));
            let y_peb = p.y / h_peb;
            let settled = exp(-0.5 * y_peb * y_peb) * h / h_peb;
            let mixed = exp(-0.5 * y_norm * y_norm) * h / h_eff;
            let haze = exp(-0.22 * y_norm * y_norm) * h / h_eff;
            let pebble_weight = 0.30 * bin.dust.y / max(bin.dust.y + sigma_eff, 0.0001);
            let vert = mix(0.91 * mixed + 0.06 * haze, settled, pebble_weight);

            // Broad, natural inner feather into the dust-free cavity + strictly ascending outer taper
            let inner_edge = smoothstep(r_clear * 0.55, r_clear * 2.15 + 0.04 * max(r_snow, 0.2), r);
            let outer_edge = exp(-pow(r / (r_disk_max * 0.62), 1.50))
                * (1.0 - smoothstep(r_disk_max * 0.72, r_disk_max, r));
            if (millimeter) {
                // 1.3 mm continuum proxy. The normalized pebble column sets
                // optical depth. h nu/k = 11.07 K at this wavelength. No
                // scattered-light palette, jets or procedural eddies here.
                // Average the radial footprint on grazing rays. Use smooth
                // transitions as individual cells become resolvable.
                let dr = max(pixel, abs(dot(p.xz, rd.xz)) * dt / max(r, 0.001));
                let broad = smoothstep(0.55, 1.7, dr * inv_ln_span_127 / max(r, 0.001));
                var column = bin.dust.y;
                if (broad > 0.001) {
                    let offset = min(0.35 * dr, 0.4 * r);
                    let inside = sample_disk_pre(r - offset, r_in_disk, r_out_disk, ln_r_in, inv_ln_span_127);
                    let outside = sample_disk_pre(r + offset, r_in_disk, r_out_disk, ln_r_in, inv_ln_span_127);
                    column = mix(column, 0.5 * (inside.dust.y + outside.dust.y), broad * 0.66);
                }
                let window = 1.0 - smoothstep(0.90 * r_disk_max, r_disk_max, r);
                let optical_depth = column * settled * dt / max(h, 1e-5)
                    * inner_edge * window * 0.38;
                let transmission = exp(-optical_depth);
                let planck = 1.0 / (exp(11.07 / max(bin.dust.w, 3.0)) - 1.0);
                let signal = planck / (planck + 19.0);
                let color = mix(vec3<f32>(0.16, 0.28, 0.56), vec3<f32>(1.15, 0.75, 0.44), signal);
                accum += transmittance * color * (1.0 - transmission) * signal;
                transmittance *= transmission;
                if (transmittance < 0.04) { break; }
                continue;
            }
            let radial_base = inner_edge * outer_edge * pow(sigma_eff + 0.004, 0.62) * pow(r + 0.45, -0.56);

            // sigma_eff already contains the gap carved by the planet.
            let rim_boost = 1.0 + pressure_rim * (0.38 + pebble_weight);
            // A bounded shearing wave preserves a coherent outer eddy field
            // even after long sessions, without winding into subpixel spirals.
            let y_strat = exp(-0.48 * y_norm * y_norm);
            let ang = atan2(p.z, p.x);
            let log_r = log(r + 0.22);
            let eddy = time * 0.16 - 1.8 * log_r;
            let spiral_phase = ang + 0.085 * time - 3.8 * log_r + 0.48 * sin(eddy);
            let uv_a = vec2<f32>(cos(spiral_phase), sin(spiral_phase)) * (1.25 + 0.58 * log_r);
            let y_shift = vec2<f32>(y_norm * 0.58, -y_norm * 0.44);
            let n1 = fbm2_fast(uv_a + vec2<f32>(log_r * 2.8, 0.0) + y_shift * 0.45);
            let n2 = noise2(uv_a * 1.85 + vec2<f32>(n1 * 1.15, -log_r * 1.4) + y_shift);
            let footprint = max(pixel, dt * length(rd.xz));
            // A tangential ray spans much less radial structure than a
            // radial ray. Resolve broad eddies even at shallow inclinations.
            let radial_span = abs(dot(rd.xz, p.xz)) / max(r, 0.01);
            let phase_span = max(pixel * 4.66, dt * (1.0 + radial_span * 3.66)) / (r + 0.22);
            let cells = phase_span * (1.25 + 0.58 * log_r);
            let fine = 1.0 - smoothstep(0.18, 0.55, cells);
            let coarse = 1.0 - smoothstep(0.45, 1.1, cells);
            let broad = noise2(uv_a * 0.54 + vec2<f32>(log_r, -0.6 * log_r) + y_shift * 0.10);
            let swirl = mix(0.5, mix(n1, n2, 0.48 * fine), coarse);
            // Narrow streaks follow the shear only when the ray resolves
            // them. More settled material adds contrast in the cold disk.
            let resolve = 1.0 - smoothstep(0.075, 0.27, cells);
            var streak = 0.0;
            if (resolve > 0.0) {
                let filament_uv = uv_a * 3.1 + vec2<f32>(7.3 * log_r, 1.8 * n1) + y_shift;
                streak = (noise2(filament_uv) - 0.5) * resolve * (0.28 + pebble_weight);
            }
            let filaments = clamp(1.0 + streak + (swirl - 0.5) * (1.12 + y_strat)
                + (broad - 0.5) * 0.78 * (1.0 - smoothstep(0.64, 1.85, cells)), 0.32, 1.8);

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
                    let weight = exp(-dr * dr * 0.75) * gw.z * smoothstep(1.3 * footprint, 4.0 * footprint, gw.y);
                    // The wake is sharper at its leading compression.
                    let crest = arm * arm * (1.0 + 0.48 * sin(dtheta) * sign(dr) * coarse);
                    wake_boost += crest * weight;
                    wake_contrast += (0.65 * crest - 0.38 * c2) * weight;
                }
            }

            // The grid supplies a surface density. Normalize the column by
            // H before integration so cooler, thinner gas stays visible.
            let column_scale = 0.084 * pow(r + 0.15, 0.25) / max(bin.dust.x, 0.012);
            let density = radial_base * column_scale * vert * rim_boost * filaments * gas_vis * clamp(1.0 + wake_contrast, 0.64, 1.45);
            if (density < 1e-4) {
                continue;
            }

            // Each star contributes from its own direction. Compress the
            // inverse-square response for the wide dynamic range of the disk.
            var scatter = vec3<f32>(0.0);
            var flux = 0.0;
            for (var j = 0u; j < 3u; j++) {
                let source = scene.star_col_lum[j];
                if (source.w <= 0.0) { break; }
                let ray = p - scene.star_pos_rad[j].xyz;
                let d2 = max(dot(ray, ray), 0.0001);
                let mu = dot(ray * inverseSqrt(d2), -rd);
                let phase = 0.50 + 2.35 * mix(hg_phase(mu, 0.62), hg_phase(mu, -0.15), 0.26);
                let weight = source.w / d2;
                scatter += mix(vec3<f32>(1.0), source.rgb, 0.64) * weight * phase;
                flux += weight;
            }
            scatter /= max(flux, 1e-8);
            let abs_y = abs(y_norm);
            let surface_lit = smoothstep(0.28, 1.42, abs_y);
            // Flared upper & lower disk surfaces intercept direct grazing starlight; inner dense midplane self-shadows!
            let rim_arg = (abs_y - 1.28) / 0.62;
            let rim_grazing = exp(-(rim_arg * rim_arg)) * 0.42;
            let illumination = mix(mix(0.018, 1.0, surface_lit), mix(0.56, 1.05, surface_lit), view_face)
                + rim_grazing * (1.0 - view_face * 0.55);
            // The settled component is strongly shadowed near the plane.
            // Grazing sight lines cross more of this column than polar ones.
            let lane = exp(-2.6 * y_norm * y_norm) * (1.0 - smoothstep(0.02, 0.32, view_face));
            let thickness = 1.0 - exp(-2.2 * sigma_eff);
            let shielding = thickness * exp(-0.72 * y_norm * y_norm);
            let dust_lane = illumination * (1.0 - lane * 0.93) * (1.0 - 0.31 * shielding);

            // Illustrative scattered-light palette, keyed to local temperature.
            let ice = 1.0 - smoothstep(125.0, 205.0, bin.dust.w);
            let hot = smoothstep(190.0, 580.0, bin.dust.w);
            let pearl = vec3<f32>(0.87, 0.76, 0.62);
            let frost = mix(vec3<f32>(0.41, 0.49, 0.69), vec3<f32>(0.32, 0.52, 0.84), surface_lit);
            var disk_col = mix(pearl, frost, ice);
            disk_col = mix(disk_col, vec3<f32>(1.21, 0.54, 0.22), hot);
            let rim_tint = mix(vec3<f32>(1.24, 0.88, 0.49), vec3<f32>(0.72, 0.83, 1.02), ice);
            disk_col = mix(disk_col, rim_tint, clamp(pressure_rim * 0.34 + wake_boost * 0.42, 0.0, 0.70));
            let exposure = clamp(pow(flux * 24.0, 0.10), 0.48, 1.25);
            let radiance = disk_col * scatter * dust_lane * (1.0 + wake_boost * 0.56) * exposure
                * mix(0.68, 1.0, smoothstep(0.0, 0.30, view_face));

            // Beer-Lambert extinction across this interval.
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
    let jet_strength = select(smoothstep(0.62, 0.96, gas), 0.0, millimeter);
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
                let sheath_arg = r_axis / jet_w;
                let sheath = exp(-(sheath_arg * sheath_arg));
                let spine_arg = r_axis / (jet_w * 0.42);
                let spine = exp(-(spine_arg * spine_arg));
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

    // Compress the large dynamic range of a cool optically thin disk
    // without colouring empty pixels or changing foreground transmission.
    if (millimeter) {
        let luma = dot(accum, vec3<f32>(0.213, 0.715, 0.072));
        accum *= 4.5 / (1.0 + 4.0 * luma);
    }
    // A single midplane sample, independent of the volumetric ray steps.
    // The moving strokes encode direction. Only their intensity encodes
    // transport rate, so slow outward drift stays legible at every speed.
    if (flow && abs(rd.y) > 0.025 && ro.y * rd.y < 0.0) {
        let p = ro.xz - rd.xz * (ro.y / rd.y);
        let r = max(length(p), 0.0001);
        let cell = (log(r) - ln_r_in) * inv_ln_span_127;
        if (cell >= 0.5 && cell <= 126.5) {
            let k = u32(floor(cell - 0.5));
            let face = mix(disk_bins[256u + k].x, disk_bins[257u + k].x, fract(cell - 0.5));
            let trap = disk_bins[256u + u32(round(cell))].y;
            let clock = disk_bins[260u].z;
            let theta = atan2(p.y, p.x);
            let lanes = theta * 11.459156 + log(r) * 8.5;
            let lane = abs(fract(lanes) - 0.5);
            let seed = hash21(vec2<f32>((floor(lanes) + 144.0) % 72.0, 4.1));
            let phase = fract(clock * (0.55 + seed * 0.48) - sign(face) * cell * 0.21 + seed * 8.7);
            let level = clamp(log(1.0 + abs(face) * 1.8) * 0.21, 0.0, 1.0);
            let tint = select(vec3<f32>(0.12, 0.89, 1.6), vec3<f32>(1.75, 0.53, 0.1), face > 0.0);
            let px = max(0.02, 3.0 * scene.viewport.w * length(ro) * inv_ln_span_127 / (scene.viewport.y * r));
            let softness = clamp(px * 0.35, 0.04, 0.28);
            let stroke = (1.0 - smoothstep(0.0, softness + 0.075, lane))
                * exp(-phase * 13.0) * (1.0 - smoothstep(0.25, 1.4, px));
            var ink = tint * level * (0.009 + stroke * (0.42 + seed));
            let ring = abs(cell - round(cell));
            ink += vec3<f32>(1.6, 0.95, 0.22) * trap * exp(-ring / max(0.09, px));
            let snow = abs(log(r / max(r_snow, 0.001))) * inv_ln_span_127;
            let ice = min(log(1.0 + disk_bins[261u].z) * 0.25, 1.0);
            ink += vec3<f32>(0.42, 0.66, 1.35) * (0.62 * exp(-snow / max(0.075, px))
                + ice * exp(-snow * 0.72) * noise2(p * 6.0 + vec2<f32>(clock * 0.5)) * 0.42);
            let marker = abs(cell - disk_bins[260u].w - 0.5);
            ink += vec3<f32>(0.8) * exp(-marker / max(0.055, px)) * smoothstep(0.1, 0.3, fract(theta * 12.732395));
            for (var i = 0u; i < 4u; i += 1u) {
                let planet = disk_bins[256u + i].zw;
                let d = p - planet;
                let u = length(d) * 1.55 / max(length(planet), 0.01);
                if (u < 0.16 && dot(planet, planet) > 0.0) {
                    let arm = sin(atan2(d.y, d.x) - theta + u * 13.0);
                    let pulse = exp(-fract(u * 13.0 + clock) * 3.2);
                    ink += vec3<f32>(1.15, 0.5, 0.24) * exp(-arm * arm * 13.0)
                        * (1.0 - smoothstep(0.06, 0.16, u)) * (0.45 + pulse);
                }
            }
            accum += ink * smoothstep(0.025, 0.22, abs(rd.y));
        }
    }
    return vec4<f32>(accum, disk_alpha) * smoothstep(0.004, 0.018, gas);
}
