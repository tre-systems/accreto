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
    // Up to 3 active stars (xyz = pos AU, w = visual radius; 0 if inactive)
    star_pos_rad: array<vec4<f32>, 3>,
    // Matching linear RGB + effective luminosity (xyz = RGB, w = lum; 0 if inactive)
    star_col_lum: array<vec4<f32>, 3>,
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
    @location(0) ray_vec: vec3<f32>,
    @location(1) @interpolate(flat) instance_id: u32,
    @location(2) quad_uv: vec2<f32>,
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
        culled.ray_vec = vec3<f32>(0.0, 0.0, 1.0);
        culled.instance_id = ii;
        culled.quad_uv = vec2<f32>(0.0);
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

    let quad_rel = (right * corner.x + up * corner.y) * quad_half
        + to_cam * (billboard_rad * cam_shift);
    let quad_pos = billboard_center + quad_rel;

    var out: VsOut;
    out.clip_pos = scene.view_proj * vec4<f32>(quad_pos, 1.0);
    // Camera-relative ray vector avoids f32 cancellation when inspecting distant outer worlds!
    out.ray_vec = c_rel + quad_rel;
    out.instance_id = ii;
    out.quad_uv = corner;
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

fn hash33(p: vec3<f32>) -> vec3<f32> {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

// Fast 3D cellular impact crater field (2x2x2 Worley neighborhood):
// returns x = surface elevation (-bowl + raised rim), y = sharp rim highlight, z = fresh bright ejecta rays
fn crater_field(p: vec3<f32>) -> vec3<f32> {
    let cell = floor(p);
    let frac = fract(p);
    var elev = 0.0;
    var rim_acc = 0.0;
    var ejecta = 0.0;
    for (var dz = 0; dz <= 1; dz = dz + 1) {
        for (var dy = 0; dy <= 1; dy = dy + 1) {
            for (var dx = 0; dx <= 1; dx = dx + 1) {
                let off = vec3<f32>(f32(dx), f32(dy), f32(dz)) - 0.5;
                let c_id = cell + floor(frac + off);
                let rnd = hash33(c_id);
                if (rnd.x > 0.36) {
                    let center = c_id + vec3<f32>(0.18) + rnd * 0.64;
                    let dp = p - center;
                    let d = length(dp);
                    let cr = mix(0.12, 0.42, rnd.y * rnd.y);
                    let u = d / cr;
                    if (u < 1.85) {
                        // Gentle realistic impact bowl + crisp annular rim + subtle outer ejecta rays
                        let bowl = -max(1.0 - u * u, 0.0) * 0.46;
                        let rim = exp(-pow((u - 0.96) / 0.21, 2.0)) * 0.25;
                        elev += (bowl + rim) * cr;
                        rim_acc = max(rim_acc, rim * 1.45);
                        if (rnd.z > 0.78 && u > 0.75) {
                            let ray_ang = atan2(dp.y + dp.z * 0.6, dp.x - dp.z * 0.4);
                            let rays = pow(0.5 + 0.5 * sin(ray_ang * (7.0 + floor(rnd.y * 5.0)) + rnd.z * 19.0), 3.0);
                            ejecta = max(ejecta, exp(-(u - 0.85) * 2.2) * (0.35 + 0.65 * rays) * (1.0 - smoothstep(1.0, 1.85, u)));
                        }
                    }
                }
            }
        }
    }
    return vec3<f32>(elev, rim_acc, ejecta);
}

// Physically based Oren-Nayar / Lommel-Seeliger regolith reflectance (Apollo / MESSENGER photometry):
// flattens limb brightness on cratered silicate regolith, sharpens shadow terminator, adds backscatter surge!
fn regolith_diffuse(ndotl: f32, ndotv: f32, vdotl: f32, roughness: f32) -> f32 {
    let mu0 = max(ndotl, 0.0);
    let mu = max(ndotv, 0.02);
    if (mu0 <= 0.0) {
        return 0.0;
    }
    let ls = (2.0 * mu0) / (mu0 + mu + 0.08);
    let rough_diff = mix(mu0, ls * 0.88 + mu0 * 0.16, clamp(roughness, 0.0, 1.0));
    let surge = 1.0 + 0.24 * roughness * pow(clamp(vdotl * 0.5 + 0.5, 0.0, 1.0), 6.0);
    return rough_diff * surge;
}

// Microfacet GGX ocean sun-glint + broad wind-roughened capillary wave shimmer (Apollo / DSCOVR EPIC optics)
fn ocean_ggx_glint(ndoth: f32, ndotv: f32, ndotl: f32, vdoth: f32) -> f32 {
    if (ndotl <= 0.0 || ndotv <= 0.0) {
        return 0.0;
    }
    let f_schlick = 0.025 + 0.975 * pow(clamp(1.0 - vdoth, 0.0, 1.0), 5.0);
    let a1 = 0.0056;
    let d1_den = ndoth * ndoth * (a1 - 1.0) + 1.0;
    let d1 = a1 / max(3.1415926 * d1_den * d1_den, 1e-4);
    let a2 = 0.058;
    let d2_den = ndoth * ndoth * (a2 - 1.0) + 1.0;
    let d2 = a2 / max(3.1415926 * d2_den * d2_den, 1e-4);
    let g_vis = 1.0 / max(4.0 * ndotv * ndotl + 0.12, 0.12);
    return min((d1 * 0.11 + d2 * 0.32) * f_schlick * g_vis * ndotl, 2.8);
}

// Shared Cassini-grade aperiodic radial ring optical-depth profile (C, B, Cassini Div, A, Encke, Keeler, F)
// Guarantees identical ringlet & Cassini Division geometry on BOTH the rings and the shadow cast onto clouds!
fn cassini_ring_profile(r_ring: f32, seed: f32) -> vec2<f32> {
    let s1 = sin(r_ring * 46.0 + seed * 15.0);
    let s2 = cos(r_ring * 23.7 - seed * 9.3);
    let s3 = sin(r_ring * 118.0 + seed * 31.0);
    let s4 = cos(r_ring * 215.0 + s1 * 1.4);
    let ringlets = clamp(0.62 + 0.24 * s1 * s2 + 0.11 * s3 + 0.07 * s4, 0.18, 1.15);

    let c_ring = smoothstep(1.25, 1.33, r_ring) * mix(0.24, 1.0, smoothstep(1.47, 1.54, r_ring));
    let b_boost = 1.0 + 0.32 * smoothstep(1.52, 1.62, r_ring) * (1.0 - smoothstep(1.82, 1.88, r_ring));
    let a_shelf = mix(1.0, 0.72, smoothstep(1.94, 2.02, r_ring));
    let outer_edge = 1.0 - smoothstep(2.31, 2.36, r_ring);

    let cassini = 1.0 - 0.94 * exp(-pow((r_ring - 1.895) / 0.048, 2.0));
    let huygens = 0.26 * exp(-pow((r_ring - 1.862) / 0.008, 2.0));
    let encke = 1.0 - 0.82 * exp(-pow((r_ring - 2.225) / 0.015, 2.0));
    let keeler = 1.0 - 0.65 * exp(-pow((r_ring - 2.312) / 0.009, 2.0));
    let f_ring = 0.42 * exp(-pow((r_ring - 2.415) / 0.014, 2.0));

    let tau = max(c_ring * b_boost * a_shelf * outer_edge * ringlets * max(cassini, huygens) * encke * keeler, f_ring);
    let b_warmth = smoothstep(1.48, 1.64, r_ring) * (1.0 - smoothstep(1.86, 1.96, r_ring));
    return vec2<f32>(tau, b_warmth);
}

// Shared outer atmospheric tint & optical scale strength (ensures airless Mercury gets ZERO fake aura!)
fn planet_outer_atmo(
    kind: f32,
    h1: f32,
    h2: f32,
    iron_f: f32,
    water_f: f32,
    temp_k: f32,
    excess_k: f32,
) -> vec4<f32> {
    let glow_k = clamp((excess_k - 380.0) / 1600.0, 0.0, 1.0);
    if (glow_k > 0.25 || (kind > 1.5 && kind < 2.5)) {
        return vec4<f32>(1.45, 0.42, 0.10, 0.34 + 0.36 * glow_k);
    }
    if (kind > 7.5) {
        if (temp_k > 820.0) {
            return vec4<f32>(0.88, 0.36, 0.82, 0.36);
        }
        let j_col = select(vec3<f32>(0.94, 0.78, 0.56), vec3<f32>(0.62, 0.82, 1.0), h1 >= 0.46 && h1 < 0.68);
        return vec4<f32>(j_col, 0.26);
    }
    if (kind > 6.5) {
        let i_col = select(vec3<f32>(0.36, 0.78, 1.0), vec3<f32>(0.44, 0.90, 0.92), h1 >= 0.36);
        return vec4<f32>(i_col, 0.42);
    }
    if (kind > 5.5) {
        let s_col = select(vec3<f32>(0.46, 0.82, 1.0), vec3<f32>(0.68, 0.64, 1.0), h1 >= 0.68);
        return vec4<f32>(s_col, 0.46);
    }
    if (kind > 3.5 && kind < 4.5) {
        return vec4<f32>(0.28, 0.68, 1.0, 0.54);
    }
    let is_icy = water_f > 0.25;
    let is_venus = !is_icy && temp_k > 355.0 && temp_k < 780.0 && iron_f < 0.36 && (kind > 2.5) && (h1 < 0.30);
    let is_mercury = !is_icy && !is_venus && (iron_f > 0.36 || (temp_k > 420.0 && h1 < 0.64));
    if (is_venus) {
        return vec4<f32>(mix(vec3<f32>(1.0, 0.84, 0.46), vec3<f32>(1.0, 0.68, 0.34), h2), 0.48);
    }
    if (is_mercury && kind < 4.5) {
        return vec4<f32>(0.0, 0.0, 0.0, 0.0);
    }
    if (kind > 4.5 && kind < 5.5) {
        return vec4<f32>(0.48, 0.78, 1.0, 0.36);
    }
    if (is_icy) {
        return vec4<f32>(0.54, 0.80, 1.0, 0.14);
    }
    return vec4<f32>(select(vec3<f32>(0.92, 0.56, 0.38), vec3<f32>(0.62, 0.78, 0.96), h1 > 0.52), 0.16);
}

// Orthonormal tangent-space procedural bump mapping (geological FBM + optional 3D impact craters)
fn apply_rock_bump(
    n_local: vec3<f32>,
    freq: f32,
    seed_off: vec3<f32>,
    strength: f32,
    crater_freq: f32,
    crater_strength: f32,
    spin: f32,
    tilt: f32,
) -> vec3<f32> {
    let up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n_local.y) > 0.92);
    let t_loc = normalize(cross(up_ref, n_local));
    let b_loc = cross(n_local, t_loc);
    let eps = 0.012;
    let p_t = normalize(n_local + t_loc * eps);
    let p_b = normalize(n_local + b_loc * eps);

    var h0 = fbm3_oct(n_local * freq + seed_off, 3) * strength;
    var hx = fbm3_oct(p_t * freq + seed_off, 3) * strength;
    var hy = fbm3_oct(p_b * freq + seed_off, 3) * strength;

    if (crater_strength > 0.001) {
        h0 += crater_field(n_local * crater_freq + seed_off * 0.5).x * crater_strength;
        hx += crater_field(p_t * crater_freq + seed_off * 0.5).x * crater_strength;
        hy += crater_field(p_b * crater_freq + seed_off * 0.5).x * crater_strength;
    }

    let d_t = (hx - h0) / eps;
    let d_b = (hy - h0) / eps;
    // Clamp tangent perturbation strictly (< ~26 deg geological slope) so normals never invert into black blobs!
    let grad = t_loc * d_t + b_loc * d_b;
    let g_len = length(grad);
    let g_clamped = grad * min(1.0, 0.48 / max(g_len, 1e-5));
    let n_loc_b = normalize(n_local - g_clamped);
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
    let rd = normalize(in.ray_vec);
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
    // Universal smooth edge fade guarantees NO billboard quad border ever clips visibly at any zoom distance!
    let quad_edge_fade = (1.0 - smoothstep(0.56, 1.0, max(abs(in.quad_uv.x), abs(in.quad_uv.y))))
        * (1.0 - smoothstep(0.52, 1.08, length(in.quad_uv)));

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
            let dp = oc + rd * tc;
            let s_along = dot(dp, anti_star) / tail_len;
            if (s_along < -0.02 || s_along > 1.02) {
                continue;
            }
            let s_clamped = clamp(s_along, 0.0, 1.0);
            // Gentle Coriolis curvature trailing behind orbital motion
            let spine_rel = anti_star * (s_clamped * tail_len) + v_trail * (s_clamped * s_clamped * tail_len * 0.30);
            let d_vec = dp - spine_rel;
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
        accum_t *= (1.0 - smoothstep(0.65, 1.0, t_perp));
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
            let g_core = exp(-r_norm * r_norm * 4.2) * (1.0 - smoothstep(1.15, 1.70, r_norm));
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
        let hit_rel_m = oc + rd * th_m;
        let hit_p = center + hit_rel_m;
        let n_geom_m = normalize(hit_rel_m);
        var n = n_geom_m;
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
        var moon_rough = 0.72;

        if (comp_code > 2.5) {
            // Hazy Titan-like golden nitrogen-methane moon with detached blue stratospheric Rayleigh haze
            let lat = n_local.y;
            let bands = sin(lat * 8.0 + base_n * 2.2) * 0.5 + 0.5;
            albedo = mix(vec3<f32>(0.74, 0.52, 0.21), vec3<f32>(0.94, 0.76, 0.40), 0.35 + 0.50 * bands);
            let hood = smoothstep(0.66, 0.94, abs(lat));
            albedo = mix(albedo, vec3<f32>(0.42, 0.40, 0.34), hood * 0.44);
            atmo_col = vec3<f32>(0.44, 0.74, 1.0);
            atmo_s = 0.88;
            moon_rough = 0.22;
        } else if (comp_code > 1.5) {
            // Europa / Enceladus fractured glacial ice moon with reddish-brown double-ridge tholin lineae
            let lineae = pow(1.0 - abs(fbm3_oct(n_local * 8.8 + seed_off, 2) * 2.0 - 1.0), 5.2);
            let chaos = smoothstep(0.62, 0.82, fine_n);
            albedo = mix(vec3<f32>(0.68, 0.80, 0.92), vec3<f32>(0.95, 0.98, 1.0), smoothstep(0.28, 0.72, base_n));
            albedo = mix(albedo, vec3<f32>(0.58, 0.34, 0.22), clamp(lineae * 0.68 + chaos * 0.22, 0.0, 0.82));
            if (ang_rad_m > 0.014) {
                n = apply_rock_bump(n_local, 9.2, seed_off, 0.016, 5.2, 0.012, spin, 0.0);
            }
            spec_s = 0.30;
            atmo_col = vec3<f32>(0.58, 0.86, 1.0);
            atmo_s = 0.22;
            moon_rough = 0.32;
        } else if (comp_code > 0.5) {
            // Io-like tidally heated sulfur-volcanic moon with dark patera calderas & incandescent vents!
            let sulfur = mix(vec3<f32>(0.84, 0.70, 0.22), vec3<f32>(0.96, 0.92, 0.56), smoothstep(0.30, 0.72, base_n));
            let frost_so2 = smoothstep(0.68, 0.86, base_n * (1.0 - fine_n * 0.4));
            let caldera = smoothstep(0.71, 0.86, fine_n);
            albedo = mix(sulfur, vec3<f32>(0.95, 0.94, 0.88), frost_so2 * 0.45);
            albedo = mix(albedo, vec3<f32>(0.36, 0.16, 0.08), caldera * 0.78);
            let hotspot = smoothstep(0.81, 0.93, fine_n * base_n * 1.48);
            emissive = vec3<f32>(2.5, 0.68, 0.08) * hotspot * 1.15;
            atmo_col = vec3<f32>(1.0, 0.74, 0.32);
            atmo_s = 0.22;
            moon_rough = 0.68;
        } else {
            // Apollo-grade Cratered Lunar / Rocky Moon: dark basalt maria, cellular impact bowls & ray ejecta!
            let maria = smoothstep(0.42, 0.64, base_n);
            let cr = crater_field(n_local * 5.6 + seed_off * 0.5);
            let cr_fine = crater_field(n_local * 12.0 - seed_off * 0.3);
            albedo = mix(vec3<f32>(0.21, 0.21, 0.23), vec3<f32>(0.68, 0.66, 0.63), maria);
            albedo *= clamp(0.86 + cr.y * 0.26 - max(-cr.x, 0.0) * 0.45 + cr_fine.y * 0.14, 0.58, 1.24);
            albedo = mix(albedo, vec3<f32>(0.88, 0.87, 0.85), clamp(cr.z * 0.55, 0.0, 0.55));
            if (ang_rad_m > 0.012) {
                n = apply_rock_bump(n_local, 9.5, seed_off, 0.016, 5.6, 0.048, spin, 0.0);
            }
            spec_s = 0.02;
            moon_rough = 0.95;
        }

        // Multi-star eclipse & lighting for 3D orbiting moons (up to 3 stars!)
        var m_tot_flux = 0.0;
        for (var si = 0u; si < 3u; si = si + 1u) {
            let sl = scene.star_col_lum[si].w;
            if (sl <= 1.0e-5) {
                break;
            }
            let d_s = scene.star_pos_rad[si].xyz - hit_p;
            m_tot_flux += sl / max(dot(d_s, d_s), 0.0025);
        }
        let m_inv_flux = 1.0 / max(m_tot_flux, 1.0e-6);

        var m_diff_col = vec3<f32>(0.0);
        var m_spec_col = vec3<f32>(0.0);
        var m_atmo_acc = vec3<f32>(0.0);
        var m_ecl_avg = 0.0;
        for (var si = 0u; si < 3u; si = si + 1u) {
            let sl = scene.star_col_lum[si].w;
            if (sl <= 1.0e-5) {
                break;
            }
            let d_s = scene.star_pos_rad[si].xyz - hit_p;
            let d_s2 = max(dot(d_s, d_s), 0.0025);
            let l_dir = d_s * inverseSqrt(d_s2);
            let w_s = (sl / d_s2) * m_inv_flux;
            let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.42);

            let dp_host = hit_p - host_center;
            let along_p = dot(dp_host, l_dir);
            var eclipse = 1.0;
            if (along_p < 0.0) {
                let perp_p = length(dp_host - l_dir * along_p) / host_rad;
                eclipse = smoothstep(0.90, 1.10, perp_p);
            }
            m_ecl_avg += eclipse * w_s;

            let ndotl = dot(n, l_dir);
            let geom_horizon_m = smoothstep(-0.04, 0.08, dot(n_geom_m, l_dir));
            let vdotl = dot(view_dir, l_dir);
            let diff = regolith_diffuse(ndotl, ndotv, vdotl, moon_rough) * geom_horizon_m * eclipse;
            let half_v = normalize(l_dir + view_dir);
            let spec = pow(max(dot(n, half_v), 0.0), 46.0) * spec_s * max(ndotl, 0.0) * geom_horizon_m * eclipse;
            m_diff_col += s_tint * (diff * 1.10 * w_s);
            m_spec_col += s_tint * (spec * w_s);
            let m_backlit = pow(max(dot(l_dir, -view_dir), 0.0), 3.0) * 0.55;
            m_atmo_acc += s_tint * ((0.14 + (0.86 * smoothstep(-0.2, 0.6, ndotl) + m_backlit) * eclipse) * w_s);
        }
        // Subtle planetshine ambient + warm copper atmospheric-refraction lunar eclipse umbra!
        let umbra_tint = mix(vec3<f32>(0.032, 0.010, 0.005), vec3<f32>(0.008), clamp(m_ecl_avg, 0.0, 1.0));
        var m_col = albedo * (umbra_tint + m_diff_col) + m_spec_col + emissive;
        m_col += atmo_col * fresnel * atmo_s * m_atmo_acc;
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
                    let q = (oc + rd * t_cur) / max(r_env, 1e-4);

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
                    let radial_fall = exp(-r_aniso * r_aniso * 2.95) * (1.0 - smoothstep(0.35, 1.08, r_aniso));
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

        let quad_fade = 1.0 - smoothstep(2.6, 3.85, r_norm);
        accum *= quad_fade;
        let dust_alpha = clamp((1.0 - transmittance) * quad_fade, 0.0, 0.65);
        if (dust_alpha < 0.002 && dot(accum, accum) < 1e-5) {
            discard;
        }
        return vec4<f32>(accum, dust_alpha);
    }

    // === CASE 1: CENTRAL PROTOSTAR(S), COMPANION STARS & PASSING FLYBY STAR (kind == 9) ===
    if (kind > 8.5) {
        let is_outer_or_flyby = selected > 0.5;
        let star_rgb = body.comp.rgb;
        let flare = select(1.0 + scene.star_and_hz.y * 0.45, 1.04, is_outer_or_flyby);
        let cam_dist_s = max(length(oc), 0.05);

        // Pure-additive radial corona + animated streamers + zoom-fading 4-point JWST/Hubble diffraction glints!
        // In True Scale mode, corona_rad preserves a sharp optical stellar PSF around the true physical photosphere.
        // Close-binary twins pass corona_tight < 1 in body.comp.w so both suns stay razor-crisp and resolved.
        let corona_tight = clamp(body.comp.w, 0.25, 1.0);
        let corona_rad = max(rad, cam_dist_s * 0.0052 * corona_tight);
        let r_corona = d_perp / corona_rad;
        let core_ratio = clamp(rad / corona_rad, 0.0, 1.0);
        let sx = dot(p_closest, scene.camera_right.xyz) / corona_rad;
        let sy = dot(p_closest, scene.camera_up.xyz) / corona_rad;
        let ang_s = atan2(sy, sx);
        let streamer = 0.82 + 0.18 * sin(ang_s * 6.0 + time * 0.6) * cos(ang_s * 3.0 - time * 0.35);

        let quad_fade = (1.0 - smoothstep(2.2, 5.8, r_corona)) * quad_edge_fade;
        let r_edge_start = 0.86 * core_ratio;
        let core_boost = mix(1.95, 1.0, core_ratio);
        let c_falloff = mix(1.55, 1.0, corona_tight);
        let c_gain = mix(0.58, 1.0, corona_tight);
        // Delicate coronal magnetic streamers + subtle chromospheric red-gold prominence glow near limb
        let corona_inner = exp(-max(r_corona - r_edge_start, 0.0) * 2.75 * c_falloff) * 1.25 * c_gain * core_boost * streamer * quad_edge_fade;
        let corona_outer = exp(-max(r_corona - r_edge_start, 0.0) * 1.48 * c_falloff) * (0.11 + 0.09 * gas) * c_gain * quad_fade;
        let chromo_rim = exp(-pow((r_corona - 1.03) / 0.14, 2.0)) * core_ratio * 0.34 * quad_edge_fade;
        let spike_h = exp(-abs(sy) * 16.5) * exp(-abs(sx) * 0.55);
        let spike_v = exp(-abs(sx) * 16.5) * exp(-abs(sy) * 0.55);
        let spike_zoom_fade = 1.0 - smoothstep(0.04, 0.18, corona_rad / cam_dist_s);
        let spike_mask = (spike_h + spike_v) * 0.30 * c_gain * smoothstep(0.55 * core_ratio + 0.10, 1.4, r_corona) * quad_fade * spike_zoom_fade;
        // Subtle optical diffraction chromatic dispersion along telescope spider spikes
        let disp_w = clamp((r_corona - 1.1) * 0.32, 0.0, 1.0);
        let spike_tint = mix(star_rgb, star_rgb * vec3<f32>(1.12, 0.98, 0.90) + vec3<f32>(0.0, 0.04, 0.10) * sin(r_corona * 5.0), disp_w * 0.45);

        let corona_col = (star_rgb * (corona_inner + corona_outer) + vec3<f32>(1.35, 0.45, 0.22) * chromo_rim + spike_tint * spike_mask) * flare;

        var photo_col = vec3<f32>(0.0);
        if (disc >= 0.0 && sphere_aa > 0.001) {
            let t_hit = -b - sqrt(disc);
            if (t_hit > 0.0) {
                let n = normalize(oc + rd * t_hit);
                let ndotv = clamp(dot(n, -rd), 0.0, 1.0);
                // Dual counter-rotating solar granulation + magnetized T-Tauri starspots & bright faculae!
                let n_rot_a = rotate_y(n, time * 0.14);
                let n_rot_b = rotate_y(n, -time * 0.09);
                let g_coarse = fbm3_oct(n_rot_a * 4.8 + vec3<f32>(seed * 7.3), 4);
                let g_fine = fbm3_oct(n_rot_b * 11.2 - vec3<f32>(seed * 11.1), 3);
                let cell = 1.0 - abs(g_coarse * 2.0 - 1.0);
                let gran_cells = 0.48 + 0.88 * pow(cell, 1.40) + 0.26 * g_fine;
                // Active stellar magnetic spots (cooler dark umbrae + bright surrounding plage/faculae near active latitudes)
                let active_lat = exp(-pow((abs(n.y) - 0.32) / 0.28, 2.0));
                let spot_n = fbm3_oct(n_rot_a * 3.1 + vec3<f32>(19.4, 7.2, 3.8), 3);
                let spot_umbra = smoothstep(0.76, 0.86, spot_n) * active_lat * (0.45 + 0.45 * gas);
                let faculae = (smoothstep(0.75, 0.95, g_coarse * 0.65 + g_fine * 0.55) + smoothstep(0.68, 0.77, spot_n) * active_lat * 0.55) * (1.0 - ndotv * 0.42);
                // Claret nonlinear quadratic limb darkening + physical Planckian temperature drop toward limb
                let one_m = 1.0 - ndotv;
                let limb = clamp(1.0 - 0.52 * one_m - 0.24 * one_m * one_m, 0.24, 1.0);
                let limb_cool = pow(max(star_rgb, vec3<f32>(0.02)), vec3<f32>(1.55)) * vec3<f32>(1.18, 0.92, 0.72);
                let rim_col = mix(limb_cool, star_rgb, pow(ndotv, 0.52));
                let spot_dim = mix(1.0, 0.22, spot_umbra);
                photo_col = rim_col * (gran_cells * 2.15 * spot_dim + faculae * 1.18) * limb * flare;
            }
        }

        // Edge-on HH 30 foreground midplane dark dust lane bisecting the central protostar(s) & inner corona!
        var dust_lane_t = 1.0;
        if (!is_outer_or_flyby && scene.flags.x > 0.5 && gas > 0.20) {
            let edge_on = (1.0 - smoothstep(0.03, 0.18, abs(rd.y))) * smoothstep(0.20, 0.65, gas);
            if (edge_on > 0.005) {
                let y_band = abs(p_closest.y) / max(corona_rad * (0.28 + 0.24 * gas), 1e-4);
                let cam_plane = 1.0 - smoothstep(0.15, 1.2, abs(ro.y) / max(cam_dist_s * 0.25, 0.5));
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
        let g_edge = 1.0 - smoothstep(1.35, 2.6, g_r);
        embryo_glint = glint_col * (g_core + g_halo) * g_edge * glint_gain * glint_weight;
    }

    if (solid_blend < 0.02) {
        if (dot(embryo_glint, embryo_glint) < 1e-5) {
            discard;
        }
        return vec4<f32>(embryo_glint, 0.0);
    }

    // === CASE 3: FULL 3D ANALYTIC RAYCAST PLANET (WITH PHYSICAL OBLATENESS) + EPOCH-AWARE RINGS ===
    let h1 = fract(seed * 13.37 + 0.19);
    let h2 = fract(seed * 37.91 + 0.43);
    let h3 = fract(seed * 73.13 + 0.71);
    let iron_f = body.comp.x;
    let water_f = body.comp.z;
    let temp_k = body.thermal_spin.x;
    let excess_k = body.thermal_spin.y;

    // Physical equatorial oblateness: Jupiter (~6.5%), Saturn-class (~9.2%), Ice Giants (~2.5%)
    var oblate_f = 0.0;
    if (kind > 7.5) {
        oblate_f = select(0.062, 0.092, h1 > 0.24 && h1 < 0.46 && temp_k < 400.0);
    } else if (kind > 6.5) {
        oblate_f = 0.025;
    }
    let inv_b_axis = 1.0 / (1.0 - oblate_f);
    let oc_tilt = rotate_x(oc, -tilt);
    let rd_tilt = rotate_x(rd, -tilt);
    let oc_e = vec3<f32>(oc_tilt.x, oc_tilt.y * inv_b_axis, oc_tilt.z);
    let rd_e = vec3<f32>(rd_tilt.x, rd_tilt.y * inv_b_axis, rd_tilt.z);
    let a_e = dot(rd_e, rd_e);
    let b_e = dot(oc_e, rd_e);
    let c_e = dot(oc_e, oc_e) - rad * rad;
    let disc_e = b_e * b_e - a_e * c_e;
    let d2_e = max(dot(oc_e, oc_e) - (b_e * b_e) / max(a_e, 1e-8), 0.0);
    let r_ellip = sqrt(d2_e) / max(rad, 1e-6);
    let ellip_aa = 1.0 - smoothstep(1.0 - fw * 1.45, 1.0, r_ellip);

    var t_sphere = 1e9;
    var hit_sphere = false;
    if (disc_e >= 0.0 && ellip_aa > 0.001) {
        let th = (-b_e - sqrt(disc_e)) / max(a_e, 1e-8);
        if (th > 0.0) {
            t_sphere = th;
            hit_sphere = true;
        }
    }

    // Precompute multi-star irradiance normalization & dominant star direction at planet center!
    var p_tot_flux = 0.0;
    var dom_flux = -1.0;
    var dom_light_dir = safe_norm3(-center, vec3<f32>(1.0, 0.0, 0.0));
    for (var si = 0u; si < 3u; si = si + 1u) {
        let sl = scene.star_col_lum[si].w;
        if (sl <= 1.0e-5) {
            break;
        }
        let d_s = scene.star_pos_rad[si].xyz - center;
        let d_s2 = max(dot(d_s, d_s), 0.004);
        let fl = sl / d_s2;
        p_tot_flux += fl;
        if (fl > dom_flux) {
            dom_flux = fl;
            dom_light_dir = d_s * inverseSqrt(d_s2);
        }
    }
    let p_inv_flux = 1.0 / max(p_tot_flux, 1.0e-6);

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
                let rp = oc + rd * tr;
                let r_ring = length(rp) / max(rad, 1e-5);
                let cpd_t = smoothstep(0.10, 0.36, gas);
                let r_outer = select(mix(2.45, 3.05, cpd_t), 2.68, is_synestia_ring);
                if (r_ring > 1.22 && r_ring < r_outer) {
                    hit_ring = true;
                    t_ring = tr;

                    // Multi-star penumbral shadow + forward/back scatter sum across up to 3 stars!
                    let rp_loc = rotate_x(rp, -tilt);
                    let r_ang = atan2(rp_loc.z, rp_loc.x);
                    let slant_tau = 1.0 / clamp(abs(denom), 0.18, 1.0);
                    let tau_boost = clamp(0.75 + 0.25 * slant_tau, 1.0, 2.1);

                    var shadow_avg = 0.0;
                    var ring_lit_rgb = vec3<f32>(0.0);
                    let prof_ring = cassini_ring_profile(r_ring, seed);
                    for (var si = 0u; si < 3u; si = si + 1u) {
                        let sl = scene.star_col_lum[si].w;
                        if (sl <= 1.0e-5) {
                            break;
                        }
                        let d_s = scene.star_pos_rad[si].xyz - center;
                        let d_s2 = max(dot(d_s, d_s), 0.004);
                        let to_star = d_s * inverseSqrt(d_s2);
                        let w_s = (sl / d_s2) * p_inv_flux;
                        let along = dot(rp, to_star);
                        var sh = 1.0;
                        if (along < 0.0) {
                            let perp = length(rp - to_star * along) / max(rad, 1e-5);
                            sh = smoothstep(0.88, 1.12, perp);
                        }
                        shadow_avg += sh * w_s;
                        let cos_ring = dot(-to_star, -rd);
                        let back_surge = 0.62 + 0.56 * hg_phase(-cos_ring, 0.54);
                        let fwd_glow = 0.72 * hg_phase(cos_ring, 0.52) * mix(1.35, 0.55, prof_ring.y);
                        let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.36);
                        ring_lit_rgb += s_tint * (back_surge + fwd_glow) * (0.04 + 1.02 * sh) * w_s;
                    }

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
                            * (1.0 - smoothstep(2.22, 2.68, r_ring));
                        let roche_t = clamp(1.0 - (r_ring - 1.25) / 1.25, 0.0, 1.0);
                        let molten_col = impact_blackbody(0.22 + 0.64 * roche_t * (0.45 + 0.55 * syn_ridge));
                        let dust_cool = vec3<f32>(0.55, 0.34, 0.22) * (0.25 + 0.75 * shadow_avg);
                        let syn_col = mix(dust_cool, molten_col, clamp(0.32 + 0.68 * roche_t, 0.0, 1.0));
                        let syn_raw = syn_fade * (0.40 + 0.75 * syn_ridge) * shear * abs_ring_s * 0.76 * tau_boost;
                        let syn_a = clamp(1.0 - exp(-syn_raw * 1.35), 0.0, 0.84);
                        ring_premul = vec4<f32>(syn_col * syn_a, syn_a * 0.45) * solid_blend;
                    } else {
                        // 1. Cassini-grade icy Saturnian rings (Epoch IV-V): shared aperiodic C/B/Cassini/A/Encke/Keeler/F profile
                        // Subtle Cassini color stratification: dusky C-ring -> warm golden-ivory B-ring -> cool slate A-ring
                        let c_tint = vec3<f32>(0.54, 0.50, 0.46);
                        let a_tint = vec3<f32>(0.76, 0.74, 0.68);
                        let b_tint = vec3<f32>(0.96, 0.87, 0.70);
                        let c_to_a = mix(c_tint, a_tint, smoothstep(1.42, 1.56, r_ring));
                        let base_tint = mix(c_to_a, b_tint, prof_ring.y);
                        let icy_tint = select(
                            base_tint,
                            vec3<f32>(0.58, 0.84, 1.00),
                            kind > 6.5 && kind < 7.5,
                        );
                        let icy_tau = prof_ring.x * abs_ring_s * 1.12 * tau_boost;
                        let icy_alpha = clamp(1.0 - exp(-icy_tau), 0.0, 0.93);
                        let icy_col = icy_tint * ring_lit_rgb;

                        // 2. Warm luminous spiral PDS 70c circumplanetary accretion sub-disk (Epoch II-III!)
                        let spiral = 0.58 + 0.42 * sin(r_ang * 2.0 + time * 1.4 - r_ring * 5.2 + seed * 9.0);
                        let cpd_fade = smoothstep(1.24, 1.45, r_ring) * exp(-(r_ring - 1.24) * 1.35)
                            * (1.0 - smoothstep(2.55, 3.05, r_ring));
                        let inner_glow = 1.0 - smoothstep(1.28, 2.1, r_ring);
                        let cpd_col = mix(vec3<f32>(0.92, 0.46, 0.18), vec3<f32>(1.85, 1.08, 0.48), inner_glow)
                            * spiral * (0.35 + 0.65 * shadow_avg);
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

    // Main 3D shaded oblate planet (adaptive FBM octave & crater LOD from projected angular size!)
    if (hit_sphere) {
        let octs = select(select(5, 3, ang_rad < 0.045), 2, ang_rad < 0.012);
        let hit_rel = oc + rd * t_sphere;
        let hit_p = center + hit_rel;
        let hp_tilt = rotate_x(hit_rel, -tilt);
        let n_geom = normalize(rotate_x(vec3<f32>(hp_tilt.x, hp_tilt.y * inv_b_axis * inv_b_axis, hp_tilt.z), tilt));
        var n = n_geom;
        let light_dir = dom_light_dir;
        let view_dir = -rd;
        let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);
        let fresnel = pow(1.0 - ndotv, 3.0);

        let n_local = rotate_y(rotate_x(n, -tilt), -spin);
        let seed_off = vec3<f32>(seed * 31.7, seed * 17.3, seed * 53.1);

        var albedo = vec3<f32>(0.52, 0.48, 0.44);
        var emissive = vec3<f32>(0.0);
        var spec_strength = 0.04;
        var ocean_glint_mask = 0.0;
        var surf_roughness = 0.25;
        var minnaert_k = 0.0;
        var rayleigh_veil = 0.0;
        var atmo_col = vec3<f32>(0.0);
        var atmo_strength = 0.0;
        var has_sunset = 0.0;
        var cloud_sunset_mask = 0.0;

        if (kind > 7.5) {
            // === GAS GIANT (kind 8): Juno/Cassini turbulent eddies, swirling GRS vortex, Saturn hexagon & Hot Jupiters ===
            let lat = n_local.y;
            let lon = atan2(n_local.z, n_local.x);
            let calm_bands = h1 > 0.24 && h1 < 0.46 && temp_k < 360.0;
            let band_freq = 15.0 + h2 * 13.0;
            let warp_amp = mix(0.085, 0.23, select(h3, h3 * 0.42, calm_bands));

            // Domain-warped zonal shear jets, Kelvin-Helmholtz chevrons & equatorial festoon curls
            let warp = fbm3_oct(vec3<f32>(n_local.x * 3.8, lat * 6.5, n_local.z * 3.8) + seed_off, octs);
            let eddy = fbm3_oct(
                vec3<f32>(n_local.x * 7.8 + warp * 1.6, (lat + warp * 0.14) * 15.0, n_local.z * 7.8) + seed_off,
                max(octs - 1, 2),
            );
            let festoon = sin(lon * (10.0 + floor(h3 * 6.0)) + warp * 4.2 + lat * 12.0) * exp(-pow((abs(lat) - 0.16) / 0.14, 2.0));
            let jet_lat = lat + (warp - 0.5) * warp_amp + select(festoon * 0.022, 0.0, calm_bands);
            let band_primary = sin(jet_lat * band_freq + seed * 11.0) * 0.5 + 0.5;
            let band_fine = sin(jet_lat * (band_freq * 2.25) + eddy * 2.8 + seed * 5.0) * 0.5 + 0.5;
            let wispy = pow(clamp(eddy * 0.65 + (1.0 - abs(warp * 2.0 - 1.0)) * 0.35, 0.0, 1.0), 2.2);

            var zone_hi = vec3<f32>(0.94, 0.87, 0.74);
            var belt_mid = vec3<f32>(0.68, 0.38, 0.21);
            var belt_deep = vec3<f32>(0.46, 0.24, 0.15);
            var pole_col = vec3<f32>(0.30, 0.38, 0.52);
            var oval_col = vec3<f32>(0.84, 0.32, 0.16);
            var show_oval = 0.0;

            if (h1 < 0.24) {
                zone_hi = vec3<f32>(0.95, 0.88, 0.75);
                belt_mid = vec3<f32>(0.70, 0.36, 0.19);
                belt_deep = vec3<f32>(0.44, 0.21, 0.12);
                pole_col = vec3<f32>(0.26, 0.36, 0.54);
                oval_col = vec3<f32>(0.84, 0.27, 0.13);
                atmo_col = vec3<f32>(0.94, 0.76, 0.52);
                show_oval = 1.0;
            } else if (h1 < 0.46) {
                zone_hi = vec3<f32>(0.96, 0.90, 0.74);
                belt_mid = vec3<f32>(0.78, 0.65, 0.45);
                belt_deep = vec3<f32>(0.62, 0.50, 0.35);
                pole_col = vec3<f32>(0.34, 0.44, 0.47);
                atmo_col = vec3<f32>(0.96, 0.86, 0.62);
            } else if (h1 < 0.68) {
                zone_hi = vec3<f32>(0.92, 0.94, 0.97);
                belt_mid = vec3<f32>(0.44, 0.58, 0.78);
                belt_deep = vec3<f32>(0.24, 0.36, 0.56);
                pole_col = vec3<f32>(0.18, 0.26, 0.44);
                oval_col = vec3<f32>(0.88, 0.74, 0.56);
                atmo_col = vec3<f32>(0.64, 0.82, 1.0);
                show_oval = select(0.0, 0.85, h3 > 0.38);
            } else if (h1 < 0.85) {
                zone_hi = vec3<f32>(0.86, 0.72, 0.54);
                belt_mid = vec3<f32>(0.44, 0.25, 0.16);
                belt_deep = vec3<f32>(0.23, 0.13, 0.10);
                pole_col = vec3<f32>(0.22, 0.20, 0.26);
                oval_col = vec3<f32>(0.94, 0.86, 0.72);
                atmo_col = vec3<f32>(0.88, 0.62, 0.40);
                show_oval = 0.9;
            } else {
                zone_hi = vec3<f32>(0.95, 0.84, 0.76);
                belt_mid = vec3<f32>(0.76, 0.44, 0.36);
                belt_deep = vec3<f32>(0.48, 0.25, 0.24);
                pole_col = vec3<f32>(0.30, 0.28, 0.44);
                oval_col = vec3<f32>(0.92, 0.52, 0.34);
                atmo_col = vec3<f32>(0.96, 0.68, 0.56);
                show_oval = select(0.0, 0.85, h2 > 0.35);
            }

            let j_zone = mix(zone_hi, belt_mid, band_primary);
            let j_belt = mix(belt_deep, zone_hi, band_fine * 0.52 + eddy * 0.48);
            albedo = mix(j_zone, j_belt, select(0.45, 0.30, calm_bands));
            // Subtle high-altitude bright ammonia cirrus filaments
            albedo = mix(albedo, zone_hi * 1.04, wispy * select(0.24, 0.10, calm_bands));

            if (show_oval > 0.1) {
                // Anticyclonic swirling Great Red Spot vortex with sheared collar & spiral interior!
                let oval_lat = mix(-0.36, 0.34, h3);
                let oval_lon = fract(seed * 4.7) * 6.2831853 - 3.1415926;
                var dlon = lon - oval_lon;
                if (dlon > 3.1415926) { dlon -= 6.2831853; }
                if (dlon < -3.1415926) { dlon += 6.2831853; }
                let rx = dlon / (0.24 + 0.08 * h2);
                let ry = (lat - oval_lat) / (0.095 + 0.032 * h2);
                let ov_r2 = rx * rx + ry * ry;
                if (ov_r2 < 2.4) {
                    let ov_r = sqrt(ov_r2);
                    let ov_ang = atan2(ry, rx) + (1.0 - clamp(ov_r, 0.0, 1.0)) * 4.6;
                    let swirl_v = 0.5 + 0.5 * sin(ov_ang * 2.0 + ov_r * 7.5 + eddy * 2.4);
                    let ov_core = exp(-ov_r2 * 1.85);
                    let ov_eye = exp(-ov_r2 * 6.5);
                    let ov_collar = exp(-pow(ov_r - 1.04, 2.0) * 14.0);
                    let spot_shade = mix(oval_col * 0.72, mix(oval_col * 1.12, zone_hi, 0.25), swirl_v);
                    albedo = mix(albedo, zone_hi, ov_collar * 0.52 * show_oval);
                    albedo = mix(albedo, mix(spot_shade, oval_col * 0.85, ov_eye * 0.6), ov_core * 0.88 * show_oval);
                }
            }

            // Saturnian hexagonal polar wave (cos(6*lon)) on calm Saturn-class giants vs turbulent Juno polar cyclones!
            let hex_wave = select(0.0, 0.028 * cos(lon * 6.0 + seed * 9.0), calm_bands);
            let pole_hood = smoothstep(0.73, 0.94, abs(lat) + hex_wave + (eddy - 0.5) * select(0.08, 0.025, calm_bands));
            albedo = mix(albedo, pole_col, pole_hood * 0.56);

            let kh_glow = clamp((excess_k - 320.0) / 1600.0, 0.0, 1.0);
            if (temp_k > 820.0) {
                let hot_t = clamp((temp_k - 820.0) / 950.0, 0.0, 1.0);
                let dark_alkali = mix(
                    mix(vec3<f32>(0.016, 0.012, 0.032), vec3<f32>(0.034, 0.018, 0.040), h1),
                    vec3<f32>(0.056, 0.032, 0.066),
                    band_fine,
                );
                albedo = mix(albedo, dark_alkali, hot_t * 0.96);
                let east_dir = normalize(rotate_y(light_dir, 0.42));
                let hotspot_bias = 0.24 + 0.76 * smoothstep(-0.22, 0.92, dot(n, east_dir));
                let rift_field = 1.0 - abs(
                    fbm3_oct(vec3<f32>(n_local.x * 5.2, lat * 12.0, n_local.z * 5.2) + seed_off * 1.4, max(octs - 1, 2)) * 2.0 - 1.0,
                );
                let cloud_rifts = pow(clamp(rift_field * (0.55 + 0.55 * (1.0 - band_primary)), 0.0, 1.0), 3.4);
                let thermal_col = mix(vec3<f32>(1.15, 0.14, 0.01), vec3<f32>(2.40, 0.66, 0.07), cloud_rifts);
                emissive += thermal_col * (0.04 + 1.50 * cloud_rifts) * hotspot_bias * max(hot_t, kh_glow * 0.65);
                atmo_col = mix(atmo_col, vec3<f32>(0.84, 0.34, 0.92), hot_t * 0.68);
            } else if (kh_glow > 0.01) {
                let rift_kh = pow(clamp(1.0 - band_primary, 0.0, 1.0), 1.8);
                emissive += vec3<f32>(1.15, 0.42, 0.12) * kh_glow * (0.10 + 0.55 * rift_kh);
            }
            minnaert_k = select(0.85, 0.78, calm_bands);
            rayleigh_veil = 0.14;
            atmo_strength = 0.30;
            has_sunset = 0.22;
        } else if (kind > 6.5) {
            // === ICE GIANT (kind 7): Voyager 2 / JWST Neptune & Uranus with shadowed high-altitude methane cirrus! ===
            let lat = n_local.y;
            let lon = atan2(n_local.z, n_local.x);
            let turb = fbm3_oct(n_local * (3.6 + h2 * 1.8) + seed_off, octs);
            let bands = sin((lat + (turb - 0.5) * 0.17) * (8.5 + h2 * 8.0) + seed * 6.0) * 0.5 + 0.5;
            let l_loc_ig = rotate_y(rotate_x(light_dir, -tilt), -spin);
            let l_tan_ig = l_loc_ig - n_local * dot(l_loc_ig, n_local);
            let cirrus_p = vec3<f32>(n_local.x * 4.5, lat * 18.0, n_local.z * 4.5) + seed_off * 1.7;
            let cirrus_raw = fbm3_oct(cirrus_p, max(octs - 1, 2));
            let cirrus_sh = fbm3_oct(cirrus_p + vec3<f32>(l_tan_ig.x * 0.12, l_tan_ig.y * 0.35, l_tan_ig.z * 0.12), 2);
            if (h1 < 0.36) {
                albedo = mix(vec3<f32>(0.06, 0.21, 0.68), vec3<f32>(0.22, 0.54, 0.94), 0.24 + 0.62 * bands);
                let cirrus = smoothstep(0.65, 0.85, cirrus_raw);
                let c_sh = smoothstep(0.66, 0.86, cirrus_sh) * 0.32;
                albedo *= (1.0 - c_sh);
                albedo = mix(albedo, vec3<f32>(0.90, 0.96, 1.0), cirrus * 0.62);
                let s_lat = lat + mix(0.14, 0.32, h3);
                let s_lon = lon - 0.6;
                let spot_r2 = pow(s_lat / 0.11, 2.0) + pow(s_lon / 0.26, 2.0);
                albedo = mix(albedo, vec3<f32>(0.03, 0.09, 0.38), exp(-spot_r2 * 2.4) * 0.62);
                // Bright methane companion scooter cloud skirting the southern rim of the Great Dark Spot
                let comp_r2 = pow((s_lat + 0.09) / 0.045, 2.0) + pow((s_lon - 0.04) / 0.18, 2.0);
                albedo = mix(albedo, vec3<f32>(0.92, 0.97, 1.0), exp(-comp_r2 * 2.8) * 0.65);
                atmo_col = vec3<f32>(0.34, 0.76, 1.0);
            } else if (h1 < 0.70) {
                albedo = mix(vec3<f32>(0.34, 0.75, 0.82), vec3<f32>(0.70, 0.93, 0.95), 0.34 + 0.52 * bands);
                let hood = smoothstep(0.54, 0.92, abs(lat));
                albedo = mix(albedo, vec3<f32>(0.84, 0.96, 0.98), hood * 0.46);
                atmo_col = vec3<f32>(0.50, 0.92, 1.0);
            } else {
                albedo = mix(vec3<f32>(0.07, 0.40, 0.52), vec3<f32>(0.32, 0.78, 0.74), 0.28 + 0.58 * bands);
                let cirrus = smoothstep(0.64, 0.84, cirrus_raw);
                albedo *= (1.0 - smoothstep(0.66, 0.86, cirrus_sh) * 0.26);
                albedo = mix(albedo, vec3<f32>(0.88, 0.97, 0.95), cirrus * 0.48);
                atmo_col = vec3<f32>(0.36, 0.88, 0.86);
            }
            minnaert_k = 0.76;
            rayleigh_veil = 0.28;
            atmo_strength = 0.68;
            spec_strength = 0.12;
            has_sunset = 0.44;
        } else if (kind > 5.5) {
            // === SUB-NEPTUNE (kind 6): Hycean teal, cerulean-blue & photochemical twilight haze ===
            let lat = n_local.y;
            let haze = fbm3_oct(n_local * 4.4 + seed_off, octs);
            let bands = sin((lat + (haze - 0.5) * 0.24) * (9.0 + h2 * 7.0) + seed * 5.0) * 0.5 + 0.5;
            if (h1 < 0.35) {
                albedo = mix(vec3<f32>(0.14, 0.27, 0.58), vec3<f32>(0.48, 0.74, 0.94), bands * 0.62 + haze * 0.38);
                atmo_col = vec3<f32>(0.46, 0.78, 1.0);
            } else if (h1 < 0.68) {
                albedo = mix(vec3<f32>(0.09, 0.39, 0.46), vec3<f32>(0.44, 0.82, 0.78), bands * 0.58 + haze * 0.42);
                atmo_col = vec3<f32>(0.40, 0.90, 0.86);
            } else {
                albedo = mix(vec3<f32>(0.22, 0.21, 0.46), vec3<f32>(0.60, 0.56, 0.82), bands * 0.60 + haze * 0.40);
                atmo_col = vec3<f32>(0.68, 0.64, 1.0);
            }
            let mist = smoothstep(0.62, 0.85, haze);
            albedo = mix(albedo, vec3<f32>(0.84, 0.92, 0.98), mist * 0.32);
            minnaert_k = 0.72;
            rayleigh_veil = 0.34;
            atmo_strength = 0.78;
            spec_strength = 0.10;
            has_sunset = 0.70;
        } else if (kind > 3.5 && kind < 4.5) {
            // === OCEAN WORLD (kind 4): Apollo / DSCOVR EPIC Fractal Continents, Coriolis Clouds, GGX Glint & Rayleigh Sky ===
            let cont_freq = 2.7 + h3 * 2.0;
            let warp_c = fbm3_oct(n_local * 3.4 - seed_off * 0.7, max(octs - 1, 2));
            let cont = fbm3_oct((n_local + vec3<f32>(warp_c - 0.5) * 0.34) * cont_freq + seed_off, octs);
            let relief = fbm3_oct(n_local * 9.8 - seed_off * 1.1, max(octs - 1, 2));
            let ridge_mtn = pow(1.0 - abs(fbm3_oct(n_local * 7.2 + seed_off * 0.6, max(octs - 1, 2)) * 2.0 - 1.0), 2.8);

            // Coriolis-sheared swirling weather fronts + ITCZ equatorial cloud band + offset cloud shadows!
            let n_cloud_base = rotate_y(n_local, time * 0.042);
            let coriolis_shear = n_cloud_base.y * n_cloud_base.y * 1.35 * sign(n_cloud_base.y);
            let n_coriolis = rotate_y(n_cloud_base, coriolis_shear);
            let cloud_warp = fbm3_oct(n_coriolis * 3.2 + vec3<f32>(time * 0.018, 0.0, 0.0), max(octs - 1, 2));
            let l_cloud = rotate_y(rotate_y(rotate_x(light_dir, -tilt), -spin), time * 0.042 + coriolis_shear);
            let l_tan = l_cloud - n_coriolis * dot(l_cloud, n_coriolis);
            let cloud_p = n_coriolis * (4.1 + h2 * 1.5) + vec3<f32>(cloud_warp * 1.15, -cloud_warp * 0.45, cloud_warp * 0.85) + seed_off * 1.3;
            let itcz = exp(-pow(n_local.y / 0.16, 2.0)) * 0.10;
            let clouds = fbm3_oct(cloud_p, octs) + itcz;
            let cloud_sh = fbm3_oct(cloud_p + l_tan * 0.085, max(octs - 1, 2)) + itcz;

            let sea_bias = mix(-0.06, 0.08, h1);
            let sea_level = clamp(0.52 + sea_bias - water_f * 0.40, 0.34, 0.62);
            let is_ocean = 1.0 - smoothstep(sea_level - 0.026, sea_level + 0.026, cont);
            let shallow_shelf = smoothstep(sea_level - 0.085, sea_level - 0.008, cont) * is_ocean;
            let deep_water = mix(vec3<f32>(0.012, 0.095, 0.34), vec3<f32>(0.012, 0.16, 0.38), h2);
            let shallow_water = mix(vec3<f32>(0.04, 0.40, 0.64), vec3<f32>(0.07, 0.54, 0.60), h1);
            let ocean_col = mix(deep_water, shallow_water, shallow_shelf);

            // Latitude-coupled Hadley desert belt (|lat| ~ 0.25-0.52) + rainforests + alpine mountain chains
            let hadley = exp(-pow((abs(n_local.y) - 0.36) / 0.20, 2.0));
            let aridity = hadley * smoothstep(sea_level + 0.03, sea_level + 0.18, cont);
            var forest = mix(vec3<f32>(0.07, 0.28, 0.11), vec3<f32>(0.18, 0.38, 0.16), relief);
            var desert = vec3<f32>(0.64, 0.48, 0.29);
            if (h2 > 0.72) {
                forest = mix(vec3<f32>(0.34, 0.16, 0.12), vec3<f32>(0.50, 0.29, 0.16), relief);
                desert = vec3<f32>(0.72, 0.56, 0.36);
            } else if (h2 > 0.40) {
                forest = mix(vec3<f32>(0.06, 0.24, 0.20), vec3<f32>(0.15, 0.36, 0.26), relief);
                desert = vec3<f32>(0.60, 0.38, 0.24);
            }
            var land_col = mix(forest, desert, clamp(aridity * 0.85, 0.0, 0.85));
            let mtn_elev = smoothstep(sea_level + 0.12, sea_level + 0.34, cont + ridge_mtn * 0.22);
            land_col = mix(land_col, vec3<f32>(0.36, 0.34, 0.32), mtn_elev * 0.48);
            let snow_peaks = smoothstep(0.62, 0.86, mtn_elev + abs(n_local.y) * 0.25);
            land_col = mix(land_col, vec3<f32>(0.90, 0.93, 0.97), snow_peaks * 0.78);
            albedo = mix(land_col, ocean_col, is_ocean);

            let cold_t = clamp((276.0 - temp_k) / 30.0, 0.0, 1.0);
            let cap_lat = mix(0.76, 0.44, cold_t);
            let ice_cap = smoothstep(cap_lat, cap_lat + 0.12, abs(n_local.y) + (cont - 0.5) * 0.14);
            albedo = mix(albedo, vec3<f32>(0.92, 0.96, 1.0), ice_cap);

            let bump_lod_o = smoothstep(0.011, 0.026, ang_rad) * (1.0 - is_ocean);
            if (bump_lod_o > 0.01) {
                n = apply_rock_bump(n_local, 8.8, seed_off, 0.020 * bump_lod_o, 0.0, 0.0, spin, tilt);
            }

            let sh_mask = smoothstep(0.55, 0.78, cloud_sh) * 0.38;
            albedo *= (1.0 - sh_mask);
            let cloud_cov = mix(0.56, 0.82, h3);
            let cloud_mask = smoothstep(0.50, 0.76, clouds) * cloud_cov;
            albedo = mix(albedo, vec3<f32>(0.96, 0.98, 1.0), cloud_mask);
            cloud_sunset_mask = cloud_mask;
            ocean_glint_mask = is_ocean * (1.0 - cloud_mask) * (1.0 - ice_cap);
            spec_strength = mix(0.03, 0.14, ice_cap);
            surf_roughness = mix(0.35, 0.08, is_ocean);
            rayleigh_veil = 0.42;
            atmo_col = mix(vec3<f32>(0.24, 0.62, 1.0), vec3<f32>(0.32, 0.78, 0.96), h1 * 0.5);
            atmo_strength = 0.95;
            has_sunset = 1.0;
        } else if (kind > 1.5 && kind < 2.5) {
            // === MOLTEN MAGMA WORLD (kind 2): Obsidian basalt plates + incandescent tectonic lava rivers ===
            let crust = fbm3_oct(n_local * 5.2 + seed_off, octs);
            let cracks = 1.0 - abs(fbm3_oct(n_local * 8.6 + seed_off * 2.1, octs) * 2.0 - 1.0);
            let fine_cracks = 1.0 - abs(fbm3_oct(n_local * 16.5 - seed_off, max(octs - 1, 2)) * 2.0 - 1.0);
            let lava = pow(clamp(cracks, 0.0, 1.0), 4.2) + pow(clamp(fine_cracks, 0.0, 1.0), 6.0) * 0.55 + smoothstep(0.66, 0.86, crust) * 0.42;
            let heat_fac = clamp((max(temp_k, excess_k) - 1000.0) / 1600.0, 0.38, 1.65);
            albedo = vec3<f32>(0.040, 0.034, 0.036);
            let magma_col = mix(vec3<f32>(1.55, 0.18, 0.02), vec3<f32>(3.45, 2.05, 0.68), clamp(lava * heat_fac, 0.0, 1.0));
            emissive = magma_col * clamp(lava * 1.70 * heat_fac, 0.0, 3.3);
            atmo_col = vec3<f32>(1.0, 0.36, 0.10);
            atmo_strength = 0.44 * min(heat_fac, 1.0);
            surf_roughness = 0.82;
        } else {
            // === TERRESTRIAL / SUPER-EARTH: MESSENGER/MRO/New Horizons Geology with Real 3D Cellular Craters! ===
            let terrain = fbm3_oct(n_local * (4.2 + h3 * 1.8) + seed_off, octs);
            let detail = fbm3_oct(n_local * 11.4 - seed_off * 1.4, max(octs - 1, 2));
            let is_icy = water_f > 0.25;
            let is_venus = !is_icy && temp_k > 355.0 && temp_k < 780.0 && iron_f < 0.36 && (kind > 2.5) && (h1 < 0.30);
            let is_mercury = !is_icy && !is_venus && (iron_f > 0.36 || (temp_k > 420.0 && h1 < 0.64));
            let is_desert = !is_icy && !is_venus && !is_mercury && temp_k > 315.0;

            if (is_venus) {
                let lat = n_local.y;
                let swirl = fbm3_oct(vec3<f32>(n_local.x * 3.4, lat * 5.2, n_local.z * 3.4) + seed_off + vec3<f32>(time * 0.03, 0.0, 0.0), octs);
                let chev = sin((lat * (8.0 + h2 * 5.0) + swirl * 3.6) + seed * 8.0) * 0.5 + 0.5;
                let v_dark = mix(vec3<f32>(0.76, 0.54, 0.26), vec3<f32>(0.68, 0.40, 0.20), h2);
                let v_bright = mix(vec3<f32>(0.97, 0.89, 0.64), vec3<f32>(0.94, 0.76, 0.48), h2);
                albedo = mix(v_dark, v_bright, 0.32 + 0.56 * chev);
                atmo_col = mix(vec3<f32>(1.0, 0.84, 0.44), vec3<f32>(1.0, 0.68, 0.34), h2);
                atmo_strength = 0.82;
                minnaert_k = 0.68;
                rayleigh_veil = 0.26;
                has_sunset = 0.88;
            } else {
                // Evaluate multi-scale 3D cellular impact craters when planet resolves visually (ang_rad > 0.008)
                let cr_lod = smoothstep(0.008, 0.020, ang_rad);
                var cr = vec3<f32>(0.0);
                var cr_freq = 6.2;
                var cr_bump = 0.036;
                if (cr_lod > 0.01) {
                    cr_freq = select(5.8, 7.2, is_mercury);
                    let cr_main = crater_field(n_local * cr_freq + seed_off * 0.5);
                    let cr_fine = crater_field(n_local * (cr_freq * 2.15) - seed_off * 0.35);
                    cr = (cr_main + cr_fine * vec3<f32>(0.38, 0.42, 0.30)) * cr_lod;
                }
                let bump_lod_r = smoothstep(0.010, 0.024, ang_rad);
                if (is_icy) {
                    let lineae = pow(1.0 - abs(fbm3_oct(n_local * 9.2 + seed_off, max(octs - 1, 2)) * 2.0 - 1.0), 5.0);
                    cr_bump = 0.016;
                    if (h1 > 0.55) {
                        let pluto_ice = mix(vec3<f32>(0.72, 0.66, 0.62), vec3<f32>(0.94, 0.90, 0.86), smoothstep(0.32, 0.72, terrain));
                        albedo = mix(vec3<f32>(0.42, 0.18, 0.15), pluto_ice, smoothstep(0.36, 0.62, terrain));
                        atmo_col = vec3<f32>(0.54, 0.76, 1.0);
                    } else {
                        let ice_base = mix(vec3<f32>(0.54, 0.68, 0.84), vec3<f32>(0.92, 0.96, 1.0), smoothstep(0.30, 0.74, terrain * 0.65 + detail * 0.35));
                        albedo = mix(ice_base, vec3<f32>(0.58, 0.36, 0.26), lineae * 0.58);
                        atmo_col = vec3<f32>(0.56, 0.82, 1.0);
                    }
                    albedo *= clamp(0.94 + cr.y * 0.14 - max(-cr.x, 0.0) * 0.18, 0.78, 1.12);
                    spec_strength = 0.24;
                    atmo_strength = 0.24;
                    surf_roughness = 0.38;
                } else if (is_mercury) {
                    // MESSENGER Mercury: graphite/charcoal silicate plains, multi-scale craters & bright ray ejecta!
                    cr_bump = 0.052;
                    var rego_lo = vec3<f32>(0.20, 0.19, 0.20);
                    var rego_hi = vec3<f32>(0.60, 0.56, 0.53);
                    if (h2 < 0.35) {
                        rego_lo = vec3<f32>(0.10, 0.10, 0.12);
                        rego_hi = vec3<f32>(0.38, 0.36, 0.40);
                    } else if (h2 > 0.68) {
                        rego_lo = vec3<f32>(0.25, 0.19, 0.16);
                        rego_hi = vec3<f32>(0.65, 0.52, 0.42);
                    }
                    albedo = mix(rego_lo, rego_hi, smoothstep(0.28, 0.76, terrain)) * (0.84 + 0.22 * detail);
                    albedo *= clamp(0.92 + cr.y * 0.24 - max(-cr.x, 0.0) * 0.36, 0.64, 1.22);
                    albedo = mix(albedo, rego_hi * 1.28, clamp(cr.z * 0.58, 0.0, 0.58));
                    spec_strength = 0.015;
                    surf_roughness = 0.96;
                } else if (is_desert) {
                    cr_bump = 0.032;
                    let shield = vec3<f32>(0.24, 0.16, 0.13);
                    let ochre = mix(vec3<f32>(0.76, 0.44, 0.22), vec3<f32>(0.84, 0.60, 0.32), h2);
                    let dune = vec3<f32>(0.92, 0.76, 0.52);
                    albedo = mix(shield, mix(ochre, dune, smoothstep(0.46, 0.82, terrain)), smoothstep(0.26, 0.68, terrain)) * (0.85 + 0.20 * detail);
                    albedo *= clamp(0.93 + cr.y * 0.16 - max(-cr.x, 0.0) * 0.24, 0.72, 1.15);
                    atmo_col = vec3<f32>(0.96, 0.68, 0.38);
                    atmo_strength = 0.34;
                    rayleigh_veil = 0.14;
                    has_sunset = 0.58;
                    surf_roughness = 0.78;
                } else if (h1 > 0.52) {
                    cr_bump = 0.034;
                    let basalt = vec3<f32>(0.18, 0.20, 0.23);
                    let highland = mix(vec3<f32>(0.42, 0.44, 0.40), vec3<f32>(0.54, 0.48, 0.38), h2);
                    let dust = vec3<f32>(0.70, 0.68, 0.62);
                    albedo = mix(basalt, mix(highland, dust, smoothstep(0.52, 0.82, terrain)), smoothstep(0.30, 0.72, terrain)) * (0.84 + 0.22 * detail);
                    albedo *= clamp(0.93 + cr.y * 0.18 - max(-cr.x, 0.0) * 0.26, 0.70, 1.16);
                    if (temp_k < 275.0) {
                        let polar_frost = smoothstep(0.76, 0.90, abs(n_local.y) + (terrain - 0.5) * 0.10);
                        albedo = mix(albedo, vec3<f32>(0.92, 0.94, 0.98), polar_frost * 0.78);
                    }
                    atmo_col = vec3<f32>(0.62, 0.78, 0.96);
                    atmo_strength = 0.32;
                    rayleigh_veil = 0.14;
                    has_sunset = 0.48;
                    surf_roughness = 0.80;
                } else {
                    // Mars Reconnaissance Orbiter rusty regolith highlands, basaltic basins, canyons & impact craters!
                    cr_bump = 0.040;
                    let basalt = vec3<f32>(0.24, 0.14, 0.11);
                    let rust = vec3<f32>(0.78, 0.37, 0.19);
                    let dust = vec3<f32>(0.88, 0.58, 0.36);
                    albedo = mix(basalt, mix(rust, dust, smoothstep(0.50, 0.82, terrain)), smoothstep(0.30, 0.72, terrain)) * (0.84 + 0.22 * detail);
                    albedo *= clamp(0.93 + cr.y * 0.20 - max(-cr.x, 0.0) * 0.28, 0.68, 1.18);
                    if (temp_k < 270.0) {
                        let polar_frost = smoothstep(0.80, 0.92, abs(n_local.y) + (terrain - 0.5) * 0.10);
                        albedo = mix(albedo, vec3<f32>(0.92, 0.91, 0.93), polar_frost * 0.75);
                    }
                    atmo_col = vec3<f32>(0.92, 0.56, 0.38);
                    atmo_strength = 0.28;
                    rayleigh_veil = 0.12;
                    has_sunset = 0.50;
                    surf_roughness = 0.86;
                }
                if (bump_lod_r > 0.01) {
                    n = apply_rock_bump(n_local, 8.6, seed_off, 0.022 * bump_lod_r, cr_freq, cr_bump * cr_lod, spin, tilt);
                }
            }

            if (excess_k > 280.0) {
                let glow = clamp((excess_k - 280.0) / 1100.0, 0.0, 1.0);
                let pulse = 0.84 + 0.16 * sin(time * 0.75 + terrain * 9.0);
                let veins = pow(1.0 - abs(fbm3_oct(n_local * 7.8 + seed_off, max(octs - 1, 2)) * 2.0 - 1.0), 4.2);
                let bb_lava = impact_blackbody(clamp(0.28 + 0.56 * glow, 0.0, 0.90));
                emissive = bb_lava * glow * veins * 1.85 * pulse;
                if (excess_k > 850.0) {
                    let vapor_t = clamp((excess_k - 850.0) / 1500.0, 0.0, 1.0);
                    atmo_col = mix(atmo_col, vec3<f32>(1.45, 0.50, 0.14), vapor_t);
                    atmo_strength = max(atmo_strength, 0.62 * vapor_t);
                }
            }
            if (kind > 4.5 && kind < 5.5) {
                atmo_col = mix(atmo_col, vec3<f32>(0.50, 0.78, 1.0), 0.7);
                atmo_strength = max(atmo_strength, 0.58);
                rayleigh_veil = max(rayleigh_veil, 0.26);
                has_sunset = max(has_sunset, 0.78);
            }
        }

        // Multi-star illumination loop (up to 3 stars): separate Cassini ring shadows, spectral diffuse,
        // twin GGX ocean sun-glints, Rayleigh aerial perspective, Fresnel day-rim, and dual colored sunsets!
        let r_body = length(center);
        let bounce_tint = mix(vec3<f32>(0.95, 0.58, 0.28), vec3<f32>(0.34, 0.58, 0.95), smoothstep(scene.time_and_disk.w * 0.7, scene.time_and_disk.w * 1.4, r_body));
        let ambient_vec = vec3<f32>(0.0042) + bounce_tint * (0.030 * gas);
        let ring_n_sh = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt));
        let cpd_sh = smoothstep(0.10, 0.36, gas);
        let r_out_sh = mix(2.45, 3.05, cpd_sh);

        var diff_acc = vec3<f32>(0.0);
        var spec_acc = vec3<f32>(0.0);
        var rayleigh_acc = vec3<f32>(0.0);
        var rayleigh_w_acc = 0.0;
        var day_rim_acc = vec3<f32>(0.0);
        var sunset_acc = vec3<f32>(0.0);
        var lit_geom_max = 0.0;

        for (var si = 0u; si < 3u; si = si + 1u) {
            let sl = scene.star_col_lum[si].w;
            if (sl <= 1.0e-5) {
                break;
            }
            let d_s = scene.star_pos_rad[si].xyz - hit_p;
            let d_s2 = max(dot(d_s, d_s), 0.004);
            let l_dir = d_s * inverseSqrt(d_s2);
            let w_s = (sl / d_s2) * p_inv_flux;
            let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.44);

            // Exact analytic Cassini ring shadow cast onto planet clouds for star `si`!
            var ring_shadow_i = 1.0;
            if (ring_s > 0.05) {
                let d_l = dot(l_dir, ring_n_sh);
                if (abs(d_l) > 1.0e-4) {
                    let tl = -dot(hit_rel, ring_n_sh) / d_l;
                    if (tl > 0.0) {
                        let r_hit = length(hit_rel + l_dir * tl) / max(rad, 1.0e-5);
                        if (r_hit > 1.24 && r_hit < r_out_sh) {
                            let sh_prof = cassini_ring_profile(r_hit, seed);
                            let cpd_tau = smoothstep(1.24, 1.45, r_hit) * (1.0 - smoothstep(r_out_sh - 0.35, r_out_sh, r_hit)) * 0.65;
                            let ring_tau = mix(sh_prof.x, cpd_tau, cpd_sh);
                            ring_shadow_i = 1.0 - clamp(ring_tau * ring_s * mix(0.84, 0.50, cpd_sh), 0.0, 0.86);
                        }
                    }
                }
            }

            let ndotl = dot(n, l_dir);
            let ndotl_geom = dot(n_geom, l_dir);
            lit_geom_max = max(lit_geom_max, clamp(ndotl_geom * 1.4 * w_s * 1.4, 0.0, 1.0));
            let geom_horizon = smoothstep(-0.04, 0.08, ndotl_geom);
            let vdotl = dot(view_dir, l_dir);

            var diffuse = 0.0;
            if (minnaert_k > 0.05) {
                let wrap_l = clamp((ndotl_geom + 0.07) / 1.07, 0.0, 1.0);
                let smooth_t = wrap_l * wrap_l * (3.0 - 2.0 * wrap_l);
                let soft_l = mix(pow(wrap_l, 1.15), smooth_t, 0.35);
                let limb_atten = mix(1.0, pow(max(ndotv, 0.08), 0.24), minnaert_k);
                diffuse = soft_l * limb_atten * 1.14 * ring_shadow_i;
            } else if (surf_roughness > 0.45) {
                let air_wrap = select(0.0, 0.035, atmo_strength > 0.20);
                let nl_r = (ndotl + air_wrap) / (1.0 + air_wrap);
                diffuse = regolith_diffuse(nl_r, ndotv, vdotl, surf_roughness) * geom_horizon * ring_shadow_i;
            } else {
                let wrap_o = clamp((ndotl + 0.08) / 1.08, 0.0, 1.0);
                diffuse = pow(wrap_o, 1.02) * smoothstep(-0.10, 0.06, ndotl_geom) * ring_shadow_i;
            }

            let half_v = normalize(l_dir + view_dir);
            let ndoth = max(dot(n, half_v), 0.0);
            let vdoth = max(dot(view_dir, half_v), 0.0);
            let std_spec = pow(ndoth, 52.0) * spec_strength * max(ndotl, 0.0) * geom_horizon;
            let ocean_spec = ocean_ggx_glint(ndoth, ndotv, max(ndotl, 0.0), vdoth) * ocean_glint_mask * geom_horizon * 1.15;
            let spec = (std_spec + ocean_spec) * ring_shadow_i;

            diff_acc += s_tint * (diffuse * 1.08 * w_s);
            spec_acc += s_tint * (spec * w_s);

            if (rayleigh_veil > 0.01) {
                let sun_scatter = smoothstep(-0.14, 0.55, ndotl_geom) * ring_shadow_i;
                rayleigh_acc += atmo_col * s_tint * (0.65 + 0.35 * sun_scatter) * (sun_scatter * w_s);
                rayleigh_w_acc += sun_scatter * w_s;
            }

            let day_rim_i = 0.05 + 0.95 * smoothstep(-0.18, 0.58, ndotl_geom);
            day_rim_acc += s_tint * (day_rim_i * w_s);

            let twilight_band = exp(-pow((ndotl_geom + 0.01) / 0.13, 2.0)) * smoothstep(-0.16, 0.14, ndotl_geom) * has_sunset * ring_shadow_i;
            let sunset_col = vec3<f32>(1.08, 0.38, 0.10) * mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.35);
            sunset_acc += sunset_col * (twilight_band * (fresnel * 0.48 + cloud_sunset_mask * 0.26) * w_s);
        }

        // Beer-Lambert Rayleigh aerial perspective veil across sunlit limbs of atmospheric worlds
        var lit_surface = albedo * (ambient_vec + diff_acc);
        if (rayleigh_veil > 0.01 && rayleigh_w_acc > 1.0e-4) {
            let airmass = clamp(1.0 - exp(-rayleigh_veil * (1.0 / max(ndotv, 0.22) - 0.85)), 0.0, 0.58);
            let veil_blend = clamp(airmass * rayleigh_w_acc * 0.62, 0.0, 0.62);
            lit_surface = mix(lit_surface, rayleigh_acc / max(rayleigh_w_acc, 1.0e-4), veil_blend);
        }

        var sphere_col = lit_surface + spec_acc + emissive;
        // Whispered ring-shine bounce light onto planet nightside (molten orange for synestia, subtle icy sheen!)
        if (abs_ring_s > 0.05) {
            let eq_w = 1.0 - abs(n_local.y) * 0.65;
            let night_w = 1.0 - clamp(lit_geom_max, 0.0, 1.0);
            if (is_synestia_ring) {
                sphere_col += albedo * vec3<f32>(0.52, 0.15, 0.03) * abs_ring_s * eq_w * (0.35 + 0.65 * night_w);
            } else {
                sphere_col += albedo * vec3<f32>(0.011, 0.010, 0.009) * ring_s * eq_w * night_w;
            }
        }
        sphere_col += atmo_col * fresnel * atmo_strength * day_rim_acc;
        sphere_col += sunset_acc;

        let s_alpha = ellip_aa * solid_blend;
        out = premul_over(vec4<f32>(sphere_col * s_alpha, s_alpha), out);
    }

    // Smoothly crossfade luminous accreting embryo glint into the emerging solid sphere!
    if (glint_weight > 0.01) {
        out = vec4<f32>(out.rgb + embryo_glint, out.a);
    }

    // Physical scale-height outer Rayleigh/Mie atmosphere hugging the exact oblate silhouette:
    // - Zero fake aura on airless Mercury!
    // - Dramatic Cassini backlit forward-scattering crescent from EVERY active star!
    let outer_atmo = planet_outer_atmo(kind, h1, h2, iron_f, water_f, temp_k, excess_k);
    if (outer_atmo.w > 0.01 && solid_blend > 0.02) {
        let glow_k = clamp((excess_k - 380.0) / 1600.0, 0.0, 1.0);
        let limb_dir = safe_norm3(p_closest, vec3<f32>(1.0, 0.0, 0.0));
        var halo_lit = vec3<f32>(0.0);
        for (var si = 0u; si < 3u; si = si + 1u) {
            let sl = scene.star_col_lum[si].w;
            if (sl <= 1.0e-5) {
                break;
            }
            let d_s = scene.star_pos_rad[si].xyz - center;
            let d_s2 = max(dot(d_s, d_s), 0.004);
            let sun_dir = d_s * inverseSqrt(d_s2);
            let w_s = (sl / d_s2) * p_inv_flux;
            let backlit = pow(max(dot(sun_dir, rd), 0.0), 3.0);
            let day_halo_i = mix(
                0.03 + 0.97 * smoothstep(-0.20, 0.55, dot(limb_dir, sun_dir)) + backlit * 0.72,
                1.0,
                glow_k,
            );
            let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.30);
            halo_lit += s_tint * (day_halo_i * w_s);
        }
        let scale_h = select(10.5, 6.2, glow_k > 0.25);
        let halo_edge_fade = (1.0 - smoothstep(1.06, 1.62, r_ellip)) * quad_edge_fade;
        // Strictly outside solid silhouette (1.0 - ellip_aa) -> zero bowtie bleed across planet face!
        let halo = exp(-max(r_ellip - 1.0, 0.0) * scale_h) * outer_atmo.w * 0.56 * halo_edge_fade * (1.0 - ellip_aa) * solid_blend;
        if (halo > 0.003) {
            out = vec4<f32>(out.rgb + outer_atmo.rgb * halo_lit * halo, out.a);
        }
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
