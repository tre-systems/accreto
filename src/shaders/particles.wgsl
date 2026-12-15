// Galacto-grade HDR particle swarm & Planckian blackbody giant-impact ejecta renderer:
// - 3-vertex circumscribed triangle billboards (50% fewer vertex invocations than quads!)
// - Frustum & behind-camera vertex culling + screen-stabilized minimum pixel radius
// - True Planckian blackbody color ramp for rocky magma vs icy steam giant-impact debris
// - Velocity-aligned micro-streaking for incandescent ballistic impact sparks
// - Analytic edge-on midplane dust-lane extinction so JWST/HH 30 dark lanes cut crisply through the swarm!

struct SceneUniforms {
    view_proj: mat4x4<f32>,
    viewport: vec4<f32>, // size in pixels, half-frustum tangents
    camera_pos: vec4<f32>,
    eye_from_focus: vec4<f32>,
    camera_right: vec4<f32>,
    camera_up: vec4<f32>,
    camera_forward: vec4<f32>,
    time_and_disk: vec4<f32>,
    star_color_rad: vec4<f32>,
    star_and_hz: vec4<f32>,
    flags: vec4<f32>,
    star_pos_rad: array<vec4<f32>, 3>,
    star_col_lum: array<vec4<f32>, 3>,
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
    @location(1) @interpolate(flat) color: vec3<f32>,
    @location(2) @interpolate(flat) core_gain: f32,
};

// Analytic Planckian blackbody ramp for hot silicate impact plasma -> molten gold -> crimson ember -> dark ash
fn impact_blackbody(t_norm: f32) -> vec3<f32> {
    let t = clamp(t_norm, 0.0, 1.0);
    let c0 = vec3<f32>(0.24, 0.06, 0.02);
    let c1 = vec3<f32>(1.65, 0.28, 0.04);
    let c2 = vec3<f32>(2.45, 1.24, 0.34);
    let c3 = vec3<f32>(2.65, 2.80, 3.35);
    if (t < 0.33) {
        return mix(c0, c1, t / 0.33);
    }
    if (t < 0.72) {
        return mix(c1, c2, (t - 0.33) / 0.39);
    }
    return mix(c2, c3, (t - 0.72) / 0.28);
}

