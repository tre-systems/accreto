// Premultiplied-alpha analytic 3D raycast renderer for:
// - Central protostar (granulated photosphere + pure-additive corona + 4-point diffraction glints)
// - Distance-LOD luminous starlit pebble glints for distant embryos (eliminates black peppercorns!)
// - Antialiased, tangent-bumped 3D worlds (Magma, Rocky, Ocean with clouds, Super-Earth, Sub-Neptune, Ice/Gas Giants)
// - Epoch-aware giant rings: warm spiral ALMA PDS 70c circumplanetary sub-disks -> cold backlit Cassini rings
// - Volumetric additive HDR giant-impact shockwave flash rings (kind == 10)

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    viewport: vec4<f32>, // size in pixels, half-frustum tangents
    camera_pos: vec4<f32>,
    eye_from_focus: vec4<f32>,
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
    // Up to 3 active stars (xyz = pos AU, w = physical radius; 0 if inactive)
    star_pos_rad: array<vec4<f32>, 3>,
    // Matching linear RGB + effective luminosity (xyz = RGB, w = lum; 0 if inactive)
    star_col_lum: array<vec4<f32>, 3>,
};

struct GpuPlanet {
    // xyz = world pos (AU), w = visual_radius (AU)
    pos_rad: vec4<f32>,
    // For planets (kind < 8.5): x = iron_frac, y = total_mass_me, z = water_frac, w = gas_frac
    comp: vec4<f32>,
    // x = temp_k, y = excess_heat_k, z = spin_angle, w = axial_tilt
    thermal_spin: vec4<f32>,
    // x = kind (0..8 = planet, 9 = protostar, 10 = impact, 11 = moon, 12 = xuv tail), y = seed/age_t, z = ring_strength/intensity, w = selected
    props: vec4<f32>,
    scars: array<vec4<f32>, 4>,
    scar_age: vec4<f32>,
    rings: vec4<f32>,
    medium: vec4<f32>,
    visibility: vec4<f32>,
    fill_direction: vec4<f32>,
    fill_color: vec4<f32>,
    satellites: array<vec4<f32>, 4>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(0) @binding(1) var<storage, read> planets: array<GpuPlanet>;

@group(1) @binding(0) var disk_light: texture_2d<f32>;
@group(1) @binding(1) var disk_sampler: sampler;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) instance_id: u32,
    @location(1) quad_uv: vec2<f32>,
};

// WGSL pow has an indeterminate result for a negative base.
fn square(x: f32) -> f32 { return x * x; }

// Fraction of direct light behind a circular occulter. Dilute a
// subpixel shadow or annular eclipse by the ratio of projected areas.
fn transmitted(offset: vec3<f32>, light: vec3<f32>, radius: f32, sun: f32, pixel: f32) -> f32 {
    let depth = dot(offset, light);
    if (depth <= 0.0) { return 1.0; }
    let separation = length(offset - depth * light);
    let blur = max(length(vec2<f32>(sun * depth, 0.5 * pixel)), 0.0001);
    let cover = min(1.0, square(radius / blur));
    return 1.0 - cover * (1.0 - smoothstep(abs(radius - blur), radius + blur, separation));
}

fn moon_light(body: GpuPlanet, point: vec3<f32>, light: vec3<f32>, sun: f32, pixel: f32) -> f32 {
    var visible = 1.0;
    if (body.fill_color.w > 0.0 && body.satellites[0].w > 0.0) {
        for (var j = 0u; j < 4u; j++) {
            let m = body.satellites[j];
            if (m.w <= 0.0) { break; }
            visible *= transmitted(m.xyz - point, light, m.w, sun, pixel);
        }
    }
    return mix(1.0, visible, body.fill_color.w);
}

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
    } else if (abs(ring_s) > 0.005) {
        // Allow for the largest circumplanetary disk.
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

// Exact orthonormal Pythagorean 3x3 rotation matrix (det = +1) applied between FBM/ridged octaves:
// completely eliminates cubic-lattice grid alignment on close-up mountains, canyons, continents & clouds!
const OCT_ROT: mat3x3<f32> = mat3x3<f32>(
    vec3<f32>(0.00, -0.80, -0.60),
    vec3<f32>(0.80,  0.36, -0.48),
    vec3<f32>(0.60, -0.48,  0.64),
);

fn fbm3_oct(p_in: vec3<f32>, octaves: i32) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < octaves; i = i + 1) {
        sum += amp * noise3(p);
        p = (OCT_ROT * p) * 2.04 + vec3<f32>(13.1, 7.7, 5.3);
        amp *= 0.5;
    }
    return sum;
}

// Normalized continuous-LOD 3D FBM: rotated octaves + fractional highest octave guarantee
// zero grid artifacts, C1 zoom smoothness, and exact 0.5 mean invariance at every distance!
fn fbm3_lod(p_in: vec3<f32>, lod: f32) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var norm = 0.0;
    var amp = 0.5;
    let max_i = min(max(i32(ceil(lod)), 1), 7);
    for (var i = 0; i < max_i; i = i + 1) {
        let w = clamp(lod - f32(i), 0.0, 1.0) * amp;
        sum += w * noise3(p);
        norm += w;
        p = (OCT_ROT * p) * 2.03 + vec3<f32>(13.1, 7.7, 5.3);
        amp *= 0.5;
    }
    return sum / max(norm, 1e-4);
}

// Sharp rotated-octave ridged multifractal for alpine cordilleras, tectonic canyons, icy lineae,
// turbulent cloud vorticity filaments & braided lava rifts
fn ridged3_lod(p_in: vec3<f32>, lod: f32) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var norm = 0.0;
    var amp = 0.55;
    var prev = 1.0;
    let max_i = min(max(i32(ceil(lod)), 1), 6);
    for (var i = 0; i < max_i; i = i + 1) {
        let n = 1.0 - abs(noise3(p) * 2.0 - 1.0);
        let r = n * n * (0.45 + 0.55 * prev);
        let w = clamp(lod - f32(i), 0.0, 1.0) * amp;
        sum += w * r;
        norm += w;
        prev = r;
        p = (OCT_ROT * p) * 2.07 + vec3<f32>(7.3, 19.1, 11.7);
        amp *= 0.48;
    }
    return sum / max(norm, 1e-4);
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
                        let rim = exp(-square((u - 0.96) / 0.21)) * 0.25;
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

// Fade a periodic feature before its phase advances by pi per pixel.
fn ring_filter(frequency: f32, footprint: f32) -> f32 {
    return 1.0 - smoothstep(1.5, 3.14, frequency * footprint);
}

fn ring_band(delta: f32, width: f32, footprint: f32) -> f32 {
    let variance = width * width + footprint * footprint / 6.0;
    return width * inverseSqrt(variance) * exp(-delta * delta / variance);
}

// The same radial optical-depth field drives transmission and shadows.
// Normalize radii only for texture lookup, never for intersections.
fn ring_profile(radius: f32, outer: f32, seed: f32, pixel: f32, narrow: f32) -> vec2<f32> {
    let scale = 1.24 / max(outer - 1.22, 0.08);
    let r_ring = 1.22 + (radius - 1.22) * scale;
    let footprint = pixel * scale;
    let shift = 0.11 * sin(seed * 24.1);
    let s1 = sin(r_ring * 46.0 + seed * 15.0);
    let s2 = cos(r_ring * 23.7 - seed * 9.3);
    let s3 = sin(r_ring * 118.0 + seed * 31.0);
    let s4 = cos(r_ring * 215.0 + s1 * 1.4);
    let ringlets = 0.62
        + 0.24 * s1 * s2 * ring_filter(70.0, footprint)
        + 0.11 * s3 * ring_filter(118.0, footprint)
        + 0.07 * s4 * ring_filter(215.0, footprint);

    let c_ring = smoothstep(1.25, 1.33, r_ring) * mix(0.24, 1.0, smoothstep(1.47, 1.54, r_ring));
    let b_boost = 1.0 + 0.32 * smoothstep(1.52, 1.62, r_ring) * (1.0 - smoothstep(1.82, 1.88, r_ring));
    let a_shelf = mix(1.0, 0.72, smoothstep(1.94, 2.02, r_ring));
    let outer_edge = 1.0 - smoothstep(2.31, 2.36, r_ring);

    let cassini = 1.0 - 0.94 * ring_band(r_ring - 1.895 - shift, 0.036 + 0.012 * cos(seed * 23.0), footprint);
    let huygens = 0.26 * ring_band(r_ring - 1.862 - shift, 0.008, footprint);
    let encke = 1.0 - 0.82 * ring_band(r_ring - 2.225 + shift * 0.38, 0.015, footprint);
    let keeler = 1.0 - 0.65 * ring_band(r_ring - 2.312, 0.009, footprint);
    let f_ring = 0.42 * ring_band(r_ring - 2.415, 0.014, footprint);

    let tau = max(c_ring * b_boost * a_shelf * outer_edge * ringlets * max(cassini, huygens) * encke * keeler, f_ring);
    let b_warmth = smoothstep(1.48, 1.64, r_ring) * (1.0 - smoothstep(1.86, 1.96, r_ring));
    let arcs = 0.68 * ring_band(r_ring - 2.24 - shift, 0.033, footprint)
        + 0.44 * ring_band(r_ring - 1.92, 0.023, footprint)
        + 0.30 * ring_band(r_ring - 1.72 + shift, 0.042, footprint);
    return vec2<f32>(mix(tau, arcs, narrow), b_warmth);
}

// Same radial column for the visible debris and its projected shadow.
fn debris_column(r: f32, outer: f32) -> f32 {
    let x = (r - 1.22) / max(outer - 1.22, 0.01);
    return smoothstep(1.22, 1.36, r) * exp(-(r - 1.22) * 1.32)
        * (1.0 - smoothstep(0.70, 1.0, x));
}

fn disk_taper(r: f32) -> f32 {
    return smoothstep(1.22, 1.53, r) * exp(-(r - 1.22) * 0.82)
        * (1.0 - smoothstep(2.28, 3.05, r));
}

// Continuous C1 physical planet appearance weights derived directly from continuous mass,
// composition, and temperature (zero sudden shader-branch jumps as worlds grow, cool, or evaporate!).
struct PlanetWeights {
    w_gas_giant: f32,
    w_ice_giant: f32,
    w_subnep: f32,
    w_solid: f32,
    w_magma: f32,
    w_ocean: f32,
    w_icy: f32,
    w_venus: f32,
    w_mercury: f32,
    w_desert: f32,
    w_super_atmo: f32,
    hot_giant: f32,
};

fn compute_planet_weights(
    mass_me: f32,
    iron_f: f32,
    water_f: f32,
    gas_f: f32,
    temp_k: f32,
    eq_temp_k: f32,
    h1: f32,
    air: f32,
    opacity: f32,
) -> PlanetWeights {
    // 1. Envelope hierarchy (strictly sums to 1.0: gas giant -> ice giant -> sub-Neptune -> exposed solid core)
    let w_gg = smoothstep(0.18, 0.42, gas_f) * smoothstep(20.0, 50.0, mass_me);
    let w_ig_raw = max(
        smoothstep(0.03, 0.12, gas_f) * smoothstep(5.5, 11.5, mass_me),
        smoothstep(0.24, 0.38, water_f)
            * (1.0 - smoothstep(185.0, 235.0, eq_temp_k))
            * smoothstep(6.0, 12.0, mass_me),
    );
    let w_sn_raw = max(opacity, smoothstep(0.002, 0.022, gas_f) * smoothstep(1.1, 2.5, mass_me));

    let rem1 = 1.0 - w_gg;
    let w_ig = rem1 * w_ig_raw;
    let rem2 = max(rem1 - w_ig, 0.0);
    let w_sn = rem2 * w_sn_raw;
    let w_solid = max(rem2 - w_sn, 0.0);

    // 2. Continuous solid-core regimes (magma ocean -> liquid ocean -> glacial ice -> Venus -> Mercury -> desert/rock)
    let w_magma = smoothstep(1080.0, 1620.0, temp_k);
    let not_magma = 1.0 - w_magma;
    let w_ocean = not_magma * air * (1.0 - smoothstep(330.0, 420.0, temp_k))
        * smoothstep(0.025, 0.09, water_f)
        * smoothstep(195.0, 228.0, eq_temp_k)
        * (1.0 - smoothstep(276.0, 312.0, eq_temp_k))
        * smoothstep(0.08, 0.24, mass_me);
    let w_icy = not_magma
        * (1.0 - w_ocean)
        * smoothstep(0.16, 0.32, water_f)
        * (1.0 - smoothstep(200.0, 250.0, eq_temp_k));
    let w_venus = not_magma * air
        * (1.0 - w_ocean)
        * (1.0 - w_icy)
        * smoothstep(325.0, 395.0, eq_temp_k)
        * (1.0 - smoothstep(690.0, 820.0, eq_temp_k))
        * (1.0 - smoothstep(0.32, 0.40, iron_f))
        * smoothstep(0.20, 0.65, mass_me)
        * (1.0 - smoothstep(0.24, 0.36, h1));
    let w_mercury = not_magma
        * (1.0 - w_ocean)
        * (1.0 - w_icy)
        * (1.0 - w_venus)
        * max(
            smoothstep(0.32, 0.42, iron_f),
            smoothstep(390.0, 470.0, eq_temp_k) * (1.0 - smoothstep(0.58, 0.70, h1)),
        );
    let w_desert = smoothstep(295.0, 355.0, eq_temp_k);
    let w_super_atmo = air * smoothstep(1.2, 3.2, mass_me) * (1.0 - w_mercury) * not_magma;
    let hot_giant = smoothstep(720.0, 1320.0, temp_k);

    return PlanetWeights(
        w_gg,
        w_ig,
        w_sn,
        w_solid,
        w_magma,
        w_ocean,
        w_icy,
        w_venus,
        w_mercury,
        w_desert,
        w_super_atmo,
        hot_giant,
    );
}

