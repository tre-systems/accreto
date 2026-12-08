// Analytic 3D raycast sphere + planetary rings renderer for the central protostar
// and all active protoplanets / planets. Infinite surface smoothness at any zoom!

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
    // x = show_nebula, y = show_snow_line, z = show_hz, w = body_count
    flags: vec4<f32>,
};

struct GpuPlanet {
    // xyz = world pos (AU), w = visual_radius (AU)
    pos_rad: vec4<f32>,
    // x = iron_frac, y = silicate_frac, z = water_frac, w = gas_frac
    comp: vec4<f32>,
    // x = temp_k, y = excess_heat_k, z = spin_angle, w = axial_tilt
    thermal_spin: vec4<f32>,
    // x = kind (0..7, 8=protostar), y = seed, z = ring_strength (0..1), w = selected (0/1)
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

    // Expand billboard generously for star corona, atmospheric glow, or planetary rings
    var scale = 1.42;
    if (kind > 7.5) {
        scale = 5.4; // Star photosphere + bright corona
    } else if (ring_s > 0.05) {
        scale = 2.85; // Ring outer extent
    }

    // Orient billboard cleanly toward camera (using direction to sphere center avoids perspective clipping at edges!)
    let to_cam = normalize(scene.camera_pos.xyz - center);
    let right = normalize(cross(scene.camera_up.xyz, to_cam));
    let up = normalize(cross(to_cam, right));

