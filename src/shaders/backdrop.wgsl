// Procedural deep-space observatory starfield + subtle dark molecular-cloud nebula backdrop.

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

fn hash33(p: vec3<f32>) -> vec3<f32> {
    var q = fract(p * vec3<f32>(0.1031, 0.1030, 0.0973));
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

    let nx00 = mix(n000, n100, u.x);
    let nx10 = mix(n010, n110, u.x);
    let nx01 = mix(n001, n101, u.x);
    let nx11 = mix(n011, n111, u.x);
    let nxy0 = mix(nx00, nx10, u.y);
    let nxy1 = mix(nx01, nx11, u.y);
    return mix(nxy0, nxy1, u.z);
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

fn star_layer(dir: vec3<f32>, scale: f32, density_cut: f32) -> vec3<f32> {
    let p = dir * scale;
    let cell = floor(p);
    let f = fract(p) - 0.5;
    let rnd = hash33(cell);
    if (rnd.x < density_cut) {
        return vec3<f32>(0.0);
    }
    let offset = (rnd - 0.5) * 0.65;
    let d = length(f - offset);
    let radius = mix(0.015, 0.058, pow(rnd.y, 2.6));
    let core = smoothstep(radius, 0.0, d);
    let halo = exp(-d * 18.0) * 0.25;
    let intensity = (core * core + halo) * mix(0.22, 1.25, pow(rnd.z, 3.0));

    // Realistic stellar color tint (O/B blue-white -> G warm white -> K/M amber)
    let tint = mix(
        vec3<f32>(0.68, 0.82, 1.0),
        vec3<f32>(1.0, 0.78, 0.55),
        rnd.y,
    );
    return tint * intensity;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let far_clip = scene.inv_view_proj * vec4<f32>(in.ndc, 1.0, 1.0);
    let world_far = far_clip.xyz / far_clip.w;
    let dir = normalize(world_far - scene.camera_pos.xyz);

    // Subtle deep-space obsidian-navy base
    var col = vec3<f32>(0.0022, 0.0032, 0.0062);

    // Tilted galactic Milky Way dust band + faint parent molecular cloud glow
    let gal_plane = abs(dot(dir, normalize(vec3<f32>(0.24, 0.91, -0.34))));
    let band = exp(-gal_plane * 5.2);
    let cloud = fbm(dir * 3.8 + vec3<f32>(1.4, -0.7, 2.3));
    let dust_lane = smoothstep(0.38, 0.72, fbm(dir * 7.5 + vec3<f32>(4.1, 2.0, -3.2)));

    let mw_glow = vec3<f32>(0.014, 0.022, 0.042) * band * cloud * (1.0 - 0.55 * dust_lane);
    let warm_neb = vec3<f32>(0.024, 0.014, 0.012) * band * pow(cloud, 2.2) * (0.4 + 0.6 * scene.time_and_disk.z);
    col += mw_glow + warm_neb;

    // Two crisp starfield scales
    col += star_layer(dir, 145.0, 0.968);
    col += star_layer(dir, 285.0, 0.978) * 0.65;

    return vec4<f32>(col, 1.0);
}