// Continuous outer atmospheric tint & optical scale strength (zero hard jumps across archetypes;
// airless rocky/Mercury bodies approach 0.0 aura so limbs stay razor-crisp against deep space!)
fn planet_outer_atmo(
    pw: PlanetWeights,
    mass_me: f32,
    h1: f32,
    h2: f32,
    excess_k: f32,
) -> vec4<f32> {
    let gg_cool = select(vec3<f32>(0.94, 0.78, 0.56), vec3<f32>(0.68, 0.80, 0.96), h1 >= 0.46 && h1 < 0.68);
    let gg_col = mix(gg_cool, vec3<f32>(0.92, 0.40, 0.78), pw.hot_giant);
    let gg_a = mix(0.20, 0.34, pw.hot_giant);

    let ig_cool = select(vec3<f32>(0.36, 0.78, 1.0), vec3<f32>(0.42, 0.88, 0.92), h1 >= 0.36);
    let ig_col = mix(ig_cool, vec3<f32>(1.15, 0.48, 0.22), pw.hot_giant * 0.75);
    let sn_cool = select(vec3<f32>(0.46, 0.82, 1.0), vec3<f32>(0.68, 0.64, 1.0), h1 >= 0.68);
    let sn_col = mix(sn_cool, vec3<f32>(1.28, 0.52, 0.20), pw.hot_giant * 0.82);

    // Solid-core outer atmosphere blend: small airless rocky worlds smoothly drop to ~0.0 halo!
    let air_mass = smoothstep(0.55, 1.45, mass_me);
    let rock_base_col = select(vec3<f32>(0.92, 0.58, 0.38), vec3<f32>(0.62, 0.78, 0.96), h1 > 0.52);
    var solid_col = rock_base_col;
    var solid_a = 0.09 * air_mass;
    solid_col = mix(solid_col, vec3<f32>(0.48, 0.78, 1.0), pw.w_super_atmo * 0.75);
    solid_a = mix(solid_a, 0.28, pw.w_super_atmo);
    solid_col = mix(solid_col, vec3<f32>(0.54, 0.80, 1.0), pw.w_icy);
    solid_a = mix(solid_a, 0.04 * air_mass, pw.w_icy);
    let venus_col = mix(vec3<f32>(1.0, 0.84, 0.46), vec3<f32>(1.0, 0.68, 0.34), h2);
    solid_col = mix(solid_col, venus_col, pw.w_venus);
    solid_a = mix(solid_a, 0.38, pw.w_venus);
    solid_col = mix(solid_col, vec3<f32>(0.24, 0.66, 1.0), pw.w_ocean);
    solid_a = mix(solid_a, 0.46, pw.w_ocean);
    solid_a *= (1.0 - pw.w_mercury);
    let magma_col = vec3<f32>(1.40, 0.42, 0.10);
    solid_col = mix(solid_col, magma_col, pw.w_magma);
    solid_a = mix(solid_a, 0.36, pw.w_magma);

    var col = gg_col * (pw.w_gas_giant * gg_a)
        + ig_col * (pw.w_ice_giant * 0.26)
        + sn_col * (pw.w_subnep * 0.30)
        + solid_col * (pw.w_solid * solid_a);
    var alpha = pw.w_gas_giant * gg_a
        + pw.w_ice_giant * 0.26
        + pw.w_subnep * 0.30
        + pw.w_solid * solid_a;
    if (alpha > 1e-4) {
        col /= alpha;
    }

    // Smooth post-impact incandescent silicate vapor envelope
    let glow_k = smoothstep(550.0, 1850.0, excess_k) * (1.0 - pw.w_gas_giant * 0.75);
    col = mix(col, vec3<f32>(1.45, 0.46, 0.12), glow_k * 0.88);
    alpha = max(alpha, glow_k * 0.48);
    return vec4<f32>(col, alpha);
}

// Orthonormal tangent-space procedural bump mapping (geological FBM + ridged canyons + multi-scale 3D craters)
fn apply_rock_bump(
    n_local: vec3<f32>,
    freq: f32,
    seed_off: vec3<f32>,
    strength: f32,
    crater_freq: f32,
    crater_strength: f32,
    ridge_strength: f32,
    micro_crater: f32,
    bump_lod: f32,
    spin: f32,
    tilt: f32,
) -> vec3<f32> {
    let up_ref = select(vec3<f32>(0.0, 1.0, 0.0), vec3<f32>(1.0, 0.0, 0.0), abs(n_local.y) > 0.92);
    let t_loc = normalize(cross(up_ref, n_local));
    let b_loc = cross(n_local, t_loc);
    // Adaptive finite-difference step tightens as you zoom in for razor-sharp close-up relief!
    let eps = mix(0.011, 0.0042, clamp((bump_lod - 2.5) / 3.5, 0.0, 1.0));
    let p_t = normalize(n_local + t_loc * eps);
    let p_b = normalize(n_local + b_loc * eps);

    let f_lod = min(bump_lod, 5.2);
    var h0 = fbm3_lod(n_local * freq + seed_off, f_lod) * strength;
    var hx = fbm3_lod(p_t * freq + seed_off, f_lod) * strength;
    var hy = fbm3_lod(p_b * freq + seed_off, f_lod) * strength;

    if (ridge_strength > 0.001) {
        let rf = freq * 0.78;
        h0 += ridged3_lod(n_local * rf - seed_off * 0.6, min(bump_lod, 4.5)) * ridge_strength;
        hx += ridged3_lod(p_t * rf - seed_off * 0.6, min(bump_lod, 4.5)) * ridge_strength;
        hy += ridged3_lod(p_b * rf - seed_off * 0.6, min(bump_lod, 4.5)) * ridge_strength;
    }

    if (crater_strength > 0.001) {
        h0 += crater_field(n_local * crater_freq + seed_off * 0.5).x * crater_strength;
        hx += crater_field(p_t * crater_freq + seed_off * 0.5).x * crater_strength;
        hy += crater_field(p_b * crater_freq + seed_off * 0.5).x * crater_strength;
        if (micro_crater > 0.001) {
            let cf2 = crater_freq * 2.25;
            h0 += crater_field(n_local * cf2 - seed_off * 0.35).x * micro_crater;
            hx += crater_field(p_t * cf2 - seed_off * 0.35).x * micro_crater;
            hy += crater_field(p_b * cf2 - seed_off * 0.35).x * micro_crater;
        }
    }

    let d_t = (hx - h0) / eps;
    let d_b = (hy - h0) / eps;
    // Clamp tangent perturbation strictly (< ~28 deg geological slope) so normals never invert into black blobs!
    let grad = t_loc * d_t + b_loc * d_b;
    let g_len = length(grad);
    let g_clamped = grad * min(1.0, 0.52 / max(g_len, 1e-5));
    let n_loc_b = normalize(n_local - g_clamped);
    return normalize(rotate_x(rotate_y(n_loc_b, spin), tilt));
}

// Premultiplied-alpha Porter-Duff "src OVER dst" helper
fn premul_over(src: vec4<f32>, dst: vec4<f32>) -> vec4<f32> {
    return src + dst * (1.0 - src.a);
}

