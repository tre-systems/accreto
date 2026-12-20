
// A long-lens view in the recorded encounter plane. Positive z faces the viewer.
// Contact axis lies along local +x/-x, tangential oblique shear along +y, plane normal along +z.
struct Movie {
    frame: vec4<f32>,      // centre in viewport UV, half-height fraction, half-span
    a: vec4<f32>,          // xyz, radius
    b: vec4<f32>,
    mat_a: vec4<f32>,      // gas, volatiles, kelvins, body ID
    mat_b: vec4<f32>,
    camera: vec4<f32>,     // animation seconds, yaw, pitch, roll
    burst: vec4<f32>,      // contact xyz, seconds since contact (negative when inactive)
    jet: vec4<f32>,        // ejection direction, strength
    screen: vec4<f32>,     // pixel dimensions, sRGB output, impact obliquity sin(angle)
}
@group(0) @binding(0) var<uniform> movie: Movie;

fn rotate(p: vec2<f32>, a: f32) -> vec2<f32> {
    return p * cos(a) + vec2<f32>(-p.y, p.x) * sin(a);
}

fn project(p: vec3<f32>) -> vec3<f32> {
    let xz = rotate(p.xz, movie.camera.y);
    let yz = rotate(vec2<f32>(p.y, xz.y), movie.camera.z);
    return vec3<f32>(rotate(vec2<f32>(xz.x, yz.x), movie.camera.w), yz.y);
}

fn safe_norm(v: vec3<f32>, fallback: vec3<f32>) -> vec3<f32> {
    let len2 = dot(v, v);
    if (len2 > 1e-10) {
        return v * inverseSqrt(len2);
    }
    return fallback;
}

fn scale() -> f32 {
    return movie.screen.y * movie.frame.z / movie.frame.w;
}

fn ign(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

fn grains(p: vec3<f32>) -> f32 {
    return 0.49 * noise3(p) + 0.26 * noise3(p * 2.07 + 9.3) +
           0.14 * noise3(p * 4.19) + 0.075 * noise3(p * 8.57) + 0.035 * noise3(p * 17.1);
}

fn fbm_vol(p: vec3<f32>) -> f32 {
    return 0.54 * noise3(p) + 0.30 * noise3(p * 2.09 + vec3<f32>(4.7, 9.1, 2.3))
        + 0.16 * noise3(p * 4.21 - vec3<f32>(6.2, 1.8, 7.5));
}

// Planckian blackbody ramp: dark cooling crust -> deep crimson -> molten orange -> incandescent white-gold -> shock plasma.
fn blackbody(t_norm: f32) -> vec3<f32> {
    let t = clamp(t_norm, 0.0, 1.0);
    let c0 = vec3<f32>(0.18, 0.025, 0.008);
    let c1 = vec3<f32>(1.55, 0.19, 0.024);
    let c2 = vec3<f32>(2.85, 1.08, 0.22);
    let c3 = vec3<f32>(3.40, 2.72, 1.78);
    let c4 = vec3<f32>(3.35, 3.60, 4.45);
    if (t < 0.26) {
        return mix(c0, c1, t / 0.26);
    }
    if (t < 0.56) {
        return mix(c1, c2, (t - 0.26) / 0.30);
    }
    if (t < 0.82) {
        return mix(c2, c3, (t - 0.56) / 0.26);
    }
    return mix(c3, c4, (t - 0.82) / 0.18);
}

fn agx_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2 - 40.14 * x4 * x + 31.96 * x4
        - 6.868 * x2 * x + 0.4298 * x2 + 0.1191 * x - 0.00232;
}

