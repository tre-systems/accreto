// Galacto-grade HDR particle swarm renderer:
// - 3-vertex circumscribed triangle billboards (50% fewer vertex invocations than quads!)
// - Frustum & behind-camera vertex culling
// - Screen-stabilized minimum pixel radius + brightness conservation
// - Dual-zone diamond pinpoint core + soft airy halo + Henyey-Greenstein forward glint

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    inv_view_proj: mat4x4<f32>,
    camera_pos: vec4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    camera_forward: vec4<f32>,
    time_and_disk: vec4<f32>,
    star_color_rad: vec4<f32>,
    star_and_hz: vec4<f32>,
    flags: vec4<f32>,
};

struct Particle {
    pos_temp: vec4<f32>,
    vel_size: vec4<f32>,
    props: vec4<f32>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
@group(0) @binding(1) var<storage, read> particles: array<Particle>;

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) color: vec3<f32>,
};

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
) -> VsOut {
    // Circumscribed equilateral triangle covering the unit disk [-1, 1]^2 cleanly with 3 vertices
    var tri = array<vec2<f32>, 3>(
        vec2<f32>(-1.7320508, -1.0),
        vec2<f32>(1.7320508, -1.0),
        vec2<f32>(0.0, 2.0),
    );
    let corner = tri[vi];
    let p = particles[ii];
    let world_pos = p.pos_temp.xyz;
    let heat = p.pos_temp.w;
    let comp = p.props.x;
    let bright = p.props.z;
    let gas = scene.time_and_disk.z;

    let clip_center = scene.view_proj * vec4<f32>(world_pos, 1.0);
    // Reject behind-camera or far off-frustum particles early
    if (clip_center.w <= 0.06
        || abs(clip_center.x) > clip_center.w * 1.18
        || abs(clip_center.y) > clip_center.w * 1.18)
    {
        var culled: VsOut;
        culled.clip_pos = vec4<f32>(0.0, 0.0, 2.0, 1.0);
        culled.uv = vec2<f32>(2.0);
        culled.color = vec3<f32>(0.0);
        return culled;
    }

    // Screen-stabilized minimum angular size (~1.5 px floor) prevents sub-pixel temporal shimmer
    let world_size = p.vel_size.w * select(0.55, 1.48, comp > 1.5);
    let min_world = clip_center.w * 0.0021;
    let max_world = clip_center.w * 0.018;
    let size = clamp(max(world_size, min_world), min_world, max_world);
    let area_comp = clamp(world_size / size, 0.34, 1.0);

    let offset = (scene.camera_right.xyz * corner.x + scene.camera_up.xyz * corner.y) * size;
    let clip = scene.view_proj * vec4<f32>(world_pos + offset, 1.0);

    // Galacto jewel-tone palette: warm gold silicates, icy sapphire outer grains, blazing magma ejecta
    let rock_col = vec3<f32>(1.16, 0.64, 0.24);
    let hot_rock_col = vec3<f32>(1.65, 1.24, 0.68);
    let ice_col = vec3<f32>(0.42, 0.78, 1.32);
    let ejecta_col = vec3<f32>(2.65, 1.12, 0.30);

    var col: vec3<f32>;
    if (comp > 1.5) {
        col = mix(vec3<f32>(1.35, 0.44, 0.14), ejecta_col, clamp(heat, 0.0, 1.0));
    } else {
        let base_c = mix(rock_col, ice_col, clamp(comp, 0.0, 1.0));
        col = mix(base_c, hot_rock_col, clamp(heat * 0.72, 0.0, 0.88));
    }

    // Subtle Henyey-Greenstein forward-scatter glint matching nebula_disk.wgsl
    let view_ray = normalize(world_pos - scene.camera_pos.xyz);
    let r_star = max(length(world_pos), 0.18);
    let fwd_glint = 0.64 + 0.62 * pow(max(dot(world_pos / r_star, -view_ray), 0.0), 2.2);
    let illum = clamp(1.95 / pow(r_star, 0.42), 0.30, 2.0);

    // Harmonize density with volumetric nebula during gas-rich epochs, sparkle crisply post-gas
    let density_balance = mix(0.28, 0.17, gas);
    let intensity = bright * illum * fwd_glint * area_comp * select(density_balance, 0.85, comp > 1.5);

    var out: VsOut;
    out.clip_pos = clip;
    out.uv = corner;
    out.color = col * intensity;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let d2 = dot(in.uv, in.uv);
    if (d2 > 1.0) {
        discard;
    }
    let d = sqrt(d2);
    // Galacto-style crystalline pinpoint diamond core + soft airy halo!
    let core = exp(-d2 * 26.0);
    let halo = pow(1.0 - d, 2.8) * 0.30;
    return vec4<f32>(in.color * (core + halo), 0.0);
}
