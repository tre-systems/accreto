// Instanced HDR particle renderer for the GPU-simulated protoplanetary dust,
// pebbles, icy grains, Asteroid/Kuiper belt bodies, and giant-impact magma ejecta.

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
    var quad = array<vec2<f32>, 6>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(1.0, 1.0),
        vec2<f32>(-1.0, 1.0),
    );
    let corner = quad[vi];
    let p = particles[ii];
    let world_pos = p.pos_temp.xyz;
    let heat = p.pos_temp.w;
    let comp = p.props.x;
    let bright = p.props.z;
    let gas = scene.time_and_disk.z;

    let dist_cam = max(length(world_pos - scene.camera_pos.xyz), 0.35);
    // Crisp, tiny dust/pebble grains that scale gently with camera distance so dense disks stay sharp
    let base_size = p.vel_size.w * (0.48 + 0.016 * dist_cam);
    let size = select(base_size, base_size * 1.85, comp > 1.5);

    let offset = (scene.camera_right.xyz * corner.x + scene.camera_up.xyz * corner.y) * size;
    let clip = scene.view_proj * vec4<f32>(world_pos + offset, 1.0);

    // Physical composition + thermal coloring
    let rock_col = vec3<f32>(0.96, 0.56, 0.28);
    let hot_rock_col = vec3<f32>(1.55, 1.15, 0.65);
    let ice_col = vec3<f32>(0.42, 0.78, 1.18);
    let ejecta_col = vec3<f32>(2.40, 1.05, 0.30);

    var col: vec3<f32>;
    if (comp > 1.5) {
        col = mix(vec3<f32>(1.2, 0.42, 0.14), ejecta_col, clamp(heat, 0.0, 1.0));
    } else {
        let base_c = mix(rock_col, ice_col, clamp(comp, 0.0, 1.0));
        col = mix(base_c, hot_rock_col, clamp(heat * 0.78, 0.0, 0.9));
    }

    // Subtle illumination falloff with distance from the star (keeps inner disk vivid & outer belts visible)
    let r_star = max(length(world_pos), 0.25);
    let illum = clamp(2.15 / pow(r_star, 0.46), 0.32, 2.2);
    // Slightly dim gas-era dust when dense volumetric nebula is active so particles sparkle cleanly over it
    let density_balance = mix(0.24, 0.16, gas);
    let intensity = bright * illum * select(density_balance, 0.72, comp > 1.5);

    var out: VsOut;
    out.clip_pos = clip;
    out.uv = corner;
    out.color = col * intensity;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let r2 = dot(in.uv, in.uv);
    if (r2 > 1.0) {
        discard;
    }
    let falloff = exp(-r2 * 4.2) * (1.0 - r2);
    return vec4<f32>(in.color * falloff, 1.0);
}
