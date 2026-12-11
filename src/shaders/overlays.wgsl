// 3D scientific observatory overlays (orbits ON by default; snow line & habitable zone opt-in):
// tapered 220° orbital wakes, water snow line ring, habitable zone band, and selected reticle.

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
    star_pos_rad: array<vec4<f32>, 3>,
    star_col_lum: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;

struct VertexIn {
    @location(0) pos: vec3<f32>,
    @location(1) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) color: vec4<f32>,
};

@vertex
fn vs_main(in: VertexIn) -> VsOut {
    var out: VsOut;
    out.clip_pos = scene.view_proj * vec4<f32>(in.pos, 1.0);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    return in.color;
}