fn shade(in: VsOut) -> vec4<f32> {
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
    // The billboard only bounds the draw. Derive the ray from the pixel
    // centre so moving its corners cannot shake close-up surface detail.
    let slope = (in.clip_pos.xy / scene.viewport.xy - 0.5) * vec2<f32>(2.0, -2.0) * scene.viewport.zw;
    let rd = normalize(scene.camera_forward.xyz
        + scene.camera_right.xyz * slope.x + scene.camera_up.xyz * slope.y);
    let oc = select(ro - center, scene.eye_from_focus.xyz, kind < 8.5 && selected > 0.5);
    let b = dot(oc, rd);
    let t_closest = max(-b, 0.0);
    let p_closest = oc + rd * t_closest;
    let disc = rad * rad - dot(p_closest, p_closest);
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
        let near_tail = oc_t - b_t * rd;
        let disc_t = r_box * r_box - dot(near_tail, near_tail);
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
        for (var st_i = 0; st_i < steps_t; st_i = st_i + 1) {
            let tc = t0 + (f32(st_i) + 0.5) * dt_t;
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
        let comp_code = body.thermal_spin.x;
        // Reconstruct the orbit in physical host radii for eclipses. The
        // display separates and enlarges tiny moons for readability.
        let orbit_rp = normalize(center - host_center) * body.medium.x;
        let sun_ray = scene.star_pos_rad[0].xyz - host_center;
        let eclipse_far = transmitted(-orbit_rp, normalize(sun_ray), 1.0,
            scene.star_pos_rad[0].w / max(length(sun_ray), 1e-5), 2.0 * body.medium.z);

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
        // Fade topography by projected radius, including foreshortening.
        let pixels = ang_rad_m * scene.viewport.y / (2.0 * scene.viewport.w) * sqrt(max(ndotv, 0.06));
        let relief = smoothstep(18.0, 58.0, pixels);
        let fine = smoothstep(32.0, 88.0, pixels);
        let base_n = mix(0.5, fbm3_lod(n_local * 5.2 + seed_off, 1.0 + 2.0 * relief), smoothstep(3.0, 14.0, pixels));
        let fine_n = mix(0.5, fbm3_oct(n_local * 11.8 - seed_off, 2), relief);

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
            albedo = mix(albedo, vec3<f32>(0.58, 0.34, 0.22), clamp(lineae * 0.68 * relief + chaos * 0.22, 0.0, 0.82));
            if (relief > 0.01) {
                n = apply_rock_bump(n_local, 9.2, seed_off, 0.016 * relief, 5.2, 0.012 * relief, 0.008 * relief, 0.0, 3.6, spin, 0.0);
            }
            spec_s = 0.30;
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
            moon_rough = 0.68;
        } else {
            // Apollo-grade Cratered Lunar / Rocky Moon: dark basalt maria, cellular impact bowls & ray ejecta!
            let maria = smoothstep(0.42, 0.64, base_n);
            let cr = crater_field(n_local * 5.6 + seed_off * 0.5) * relief;
            let cr_fine = crater_field(n_local * 12.0 - seed_off * 0.3) * fine;
            albedo = mix(vec3<f32>(0.21, 0.21, 0.23), vec3<f32>(0.68, 0.66, 0.63), maria);
            albedo *= clamp(0.86 + cr.y * 0.26 - max(-cr.x, 0.0) * 0.45 + cr_fine.y * 0.14, 0.58, 1.24);
            albedo = mix(albedo, vec3<f32>(0.88, 0.87, 0.85), clamp(cr.z * 0.55, 0.0, 0.55));
            if (relief > 0.01) {
                n = apply_rock_bump(n_local, 9.5, seed_off, 0.016 * relief, 5.6, 0.048 * relief, 0.006 * relief, 0.016 * fine, 4.0, spin, 0.0);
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
            let d_s = scene.star_pos_rad[si].xyz - host_center;
            m_tot_flux += sl / max(dot(d_s, d_s), 0.0025);
        }
        let m_inv_flux = 1.0 / max(m_tot_flux, 1.0e-6);

        var m_diff_col = vec3<f32>(0.0);
        var m_spec_col = vec3<f32>(0.0);
        var m_atmo_acc = vec3<f32>(0.0);
        var m_ecl_avg = 0.0;
        var planetshine = vec3<f32>(0.0);
        let to_host = normalize(host_center - hit_p);
        for (var si = 0u; si < 3u; si = si + 1u) {
            let sl = scene.star_col_lum[si].w;
            if (sl <= 1.0e-5) {
                break;
            }
            let d_s = scene.star_pos_rad[si].xyz - host_center;
            let d_s2 = max(dot(d_s, d_s), 0.0025);
            let l_dir = normalize(d_s);
            let w_s = body.visibility[si] * (sl / d_s2) * m_inv_flux;
            let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.42);

            let dp_host = orbit_rp + n_geom_m * body.medium.z;
            let eclipse = transmitted(-dp_host, l_dir, 1.0,
                scene.star_pos_rad[si].w / max(length(d_s), 1e-5), 0.012);
            m_ecl_avg += eclipse * w_s;
            let phase = 0.5 - 0.5 * dot(l_dir, to_host);
            planetshine += s_tint * (0.42 * phase * max(dot(n, to_host), 0.0) * w_s
                / max(body.medium.x * body.medium.x, 1.0));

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
        let umbra = vec3<f32>(0.018, 0.004, 0.001) * (1.0 - m_ecl_avg) * body.medium.y;
        var m_col = albedo * (vec3<f32>(0.003) + umbra + planetshine + m_diff_col) + m_spec_col + emissive;
        m_col += atmo_col * fresnel * atmo_s * m_atmo_acc;
        let m_alpha = sphere_aa * moon_fade * m_solid;
        return vec4<f32>(m_col * m_alpha + m_glint, m_alpha);
    }

    // === CASE 0: 3D VOLUMETRIC DOMAIN-WARPED BLACKBODY GIANT-IMPACT PLUME (kind == 10) ===
    if (kind > 9.5) {
        let age_t = clamp(seed, 0.0, 1.0);
        let intensity = clamp(ring_s, 0.45, 2.6);
        let regime = floor(selected + 0.01);
        let seed_p = fract(selected) * 2.0;
        let b_param = clamp(body.comp.w, 0.0, 1.0);
        let ice_f = clamp(body.thermal_spin.w, 0.0, 1.0);

        // Same relative velocity and plane as the ballistic ejecta.
        let w_n = safe_norm3(body.medium.xyz, vec3<f32>(0.0, 1.0, 0.0));
        let v_raw = body.thermal_spin.xyz - w_n * dot(body.thermal_spin.xyz, w_n);
        let v_sh = safe_norm3(v_raw, vec3<f32>(1.0, 0.0, 0.0));
        let u_ax = safe_norm3(cross(v_sh, w_n), vec3<f32>(0.0, 0.0, 1.0));
        let peak = clamp(body.medium.w / 7500.0, 0.0, 1.0);
        var accum = vec3<f32>(0.0);
        var transmittance = 1.0;
        // Intersect the enlarged survivor before integrating the plume.
        // Distances along the ray are relative to closest approach to the
        // contact point. A hit-and-run has no attached surface.
        let host_radius = body.rings.w;
        let along = dot(body.rings.xyz, rd);
        let off_axis = length(p_closest + body.rings.xyz - along * rd);
        let near_side = -along - sqrt(max(host_radius * host_radius - off_axis * off_axis, 0.0));
        let pixel = max(1e-7, 2.0 * scene.viewport.w * t_closest / scene.viewport.y);
        let covers = (1.0 - smoothstep(host_radius - pixel, host_radius + pixel, off_axis))
            * smoothstep(0.0, 1.5 * pixel, host_radius);
        let exposed = mix(1.0, smoothstep(-0.26 * rad, 0.02 * rad, near_side), covers);

        // Contact light. A compact saturated core gives way to the colour
        // of the hot material. Only the optical glint is camera-aligned.
        let q_sky = p_closest / max(rad, 1e-6);
        let pixel_r = pixel / max(rad, 1e-6);
        let flash_t = exp(-age_t * 14.0) * (1.0 - smoothstep(0.12, 0.38, age_t));
        let hot_col = impact_blackbody(peak);
        let power = sqrt(intensity);
        if (flash_t > 0.001) {
            let sx = dot(q_sky, scene.camera_right.xyz);
            let sy = dot(q_sky, scene.camera_up.xyz);
            let d2 = r_norm * r_norm;
            let core = exp(-d2 * 16.0);
            let halo = exp(-d2 * 2.45);
            let width = max(0.043, pixel_r * 0.72);
            let glint = (exp(-abs(sy) / width - abs(sx) * 1.85)
                + 0.6 * exp(-abs(sx) / width - abs(sy) * 2.55)) * (0.043 / width);
            accum += hot_col * power * exposed * flash_t * (9.0 * core + 1.35 * halo + 1.9 * glint);
        }

        // A thin, tilted sheet of incandescent ejecta. Project a finite
        // thickness so the rim stays smooth even when viewed edge-on.
        let expansion = select(select(2.25, 2.65, regime > 2.5), 1.65, regime < 0.5);
        let spread = pow(age_t, 0.56);
        let r_env = rad * (0.75 + expansion * spread);
        let shell_t = smoothstep(0.0, 0.065, age_t) * (1.0 - smoothstep(0.10, 0.64, age_t));
        if (shell_t > 0.0 && r_norm < 3.55) {
            let mu = dot(rd, w_n);
            let tilt = dot(q_sky, w_n);
            let flatten = select(0.22, 0.54, regime > 2.5);
            let inv = 1.0 / (mu * mu + flatten);
            let projected = q_sky - rd * (tilt * mu * inv);
            let theta = atan2(dot(projected, v_sh), dot(projected, u_ax) + 1e-6);
            let phase = theta + seed_p * 6.28318 + 0.34 * spread;
            let shear = sin(phase * 3.0) * 0.075 + sin(phase * 7.0 + seed_p) * 0.042;
            let reach = (0.19 + (0.85 + expansion) * spread) * (1.0 + shear);
            let offset = sqrt(dot(q_sky, q_sky) + tilt * tilt * inv) - reach;
            let width = 0.07 + 0.14 * age_t;
            let blur = sqrt(width * width + pixel_r * pixel_r);
            let rim = exp(-offset * offset / (blur * blur)) * width / blur;
            let strands = 0.5 + 0.5 * sin(phase * 9.0 + 1.8 * sin(phase * 4.0));
            let lobes = 0.5 + 0.5 * cos(2.0 * theta + b_param);
            let extent_px = reach / pixel_r;
            let ridges = mix(0.5, strands, smoothstep(2.0, 8.0, extent_px));
            let breakup = (0.08 + lobes * lobes) * (0.18 + ridges * ridges);
            let sheet_z = -tilt * mu * inv * rad;
            let visible = mix(1.0, smoothstep(-pixel - 0.1 * rad, pixel + 0.1 * rad, near_side - sheet_z), covers);
            // Uneven fans of bright splinters, fixed to the impact plane.
            // Integer angular harmonics meet across the atan2 seam.
            let curl = theta + seed_p * 6.28318 + 0.14 * offset * (0.35 + b_param);
            let fork = sin(5.0 * curl + seed_p * 7.0);
            let branch = sin(3.0 * curl - seed_p * 4.0);
            let thread = sin(19.0 * curl + 1.85 * fork + 1.1 * branch);
            let tip = offset - (0.14 + 0.135 * branch);
            let spray = smoothstep(0.78, 1.0, thread) * smoothstep(7.0, 21.0, extent_px)
                * exp(-tip * tip * (27.0 - 13.0 * branch))
                * (0.06 + 0.94 * ridges * ridges) * (0.55 + 0.45 * fork);
            accum += hot_col * power * shell_t * visible
                * (breakup * (1.45 * rim + 0.18 * exp(-offset * offset * 9.0)) + 1.65 * spray);
        }

        // The vapor cools and leaves a slower cloud of illuminated dust.
        let disc_env = r_env * r_env - dot(p_closest, p_closest);
        if (disc_env > 0.0) {
            let s_disc = sqrt(disc_env);
            let t0 = max(-b - s_disc, 1e-5);
            let t1 = -b + min(s_disc, mix(s_disc, near_side, covers));
            if (t1 > t0) {
                let steps = 12;
                let dt_s = (t1 - t0) / f32(steps);
                var scatter = vec3<f32>(0.0);
                var flux = 0.0;
                for (var si = 0u; si < 3u; si++) {
                    let source = scene.star_col_lum[si];
                    if (source.w <= 0.0) { break; }
                    let ray = center - scene.star_pos_rad[si].xyz;
                    let d2 = max(dot(ray, ray), 1e-6);
                    let mu = dot(ray * inverseSqrt(d2), -rd);
                    scatter += source.rgb * (source.w / d2) * (0.35 + 1.65 * hg_phase(mu, 0.42));
                    flux += source.w / d2;
                }
                let star_phase = scatter / max(flux, 1e-8);
                let seed_vec = vec3<f32>(seed_p * 11.7, seed_p * 17.3, seed_p * 23.9);
                let fade_env = smoothstep(0.0, 0.045, age_t) * pow(1.0 - age_t, 1.20) * power;

                for (var s_i = 0; s_i < steps; s_i = s_i + 1) {
                    let t_cur = t0 + (f32(s_i) + 0.5) * dt_s;
                    let q = (oc + rd * t_cur) / max(r_env, 1e-4);

                    let qx = dot(q, u_ax);
                    let qy = dot(q, v_sh);
                    let qz = dot(q, w_n);

                    var q_aniso: vec3<f32>;
                    var polar_jet = 0.0;
                    if (regime > 1.5 && regime < 2.5) {
                        // Grazing Hit-and-Run: curved molten tidal bridge stretching along shear tangent!
                        let qy_c = (qy - 0.38 * qx * qx * (0.4 + age_t)) / (1.0 + 1.55 * age_t);
                        q_aniso = vec3<f32>(qx * 2.6, qy_c - 0.16, qz * 3.1);
                    } else if (regime > 0.5 && regime < 1.5) {
                        // Oblique Giant / Synestia: oblate swirling vapor torus + sheared crescent!
                        let swirl = 1.65 * age_t / (0.35 + qx * qx + qy * qy);
                        let cs = cos(swirl);
                        let sn = sin(swirl);
                        let rx = qx * cs - qy * sn;
                        let ry = (qx * sn + qy * cs) / (1.0 + 1.15 * age_t);
                        q_aniso = vec3<f32>(rx, ry, qz * 2.05);
                        polar_jet = exp(-(qx * qx + qy * qy) * 14.0) * exp(-abs(qz) * 2.5) * (1.0 - age_t);
                    } else if (regime > 2.5) {
                        // A wide, expanding spray biased along the incoming direction.
                        q_aniso = vec3<f32>(qx, qy - 0.18 * age_t, qz * 1.14);
                    } else {
                        // Compact, rapidly collapsing accretion splash.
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
                    // Sheared streams of debris break away from the cooling shell.
                    let sheet = 1.0 - smoothstep(0.03, 0.22, abs(q_aniso.z - 0.13 * (n1 - 0.5)));
                    let fragments = sheet * smoothstep(0.32, 0.70, r_aniso) * (1.0 - smoothstep(0.78, 1.05, r_aniso))
                        * smoothstep(0.64, 0.94, ridged) * smoothstep(0.12, 0.48, age_t);
                    let dens = (radial_fall * shell_mod * (0.28 + 1.25 * ridged) + polar_jet * 0.65 + fragments * 0.65) * fade_env;
                    if (dens < 0.002) {
                        continue;
                    }

                    // Local temperature cools over age_t and drops toward outer wispy rims
                    let local_t = clamp((1.0 - age_t * 0.94) * (1.04 - 0.54 * r_aniso) + 0.28 * ridged + polar_jet * 0.35, 0.0, 1.0);
                    // Composition tints cool dust, temperature sets incandescence.
                    let emit_col = impact_blackbody(peak * local_t) * smoothstep(0.06, 0.23, peak * local_t);
                    let dust_phase = smoothstep(0.24, 0.68, age_t);
                    let dust_col = mix(vec3<f32>(0.44, 0.26, 0.16), vec3<f32>(0.42, 0.56, 0.72), ice_f) * star_phase;
                    let step_rad = emit_col * (2.35 - dust_phase * 2.15) + dust_col * dust_phase * 0.82;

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
        let flare = select(1.0 + scene.star_and_hz.y * 0.35, 1.04, is_outer_or_flyby);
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
        let streamer = 0.91 + 0.09 * sin(ang_s * 6.0 + time * 0.6) * cos(ang_s * 3.0 - time * 0.35);

        let quad_fade = (1.0 - smoothstep(2.2, 5.8, r_corona)) * quad_edge_fade;
        let r_edge_start = 0.86 * core_ratio;
        let core_boost = mix(1.95, 1.0, core_ratio);
        let c_falloff = mix(1.55, 1.0, corona_tight);
        let c_gain = mix(0.58, 1.0, corona_tight);
        // Delicate coronal magnetic streamers + subtle chromospheric red-gold prominence glow near limb
        let corona_inner = exp(-max(r_corona - r_edge_start, 0.0) * 2.75 * c_falloff) * 1.25 * c_gain * core_boost * streamer * quad_edge_fade;
        let corona_outer = exp(-max(r_corona - r_edge_start, 0.0) * 1.48 * c_falloff) * (0.11 + 0.09 * gas) * c_gain * quad_fade;
        let rim_d = (r_corona - 1.03) / 0.14;
        let chromo_rim = exp(-rim_d * rim_d) * core_ratio * 0.34 * quad_edge_fade;
        // Resolved limb only. Stylised loops fade with the young disk.
        var loops = 0.0;
        if (r_corona > 0.97 && r_corona < 1.52 && corona_rad / cam_dist_s > 0.025) {
            let phase = time * 0.32 + 17.0 * seed;
            let arc = vec2<f32>(sx, sy) - 0.98 * vec2<f32>(cos(phase * 0.28), sin(phase * 0.28));
            let filament = length(arc) - (0.22 + 0.055 * sin(phase) + 0.009 * sin(ang_s * 38.0 + time));
            let resolved = smoothstep(0.025, 0.09, corona_rad / cam_dist_s);
            loops = resolved * (0.35 + 0.65 * gas) * (0.65 + 0.35 * cos(phase))
                * (exp(-abs(filament) * 62.0) + 0.36 * exp(-abs(filament + 0.055) * 80.0));
        }
        let spike_h = exp(-abs(sy) * 16.5) * exp(-abs(sx) * 0.55);
        let spike_v = exp(-abs(sx) * 16.5) * exp(-abs(sy) * 0.55);
        let spike_zoom_fade = 1.0 - smoothstep(0.04, 0.18, corona_rad / cam_dist_s);
        let spike_mask = (spike_h + spike_v) * 0.12 * c_gain * smoothstep(0.55 * core_ratio + 0.10, 1.4, r_corona) * quad_fade * spike_zoom_fade;
        // Subtle optical diffraction chromatic dispersion along telescope spider spikes
        let disp_w = clamp((r_corona - 1.1) * 0.32, 0.0, 1.0);
        let spike_tint = mix(star_rgb, star_rgb * vec3<f32>(1.12, 0.98, 0.90) + vec3<f32>(0.0, 0.04, 0.10) * sin(r_corona * 5.0), disp_w * 0.45);

        let corona_col = (star_rgb * (corona_inner + corona_outer) + vec3<f32>(1.35, 0.45, 0.22) * (chromo_rim + 0.74 * loops) + spike_tint * spike_mask) * flare;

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
                let active_lat = exp(-square((abs(n.y) - 0.32) / 0.28));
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
        // Keep the faint end of the corona continuous against the disk.
        // A hard RGB cutoff exposes the billboard boundary on dark skies.
        return vec4<f32>(out_rgb, sphere_aa);
    }

    // === CASE 2: CONTINUOUS DISTANCE-LOD GLINT-TO-SPHERE EMERGENCE & TRUE-SCALE PHOTOMETRIC GLINTS ===
    let cam_dist = max(length(oc), 0.05);
    let ang_rad = rad / cam_dist;
    let pixel_radius = 2.0 * scene.viewport.w / (scene.viewport.y * max(ang_rad, 1e-6));
    let ang_off = d_perp / cam_dist;
    let h1 = fract(seed * 13.37 + 0.19);
    let h2 = fract(seed * 37.91 + 0.43);
    let h3 = fract(seed * 73.13 + 0.71);
    let iron_f = body.comp.x;
    let mass_me = max(body.comp.y, 1e-4);
    let water_f = body.comp.z;
    let gas_f = body.comp.w;
    let temp_k = body.thermal_spin.x;
    let excess_k = body.thermal_spin.y;
    let eq_temp_k = body.medium.z;
    let air = body.medium.y;
    let pw = compute_planet_weights(mass_me, iron_f, water_f, gas_f, temp_k, eq_temp_k, h1, air, body.medium.w);

    // Driven purely by projected angular size so growing protoplanets condense smoothly out of
    // luminous starlit clumps into solid 3D spheres, and True Scale planets shine as crisp pinpoints.
    let solid_blend = select(smoothstep(0.00058, 0.00148, ang_rad), 1.0, selected > 0.5 && ang_rad > 0.00045);
    let glint_weight = 1.0 - solid_blend;

    var embryo_glint = vec3<f32>(0.0);
    if (glint_weight > 0.01) {
        let ice_w = clamp(water_f * 1.5, 0.0, 1.0);
        let magma_g = smoothstep(380.0, 1580.0, max(excess_k, temp_k - 900.0));
        let planet_t = smoothstep(0.03, 0.22, mass_me);

        // Continuous angular PSF size & spectral tint (zero jump when crossing mass/kind thresholds!)
        let rock_col = mix(vec3<f32>(1.24, 0.96, 0.68), vec3<f32>(0.82, 1.05, 1.36), ice_w * 0.55);
        let solid_col_g = mix(
            mix(rock_col, vec3<f32>(0.62, 0.96, 1.52), pw.w_ocean),
            vec3<f32>(2.35, 0.98, 0.34),
            pw.w_magma,
        );
        let gg_col_g = mix(vec3<f32>(1.42, 1.16, 0.80), vec3<f32>(2.15, 0.74, 0.34), pw.hot_giant);
        let planet_col = gg_col_g * pw.w_gas_giant
            + vec3<f32>(0.56, 0.92, 1.45) * pw.w_ice_giant
            + vec3<f32>(0.84, 0.98, 1.32) * pw.w_subnep
            + solid_col_g * pw.w_solid;
        let planet_ang = 0.00255 * pw.w_gas_giant
            + 0.00215 * pw.w_ice_giant
            + 0.00195 * pw.w_subnep
            + mix(0.00165, 0.00180, max(pw.w_ocean, pw.w_magma)) * pw.w_solid;
        let planet_gain = 1.25 * pw.w_gas_giant
            + 1.12 * pw.w_ice_giant
            + 1.02 * pw.w_subnep
            + mix(0.95, 1.16, max(pw.w_ocean * 0.6, pw.w_magma)) * pw.w_solid;

        let emb_col = mix(vec3<f32>(1.15, 0.74, 0.36), vec3<f32>(0.58, 0.86, 1.32), ice_w);
        let glint_ang = max(ang_rad, mix(0.00105, planet_ang, planet_t));
        var glint_col = mix(emb_col, planet_col, planet_t);
        let glint_gain = mix(0.42 + 0.58 * magma_g, planet_gain, planet_t);
        glint_col = mix(glint_col, vec3<f32>(2.45, 1.02, 0.32), magma_g * mix(1.0, 0.62, planet_t));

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

    // === CASE 3: FULL 3D ANALYTIC RAYCAST PLANET (CONTINUOUS PHYSICAL OBLATENESS) + PHOTOREALISTIC RINGS ===
    // Smooth equatorial oblateness: rocky (0%) -> Ice Giant (~2.5%) -> Jupiter (~6.2%) / Saturn (~9.2%)
    let saturn_w = smoothstep(0.22, 0.28, h1) * (1.0 - smoothstep(0.42, 0.48, h1)) * (1.0 - smoothstep(350.0, 460.0, temp_k));
    let jup_oblate = mix(0.062, 0.092, saturn_w);
    let oblate_f = 0.025 * pw.w_ice_giant + jup_oblate * pw.w_gas_giant;
    let inv_b_axis = 1.0 / (1.0 - oblate_f);
    let oc_tilt = rotate_x(oc, -tilt);
    let rd_tilt = rotate_x(rd, -tilt);
    let oc_e = vec3<f32>(oc_tilt.x, oc_tilt.y * inv_b_axis, oc_tilt.z);
    let rd_e = vec3<f32>(rd_tilt.x, rd_tilt.y * inv_b_axis, rd_tilt.z);
    let a_e = dot(rd_e, rd_e);
    let b_e = dot(oc_e, rd_e);
    // Measure the miss distance directly. Subtracting squared camera
    // distances loses the silhouette of a distant, small planet.
    let closest_e = oc_e - rd_e * (b_e / a_e);
    let d2_e = dot(closest_e, closest_e);
    let disc_e = a_e * (rad * rad - d2_e);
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
        if (fl * body.visibility[si] > dom_flux) {
            dom_flux = fl * body.visibility[si];
            dom_light_dir = d_s * inverseSqrt(d_s2);
        }
    }
    let p_inv_flux = 1.0 / max(p_tot_flux, 1.0e-6);

    // Particulate rings, circumplanetary accretion disks and impact debris.
    var hit_ring = false;
    var t_ring = 1e9;
    var ring_premul = vec4<f32>(0.0);
    let abs_ring_s = abs(ring_s);
    let ring_fade_in = smoothstep(0.005, 0.14, abs_ring_s);
    let is_debris = ring_s < -0.005;
    if (abs_ring_s > 0.005) {
        // Strictly aligned to planet's true equatorial spin plane (matches shadow & 3D moon orbits!)
        let ring_n = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt));
        let denom = dot(rd, ring_n);
        if (abs(denom) > 1e-4) {
            let tr = -dot(oc, ring_n) / denom;
            if (tr > 0.0) {
                let rp = oc + rd * tr;
                let r_ring = length(rp) / max(rad, 1e-5);
                let cpd_t = body.rings.y;
                let r_outer = body.rings.x;
                if (r_ring > 1.22 && r_ring < r_outer) {
                    hit_ring = true;
                    t_ring = tr;

                    // Multi-star penumbral shadow + forward/back scatter sum across up to 3 stars!
                    let rp_loc = rotate_x(rp, -tilt);
                    let r_ang = atan2(rp_loc.z, rp_loc.x);
                    let tau_boost = 1.0 / max(abs(denom), 0.10);
                    let radial_fraction = (r_ring - 1.22) / (r_outer - 1.22);
                    let ring_detail = smoothstep(0.025, 0.11, ang_rad);
                    let ring_lod = 2.4 + ring_detail * select(2.6, 1.6, scene.camera_forward.w > 0.5);

                    var shadow_avg = 0.0;
                    var ring_lit_rgb = vec3<f32>(0.0);
                    // Project one pixel onto the tilted ring plane. Only the
                    // radial component stretches the spacing of the bands.
                    let radial = rp / length(rp);
                    let footprint = pixel_radius * (tr / cam_dist)
                        * length(radial - ring_n * (dot(rd, radial) / denom));
                    let prof_ring = ring_profile(r_ring, r_outer, seed, footprint, pw.w_ice_giant);
                    for (var si = 0u; si < 3u; si = si + 1u) {
                        let sl = scene.star_col_lum[si].w;
                        if (sl <= 1.0e-5) {
                            break;
                        }
                        let d_s = scene.star_pos_rad[si].xyz - center;
                        let d_s2 = max(dot(d_s, d_s), 0.004);
                        let to_star = normalize(d_s);
                        let w_s = body.visibility[si] * (sl / d_s2) * p_inv_flux;
                        let sun = scene.star_pos_rad[si].w / max(length(d_s), 1e-5);
                        let rp_local = rp / rad;
                        // A vertically extended accretion disk integrates over
                        // many shadow heights. Mature rings are geometrically thin.
                        let shadow_width = length(vec2<f32>(footprint, 0.13 * cpd_t * r_ring));
                        let sh = transmitted(-rp_local, to_star, 1.0, sun, shadow_width)
                            * moon_light(body, rp_local, to_star, sun, footprint);
                        shadow_avg += sh * w_s;
                        let cos_ring = dot(-to_star, -rd);
                        let back_surge = 0.62 + 0.58 * hg_phase(-cos_ring, 0.55);
                        let incidence = abs(dot(ring_n, to_star));
                        let trans = exp(-prof_ring.x * abs_ring_s / max(incidence, 0.08));
                        let lit_side = smoothstep(-0.025, 0.025, -denom * dot(ring_n, to_star));
                        let direct = mix(0.12 + 0.88 * trans, 1.0, lit_side) * sqrt(incidence);
                        let fwd_glow = 0.82 * hg_phase(cos_ring, 0.62) * mix(1.38, 0.55, prof_ring.y);
                        let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.36);
                        ring_lit_rgb += s_tint * (back_surge * (0.12 + direct) + fwd_glow) * (0.03 + 1.04 * sh) * w_s;
                    }

                    if (is_debris) {
                        // Short-lived asymmetric post-impact debris.
                        let cooling = body.rings.w;
                        // Illustrative Keplerian shear. Keep the phase tied to
                        // debris age and average out tightly wound structure.
                        let turns = 56.0 * cooling / (r_ring * sqrt(r_ring));
                        let winding = 1.5 * turns / r_ring;
                        let coherence = ring_filter(3.0 * winding + 7.2, footprint)
                            * (1.0 - smoothstep(0.20, 0.90, cooling));
                        let syn_ang = r_ang + time * 0.42 + turns - r_ring * 2.8;
                        let syn_p = vec3<f32>(
                            cos(syn_ang) * r_ring * 3.6,
                            r_ring * 6.8,
                            sin(syn_ang) * r_ring * 3.6,
                        ) + vec3<f32>(seed * 13.1);
                        let syn_f = fbm3_lod(syn_p, ring_lod);
                        let syn_streams = ridged3_lod(vec3<f32>(cos(syn_ang) * 2.4, r_ring * 11.5, sin(syn_ang) * 2.4) + vec3<f32>(seed * 7.7), ring_lod);
                        let fine_ringlets = 0.72 + 0.28 * ring_filter(64.0, footprint) * sin(r_ring * 64.0 + syn_f * 5.0 + seed * 19.0);
                        let shear = 0.52 + 0.46 * coherence * sin(syn_ang * 3.0 + syn_f * 2.2 + seed * 14.0);
                        let syn_fade = debris_column(r_ring, r_outer);
                        let roche_t = clamp(1.0 - (r_ring - 1.24) / 1.26, 0.0, 1.0);
                        let molten_col = impact_blackbody(0.20 + 0.68 * roche_t * (0.38 + 0.62 * syn_streams));
                        let dust_cool = vec3<f32>(0.50, 0.31, 0.21) * (0.18 + 0.82 * shadow_avg);
                        let syn_col = mix(dust_cool, molten_col, exp(-18.0 * cooling) * roche_t * (0.65 + 0.35 * syn_streams));
                        let syn_raw = syn_fade * mix(0.76, 0.32 + 0.88 * syn_streams, coherence) * fine_ringlets * shear * abs_ring_s * ring_fade_in * 0.78 * tau_boost;
                        let syn_a = clamp(1.0 - exp(-syn_raw * 1.42), 0.0, 0.86);
                        ring_premul = vec4<f32>(syn_col * syn_a, syn_a) * solid_blend;
                    } else {
                        // 1. Cassini-grade icy Saturnian rings (Epoch IV-V): crisp aperiodic C/B/Cassini/A/Encke/Keeler/F
                        // Close-up micro-ringlet & azimuthal icy clump texture adds photorealistic Cassini grain!
                        let micro_ring = 1.0 + ring_detail * ring_filter(380.0, footprint) * (
                            0.14 * sin(r_ring * 380.0 + seed * 41.0)
                            + 0.09 * (noise3(vec3<f32>(cos(r_ang) * 9.0, r_ring * 48.0, sin(r_ang) * 9.0)) - 0.5)
                        );
                        let c_tint = vec3<f32>(0.52, 0.48, 0.44);
                        let a_tint = vec3<f32>(0.76, 0.74, 0.69);
                        let b_tint = vec3<f32>(0.97, 0.88, 0.72);
                        let c_to_a = mix(c_tint, a_tint, smoothstep(1.42, 1.56, r_ring));
                        let base_tint = mix(c_to_a, b_tint, prof_ring.y);
                        let regolith = vec3<f32>(0.38, 0.30, 0.25);
                        let icy_tint = mix(regolith, base_tint, body.rings.z) * mix(1.0, 0.60, pw.w_ice_giant);
                        let icy_tau = prof_ring.x * micro_ring * abs_ring_s * ring_fade_in * tau_boost;
                        let icy_alpha = clamp(1.0 - exp(-icy_tau), 0.0, 0.94);
                        let icy_col = icy_tint * ring_lit_rgb;

                        // A diffuse, two-armed accretion disk. Its illuminated
                        // face has much less radial structure than mature rings.
                        let disk_r = 1.22 + 1.83 * radial_fraction;
                        let cpd_ang = r_ang + time * 0.23 - log(disk_r) * 3.6;
                        let uv = vec3<f32>(cos(cpd_ang), sin(cpd_ang), disk_r);
                        let warp = fbm3_lod(uv * 2.4 + vec3<f32>(seed * 9.3), ring_lod);
                        let flow = ridged3_lod(uv * 4.2 + vec3<f32>(warp * 1.6), ring_lod);
                        let arms = 0.5 + 0.5 * cos(cpd_ang * 2.0 + warp * 2.6 + seed * 9.0);
                        let resolved = 1.0 - smoothstep(0.045, 0.23, footprint);
                        let filaments = mix(0.92, 0.31 + 0.52 * arms + 0.57 * flow, resolved);
                        let dust_color = mix(vec3<f32>(1.04, 0.71, 0.44), vec3<f32>(0.57, 0.52, 0.49), radial_fraction);
                        let cpd_col = dust_color * (ring_lit_rgb * (0.82 + 0.24 * filaments)
                            + vec3<f32>(0.26, 0.15, 0.075) * (1.0 - radial_fraction));
                        let cpd_tau = disk_taper(disk_r) * filaments * abs_ring_s * ring_fade_in * 0.64;
                        let cpd_alpha = 1.0 - exp(-cpd_tau * tau_boost);

                        let rgb = mix(icy_col * icy_alpha, cpd_col * cpd_alpha, cpd_t);
                        ring_premul = vec4<f32>(rgb, mix(icy_alpha, cpd_alpha, cpd_t)) * solid_blend;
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

    // Main 3D shaded oblate planet (continuous C1 physical blending + photorealistic fractional-octave LOD!)
    if (hit_sphere) {
        let is_compact = scene.camera_forward.w > 0.5;
        let detail_lod = clamp(
            2.2 + smoothstep(0.008, 0.13, ang_rad) * select(4.5, 3.3, is_compact),
            2.0,
            6.7,
        );
        let detail_mid = max(detail_lod - 1.0, 2.0);
        let closeup_t = smoothstep(0.032, 0.12, ang_rad);

        let hit_rel = oc + rd * t_sphere;
        let hp_tilt = rotate_x(hit_rel, -tilt);
        let n_geom = normalize(rotate_x(vec3<f32>(hp_tilt.x, hp_tilt.y * inv_b_axis * inv_b_axis, hp_tilt.z), tilt));
        let light_dir = dom_light_dir;
        let view_dir = -rd;
        let ndotv = clamp(dot(n_geom, view_dir), 0.0, 1.0);
        let fresnel = pow(1.0 - ndotv, 3.0);

        let n_local = rotate_y(rotate_x(n_geom, -tilt), -spin);
        let l_local = rotate_y(rotate_x(light_dir, -tilt), -spin);
        let l_tan_local = l_local - n_local * dot(l_local, n_local);
        let seed_off = vec3<f32>(seed * 31.7, seed * 17.3, seed * 53.1);
        let lat = n_local.y;
        // Latitude-dependent drift is bounded, so narrow jets and their
        // shadows stay coherent at late times. The orbital clock stops on pause.
        let wind = (0.016 + h2 * 0.014) * time
            + 0.065 * sin(lat * (8.0 + h3 * 5.0) + seed * 6.0) * sin(time * 0.25);
        let weather = rotate_y(n_local, wind);
        let weather_light = rotate_y(l_tan_local, wind);
        let lon = atan2(weather.z, weather.x);

        // Weighted C1 material accumulators (sum of weights == 1.0 across all planetary regimes!)
        var albedo = vec3<f32>(0.0);
        var emissive = vec3<f32>(0.0);
        var n_acc = vec3<f32>(0.0);
        var spec_strength = 0.0;
        var ocean_glint_mask = 0.0;
        var surf_roughness = 0.0;
        var minnaert_k = 0.0;
        var rayleigh_veil = 0.0;
        var atmo_col_acc = vec3<f32>(0.0);
        var atmo_strength = 0.0;
        var has_sunset = 0.0;
        var cloud_sunset_mask = 0.0;

        // === LAYER 1: GAS GIANT (Juno / Cassini turbulent belts, curled K-H eddies, cloud-top bump & Hot Jupiters) ===
        if (pw.w_gas_giant > 0.004) {
            let w_g = pw.w_gas_giant;
            let calm_w = saturn_w;
            let band_freq = 16.5 + h2 * 13.5;
            let warp_amp = mix(0.095, 0.24, mix(h3, h3 * 0.38, calm_w));

            // 2-stage domain-warped zonal jets + crisp Kelvin-Helmholtz vorticity filaments (Juno / Cassini detail!)
            let warp = fbm3_lod(vec3<f32>(weather.x * 3.8, lat * 6.8, weather.z * 3.8) + seed_off, detail_lod);
            let shear_lat = lat + (warp - 0.5) * warp_amp
                + 0.032 * sin(7.0 * lat + h1 * 6.28) + 0.018 * lat * lat;
            let eddy_p = vec3<f32>(
                weather.x * 7.8 + (warp - 0.5) * 2.4,
                shear_lat * 17.5,
                weather.z * 7.8 - (warp - 0.5) * 1.9,
            ) + seed_off;
            let eddy = fbm3_lod(eddy_p, detail_lod);
            let curl_fil = ridged3_lod(
                vec3<f32>(weather.x * 11.5 + eddy * 2.1, shear_lat * 27.0 + (eddy - 0.5) * 2.8, weather.z * 11.5) - seed_off * 0.5,
                detail_mid,
            );
            var micro_fil = 0.5;
            if (closeup_t > 0.01) {
                micro_fil = fbm3_lod(
                    vec3<f32>(weather.x * 20.0 + eddy * 3.0, (shear_lat + (eddy - 0.5) * 0.075) * 44.0, weather.z * 20.0) - seed_off * 0.7,
                    detail_mid,
                );
            }
            let festoon_env = exp(-square((abs(lat) - 0.16) / 0.14)) * (1.0 - calm_w);
            let festoon_wave = sin(lon * (11.0 + floor(h3 * 6.0)) + warp * 5.2 + lat * 15.0);
            let jet_lat = shear_lat + (eddy - 0.5) * mix(0.042, 0.016, calm_w) + festoon_wave * 0.024 * festoon_env;

            // Asymmetric multi-harmonic zonal profile: crisp narrow dark belts separating sculpted bright zones!
            let b_raw = sin(jet_lat * band_freq + seed * 11.0) * 0.5 + 0.5;
            let band_primary = smoothstep(0.14, 0.86, b_raw);
            let b_sub = sin(jet_lat * (band_freq * 2.45) + eddy * 3.8 + (micro_fil - 0.5) * 2.0 + seed * 5.0) * 0.5 + 0.5;
            let band_fine = smoothstep(0.18, 0.82, b_sub);
            let belt_edge = exp(-square((b_raw - 0.5) / 0.14));
            let wispy = pow(clamp(curl_fil * 0.54 + eddy * 0.28 + micro_fil * 0.18, 0.0, 1.0), 1.85);

            var zone_hi = vec3<f32>(0.96, 0.89, 0.76);
            var belt_mid = vec3<f32>(0.68, 0.35, 0.18);
            var belt_deep = vec3<f32>(0.36, 0.17, 0.10);
            var pole_col = vec3<f32>(0.24, 0.34, 0.50);
            var oval_col = vec3<f32>(0.84, 0.26, 0.12);
            var gg_atmo = vec3<f32>(0.94, 0.76, 0.52);
            var show_oval = 0.0;

            if (h1 < 0.24) {
                // Classic Juno Jupiter: ivory ammonia zones, rust-ochre belts, deep umber barges & blue-grey polar cyclones
                zone_hi = vec3<f32>(0.96, 0.90, 0.78);
                belt_mid = vec3<f32>(0.68, 0.33, 0.16);
                belt_deep = vec3<f32>(0.34, 0.15, 0.09);
                pole_col = vec3<f32>(0.22, 0.33, 0.50);
                oval_col = vec3<f32>(0.84, 0.25, 0.11);
                gg_atmo = vec3<f32>(0.94, 0.76, 0.52);
                show_oval = 1.0;
            } else if (h1 < 0.46) {
                // Cassini Saturn: silky honey-cream zones, golden-ochre/butterscotch belts & cool slate-teal polar hexagon
                zone_hi = vec3<f32>(0.97, 0.91, 0.75);
                belt_mid = vec3<f32>(0.76, 0.60, 0.38);
                belt_deep = vec3<f32>(0.50, 0.38, 0.24);
                pole_col = vec3<f32>(0.28, 0.41, 0.45);
                gg_atmo = vec3<f32>(0.96, 0.86, 0.62);
            } else if (h1 < 0.68) {
                // Sudarsky Class II cool water-cloud giant: crisp alabaster zones, rich cobalt-slate & toasted-caramel belts!
                zone_hi = vec3<f32>(0.95, 0.94, 0.92);
                belt_mid = vec3<f32>(0.36, 0.48, 0.66);
                belt_deep = vec3<f32>(0.18, 0.27, 0.43);
                pole_col = vec3<f32>(0.15, 0.22, 0.38);
                oval_col = vec3<f32>(0.84, 0.56, 0.34);
                gg_atmo = vec3<f32>(0.68, 0.80, 0.96);
                show_oval = select(0.0, 0.90, h3 > 0.34);
            } else if (h1 < 0.85) {
                // Massive turbulent mahogany-ochre super-Jupiter with crisp ivory cloud vortices
                zone_hi = vec3<f32>(0.88, 0.74, 0.56);
                belt_mid = vec3<f32>(0.42, 0.22, 0.14);
                belt_deep = vec3<f32>(0.19, 0.10, 0.08);
                pole_col = vec3<f32>(0.19, 0.18, 0.25);
                oval_col = vec3<f32>(0.95, 0.87, 0.73);
                gg_atmo = vec3<f32>(0.88, 0.62, 0.40);
                show_oval = 0.92;
            } else {
                // Warm terracotta-sienna & cream cloud decks
                zone_hi = vec3<f32>(0.96, 0.86, 0.77);
                belt_mid = vec3<f32>(0.72, 0.38, 0.28);
                belt_deep = vec3<f32>(0.39, 0.18, 0.17);
                pole_col = vec3<f32>(0.26, 0.25, 0.40);
                oval_col = vec3<f32>(0.90, 0.46, 0.26);
                gg_atmo = vec3<f32>(0.96, 0.68, 0.56);
                show_oval = select(0.0, 0.88, h2 > 0.32);
            }

            // Warm giants lose the high, bright, cold cloud deck gradually.
            let warm_haze = smoothstep(280.0, 720.0, eq_temp_k);
            zone_hi = mix(zone_hi, vec3<f32>(0.72, 0.56, 0.42), 0.44 * warm_haze);
            pole_col = mix(pole_col, belt_mid, 0.50 * warm_haze);
            let j_zone = mix(zone_hi, belt_mid, band_primary);
            let j_belt = mix(belt_deep, belt_mid * 1.15, band_fine * 0.55 + eddy * 0.45);
            var gg_alb = mix(j_zone, j_belt, mix(0.56, 0.36, calm_w) * (0.45 + 0.55 * band_primary));
            // Crisp dark chevron wakes & curling Kelvin-Helmholtz eddies right along belt-zone shear interfaces!
            let kh_dark = belt_edge * smoothstep(0.42, 0.84, curl_fil) * mix(0.46, 0.20, calm_w);
            gg_alb = mix(gg_alb, belt_deep * 0.78, kh_dark);
            // Juno blue-grey equatorial hot-spot festoon plumes along belt boundaries
            let festoon_plume = smoothstep(0.52, 0.90, festoon_wave) * festoon_env * smoothstep(0.32, 0.68, band_primary);
            gg_alb = mix(gg_alb, pole_col * 0.74, festoon_plume * 0.42);
            // High-altitude bright sculpted ammonia cirrus filaments + fine close-up turbulent streaks
            let bright_fil = wispy * mix(0.38, 0.16, calm_w) * (0.55 + 0.45 * (1.0 - band_primary));
            gg_alb = mix(gg_alb, zone_hi * 1.07, clamp(bright_fil, 0.0, 0.52));
            if (closeup_t > 0.01) {
                gg_alb *= (1.0 + (micro_fil - 0.5) * 0.24 * closeup_t);
            }

            // Close-up 3D cloud-top relief micro-shadowing & delicate tangent normal relief near the terminator!
            var n_gg = n_geom;
            if (closeup_t > 0.01) {
                let n_sh = normalize(weather + weather_light * 0.014);
                let w_sh = fbm3_lod(vec3<f32>(n_sh.x * 3.8, n_sh.y * 6.8, n_sh.z * 3.8) + seed_off, min(detail_mid, 4.0));
                let s_sh = n_sh.y + (w_sh - 0.5) * warp_amp
                    + 0.032 * sin(7.0 * n_sh.y + h1 * 6.28) + 0.018 * n_sh.y * n_sh.y;
                let b_sh = smoothstep(0.14, 0.86, sin(s_sh * band_freq + seed * 11.0) * 0.5 + 0.5);
                let c_sh = ridged3_lod(vec3<f32>(n_sh.x * 11.5 + eddy * 2.1, s_sh * 27.0, n_sh.z * 11.5) - seed_off * 0.5, min(detail_mid, 3.6));
                let cloud_h = (1.0 - band_primary) * 0.55 + curl_fil * 0.45;
                let cloud_h_sh = (1.0 - b_sh) * 0.55 + c_sh * 0.45;
                let rel_diff = cloud_h_sh - cloud_h;
                let rel_sh = clamp(rel_diff * 2.6, 0.0, 0.38) * closeup_t * (1.0 - calm_w * 0.48);
                let rel_hi = clamp(-rel_diff * 1.8, 0.0, 0.22) * closeup_t;
                gg_alb = gg_alb * (1.0 - rel_sh * 0.58 + rel_hi * 0.36);
                let n_loc_cloud = normalize(n_local - l_tan_local * clamp(rel_diff * 0.28 * closeup_t * (1.0 - calm_w * 0.45), -0.14, 0.14));
                n_gg = normalize(rotate_x(rotate_y(n_loc_cloud, spin), tilt));
            }

            if (show_oval > 0.1) {
                // Primary Great Red Spot / anticyclonic vortex with braided collar & swirling spiral core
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
                    let ov_ang = atan2(ry, rx) + time * 0.22 + (1.0 - clamp(ov_r, 0.0, 1.0)) * 5.6;
                    let swirl_v = 0.5 + 0.5 * sin(ov_ang * 2.0 + ov_r * 9.0 + eddy * 3.2 + micro_fil * 2.2);
                    let ov_core = exp(-ov_r2 * 1.85);
                    let ov_eye = exp(-ov_r2 * 6.5);
                    let ov_collar = exp(-square(ov_r - 1.04) * 15.0);
                    let spot_shade = mix(oval_col * 0.66, mix(oval_col * 1.18, zone_hi, 0.22), swirl_v);
                    gg_alb = mix(gg_alb, zone_hi * 1.04, ov_collar * 0.62 * show_oval);
                    gg_alb = mix(gg_alb, mix(spot_shade, oval_col * 0.80, ov_eye * 0.6), ov_core * 0.92 * show_oval);
                }
                // Secondary white "String of Pearls" anticyclonic oval in opposite temperate belt
                let p_lat = -oval_lat * 0.82;
                var p_dlon = lon - (oval_lon + 1.45);
                if (p_dlon > 3.1415926) { p_dlon -= 6.2831853; }
                if (p_dlon < -3.1415926) { p_dlon += 6.2831853; }
                let pr2 = square(p_dlon / 0.11) + square((lat - p_lat) / 0.048);
                if (pr2 < 2.2) {
                    let p_ring = exp(-square(sqrt(pr2) - 0.95) * 12.0);
                    gg_alb = mix(gg_alb, belt_deep * 0.78, p_ring * 0.46 * show_oval);
                    gg_alb = mix(gg_alb, zone_hi * 1.06, exp(-pr2 * 2.1) * 0.82 * show_oval);
                }
            }

            // Saturnian hexagonal polar wave on calm Saturn-class giants vs turbulent Juno polar cyclones!
            let hex_wave = calm_w * 0.028 * cos(lon * 6.0 + seed * 9.0);
            let pole_hood = smoothstep(0.73, 0.94, abs(lat) + hex_wave + (eddy - 0.5) * mix(0.08, 0.025, calm_w));
            gg_alb = mix(gg_alb, pole_col, pole_hood * 0.64);

            var gg_emit = vec3<f32>(0.0);
            // Visible emission favours the hottest, most transparent
            // bands. Cold deep-interior heat is predominantly infrared.
            let kh_glow = smoothstep(680.0, 1800.0, temp_k) * smoothstep(0.0, 470.0, excess_k);
            if (pw.hot_giant > 0.005) {
                let hot_t = pw.hot_giant;
                let dark_alkali = mix(
                    mix(vec3<f32>(0.016, 0.012, 0.032), vec3<f32>(0.034, 0.018, 0.040), h1),
                    vec3<f32>(0.056, 0.032, 0.066),
                    band_fine,
                );
                gg_alb = mix(gg_alb, dark_alkali, hot_t * 0.96);
                let east_dir = normalize(rotate_y(light_dir, 0.42));
                let hotspot_bias = 0.24 + 0.76 * smoothstep(-0.22, 0.92, dot(n_geom, east_dir));
                let rift_field = ridged3_lod(vec3<f32>(weather.x * 5.2, lat * 12.0, weather.z * 5.2) + seed_off * 1.4, detail_mid);
                let cloud_rifts = pow(clamp(rift_field * (0.55 + 0.55 * (1.0 - band_primary)), 0.0, 1.0), 2.8);
                let thermal_col = mix(vec3<f32>(1.15, 0.14, 0.01), vec3<f32>(2.40, 0.66, 0.07), cloud_rifts);
                gg_emit += thermal_col * (0.04 + 1.50 * cloud_rifts) * hotspot_bias * max(hot_t, kh_glow * 0.65);
                gg_atmo = mix(gg_atmo, vec3<f32>(0.84, 0.34, 0.92), hot_t * 0.68);
            }
            if (kh_glow > 0.005) {
                let rift_kh = pow(clamp(1.0 - band_primary, 0.0, 1.0), 1.8);
                gg_emit += vec3<f32>(1.15, 0.42, 0.12) * kh_glow * (1.0 - pw.hot_giant) * (0.10 + 0.55 * rift_kh);
            }

            albedo += gg_alb * w_g;
            emissive += gg_emit * w_g;
            n_acc += n_gg * w_g;
            minnaert_k += mix(0.86, 0.78, calm_w) * w_g;
            rayleigh_veil += 0.12 * w_g;
            atmo_col_acc += gg_atmo * (0.24 * w_g);
            atmo_strength += 0.24 * w_g;
            has_sunset += 0.22 * w_g;
            spec_strength += 0.04 * w_g;
            surf_roughness += 0.24 * w_g;
        }

        // === LAYER 2: ICE GIANT (Voyager 2 / JWST Neptune & Uranus with razor-fine sheared methane cirrus!) ===
        if (pw.w_ice_giant > 0.004) {
            let w_i = pw.w_ice_giant;
            let turb = fbm3_lod(weather * (3.8 + h2 * 1.8) + seed_off, detail_lod);
            let fine_z = fbm3_lod(
                vec3<f32>(weather.x * 11.5 + (turb - 0.5) * 2.0, lat * 26.0, weather.z * 11.5) - seed_off * 0.6,
                detail_mid,
            );
            let jet_lat_i = lat + (turb - 0.5) * 0.13 + (fine_z - 0.5) * 0.025;
            let bands = smoothstep(0.18, 0.82, sin(jet_lat_i * (10.5 + h2 * 8.0) + seed * 6.0) * 0.5 + 0.5);
            let fine_bands = sin(jet_lat_i * 34.0 + fine_z * 2.4 + seed * 3.0) * 0.5 + 0.5;

            // Strongly sheared zonal Voyager-2 cirrus wisps (never blobby!) + crisp dark shadowed underside
            let cirrus_p = vec3<f32>(
                weather.x * 4.8 + (turb - 0.5) * 2.2,
                jet_lat_i * 36.0,
                weather.z * 4.8 - (turb - 0.5) * 1.8,
            ) + seed_off * 1.7;
            let cirrus_env = fbm3_lod(vec3<f32>(weather.x * 3.2, lat * 12.0, weather.z * 3.2) + seed_off * 2.1, detail_mid);
            let cirrus_fil = ridged3_lod(cirrus_p, detail_lod);
            let cirrus_sh_fil = ridged3_lod(
                cirrus_p + vec3<f32>(weather_light.x * 0.09, weather_light.y * 0.48, weather_light.z * 0.09),
                min(detail_mid, 3.8),
            );
            let cirrus_wisp = smoothstep(0.56, 0.86, cirrus_fil) * smoothstep(0.46, 0.72, cirrus_env);
            let cirrus_shadow = smoothstep(0.58, 0.86, cirrus_sh_fil) * smoothstep(0.46, 0.72, cirrus_env);

            var ig_alb: vec3<f32>;
            var ig_atmo: vec3<f32>;
            if (h1 < 0.36) {
                ig_alb = mix(vec3<f32>(0.045, 0.17, 0.62), vec3<f32>(0.20, 0.52, 0.94), 0.16 + 0.58 * bands + 0.18 * fine_bands);
                ig_alb *= (1.0 - cirrus_shadow * 0.42);
                ig_alb = mix(ig_alb, vec3<f32>(0.94, 0.98, 1.0), cirrus_wisp * 0.82);
                let s_lat = lat + mix(0.14, 0.32, h3);
                let s_lon = lon - 0.6;
                let spot_r2 = square(s_lat / 0.105) + square(s_lon / 0.25);
                ig_alb = mix(ig_alb, vec3<f32>(0.020, 0.065, 0.32), exp(-spot_r2 * 2.5) * 0.74);
                let comp_r2 = square((s_lat + 0.082) / 0.036) + square((s_lon - 0.04) / 0.16);
                ig_alb = mix(ig_alb, vec3<f32>(0.95, 0.98, 1.0), exp(-comp_r2 * 2.8) * 0.78);
                ig_atmo = vec3<f32>(0.34, 0.76, 1.0);
            } else if (h1 < 0.70) {
                ig_alb = mix(vec3<f32>(0.28, 0.70, 0.79), vec3<f32>(0.68, 0.92, 0.95), 0.24 + 0.50 * bands + 0.18 * fine_bands);
                ig_alb *= (1.0 - cirrus_shadow * 0.22);
                ig_alb = mix(ig_alb, vec3<f32>(0.92, 0.98, 1.0), cirrus_wisp * 0.36);
                let hood = smoothstep(0.54, 0.92, abs(lat) + (fine_z - 0.5) * 0.04);
                ig_alb = mix(ig_alb, vec3<f32>(0.86, 0.96, 0.98), hood * 0.52);
                ig_atmo = vec3<f32>(0.48, 0.90, 0.98);
            } else {
                ig_alb = mix(vec3<f32>(0.055, 0.34, 0.46), vec3<f32>(0.28, 0.74, 0.72), 0.18 + 0.56 * bands + 0.18 * fine_bands);
                ig_alb *= (1.0 - cirrus_shadow * 0.38);
                ig_alb = mix(ig_alb, vec3<f32>(0.92, 0.98, 0.97), cirrus_wisp * 0.74);
                let s_lat = lat - mix(0.15, 0.30, h2);
                let s_lon = lon + 0.85;
                let spot_r2 = square(s_lat / 0.095) + square(s_lon / 0.22);
                ig_alb = mix(ig_alb, vec3<f32>(0.025, 0.17, 0.28), exp(-spot_r2 * 2.6) * 0.65);
                let polar_collar = smoothstep(0.68, 0.93, abs(lat) + (fine_z - 0.5) * 0.04);
                ig_alb = mix(ig_alb, vec3<f32>(0.58, 0.86, 0.88), polar_collar * 0.36);
                ig_atmo = vec3<f32>(0.34, 0.84, 0.84);
            }

            // Smooth thermal evolution for hot irradiated or giant-impact-heated Ice Giants!
            var ig_emit = vec3<f32>(0.0);
            let hot_ig = max(pw.hot_giant, smoothstep(780.0, 1550.0, temp_k));
            let kh_ig = smoothstep(420.0, 1650.0, excess_k);
            if (hot_ig > 0.005 || kh_ig > 0.005) {
                let th_mix = clamp(max(hot_ig, kh_ig * 0.92), 0.0, 1.0);
                let smoky_ig = mix(vec3<f32>(0.06, 0.04, 0.05), vec3<f32>(0.22, 0.14, 0.11), bands * 0.6 + fine_bands * 0.4);
                ig_alb = mix(ig_alb, smoky_ig, th_mix * 0.88);
                let rifts_ig = pow(clamp(cirrus_fil * (0.55 + 0.45 * (1.0 - bands)), 0.0, 1.0), 2.6);
                let heat_col = impact_blackbody(clamp(0.24 + 0.56 * th_mix * (0.45 + 0.55 * rifts_ig), 0.0, 0.88));
                ig_emit = heat_col * th_mix * (0.08 + 1.35 * rifts_ig);
                ig_atmo = mix(ig_atmo, vec3<f32>(1.20, 0.48, 0.18), th_mix * 0.78);
            }

            albedo += ig_alb * w_i;
            emissive += ig_emit * w_i;
            n_acc += n_geom * w_i;
            minnaert_k += 0.78 * w_i;
            rayleigh_veil += 0.20 * w_i;
            atmo_col_acc += ig_atmo * (0.46 * w_i);
            atmo_strength += 0.46 * w_i;
            spec_strength += 0.10 * w_i;
            has_sunset += 0.42 * w_i;
            surf_roughness += 0.24 * w_i;
        }

        // === LAYER 3: SUB-NEPTUNE / HYCEAN ENVELOPE (Crisp banded decks, sheared cirrus & thermal rifts!) ===
        if (pw.w_subnep > 0.004) {
            let w_s = pw.w_subnep;
            let haze = fbm3_lod(weather * 4.4 + seed_off, detail_lod);
            let jet_lat_s = lat + (haze - 0.5) * 0.18;
            let swirl_sn = fbm3_lod(
                vec3<f32>(weather.x * 10.2 + (haze - 0.5) * 2.4, jet_lat_s * 22.0, weather.z * 10.2) - seed_off * 0.8,
                detail_lod,
            );
            let sn_bands = smoothstep(0.16, 0.84, sin(jet_lat_s * (11.0 + h2 * 7.5) + (swirl_sn - 0.5) * 1.4 + seed * 5.0) * 0.5 + 0.5);
            let sn_cirrus_p = vec3<f32>(weather.x * 5.8 + (swirl_sn - 0.5) * 1.8, jet_lat_s * 28.0, weather.z * 5.8) + seed_off * 1.4;
            let sn_cirrus_fil = ridged3_lod(sn_cirrus_p, detail_lod);
            let sn_sh_fil = ridged3_lod(
                sn_cirrus_p + vec3<f32>(weather_light.x * 0.09, weather_light.y * 0.36, weather_light.z * 0.09),
                min(detail_mid, 3.6),
            );
            let sn_env = fbm3_lod(vec3<f32>(weather.x * 3.6, lat * 10.0, weather.z * 3.6) - seed_off * 1.1, detail_mid);
            let mist = smoothstep(0.54, 0.84, sn_cirrus_fil) * smoothstep(0.42, 0.72, sn_env);
            let sn_c_sh = smoothstep(0.56, 0.84, sn_sh_fil) * smoothstep(0.42, 0.72, sn_env) * 0.38 * (0.5 + 0.5 * closeup_t);

            var sn_alb: vec3<f32>;
            var sn_atmo: vec3<f32>;
            if (h1 < 0.35) {
                sn_alb = mix(vec3<f32>(0.09, 0.21, 0.50), vec3<f32>(0.44, 0.70, 0.94), sn_bands * 0.58 + swirl_sn * 0.42);
                sn_atmo = vec3<f32>(0.44, 0.76, 1.0);
            } else if (h1 < 0.68) {
                sn_alb = mix(vec3<f32>(0.065, 0.31, 0.40), vec3<f32>(0.38, 0.76, 0.76), sn_bands * 0.56 + swirl_sn * 0.44);
                sn_atmo = vec3<f32>(0.38, 0.86, 0.84);
            } else {
                sn_alb = mix(vec3<f32>(0.17, 0.17, 0.41), vec3<f32>(0.56, 0.52, 0.80), sn_bands * 0.58 + swirl_sn * 0.42);
                sn_atmo = vec3<f32>(0.64, 0.62, 0.98);
            }
            sn_alb *= (1.0 - sn_c_sh);
            sn_alb = mix(sn_alb, vec3<f32>(0.90, 0.96, 1.0), mist * 0.64);
            let sn_pole = smoothstep(0.72, 0.94, abs(lat) + (haze - 0.5) * 0.08);
            sn_alb = mix(sn_alb, sn_alb * 0.72 + vec3<f32>(0.08, 0.12, 0.16), sn_pole * 0.48);

            // Smooth physical thermal evolution for Hot Sub-Neptunes & post-impact silicate-vapor envelopes!
            // Prevents a 2600 K impact-heated Sub-Neptune from staying cool teal-cyan while boiling!
            var sn_emit = vec3<f32>(0.0);
            let hot_sn = smoothstep(740.0, 1520.0, temp_k);
            let kh_sn = smoothstep(420.0, 1650.0, excess_k);
            let th_sn = clamp(max(hot_sn, kh_sn), 0.0, 1.0);
            if (th_sn > 0.005) {
                let dark_silicate = mix(vec3<f32>(0.055, 0.036, 0.038), vec3<f32>(0.24, 0.14, 0.095), sn_bands * 0.55 + swirl_sn * 0.45);
                sn_alb = mix(sn_alb, dark_silicate, th_sn * 0.94);
                // A hot optically thick envelope shows diffuse thermal
                // bands instead of a directly resolved magma surface.
                let rift_sn = mix(pow(clamp(sn_cirrus_fil * (0.48 + 0.52 * (1.0 - sn_bands)), 0.0, 1.0), 2.5),
                    0.08 + 0.16 * swirl_sn + 0.10 * sn_bands, body.medium.w);
                let magma_sn = impact_blackbody(clamp(0.22 + 0.62 * th_sn * (0.42 + 0.58 * rift_sn), 0.0, 0.90));
                sn_emit = magma_sn * th_sn * (0.12 + 1.65 * rift_sn);
                sn_atmo = mix(sn_atmo, vec3<f32>(1.38, 0.50, 0.14), th_sn * 0.88);
            }

            albedo += sn_alb * w_s;
            emissive += sn_emit * w_s;
            n_acc += n_geom * w_s;
            minnaert_k += 0.74 * w_s;
            rayleigh_veil += 0.24 * w_s;
            atmo_col_acc += sn_atmo * (0.54 * w_s);
            atmo_strength += 0.54 * w_s;
            spec_strength += 0.09 * w_s;
            has_sunset += 0.68 * w_s;
            cloud_sunset_mask += mist * 0.45 * w_s;
            surf_roughness += 0.26 * w_s;
        }

        // === LAYER 4: EXPOSED SOLID / OCEAN / MAGMA CORE (100% Continuous C1 Physical Sub-Blends!) ===
        if (pw.w_solid > 0.004) {
            let w_core = pw.w_solid;
            let w_oc = pw.w_ocean;
            let w_mg = pw.w_magma;
            let w_vn = pw.w_venus;
            let w_rock = max(1.0 - w_oc - w_mg - w_vn, 0.0);

            var core_alb = vec3<f32>(0.0);
            var core_emit = vec3<f32>(0.0);
            var core_n = vec3<f32>(0.0);
            var core_spec = 0.0;
            var core_ocean_glint = 0.0;
            var core_rough = 0.0;
            var core_minnaert = 0.0;
            var core_rayleigh = 0.0;
            var core_atmo_col = vec3<f32>(0.0);
            var core_atmo_s = 0.0;
            var core_sunset = 0.0;
            var core_cloud_sun = 0.0;

            // --- 4A: OCEAN WORLD (Apollo / DSCOVR EPIC Blue Marble with 6.7-oct continents & parallax clouds!) ---
            if (w_oc > 0.004) {
                let cont_freq = 2.7 + h3 * 2.0;
                let warp_c = fbm3_lod(n_local * 3.4 - seed_off * 0.7, detail_mid);
                let cont = fbm3_lod((n_local + vec3<f32>(warp_c - 0.5) * 0.34) * cont_freq + seed_off, detail_lod);
                let relief = fbm3_lod(n_local * 11.5 - seed_off * 1.1, detail_lod);
                let ridge_mtn = ridged3_lod(n_local * 7.8 + seed_off * 0.6, detail_mid);

                // Two-layer Coriolis-sheared swirling weather fronts + gossamer cirrus + exact parallax cloud shadows!
                let n_cloud_base = rotate_y(n_local, time * 0.042);
                let coriolis_shear = n_cloud_base.y * n_cloud_base.y * 1.35 * sign(n_cloud_base.y);
                let n_coriolis = rotate_y(n_cloud_base, coriolis_shear);
                let cloud_warp = fbm3_lod(n_coriolis * 3.2 + vec3<f32>(time * 0.018, 0.0, 0.0), detail_mid);
                let l_cloud = rotate_y(l_local, time * 0.042 + coriolis_shear);
                let l_tan = l_cloud - n_coriolis * dot(l_cloud, n_coriolis);
                let cloud_p = n_coriolis * (4.1 + h2 * 1.5) + vec3<f32>(cloud_warp * 1.15, -cloud_warp * 0.45, cloud_warp * 0.85) + seed_off * 1.3;
                let itcz = exp(-square(lat / 0.16)) * 0.10;
                let clouds = fbm3_lod(cloud_p, detail_lod) + itcz;
                let parallax = clamp(12.0 * body.medium.x / max(dot(l_local, n_local), 0.17), 0.012, 0.12);
                let cloud_sh = fbm3_lod(cloud_p + l_tan * parallax, min(detail_mid, 4.2)) + itcz;
                let cirrus_o = fbm3_lod(cloud_p * 2.25 + vec3<f32>(3.7, -1.9, 5.1), detail_mid);

                // Smooth sea-level emergence as w_ocean ramps 0 -> 1 (basins fill gently with water!)
                let sea_bias = mix(-0.06, 0.08, h1);
                let sea_level = clamp(0.49 + sea_bias + water_f * 0.62 - (1.0 - w_oc) * 0.14, 0.26, 0.83);
                let shore = clamp(1.45 * pixel_radius, 0.012, 0.08);
                let is_ocean = 1.0 - smoothstep(sea_level - shore, sea_level + shore, cont);
                let shallow_shelf = smoothstep(sea_level - 0.085, sea_level - 0.006, cont) * is_ocean;
                let deep_water = mix(vec3<f32>(0.010, 0.082, 0.31), vec3<f32>(0.010, 0.145, 0.36), h2);
                let shallow_water = mix(vec3<f32>(0.04, 0.42, 0.66), vec3<f32>(0.07, 0.56, 0.62), h1);
                let ocean_col = mix(deep_water, shallow_water, shallow_shelf);

                // Mineral palettes avoid inferring vegetation or life.
                let lowland = mix(vec3<f32>(0.15, 0.14, 0.14), vec3<f32>(0.49, 0.32, 0.21), relief);
                let sediment = mix(vec3<f32>(0.46, 0.39, 0.33), vec3<f32>(0.74, 0.54, 0.31), h2);
                var land_col = mix(sediment, lowland, smoothstep(sea_level, sea_level + 0.12, cont));
                let mtn_elev = smoothstep(sea_level + 0.10, sea_level + 0.32, cont + ridge_mtn * 0.24);
                land_col = mix(land_col, vec3<f32>(0.34, 0.32, 0.30), mtn_elev * 0.52);
                let snow_peaks = smoothstep(0.58, 0.84, mtn_elev + abs(lat) * 0.24);
                land_col = mix(land_col, vec3<f32>(0.92, 0.95, 0.98), snow_peaks * 0.82);
                var oc_alb = mix(land_col, ocean_col, is_ocean);

                // Smooth Snowball-Earth polar sea-ice advance as eq_temp_k cools 276 K -> 205 K!
                let cold_t = smoothstep(205.0, 276.0, eq_temp_k);
                let cap_lat = mix(0.28, 0.76, cold_t);
                let ice_cap = smoothstep(cap_lat, cap_lat + 0.12, abs(lat) + (cont - 0.5) * 0.14);
                oc_alb = mix(oc_alb, vec3<f32>(0.93, 0.96, 1.0), ice_cap);

                var n_oc = n_geom;
                let bump_lod_o = smoothstep(0.010, 0.028, ang_rad) * (1.0 - is_ocean);
                if (bump_lod_o > 0.01) {
                    n_oc = apply_rock_bump(
                        n_local,
                        9.2,
                        seed_off,
                        0.022 * bump_lod_o,
                        0.0,
                        0.0,
                        0.018 * bump_lod_o,
                        0.0,
                        detail_lod,
                        spin,
                        tilt,
                    );
                }

                // Exact parallax cloud shadow + cumulus/cirrus cloud deck + subtle cloud-top self-shading
                let sh_mask = smoothstep(0.53, 0.76, cloud_sh) * 0.42 * w_oc;
                oc_alb *= (1.0 - sh_mask);
                let cloud_cov = mix(0.56, 0.82, h3) * w_oc;
                let cumulus = smoothstep(0.50, 0.74, clouds) * cloud_cov;
                let cirrus_mask = smoothstep(0.56, 0.80, cirrus_o) * (1.0 - cumulus) * 0.30 * cloud_cov;
                let cloud_mask = clamp(cumulus + cirrus_mask, 0.0, 0.95);
                let cloud_top_shade = 1.0 - clamp((cloud_sh - clouds) * 1.4, 0.0, 0.22) * closeup_t;
                oc_alb = mix(oc_alb, vec3<f32>(0.96, 0.98, 1.0) * cloud_top_shade, cloud_mask);
                // Smooth clouds flatten normal slightly over thick cumulus decks
                n_oc = normalize(mix(n_oc, n_geom, cumulus * 0.82));

                let oc_atmo = mix(vec3<f32>(0.24, 0.62, 1.0), vec3<f32>(0.32, 0.78, 0.96), h1 * 0.5);
                core_alb += oc_alb * w_oc;
                core_n += n_oc * w_oc;
                core_cloud_sun += cloud_mask * w_oc;
                core_ocean_glint += is_ocean * (1.0 - cloud_mask) * (1.0 - ice_cap) * w_oc;
                core_spec += mix(0.03, 0.14, ice_cap) * w_oc;
                core_rough += mix(0.36, 0.08, is_ocean) * w_oc;
                core_rayleigh += 0.42 * w_oc;
                core_atmo_col += oc_atmo * (0.92 * w_oc);
                core_atmo_s += 0.92 * w_oc;
                core_sunset += 1.0 * w_oc;
            }

            // --- 4B: MOLTEN MAGMA WORLD (Fractured cooling basalt plates + braided incandescent lava rifts!) ---
            if (w_mg > 0.004) {
                let plates = fbm3_lod(n_local * 2.8 + seed_off, detail_mid);
                let crust = fbm3_lod(n_local * 5.2 + seed_off, detail_lod);
                let edge = exp(-square((plates - 0.52) / max(0.012 + 0.028 * smoothstep(1150.0, 2300.0, temp_k), pixel_radius * 1.5)));
                let primary_rifts = ridged3_lod(n_local * 7.4 + seed_off * 2.1, detail_lod);
                let fine_rifts = ridged3_lod(n_local * 16.8 - seed_off, detail_mid);
                let rift_net = pow(clamp(primary_rifts, 0.0, 1.0), 3.4) * 0.85
                    + pow(clamp(fine_rifts, 0.0, 1.0), 4.6) * 0.55;
                // Keep the same plate boundaries as the thermal reservoir
                // cools. Pools retreat to narrow fissures, then go dark.
                let melt = smoothstep(1150.0, 2350.0, temp_k);
                let lake_edge = 0.84 - 0.40 * melt;
                let lava_lake = smoothstep(lake_edge - 0.085, lake_edge + 0.085, crust) * melt * 0.58;
                let lava = clamp(rift_net * (0.25 + 0.41 * melt + 0.64 * plates) + lava_lake
                    + edge * (0.12 + 0.55 * fine_rifts) * closeup_t, 0.0, 1.4);
                let heat_fac = clamp((max(temp_k, excess_k) - 1000.0) / 1600.0, 0.38, 1.65);

                // Dark fractured volcanic basalt crust catching grazing starlight!
                let basalt_alb = mix(vec3<f32>(0.028, 0.024, 0.026), vec3<f32>(0.095, 0.080, 0.075), smoothstep(0.28, 0.72, crust));
                // Physically realistic cooling crimson border -> bright orange magma -> white-hot upwelling core
                let t_lava = clamp(lava * heat_fac * 0.78, 0.0, 1.0);
                let magma_col = impact_blackbody(0.14 + 0.74 * t_lava);
                let mg_emit = magma_col * clamp(lava * 1.55 * heat_fac, 0.0, 3.2);

                var n_mg = n_geom;
                let bump_mg = smoothstep(0.012, 0.032, ang_rad) * (1.0 - clamp(lava * 1.1, 0.0, 1.0));
                if (bump_mg > 0.01) {
                    n_mg = apply_rock_bump(n_local, 9.0, seed_off, 0.026 * bump_mg, 0.0, 0.0, 0.022 * bump_mg, 0.0, detail_mid, spin, tilt);
                }

                core_alb += basalt_alb * w_mg;
                core_emit += mg_emit * w_mg;
                core_n += n_mg * w_mg;
                core_atmo_col += vec3<f32>(1.0, 0.36, 0.10) * (0.44 * min(heat_fac, 1.0) * w_mg);
                core_atmo_s += 0.44 * min(heat_fac, 1.0) * w_mg;
                core_rough += 0.86 * w_mg;
                core_spec += 0.03 * w_mg;
            }

            // --- 4C: VENUSIAN SULFURIC GREENHOUSE SHROUD (Layered super-rotating Y-chevron UV clouds!) ---
            if (w_vn > 0.004) {
                let swirl = fbm3_lod(
                    vec3<f32>(n_local.x * 3.6, lat * 5.6, n_local.z * 3.6) + seed_off + vec3<f32>(time * 0.028, 0.0, 0.0),
                    detail_lod,
                );
                let fine_v = fbm3_lod(
                    vec3<f32>(n_local.x * 10.5 + swirl * 2.0, lat * 15.0, n_local.z * 10.5) - seed_off * 0.5,
                    detail_mid,
                );
                let chev = sin((lat * (8.5 + h2 * 5.0) + swirl * 3.8 + (fine_v - 0.5) * 1.4) + seed * 8.0) * 0.5 + 0.5;
                let v_dark = mix(vec3<f32>(0.74, 0.52, 0.25), vec3<f32>(0.66, 0.39, 0.19), h2);
                let v_bright = mix(vec3<f32>(0.97, 0.90, 0.66), vec3<f32>(0.94, 0.78, 0.50), h2);
                let vn_alb = mix(v_dark, v_bright, 0.28 + 0.52 * chev + 0.14 * fine_v);
                let vn_atmo = mix(vec3<f32>(1.0, 0.84, 0.44), vec3<f32>(1.0, 0.68, 0.34), h2);

                core_alb += vn_alb * w_vn;
                core_n += n_geom * w_vn;
                core_atmo_col += vn_atmo * (0.80 * w_vn);
                core_atmo_s += 0.80 * w_vn;
                core_minnaert += 0.68 * w_vn;
                core_rayleigh += 0.26 * w_vn;
                core_sunset += 0.88 * w_vn;
                core_rough += 0.26 * w_vn;
                core_spec += 0.05 * w_vn;
            }

            // --- 4D: CONTINUOUS ROCKY / MERCURY / DESERT / MARS / ICY GEOLOGY (LRO/HiRISE/MESSENGER/New Horizons!) ---
            if (w_rock > 0.004) {
                let terrain = fbm3_lod(n_local * (4.2 + h3 * 1.8) + seed_off, detail_lod);
                let detail = fbm3_lod(n_local * 12.8 - seed_off * 1.4, detail_lod);
                let canyons = ridged3_lod(n_local * 8.4 + seed_off * 0.8, detail_mid);

                // Normalize sub-rock weights cleanly (icy vs mercury vs bare silicate rock!)
                let sub_sum = max(w_rock, 1e-4);
                let p_icy = clamp(pw.w_icy / sub_sum, 0.0, 1.0);
                let p_merc = clamp(pw.w_mercury / sub_sum, 0.0, 1.0);
                let p_sil = max(1.0 - p_icy - p_merc, 0.0);

                // 3-tier hierarchical 3D cellular impact craters (ancient basins + sharp terraced craters + close-up micro-craters!)
                // Foreshortening spreads a pixel across a much larger patch of
                // terrain near the limb. Drop unresolved normal-map octaves
                // before they flicker across the day/night boundary.
                let resolved = max(ndotv, 0.035) / pixel_radius;
                let cr_lod = smoothstep(14.0, 44.0, resolved);
                let micro_cr_lod = smoothstep(92.0, 185.0, resolved);
                var cr = vec3<f32>(0.0);
                let cr_freq = mix(5.8, 7.2, p_merc);
                if (cr_lod > 0.01) {
                    let cr_main = crater_field(n_local * cr_freq + seed_off * 0.5);
                    let cr_fine = crater_field(n_local * (cr_freq * 2.15) - seed_off * 0.35);
                    cr = (cr_main + cr_fine * vec3<f32>(0.40, 0.44, 0.32) * smoothstep(34.0, 85.0, resolved)) * cr_lod;
                    if (micro_cr_lod > 0.01 && !is_compact) {
                        let cr_micro = crater_field(n_local * (cr_freq * 4.4) + seed_off * 1.15);
                        cr += cr_micro * vec3<f32>(0.22, 0.28, 0.18) * micro_cr_lod;
                    }
                }

                // Continuous silicate blend: Mars rust <-> Slate basalt <-> Arrakis desert (zero hard temp_k cliff!)
                let w_slate = smoothstep(0.46, 0.58, h1);
                let mars_alb = mix(
                    vec3<f32>(0.23, 0.13, 0.10),
                    mix(vec3<f32>(0.78, 0.36, 0.18), vec3<f32>(0.88, 0.58, 0.36), smoothstep(0.50, 0.82, terrain)),
                    smoothstep(0.28, 0.72, terrain),
                );
                let slate_alb = mix(
                    vec3<f32>(0.17, 0.19, 0.22),
                    mix(
                        mix(vec3<f32>(0.42, 0.44, 0.40), vec3<f32>(0.54, 0.48, 0.38), h2),
                        vec3<f32>(0.70, 0.68, 0.62),
                        smoothstep(0.52, 0.82, terrain),
                    ),
                    smoothstep(0.28, 0.72, terrain),
                );
                let temp_sil_alb = mix(mars_alb, slate_alb, w_slate);
                let desert_alb = mix(
                    vec3<f32>(0.24, 0.16, 0.13),
                    mix(
                        mix(vec3<f32>(0.76, 0.44, 0.22), vec3<f32>(0.84, 0.60, 0.32), h2),
                        vec3<f32>(0.92, 0.76, 0.52),
                        smoothstep(0.46, 0.82, terrain),
                    ),
                    smoothstep(0.26, 0.68, terrain),
                );
                var sil_alb = mix(temp_sil_alb, desert_alb, pw.w_desert) * (0.82 + 0.26 * detail);
                // Carve dark tectonic rift canyons (Valles Marineris chasmata) across silicate highlands!
                let canyon_dark = smoothstep(0.62, 0.88, canyons) * (0.35 + 0.65 * closeup_t);
                sil_alb *= (1.0 - canyon_dark * 0.28);
                sil_alb *= clamp(0.92 + cr.y * 0.22 - max(-cr.x, 0.0) * 0.30, 0.64, 1.20);
                // Smooth polar CO2/H2O frost caps (zero 270 K pop!)
                let polar_temp_w = (1.0 - smoothstep(252.0, 290.0, temp_k)) * (1.0 - pw.w_desert);
                if (polar_temp_w > 0.01) {
                    let polar_frost = smoothstep(0.76, 0.91, abs(lat) + (terrain - 0.5) * 0.10) * polar_temp_w;
                    sil_alb = mix(sil_alb, vec3<f32>(0.92, 0.93, 0.96), polar_frost * 0.76);
                }

                // MESSENGER Mercury regolith (dark charcoal/silver/bronze + sharp bright ejecta rays!)
                var rego_lo = vec3<f32>(0.19, 0.18, 0.19);
                var rego_hi = vec3<f32>(0.59, 0.55, 0.52);
                if (h2 < 0.35) {
                    rego_lo = vec3<f32>(0.095, 0.095, 0.115);
                    rego_hi = vec3<f32>(0.37, 0.35, 0.39);
                } else if (h2 > 0.68) {
                    rego_lo = vec3<f32>(0.24, 0.18, 0.15);
                    rego_hi = vec3<f32>(0.64, 0.51, 0.41);
                }
                var merc_alb = mix(rego_lo, rego_hi, smoothstep(0.26, 0.76, terrain)) * (0.82 + 0.26 * detail);
                merc_alb *= clamp(0.90 + cr.y * 0.28 - max(-cr.x, 0.0) * 0.40, 0.60, 1.26);
                merc_alb = mix(merc_alb, rego_hi * 1.32, clamp(cr.z * 0.62, 0.0, 0.62));

                // Europa / Enceladus / Pluto glacial ice shell (double-ridge tholin lineae & nitrogen ice plains!)
                var icy_alb = vec3<f32>(0.78, 0.85, 0.92);
                if (p_icy > 0.004) {
                    let lineae = pow(clamp(ridged3_lod(n_local * 9.8 + seed_off, detail_lod), 0.0, 1.0), 3.6);
                    if (h1 > 0.55) {
                        let pluto_ice = mix(vec3<f32>(0.72, 0.66, 0.62), vec3<f32>(0.95, 0.91, 0.87), smoothstep(0.30, 0.72, terrain));
                        icy_alb = mix(vec3<f32>(0.42, 0.17, 0.14), pluto_ice, smoothstep(0.36, 0.62, terrain));
                        icy_alb *= (0.94 + 0.12 * detail);
                    } else {
                        let ice_base = mix(vec3<f32>(0.52, 0.67, 0.84), vec3<f32>(0.94, 0.97, 1.0), smoothstep(0.28, 0.74, terrain * 0.65 + detail * 0.35));
                        icy_alb = mix(ice_base, vec3<f32>(0.56, 0.33, 0.22), lineae * 0.66);
                    }
                    icy_alb *= clamp(0.94 + cr.y * 0.14 - max(-cr.x, 0.0) * 0.18, 0.78, 1.12);
                }

                // Large-scale provinces remain legible when individual vents,
                // metallic exposures and paired glacial ridges fall below a pixel.
                let province = fbm3_lod(n_local * (1.8 + h2) + seed_off * 0.35, detail_mid);
                let basalt = smoothstep(0.52, 0.72, province + (detail - 0.5) * 0.22);
                let metal = p_merc * smoothstep(0.32, 0.68, iron_f)
                    * smoothstep(0.53, 0.74, detail * 0.52 + province * 0.48) * cr_lod;
                if (p_icy > 0.004) {
                    let fault = abs(province - 0.48 + 0.04 * (terrain - 0.5));
                    let width = max(0.009, 0.9 / resolved);
                    let seam = exp(-square(fault / width));
                    let ridge = exp(-square((fault - 0.019) / width));
                    icy_alb *= 1.0 + (0.16 * ridge - 0.44 * seam) * cr_lod;
                }
                var rk_alb = sil_alb * p_sil + merc_alb * p_merc + icy_alb * p_icy;
                // Broad iron-rich dry plains, attenuated under ice and haze.
                let dry_rock = p_sil * (1.0 - smoothstep(0.03, 0.20, water_f));
                let oxide = smoothstep(0.25, 0.55, iron_f) * dry_rock * (1.0 - basalt);
                rk_alb *= mix(vec3<f32>(1.0), vec3<f32>(1.09, 0.84, 0.70), oxide);
                rk_alb *= 1.0 - 0.36 * basalt * p_sil;
                rk_alb = mix(rk_alb, vec3<f32>(0.37, 0.34, 0.31), metal * 0.48);
                let cr_bump = 0.038 * p_sil + 0.056 * p_merc + 0.018 * p_icy;
                let ridge_bump = (0.016 * p_sil + 0.010 * p_merc + 0.020 * p_icy) * (0.4 + 0.6 * closeup_t);
                var n_rk = n_geom;
                let bump_lod_r = smoothstep(24.0, 94.0, resolved);
                let relief_lod = min(detail_lod, max(2.0, log2(max(1.0, resolved / 18.4))));
                if (bump_lod_r > 0.01) {
                    n_rk = apply_rock_bump(
                        n_local,
                        9.2,
                        seed_off,
                        0.017 * bump_lod_r,
                        cr_freq,
                        cr_bump * bump_lod_r * 0.76,
                        ridge_bump * bump_lod_r * 0.50,
                        cr_bump * 0.18 * micro_cr_lod,
                        relief_lod,
                        spin,
                        tilt,
                    );
                }

                let sil_atmo_c = mix(
                    mix(vec3<f32>(0.92, 0.56, 0.38), vec3<f32>(0.62, 0.78, 0.96), w_slate),
                    vec3<f32>(0.96, 0.68, 0.38),
                    pw.w_desert,
                );
                var rk_atmo_c = sil_atmo_c * p_sil + vec3<f32>(0.55, 0.80, 1.0) * p_icy;
                var rk_atmo_s = mix(0.28, 0.34, pw.w_desert) * p_sil + 0.24 * p_icy;
                var rk_rayleigh = 0.13 * p_sil;
                var rk_sunset = 0.52 * p_sil;
                if (pw.w_super_atmo > 0.005) {
                    rk_atmo_c = mix(rk_atmo_c, vec3<f32>(0.50, 0.78, 1.0), pw.w_super_atmo * 0.70);
                    rk_atmo_s = mix(rk_atmo_s, max(rk_atmo_s, 0.56), pw.w_super_atmo);
                    rk_rayleigh = mix(rk_rayleigh, max(rk_rayleigh, 0.26), pw.w_super_atmo);
                    rk_sunset = mix(rk_sunset, max(rk_sunset, 0.76), pw.w_super_atmo);
                }

                // Restrict visible incandescence to hot, recently heated rock.
                var rk_emit = vec3<f32>(0.0);
                let glow_fiss = smoothstep(780.0, 1480.0, temp_k) * smoothstep(0.0, 640.0, excess_k);
                if (glow_fiss > 0.005) {
                    let pulse = 0.86 + 0.14 * sin(time * 0.75 + terrain * 9.0);
                    let veins = pow(clamp(ridged3_lod(n_local * 8.2 + seed_off, detail_mid), 0.0, 1.0), 3.6);
                    let bb_lava = impact_blackbody(clamp(0.26 + 0.58 * glow_fiss, 0.0, 0.90));
                    rk_emit = bb_lava * glow_fiss * veins * 1.80 * pulse;
                    let vapor_t = smoothstep(820.0, 2150.0, excess_k);
                    rk_atmo_c = mix(rk_atmo_c, vec3<f32>(1.45, 0.50, 0.14), vapor_t);
                    rk_atmo_s = max(rk_atmo_s, 0.62 * vapor_t);
                }

                // Cool crust develops contrasting highlands. These colours are
                // illustrative, modulated by the bulk inventory and disk age.
                let crust = smoothstep(0.4, 9.0, scene.time_and_disk.y) * (1.0 - glow_fiss);
                let upland = smoothstep(0.36, 0.68, terrain * 0.75 + detail * 0.25);
                let dry = (1.0 - smoothstep(0.02, 0.30, water_f)) * smoothstep(0.12, 0.48, iron_f);
                let patina = mix(vec3<f32>(0.86, 0.94, 1.08), vec3<f32>(1.19, 0.92, 0.77), dry);
                rk_alb *= mix(vec3<f32>(1.0), patina * (0.88 + upland * 0.24), crust * p_sil);

                // Weathered basins persist after the local heat has dissipated.
                for (var j = 0u; j < 4u; j++) {
                    let scar = body.scars[j];
                    if (scar.w <= 0.0 || bump_lod_r <= 0.0) { break; }
                    let elapsed = body.scar_age[j];
                    let offset = n_local - scar.xyz;
                    let d = length(offset) / scar.w + (detail - 0.5) * 0.16;
                    if (d > 2.50) { continue; }
                    let rim = 1.0 - smoothstep(0.015, 0.18, abs(d - 1.0));
                    let basin = 1.0 - smoothstep(0.66, 1.02, d);
                    let rays = smoothstep(0.97, 1.20, d) * (1.0 - smoothstep(1.23, 2.50, d))
                        * smoothstep(0.48, 0.70, noise3(offset * (11.0 / max(length(offset), 0.001)) + seed_off));
                    let strength = bump_lod_r * smoothstep(2.0, 8.0, scar.w / pixel_radius) * exp(-0.07 * elapsed);
                    let radial = rotate_x(rotate_y(offset, spin), tilt);
                    let tangent = radial - n_geom * dot(n_geom, radial);
                    let slope = (0.31 * rim - 0.22 * basin) * strength;
                    n_rk = normalize(n_rk + slope * safe_norm3(tangent, vec3<f32>(0.0)));
                    rk_alb *= 1.0 + strength * (0.36 * rim - 0.48 * basin + 0.26 * rays);
                    rk_emit += vec3<f32>(2.6, 0.54, 0.09) * (rim + 0.36 * basin) * glow_fiss * strength * exp(-65.0 * elapsed);
                }
                core_alb += rk_alb * w_rock;
                core_emit += rk_emit * w_rock;
                core_n += n_rk * w_rock;
                core_spec += (0.03 * p_sil + 0.015 * p_merc + 0.26 * p_icy + 0.32 * metal) * w_rock;
                core_rough += (0.83 * p_sil + 0.96 * p_merc + 0.36 * p_icy) * w_rock;
                core_atmo_col += rk_atmo_c * (rk_atmo_s * w_rock);
                core_atmo_s += rk_atmo_s * w_rock;
                core_rayleigh += rk_rayleigh * w_rock;
                core_sunset += rk_sunset * w_rock;
            }

            albedo += core_alb * w_core;
            emissive += core_emit * w_core;
            n_acc += safe_norm3(core_n, n_geom) * w_core;
            spec_strength += core_spec * w_core;
            ocean_glint_mask += core_ocean_glint * w_core;
            surf_roughness += core_rough * w_core;
            minnaert_k += core_minnaert * w_core;
            rayleigh_veil += core_rayleigh * w_core;
            atmo_col_acc += core_atmo_col * w_core;
            atmo_strength += core_atmo_s * w_core;
            has_sunset += core_sunset * w_core;
            cloud_sunset_mask += core_cloud_sun * w_core;
        }

        let n = safe_norm3(n_acc, n_geom);
        let atmo_col = select(vec3<f32>(0.5, 0.7, 1.0), atmo_col_acc / max(atmo_strength, 1e-4), atmo_strength > 1e-4);

        atmo_strength *= air;
        rayleigh_veil *= air;
        has_sunset *= air;

        // Multi-star illumination loop (up to 3 stars): separate Cassini ring shadows, C1 blended BRDFs,
        // twin GGX ocean sun-glints, Rayleigh aerial perspective, Fresnel day-rim, and dual colored sunsets!
        let r_body = length(center);
        let bounce_tint = mix(vec3<f32>(0.95, 0.58, 0.28), vec3<f32>(0.34, 0.58, 0.95), smoothstep(scene.time_and_disk.w * 0.7, scene.time_and_disk.w * 1.4, r_body));
        let ambient_vec = vec3<f32>(0.0038) + bounce_tint * (0.028 * gas);
        let ring_n_sh = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt));
        let cpd_sh = body.rings.y;
        let r_out_sh = body.rings.x;
        let rego_blend = smoothstep(0.32, 0.72, surf_roughness);
        let minnaert_w = smoothstep(0.02, 0.45, minnaert_k);
        let air_wrap = smoothstep(0.14, 0.38, atmo_strength) * 0.035;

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
            let d_s = scene.star_pos_rad[si].xyz - center;
            let d_s2 = max(dot(d_s, d_s), 0.004);
            let l_dir = normalize(d_s);
            let w_s = body.visibility[si] * (sl / d_s2) * p_inv_flux;
            let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.44);

            // Exact analytic Cassini ring shadow cast onto planet clouds for star `si`!
            let sun = scene.star_pos_rad[si].w / max(length(d_s), 1e-5);
            var ring_shadow_i = 1.0;
            if (abs_ring_s > 0.005) {
                let d_l = dot(l_dir, ring_n_sh);
                if (abs(d_l) > 1.0e-4) {
                    let tl = -dot(hit_rel, ring_n_sh) / d_l;
                    if (tl > 0.0) {
                        let r_hit = length(hit_rel + l_dir * tl) / max(rad, 1.0e-5);
                        if (r_hit > 1.22 && r_hit < r_out_sh) {
                            let penumbra = (pixel_radius + sun * tl / rad) / max(abs(d_l), 0.05);
                            let sh_prof = ring_profile(r_hit, r_out_sh, seed, penumbra, pw.w_ice_giant);
                            let disk_r = 1.22 + 1.83 * (r_hit - 1.22) / (r_out_sh - 1.22);
                            let tau = mix(sh_prof.x, disk_taper(disk_r) * 0.6, cpd_sh);
                            let ring_tau = select(tau, 0.44 * debris_column(r_hit, r_out_sh), is_debris);
                            // Diffuse light partially fills the shadow of a dusty disk.
                            let direct = exp(-ring_tau * abs_ring_s * ring_fade_in / max(abs(d_l), 0.09));
                            ring_shadow_i = mix(direct, 1.0, 0.06 + 0.26 * cpd_sh);
                        }
                    }
                }
            }

            ring_shadow_i *= moon_light(body, hit_rel / rad, l_dir, sun, pixel_radius);
            let ndotl = dot(n, l_dir);
            let ndotl_geom = dot(n_geom, l_dir);
            lit_geom_max = max(lit_geom_max, clamp(ndotl_geom * 1.4 * w_s * 1.4, 0.0, 1.0));
            let geom_horizon = smoothstep(-0.04, 0.08, ndotl_geom);
            let vdotl = dot(view_dir, l_dir);

            // Continuous C1 diffuse BRDF blend (Lambertian/Ocean <-> Oren-Nayar Regolith <-> Minnaert Cloud Deck!)
            let wrap_o = clamp((ndotl + 0.075) / 1.075, 0.0, 1.0);
            let diff_ocean = pow(wrap_o, 1.02) * smoothstep(-0.10, 0.06, ndotl_geom);
            let nl_r = (ndotl + air_wrap) / (1.0 + air_wrap);
            let diff_rego = regolith_diffuse(nl_r, ndotv, vdotl, surf_roughness) * geom_horizon;
            let diff_solid = mix(diff_ocean, diff_rego, rego_blend);

            let wrap_l = clamp((ndotl_geom + 0.07) / 1.07, 0.0, 1.0);
            let smooth_t = wrap_l * wrap_l * (3.0 - 2.0 * wrap_l);
            let soft_l = mix(pow(wrap_l, 1.15), smooth_t, 0.35);
            let limb_atten = mix(1.0, pow(max(ndotv, 0.08), 0.24), minnaert_k);
            let diff_cloud = soft_l * limb_atten * 1.14;
            let diffuse = mix(diff_solid, diff_cloud, minnaert_w) * ring_shadow_i;

            let half_v = normalize(l_dir + view_dir);
            let ndoth = max(dot(n, half_v), 0.0);
            let vdoth = max(dot(view_dir, half_v), 0.0);
            let std_spec = pow(ndoth, 52.0) * spec_strength * max(ndotl, 0.0) * geom_horizon;
            let ocean_spec = ocean_ggx_glint(ndoth, ndotv, max(ndotl, 0.0), vdoth) * ocean_glint_mask * geom_horizon * 1.18;
            let spec = (std_spec + ocean_spec) * ring_shadow_i;

            diff_acc += s_tint * (diffuse * 1.08 * w_s);
            spec_acc += s_tint * (spec * w_s);

            if (rayleigh_veil > 0.01) {
                let sun_scatter = smoothstep(-0.14, 0.55, ndotl_geom) * ring_shadow_i;
                rayleigh_acc += atmo_col * s_tint * (0.65 + 0.35 * sun_scatter) * (sun_scatter * w_s);
                rayleigh_w_acc += sun_scatter * w_s;
            }

            let day_rim_i = 0.04 + 0.96 * smoothstep(-0.18, 0.56, ndotl_geom);
            day_rim_acc += s_tint * (day_rim_i * ring_shadow_i * w_s);

            let twilight_width = clamp(2.8 * sqrt(body.medium.x) + sun, 0.043, 0.22);
            let twilight_band = exp(-square((ndotl_geom + 0.01) / twilight_width)) * smoothstep(-0.15, 0.14, ndotl_geom) * has_sunset * ring_shadow_i;
            let sunset_col = vec3<f32>(1.10, 0.38, 0.10) * mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.35);
            sunset_acc += sunset_col * (twilight_band * (fresnel * 0.48 + cloud_sunset_mask * 0.30) * w_s);
        }

        // Beer-Lambert Rayleigh aerial perspective veil across sunlit limbs of atmospheric worlds
        var lit_surface = albedo * (ambient_vec + diff_acc);
        if (rayleigh_veil > 0.01 && rayleigh_w_acc > 1.0e-4) {
            // At the limb a finite scale height limits the path
            // through a curved atmosphere. Avoid a fixed angular cutoff.
            let height = clamp(body.medium.x, 0.0002, 0.08);
            let slant = sqrt((1.0 + 2.0 * height) / (ndotv * ndotv + 2.0 * height));
            let airmass = 1.0 - exp(-rayleigh_veil * (slant - 0.85));
            let veil_blend = clamp(airmass * rayleigh_w_acc * 0.60, 0.0, 0.60);
            // Relative Rayleigh cross sections at red, green and blue
            // wavelengths, softened by spectrally neutral cloud scattering.
            let spectral = mix(vec3<f32>(0.50, 1.0, 1.98), vec3<f32>(1.0), 0.42 + 0.55 * body.medium.w);
            let scatter = vec3<f32>(1.0) - exp(log(1.0 - veil_blend) * spectral);
            lit_surface = mix(lit_surface, rayleigh_acc / max(rayleigh_w_acc, 1.0e-4), scatter);
            spec_acc *= vec3<f32>(1.0) - scatter;
        }

        let flash = body.fill_color.rgb * max(dot(n, body.fill_direction.xyz), 0.0);
        var sphere_col = lit_surface + spec_acc + emissive + flash * albedo;
        // Ring light on the planet’s night side.
        if (abs_ring_s > 0.005) {
            let eq_w = 1.0 - abs(n_local.y) * 0.65;
            let night_w = 1.0 - clamp(lit_geom_max, 0.0, 1.0);
            if (is_debris) {
                sphere_col += albedo * vec3<f32>(0.52, 0.15, 0.03) * exp(-18.0 * body.rings.w) * abs_ring_s * ring_fade_in * eq_w * (0.35 + 0.65 * night_w);
            } else {
                sphere_col += albedo * mix(vec3<f32>(0.024, 0.016, 0.010), vec3<f32>(0.038, 0.037, 0.035), body.rings.z) * abs(dot(ring_n_sh, dom_light_dir)) * ring_s * ring_fade_in * eq_w * night_w;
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

    // Atmospheric scale height is physical. The limb covers several scale
    // heights, broadened for pixel coverage and capped for extended envelopes.
    let outer_atmo = planet_outer_atmo(pw, mass_me, h1, h2, excess_k);
    if (outer_atmo.w * air > 0.005 && solid_blend > 0.02) {
        let glow_k = smoothstep(420.0, 1850.0, excess_k);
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
            let w_s = body.visibility[si] * (sl / d_s2) * p_inv_flux;
            let backlit = pow(max(dot(sun_dir, rd), 0.0), 3.0);
            let altitude = dot(limb_dir, sun_dir);
            let day = smoothstep(-0.09, 0.41, altitude);
            let crescent = exp(-square(altitude / 0.15)) * backlit;
            let sunset = mix(vec3<f32>(1.0), vec3<f32>(1.40, 0.61, 0.24), crescent);
            let s_tint = mix(vec3<f32>(1.0), scene.star_col_lum[si].rgb, 0.36);
            halo_lit += sunset * s_tint * ((day + 0.92 * crescent + 0.18 * glow_k) * w_s);
        }
        let thickness = min(body.medium.x * 3.8, 0.030);
        let width = length(vec2<f32>(thickness, min(0.85 * pixel_radius, 0.05)));
        let halo = exp(-max(r_ellip - 1.0, 0.0) / max(width, 1e-5)) * air * outer_atmo.w
            * sqrt(thickness / max(width, 1e-5)) * quad_edge_fade * (1.0 - ellip_aa) * solid_blend;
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

// Reuse the integrated optical depth. Approximate the fraction in front
// of each object by a smooth column in the disk's flattened metric. The
// premultiplied foreground replaces only the light the object obscures.
@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let color = shade(in);
    if (scene.flags.x < 0.5 || scene.time_and_disk.z <= 0.004) { return color; }
    let disk = textureSampleLevel(disk_light, disk_sampler, in.clip_pos.xy / scene.viewport.xy, 0.0);
    if (disk.a < 0.001) { return color; }
    let scale = vec3<f32>(1.0, 18.0, 1.0);
    let origin = scene.camera_pos.xyz * scale;
    let delta = planets[in.instance_id].pos_rad.xyz * scale - origin;
    let distance = length(delta);
    let dir = delta / max(distance, 1e-6);
    let mid = -dot(dir, origin);
    let width = max(length(origin + mid * dir), max(scene.camera_right.w, 0.04));
    let near = atan(mid / width);
    let fraction = clamp((atan((distance - mid) / width) + near) / max(1.570796 + near, 0.001), 0.0, 1.0);
    let transmission = pow(max(1.0 - disk.a, 1e-4), fraction);
    let light = disk.rgb * ((1.0 - transmission) * color.a / disk.a);
    return vec4<f32>(color.rgb * transmission + light, color.a);
}
