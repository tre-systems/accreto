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

fn safe_norm3(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let l2 = dot(v, v);
    if (l2 > 1.0e-8) {
        return v * inverseSqrt(l2);
    }
    return fallback;
}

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
        // Close-in XUV atmospheric photoevaporation cometary tail streaming anti-stellar with Coriolis curve!
        let anti_star = safe_norm3(body.comp.xyz, vec3<f32>(1.0, 0.0, 0.0));
        let vel_dir = safe_norm3(body.thermal_spin.xyz, vec3<f32>(0.0, 0.0, 1.0));
        let v_trail_raw = -vel_dir - anti_star * dot(-vel_dir, anti_star);
        let v_trail = safe_norm3(v_trail_raw, vec3<f32>(0.0, 0.0, 1.0));
        let tail_len = max(body.comp.w, rad * 2.4);
        billboard_center = center + anti_star * (tail_len * 0.48) + v_trail * (tail_len * 0.12);
        billboard_rad = tail_len * 0.88 + rad * 1.45;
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

    // Clip-space frustum & behind-camera billboard culling (avoids rasterizing offscreen quads!)
    let c_rel = billboard_center - scene.camera_pos.xyz;
    let z_cam = dot(c_rel, scene.camera_forward.xyz);
    var quad_half = billboard_rad * scale;
    if (z_cam > 0.02) {
        if (kind > 8.5 && kind < 9.5) {
            // Preserve full stellar HDR corona & diffraction spikes even at 1:1 true physical photosphere scale
            quad_half = max(quad_half, z_cam * 0.042);
        } else if (kind >= 1.5 && kind < 8.5) {
            // Guarantee sub-pixel true-scale planets rasterize cleanly as starlit photometric glints
            quad_half = max(quad_half, z_cam * 0.0082);
        } else if (kind < 1.5) {
            quad_half = max(quad_half, z_cam * 0.0046);
        }
    }
    var cull = z_cam < -quad_half * 1.35;
    if (!cull && z_cam > quad_half * 1.25) {
        let cc = scene.view_proj * vec4<f32>(billboard_center, 1.0);
        if (cc.w > 0.01) {
            let px = length(vec3<f32>(scene.view_proj[0].x, scene.view_proj[1].x, scene.view_proj[2].x));
            let py = length(vec3<f32>(scene.view_proj[0].y, scene.view_proj[1].y, scene.view_proj[2].y));
            if (abs(cc.x) > cc.w + quad_half * px * 1.45 || abs(cc.y) > cc.w + quad_half * py * 1.45) {
                cull = true;
            }
        }
    }
    if (cull) {
        var culled: VsOut;
        culled.clip_pos = vec4<f32>(2.0, 2.0, 2.0, 1.0);
        culled.world_pos = billboard_center;
        culled.instance_id = ii;
        return culled;
    }

    // Safe billboard basis (avoids NaN if to_cam is collinear with camera_up!)
    let to_cam = safe_norm3(scene.camera_pos.xyz - billboard_center, -scene.camera_forward.xyz);
    var ref_up = scene.camera_up.xyz;
    if (abs(dot(to_cam, ref_up)) > 0.96) {
        ref_up = scene.camera_right.xyz;
    }
    let right = normalize(cross(ref_up, to_cam));
    let up = normalize(cross(to_cam, right));

    let quad_pos = billboard_center
        + (right * corner.x + up * corner.y) * quad_half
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

fn ign_hash(pos: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pos, vec2<f32>(0.06711056, 0.00583715))));
}

