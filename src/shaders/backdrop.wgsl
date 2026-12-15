// Project the starfield and sample the precomputed Milky Way.

@group(0) @binding(1) var mw_lut: texture_2d<f32>;
@group(0) @binding(2) var mw_samp: sampler;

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
    out.pos = vec4<f32>(p, 0.9999, 1.0);
    out.ndc = p;
    return out;
}

fn hash23(p: vec2<f32>) -> vec3<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

fn fbm(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 4; i = i + 1) {
        sum += amp * noise3(p);
        p = p * 2.03 + vec3<f32>(11.7, 5.3, 19.1);
        amp *= 0.5;
    }
    return sum;
}

// Octahedral sphere mapping avoids cubic-voxel star clipping & seams at any view angle!
fn oct_encode(d: vec3<f32>) -> vec2<f32> {
    let l1 = abs(d.x) + abs(d.y) + abs(d.z);
    var p = d.xy / max(l1, 1e-5);
    if (d.z < 0.0) {
        let sx = select(-1.0, 1.0, p.x >= 0.0);
        let sy = select(-1.0, 1.0, p.y >= 0.0);
        p = (1.0 - abs(p.yx)) * vec2<f32>(sx, sy);
    }
    return p;
}

// Realistic HR-diagram spectral tint (B/A sapphire-white, F/G crisp ivory, K golden, M warm amber)
fn star_spectral_tint(u: f32) -> vec3<f32> {
    if (u < 0.18) {
        return mix(vec3<f32>(0.54, 0.74, 1.05), vec3<f32>(0.84, 0.92, 1.04), u / 0.18);
    }
    if (u < 0.55) {
        return mix(vec3<f32>(0.90, 0.94, 1.02), vec3<f32>(1.00, 0.94, 0.84), (u - 0.18) / 0.37);
    }
    if (u < 0.84) {
        return mix(vec3<f32>(1.00, 0.90, 0.74), vec3<f32>(1.02, 0.74, 0.46), (u - 0.55) / 0.29);
    }
    return mix(vec3<f32>(1.02, 0.70, 0.42), vec3<f32>(0.98, 0.52, 0.32), (u - 0.84) / 0.16);
}

fn star_layer_oct(uv: vec2<f32>, pixel: f32, scale: f32, density_cut: f32, boost: f32) -> vec3<f32> {
    let p = uv * scale;
    let cell = floor(p);
    let f = fract(p) - 0.5;
    let rnd = hash23(cell);
    if (rnd.x < density_cut) {
        return vec3<f32>(0.0);
    }
    let offset = (rnd.yz - 0.5) * 0.66;
    let d = length(f - offset);
    // Convolve a subpixel core with the pixel footprint, preserving its
    // integrated brightness as it moves between neighbouring pixels.
    let radius = mix(0.018, 0.068, pow(rnd.y, 3.4));
    let width2 = radius * radius * 0.22;
    let filtered = width2 + (pixel * scale) * (pixel * scale) / 6.0;
    let core = exp(-d * d / filtered) * (width2 / filtered);
    let halo = exp(-d * 24.0) * 0.14 * (1.0 - smoothstep(0.06, 0.16, d)) * pow(rnd.z, 2.0);
    let mag = pow(rnd.z, 3.8) * boost;
    let tint = star_spectral_tint(fract(rnd.y * 1.73 + rnd.x * 0.61));
    return tint * (core + halo) * mag;
}

// One-shot startup baker: renders the static Barnard-rifted Milky Way band into a 512x256
// Rgba16Float equirectangular LUT (rgb = linear glow, a = unoccluded band mask for micro-stars).
// Eliminates ~135M 3D value-noise hashes per frame during live rendering!
@fragment
fn fs_bake_mw(in: VsOut) -> @location(0) vec4<f32> {
    let u = in.ndc.x * 0.5 + 0.5;
    let v = 0.5 - in.ndc.y * 0.5;
    let phi = (u - 0.5) * 6.2831853;
    let lat = (0.5 - v) * 3.14159265;
    let cl = cos(lat);
    let dir = vec3<f32>(cl * cos(phi), sin(lat), cl * sin(phi));

    let gal_plane = abs(dot(dir, normalize(vec3<f32>(0.24, 0.91, -0.34))));
    let band = exp(-gal_plane * 6.4);
    if (band <= 0.015) {
        return vec4<f32>(0.0);
    }
    let cloud = fbm(dir * 3.8 + vec3<f32>(1.4, -0.7, 2.3));
    let rift_a = fbm(dir * 7.6 + vec3<f32>(4.1, 2.0, -3.2));
    let rift_b = fbm(dir * 14.2 - vec3<f32>(2.3, 5.1, 1.9));
    let dust_lane = smoothstep(0.32, 0.68, rift_a * 0.72 + rift_b * 0.28);
    let mw_glow = vec3<f32>(0.0022, 0.0034, 0.0068) * band * cloud * (1.0 - 0.86 * dust_lane);
    let warm_core = vec3<f32>(0.0034, 0.0021, 0.0014) * band * pow(cloud, 2.5) * (1.0 - 0.88 * dust_lane);
    let dust_star_w = band * (1.0 - 0.72 * dust_lane);
    return vec4<f32>(mw_glow + warm_core, dust_star_w);
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    // Construct directions without subtracting the camera translation at the far plane.
    let slope = in.ndc * scene.viewport.zw;
    let dir = normalize(scene.camera_forward.xyz
        + scene.camera_right.xyz * slope.x + scene.camera_up.xyz * slope.y);

    // True deep obsidian void (stays ~3-8/255 in sRGB after AgX — pure space photography contrast!)
    var col = vec3<f32>(0.00022, 0.00034, 0.00072);

    // Pre-baked Barnard-rifted Milky Way LUT (1 bilinear fetch with explicit mip 0 -> zero longitude seam!)
    let u_eq = atan2(dir.z, dir.x) * 0.15915494 + 0.5;
    let v_eq = 0.5 - asin(clamp(dir.y, -1.0, 1.0)) * 0.31830989;
    let mw = textureSampleLevel(mw_lut, mw_samp, vec2<f32>(u_eq, v_eq), 0.0);
    col += mw.rgb;

    let oct_uv = oct_encode(dir);
    let pixel = min(max(length(dpdx(oct_uv)), length(dpdy(oct_uv))), 0.01);
    // Fine unresolved Milky Way stellar dust layer on desktop tier (skipped on compact tablet GPUs)
    if (scene.camera_forward.w < 0.5 && mw.a > 0.08) {
        col += star_layer_oct(oct_uv + vec2<f32>(5.7, 13.4), pixel, 260.0, 0.925, 0.34 * mw.a);
    }

    // Crisp multi-scale octahedral starfield (fine background stars + rare spectral hero stars)
    col += star_layer_oct(oct_uv, pixel, 175.0, 0.955, 0.88);
    col += star_layer_oct(oct_uv + vec2<f32>(17.3, 9.1), pixel, 84.0, 0.985, 1.75);

    return vec4<f32>(col, 1.0);
}