@vertex
fn vs_main(
    @builtin(vertex_index) vi: u32,
    @builtin(instance_index) ii: u32,
) -> VsOut {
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

    let is_ejecta = comp > 1.5;
    let hot = select(0.0, smoothstep(0.06, 0.32, heat), is_ejecta);
    // Keep nearby debris in scale when the camera moves in to follow a planet.
    let focus = clamp(scene.camera_pos.w, 0.0, 1.0);
    // Keep a few large fragments visible without letting an entire
    // workgroup of overlapping luminous streaks wash out the inner disk.
    let fragment = smoothstep(0.82, 1.0, fract(19.73 * p.props.w));
    let spark_limit = mix(0.0031 + 0.0048 * fragment, 0.0030, focus);
    let world_size = p.vel_size.w * mix(mix(0.44, 0.54, gas), 1.38, hot);
    let min_world = clip_center.w * mix(0.0017, 0.0020, hot);
    // Crisp sub-pixel pinpoint cosmic grains & asteroid belts (tighter in cleared systems!)
    let max_world = clip_center.w * mix(mix(0.0026, 0.0032, gas), spark_limit, hot);
    var size = clamp(max(world_size, min_world), min_world, max_world);
    let area_comp = clamp(world_size / size, 0.34, 1.0);
    let near_lens_fade = mix(smoothstep(0.18, 0.85, clip_center.w), mix(1.0, smoothstep(0.06, 0.38, clip_center.w), focus), hot);

    // Subtle velocity-aligned micro-streaking for blazing hot impact ejecta sparks (capped in screen space!)
    var basis_r = scene.camera_right.xyz;
    var basis_u = scene.camera_up.xyz;
    var sx = 1.0;
    var sy = 1.0;
    if (is_ejecta && heat > 0.15) {
        let vel = p.vel_size.xyz;
        let vx = dot(vel, scene.camera_right.xyz);
        let vy = dot(vel, scene.camera_up.xyz);
        let vlen = sqrt(vx * vx + vy * vy);
        if (vlen > 0.04) {
            let dir2 = vec2<f32>(vx, vy) / vlen;
            basis_r = scene.camera_right.xyz * dir2.x + scene.camera_up.xyz * dir2.y;
            basis_u = -scene.camera_right.xyz * dir2.y + scene.camera_up.xyz * dir2.x;
            sx = 1.0 + (0.65 + fragment) * smoothstep(0.15, 0.99, heat) * smoothstep(0.04, 0.38, vlen);
            sy = 1.0 - 0.22 * smoothstep(0.15, 0.75, heat);
            size = min(size, clip_center.w * (1.28 * spark_limit) / sx);
        }
    }

    let offset = (basis_r * (corner.x * sx) + basis_u * (corner.y * sy)) * size;
    let clip = clip_center + scene.view_proj * vec4<f32>(offset, 0.0);

    // Scientifically grounded dust & asteroid-belt palette harmonized to host star spectral color
    let star_tint = mix(vec3<f32>(1.0), scene.star_color_rad.rgb, 0.52);
    let rock_col = mix(vec3<f32>(0.76, 0.64, 0.52), vec3<f32>(1.10, 0.62, 0.26), gas) * star_tint;
    let frost_mid = vec3<f32>(0.88, 0.80, 0.68) * star_tint;
    let hot_rock_col = vec3<f32>(1.38, 0.90, 0.44);
    let ice_col = mix(vec3<f32>(0.62, 0.78, 0.98), vec3<f32>(0.48, 0.76, 1.24), gas) * star_tint;

    var col: vec3<f32>;
    if (is_ejecta) {
        let ice_f = clamp(comp - 2.0, 0.0, 1.0);
        let t_bb = clamp(heat * 0.5, 0.0, 1.0);
        let dust = mix(rock_col, ice_col, ice_f) * 0.58;
        col = mix(dust, impact_blackbody(t_bb), smoothstep(0.04, 0.16, t_bb));
    } else {
        let c_t = clamp(comp, 0.0, 1.0);
        let base_c = select(
            mix(frost_mid, ice_col, (c_t - 0.5) * 2.0),
            mix(rock_col, frost_mid, c_t * 2.0),
            c_t < 0.5,
        );
        col = mix(base_c, hot_rock_col, clamp(heat * 0.68, 0.0, 0.85));
    }

    // Dual-lobe Mie forward-scatter gleam + subtle opposition backscatter + analytic HH 30 dark dust-lane extinction!
    let view_ray = normalize(world_pos - scene.camera_pos.xyz);
    let r_star = max(length(world_pos), 0.18);
    let cos_phase = dot(world_pos / r_star, -view_ray);
    let fwd_glint = 0.58 + 0.68 * pow(max(cos_phase, 0.0), 2.4) + 0.24 * pow(max(-cos_phase, 0.0), 3.0);
    let illum = clamp(1.68 / pow(r_star + 0.14, 0.42), 0.28, 1.42);
    let r_sub = max(scene.camera_right.w, max(scene.flags.y * 1.5, 0.04));
    let sub_fade = select(1.0, smoothstep(r_sub * 0.58, r_sub * 1.45, r_star), gas > 0.02 && !is_ejecta);

    var lane_atten = 1.0;
    if (gas > 0.02 && hot < 1.0 && scene.flags.x > 0.5) {
        let view_edge = 1.0 - abs(scene.camera_forward.y);
        let h_p = 0.056 * pow(r_star, 1.22);
        let height = world_pos.y / max(h_p, 0.02);
        let y_mid = exp(-0.5 * height * height);
        // Attenuate the ENTIRE self-shadowed midplane (including front rim!) for crisp JWST HH 30 dark lanes
        lane_atten = mix(exp(-gas * view_edge * view_edge * 3.8 * y_mid), 1.0, hot);
    }

    // Reduce crowding around the tracked planet. Leave fresh ejecta visible.
    let visible_dust = mix(1.0, 0.34, focus) * select(1.0, 0.16, scene.flags.x > 1.5);
    let density_balance = mix(0.28, 0.17, gas) * visible_dust;
    let ejecta_gain = mix(0.12, 0.64, fragment) * mix(0.68, 1.0, smoothstep(0.12, 0.52, heat));
    let intensity = bright * illum * fwd_glint * area_comp * lane_atten * near_lens_fade * sub_fade * mix(density_balance, ejecta_gain, hot);

    var out: VsOut;
    out.clip_pos = clip;
    out.uv = corner;
    out.color = col * intensity;
    // Gaussian core in particle coordinates, broadened by one pixel.
    let pixel = 2.0 * scene.viewport.w * clip_center.w / (scene.viewport.y * size);
    out.core_gain = 1.0 / (1.0 + (34.0 / 6.0) * pixel * pixel);
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let d2 = dot(in.uv, in.uv);
    if (d2 > 1.0) {
        discard;
    }
    let d = sqrt(d2);
    let core = in.core_gain * exp(-d2 * 34.0 * in.core_gain);
    let halo = pow(1.0 - d, 3.2) * 0.24;
    return vec4<f32>(in.color * (core + halo), 0.0);
}