    // Shift billboard slightly toward camera so ray-sphere intersection never gets clipped by quad plane
    let quad_pos = center + (right * corner.x + up * corner.y) * (rad * scale) + to_cam * (rad * 0.25);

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

fn fbm3(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 4; i = i + 1) {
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

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let body = planets[in.instance_id];
    let center = body.pos_rad.xyz;
    let rad = body.pos_rad.w;
    let kind = body.props.x;
    let seed = body.props.y;
    let ring_s = body.props.z;
    let spin = body.thermal_spin.z;
    let tilt = body.thermal_spin.w;
    let time = scene.time_and_disk.x;

    let ro = scene.camera_pos.xyz;
    let rd = normalize(in.world_pos - ro);
    let oc = ro - center;

    // Analytic ray-sphere intersection
    let b = dot(oc, rd);
    let c = dot(oc, oc) - rad * rad;
    let disc = b * b - c;

    // Closest distance from ray to sphere center (for coronal / atmospheric halo)
    let t_closest = max(-b, 0.0);
    let d_perp = length(oc + rd * t_closest);

    // === CASE 1: CENTRAL PROTOSTAR / YOUNG SUN ===
    if (kind > 7.5) {
        let star_rgb = scene.star_color_rad.rgb;
        let flare = 1.0 + scene.star_and_hz.y * 0.45;
        let gas = scene.time_and_disk.z;

        // Soft glowing corona outside the photosphere
        let r_norm = d_perp / rad;
        let corona = exp(-max(r_norm - 0.85, 0.0) * 2.1) * 1.15
            + exp(-max(r_norm - 0.9, 0.0) * 0.72) * (0.28 + 0.25 * gas);

        var col = star_rgb * corona * flare;
        var alpha = clamp(corona * 0.85, 0.0, 1.0);

        if (disc >= 0.0) {
            let t_hit = -b - sqrt(disc);
            if (t_hit > 0.0) {
                let hit_p = ro + rd * t_hit;
                let n = normalize(hit_p - center);
                let ndotv = clamp(dot(n, -rd), 0.0, 1.0);

                // Animated turbulent solar photosphere granulation + dark sunspots / convective cells
                let sp = rotate_y(n, time * 0.14) * 4.8 + vec3<f32>(0.0, time * 0.08, 0.0);
                let gran = fbm3(sp);
                let fine = fbm3(sp * 2.4 - vec3<f32>(time * 0.15, 0.0, time * 0.11));
                let surface = 0.72 + 0.42 * gran + 0.22 * fine;

                // Astrophysical limb darkening (Eddington approximation)
                let limb = mix(0.45, 1.0, pow(ndotv, 0.48));
                let rim_warm = mix(vec3<f32>(1.15, 0.52, 0.22), vec3<f32>(1.0, 0.98, 0.95), pow(ndotv, 0.55));
                let photosphere = star_rgb * rim_warm * surface * limb * (3.1 * flare);

                col = photosphere;
                alpha = 1.0;
            }
        }
        if (alpha < 0.004) {
            discard;
        }
        return vec4<f32>(col, alpha);
    }

    // === CASE 2: PROTOPLANETS, PLANETS & ANALYTIC PLANETARY RINGS ===
    var t_sphere = 1e9;
    var hit_sphere = false;
    if (disc >= 0.0) {
        let th = -b - sqrt(disc);
        if (th > 0.0) {
            t_sphere = th;
            hit_sphere = true;
        }
    }

    // Analytic planetary ring intersection (for ringed Gas & Ice Giants!)
    var hit_ring = false;
    var t_ring = 1e9;
    var ring_col = vec3<f32>(0.0);
    var ring_alpha = 0.0;
    if (ring_s > 0.05) {
        let ring_n = normalize(rotate_x(vec3<f32>(0.0, 1.0, 0.0), tilt + 0.22));
        let denom = dot(rd, ring_n);
        if (abs(denom) > 1e-4) {
            let tr = -dot(oc, ring_n) / denom;
            if (tr > 0.0) {
                let rp = (ro + rd * tr) - center;
                let r_ring = length(rp) / rad;
                if (r_ring > 1.32 && r_ring < 2.55) {
                    hit_ring = true;
                    t_ring = tr;

                    // Concentric ring bands + Cassini-style resonance gap
                    let bands = 0.55 + 0.45 * sin(r_ring * 38.0 + seed * 15.0) * cos(r_ring * 17.0);
                    let cassini = 1.0 - 0.78 * exp(-pow((r_ring - 1.94) / 0.065, 2.0));
                    let edge_fade = smoothstep(1.32, 1.44, r_ring) * smoothstep(2.55, 2.38, r_ring);

                    // Real cylindrical shadow of the planet cast onto the ring plane!
                    let to_star = normalize(-center);
                    let along = dot(rp, to_star);
                    var shadow = 1.0;
                    if (along < 0.0) {
                        let perp = length(rp - to_star * along) / rad;
                        shadow = smoothstep(0.92, 1.08, perp);
                    }

                    let ice_ring_tint = select(
                        vec3<f32>(0.88, 0.78, 0.62),
                        vec3<f32>(0.62, 0.84, 0.98),
                        kind > 5.5 && kind < 6.5,
                    );
                    ring_alpha = clamp(bands * cassini * edge_fade * ring_s * 0.74, 0.0, 0.85);
                    ring_col = ice_ring_tint * (0.14 + 0.95 * shadow);
                }
            }
        }
    }

    var final_col = vec3<f32>(0.0);
    var final_alpha = 0.0;

    // Back ring segment (behind sphere)
    if (hit_ring && (!hit_sphere || t_ring > t_sphere)) {
        final_col = ring_col;
        final_alpha = ring_alpha;
    }

    // Main 3D shaded planet sphere
    if (hit_sphere) {
        let hit_p = ro + rd * t_sphere;
        let n = normalize(hit_p - center);
        let light_dir = normalize(-hit_p); // Illuminated directly by central star at origin!
        let view_dir = -rd;
        let ndotl = dot(n, light_dir);
        let ndotv = clamp(dot(n, view_dir), 0.0, 1.0);
        let fresnel = pow(1.0 - ndotv, 3.0);

        // Local rotating planet coordinates for crisp surface/cloud textures
        let n_local = rotate_y(rotate_x(n, -tilt), -spin);
        let seed_off = vec3<f32>(seed * 31.7, seed * 17.3, seed * 53.1);

        let iron_f = body.comp.x;
        let water_f = body.comp.z;
        let temp_k = body.thermal_spin.x;
        let excess_k = body.thermal_spin.y;

        var albedo = vec3<f32>(0.55, 0.50, 0.46);
        var emissive = vec3<f32>(0.0);
        var spec_strength = 0.04;
        var atmo_col = vec3<f32>(0.0);
        var atmo_strength = 0.0;

        if (kind > 6.5) {
            // === GAS GIANT: Zonal Jupiter/Saturn cloud bands & turbulent storms ===
            let lat = n_local.y;
            let turb = fbm3(n_local * 4.5 + seed_off) * 0.24;
            let fine_turb = fbm3(vec3<f32>(n_local.x * 3.0, (lat + turb) * 9.0, n_local.z * 3.0) + seed_off);
            let band_wave = sin((lat + turb * 0.65) * 19.0 + seed * 9.0) * 0.5 + 0.5;
            let belt_a = mix(vec3<f32>(0.90, 0.80, 0.64), vec3<f32>(0.76, 0.52, 0.34), band_wave);
            let belt_b = mix(vec3<f32>(0.64, 0.36, 0.22), vec3<f32>(0.95, 0.88, 0.74), fine_turb);
            albedo = mix(belt_a, belt_b, 0.42);
            // Hot Jupiters shift warmer/indigo-amber
            if (temp_k > 850.0) {
                let hot_t = clamp((temp_k - 850.0) / 1100.0, 0.0, 1.0);
                albedo = mix(albedo, vec3<f32>(0.42, 0.30, 0.45), hot_t * 0.55);
                emissive += vec3<f32>(1.4, 0.45, 0.12) * hot_t * 0.55;
            }
            // Young Kelvin-Helmholtz internal glow while actively accreting!
            let kh_glow = clamp((excess_k - 350.0) / 1600.0, 0.0, 1.0);
            emissive += vec3<f32>(1.25, 0.52, 0.16) * kh_glow * (0.25 + 0.45 * (1.0 - band_wave));
            atmo_col = vec3<f32>(0.96, 0.78, 0.52);
            atmo_strength = 0.42;
        } else if (kind > 5.5) {
            // === ICE GIANT: Deep cyan/azure methane bands ===
            let lat = n_local.y;
            let turb = fbm3(n_local * 3.8 + seed_off) * 0.16;
            let bands = sin((lat + turb) * 13.0 + seed * 6.0) * 0.5 + 0.5;
            let deep_blue = vec3<f32>(0.12, 0.36, 0.74);
            let pale_cyan = vec3<f32>(0.44, 0.79, 0.94);
            albedo = mix(deep_blue, pale_cyan, 0.32 + 0.52 * bands);
            atmo_col = vec3<f32>(0.45, 0.84, 1.0);
            atmo_strength = 0.65;
            spec_strength = 0.14;
        } else if (kind > 3.5 && kind < 4.5) {
            // === OCEAN WORLD: Liquid water oceans, continents, clouds & polar caps ===
            let cont = fbm3(n_local * 3.6 + seed_off);
            let clouds = fbm3(rotate_y(n_local, time * 0.06) * 5.2 + seed_off * 1.3);
            let sea_level = clamp(0.56 - water_f * 0.45, 0.36, 0.58);
            let is_ocean = smoothstep(sea_level + 0.04, sea_level - 0.04, cont);
            let ocean_col = vec3<f32>(0.05, 0.22, 0.56);
            let land_col = mix(vec3<f32>(0.18, 0.38, 0.20), vec3<f32>(0.54, 0.44, 0.30), smoothstep(sea_level, 0.82, cont));
            albedo = mix(land_col, ocean_col, is_ocean);
            // Polar ice caps
            let ice_cap = smoothstep(0.72, 0.86, abs(n_local.y) + (cont - 0.5) * 0.14);
            albedo = mix(albedo, vec3<f32>(0.90, 0.94, 0.98), ice_cap);
            // Soft cloud layer
            let cloud_mask = smoothstep(0.52, 0.76, clouds) * 0.68;
            albedo = mix(albedo, vec3<f32>(0.94, 0.96, 1.0), cloud_mask);
            spec_strength = mix(0.06, 0.48, is_ocean * (1.0 - cloud_mask));
            atmo_col = vec3<f32>(0.32, 0.68, 1.0);
            atmo_strength = 0.85;
        } else if (kind > 1.5 && kind < 2.5) {
            // === MOLTEN MAGMA WORLD: Dark crust with incandescent lava fractures ===
            let crust = fbm3(n_local * 5.2 + seed_off);
            let cracks = 1.0 - abs(fbm3(n_local * 8.5 + seed_off * 2.1) * 2.0 - 1.0);
            let lava = pow(clamp(cracks, 0.0, 1.0), 4.0) + smoothstep(0.62, 0.84, crust) * 0.5;
            let heat_fac = clamp((max(temp_k, excess_k) - 850.0) / 1600.0, 0.25, 1.5);
            albedo = vec3<f32>(0.16, 0.12, 0.11);
            let magma_col = mix(vec3<f32>(1.6, 0.28, 0.04), vec3<f32>(2.8, 1.65, 0.55), clamp(lava * heat_fac, 0.0, 1.0));
            emissive = magma_col * clamp(lava * 1.45 * heat_fac, 0.0, 2.8);
            atmo_col = vec3<f32>(1.0, 0.42, 0.14);
            atmo_strength = 0.35 * min(heat_fac, 1.0);
        } else {
            // === TERRESTRIAL / SUPER-EARTH / ICY WORLD / EMBRYO / PLANETESIMAL ===
            let terrain = fbm3(n_local * 4.8 + seed_off);
            let detail = fbm3(n_local * 11.5 - seed_off * 1.4);
            let craters = smoothstep(0.28, 0.72, detail);
            let basalt_maria = vec3<f32>(0.24, 0.21, 0.20);
            let ochre_highlands = vec3<f32>(0.72, 0.44, 0.28);
            let rocky_base = mix(basalt_maria, ochre_highlands, smoothstep(0.32, 0.74, terrain));
            let rocky_cratered = rocky_base * (0.76 + 0.36 * craters);
            let metallic_tint = mix(rocky_cratered, vec3<f32>(0.52, 0.50, 0.54), clamp(iron_f * 0.9, 0.0, 0.48));
            // Cryogenic icy worlds beyond the snow line get pale glacial blue-white crusts & dark fractures
            let ice_crust = mix(vec3<f32>(0.42, 0.56, 0.72), vec3<f32>(0.84, 0.91, 0.97), smoothstep(0.34, 0.72, terrain * 0.7 + detail * 0.3));
            let icy_tint = mix(metallic_tint, ice_crust, clamp(water_f * 1.45, 0.0, 0.92));
            albedo = icy_tint;
            // Subtle magma glow if warm from recent impact
            if (excess_k > 320.0) {
                let glow = clamp((excess_k - 320.0) / 1000.0, 0.0, 1.0);
                let veins = pow(1.0 - abs(fbm3(n_local * 7.5 + seed_off) * 2.0 - 1.0), 4.5);
                emissive = vec3<f32>(2.3, 0.62, 0.14) * glow * veins * 1.5;
            }
            if (kind > 4.5 && kind < 5.5) {
                atmo_col = vec3<f32>(0.55, 0.78, 1.0);
                atmo_strength = 0.52;
            }
        }

        // Physical starlight Lambertian + terminator wrap + Blinn-Phong ocean specular + ambient nebular bounce
        let diffuse = smoothstep(-0.08, 0.95, ndotl);
        let ambient = 0.065 + 0.08 * scene.time_and_disk.z;
        let half_v = normalize(light_dir + view_dir);
        let spec = pow(max(dot(n, half_v), 0.0), 42.0) * spec_strength * max(ndotl, 0.0);

        let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.45);
        var sphere_col = albedo * star_tint * (ambient + diffuse * 1.25) + star_tint * spec + emissive;
        // Atmospheric Rayleigh limb scattering brightest on the dayside crescent
        let day_rim = 0.22 + 0.78 * smoothstep(-0.25, 0.65, ndotl);
        sphere_col += atmo_col * fresnel * atmo_strength * day_rim;

        // Subtle selection highlight rim
        if (body.props.w > 0.5) {
            sphere_col += vec3<f32>(0.38, 0.86, 1.0) * pow(1.0 - ndotv, 2.2) * 0.65;
        }

        final_col = sphere_col;
        final_alpha = 1.0;
    } else if (!hit_ring) {
        // Subtle atmospheric / accretion halo just outside planet silhouette
        let r_norm = d_perp / rad;
        let glow_k = clamp((body.thermal_spin.y - 350.0) / 1500.0, 0.0, 1.0);
        let halo_s = select(0.18, 0.42, kind > 5.5) + glow_k * 0.65;
        let halo = exp(-max(r_norm - 0.96, 0.0) * 6.5) * halo_s;
        if (halo < 0.006) {
            discard;
        }
        let halo_col = select(
            select(vec3<f32>(0.45, 0.72, 1.0), vec3<f32>(0.98, 0.74, 0.44), kind > 6.5),
            vec3<f32>(1.6, 0.55, 0.16),
            glow_k > 0.25,
        );
        final_col = halo_col * halo;
        final_alpha = clamp(halo, 0.0, 0.75);
    }

    // Front ring segment (in front of sphere) composites smoothly over planet face!
    if (hit_ring && (!hit_sphere || t_ring < t_sphere)) {
        final_col = mix(final_col, ring_col, ring_alpha);
        final_alpha = max(final_alpha, ring_alpha);
    }

    if (final_alpha < 0.005) {
        discard;
    }
    return vec4<f32>(final_col, final_alpha);
}
