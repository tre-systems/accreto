// Premultiplied-alpha analytic 3D raycast renderer for:
// - Central protostar (granulated photosphere + pure-additive corona + 4-point diffraction glints)
// - Distance-LOD luminous starlit pebble glints for distant embryos (eliminates black peppercorns!)
// - Antialiased, tangent-bumped 3D worlds (Magma, Rocky, Ocean with clouds, Super-Earth, Sub-Neptune, Ice/Gas Giants)
// - Epoch-aware giant rings: warm spiral ALMA PDS 70c circumplanetary sub-disks -> cold backlit Cassini rings
// - Volumetric additive HDR giant-impact shockwave flash rings (kind == 10)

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

struct GpuPlanet {
    // xyz = world pos (AU), w = visual_radius (AU)
    pos_rad: vec4<f32>,
    // x = iron_frac, y = silicate_frac, z = water_frac, w = gas_frac
    comp: vec4<f32>,
    // x = temp_k, y = excess_heat_k, z = spin_angle, w = axial_tilt
    thermal_spin: vec4<f32>,
    // x = kind (0..8 = BodyKind, 9 = protostar, 10 = impact shockwave), y = seed/age_t, z = ring_strength/intensity, w = selected
    props: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(0) @binding(1) var<storage, read> planets: array<GpuPlanet>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) world_pos: vec3<f32>,
    @location(1) @interpolate(flat) instance_id: u32,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
) -> VsOut {
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let corner = quad[vi];
    let body = planets[ii];
    let center = body.pos_rad.xyz;
    let rad = body.pos_rad.w;
    let kind = body.props.x;
    let ring_s = body.props.z;

    var scale = 2.15;
    var cam_shift = 0.25;
    var billboard_center = center;
    var billboard_rad = rad;
    if (kind > 11.5) {
        // Close-in XUV atmospheric photoevaporation cometary tail streaming anti-stellar!
        let anti_star = body.comp.xyz;
        let tail_len = max(body.comp.w, rad * 2.4);
        billboard_center = center + anti_star * (tail_len * 0.44);
        billboard_rad = tail_len * 0.72;
        scale = 1.0;
        cam_shift = 0.0;
    } else if (kind > 10.5) {
        // 3D orbiting moon with analytic planetary eclipse shadow
        scale = 1.75;
        cam_shift = 0.15;
    } else if (kind > 9.5) {
        // Giant-impact 3D volumetric sheared vapor & molten debris plume billboard
        scale = 3.9;
        cam_shift = 0.0;
    } else if (kind > 8.5) {
        // Protostar / Passing Flyby Star photosphere + wide additive corona + 4-point diffraction spikes
        scale = 7.2;
        cam_shift = 0.30;
    } else if (abs(ring_s) > 0.05) {
        // Expanded for PDS 70c sub-disk / Saturn rings / molten synestia rings without clipping
        scale = 3.35;
        cam_shift = 0.45;
    } else if (kind < 1.5) {
        // Allow luminous embryo glint halo
        scale = 2.4;
        cam_shift = 0.15;
    }

    // Safe billboard basis (avoids NaN if to_cam is collinear with camera_up!)
    let to_cam = normalize(scene.camera_pos.xyz - billboard_center);
    var ref_up = scene.camera_up.xyz;
    if (abs(dot(to_cam, ref_up)) > 0.96) {
        ref_up = scene.camera_right.xyz;
    }
    let right = normalize(cross(ref_up, to_cam));
    let up = normalize(cross(to_cam, right));

    let quad_pos = billboard_center
        + (right * corner.x + up * corner.y) * (billboard_rad * scale)
        + to_cam * (billboard_rad * cam_shift);

    var out: VsOut;
    out.clip_pos = scene.view_proj * vec4<f32>(quad_pos, 1.0);
    out.world_pos = quad_pos;
    out.instance_id = ii;
    return out;
}

fn hash31(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn noise3(p: vec3<f32>) -> f32 {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let n000 = hash31(i + vec3<f32>(0.0, 0.0, 0.0));
    let n100 = hash31(i + vec3<f32>(1.0, 0.0, 0.0));
    let n010 = hash31(i + vec3<f32>(0.0, 1.0, 0.0));
    let n110 = hash31(i + vec3<f32>(1.0, 1.0, 0.0));
    let n001 = hash31(i + vec3<f32>(0.0, 0.0, 1.0));
    let n101 = hash31(i + vec3<f32>(1.0, 0.0, 1.0));
    let n011 = hash31(i + vec3<f32>(0.0, 1.0, 1.0));
    let n111 = hash31(i + vec3<f32>(1.0, 1.0, 1.0));
    return mix(
        mix(mix(n000, n100, u.x), mix(n010, n110, u.x), u.y),
        mix(mix(n001, n101, u.x), mix(n011, n111, u.x), u.y),
        u.z,
    );
}

fn fbm3_oct(p_in: vec3<f32>, octaves: i32) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < octaves; i = i + 1) {
        sum += amp * noise3(p);
        p = p * 2.05 + vec3<f32>(13.1, 7.7, 5.3);
        amp *= 0.5;
    }
    return sum;
}

fn rotate_y(v: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec3<f32>(v.x * c + v.z * s, v.y, -v.x * s + v.z * c);
}

fn rotate_x(v: vec3<f32>, a: f32) -> vec3<f32> {
    let c = cos(a);
    let s = sin(a);
    return vec3<f32>(v.x, v.y * c - v.z * s, v.y * s + v.z * c);
}

fn hg_phase(cos_t: f32, g: f32) -> f32 {
    let g2 = g * g;
    let d = max(1.0 + g2 - 2.0 * g * cos_t, 0.05);
    return (1.0 - g2) / (12.5663706 * d * sqrt(d));
}

// Analytic Planckian blackbody emission ramp for hot silicate impact plasma -> gold -> crimson ember
fn impact_blackbody(t_norm: f32) -> vec3<f32> {
    let t = clamp(t_norm, 0.0, 1.0);
    let c0 = vec3<f32>(0.20, 0.04, 0.01);
    let c1 = vec3<f32>(1.58, 0.25, 0.03);
    let c2 = vec3<f32>(2.85, 1.34, 0.34);
    let c3 = vec3<f32>(3.85, 4.15, 5.20);
    if (t < 0.33) {
        return mix(c0, c1, t / 0.33);
    }
    if (t < 0.72) {
        return mix(c1, c2, (t - 0.33) / 0.39);
    }
    return mix(c2, c3, (t - 0.72) / 0.28);
}

fn safe_norm3(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    if (l2 > 1.0e-8) {
        return v * inverseSqrt(l2);
    }
    return fallback;
}

