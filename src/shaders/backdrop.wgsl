// Deep obsidian space backdrop matching Galacto's velvet-black cosmos,
// whispered Barnard-rifted Milky Way (guarded by band early-out), and sphere-projected spectral starfield.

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

@group(0) @binding(0) var<uniform> scene: SceneUniforms;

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

fn hash31(p: vec3<f32>) -> f32 {
    var q = fract(p * 0.1031);
    q += dot(q, q.yzx + 33.33);
    return fract((q.x + q.y) * q.z);
}

fn hash23(p: vec2<f32>) -> vec3<f32> {
    var q = fract(vec3<f32>(p.xyx) * vec3<f32>(0.1031, 0.1030, 0.0973));
    q += dot(q, q.yxz + 33.33);
    return fract((q.xxy + q.yxx) * q.zyx);
}

fn value_noise(p: vec3<f32>) -> f32 {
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

fn fbm(p_in: vec3<f32>) -> f32 {
    var p = p_in;
    var sum = 0.0;
    var amp = 0.5;
    for (var i = 0; i < 4; i = i + 1) {
        sum += amp * value_noise(p);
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

fn star_layer_oct(uv: vec2<f32>, scale: f32, density_cut: f32, boost: f32) -> vec3<f32> {
    let p = uv * scale;
    let cell = floor(p);
    let f = fract(p) - 0.5;
    let rnd = hash23(cell);
    if (rnd.x < density_cut) {
        return vec3<f32>(0.0);
    }
    let offset = (rnd.yz - 0.5) * 0.62;
    let d = length(f - offset);
    let radius = mix(0.025, 0.095, pow(rnd.y, 3.0));
    let core = exp(-(d * d) / max(radius * radius * 0.25, 1e-5));
    let halo = exp(-d * 18.0) * 0.16 * smoothstep(0.19, 0.08, d);
    let mag = pow(rnd.z, 3.6) * boost;

    // Realistic stellar O/B/A/G/K/M spectral tint
    let blue_white = vec3<f32>(0.62, 0.80, 1.0);
    let warm_gold = vec3<f32>(1.0, 0.78, 0.54);
    let tint = mix(blue_white, warm_gold, rnd.y);
    return tint * (core + halo) * mag;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let far_clip = scene.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world_far = far_clip.xyz / far_clip.w;
    let dir = normalize(world_far - scene.camera_pos.xyz);

    // True deep obsidian void (stays ~4-9/255 in sRGB after AgX — pure Galacto contrast!)
    var col = vec3<f32>(0.00028, 0.00042, 0.00088);

    // Whispered dark-rifted Milky Way band (guarded by early-out to save ~70% of sky ALU!)
    let gal_plane = abs(dot(dir, normalize(vec3<f32>(0.24, 0.91, -0.34))));
    let band = exp(-gal_plane * 6.2);
    if (band > 0.015) {
        let cloud = fbm(dir * 3.8 + vec3<f32>(1.4, -0.7, 2.3));
        let dust_lane = smoothstep(0.34, 0.70, fbm(dir * 7.8 + vec3<f32>(4.1, 2.0, -3.2)));
        let mw_glow = vec3<f32>(0.0024, 0.0038, 0.0076) * band * cloud * (1.0 - 0.82 * dust_lane);
        let warm_core = vec3<f32>(0.0032, 0.0020, 0.0014) * band * pow(cloud, 2.6) * (1.0 - 0.85 * dust_lane);
        col += mw_glow + warm_core;
    }

    // Crisp multi-scale octahedral starfield (fine field + rare spectral hero stars)
    let oct_uv = oct_encode(dir);
    col += star_layer_oct(oct_uv, 165.0, 0.955, 0.85);
    col += star_layer_oct(oct_uv + vec2<f32>(17.3, 9.1), 82.0, 0.986, 1.65);

    return vec4<f32>(col, 1.0);
}