// Filmic AgX Punchy curve matching the main HDR pipeline so bright shock cores roll off cleanly to white-gold.
fn agx_tonemap(val: vec3<f32>) -> vec3<f32> {
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.84247906, 0.04232824, 0.04237565),
        vec3<f32>(0.07843360, 0.87846864, 0.07843360),
        vec3<f32>(0.07922375, 0.07916613, 0.87914297),
    );
    let agx_inv = mat3x3<f32>(
        vec3<f32>(1.19687900, -0.05289685, -0.05297163),
        vec3<f32>(-0.09802088, 1.15190313, -0.09804345),
        vec3<f32>(-0.09902974, -0.09896118, 1.15107367),
    );
    var v = agx_mat * max(val, vec3<f32>(1e-6));
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    v = clamp(log2(v), vec3<f32>(min_ev), vec3<f32>(max_ev));
    v = (v - min_ev) / (max_ev - min_ev);
    v = agx_inv * agx_contrast(v);
    v = pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.14));
    let lum = dot(v, vec3<f32>(0.2126, 0.7152, 0.0722));
    v = max(vec3<f32>(lum) + (v - vec3<f32>(lum)) * 1.16, vec3<f32>(0.0));
    return clamp(pow(max(v, vec3<f32>(0.0)), vec3<f32>(2.2)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn hg_phase(mu: f32, g: f32) -> f32 {
    let g2 = g * g;
    let d = max(1.0 + g2 - 2.0 * g * mu, 0.05);
    return (1.0 - g2) / (4.0 * 3.14159265 * d * sqrt(d));
}

fn stars(p: vec2<f32>, layer: f32) -> vec3<f32> {
    let uv = p * layer + vec2<f32>(movie.camera.y, movie.camera.z) * layer * 0.17;
    let cell = vec3<f32>(floor(uv), layer);
    let seed = hash31(cell);
    let d = fract(uv) - vec2<f32>(0.15 + 0.7 * hash31(cell + 2.0), 0.15 + 0.7 * hash31(cell + 4.0));
    let r = dot(d, d);
    let value = smoothstep(0.86, 1.0, seed);
    let light = exp(-r * 1400.0) + 0.054 * exp(-r * 61.0);
    return mix(vec3<f32>(0.64, 0.80, 1.0), vec3<f32>(1.0, 0.71, 0.47), hash31(cell + 5.0))
         * value * value * light;
}

fn sky(p: vec2<f32>) -> vec3<f32> {
    let v = rotate(p, 0.35) + vec2<f32>(0.06 * movie.camera.y, 0.12);
    let band = exp(-abs(v.y + 0.26) * 4.6);
    let fog = noise3(vec3<f32>(v * vec2<f32>(3.3, 10.0), 8.1));
    let veil = noise3(vec3<f32>(v * 32.0, fog));
    let nebula = mix(vec3<f32>(0.014, 0.043, 0.10), vec3<f32>(0.086, 0.038, 0.11), fog);
    return vec3<f32>(0.0012, 0.0027, 0.008) + nebula * band * fog * (0.18 + veil * 0.43)
        + stars(p, 25.0) + 0.49 * stars(p, 63.0) + 0.18 * stars(p, 132.0);
}

fn surface(p: vec2<f32>, body: vec4<f32>, mat: vec4<f32>, other: vec4<f32>) -> vec3<f32> {
    let xy = (p - body.xy) / body.w;
    let n = vec3<f32>(xy, sqrt(max(0.0, 1.0 - dot(xy, xy))));
    let seed = fract(mat.w * 0.61803);
    let tilt = rotate(n.xy, 0.28 + seed * 0.27);
    let spin = rotate(vec2<f32>(tilt.x, n.z), movie.camera.x * 0.115 + seed * 6.28 - movie.camera.y);
    let local = vec3<f32>(spin.x, tilt.y, spin.y);
    let light = normalize(vec3<f32>(-0.85, 0.51, 0.26));
    let view_pos = body.xyz + n * body.w;
    let shadow_ray = other.xyz - view_pos;
    let offset = length(shadow_ray - light * dot(shadow_ray, light));
    let eclipse = select(1.0, smoothstep(0.75, 1.12, offset / max(other.w, 1e-5)), dot(shadow_ray, light) > 0.0);
    let gas = smoothstep(0.012, 0.29, mat.x);
    let ice = smoothstep(0.08, 0.45, mat.y);
    let molten = smoothstep(960.0, 2100.0, mat.z);
    let pos = local * 3.6 + 28.0 * seed;
    let relief = grains(pos);
    let grain = grains(pos * 6.2 + relief * 3.1);
    let detail = noise3(pos * 77.0);
    let rock = 0.64 * relief + 0.36 * grain;

    // Subtle procedural crater relief & surface micro-slope normal perturbation on rocky/icy worlds.
    let h_eps = 0.035;
    let hx = grains((local + vec3<f32>(h_eps, 0.0, 0.0)) * 3.6 + 28.0 * seed) - relief;
    let hy = grains((local + vec3<f32>(0.0, h_eps, 0.0)) * 3.6 + 28.0 * seed) - relief;
    let n_bump = safe_norm(n - vec3<f32>(hx, hy, 0.0) * (1.25 * (1.0 - gas)), n);
    let day = max(0.0, dot(n_bump, light)) * smoothstep(-0.04, 0.08, dot(n, light)) * eclipse;

    let rust = mix(vec3<f32>(0.20, 0.105, 0.065), vec3<f32>(0.65, 0.47, 0.33), seed);
    let frost = mix(vec3<f32>(0.055, 0.17, 0.25), vec3<f32>(0.84, 0.92, 0.95), smoothstep(0.36, 0.62, relief));
    var albedo = mix(rust, frost, ice);
    albedo *= (0.16 + 1.26 * smoothstep(0.30, 0.70, rock)) * (0.40 + grain + 0.26 * detail);
    if (gas > 0.001) {
        let curl = 0.20 * (relief - 0.5) + 0.079 * (grain - 0.5);
        let lat = local.y + curl;
        let belts = clamp(0.48 + 0.24 * sin(lat * 38.0) + 0.14 * sin(lat * 83.0 + grain * 4.6)
            + 0.08 * sin(lat * 210.0 + detail) + relief * 0.35, 0.0, 1.0);
        let cool = mix(vec3<f32>(0.026, 0.16, 0.33), vec3<f32>(0.61, 0.93, 0.95), belts);
        let warm = mix(vec3<f32>(0.26, 0.092, 0.043), vec3<f32>(0.98, 0.82, 0.61), belts);
        albedo = mix(albedo, mix(cool, warm, smoothstep(0.2, 0.65, mat.x)), gas);
    }
    let rim = pow(max(1.0 - n.z, 0.0), 2.6);
    let air = mix(vec3<f32>(1.0, 0.46, 0.20), vec3<f32>(0.25, 0.63, 1.0), max(ice, gas));
    let bounce_raw = max(dot(n, -light), 0.0);
    let bounce = bounce_raw * bounce_raw;
    var color = albedo * (vec3<f32>(1.72, 1.52, 1.34) * day + vec3<f32>(0.014, 0.024, 0.058) * (0.52 + bounce));
    color += air * (0.16 + gas * 0.48) * rim * (0.14 + 1.65 * day);

    let cracks = 1.0 - smoothstep(0.004, 0.028, abs(rock - 0.485 + 0.018 * detail));
    let lava = smoothstep(0.56 - 0.17 * molten, 0.71, rock) + cracks * 0.52;
    color += blackbody(0.40 + 0.26 * molten) * 1.15 * molten * lava * (1.0 - gas);

    if (movie.burst.w >= 0.0) {
        let t = movie.burst.w;
        let strength = clamp(movie.jet.w, 0.35, 1.5);
        let site_p = project(movie.burst.xyz);
        let jet_p = safe_norm(project(movie.jet.xyz), vec3<f32>(1.0, 0.0, 0.0));
        let contact_n = safe_norm(site_p - body.xyz, jet_p);
        let cos_arc = clamp(dot(n, contact_n), -1.0, 1.0);
        let arc = acos(cos_arc);

        // 1. Dynamic 3D impact-flash illumination onto both hemispheres (lighting up dark night-side craters!).
        let light_pos = site_p + jet_p * (body.w * (0.10 + 0.24 * min(t, 1.8) * (0.45 + 0.55 * strength)));
        let to_flash = light_pos - view_pos;
        let dist_f = max(length(to_flash) / max(body.w, 0.06), 0.14);
        let flash_dir = safe_norm(to_flash, contact_n);
        let ndotf = max(0.0, dot(n_bump, flash_dir)) * smoothstep(-0.12, 0.16, dot(n, flash_dir));
        let flash_temp = clamp(0.95 * exp(-0.48 * t) + 0.22 * exp(-0.14 * t), 0.12, 1.0);
        let flash_irrad = (2.6 * exp(-t * 1.35) + 0.68 * exp(-t * 0.38)) * strength / (0.28 + dist_f * dist_f);
        color += albedo * blackbody(flash_temp) * ndotf * flash_irrad;

        // 2. Excavated molten crater basin & convective basalt crust rafts around the contact point.
        let near_contact = 1.0 - smoothstep(0.65, 1.85, distance(site_p, body.xyz) / max(body.w, 0.06));
        let crater_r = min(0.88, (0.14 + 0.28 * sqrt(t)) * (0.35 + 0.70 * strength));
        let jitter = (relief - 0.5) * 0.18 + (grain - 0.5) * 0.10;
        let arc_j = max(0.0, arc + jitter);
        let basin_mask = (1.0 - smoothstep(crater_r * 0.58, crater_r * 1.06, arc_j)) * near_contact;
        let rim_arg = (arc_j - crater_r) / max(0.055 + 0.04 * t, 0.05);
        let rim_wall = exp(-(rim_arg * rim_arg)) * near_contact;

        // Crust rafts cool over the glowing magma pool; hotter in the excavated core and along fractures.
        let pool_cool = exp(-0.24 * t);
        let raft_noise = grains(pos * 1.65 + vec3<f32>(t * 0.12, -t * 0.08, seed * 7.0));
        let magma_rifts = smoothstep(0.30, 0.72, 1.0 - abs(raft_noise * 2.0 - 1.0)) + 0.55 * cracks;
        let core_melt = (1.0 - smoothstep(0.0, max(crater_r * 0.85, 0.01), arc_j)) * exp(-0.42 * t);
        let basin_t = clamp((0.28 + 0.56 * core_melt + 0.34 * magma_rifts) * pool_cool, 0.0, 0.96);

        // Dark scorched ejecta blanket / carbonaceous soot ring around the crater (and Shoemaker-Levy 9 scar on gas giants).
        let scorch = (1.0 - smoothstep(crater_r * 0.82, crater_r * 2.15, arc_j)) * smoothstep(0.0, 0.25, t) * near_contact;
        color *= 1.0 - scorch * mix(0.46, 0.68, gas);

        // Rocky/icy bodies show incandescent fractured magma pool + raised hot rim; gas giants show deep thermal glow under soot.
        let solid_emit = blackbody(basin_t) * (basin_mask * (0.22 + 1.35 * magma_rifts + 1.8 * core_melt)
            + rim_wall * (0.35 + 1.15 * cracks) * exp(-0.55 * t));
        let gas_emit = blackbody(clamp(0.68 * exp(-0.45 * t) + 0.18, 0.0, 0.9))
            * basin_mask * (0.24 + 0.75 * smoothstep(0.35, 0.78, relief)) * exp(-0.50 * t);
        color += mix(solid_emit, gas_emit, gas) * strength * (1.0 - 0.35 * ice * (1.0 - exp(-t * 1.2)));

        // 3. Seismic crustal fracture shock wave racing along the curved planetary globe (fissures, not a flat neon ring!).
        let wave_r = 0.24 + 0.95 * pow(max(t, 0.0), 0.80);
        let wave_arg = (arc_j - wave_r) / (0.06 + 0.045 * t);
        let wave_band = exp(-(wave_arg * wave_arg)) * exp(-0.92 * t) * near_contact;
        let fracture = (0.14 + 1.85 * cracks + 0.65 * smoothstep(0.62, 0.88, grain)) * (1.0 - gas);
        let wave_temp = clamp(0.78 * exp(-0.45 * t) + 0.16, 0.12, 0.92);
        color += blackbody(wave_temp) * wave_band * fracture * strength * 0.95;

        // Subtle antipodal seismic heating for very energetic giant mergers.
        let anti_arc = acos(clamp(dot(n, -contact_n), -1.0, 1.0));
        let anti_arg = anti_arc / 0.38;
        let anti_wave = exp(-(anti_arg * anti_arg)) * smoothstep(1.3, 2.3, t) * exp(-0.55 * max(t - 2.0, 0.0));
        color += blackbody(0.38) * anti_wave * cracks * max(strength - 0.75, 0.0) * (1.0 - gas) * 0.85;
    }
    return color;
}

fn front(p: vec2<f32>, b: vec4<f32>) -> f32 {
    let d = p - b.xy;
    let z = b.w * b.w - dot(d, d);
    return select(-1e6, b.z + sqrt(max(z, 0.0)), z > 0.0);
}

fn body(v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(project(v.xyz), v.w);
}

fn halo(p: vec2<f32>, b: vec4<f32>, gas: f32) -> vec3<f32> {
    let ray = p - b.xy;
    let dist = length(ray);
    let h = abs(dist - b.w) / max(b.w, 1e-6);
    let lit = clamp(dot(ray / max(dist, 1e-6), vec2<f32>(-0.85, 0.51)), 0.0, 1.0);
    return mix(vec3<f32>(1.0, 0.53, 0.26), vec3<f32>(0.31, 0.66, 1.0), smoothstep(0.01, 0.3, gas))
        * (exp(-h * 54.0) * 0.55 + exp(-h * 8.0) * 0.083) * (lit * lit + 0.04);
}

// Broken finder ring for an object smaller than a few display pixels.
fn marker(p: vec2<f32>, b: vec4<f32>) -> vec3<f32> {
    let r = b.w * scale();
    if (b.w <= 0.0 || r > 18.0 || movie.burst.w >= 0.0) { return vec3<f32>(0.0); }
    let delta = abs(p - b.xy) * scale();
    let size = clamp(movie.screen.y * 0.012, 7.0, 19.0);
    let edge = abs(length(delta) - r - size);
    let weight = (1.0 - smoothstep(0.2, 1.8, edge)) * (1.0 - smoothstep(7.0, 18.0, r));
    let gap = smoothstep(0.04, 0.27, min(delta.x, delta.y) / size);
    return vec3<f32>(0.30, 0.72, 0.97) * weight * gap;
}

fn encode(rgb: vec3<f32>) -> vec3<f32> {
    return select(pow(max(rgb, vec3<f32>(0.0)), vec3<f32>(0.4545)), rgb, movie.screen.z > 0.5);
}

// Raymarched 3D pyroclastic silicate/ice impact plume with proper planet depth clipping,
// contact jetting sheet, oblique spiral tidal arm, blackbody incandescence, dark ash absorption,
// and starlit forward scattering.
fn impact_plume(
    p: vec2<f32>,
    z_surf: f32,
    px_xy: vec2<f32>,
    a: vec4<f32>,
) -> vec4<f32> {
    let t = movie.burst.w;
    if (t < 0.0) {
        return vec4<f32>(0.0, 0.0, 0.0, 1.0);
    }
    let strength = clamp(movie.jet.w, 0.18, 1.5);
    let obliq = clamp(movie.screen.w, 0.0, 1.0);
    let ice_f = clamp(0.5 * (movie.mat_a.y + movie.mat_b.y) * 2.2, 0.0, 1.0);
    let seed = fract(movie.mat_a.w * 0.61803 + movie.mat_b.w * 0.31415);

    let site_p = project(movie.burst.xyz);
    let n_imp = safe_norm(project(movie.jet.xyz), vec3<f32>(1.0, 0.0, 0.0));
    let shear_raw = project(vec3<f32>(0.0, 1.0, 0.0));
    let v_tan = safe_norm(shear_raw - n_imp * dot(shear_raw, n_imp), vec3<f32>(0.0, 1.0, 0.0));
    let w_plane = safe_norm(cross(n_imp, v_tan), vec3<f32>(0.0, 0.0, 1.0));
    let star_light = normalize(vec3<f32>(-0.85, 0.51, 0.26));
    let view_dir = vec3<f32>(0.0, 0.0, 1.0);
    let phase = 0.42 + 1.55 * hg_phase(dot(-star_light, view_dir), 0.38);

    // Compact-to-giant scaled plume volume: small impactors form localized Shoemaker-Levy 9 plumes,
    // while Mars-on-Earth giant impacts sweep broad curved pyroclastic plumes & tidal ribbons.
    let spread = pow(t + 0.015, 0.56);
    let r_vol = (0.22 + 0.66 * spread) * (0.42 + 0.78 * strength) * max(a.w, 0.42);
    let plume_c = site_p + n_imp * (r_vol * 0.24) + v_tan * (obliq * r_vol * 0.16);

    var accum = vec3<f32>(0.0);
    var transmittance = 1.0;

    // 1. Compact physical contact vapor flash (3D occluded by planets; no 2D lens bar or flat ring!).
    let flash_env = exp(-t * 6.8) * (1.0 - smoothstep(0.24, 0.85, t));
    if (flash_env > 0.002 && site_p.z >= z_surf - 0.14 * max(a.w, 0.35)) {
        let f_rad = max(0.14 * max(a.w, 0.4) * (0.45 + 0.65 * strength), 0.06);
        let d_flash = length(p - site_p.xy) / (f_rad * (0.60 + 0.75 * spread));
        if (d_flash < 3.4) {
            let core = exp(-d_flash * d_flash * 5.6);
            let scatter = exp(-d_flash * 1.65);
            accum += blackbody(0.96 - 0.22 * min(t, 1.0)) * (0.45 + 0.75 * strength) * flash_env * (4.8 * core + 0.85 * scatter);
        }
    }

    // 2. Raymarch the 3D bounding sphere from front (+z) to back (-z), clipped cleanly at z_surf!
    let dp = p - plume_c.xy;
    let d2 = dot(dp, dp);
    let r2 = r_vol * r_vol;
    if (d2 < r2) {
        let half_z = sqrt(r2 - d2);
        let z_hi = plume_c.z + half_z;
        let z_lo = max(plume_c.z - half_z, z_surf);
        if (z_hi > z_lo) {
            let steps = 22;
            let dz = (z_hi - z_lo) / f32(steps);
            let jitter = ign(px_xy);
            let seed_off = vec3<f32>(seed * 13.7, seed * 29.3, seed * 41.1);
            let dust_albedo = mix(vec3<f32>(0.24, 0.17, 0.13), vec3<f32>(0.54, 0.68, 0.84), ice_f);
            let env_fade = smoothstep(0.0, 0.07, t) * exp(-0.36 * t) * (0.55 + 0.65 * strength);
            let jet_fade = smoothstep(0.0, 0.04, t) * exp(-1.35 * t) * (0.50 + 0.75 * strength);

            for (var s = 0; s < steps; s = s + 1) {
                let z_cur = z_hi - (f32(s) + jitter) * dz;
                let world = vec3<f32>(p, z_cur);
                // Hard guarantee: fade strictly to zero before the bounding sphere surface so no circular clip ever shows!
                let r_bound = length(world - plume_c) / max(r_vol, 1e-4);
                let bound_fade = 1.0 - smoothstep(0.46, 0.94, r_bound);
                if (bound_fade <= 0.001) {
                    continue;
                }

                let rel = (world - site_p) / max(r_vol, 1e-4);
                let q_n = dot(rel, n_imp);
                let q_t = dot(rel, v_tan);
                let q_w = dot(rel, w_plane);

                // Contact shock-jetting sheet perpendicular to n_imp (turbulent streamers, never a circle).
                let r_perp = sqrt(q_t * q_t + q_w * q_w);
                let n_jet = fbm_vol(vec3<f32>(q_n, q_t, q_w) * 4.4 + seed_off - vec3<f32>(0.0, t * 0.65, 0.0));
                let jet_warp = q_n - 0.16 * r_perp * r_perp - 0.18 * (n_jet - 0.5);
                let jet_sheet = exp(-jet_warp * jet_warp * 42.0)
                    * smoothstep(0.05, 0.20, r_perp) * (1.0 - smoothstep(0.44, 0.86, r_perp))
                    * smoothstep(0.36, 0.84, n_jet) * jet_fade * bound_fade;

                // Asymmetric expanding pyroclastic plume + oblique tidal ribbon anchored at the limb.
                let swirl = obliq * (0.95 + 0.45 * min(t, 2.2)) / (0.36 + q_n * q_n + q_t * q_t);
                let cs = cos(swirl);
                let sn = sin(swirl);
                let an_x = (q_n - 0.24) * cs - q_t * sn;
                let an_y = ((q_n - 0.24) * sn + q_t * cs) / (1.0 + 0.42 * obliq * min(t, 2.0));
                let an_z = q_w * (1.55 + 0.65 * obliq);
                let q_aniso = vec3<f32>(an_x, an_y, an_z);
                let r_aniso = length(q_aniso);

                var dens_plume = 0.0;
                var ridged = 0.0;
                var billow = 0.0;
                if (r_aniso < 0.96) {
                    let flow_p = q_aniso * 3.8 + seed_off - safe_norm(q_aniso, n_imp) * (t * 0.52);
                    let warp = fbm_vol(flow_p);
                    let n_b = fbm_vol(flow_p * 2.15 + vec3<f32>(warp * 1.8, -warp * 1.4, warp * 1.1));
                    ridged = pow(clamp(1.0 - abs(n_b * 2.0 - 1.0), 0.0, 1.0), 2.3);
                    billow = smoothstep(0.28, 0.82, n_b);
                    let falloff = exp(-r_aniso * r_aniso * 3.4) * (1.0 - smoothstep(0.32, 0.92, r_aniso));
                    // Break silhouette into ragged wispy tendrils rather than a smooth ball.
                    let wisp_cut = smoothstep(0.16, 0.62, n_b * (1.15 - 0.45 * r_aniso));
                    dens_plume = falloff * wisp_cut * (0.18 + 1.25 * billow * billow + 0.75 * ridged) * env_fade * bound_fade;
                }

                let dens = dens_plume + jet_sheet * 1.25;
                if (dens < 0.002) {
                    continue;
                }

                // High-contrast volcanic/astrophysical temperature: white-hot core & thin shock veins,
                // surrounded by cooler, darker opaque silicate ash and sunlit steam tendrils.
                let cool_t = exp(-0.46 * t);
                let core_heat = exp(-r_aniso * r_aniso * 4.5);
                let local_temp = clamp(
                    (0.88 * core_heat + 0.34 * ridged) * cool_t + jet_sheet * 0.62,
                    0.0,
                    1.0,
                );
                let emit_mask = smoothstep(0.16, 0.42, local_temp);
                let emit_col = blackbody(local_temp) * emit_mask * (2.25 * exp(-0.34 * t) + 2.1 * jet_sheet);

                let sun_side = smoothstep(-0.55, 0.65, dot(safe_norm(world - plume_c, star_light), star_light));
                let dust_weight = smoothstep(0.10, 1.05, t) * (1.0 - 0.65 * emit_mask);
                let scatter_col = dust_albedo * vec3<f32>(1.55, 1.40, 1.24) * phase * (0.14 + 0.86 * sun_side) * dust_weight;

                let ds = dz / max(r_vol, 1e-4);
                // Strong dark silicate/soot opacity so outer billows look like dark turbulent rock-vapor clouds!
                let sigma_abs = dens * (0.75 + 2.25 * smoothstep(0.08, 0.85, t) * (1.0 - 0.55 * ice_f));
                let step_t = exp(-sigma_abs * ds);
                accum += transmittance * (emit_col + scatter_col) * dens * ds * 1.45;
                transmittance *= step_t;
                if (transmittance < 0.05) {
                    break;
                }
            }
        }
    }

    return vec4<f32>(accum, transmittance);
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) px: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = px.xy / movie.screen.xy;
    let d = (uv - movie.frame.xy) * movie.screen.xy * vec2<f32>(1.0, -1.0);
    let p = d / scale();
    let a = body(movie.a);
    let b = body(movie.b);
    let za = front(p, a);
    let zb = front(p, b);
    let z_surf = max(za, zb);
    var color: vec3<f32>;
    if (z_surf < -1e5) {
        color = sky(d / movie.screen.y) + halo(p, a, movie.mat_a.x);
        if (b.w > 0.0) { color += halo(p, b, movie.mat_b.x); }
    } else if (za > zb) {
        color = surface(p, a, movie.mat_a, b);
    } else {
        color = surface(p, b, movie.mat_b, a);
    }
    if (movie.burst.w >= 0.0) {
        let plume = impact_plume(p, z_surf, px.xy, a);
        color = color * plume.a + plume.rgb;
    }
    if (b.w > 0.0) { color += marker(p, a) + marker(p, b); }
    color *= 1.0 - 0.36 * smoothstep(0.40, 0.88, length(uv - 0.5));
    let mapped = agx_tonemap(color * 1.12);
    return vec4<f32>(encode(mapped), 1.0);
}

struct Spark {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) @interpolate(flat) color: vec3<f32>,
    @location(2) @interpolate(flat) alpha: f32,
    @location(3) @interpolate(flat) kind: f32,
}