// Premultiplied-alpha Porter-Duff "src OVER dst" helper
fn premul_over(src: vec4<f32>, dst: vec4<f32>) -> vec4<f32> {
    return src + dst * (1.0 - src.a);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let body = planets[in.instance_id];
    let center = body.pos_rad.xyz;
    let rad = body.pos_rad.w;
    let kind = body.props.x;
    let seed = body.props.y;
    let ring_s = body.props.z;
    let selected = body.props.w;
    let spin = body.thermal_spin.z;
    let tilt = body.thermal_spin.w;
    let time = scene.time_and_disk.x;
    let gas = scene.time_and_disk.z;

    let ro = scene.camera_pos.xyz;
    let rd = normalize(in.world_pos - ro);
    let oc = ro - center;

    let b = dot(oc, rd);
    let c = dot(oc, oc) - rad * rad;
    let disc = b * b - c;

    let t_closest = max(-b, 0.0);
    let p_closest = oc + rd * t_closest;
    let d_perp = length(p_closest);
    let r_norm = d_perp / max(rad, 1e-5);
    let fw = max(fwidth(r_norm), 0.0025);
    let sphere_aa = 1.0 - smoothstep(1.0 - fw * 1.15, 1.0 + fw * 0.45, r_norm);

    // === CASE -2: CLOSE-IN XUV PHOTOEVAPORATION COMETARY TAIL (kind == 12) ===
    // Luminous anti-stellar swept Lyman-alpha / metastable He I escape plume (WASP-69b / GJ 436b look!)
    if (kind > 11.5) {
        let anti_star = safe_norm3(body.comp.xyz, vec3<f32>(1.0, 0.0, 0.0));
        let tail_len = max(body.comp.w, rad * 2.4);
        let vel_dir = safe_norm3(body.thermal_spin.xyz, vec3<f32>(0.0, 0.0, 1.0));
        let temp_k = body.thermal_spin.w;
        let strength = clamp(ring_s, 0.0, 1.0);

        let v_trail_raw = -vel_dir - anti_star * dot(-vel_dir, anti_star);
        let v_trail = safe_norm3(v_trail_raw, vec3<f32>(0.0, 0.0, 1.0));

        let tail_mid = center + anti_star * (tail_len * 0.44);
        let r_box = tail_len * 0.60;
        let oc_t = ro - tail_mid;
        let b_t = dot(oc_t, rd);
        let c_t = dot(oc_t, oc_t) - r_box * r_box;
        let disc_t = b_t * b_t - c_t;
        if (disc_t <= 0.0) {
            discard;
        }
        let s_t = sqrt(disc_t);
        let t0 = max(-b_t - s_t, 0.01);
        let t1 = -b_t + s_t;
        if (t1 <= t0) {
            discard;
        }

        let hot_tint = smoothstep(700.0, 1450.0, temp_k);
        let tail_col_base = mix(vec3<f32>(0.42, 0.78, 1.48), vec3<f32>(0.96, 0.46, 0.94), hot_tint);
        let tail_col_core = mix(vec3<f32>(0.78, 0.94, 1.55), vec3<f32>(1.35, 0.74, 1.15), hot_tint);

        var accum_t = vec3<f32>(0.0);
        let steps_t = 10;
        let dt_t = (t1 - t0) / f32(steps_t);
        for (var st_i = 0; st_i < steps_t; st_i = st_i + 1) {
            let tc = t0 + (f32(st_i) + 0.5) * dt_t;
            let pw = ro + rd * tc;
            let dp = pw - center;
            let s_along = dot(dp, anti_star) / tail_len;
            if (s_along < -0.02 || s_along > 1.02) {
                continue;
            }
            let s_clamped = clamp(s_along, 0.0, 1.0);
            // Gentle Coriolis curvature trailing behind orbital motion
            let spine = center + anti_star * (s_clamped * tail_len) + v_trail * (s_clamped * s_clamped * tail_len * 0.30);
            let d_axis = length(pw - spine);
            let w_cone = rad * (0.95 + 1.55 * pow(s_clamped, 0.72));
            let r_cone = d_axis / max(w_cone, 1e-4);
            if (r_cone > 2.2) {
                continue;
            }

            let dist_planet = length(dp) / max(rad, 1e-4);
            let limb_mask = smoothstep(0.88, 1.42, dist_planet);
            let along_fade = smoothstep(0.0, 0.14, s_clamped) * pow(1.0 - s_clamped, 1.65);
            let radial_fall = exp(-r_cone * r_cone * 2.1);

            let flow_p = vec3<f32>(
                s_clamped * 4.8 - time * 2.2,
                dot(pw - spine, v_trail) / max(w_cone, 1e-4) * 2.0,
                seed * 13.7,
            );
            let wisps = 0.58 + 0.62 * fbm3_oct(flow_p, 2);
            let dens = limb_mask * along_fade * radial_fall * wisps * strength;
            let ds_t = dt_t / max(tail_len, 1e-4);
            let col_s = mix(tail_col_base, tail_col_core, exp(-r_cone * r_cone * 3.5) * (1.0 - s_clamped));
            accum_t += col_s * dens * ds_t * 1.45;
        }

        let t_perp = length(oc_t + rd * max(-b_t, 0.0)) / max(r_box, 1e-4);
        accum_t *= smoothstep(1.0, 0.65, t_perp);
        if (dot(accum_t, accum_t) < 1e-5) {
            discard;
        }
        return vec4<f32>(accum_t, 0.0);
    }

    // === CASE -1: 3D ORBITING MOON WITH ANALYTIC PLANETARY ECLIPSE SHADOW (kind == 11) ===
    if (kind > 10.5) {
        let moon_fade = clamp(ring_s, 0.0, 1.0);
        if (moon_fade < 0.005) {
            discard;
        }
        let cam_dist_m = max(length(oc), 0.02);
        let ang_rad_m = rad / cam_dist_m;
        let host_center = body.comp.xyz;
        let host_rad = max(body.comp.w, 1e-4);
        let comp_code = body.thermal_spin.x;

        // Soft analytic eclipse check from host planet
        let host_to_star = safe_norm3(-host_center, vec3<f32>(1.0, 0.0, 0.0));
        let rel_host = center - host_center;
        let along_h = dot(rel_host, host_to_star);
        var eclipse_far = 1.0;
        if (along_h < 0.0) {
            let perp_h = length(rel_host - host_to_star * along_h) / host_rad;
            eclipse_far = smoothstep(0.86, 1.14, perp_h);
        }

        if (ang_rad_m < 0.0024) {
            // Distant moon: delicate sunlit diamond speck (vanishes smoothly in eclipse!)
            let g_core = exp(-r_norm * r_norm * 4.2);
            let m_tint = select(
                select(vec3<f32>(0.88, 0.86, 0.84), vec3<f32>(1.0, 0.88, 0.44), comp_code > 0.5 && comp_code < 1.5),
                select(vec3<f32>(0.82, 0.94, 1.05), vec3<f32>(1.0, 0.78, 0.42), comp_code > 2.5),
                comp_code > 1.5,
            );
            let glint_m = m_tint * g_core * (0.12 + 0.68 * eclipse_far) * moon_fade;
            if (dot(glint_m, glint_m) < 1e-5) {
                discard;
            }
            return vec4<f32>(glint_m, 0.0);
        }

        if (disc < 0.0 || sphere_aa < 0.001) {
            discard;
        }
        let th_m = -b - sqrt(disc);
        if (th_m <= 0.0) {
            discard;
        }
        let hit_p = ro + rd * th_m;
        var n = normalize(hit_p - center);
        let light_dir = normalize(-hit_p);
        let view_dir = -rd;
        let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);
        let fresnel = pow(1.0 - ndotv, 3.0);

        let n_local = rotate_y(n, -spin);
        let seed_off = vec3<f32>(seed * 27.3, seed * 19.1, seed * 41.9);
        let octs_m = select(3, 2, ang_rad_m < 0.015);
        let base_n = fbm3_oct(n_local * 5.2 + seed_off, octs_m);
        let fine_n = fbm3_oct(n_local * 11.8 - seed_off, 2);

        var albedo = vec3<f32>(0.55, 0.53, 0.50);
        var emissive = vec3<f32>(0.0);
        var atmo_col = vec3<f32>(0.0);
        var atmo_s = 0.0;
        var spec_s = 0.05;

        if (comp_code > 2.5) {
            // Hazy Titan-like golden nitrogen-methane moon
            let lat = n_local.y;
            let bands = sin(lat * 8.0 + base_n * 2.2) * 0.5 + 0.5;
            albedo = mix(vec3<f32>(0.76, 0.54, 0.22), vec3<f32>(0.94, 0.78, 0.42), 0.35 + 0.50 * bands);
            let hood = smoothstep(0.68, 0.94, abs(lat));
            albedo = mix(albedo, vec3<f32>(0.48, 0.44, 0.36), hood * 0.40);
            atmo_col = vec3<f32>(0.55, 0.78, 1.0);
            atmo_s = 0.75;
        } else if (comp_code > 1.5) {
            // Europa / Enceladus fractured glacial ice moon with rusty tholin lineae
            let lineae = pow(1.0 - abs(fbm3_oct(n_local * 8.8 + seed_off, 2) * 2.0 - 1.0), 4.8);
            albedo = mix(vec3<f32>(0.68, 0.80, 0.92), vec3<f32>(0.94, 0.97, 1.0), smoothstep(0.28, 0.72, base_n));
            albedo = mix(albedo, vec3<f32>(0.62, 0.38, 0.26), lineae * 0.62);
            spec_s = 0.28;
            atmo_col = vec3<f32>(0.62, 0.86, 1.0);
            atmo_s = 0.22;
        } else if (comp_code > 0.5) {
            // Io-like tidally heated sulfur-volcanic moon with glowing calderas!
            let sulfur = mix(vec3<f32>(0.86, 0.74, 0.24), vec3<f32>(0.95, 0.90, 0.52), smoothstep(0.32, 0.72, base_n));
            let caldera = smoothstep(0.70, 0.86, fine_n);
            albedo = mix(sulfur, vec3<f32>(0.44, 0.22, 0.10), caldera * 0.75);
            let hotspot = smoothstep(0.80, 0.92, fine_n * base_n * 1.45);
            emissive = vec3<f32>(2.4, 0.65, 0.08) * hotspot * 1.1;
            atmo_col = vec3<f32>(1.0, 0.76, 0.34);
            atmo_s = 0.20;
        } else {
            // Cratered Lunar / Rocky Moon (bright highlands + dark basalt maria)
            let maria = smoothstep(0.42, 0.64, base_n);
            albedo = mix(vec3<f32>(0.24, 0.24, 0.26), vec3<f32>(0.68, 0.66, 0.63), maria) * (0.76 + 0.38 * fine_n);
            spec_s = 0.05;
        }

        // Exact per-pixel analytic eclipse shadow cast by host planet!
        let dp_host = hit_p - host_center;
        let along_p = dot(dp_host, light_dir);
        var eclipse = 1.0;
        if (along_p < 0.0) {
            let perp_p = length(dp_host - light_dir * along_p) / host_rad;
            eclipse = smoothstep(0.90, 1.10, perp_p);
        }

        let ndotl = dot(n, light_dir);
        let diff = smoothstep(-0.06, 0.94, ndotl) * eclipse;
        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 42.0) * spec_s * max(ndotl, 0.0) * eclipse;
        let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.42);
        // Subtle planetshine ambient + faint amber eclipse umbra refraction
        let umbra_tint = mix(vec3<f32>(0.055, 0.022, 0.015), vec3<f32>(0.045), eclipse);
        var m_col = albedo * (umbra_tint + star_tint * diff * 1.32) + star_tint * spec + emissive;
        m_col += atmo_col * fresnel * atmo_s * (0.16 + 0.84 * smoothstep(-0.2, 0.6, ndotl) * eclipse);
        let m_alpha = sphere_aa * moon_fade;
        return vec4<f32>(m_col * m_alpha, m_alpha);
    }

    // === CASE 0: 3D VOLUMETRIC DOMAIN-WARPED BLACKBODY GIANT-IMPACT PLUME (kind == 10) ===
    // Renders: (1) brief 6500 K blue-white contact flash + 4-point diffraction sparkle,
    // (2) 12-step 3D ridged FBM volumetric vapor & dust cloud shaped by collision regime
    // (Oblique Synestia + polar vapor jets vs Grazing Hit-and-Run curved molten tidal bridge),
    // cooling through Planckian blackbody (gold -> crimson) or icy cyan steam into starlit silicate dust!
    if (kind > 9.5) {
        let age_t = clamp(seed, 0.0, 1.0);
        let intensity = clamp(ring_s, 0.45, 2.6);
        let regime = floor(selected + 0.01);
        let seed_p = fract(selected) * 2.0;
        let b_param = clamp(body.comp.w, 0.0, 1.0);
        let ice_f = clamp(body.thermal_spin.w, 0.0, 1.0);

        // Orthonormal collision frame: u_ax = contact axis, v_sh = orbital shear tangent, w_n = plane normal
        let u_ax = safe_norm3(body.comp.xyz, vec3<f32>(1.0, 0.0, 0.0));
        let v_raw = body.thermal_spin.xyz - u_ax * dot(body.thermal_spin.xyz, u_ax);
        let v_sh = safe_norm3(v_raw, vec3<f32>(0.0, 0.0, 1.0));
        let w_n = safe_norm3(cross(u_ax, v_sh), vec3<f32>(0.0, 1.0, 0.0));

        // 1. Compact high-energy contact flash + delicate 4-point glint (age_t < 0.16)
        var accum = vec3<f32>(0.0);
        var transmittance = 1.0;
        let flash_t = pow(max(1.0 - age_t / 0.16, 0.0), 2.5);
        if (flash_t > 0.002) {
            let sx = dot(p_closest, scene.camera_right.xyz) / max(rad, 1e-5);
            let sy = dot(p_closest, scene.camera_up.xyz) / max(rad, 1e-5);
            let core = exp(-r_norm * r_norm * 22.0);
            let glint_h = exp(-abs(sy) * 22.0) * exp(-abs(sx) * 2.4);
            let glint_v = exp(-abs(sx) * 22.0) * exp(-abs(sy) * 2.4);
            let flash_col = mix(vec3<f32>(3.6, 3.8, 4.8), vec3<f32>(2.8, 3.9, 5.4), ice_f);
            accum += flash_col * (core * 1.45 + (glint_h + glint_v) * 0.42) * flash_t * intensity;
        }

        // 2. 12-step 3D volumetric raymarch through expanding anisotropic vapor & dust envelope
        let r_env = rad * (0.95 + 2.65 * pow(age_t, 0.56));
        let c_env = dot(oc, oc) - r_env * r_env;
        let disc_env = b * b - c_env;
        if (disc_env > 0.0) {
            let s_disc = sqrt(disc_env);
            let t0 = max(-b - s_disc, 0.02);
            let t1 = -b + s_disc;
            if (t1 > t0) {
                let steps = 12;
                let dt_s = (t1 - t0) / f32(steps);
                let star_dir = safe_norm3(-center, vec3<f32>(1.0, 0.0, 0.0));
                let star_phase = 0.35 + 1.65 * hg_phase(dot(star_dir, -rd), 0.42);
                let seed_vec = vec3<f32>(seed_p * 11.7, seed_p * 17.3, seed_p * 23.9);
                let fade_env = smoothstep(0.0, 0.06, age_t) * pow(1.0 - age_t, 1.35) * intensity;

                for (var s_i = 0; s_i < steps; s_i = s_i + 1) {
                    let t_cur = t0 + (f32(s_i) + 0.5) * dt_s;
                    let p_w = ro + rd * t_cur;
                    let q = (p_w - center) / max(r_env, 1e-4);

                    let qx = dot(q, u_ax);
                    let qy = dot(q, v_sh);
                    let qz = dot(q, w_n);

                    var q_aniso: vec3<f32>;
                    var polar_jet = 0.0;
                    if (regime > 1.5 && regime < 2.5) {
                        // Grazing Hit-and-Run: curved molten tidal bridge stretching along shear tangent!
                        let qy_c = (qy - 0.38 * qx * qx * (0.4 + age_t)) / (1.0 + 1.55 * age_t);
                        q_aniso = vec3<f32>(qx * 0.62, qy_c, qz * 2.35);
                    } else if (regime > 0.5 && regime < 1.5) {
                        // Oblique Giant / Synestia: oblate swirling vapor torus + sheared crescent!
                        let swirl = 1.65 * age_t / (0.35 + qx * qx + qy * qy);
                        let cs = cos(swirl);
                        let sn = sin(swirl);
                        let rx = qx * cs - qy * sn;
                        let ry = (qx * sn + qy * cs) / (1.0 + 1.15 * age_t);
                        q_aniso = vec3<f32>(rx, ry, qz * 2.05);
                        polar_jet = exp(-(qx * qx + qy * qy) * 14.0) * exp(-abs(qz) * 2.5) * (1.0 - age_t);
                    } else {
                        // Accretion / Erosive Shatter: expanding equatorial sheet + asymmetric lobes
                        let stretch = 1.0 + (0.65 + 0.55 * b_param) * age_t;
                        q_aniso = vec3<f32>(qx, qy / stretch, qz * 1.65);
                        polar_jet = exp(-(qx * qx + qy * qy) * 16.0) * exp(-abs(qz) * 2.8) * (1.0 - age_t) * 0.7;
                    }

                    let r_aniso = length(q_aniso);
                    if (r_aniso > 1.08 && polar_jet < 0.02) {
                        continue;
                    }

                    // 3D domain-warped billowing tendrils & ridged incandescent shock filaments
                    let sample_p = q_aniso * 3.1 + seed_vec - normalize(q_aniso + vec3<f32>(1e-4)) * (age_t * 1.45);
                    let n1 = fbm3_oct(sample_p, 3);
                    let ridged = pow(clamp(1.0 - abs(n1 * 2.0 - 1.0), 0.0, 1.0), 2.1);
                    let radial_fall = exp(-r_aniso * r_aniso * 2.95) * smoothstep(1.08, 0.35, r_aniso);
                    // Hollowing shell core as vapor expands outward!
                    let shell_mod = mix(1.0, smoothstep(0.08, 0.52, r_aniso) + 0.35, smoothstep(0.15, 0.72, age_t));
                    let dens = (radial_fall * shell_mod * (0.28 + 1.25 * ridged) + polar_jet * 0.65) * fade_env;
                    if (dens < 0.002) {
                        continue;
                    }

                    // Local temperature cools over age_t and drops toward outer wispy rims
                    let local_t = clamp((1.0 - age_t * 0.94) * (1.04 - 0.54 * r_aniso) + 0.28 * ridged + polar_jet * 0.35, 0.0, 1.0);
                    let rocky_emit = impact_blackbody(local_t);
                    let icy_emit = mix(vec3<f32>(0.28, 0.52, 0.86), vec3<f32>(2.4, 3.3, 4.3), local_t);
                    let emit_col = mix(rocky_emit, icy_emit, ice_f * 0.76);

                    // Transition from blazing incandescent vapor -> backlit translucent silicate/ice dust smoke!
                    let dust_phase = smoothstep(0.24, 0.68, age_t);
                    let dust_col = mix(vec3<f32>(0.44, 0.26, 0.16), vec3<f32>(0.42, 0.56, 0.72), ice_f) * star_phase;
                    let step_rad = emit_col * (1.0 - dust_phase * 0.72) + dust_col * dust_phase * 0.65;

                    let ds = dt_s / max(r_env, 1e-4);
                    let sigma_abs = dens * dust_phase * 0.55;
                    let step_t = exp(-sigma_abs * ds);
                    accum += transmittance * step_rad * dens * ds * 0.92;
                    transmittance *= step_t;
                    if (transmittance < 0.08) {
                        break;
                    }
                }
            }
        }

        let quad_fade = smoothstep(3.85, 2.6, r_norm);
        accum *= quad_fade;
        let dust_alpha = clamp((1.0 - transmittance) * quad_fade, 0.0, 0.65);
        if (dust_alpha < 0.002 && dot(accum, accum) < 1e-5) {
            discard;
        }
        return vec4<f32>(accum, dust_alpha);
    }

    // === CASE 1: CENTRAL PROTOSTAR / YOUNG SUN & PASSING FLYBY STAR (kind == 9) ===
    if (kind > 8.5) {
        let is_flyby = selected > 0.5;
        let star_rgb = select(scene.star_color_rad.rgb, body.comp.rgb, is_flyby);
        let flare = select(1.0 + scene.star_and_hz.y * 0.45, 1.08, is_flyby);

        // Pure-additive radial corona + animated streamers + subtle 4-point JWST/Hubble diffraction glints!
        let sx = dot(p_closest, scene.camera_right.xyz) / max(rad, 1e-5);
        let sy = dot(p_closest, scene.camera_up.xyz) / max(rad, 1e-5);
        let ang_s = atan2(sy, sx);
        let streamer = 0.82 + 0.18 * sin(ang_s * 6.0 + time * 0.6) * cos(ang_s * 3.0 - time * 0.35);

        let quad_fade = smoothstep(5.8, 2.2, r_norm);
        let corona_inner = exp(-max(r_norm - 0.86, 0.0) * 2.55) * 1.35 * streamer;
        let corona_outer = exp(-max(r_norm - 0.90, 0.0) * 0.78) * (0.20 + 0.16 * gas) * quad_fade;
        let spike_h = exp(-abs(sy) * 15.0) * exp(-abs(sx) * 0.52);
        let spike_v = exp(-abs(sx) * 15.0) * exp(-abs(sy) * 0.52);
        let spikes = (spike_h + spike_v) * 0.36 * smoothstep(0.65, 1.4, r_norm) * quad_fade;

        let corona_col = star_rgb * (corona_inner + corona_outer + spikes) * flare;

        var photo_col = vec3<f32>(0.0);
        if (disc >= 0.0 && sphere_aa > 0.001) {
            let t_hit = -b - sqrt(disc);
            if (t_hit > 0.0) {
                let hit_p = ro + rd * t_hit;
                let n = normalize(hit_p - center);
                let ndotv = clamp(dot(n, -rd), 0.0, 1.0);
                let sp = rotate_y(n, time * 0.14) * 5.0 + vec3<f32>(0.0, time * 0.07, 0.0);
                let gran = fbm3_oct(sp, 4);
                let fine = fbm3_oct(sp * 2.4 - vec3<f32>(time * 0.14, 0.0, time * 0.10), 3);
                let surface = 0.74 + 0.40 * gran + 0.22 * fine;
                let limb = mix(0.42, 1.0, pow(ndotv, 0.52));
                let rim_warm = mix(vec3<f32>(1.18, 0.54, 0.22), vec3<f32>(1.0, 0.98, 0.95), pow(ndotv, 0.55));
                photo_col = star_rgb * rim_warm * surface * limb * (3.2 * flare);
            }
        }

        // Premultiplied output: opaque antialiased photosphere + PURE ADDITIVE corona (alpha = sphere_aa)!
        let out_rgb = photo_col * sphere_aa + corona_col * (1.0 - sphere_aa * 0.85);
        if (sphere_aa < 0.002 && dot(out_rgb, out_rgb) < 1e-5) {
            discard;
        }
        return vec4<f32>(out_rgb, sphere_aa);
    }

    // === CASE 2: DISTANCE-LOD STARLIT EMBRYO GLINTS (Eliminates "peppercorns on gold"!) ===
    let cam_dist = max(length(oc), 0.05);
    let ang_rad = rad / cam_dist;
    let solid_blend = select(1.0, smoothstep(0.0022, 0.0062, ang_rad), kind < 1.5 && selected < 0.5);

    if (solid_blend < 0.02) {
        // Render distant planetesimal/embryo as a warm-amber or icy-diamond starlit glint (alpha = 0)!
        let g_core = exp(-r_norm * r_norm * 3.8);
        let g_halo = exp(-r_norm * 1.9) * 0.28;
        let ice_w = clamp(body.comp.z * 1.5, 0.0, 1.0);
        let magma_w = clamp((body.thermal_spin.y - 400.0) / 1200.0, 0.0, 1.0);
        var glint_col = mix(vec3<f32>(1.15, 0.74, 0.36), vec3<f32>(0.58, 0.86, 1.32), ice_w);
        glint_col = mix(glint_col, vec3<f32>(2.4, 0.95, 0.28), magma_w);
        let out_g = glint_col * (g_core + g_halo) * (0.42 + 0.58 * magma_w);
        if (dot(out_g, out_g) < 1e-5) {
            discard;
        }
        return vec4<f32>(out_g, 0.0);
    }

    // === CASE 3: FULL 3D ANALYTIC RAYCAST PLANET + EPOCH-AWARE RINGS ===
    var t_sphere = 1e9;
    var hit_sphere = false;
    if (disc >= 0.0 && sphere_aa > 0.001) {
        let th = -b - sqrt(disc);
        if (th > 0.0) {
            t_sphere = th;
            hit_sphere = true;
        }
    }

    // Analytic planetary ring / PDS 70c circumplanetary accretion sub-disk / molten post-impact synestia ring!
    var hit_ring = false;
    var t_ring = 1e9;
    var ring_premul = vec4<f32>(0.0);
    let abs_ring_s = abs(ring_s);
    let is_synestia_ring = ring_s < -0.05;
    if (abs_ring_s > 0.05) {
        let ring_n = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt + 0.24));
        let denom = dot(rd, ring_n);
        if (abs(denom) > 1e-4) {
            let tr = -dot(oc, ring_n) / denom;
            if (tr > 0.0) {
                let rp = (ro + rd * tr) - center;
                let r_ring = length(rp) / max(rad, 1e-5);
                let cpd_t = smoothstep(0.10, 0.36, gas);
                let r_outer = select(mix(2.45, 3.05, cpd_t), 2.68, is_synestia_ring);
                if (r_ring > 1.22 && r_ring < r_outer) {
                    hit_ring = true;
                    t_ring = tr;

                    // Soft penumbral cylindrical shadow of planet cast across rings!
                    let to_star = normalize(-center);
                    let along = dot(rp, to_star);
                    var shadow = 1.0;
                    if (along < 0.0) {
                        let perp = length(rp - to_star * along) / max(rad, 1e-5);
                        shadow = smoothstep(0.88, 1.12, perp);
                    }

                    if (is_synestia_ring) {
                        // Incandescent post-giant-impact Roche-limit molten silicate & vapor debris ring!
                        let r_ang = atan2(rp.z, rp.x);
                        let shear = 0.52 + 0.48 * sin(r_ang * 3.0 + time * 2.1 - r_ring * 7.5 + seed * 14.0);
                        let fine_arc = 0.65 + 0.35 * sin(r_ring * 32.0 - r_ang * 2.0 + seed * 7.0);
                        let syn_fade = smoothstep(1.22, 1.38, r_ring) * exp(-(r_ring - 1.22) * 1.45)
                            * smoothstep(2.68, 2.25, r_ring);
                        let roche_t = clamp(1.0 - (r_ring - 1.25) / 1.25, 0.0, 1.0);
                        let molten_col = impact_blackbody(0.24 + 0.56 * roche_t * shear);
                        let dust_cool = vec3<f32>(0.55, 0.34, 0.22) * (0.25 + 0.75 * shadow);
                        let syn_col = mix(dust_cool, molten_col, clamp(0.35 + 0.65 * roche_t, 0.0, 1.0));
                        let syn_a = clamp(syn_fade * shear * fine_arc * abs_ring_s * 0.72, 0.0, 0.78);
                        ring_premul = vec4<f32>(syn_col * syn_a, syn_a * 0.42);
                    } else {
                        // 1. Cold icy Cassini-division Saturnian rings (Epoch IV-V): C-ring, bright B-ring,
                        //    Cassini Division (1.88 r), textured A-ring & Encke Gap (2.24 r)
                        let bands = 0.56 + 0.44 * sin(r_ring * 48.0 + seed * 15.0) * cos(r_ring * 21.0);
                        let micro_r = 0.84 + 0.16 * sin(r_ring * 135.0 + seed * 31.0);
                        let c_ring = mix(0.32, 1.0, smoothstep(1.42, 1.54, r_ring));
                        let cassini = 1.0 - 0.88 * exp(-pow((r_ring - 1.88) / 0.056, 2.0));
                        let encke = 1.0 - 0.62 * exp(-pow((r_ring - 2.24) / 0.022, 2.0));
                        let icy_fade = smoothstep(1.26, 1.38, r_ring) * smoothstep(2.45, 2.28, r_ring);
                        let cos_ring = dot(normalize(center), -rd);
                        let ring_scatter = 0.58 + 0.76 * hg_phase(cos_ring, 0.46);
                        let b_ring_warm = smoothstep(1.50, 1.82, r_ring) * smoothstep(2.02, 1.84, r_ring);
                        let base_tint = mix(vec3<f32>(0.78, 0.72, 0.64), vec3<f32>(0.94, 0.84, 0.66), b_ring_warm);
                        let icy_tint = select(
                            base_tint,
                            vec3<f32>(0.58, 0.84, 1.00),
                            kind > 6.5 && kind < 7.5,
                        );
                        let icy_alpha = clamp(bands * micro_r * c_ring * cassini * encke * icy_fade * abs_ring_s * 0.78, 0.0, 0.86);
                        let icy_col = icy_tint * ring_scatter * (0.10 + 0.98 * shadow);

                        // 2. Warm luminous spiral PDS 70c circumplanetary accretion sub-disk (Epoch II-III!)
                        let r_ang = atan2(rp.z, rp.x);
                        let spiral = 0.58 + 0.42 * sin(r_ang * 2.0 + time * 1.4 - r_ring * 5.2 + seed * 9.0);
                        let cpd_fade = smoothstep(1.24, 1.45, r_ring) * exp(-(r_ring - 1.24) * 1.35)
                            * smoothstep(3.05, 2.55, r_ring);
                        let inner_glow = smoothstep(2.1, 1.28, r_ring);
                        let cpd_col = mix(vec3<f32>(0.92, 0.46, 0.18), vec3<f32>(1.85, 1.08, 0.48), inner_glow)
                            * spiral * (0.35 + 0.65 * shadow);
                        let cpd_alpha = clamp(cpd_fade * spiral * abs_ring_s * 0.58, 0.0, 0.72);

                        let final_r_col = mix(icy_col, cpd_col, cpd_t);
                        let final_r_a = mix(icy_alpha, cpd_alpha, cpd_t);
                        // Sub-disk blends partially additive so it glows warmly inside dark ALMA gaps
                        ring_premul = vec4<f32>(final_r_col * final_r_a, final_r_a * mix(1.0, 0.55, cpd_t));
                    }
                }
            }
        }
    }

    var out = vec4<f32>(0.0);

    // Back ring segment behind sphere
    if (hit_ring && (!hit_sphere || t_ring > t_sphere)) {
        out = ring_premul;
    }

    // Main 3D shaded sphere (adaptive FBM octave LOD from projected angular size!)
    if (hit_sphere) {
        let octs = select(select(4, 3, ang_rad < 0.03), 2, ang_rad < 0.012);
        let hit_p = ro + rd * t_sphere;
        var n = normalize(hit_p - center);
        let light_dir = normalize(-hit_p);
        let view_dir = -rd;
        let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);
        let fresnel = pow(1.0 - ndotv, 3.0);

        let n_local = rotate_y(rotate_x(n, -tilt), -spin);
        let seed_off = vec3<f32>(seed * 31.7, seed * 17.3, seed * 53.1);

        let iron_f = body.comp.x;
        let water_f = body.comp.z;
        let temp_k = body.thermal_spin.x;
        let excess_k = body.thermal_spin.y;

        var albedo = vec3<f32>(0.52, 0.48, 0.44);
        var emissive = vec3<f32>(0.0);
        var spec_strength = 0.04;
        var atmo_col = vec3<f32>(0.0);
        var atmo_strength = 0.0;
        var has_sunset = 0.0;

        if (kind > 7.5) {
            // === GAS GIANT (kind 8): Juno/Cassini banded Jupiter, golden Saturn & JWST Hot Jupiters ===
            let lat = n_local.y;
            let lon = atan2(n_local.z, n_local.x);
            let saturn_like = seed > 0.55 && temp_k < 380.0;
            // Domain-warped zonal shear jets & Kelvin-Helmholtz eddies along belt boundaries
            let warp = fbm3_oct(vec3<f32>(n_local.x * 3.8, lat * 6.5, n_local.z * 3.8) + seed_off, octs);
            let eddy = fbm3_oct(
                vec3<f32>(n_local.x * 7.5 + warp * 1.4, (lat + warp * 0.14) * 14.0, n_local.z * 7.5) + seed_off,
                max(octs - 1, 2),
            );
            let jet_lat = lat + (warp - 0.5) * select(0.19, 0.09, saturn_like);
            let band_primary = sin(jet_lat * select(21.0, 17.0, saturn_like) + seed * 11.0) * 0.5 + 0.5;
            let band_fine = sin(jet_lat * 44.0 + eddy * 2.4 + seed * 5.0) * 0.5 + 0.5;

            if (saturn_like) {
                // Silky butterscotch-champagne Saturnian cloud bands + darker polar hexagon hood
                let s_a = mix(vec3<f32>(0.94, 0.86, 0.68), vec3<f32>(0.76, 0.64, 0.44), band_primary);
                let s_b = mix(vec3<f32>(0.68, 0.55, 0.38), vec3<f32>(0.97, 0.91, 0.76), band_fine);
                albedo = mix(s_a, s_b, 0.34);
                let pole_hood = smoothstep(0.72, 0.95, abs(lat));
                albedo = mix(albedo, vec3<f32>(0.42, 0.46, 0.50), pole_hood * 0.42);
                atmo_col = vec3<f32>(0.96, 0.84, 0.58);
            } else {
                // Rich Jupiter ammonia zones, terracotta/rust belts, festoons & Juno slate-blue polar cyclones!
                let j_zone = mix(vec3<f32>(0.94, 0.87, 0.74), vec3<f32>(0.68, 0.38, 0.21), band_primary);
                let j_belt = mix(vec3<f32>(0.46, 0.24, 0.15), vec3<f32>(0.96, 0.89, 0.77), band_fine * 0.55 + eddy * 0.45);
                albedo = mix(j_zone, j_belt, 0.44);

                // Anticyclonic Great Storm Oval (subtle dark outer collar + warm swirling terracotta eye)
                let oval_lat = select(-0.34, 0.30, seed > 0.28);
                let oval_lon = fract(seed * 4.7) * 6.2831853 - 3.1415926;
                var dlon = lon - oval_lon;
                if (dlon > 3.1415926) { dlon -= 6.2831853; }
                if (dlon < -3.1415926) { dlon += 6.2831853; }
                let ov_r2 = pow((lat - oval_lat) / 0.115, 2.0) + pow(dlon / 0.29, 2.0);
                if (ov_r2 < 2.2) {
                    let ov_core = exp(-ov_r2 * 1.9);
                    let ov_collar = exp(-pow(sqrt(ov_r2) - 1.02, 2.0) * 14.0);
                    albedo = mix(albedo, vec3<f32>(0.95, 0.88, 0.76), ov_collar * 0.48);
                    albedo = mix(albedo, vec3<f32>(0.82, 0.32, 0.16), ov_core * 0.82);
                }

                // Juno-style slate-blue polar cyclone regions
                let juno_pole = smoothstep(0.76, 0.96, abs(lat) + (eddy - 0.5) * 0.08);
                albedo = mix(albedo, vec3<f32>(0.30, 0.38, 0.52), juno_pole * 0.52);
                atmo_col = vec3<f32>(0.94, 0.76, 0.52);
            }

            // Sudarsky Class IV-V Scorching Hot Jupiter: dark obsidian-indigo alkali clouds +
            // deep fiery crimson-amber thermal rifts (never overexposed flat cream under AgX!)
            let kh_glow = clamp((excess_k - 320.0) / 1600.0, 0.0, 1.0);
            if (temp_k > 820.0) {
                let hot_t = clamp((temp_k - 820.0) / 1000.0, 0.0, 1.0);
                let dark_alkali = mix(vec3<f32>(0.09, 0.07, 0.16), vec3<f32>(0.24, 0.14, 0.24), band_fine);
                albedo = mix(albedo, dark_alkali, hot_t * 0.82);
                let rift_raw = clamp(1.0 - band_primary * 0.72 + (eddy - 0.5) * 0.65, 0.0, 1.0);
                let cloud_rifts = pow(smoothstep(0.32, 0.92, rift_raw), 2.2);
                let thermal_col = mix(vec3<f32>(1.15, 0.16, 0.03), vec3<f32>(2.10, 0.72, 0.14), cloud_rifts);
                emissive += thermal_col * (0.12 + 1.15 * cloud_rifts) * max(hot_t, kh_glow * 0.65);
                atmo_col = mix(atmo_col, vec3<f32>(0.88, 0.40, 0.92), hot_t * 0.65);
            } else if (kh_glow > 0.01) {
                let rift_kh = pow(clamp(1.0 - band_primary, 0.0, 1.0), 1.8);
                emissive += vec3<f32>(1.15, 0.42, 0.12) * kh_glow * (0.12 + 0.55 * rift_kh);
            }
            atmo_strength = 0.36;
            has_sunset = 0.62;
        } else if (kind > 6.5) {
            // === ICE GIANT (kind 7): Deep turbulent Neptune (methane cirrus + dark spot) vs pale Uranus ===
            let lat = n_local.y;
            let lon = atan2(n_local.z, n_local.x);
            let neptune_like = seed > 0.45;
            let turb = fbm3_oct(n_local * 4.0 + seed_off, octs);
            let bands = sin((lat + (turb - 0.5) * 0.18) * select(9.0, 14.0, neptune_like) + seed * 6.0) * 0.5 + 0.5;
            if (neptune_like) {
                albedo = mix(vec3<f32>(0.07, 0.22, 0.68), vec3<f32>(0.24, 0.54, 0.94), 0.24 + 0.62 * bands);
                // High-altitude bright white methane cirrus streaks
                let cirrus = smoothstep(0.68, 0.86, fbm3_oct(vec3<f32>(n_local.x * 4.5, lat * 18.0, n_local.z * 4.5) + seed_off * 1.7, max(octs - 1, 2)));
                albedo = mix(albedo, vec3<f32>(0.88, 0.95, 1.0), cirrus * 0.52);
                // Great Dark Spot oval
                let spot_r2 = pow((lat + 0.24) / 0.12, 2.0) + pow((lon - 0.6) / 0.28, 2.0);
                albedo = mix(albedo, vec3<f32>(0.04, 0.11, 0.42), exp(-spot_r2 * 2.4) * 0.55);
                atmo_col = vec3<f32>(0.36, 0.76, 1.0);
            } else {
                // Serene pale aquamarine Uranus with soft polar hood
                albedo = mix(vec3<f32>(0.36, 0.76, 0.84), vec3<f32>(0.68, 0.92, 0.95), 0.35 + 0.50 * bands);
                let hood = smoothstep(0.55, 0.92, abs(lat));
                albedo = mix(albedo, vec3<f32>(0.78, 0.95, 0.97), hood * 0.42);
                atmo_col = vec3<f32>(0.52, 0.92, 1.0);
            }
            atmo_strength = 0.72;
            spec_strength = 0.16;
            has_sunset = 0.42;
        } else if (kind > 5.5) {
            // === SUB-NEPTUNE (kind 6): Hazy cerulean-indigo H2/He mini-Neptune with high cloud decks ===
            let lat = n_local.y;
            let haze = fbm3_oct(n_local * 4.4 + seed_off, octs);
            let bands = sin((lat + (haze - 0.5) * 0.24) * 11.0 + seed * 5.0) * 0.5 + 0.5;
            albedo = mix(vec3<f32>(0.15, 0.28, 0.58), vec3<f32>(0.50, 0.72, 0.92), bands * 0.62 + haze * 0.38);
            let mist = smoothstep(0.62, 0.85, haze);
            albedo = mix(albedo, vec3<f32>(0.80, 0.90, 0.98), mist * 0.32);
            atmo_col = vec3<f32>(0.48, 0.76, 1.0);
            atmo_strength = 0.80;
            spec_strength = 0.12;
            has_sunset = 0.68;
        } else if (kind > 3.5 && kind < 4.5) {
            // === OCEAN WORLD (kind 4): Apollo Blue Marble — turquoise coastal shelves, biomes, swirling clouds ===
            let cont = fbm3_oct(n_local * 3.5 + seed_off, octs);
            let relief = fbm3_oct(n_local * 9.5 - seed_off * 1.1, max(octs - 1, 2));
            let cloud_warp = fbm3_oct(n_local * 3.0 + vec3<f32>(time * 0.02, 0.0, 0.0), max(octs - 1, 2));
            let cloud_p = rotate_y(n_local, time * 0.045) * 4.8 + vec3<f32>(cloud_warp * 0.9, 0.0, cloud_warp * 0.6) + seed_off * 1.3;
            let clouds = fbm3_oct(cloud_p, octs);
            let cloud_sh = fbm3_oct(cloud_p - light_dir * 0.055, max(octs - 1, 2));

            let sea_level = clamp(0.54 - water_f * 0.45, 0.34, 0.56);
            let is_ocean = smoothstep(sea_level + 0.032, sea_level - 0.032, cont);
            let shallow_shelf = smoothstep(sea_level - 0.085, sea_level - 0.01, cont) * is_ocean;
            let ocean_col = mix(vec3<f32>(0.03, 0.16, 0.48), vec3<f32>(0.08, 0.44, 0.68), shallow_shelf);

            // Multi-biome continents: emerald coastal lowlands -> arid ochre interior -> snowy peaks
            let aridity = smoothstep(0.18, 0.55, 1.0 - abs(n_local.y)) * smoothstep(sea_level + 0.05, sea_level + 0.20, cont);
            let forest = mix(vec3<f32>(0.11, 0.34, 0.16), vec3<f32>(0.22, 0.42, 0.20), relief);
            let desert = vec3<f32>(0.62, 0.48, 0.31);
            var land_col = mix(forest, desert, aridity * 0.72);
            let peaks = smoothstep(sea_level + 0.24, sea_level + 0.38, cont + (relief - 0.5) * 0.16);
            land_col = mix(land_col, vec3<f32>(0.86, 0.89, 0.94), peaks * 0.75);
            albedo = mix(land_col, ocean_col, is_ocean);

            // Crisp polar ice caps
            let ice_cap = smoothstep(0.73, 0.86, abs(n_local.y) + (cont - 0.5) * 0.14);
            albedo = mix(albedo, vec3<f32>(0.92, 0.96, 1.0), ice_cap);

            // Subtle terrain bump on land when viewed up close
            if (ang_rad > 0.018 && is_ocean < 0.5) {
                let tx = fbm3_oct((n_local + vec3<f32>(0.03, 0.0, 0.0)) * 7.5 + seed_off, 2) - relief;
                let ty = fbm3_oct((n_local + vec3<f32>(0.0, 0.03, 0.0)) * 7.5 + seed_off, 2) - relief;
                n = normalize(n + vec3<f32>(tx, ty, 0.0) * 0.26 * (1.0 - is_ocean));
            }

            // Cloud drop-shadow on surface before compositing bright sunlit cloud decks
            let sh_mask = smoothstep(0.54, 0.76, cloud_sh) * 0.34;
            albedo *= (1.0 - sh_mask);
            let cloud_mask = smoothstep(0.50, 0.75, clouds) * 0.78;
            albedo = mix(albedo, vec3<f32>(0.97, 0.98, 1.0), cloud_mask);
            spec_strength = mix(0.05, 0.62, is_ocean * (1.0 - cloud_mask));
            atmo_col = vec3<f32>(0.28, 0.66, 1.0);
            atmo_strength = 0.92;
            has_sunset = 1.0;
        } else if (kind > 1.5 && kind < 2.5) {
            // === MOLTEN MAGMA WORLD (kind 2): Obsidian basalt plates + incandescent tectonic lava rivers ===
            let crust = fbm3_oct(n_local * 5.2 + seed_off, octs);
            let cracks = 1.0 - abs(fbm3_oct(n_local * 8.6 + seed_off * 2.1, octs) * 2.0 - 1.0);
            let fine_cracks = 1.0 - abs(fbm3_oct(n_local * 16.5 - seed_off, max(octs - 1, 2)) * 2.0 - 1.0);
            let lava = pow(clamp(cracks, 0.0, 1.0), 4.2) + pow(clamp(fine_cracks, 0.0, 1.0), 6.0) * 0.55 + smoothstep(0.66, 0.86, crust) * 0.42;
            let heat_fac = clamp((max(temp_k, excess_k) - 1000.0) / 1600.0, 0.38, 1.65);
            albedo = vec3<f32>(0.045, 0.038, 0.040);
            let magma_col = mix(vec3<f32>(1.55, 0.18, 0.02), vec3<f32>(3.45, 2.05, 0.68), clamp(lava * heat_fac, 0.0, 1.0));
            emissive = magma_col * clamp(lava * 1.70 * heat_fac, 0.0, 3.3);
            atmo_col = vec3<f32>(1.0, 0.36, 0.10);
            atmo_strength = 0.44 * min(heat_fac, 1.0);
        } else {
            // === TERRESTRIAL / SUPER-EARTH: Differentiated Mercury, Venus, Mars & Europa/Pluto ice worlds ===
            let terrain = fbm3_oct(n_local * 4.8 + seed_off, octs);
            let detail = fbm3_oct(n_local * 11.4 - seed_off * 1.4, max(octs - 1, 2));
            let is_icy = water_f > 0.25;
            let is_venus = !is_icy && temp_k > 335.0 && temp_k < 820.0 && iron_f < 0.35 && (kind > 2.5);
            let is_mercury = !is_icy && !is_venus && (iron_f > 0.35 || temp_k > 440.0);

            if (is_venus) {
                // Thick swirling golden-cream sulfuric acid cloud chevrons (Akatsuki Venus look!)
                let lat = n_local.y;
                let swirl = fbm3_oct(vec3<f32>(n_local.x * 3.4, lat * 5.2, n_local.z * 3.4) + seed_off + vec3<f32>(time * 0.03, 0.0, 0.0), octs);
                let chev = sin((lat * 9.0 + swirl * 3.6) + seed * 8.0) * 0.5 + 0.5;
                albedo = mix(vec3<f32>(0.76, 0.54, 0.26), vec3<f32>(0.97, 0.87, 0.60), 0.32 + 0.56 * chev);
                atmo_col = vec3<f32>(1.0, 0.82, 0.42);
                atmo_strength = 0.78;
                has_sunset = 0.85;
            } else {
                // Crisp finite-difference tangent bump relief for cratered rock & fractured ice!
                if (ang_rad > 0.014) {
                    let tx = fbm3_oct((n_local + vec3<f32>(0.035, 0.0, 0.0)) * 7.2 + seed_off, 2) - terrain;
                    let ty = fbm3_oct((n_local + vec3<f32>(0.0, 0.035, 0.0)) * 7.2 + seed_off, 2) - terrain;
                    n = normalize(n + vec3<f32>(tx, ty, 0.0) * 0.42);
                }
                if (is_icy) {
                    // Europa/Pluto fractured glacial crust with reddish-brown tholin lineae cracks
                    let lineae = pow(1.0 - abs(fbm3_oct(n_local * 9.2 + seed_off, max(octs - 1, 2)) * 2.0 - 1.0), 5.0);
                    let ice_base = mix(vec3<f32>(0.54, 0.68, 0.82), vec3<f32>(0.90, 0.94, 0.99), smoothstep(0.30, 0.74, terrain * 0.65 + detail * 0.35));
                    albedo = mix(ice_base, vec3<f32>(0.58, 0.36, 0.26), lineae * 0.58);
                    spec_strength = 0.24;
                    atmo_col = vec3<f32>(0.56, 0.80, 1.0);
                    atmo_strength = 0.24;
                } else if (is_mercury) {
                    // Cratered iron-grey Mercurian/Lunar regolith with bright ejecta highlands
                    let craters = smoothstep(0.24, 0.78, detail);
                    let rego = mix(vec3<f32>(0.24, 0.22, 0.22), vec3<f32>(0.64, 0.60, 0.56), smoothstep(0.28, 0.76, terrain));
                    albedo = rego * (0.72 + 0.42 * craters);
                    spec_strength = 0.06;
                } else {
                    // Martian iron-oxide highlands, dark basaltic basins, subtle polar frost caps & dusty haze
                    let craters = smoothstep(0.26, 0.74, detail);
                    let basalt = vec3<f32>(0.26, 0.16, 0.13);
                    let rust = vec3<f32>(0.78, 0.40, 0.22);
                    let dust = vec3<f32>(0.88, 0.60, 0.38);
                    albedo = mix(basalt, mix(rust, dust, smoothstep(0.50, 0.82, terrain)), smoothstep(0.30, 0.72, terrain)) * (0.78 + 0.34 * craters);
                    if (temp_k < 270.0) {
                        let polar_frost = smoothstep(0.80, 0.92, abs(n_local.y) + (terrain - 0.5) * 0.10);
                        albedo = mix(albedo, vec3<f32>(0.92, 0.91, 0.93), polar_frost * 0.75);
                    }
                    atmo_col = vec3<f32>(0.92, 0.56, 0.38);
                    atmo_strength = 0.28;
                    has_sunset = 0.45;
                }
            }

            if (excess_k > 280.0) {
                let glow = clamp((excess_k - 280.0) / 1100.0, 0.0, 1.0);
                let pulse = 0.84 + 0.16 * sin(time * 0.75 + terrain * 9.0);
                let veins = pow(1.0 - abs(fbm3_oct(n_local * 7.8 + seed_off, max(octs - 1, 2)) * 2.0 - 1.0), 4.2);
                let bb_lava = impact_blackbody(clamp(0.28 + 0.56 * glow, 0.0, 0.90));
                emissive = bb_lava * glow * veins * 1.85 * pulse;
                if (excess_k > 850.0) {
                    // Post-impact hot SiO rock-vapor atmospheric limb!
                    let vapor_t = clamp((excess_k - 850.0) / 1500.0, 0.0, 1.0);
                    atmo_col = mix(atmo_col, vec3<f32>(1.45, 0.50, 0.14), vapor_t);
                    atmo_strength = max(atmo_strength, 0.62 * vapor_t);
                }
            }
            if (kind > 4.5 && kind < 5.5) {
                atmo_col = mix(atmo_col, vec3<f32>(0.50, 0.78, 1.0), 0.7);
                atmo_strength = max(atmo_strength, 0.58);
                has_sunset = max(has_sunset, 0.78);
            }
        }

        // Analytic Cassini ring shadow cast onto the planet's sunlit hemisphere!
        var ring_shadow_on_planet = 1.0;
        if (ring_s > 0.05) {
            let ring_n_sh = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt + 0.24));
            let d_l = dot(light_dir, ring_n_sh);
            if (abs(d_l) > 1.0e-4) {
                let tl = -dot(hit_p - center, ring_n_sh) / d_l;
                if (tl > 0.0) {
                    let r_hit = length((hit_p - center) + light_dir * tl) / max(rad, 1.0e-5);
                    let r_out_sh = mix(2.45, 3.05, smoothstep(0.10, 0.36, gas));
                    if (r_hit > 1.26 && r_hit < r_out_sh) {
                        let b_sh = 0.56 + 0.44 * sin(r_hit * 48.0 + seed * 15.0) * cos(r_hit * 21.0);
                        let c_sh = 1.0 - 0.88 * exp(-pow((r_hit - 1.88) / 0.056, 2.0));
                        let f_sh = smoothstep(1.26, 1.38, r_hit) * smoothstep(r_out_sh, r_out_sh - 0.16, r_hit);
                        ring_shadow_on_planet = 1.0 - clamp(b_sh * c_sh * f_sh * ring_s * 0.74, 0.0, 0.78);
                    }
                }
            }
        }

        let ndotl = dot(n, light_dir);
        let diffuse = smoothstep(-0.08, 0.95, ndotl) * ring_shadow_on_planet;
        // Soft atmospheric limb darkening on deep gas/ice giants
        let limb_dark = select(1.0, mix(0.68, 1.0, pow(ndotv, 0.35)), kind > 6.5);
        // Embedded planets receive warm/cool nebular bounce light so they NEVER drop to dead black!
        let r_body = length(center);
        let bounce_tint = mix(vec3<f32>(0.95, 0.58, 0.28), vec3<f32>(0.34, 0.58, 0.95), smoothstep(scene.time_and_disk.w * 0.7, scene.time_and_disk.w * 1.4, r_body));
        let ambient_vec = vec3<f32>(0.042) + bounce_tint * (0.14 * gas);

        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 52.0) * spec_strength * max(ndotl, 0.0) * ring_shadow_on_planet;
        let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.42);

        var sphere_col = albedo * limb_dark * (ambient_vec + star_tint * diffuse * 1.32) + star_tint * spec + emissive;
        let day_rim = 0.20 + 0.80 * smoothstep(-0.22, 0.65, ndotl);
        sphere_col += atmo_col * fresnel * atmo_strength * day_rim;

        // Warm sunset Rayleigh scattering right along the twilight terminator!
        let twilight = exp(-pow(ndotl / 0.16, 2.0)) * fresnel * has_sunset;
        sphere_col += vec3<f32>(1.05, 0.36, 0.10) * twilight * 0.55;

        if (selected > 0.5) {
            // Razor-thin edge silhouette highlight so close-up selected planets keep 100% rich surface contrast!
            sphere_col += vec3<f32>(0.38, 0.86, 1.0) * pow(1.0 - ndotv, 6.0) * 0.34;
        }

        let s_alpha = sphere_aa * solid_blend;
        out = premul_over(vec4<f32>(sphere_col * s_alpha, s_alpha), out);
    }

    // Pure-additive dayside-weighted atmospheric / molten vapor halo outside planet silhouette
    // Smoothly faded to zero strictly inside the billboard quad so NO quad edges are ever visible!
    let glow_k = clamp((body.thermal_spin.y - 380.0) / 1600.0, 0.0, 1.0);
    let limb_dir = safe_norm3(p_closest, vec3<f32>(1.0, 0.0, 0.0));
    let sun_dir = safe_norm3(-center, vec3<f32>(1.0, 0.0, 0.0));
    let day_halo = mix(0.10 + 0.90 * smoothstep(-0.22, 0.58, dot(limb_dir, sun_dir)), 1.0, glow_k);
    let halo_s = select(0.12, 0.26, kind > 6.5) + glow_k * 0.44;
    let halo_edge_fade = smoothstep(1.88, 1.12, r_norm);
    let halo = exp(-max(r_norm - 0.96, 0.0) * 8.2) * halo_s * day_halo * halo_edge_fade * (1.0 - sphere_aa * 0.92);
    if (halo > 0.004) {
        let halo_col = select(
            select(vec3<f32>(0.42, 0.72, 1.0), vec3<f32>(0.96, 0.72, 0.42), kind > 7.5),
            vec3<f32>(1.45, 0.42, 0.10),
            glow_k > 0.25,
        );
        out = vec4<f32>(out.rgb + halo_col * halo, out.a);
    }

    // Front ring segment composites smoothly OVER planet face!
    if (hit_ring && (!hit_sphere || t_ring < t_sphere)) {
        out = premul_over(ring_premul, out);
    }

    if (out.a < 0.003 && dot(out.rgb, out.rgb) < 1e-5) {
        discard;
    }
    return out;
}