// Orthonormal tangent-space procedural bump mapping in planet-local coordinates, rotated back to world space
fn apply_local_bump(
    n_local: vec3<f32>,
    freq: f32,
    seed_off: vec3<f32>,
    strength: f32,
    spin: f32,
    tilt: f32,
) -> vec3<f32> {
    let up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n_local.y) > 0.92);
    let t_loc = normalize(cross(up_ref, n_local));
    let b_loc = cross(n_local, t_loc);
    let eps = 0.015;
    let h0 = fbm3_oct(n_local * freq + seed_off, 3);
    let hx = fbm3_oct(normalize(n_local + t_loc * eps) * freq + seed_off, 3);
    let hy = fbm3_oct(normalize(n_local + b_loc * eps) * freq + seed_off, 3);
    let d_t = (hx - h0) / eps;
    let d_b = (hy - h0) / eps;
    let n_loc_b = normalize(n_local - (t_loc * d_t + b_loc * d_b) * strength);
    return normalize(rotate_x(rotate_y(n_loc_b, spin), tilt));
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
    let r_norm = d_perp / max(rad, 1e-6);
    let fw = max(fwidth(r_norm), 0.0025);
    let sphere_aa = 1.0 - smoothstep(1.0 - fw * 1.35, 1.0, r_norm);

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
        let v_up = safe_norm3(cross(anti_star, v_trail), vec3<f32>(0.0, 1.0, 0.0));

        let tail_mid = center + anti_star * (tail_len * 0.48) + v_trail * (tail_len * 0.12);
        let r_box = tail_len * 0.68 + rad * 1.4;
        let oc_t = ro - tail_mid;
        let b_t = dot(oc_t, rd);
        let c_t = dot(oc_t, oc_t) - r_box * r_box;
        let disc_t = b_t * b_t - c_t;
        if (disc_t <= 0.0) {
            discard;
        }
        let s_t = sqrt(disc_t);
        let t0 = max(-b_t - s_t, 0.01);
        var t1 = -b_t + s_t;
        // Exact 360-degree host-planet occlusion: terminate raymarch at front hemisphere of host planet!
        if (disc > 0.0) {
            let t_pl = -b - sqrt(disc);
            if (t_pl > 0.0) {
                t1 = min(t1, t_pl);
            }
        }
        if (t1 <= t0) {
            discard;
        }

        // ESO/JWST Lyman-alpha / metastable He I violet-indigo & cyan-white emission palette
        let hot_tint = smoothstep(700.0, 1450.0, temp_k);
        let tail_col_base = mix(vec3<f32>(0.38, 0.78, 1.48), vec3<f32>(0.52, 0.36, 1.32), hot_tint);
        let tail_col_core = mix(vec3<f32>(0.78, 0.96, 1.55), vec3<f32>(1.05, 0.95, 1.55), hot_tint);

        var accum_t = vec3<f32>(0.0);
        let steps_t = 10;
        let dt_t = (t1 - t0) / f32(steps_t);
        let jitter_t = ign_hash(in.clip_pos.xy);
        for (var st_i = 0; st_i < steps_t; st_i = st_i + 1) {
            let tc = t0 + (f32(st_i) + jitter_t) * dt_t;
            let pw = ro + rd * tc;
            let dp = pw - center;
            let s_along = dot(dp, anti_star) / tail_len;
            if (s_along < -0.02 || s_along > 1.02) {
                continue;
            }
            let s_clamped = clamp(s_along, 0.0, 1.0);
            // Gentle Coriolis curvature trailing behind orbital motion
            let spine = center + anti_star * (s_clamped * tail_len) + v_trail * (s_clamped * s_clamped * tail_len * 0.30);
            let d_vec = pw - spine;
            let d_axis = length(d_vec);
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
                dot(d_vec, v_trail) / max(w_cone, 1e-4) * 2.0,
                dot(d_vec, v_up) / max(w_cone, 1e-4) * 2.0 + seed * 13.7,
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

        // Smooth glint-to-sphere crossfade (eliminates hard pop at 0.0024 rad!)
        let m_solid = smoothstep(0.0007, 0.0018, ang_rad_m);
        let m_glint_w = 1.0 - m_solid;
        var m_glint = vec3<f32>(0.0);
        if (m_glint_w > 0.01) {
            let g_core = exp(-r_norm * r_norm * 4.2) * smoothstep(1.70, 1.15, r_norm);
            let m_tint = select(
                select(vec3<f32>(0.88, 0.86, 0.84), vec3<f32>(1.0, 0.88, 0.44), comp_code > 0.5 && comp_code < 1.5),
                select(vec3<f32>(0.82, 0.94, 1.05), vec3<f32>(1.0, 0.78, 0.42), comp_code > 2.5),
                comp_code > 1.5,
            );
            m_glint = m_tint * g_core * (0.12 + 0.68 * eclipse_far) * moon_fade * m_glint_w;
        }
        if (m_solid < 0.02) {
            if (dot(m_glint, m_glint) < 1e-5) {
                discard;
            }
            return vec4<f32>(m_glint, 0.0);
        }

        if (disc < 0.0 || sphere_aa < 0.001) {
            if (dot(m_glint, m_glint) < 1e-5) {
                discard;
            }
            return vec4<f32>(m_glint, 0.0);
        }
        let th_m = -b - sqrt(disc);
        if (th_m <= 0.0) {
            if (dot(m_glint, m_glint) < 1e-5) {
                discard;
            }
            return vec4<f32>(m_glint, 0.0);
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
        let diff = pow(clamp((ndotl + 0.04) / 1.04, 0.0, 1.0), 1.05) * eclipse;
        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 42.0) * spec_s * max(ndotl, 0.0) * eclipse;
        let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.42);
        // Subtle planetshine ambient + faint amber eclipse umbra refraction
        let umbra_tint = mix(vec3<f32>(0.028, 0.011, 0.007), vec3<f32>(0.014), eclipse);
        var m_col = albedo * (umbra_tint + star_tint * diff * 1.12) + star_tint * spec + emissive;
        m_col += atmo_col * fresnel * atmo_s * (0.16 + 0.84 * smoothstep(-0.2, 0.6, ndotl) * eclipse);
        let m_alpha = sphere_aa * moon_fade * m_solid;
        return vec4<f32>(m_col * m_alpha + m_glint, m_alpha);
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
                let jitter_p = ign_hash(in.clip_pos.xy);
                let star_dir = safe_norm3(-center, vec3<f32>(1.0, 0.0, 0.0));
                let star_phase = 0.35 + 1.65 * hg_phase(dot(star_dir, -rd), 0.42);
                let seed_vec = vec3<f32>(seed_p * 11.7, seed_p * 17.3, seed_p * 23.9);
                let fade_env = smoothstep(0.0, 0.06, age_t) * pow(1.0 - age_t, 1.35) * intensity;

                for (var s_i = 0; s_i < steps; s_i = s_i + 1) {
                    let t_cur = t0 + (f32(s_i) + jitter_p) * dt_s;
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
        let cam_dist_s = max(length(oc), 0.05);

        // Pure-additive radial corona + animated streamers + zoom-fading 4-point JWST/Hubble diffraction glints!
        // In True Scale mode, corona_rad preserves a sharp optical stellar PSF around the true physical photosphere.
        let corona_rad = max(rad, cam_dist_s * 0.0052);
        let r_corona = d_perp / corona_rad;
        let core_ratio = clamp(rad / corona_rad, 0.0, 1.0);
        let sx = dot(p_closest, scene.camera_right.xyz) / corona_rad;
        let sy = dot(p_closest, scene.camera_up.xyz) / corona_rad;
        let ang_s = atan2(sy, sx);
        let streamer = 0.82 + 0.18 * sin(ang_s * 6.0 + time * 0.6) * cos(ang_s * 3.0 - time * 0.35);

        let quad_fade = smoothstep(5.8, 2.2, r_corona);
        let r_edge_start = 0.86 * core_ratio;
        let core_boost = mix(1.95, 1.0, core_ratio);
        let corona_inner = exp(-max(r_corona - r_edge_start, 0.0) * 2.55) * 1.25 * core_boost * streamer;
        let corona_outer = exp(-max(r_corona - r_edge_start, 0.0) * 0.78) * (0.18 + 0.15 * gas) * quad_fade;
        let spike_h = exp(-abs(sy) * 15.0) * exp(-abs(sx) * 0.52);
        let spike_v = exp(-abs(sx) * 15.0) * exp(-abs(sy) * 0.52);
        let spike_zoom_fade = smoothstep(0.18, 0.04, corona_rad / cam_dist_s);
        let spikes = (spike_h + spike_v) * 0.34 * smoothstep(0.55 * core_ratio + 0.10, 1.4, r_corona) * quad_fade * spike_zoom_fade;

        let corona_col = star_rgb * (corona_inner + corona_outer + spikes) * flare;

        var photo_col = vec3<f32>(0.0);
        if (disc >= 0.0 && sphere_aa > 0.001) {
            let t_hit = -b - sqrt(disc);
            if (t_hit > 0.0) {
                let hit_p = ro + rd * t_hit;
                let n = normalize(hit_p - center);
                let ndotv = clamp(dot(n, -rd), 0.0, 1.0);
                // Dual counter-rotating spherical granulation (no vertical south->north scroll!)
                // with ridged convective plasma cells, bright faculae, and spectral-accurate limb darkening!
                let n_rot_a = rotate_y(n, time * 0.14);
                let n_rot_b = rotate_y(n, -time * 0.09);
                let g_coarse = fbm3_oct(n_rot_a * 4.8 + vec3<f32>(seed * 7.3), 4);
                let g_fine = fbm3_oct(n_rot_b * 10.5 - vec3<f32>(seed * 11.1), 3);
                let cell = 1.0 - abs(g_coarse * 2.0 - 1.0);
                let gran_cells = 0.45 + 0.90 * pow(cell, 1.35) + 0.24 * g_fine;
                let faculae = smoothstep(0.76, 0.96, g_coarse * 0.65 + g_fine * 0.55) * (1.0 - ndotv * 0.45);
                let limb = mix(0.36, 1.0, pow(ndotv, 0.55));
                let limb_col = pow(max(star_rgb, vec3<f32>(0.02)), vec3<f32>(1.45));
                let rim_col = mix(limb_col * 1.15, star_rgb, pow(ndotv, 0.58));
                photo_col = rim_col * (gran_cells * 2.20 + faculae * 1.25) * limb * flare;
            }
        }

        // Edge-on HH 30 foreground midplane dark dust lane bisecting the protostar & inner corona!
        var dust_lane_t = 1.0;
        if (!is_flyby && scene.flags.x > 0.5 && gas > 0.20) {
            let edge_on = smoothstep(0.18, 0.03, abs(rd.y)) * smoothstep(0.20, 0.65, gas);
            if (edge_on > 0.005) {
                let y_band = abs(p_closest.y) / max(corona_rad * (0.28 + 0.24 * gas), 1e-4);
                let cam_plane = smoothstep(1.2, 0.15, abs(ro.y) / max(cam_dist_s * 0.25, 0.5));
                let lane_profile = exp(-y_band * y_band * 2.2) * cam_plane;
                dust_lane_t = 1.0 - edge_on * lane_profile * 0.86;
            }
        }

        // Premultiplied output: opaque antialiased photosphere + PURE ADDITIVE corona (alpha = sphere_aa)!
        let out_rgb = (photo_col * sphere_aa + corona_col * (1.0 - sphere_aa * 0.85)) * dust_lane_t;
        if (sphere_aa < 0.002 && dot(out_rgb, out_rgb) < 1e-5) {
            discard;
        }
        return vec4<f32>(out_rgb, sphere_aa);
    }

    // === CASE 2: CONTINUOUS DISTANCE-LOD GLINT-TO-SPHERE EMERGENCE & TRUE-SCALE PHOTOMETRIC GLINTS ===
    let cam_dist = max(length(oc), 0.05);
    let ang_rad = rad / cam_dist;
    let ang_off = d_perp / cam_dist;
    // Driven purely by projected angular size so growing protoplanets condense smoothly out of
    // luminous starlit clumps into solid 3D spheres, and True Scale planets shine as crisp pinpoints.
    let solid_blend = select(smoothstep(0.00058, 0.00148, ang_rad), 1.0, selected > 0.5 && ang_rad > 0.00045);
    let glint_weight = 1.0 - solid_blend;

    var embryo_glint = vec3<f32>(0.0);
    if (glint_weight > 0.01) {
        let is_planet = kind >= 1.5;
        let temp_g = body.thermal_spin.x;
        let excess_g = body.thermal_spin.y;
        let ice_w = clamp(body.comp.z * 1.5, 0.0, 1.0);
        let magma_w = clamp((max(excess_g, temp_g - 900.0) - 380.0) / 1200.0, 0.0, 1.0);

        // Angular PSF size (rad) scales cleanly by planetary tier so giants stand out over rocky Pale Blue Dots
        var glint_ang = max(ang_rad, 0.00105);
        var glint_col = mix(vec3<f32>(1.15, 0.74, 0.36), vec3<f32>(0.58, 0.86, 1.32), ice_w);
        var glint_gain = 0.42 + 0.58 * magma_w;
        if (is_planet) {
            if (kind > 7.5) {
                glint_ang = max(ang_rad, 0.00255);
                let hot_j = smoothstep(850.0, 1500.0, temp_g);
                glint_col = mix(vec3<f32>(1.42, 1.16, 0.80), vec3<f32>(2.15, 0.74, 0.34), hot_j);
                glint_gain = 1.25;
            } else if (kind > 6.5) {
                glint_ang = max(ang_rad, 0.00215);
                glint_col = vec3<f32>(0.56, 0.92, 1.45);
                glint_gain = 1.12;
            } else if (kind > 5.5) {
                glint_ang = max(ang_rad, 0.00195);
                glint_col = vec3<f32>(0.84, 0.98, 1.32);
                glint_gain = 1.02;
            } else if (kind > 3.5 && kind < 4.5) {
                glint_ang = max(ang_rad, 0.00175);
                glint_col = vec3<f32>(0.62, 0.96, 1.52);
                glint_gain = 1.08;
            } else if (kind > 2.5 && kind < 3.5) {
                glint_ang = max(ang_rad, 0.00180);
                glint_col = vec3<f32>(2.35, 0.98, 0.34);
                glint_gain = 1.18;
            } else {
                glint_ang = max(ang_rad, 0.00165);
                glint_col = mix(vec3<f32>(1.24, 0.96, 0.68), vec3<f32>(0.82, 1.05, 1.36), ice_w * 0.55);
                glint_gain = 0.95;
            }
        }
        glint_col = mix(glint_col, vec3<f32>(2.45, 1.02, 0.32), magma_w * select(1.0, 0.65, is_planet));

        let g_r = ang_off / glint_ang;
        let g_core = exp(-g_r * g_r * 3.1);
        let g_halo = exp(-g_r * 1.55) * 0.28;
        let g_edge = smoothstep(2.6, 1.35, g_r);
        embryo_glint = glint_col * (g_core + g_halo) * g_edge * glint_gain * glint_weight;
    }

    if (solid_blend < 0.02) {
        if (dot(embryo_glint, embryo_glint) < 1e-5) {
            discard;
        }
        return vec4<f32>(embryo_glint, 0.0);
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
        // Strictly aligned to planet's true equatorial spin plane (matches shadow & 3D moon orbits!)
        let ring_n = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt));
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

                    // Ring-local azimuth (eliminates polar distortion on tilted giants!) + grazing optical depth
                    let rp_loc = rotate_x(rp, -tilt);
                    let r_ang = atan2(rp_loc.z, rp_loc.x);
                    let slant_tau = 1.0 / clamp(abs(denom), 0.18, 1.0);
                    let tau_boost = clamp(0.75 + 0.25 * slant_tau, 1.0, 2.1);

                    if (is_synestia_ring) {
                        // Incandescent post-giant-impact Roche-limit molten silicate & vapor debris ring!
                        let syn_p = vec3<f32>(
                            cos(r_ang) * r_ring * 2.1,
                            r_ring * 3.4 - time * 0.6,
                            sin(r_ang) * r_ring * 2.1,
                        ) + vec3<f32>(seed * 13.1);
                        let syn_n = fbm3_oct(syn_p, 3);
                        let syn_ridge = pow(1.0 - abs(syn_n * 2.0 - 1.0), 2.0);
                        let shear = 0.45 + 0.55 * sin(r_ang * 3.0 + time * 1.9 - r_ring * 6.8 + seed * 14.0);
                        let syn_fade = smoothstep(1.22, 1.38, r_ring) * exp(-(r_ring - 1.22) * 1.35)
                            * smoothstep(2.68, 2.22, r_ring);
                        let roche_t = clamp(1.0 - (r_ring - 1.25) / 1.25, 0.0, 1.0);
                        let molten_col = impact_blackbody(0.22 + 0.64 * roche_t * (0.45 + 0.55 * syn_ridge));
                        let dust_cool = vec3<f32>(0.55, 0.34, 0.22) * (0.25 + 0.75 * shadow);
                        let syn_col = mix(dust_cool, molten_col, clamp(0.32 + 0.68 * roche_t, 0.0, 1.0));
                        let syn_raw = syn_fade * (0.40 + 0.75 * syn_ridge) * shear * abs_ring_s * 0.76 * tau_boost;
                        let syn_a = clamp(1.0 - exp(-syn_raw * 1.35), 0.0, 0.84);
                        ring_premul = vec4<f32>(syn_col * syn_a, syn_a * 0.45) * solid_blend;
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
                        // Forward dust scatter + Cassini opposition surge (backscatter peak on icy particles!)
                        let ring_scatter = 0.55 + 0.65 * hg_phase(cos_ring, 0.44) + 0.48 * hg_phase(-cos_ring, 0.55);
                        let b_ring_warm = smoothstep(1.50, 1.82, r_ring) * smoothstep(2.02, 1.84, r_ring);
                        let base_tint = mix(vec3<f32>(0.78, 0.72, 0.64), vec3<f32>(0.94, 0.84, 0.66), b_ring_warm);
                        let icy_tint = select(
                            base_tint,
                            vec3<f32>(0.58, 0.84, 1.00),
                            kind > 6.5 && kind < 7.5,
                        );
                        let icy_tau = bands * micro_r * c_ring * cassini * encke * icy_fade * abs_ring_s * 0.92 * tau_boost;
                        let icy_alpha = clamp(1.0 - exp(-icy_tau), 0.0, 0.90);
                        let icy_col = icy_tint * ring_scatter * (0.06 + 1.00 * shadow);

                        // 2. Warm luminous spiral PDS 70c circumplanetary accretion sub-disk (Epoch II-III!)
                        let spiral = 0.58 + 0.42 * sin(r_ang * 2.0 + time * 1.4 - r_ring * 5.2 + seed * 9.0);
                        let cpd_fade = smoothstep(1.24, 1.45, r_ring) * exp(-(r_ring - 1.24) * 1.35)
                            * smoothstep(3.05, 2.55, r_ring);
                        let inner_glow = smoothstep(2.1, 1.28, r_ring);
                        let cpd_col = mix(vec3<f32>(0.92, 0.46, 0.18), vec3<f32>(1.85, 1.08, 0.48), inner_glow)
                            * spiral * (0.35 + 0.65 * shadow);
                        let cpd_alpha = clamp(cpd_fade * spiral * abs_ring_s * 0.58 * clamp(tau_boost, 1.0, 1.6), 0.0, 0.76);

                        let final_r_col = mix(icy_col, cpd_col, cpd_t);
                        let final_r_a = mix(icy_alpha, cpd_alpha, cpd_t);
                        // Sub-disk blends partially additive so it glows warmly inside dark ALMA gaps
                        ring_premul = vec4<f32>(final_r_col * final_r_a, final_r_a * mix(1.0, 0.55, cpd_t)) * solid_blend;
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

        // Deterministic per-planet variation traits (synchronized with 2D lineup strip!)
        let h1 = fract(seed * 13.37 + 0.19);
        let h2 = fract(seed * 37.91 + 0.43);
        let h3 = fract(seed * 73.13 + 0.71);

        var albedo = vec3<f32>(0.52, 0.48, 0.44);
        var emissive = vec3<f32>(0.0);
        var spec_strength = 0.04;
        var atmo_col = vec3<f32>(0.0);
        var atmo_strength = 0.0;
        var has_sunset = 0.0;

        if (kind > 7.5) {
            // === GAS GIANT (kind 8): 5 Sudarsky/Juno/Cassini archetypes + JWST Hot Jupiters ===
            let lat = n_local.y;
            let lon = atan2(n_local.z, n_local.x);
            let calm_bands = h1 > 0.24 && h1 < 0.46 && temp_k < 360.0;
            let band_freq = 14.0 + h2 * 13.0;
            let warp_amp = mix(0.08, 0.22, select(h3, h3 * 0.45, calm_bands));

            // Domain-warped zonal shear jets & Kelvin-Helmholtz eddies along belt boundaries
            let warp = fbm3_oct(vec3<f32>(n_local.x * 3.8, lat * 6.5, n_local.z * 3.8) + seed_off, octs);
            let eddy = fbm3_oct(
                vec3<f32>(n_local.x * 7.5 + warp * 1.4, (lat + warp * 0.14) * 14.0, n_local.z * 7.5) + seed_off,
                max(octs - 1, 2),
            );
            let jet_lat = lat + (warp - 0.5) * warp_amp;
            let band_primary = sin(jet_lat * band_freq + seed * 11.0) * 0.5 + 0.5;
            let band_fine = sin(jet_lat * (band_freq * 2.15) + eddy * 2.4 + seed * 5.0) * 0.5 + 0.5;

            var zone_hi = vec3<f32>(0.94, 0.87, 0.74);
            var belt_mid = vec3<f32>(0.68, 0.38, 0.21);
            var belt_deep = vec3<f32>(0.46, 0.24, 0.15);
            var pole_col = vec3<f32>(0.30, 0.38, 0.52);
            var oval_col = vec3<f32>(0.84, 0.32, 0.16);
            var show_oval = 0.0;

            if (h1 < 0.24) {
                // 1. Classic Juno Jupiter: cream ammonia zones, terracotta/rust belts, slate-blue polar cyclones
                zone_hi = vec3<f32>(0.95, 0.88, 0.75);
                belt_mid = vec3<f32>(0.70, 0.36, 0.19);
                belt_deep = vec3<f32>(0.45, 0.22, 0.13);
                pole_col = vec3<f32>(0.28, 0.37, 0.54);
                oval_col = vec3<f32>(0.86, 0.29, 0.14);
                atmo_col = vec3<f32>(0.94, 0.76, 0.52);
                show_oval = 1.0;
            } else if (h1 < 0.46) {
                // 2. Silky Champagne Saturn: butterscotch-ivory laminar bands & muted teal-olive polar hexagon
                zone_hi = vec3<f32>(0.96, 0.90, 0.74);
                belt_mid = vec3<f32>(0.78, 0.65, 0.45);
                belt_deep = vec3<f32>(0.64, 0.52, 0.36);
                pole_col = vec3<f32>(0.38, 0.46, 0.48);
                atmo_col = vec3<f32>(0.96, 0.86, 0.62);
            } else if (h1 < 0.68) {
                // 3. Sudarsky Class II Water-Cloud Giant: bright pearlescent ivory & powder-steel blue decks!
                zone_hi = vec3<f32>(0.92, 0.94, 0.97);
                belt_mid = vec3<f32>(0.46, 0.60, 0.78);
                belt_deep = vec3<f32>(0.26, 0.38, 0.58);
                pole_col = vec3<f32>(0.18, 0.26, 0.44);
                oval_col = vec3<f32>(0.88, 0.74, 0.56);
                atmo_col = vec3<f32>(0.64, 0.82, 1.0);
                show_oval = select(0.0, 0.85, h3 > 0.38);
            } else if (h1 < 0.85) {
                // 4. Deep Espresso-Bronze Super-Jupiter: dark mahogany & copper storm bands with ivory eddies
                zone_hi = vec3<f32>(0.86, 0.72, 0.54);
                belt_mid = vec3<f32>(0.44, 0.25, 0.16);
                belt_deep = vec3<f32>(0.24, 0.14, 0.11);
                pole_col = vec3<f32>(0.22, 0.20, 0.26);
                oval_col = vec3<f32>(0.94, 0.86, 0.72);
                atmo_col = vec3<f32>(0.88, 0.62, 0.40);
                show_oval = 0.9;
            } else {
                // 5. Dusty Apricot / Rose-Ochre Giant: warm blush-terracotta & cream bands + indigo polar hood
                zone_hi = vec3<f32>(0.95, 0.84, 0.76);
                belt_mid = vec3<f32>(0.76, 0.44, 0.36);
                belt_deep = vec3<f32>(0.50, 0.26, 0.25);
                pole_col = vec3<f32>(0.30, 0.28, 0.44);
                oval_col = vec3<f32>(0.92, 0.52, 0.34);
                atmo_col = vec3<f32>(0.96, 0.68, 0.56);
                show_oval = select(0.0, 0.85, h2 > 0.35);
            }

            let j_zone = mix(zone_hi, belt_mid, band_primary);
            let j_belt = mix(belt_deep, zone_hi, band_fine * 0.55 + eddy * 0.45);
            albedo = mix(j_zone, j_belt, select(0.42, 0.30, calm_bands));

            if (show_oval > 0.1) {
                let oval_lat = mix(-0.36, 0.34, h3);
                let oval_lon = fract(seed * 4.7) * 6.2831853 - 3.1415926;
                var dlon = lon - oval_lon;
                if (dlon > 3.1415926) { dlon -= 6.2831853; }
                if (dlon < -3.1415926) { dlon += 6.2831853; }
                let ov_r2 = pow((lat - oval_lat) / (0.095 + 0.035 * h2), 2.0) + pow(dlon / (0.24 + 0.09 * h2), 2.0);
                if (ov_r2 < 2.2) {
                    let ov_core = exp(-ov_r2 * 1.9);
                    let ov_collar = exp(-pow(sqrt(ov_r2) - 1.02, 2.0) * 14.0);
                    albedo = mix(albedo, zone_hi, ov_collar * 0.46 * show_oval);
                    albedo = mix(albedo, oval_col, ov_core * 0.82 * show_oval);
                }
            }

            let pole_hood = smoothstep(0.73, 0.95, abs(lat) + (eddy - 0.5) * 0.08);
            albedo = mix(albedo, pole_col, pole_hood * 0.50);

            // Sudarsky Class IV-V Scorching Hot Jupiter: deep obsidian-indigo alkali clouds +
            // eastward-advected incandescent crimson-amber thermal rifts (high contrast under AgX!)
            let kh_glow = clamp((excess_k - 320.0) / 1600.0, 0.0, 1.0);
            if (temp_k > 820.0) {
                let hot_t = clamp((temp_k - 820.0) / 950.0, 0.0, 1.0);
                let dark_alkali = mix(
                    mix(vec3<f32>(0.018, 0.014, 0.035), vec3<f32>(0.036, 0.020, 0.042), h1),
                    vec3<f32>(0.058, 0.034, 0.068),
                    band_fine,
                );
                albedo = mix(albedo, dark_alkali, hot_t * 0.96);
                let east_dir = normalize(rotate_y(light_dir, 0.35));
                let hotspot_bias = 0.28 + 0.72 * smoothstep(-0.25, 0.92, dot(n, east_dir));
                let rift_field = 1.0 - abs(
                    fbm3_oct(vec3<f32>(n_local.x * 5.2, lat * 12.0, n_local.z * 5.2) + seed_off * 1.4, max(octs - 1, 2)) * 2.0 - 1.0,
                );
                let cloud_rifts = pow(clamp(rift_field * (0.55 + 0.55 * (1.0 - band_primary)), 0.0, 1.0), 3.4);
                let thermal_col = mix(vec3<f32>(1.15, 0.14, 0.01), vec3<f32>(2.35, 0.62, 0.06), cloud_rifts);
                emissive += thermal_col * (0.04 + 1.45 * cloud_rifts) * hotspot_bias * max(hot_t, kh_glow * 0.65);
                atmo_col = mix(atmo_col, vec3<f32>(0.78, 0.34, 0.90), hot_t * 0.65);
            } else if (kh_glow > 0.01) {
                let rift_kh = pow(clamp(1.0 - band_primary, 0.0, 1.0), 1.8);
                emissive += vec3<f32>(1.15, 0.42, 0.12) * kh_glow * (0.10 + 0.55 * rift_kh);
            }
            atmo_strength = 0.36;
            has_sunset = 0.62;
        } else if (kind > 6.5) {
            // === ICE GIANT (kind 7): Stormy Cobalt Neptune, Aquamarine Uranus, Seafoam-Teal & Deep Indigo ===
            let lat = n_local.y;
            let lon = atan2(n_local.z, n_local.x);
            let turb = fbm3_oct(n_local * (3.6 + h2 * 1.8) + seed_off, octs);
            let bands = sin((lat + (turb - 0.5) * 0.18) * (8.5 + h2 * 8.0) + seed * 6.0) * 0.5 + 0.5;
            if (h1 < 0.36) {
                // Deep stormy Neptune with white methane cirrus streaks & Great Dark Spot
                albedo = mix(vec3<f32>(0.07, 0.22, 0.68), vec3<f32>(0.24, 0.54, 0.94), 0.24 + 0.62 * bands);
                let cirrus = smoothstep(0.66, 0.85, fbm3_oct(vec3<f32>(n_local.x * 4.5, lat * 18.0, n_local.z * 4.5) + seed_off * 1.7, max(octs - 1, 2)));
                albedo = mix(albedo, vec3<f32>(0.88, 0.95, 1.0), cirrus * 0.54);
                let spot_r2 = pow((lat + mix(0.14, 0.32, h3)) / 0.12, 2.0) + pow((lon - 0.6) / 0.28, 2.0);
                albedo = mix(albedo, vec3<f32>(0.04, 0.11, 0.42), exp(-spot_r2 * 2.4) * 0.55);
                atmo_col = vec3<f32>(0.36, 0.76, 1.0);
            } else if (h1 < 0.70) {
                // Serene pale aquamarine / glacial-cyan Uranus with soft polar hood
                albedo = mix(vec3<f32>(0.34, 0.76, 0.82), vec3<f32>(0.70, 0.94, 0.95), 0.34 + 0.52 * bands);
                let hood = smoothstep(0.55, 0.92, abs(lat));
                albedo = mix(albedo, vec3<f32>(0.82, 0.96, 0.98), hood * 0.44);
                atmo_col = vec3<f32>(0.52, 0.92, 1.0);
            } else {
                // Rich turquoise-jade / deep ocean-teal ice giant with creamy methane cloud belts
                albedo = mix(vec3<f32>(0.08, 0.42, 0.52), vec3<f32>(0.34, 0.78, 0.74), 0.28 + 0.58 * bands);
                let cirrus = smoothstep(0.64, 0.84, fbm3_oct(vec3<f32>(n_local.x * 5.0, lat * 14.0, n_local.z * 5.0) + seed_off, 2));
                albedo = mix(albedo, vec3<f32>(0.86, 0.96, 0.94), cirrus * 0.44);
                atmo_col = vec3<f32>(0.38, 0.88, 0.86);
            }
            atmo_strength = 0.72;
            spec_strength = 0.16;
            has_sunset = 0.42;
        } else if (kind > 5.5) {
            // === SUB-NEPTUNE (kind 6): Diverse Hycean teal, cerulean-blue, twilight-indigo & warm amber-haze ===
            let lat = n_local.y;
            let haze = fbm3_oct(n_local * 4.4 + seed_off, octs);
            let bands = sin((lat + (haze - 0.5) * 0.24) * (9.0 + h2 * 7.0) + seed * 5.0) * 0.5 + 0.5;
            if (h1 < 0.35) {
                albedo = mix(vec3<f32>(0.15, 0.28, 0.58), vec3<f32>(0.50, 0.74, 0.94), bands * 0.62 + haze * 0.38);
                atmo_col = vec3<f32>(0.48, 0.78, 1.0);
            } else if (h1 < 0.68) {
                // Seafoam-jade Hycean water-cloud mini-Neptune
                albedo = mix(vec3<f32>(0.10, 0.40, 0.46), vec3<f32>(0.46, 0.82, 0.78), bands * 0.58 + haze * 0.42);
                atmo_col = vec3<f32>(0.42, 0.90, 0.86);
            } else {
                // Dusty twilight periwinkle-lavender photochemical haze mini-Neptune
                albedo = mix(vec3<f32>(0.24, 0.22, 0.48), vec3<f32>(0.62, 0.58, 0.82), bands * 0.60 + haze * 0.40);
                atmo_col = vec3<f32>(0.68, 0.64, 1.0);
            }
            let mist = smoothstep(0.62, 0.85, haze);
            albedo = mix(albedo, vec3<f32>(0.84, 0.92, 0.98), mist * 0.32);
            atmo_strength = 0.80;
            spec_strength = 0.12;
            has_sunset = 0.68;
        } else if (kind > 3.5 && kind < 4.5) {
            // === OCEAN WORLD (kind 4): Varied Archipelagos, Earth Biomes, Autumnal Worlds & Cryo-Oceans ===
            let cont_freq = 2.8 + h3 * 2.1;
            let cont = fbm3_oct(n_local * cont_freq + seed_off, octs);
            let relief = fbm3_oct(n_local * 9.5 - seed_off * 1.1, max(octs - 1, 2));
            let cloud_warp = fbm3_oct(n_local * 3.0 + vec3<f32>(time * 0.02, 0.0, 0.0), max(octs - 1, 2));
            let n_cloud_base = rotate_y(n_local, time * 0.045);
            let l_cloud = rotate_y(rotate_y(rotate_x(light_dir, -tilt), -spin), time * 0.045);
            let l_tan = l_cloud - n_cloud_base * dot(l_cloud, n_cloud_base);
            let cloud_p = n_cloud_base * (4.2 + h2 * 1.6) + vec3<f32>(cloud_warp * 0.9, 0.0, cloud_warp * 0.6) + seed_off * 1.3;
            let clouds = fbm3_oct(cloud_p, octs);
            let cloud_sh = fbm3_oct(cloud_p + l_tan * 0.09, max(octs - 1, 2));

            // Vary ocean coverage continuously from continental super-Earth -> Earth -> tropical archipelago!
            let sea_bias = mix(-0.06, 0.09, h1);
            let sea_level = clamp(0.52 + sea_bias - water_f * 0.40, 0.34, 0.62);
            let is_ocean = smoothstep(sea_level + 0.032, sea_level - 0.032, cont);
            let shallow_shelf = smoothstep(sea_level - 0.09, sea_level - 0.01, cont) * is_ocean;
            let deep_water = mix(vec3<f32>(0.02, 0.14, 0.44), vec3<f32>(0.02, 0.22, 0.46), h2);
            let shallow_water = mix(vec3<f32>(0.06, 0.44, 0.68), vec3<f32>(0.10, 0.56, 0.62), h1);
            let ocean_col = mix(deep_water, shallow_water, shallow_shelf);

            // Diverse multi-biome continents: emerald Earth, boreal teal-spruce, or warm russet/ochre flora!
            let aridity = smoothstep(0.18, 0.55, 1.0 - abs(n_local.y)) * smoothstep(sea_level + 0.05, sea_level + 0.20, cont);
            var forest = mix(vec3<f32>(0.10, 0.35, 0.15), vec3<f32>(0.22, 0.44, 0.20), relief);
            var desert = vec3<f32>(0.64, 0.49, 0.31);
            if (h2 > 0.72) {
                // Red/copper-foliage cool-star habitable biome + golden savanna
                forest = mix(vec3<f32>(0.36, 0.18, 0.14), vec3<f32>(0.54, 0.32, 0.18), relief);
                desert = vec3<f32>(0.72, 0.58, 0.38);
            } else if (h2 > 0.40) {
                // Deep pine-teal boreal highlands + terracotta badlands
                forest = mix(vec3<f32>(0.08, 0.28, 0.24), vec3<f32>(0.18, 0.40, 0.30), relief);
                desert = vec3<f32>(0.62, 0.40, 0.26);
            }
            var land_col = mix(forest, desert, aridity * 0.72);
            let peaks = smoothstep(sea_level + 0.24, sea_level + 0.38, cont + (relief - 0.5) * 0.16);
            land_col = mix(land_col, vec3<f32>(0.86, 0.89, 0.94), peaks * 0.75);
            albedo = mix(land_col, ocean_col, is_ocean);

            // Temperature-responsive polar ice caps (cold < 268 K cryo-oceans grow sweeping glacial caps!)
            let cold_t = clamp((276.0 - temp_k) / 30.0, 0.0, 1.0);
            let cap_lat = mix(0.75, 0.44, cold_t);
            let ice_cap = smoothstep(cap_lat, cap_lat + 0.13, abs(n_local.y) + (cont - 0.5) * 0.14);
            albedo = mix(albedo, vec3<f32>(0.92, 0.96, 1.0), ice_cap);

            let bump_lod_o = smoothstep(0.012, 0.028, ang_rad) * (1.0 - is_ocean);
            if (bump_lod_o > 0.01) {
                n = apply_local_bump(n_local, 8.5, seed_off, 0.08 * bump_lod_o, spin, tilt);
            }

            let sh_mask = smoothstep(0.54, 0.76, cloud_sh) * 0.34;
            albedo *= (1.0 - sh_mask);
            let cloud_cov = mix(0.58, 0.84, h3);
            let cloud_mask = smoothstep(0.49, 0.75, clouds) * cloud_cov;
            albedo = mix(albedo, vec3<f32>(0.97, 0.98, 1.0), cloud_mask);
            spec_strength = mix(0.05, 0.62, is_ocean * (1.0 - cloud_mask));
            atmo_col = mix(vec3<f32>(0.28, 0.66, 1.0), vec3<f32>(0.36, 0.82, 0.96), h1 * 0.5);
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
            // === TERRESTRIAL / SUPER-EARTH: 6 Distinct Rocky & Icy Archetypes (breaks Venus clone monopoly!) ===
            let terrain = fbm3_oct(n_local * (4.2 + h3 * 1.8) + seed_off, octs);
            let detail = fbm3_oct(n_local * 11.4 - seed_off * 1.4, max(octs - 1, 2));
            let is_icy = water_f > 0.25;
            // Only ~1 in 3 warm rocky worlds develops a thick runaway Venusian sulfuric shroud!
            let is_venus = !is_icy && temp_k > 355.0 && temp_k < 780.0 && iron_f < 0.36 && (kind > 2.5) && (h1 < 0.30);
            let is_mercury = !is_icy && !is_venus && (iron_f > 0.36 || (temp_k > 420.0 && h1 < 0.64));
            let is_desert = !is_icy && !is_venus && !is_mercury && temp_k > 315.0;

            if (is_venus) {
                // Thick swirling sulfuric acid cloud chevrons (pale cream-gold Venus vs burnt-amber super-Venus)
                let lat = n_local.y;
                let swirl = fbm3_oct(vec3<f32>(n_local.x * 3.4, lat * 5.2, n_local.z * 3.4) + seed_off + vec3<f32>(time * 0.03, 0.0, 0.0), octs);
                let chev = sin((lat * (8.0 + h2 * 5.0) + swirl * 3.6) + seed * 8.0) * 0.5 + 0.5;
                let v_dark = mix(vec3<f32>(0.76, 0.54, 0.26), vec3<f32>(0.68, 0.40, 0.20), h2);
                let v_bright = mix(vec3<f32>(0.97, 0.89, 0.64), vec3<f32>(0.94, 0.76, 0.48), h2);
                albedo = mix(v_dark, v_bright, 0.32 + 0.56 * chev);
                atmo_col = mix(vec3<f32>(1.0, 0.84, 0.44), vec3<f32>(1.0, 0.68, 0.34), h2);
                atmo_strength = 0.78;
                has_sunset = 0.85;
            } else {
                let bump_lod_r = smoothstep(0.012, 0.028, ang_rad);
                if (bump_lod_r > 0.01) {
                    n = apply_local_bump(n_local, 8.5, seed_off, 0.11 * bump_lod_r, spin, tilt);
                }
                if (is_icy) {
                    // Europa ice lineae vs Pluto nitrogen plains & deep maroon tholin basins!
                    let lineae = pow(1.0 - abs(fbm3_oct(n_local * 9.2 + seed_off, max(octs - 1, 2)) * 2.0 - 1.0), 5.0);
                    if (h1 > 0.55) {
                        let pluto_ice = mix(vec3<f32>(0.72, 0.66, 0.62), vec3<f32>(0.94, 0.90, 0.86), smoothstep(0.32, 0.72, terrain));
                        albedo = mix(vec3<f32>(0.42, 0.18, 0.15), pluto_ice, smoothstep(0.36, 0.62, terrain));
                        atmo_col = vec3<f32>(0.54, 0.76, 1.0);
                    } else {
                        let ice_base = mix(vec3<f32>(0.54, 0.68, 0.84), vec3<f32>(0.92, 0.96, 1.0), smoothstep(0.30, 0.74, terrain * 0.65 + detail * 0.35));
                        albedo = mix(ice_base, vec3<f32>(0.58, 0.36, 0.26), lineae * 0.58);
                        atmo_col = vec3<f32>(0.56, 0.82, 1.0);
                    }
                    spec_strength = 0.24;
                    atmo_strength = 0.24;
                } else if (is_mercury) {
                    // Silver-graphite Mercury vs dark volcanic charcoal basalt vs warm bronze-ash scorched rock!
                    let craters = smoothstep(0.24, 0.78, detail);
                    var rego_lo = vec3<f32>(0.22, 0.21, 0.22);
                    var rego_hi = vec3<f32>(0.64, 0.60, 0.56);
                    if (h2 < 0.35) {
                        // Dark volcanic charcoal/obsidian airless world with bright ray craters
                        rego_lo = vec3<f32>(0.11, 0.11, 0.13);
                        rego_hi = vec3<f32>(0.40, 0.38, 0.42);
                    } else if (h2 > 0.68) {
                        // Warm bronze-ash scorched silicate world
                        rego_lo = vec3<f32>(0.26, 0.20, 0.17);
                        rego_hi = vec3<f32>(0.68, 0.54, 0.44);
                    }
                    albedo = mix(rego_lo, rego_hi, smoothstep(0.28, 0.76, terrain)) * (0.72 + 0.42 * craters);
                    spec_strength = 0.06;
                } else if (is_desert) {
                    // Scorched Dune / Arrakis canyon desert world: sienna dunes, dark volcanic shields & golden haze!
                    let craters = smoothstep(0.25, 0.76, detail);
                    let shield = vec3<f32>(0.24, 0.16, 0.13);
                    let ochre = mix(vec3<f32>(0.76, 0.44, 0.22), vec3<f32>(0.84, 0.60, 0.32), h2);
                    let dune = vec3<f32>(0.92, 0.76, 0.52);
                    albedo = mix(shield, mix(ochre, dune, smoothstep(0.46, 0.82, terrain)), smoothstep(0.26, 0.68, terrain)) * (0.80 + 0.30 * craters);
                    atmo_col = vec3<f32>(0.96, 0.68, 0.38);
                    atmo_strength = 0.34;
                    has_sunset = 0.55;
                } else if (h1 > 0.52) {
                    // Cool Slate-Olive / Volcanic Basalt Temperate World with misty pale-blue thin air
                    let craters = smoothstep(0.26, 0.74, detail);
                    let basalt = vec3<f32>(0.18, 0.20, 0.23);
                    let highland = mix(vec3<f32>(0.42, 0.44, 0.40), vec3<f32>(0.54, 0.48, 0.38), h2);
                    let dust = vec3<f32>(0.70, 0.68, 0.62);
                    albedo = mix(basalt, mix(highland, dust, smoothstep(0.52, 0.82, terrain)), smoothstep(0.30, 0.72, terrain)) * (0.78 + 0.34 * craters);
                    if (temp_k < 275.0) {
                        let polar_frost = smoothstep(0.76, 0.90, abs(n_local.y) + (terrain - 0.5) * 0.10);
                        albedo = mix(albedo, vec3<f32>(0.92, 0.94, 0.98), polar_frost * 0.78);
                    }
                    atmo_col = vec3<f32>(0.62, 0.78, 0.96);
                    atmo_strength = 0.32;
                    has_sunset = 0.45;
                } else {
                    // Classic Rusty Martian iron-oxide highlands, dark basaltic basins & polar frost caps
                    let craters = smoothstep(0.26, 0.74, detail);
                    let basalt = vec3<f32>(0.26, 0.16, 0.13);
                    let rust = vec3<f32>(0.78, 0.38, 0.20);
                    let dust = vec3<f32>(0.88, 0.58, 0.36);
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
            let ring_n_sh = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt));
            let d_l = dot(light_dir, ring_n_sh);
            if (abs(d_l) > 1.0e-4) {
                let tl = -dot(hit_p - center, ring_n_sh) / d_l;
                if (tl > 0.0) {
                    let r_hit = length((hit_p - center) + light_dir * tl) / max(rad, 1.0e-5);
                    let cpd_sh = smoothstep(0.10, 0.36, gas);
                    let r_out_sh = mix(2.45, 3.05, cpd_sh);
                    if (r_hit > 1.26 && r_hit < r_out_sh) {
                        let b_sh = mix(
                            0.56 + 0.44 * sin(r_hit * 48.0 + seed * 15.0) * cos(r_hit * 21.0),
                            0.72,
                            cpd_sh,
                        );
                        let c_sh = mix(1.0 - 0.88 * exp(-pow((r_hit - 1.88) / 0.056, 2.0)), 1.0, cpd_sh);
                        let f_sh = smoothstep(1.26, 1.38, r_hit) * smoothstep(r_out_sh, r_out_sh - 0.16, r_hit);
                        ring_shadow_on_planet = 1.0 - clamp(b_sh * c_sh * f_sh * ring_s * mix(0.74, 0.48, cpd_sh), 0.0, 0.78);
                    }
                }
            }
        }

        let ndotl = dot(n, light_dir);
        let diff_base = clamp((ndotl + 0.05) / 1.05, 0.0, 1.0);
        let diffuse = pow(diff_base, select(1.05, 0.92, kind > 6.5)) * ring_shadow_on_planet;
        // Soft atmospheric limb darkening on deep gas/ice giants
        let limb_dark = select(1.0, mix(0.68, 1.0, pow(ndotv, 0.35)), kind > 6.5);
        // Deep Cassini nightsides in cleared systems + subtle nebular bounce light while embedded in gas!
        let r_body = length(center);
        let bounce_tint = mix(vec3<f32>(0.95, 0.58, 0.28), vec3<f32>(0.34, 0.58, 0.95), smoothstep(scene.time_and_disk.w * 0.7, scene.time_and_disk.w * 1.4, r_body));
        let ambient_vec = vec3<f32>(0.0065) + bounce_tint * (0.036 * gas);

        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 52.0) * spec_strength * max(ndotl, 0.0) * ring_shadow_on_planet;
        let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.42);

        var sphere_col = albedo * limb_dark * (ambient_vec + star_tint * diffuse * 1.08) + star_tint * spec + emissive;
        // Subtle ring-shine bounce light onto planet nightside (molten orange for synestia, silvery-gold for icy rings!)
        if (abs_ring_s > 0.05) {
            let eq_w = 1.0 - abs(n_local.y) * 0.65;
            let night_w = 1.0 - clamp(ndotl * 1.4, 0.0, 1.0);
            if (is_synestia_ring) {
                sphere_col += albedo * vec3<f32>(0.55, 0.16, 0.03) * abs_ring_s * eq_w * (0.35 + 0.65 * night_w);
            } else {
                sphere_col += albedo * vec3<f32>(0.055, 0.050, 0.044) * ring_s * eq_w * night_w;
            }
        }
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

    // Smoothly crossfade luminous accreting embryo glint into the emerging solid sphere!
    if (glint_weight > 0.01) {
        out = vec4<f32>(out.rgb + embryo_glint, out.a);
    }

    // Pure-additive dayside-weighted atmospheric / molten vapor halo outside planet silhouette
    // Smoothly faded to zero strictly inside the billboard quad & gated by solid_blend!
    let glow_k = clamp((body.thermal_spin.y - 380.0) / 1600.0, 0.0, 1.0);
    let limb_dir = safe_norm3(p_closest, vec3<f32>(1.0, 0.0, 0.0));
    let sun_dir = safe_norm3(-center, vec3<f32>(1.0, 0.0, 0.0));
    let day_halo = mix(0.10 + 0.90 * smoothstep(-0.22, 0.58, dot(limb_dir, sun_dir)), 1.0, glow_k);
    let halo_s = select(0.12, 0.26, kind > 6.5) + glow_k * 0.44;
    let halo_edge_fade = smoothstep(1.88, 1.12, r_norm);
    let halo = exp(-max(r_norm - 0.96, 0.0) * 8.2) * halo_s * day_halo * halo_edge_fade * (1.0 - sphere_aa * 0.92) * solid_blend;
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