@vertex
fn vs_spark(@builtin(vertex_index) i: u32, @builtin(instance_index) instance: u32) -> Spark {
    let key = vec3<f32>(f32(instance), movie.mat_a.w, 17.0);
    let h1 = hash31(key);
    let h2 = hash31(key + 5.3);
    let h3 = hash31(key + 11.7);
    let h4 = hash31(key + 19.1);
    let h5 = hash31(key + 41.3);
    let pop = hash31(key + 29.7);

    let strength = clamp(movie.jet.w, 0.18, 1.5);
    let obliq = clamp(movie.screen.w, 0.0, 1.0);
    let ice_f = clamp(0.5 * (movie.mat_a.y + movie.mat_b.y) * 2.2, 0.0, 1.0);
    let n_imp = safe_norm(movie.jet.xyz, vec3<f32>(1.0, 0.0, 0.0));
    let v_tan = safe_norm(vec3<f32>(0.0, 1.0, 0.0) - n_imp * n_imp.y, vec3<f32>(1.0, 0.0, 0.0));
    let w_plane = safe_norm(cross(n_imp, v_tan), vec3<f32>(0.0, 0.0, 1.0));

    let theta = 6.2831853 * h2;
    let t = max(0.0, movie.burst.w - 0.18 * h1 * h1);

    // Gaussian-like tapered spreads (sum of two uniforms - 1) eliminate hard angular cone edges.
    let g_a = h2 + h5 - 1.0;
    let g_b = h3 + h1 - 1.0;

    var dir: vec3<f32>;
    var speed: f32;
    var temp_init: f32;
    var cool_rate: f32;
    var radius_px: f32;
    var streak_gain: f32;
    var p_kind: f32; // 0 = hot jet/ember, 1 = rocky clump, 2 = sunlit dust/vapor puff
    var swirl_ang = 0.0;

    let speed_scale = 0.42 + 0.62 * strength;
    if (pop < 0.20) {
        // 1. Hypervelocity contact shock-jetting spray perpendicular to impact normal.
        let spread_n = g_b * 0.42 + 0.12;
        dir = safe_norm(v_tan * cos(theta) + w_plane * sin(theta) + n_imp * spread_n, v_tan);
        speed = (0.58 + 1.32 * pow(h4, 0.85)) * speed_scale;
        temp_init = 0.94 - 0.20 * h1;
        cool_rate = 0.90 + 0.55 * h3;
        radius_px = 0.72 + 1.35 * pow(h4, 2.6);
        streak_gain = 0.022;
        p_kind = 0.0;
    } else if (pop < 0.62) {
        // 2. 45-degree ballistic excavation curtain smoothly transitioning into an oblique downrange tidal arm.
        let cone_dir = safe_norm(
            n_imp * (0.68 + 0.24 * g_b) + (v_tan * cos(theta) + w_plane * sin(theta)) * 0.72,
            n_imp,
        );
        let shear_dir = safe_norm(
            v_tan * (0.72 + 0.28 * g_a) + n_imp * (0.42 + 0.68 * g_b) + w_plane * (g_a * 0.62),
            v_tan,
        );
        let shear_mix = smoothstep(0.22, 0.88, obliq);
        dir = safe_norm(mix(cone_dir, shear_dir, shear_mix), n_imp);
        speed = (0.22 + 0.86 * pow(h4, 1.35)) * speed_scale;
        // Angular deflection curves the oblique tidal ribbon around the remnant's gravity well.
        swirl_ang = obliq * (0.36 + 0.58 * (1.0 - h4)) * t;
        temp_init = 0.74 - 0.28 * h1;
        cool_rate = 0.42 + 0.40 * h3;
        radius_px = 0.85 + 2.15 * pow(h4, 3.2);
        streak_gain = 0.015;
        p_kind = select(0.0, 1.0, h4 > 0.72);
    } else if (pop < 0.78) {
        // 3. Slower, larger incandescent crust clumps / molten ejecta boulders.
        let z_s = h3 * 2.0 - 1.0;
        let sphere = vec3<f32>(vec2<f32>(cos(theta), sin(theta)) * sqrt(max(0.0, 1.0 - z_s * z_s)), z_s);
        dir = safe_norm(sphere * 0.78 + n_imp * 0.52 + v_tan * (0.48 * obliq), n_imp);
        speed = (0.14 + 0.52 * h4 * h4) * speed_scale;
        swirl_ang = obliq * 0.28 * t;
        temp_init = 0.66 - 0.24 * h1;
        cool_rate = 0.26 + 0.26 * h3;
        radius_px = 1.45 + 2.85 * pow(h4, 2.3);
        streak_gain = 0.008;
        p_kind = 1.0;
    } else {
        // 4. Soft sunlit silicate/ice vapor & ash dust puffs giving volumetric scale around debris.
        let z_s = h3 * 2.0 - 1.0;
        let sphere = vec3<f32>(vec2<f32>(cos(theta), sin(theta)) * sqrt(max(0.0, 1.0 - z_s * z_s)), z_s);
        dir = safe_norm(sphere * 0.72 + n_imp * 0.48 + v_tan * (0.55 * obliq), n_imp);
        speed = (0.18 + 0.70 * h4) * speed_scale;
        swirl_ang = obliq * 0.34 * t;
        temp_init = 0.36 * exp(-0.45 * h1);
        cool_rate = 0.78 + 0.50 * h3;
        radius_px = 3.2 + 6.8 * h4 * speed_scale;
        streak_gain = 0.004;
        p_kind = 2.0;
    }

    // Curved ballistic trajectory under central gravity toward remnant A (plus spiral shear for oblique hits).
    let start_off = (n_imp * 0.04 + v_tan * g_a * 0.08 + w_plane * g_b * 0.06) * max(movie.a.w, 0.35);
    let r0 = movie.burst.xyz + start_off - movie.a.xyz;
    var rel = r0 + dir * (speed * t);
    let r_mid = max(length(rel), max(movie.a.w * 0.85, 0.25));
    let grav_pull = -safe_norm(rel, n_imp) * (0.24 * max(movie.a.w, 0.4) * t * t / (0.45 + r_mid * r_mid));
    rel += grav_pull;
    // Apply smooth orbital shear curvature in the (n_imp, v_tan) encounter plane.
    if (swirl_ang > 0.001) {
        let c_n = dot(rel, n_imp);
        let c_t = dot(rel, v_tan);
        let c_w = dot(rel, w_plane);
        let rot2 = rotate(vec2<f32>(c_n, c_t), swirl_ang);
        rel = n_imp * rot2.x + v_tan * rot2.y + w_plane * c_w;
    }
    let world = movie.a.xyz + rel;
    let pos = project(world);
    let a = body(movie.a);
    let b = body(movie.b);
    let occluded = max(front(pos.xy, a), front(pos.xy, b)) > pos.z;

    let vel_local = dir * speed + grav_pull * (2.0 / max(t, 0.05));
    let motion = project(vel_local).xy;
    let axis = motion / max(length(motion), 0.001);
    let corner = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0), vec2<f32>(1.0, -1.0), vec2<f32>(-1.0, 1.0),
        vec2<f32>(-1.0, 1.0), vec2<f32>(1.0, -1.0), vec2<f32>(1.0, 1.0),
    )[i];
    let local = axis * corner.x * (radius_px + streak_gain * length(motion) * scale())
        + vec2<f32>(-axis.y, axis.x) * corner.y * radius_px;
    let uv = movie.frame.xy + (pos.xy * scale() + local) * vec2<f32>(1.0, -1.0) / movie.screen.xy;

    let temp_now = clamp(temp_init * exp(-t * cool_rate), 0.0, 1.0);
    let life = smoothstep(0.0, 0.06, t) * exp(-t * select(0.46, 0.28, p_kind > 0.5));
    let star_light = normalize(vec3<f32>(-0.85, 0.51, 0.26));
    let sun_lit = 0.22 + 0.78 * clamp(dot(safe_norm(pos - a.xyz, star_light), star_light) * 0.5 + 0.5, 0.0, 1.0);
    let rock_dust = mix(vec3<f32>(0.42, 0.30, 0.23), vec3<f32>(0.68, 0.80, 0.94), ice_f) * sun_lit;
    let emit_w = smoothstep(0.12, 0.38, temp_now);
    let hdr_col = mix(rock_dust * 0.82, blackbody(temp_now) * (0.85 + 0.65 * strength), emit_w);
    let mapped_col = agx_tonemap(hdr_col * 1.08);

    // Scale active particle density with impact strength and fade smoothly near the plume core
    // so tiny impactors don't over-stack particles into a solid glowing wedge.
    let active_frac = clamp(0.32 + 0.68 * strength, 0.34, 1.0);
    let core_sep = 0.35 + 0.65 * smoothstep(0.06, 0.34, length(world - movie.burst.xyz) / max(movie.a.w, 0.35));
    var alpha = 0.0;
    if (!occluded && movie.burst.w >= 0.0 && h5 < active_frac) {
        if (p_kind > 1.5) {
            alpha = life * core_sep * (0.055 + 0.095 * h2);
        } else if (p_kind > 0.5) {
            alpha = life * core_sep * (0.36 + 0.32 * (1.0 - emit_w * 0.45));
        } else {
            alpha = life * core_sep * (0.20 + 0.42 * emit_w);
        }
    }
    return Spark(
        vec4<f32>(uv * vec2<f32>(2.0, -2.0) + vec2<f32>(-1.0, 1.0), 0.0, 1.0),
        corner,
        mapped_col,
        alpha,
        p_kind,
    );
}

@fragment
fn fs_spark(in: Spark) -> @location(0) vec4<f32> {
    let r2 = dot(in.uv, in.uv);
    if (r2 >= 1.0 || in.alpha <= 0.001) {
        discard;
    }
    var mask: f32;
    var premul_alpha: f32;
    if (in.kind > 1.5) {
        // Soft wispy sunlit dust/vapor puff.
        let s = 1.0 - r2;
        mask = s * s;
        premul_alpha = in.alpha * mask;
    } else if (in.kind > 0.5) {
        // Crisp molten rock clump with slight irregular crust edge.
        let edge = 1.0 - smoothstep(0.45, 0.96, sqrt(r2));
        mask = edge;
        premul_alpha = in.alpha * edge;
    } else {
        // Sharp incandescent spark core + tight falloff; balanced premultiplied opacity prevents yellow blowout.
        let core = exp(-r2 * 5.8);
        mask = core;
        premul_alpha = in.alpha * core * 0.62;
    }
    let out_rgb = encode(in.color) * (in.alpha * mask);
    return vec4<f32>(out_rgb, premul_alpha);
}
