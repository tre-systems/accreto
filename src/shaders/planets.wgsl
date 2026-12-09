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

    var scale = 1.55;
    var cam_shift = 0.25;
    if (kind > 9.5) {
        // Giant-impact volumetric shockwave billboard
        scale = 2.6;
        cam_shift = 0.0;
    } else if (kind > 8.5) {
        // Protostar photosphere + wide additive corona + 4-point diffraction spikes
        scale = 7.2;
        cam_shift = 0.30;
    } else if (ring_s > 0.05) {
        // Expanded for PDS 70c sub-disk / Saturn rings without clipping at close range
        scale = 3.35;
        cam_shift = 0.45;
    } else if (kind < 1.5) {
        // Allow luminous embryo glint halo
        scale = 2.4;
        cam_shift = 0.15;
    }

    // Safe billboard basis (avoids NaN if to_cam is collinear with camera_up!)
    let to_cam = normalize(scene.camera_pos.xyz - center);
    var ref_up = scene.camera_up.xyz;
    if (abs(dot(to_cam, ref_up)) > 0.96) {
        ref_up = scene.camera_right.xyz;
    }
    let right = normalize(cross(ref_up, to_cam));
    let up = normalize(cross(to_cam, right));

    let quad_pos = center + (right * corner.x + up * corner.y) * (rad * scale) + to_cam * (rad * cam_shift);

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

    // === CASE 0: VOLUMETRIC HDR GIANT-IMPACT SHOCKWAVE FLASH (kind == 10, pure additive) ===
    if (kind > 9.5) {
        let age_t = clamp(seed, 0.0, 1.0); // 0 -> 1 over 2.2s
        let intensity = ring_s;
        let ring_r = 0.22 + 1.85 * pow(age_t, 0.58);
        let ring_w = 0.085 + 0.11 * age_t;
        let wave = exp(-pow((r_norm - ring_r) / ring_w, 2.0));
        let core_flash = exp(-r_norm * r_norm * 14.0) * pow(1.0 - age_t, 2.6);
        let quad_fade = smoothstep(3.8, 2.1, r_norm);
        let fade = pow(1.0 - age_t, 1.65) * intensity * quad_fade;

        let ring_col = vec3<f32>(2.2, 0.92, 0.28) * wave * 0.72;
        let core_col = vec3<f32>(3.0, 1.9, 0.85) * core_flash * 0.85;
        let glow = (ring_col + core_col) * fade;
        if (dot(glow, glow) < 1e-5) {
            discard;
        }
        return vec4<f32>(glow, 0.0); // Pure HDR additive!
    }

    // === CASE 1: CENTRAL PROTOSTAR / YOUNG SUN (kind == 9) ===
    if (kind > 8.5) {
        let star_rgb = scene.star_color_rad.rgb;
        let flare = 1.0 + scene.star_and_hz.y * 0.45;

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

    // Analytic planetary ring / PDS 70c circumplanetary accretion sub-disk intersection
    var hit_ring = false;
    var t_ring = 1e9;
    var ring_premul = vec4<f32>(0.0);
    if (ring_s > 0.05) {
        let ring_n = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt + 0.24));
        let denom = dot(rd, ring_n);
        if (abs(denom) > 1e-4) {
            let tr = -dot(oc, ring_n) / denom;
            if (tr > 0.0) {
                let rp = (ro + rd * tr) - center;
                let r_ring = length(rp) / max(rad, 1e-5);
                let cpd_t = smoothstep(0.10, 0.36, gas);
                let r_outer = mix(2.45, 3.05, cpd_t);
                if (r_ring > 1.24 && r_ring < r_outer) {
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

                    // 1. Cold icy Cassini-division Saturnian rings (Epoch IV-V)
                    let bands = 0.52 + 0.48 * sin(r_ring * 42.0 + seed * 15.0) * cos(r_ring * 19.0);
                    let cassini = 1.0 - 0.84 * exp(-pow((r_ring - 1.88) / 0.058, 2.0));
                    let encke = 1.0 - 0.55 * exp(-pow((r_ring - 2.24) / 0.025, 2.0));
                    let icy_fade = smoothstep(1.30, 1.42, r_ring) * smoothstep(2.45, 2.28, r_ring);
                    let cos_ring = dot(normalize(center), -rd);
                    let ring_scatter = 0.58 + 0.72 * hg_phase(cos_ring, 0.45);
                    let icy_tint = select(
                        vec3<f32>(0.86, 0.76, 0.60),
                        vec3<f32>(0.58, 0.82, 0.98),
                        kind > 6.5 && kind < 7.5,
                    );
                    let icy_alpha = clamp(bands * cassini * encke * icy_fade * ring_s * 0.72, 0.0, 0.82);
                    let icy_col = icy_tint * ring_scatter * (0.12 + 0.96 * shadow);

                    // 2. Warm luminous spiral PDS 70c circumplanetary accretion sub-disk (Epoch II-III!)
                    let r_ang = atan2(rp.z, rp.x);
                    let spiral = 0.58 + 0.42 * sin(r_ang * 2.0 + time * 1.4 - r_ring * 5.2 + seed * 9.0);
                    let cpd_fade = smoothstep(1.24, 1.45, r_ring) * exp(-(r_ring - 1.24) * 1.35)
                        * smoothstep(3.05, 2.55, r_ring);
                    let inner_glow = smoothstep(2.1, 1.28, r_ring);
                    let cpd_col = mix(vec3<f32>(0.92, 0.46, 0.18), vec3<f32>(1.85, 1.08, 0.48), inner_glow)
                        * spiral * (0.35 + 0.65 * shadow);
                    let cpd_alpha = clamp(cpd_fade * spiral * ring_s * 0.58, 0.0, 0.72);

                    let final_r_col = mix(icy_col, cpd_col, cpd_t);
                    let final_r_a = mix(icy_alpha, cpd_alpha, cpd_t);
                    // Sub-disk blends partially additive so it glows warmly inside dark ALMA gaps
                    ring_premul = vec4<f32>(final_r_col * final_r_a, final_r_a * mix(1.0, 0.55, cpd_t));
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
            // === GAS GIANT (kind 8): Zonal Jupiter/Saturn cloud bands & turbulent vortices ===
            let lat = n_local.y;
            let turb = fbm3_oct(n_local * 4.4 + seed_off, octs) * 0.22;
            let fine = fbm3_oct(vec3<f32>(n_local.x * 3.0, (lat + turb) * 9.5, n_local.z * 3.0) + seed_off, octs);
            let band_w = sin((lat + turb * 0.65) * 19.0 + seed * 9.0) * 0.5 + 0.5;
            let belt_a = mix(vec3<f32>(0.88, 0.78, 0.62), vec3<f32>(0.72, 0.48, 0.30), band_w);
            let belt_b = mix(vec3<f32>(0.58, 0.32, 0.20), vec3<f32>(0.94, 0.86, 0.72), fine);
            albedo = mix(belt_a, belt_b, 0.42);
            if (temp_k > 850.0) {
                let hot_t = clamp((temp_k - 850.0) / 1100.0, 0.0, 1.0);
                albedo = mix(albedo, vec3<f32>(0.36, 0.24, 0.42), hot_t * 0.58);
                emissive += vec3<f32>(1.65, 0.48, 0.12) * hot_t * 0.68;
            }
            let kh_glow = clamp((excess_k - 320.0) / 1500.0, 0.0, 1.0);
            emissive += vec3<f32>(1.35, 0.54, 0.16) * kh_glow * (0.28 + 0.48 * (1.0 - band_w));
            atmo_col = vec3<f32>(0.94, 0.76, 0.50);
            atmo_strength = 0.44;
            has_sunset = 0.55;
        } else if (kind > 6.5) {
            // === ICE GIANT (kind 7): Deep sapphire/cyan methane bands ===
            let lat = n_local.y;
            let turb = fbm3_oct(n_local * 3.6 + seed_off, octs) * 0.15;
            let bands = sin((lat + turb) * 12.0 + seed * 6.0) * 0.5 + 0.5;
            albedo = mix(vec3<f32>(0.10, 0.32, 0.72), vec3<f32>(0.40, 0.78, 0.96), 0.30 + 0.54 * bands);
            atmo_col = vec3<f32>(0.42, 0.84, 1.0);
            atmo_strength = 0.68;
            spec_strength = 0.14;
            has_sunset = 0.4;
        } else if (kind > 5.5) {
            // === SUB-NEPTUNE (kind 6): Hazy cerulean-indigo H2/He mini-Neptune ===
            let lat = n_local.y;
            let haze = fbm3_oct(n_local * 4.2 + seed_off, octs);
            let bands = sin((lat + haze * 0.2) * 10.0 + seed * 5.0) * 0.5 + 0.5;
            albedo = mix(vec3<f32>(0.18, 0.30, 0.58), vec3<f32>(0.48, 0.66, 0.88), bands * 0.65 + haze * 0.35);
            atmo_col = vec3<f32>(0.50, 0.74, 1.0);
            atmo_strength = 0.76;
            spec_strength = 0.10;
            has_sunset = 0.65;
        } else if (kind > 3.5 && kind < 4.5) {
            // === OCEAN WORLD (kind 4): Deep sapphire seas, continents, cloud shadows & twilight rim ===
            let cont = fbm3_oct(n_local * 3.6 + seed_off, octs);
            let cloud_p = rotate_y(n_local, time * 0.05) * 5.2 + seed_off * 1.3;
            let clouds = fbm3_oct(cloud_p, octs);
            let cloud_sh = fbm3_oct(cloud_p - light_dir * 0.06, max(octs - 1, 2));
            let sea_level = clamp(0.54 - water_f * 0.45, 0.34, 0.56);
            let is_ocean = smoothstep(sea_level + 0.04, sea_level - 0.04, cont);
            let ocean_col = vec3<f32>(0.04, 0.20, 0.54);
            let land_col = mix(vec3<f32>(0.16, 0.36, 0.18), vec3<f32>(0.54, 0.42, 0.28), smoothstep(sea_level, 0.82, cont));
            albedo = mix(land_col, ocean_col, is_ocean);
            let ice_cap = smoothstep(0.72, 0.86, abs(n_local.y) + (cont - 0.5) * 0.14);
            albedo = mix(albedo, vec3<f32>(0.90, 0.94, 0.98), ice_cap);
            // Subtle cloud drop-shadow on surface before compositing sunlit clouds
            let sh_mask = smoothstep(0.54, 0.76, cloud_sh) * 0.32;
            albedo *= (1.0 - sh_mask);
            let cloud_mask = smoothstep(0.52, 0.76, clouds) * 0.68;
            albedo = mix(albedo, vec3<f32>(0.95, 0.97, 1.0), cloud_mask);
            spec_strength = mix(0.06, 0.52, is_ocean * (1.0 - cloud_mask));
            atmo_col = vec3<f32>(0.32, 0.68, 1.0);
            atmo_strength = 0.88;
            has_sunset = 1.0;
        } else if (kind > 1.5 && kind < 2.5) {
            // === MOLTEN MAGMA WORLD (kind 2): Obsidian basalt crust + incandescent tectonic lava rivers ===
            let crust = fbm3_oct(n_local * 5.2 + seed_off, octs);
            let cracks = 1.0 - abs(fbm3_oct(n_local * 8.6 + seed_off * 2.1, octs) * 2.0 - 1.0);
            let lava = pow(clamp(cracks, 0.0, 1.0), 4.2) + smoothstep(0.64, 0.85, crust) * 0.45;
            let heat_fac = clamp((max(temp_k, excess_k) - 1000.0) / 1600.0, 0.35, 1.6);
            albedo = vec3<f32>(0.05, 0.04, 0.04);
            let magma_col = mix(vec3<f32>(1.5, 0.20, 0.02), vec3<f32>(3.3, 1.95, 0.62), clamp(lava * heat_fac, 0.0, 1.0));
            emissive = magma_col * clamp(lava * 1.65 * heat_fac, 0.0, 3.2);
            atmo_col = vec3<f32>(1.0, 0.38, 0.12);
            atmo_strength = 0.38 * min(heat_fac, 1.0);
        } else {
            // === TERRESTRIAL / SUPER-EARTH / ICY WORLD / CLOSE-UP EMBRYO ===
            let terrain = fbm3_oct(n_local * 4.8 + seed_off, octs);
            let detail = fbm3_oct(n_local * 11.2 - seed_off * 1.4, max(octs - 1, 2));
            // Subtle finite-difference tangent bump relief when viewed up close!
            if (ang_rad > 0.015) {
                let tx = fbm3_oct((n_local + vec3<f32>(0.04, 0.0, 0.0)) * 6.0 + seed_off, 2) - terrain;
                let ty = fbm3_oct((n_local + vec3<f32>(0.0, 0.04, 0.0)) * 6.0 + seed_off, 2) - terrain;
                n = normalize(n + vec3<f32>(tx, ty, 0.0) * 0.35);
            }
            let craters = smoothstep(0.26, 0.74, detail);
            let basalt = vec3<f32>(0.22, 0.19, 0.18);
            let ochre = vec3<f32>(0.72, 0.44, 0.28);
            let rocky = mix(basalt, ochre, smoothstep(0.32, 0.74, terrain)) * (0.76 + 0.36 * craters);
            let metallic = mix(rocky, vec3<f32>(0.50, 0.48, 0.52), clamp(iron_f * 0.85, 0.0, 0.45));
            let ice_crust = mix(vec3<f32>(0.42, 0.56, 0.74), vec3<f32>(0.84, 0.91, 0.98), smoothstep(0.34, 0.72, terrain * 0.7 + detail * 0.3));
            albedo = mix(metallic, ice_crust, clamp(water_f * 1.45, 0.0, 0.92));

            if (excess_k > 350.0) {
                let glow = clamp((excess_k - 350.0) / 1100.0, 0.0, 1.0);
                let veins = pow(1.0 - abs(fbm3_oct(n_local * 7.5 + seed_off, max(octs - 1, 2)) * 2.0 - 1.0), 4.5);
                emissive = vec3<f32>(2.4, 0.62, 0.14) * glow * veins * 1.5;
            }
            if (kind > 4.5 && kind < 5.5) {
                atmo_col = vec3<f32>(0.52, 0.78, 1.0);
                atmo_strength = 0.54;
                has_sunset = 0.75;
            }
        }

        let ndotl = dot(n, light_dir);
        let diffuse = smoothstep(-0.08, 0.95, ndotl);
        // Embedded planets receive warm/cool nebular bounce light so they NEVER drop to dead black!
        let r_body = length(center);
        let bounce_tint = mix(vec3<f32>(0.95, 0.58, 0.28), vec3<f32>(0.34, 0.58, 0.95), smoothstep(scene.time_and_disk.w * 0.7, scene.time_and_disk.w * 1.4, r_body));
        let ambient_vec = vec3<f32>(0.045) + bounce_tint * (0.14 * gas);

        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 46.0) * spec_strength * max(ndotl, 0.0);
        let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.42);

        var sphere_col = albedo * (ambient_vec + star_tint * diffuse * 1.28) + star_tint * spec + emissive;
        let day_rim = 0.20 + 0.80 * smoothstep(-0.22, 0.65, ndotl);
        sphere_col += atmo_col * fresnel * atmo_strength * day_rim;

        // Warm sunset Rayleigh scattering right along the twilight terminator!
        let twilight = exp(-pow(ndotl / 0.16, 2.0)) * fresnel * has_sunset;
        sphere_col += vec3<f32>(1.05, 0.36, 0.10) * twilight * 0.55;

        if (selected > 0.5) {
            sphere_col += vec3<f32>(0.38, 0.86, 1.0) * pow(1.0 - ndotv, 2.2) * 0.72;
        }

        let s_alpha = sphere_aa * solid_blend;
        out = premul_over(vec4<f32>(sphere_col * s_alpha, s_alpha), out);
    }

    // Pure-additive subtle atmospheric / accretion halo outside planet silhouette (never muddies background!)
    let glow_k = clamp((body.thermal_spin.y - 380.0) / 1500.0, 0.0, 1.0);
    let halo_s = select(0.14, 0.36, kind > 6.5) + glow_k * 0.58;
    let halo = exp(-max(r_norm - 0.96, 0.0) * 6.8) * halo_s * (1.0 - sphere_aa * 0.85);
    if (halo > 0.005) {
        let halo_col = select(
            select(vec3<f32>(0.42, 0.72, 1.0), vec3<f32>(0.96, 0.72, 0.42), kind > 7.5),
            vec3<f32>(1.7, 0.56, 0.16),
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
