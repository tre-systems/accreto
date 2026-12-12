// 3D scientific observatory overlays (orbits ON by default; snow line & habitable zone opt-in):
// tapered 225° orbital wakes, water snow line ring, habitable zone boundaries, and selected reticle.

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

@group(0) @binding(0) var<uniform> scene: SceneUniforms;

struct VertexIn {
    @location(0) start: vec3<f32>,
    @location(1) end: vec3<f32>,
    @location(2) color: vec4<f32>,
};

struct VsOut {
    @builtin(position) clip_pos: vec4<f32>,
    @location(0) @interpolate(flat) color: vec4<f32>,
    // Along and across the stroke in pixels, followed by the projected length.
    @location(1) @interpolate(linear) stroke: vec3<f32>,
};

@vertex
fn vs_main(in: VertexIn, @builtin(vertex_index) vi: u32) -> VsOut {
    var out: VsOut;
    out.clip_pos = vec4<f32>(2.0, 2.0, 0.0, 1.0);
    var a = scene.view_proj * vec4<f32>(in.start, 1.0);
    var b = scene.view_proj * vec4<f32>(in.end, 1.0);

    // Clip before dividing by w. A trail can cross the eye during a fly-in.
    if (max(a.z, b.z) < 0.0) {
        return out;
    }
    if (a.z < 0.0) {
        a = mix(a, b, -a.z / (b.z - a.z));
    } else if (b.z < 0.0) {
        b = mix(b, a, -b.z / (a.z - b.z));
    }

    let half_view = 0.5 * scene.viewport.xy;
    let start = a.xy / a.w * half_view;
    let end = b.xy / b.w * half_view;
    let span = length(end - start);
    if (span < 0.001 || any(min(start, end) > half_view + 2.0)
        || any(max(start, end) < -half_view - 2.0)) {
        return out;
    }

    let tangent = (end - start) / span;
    let normal = vec2<f32>(-tangent.y, tangent.x);
    let along = select(-0.5, span + 0.5, vi >= 2u);
    let across = select(-1.5, 1.5, (vi & 1u) != 0u);
    let pixel = start + along * tangent + across * normal;
    out.clip_pos = vec4<f32>(pixel / half_view, 0.5, 1.0);
    out.stroke = vec3<f32>(along, across, span);
    out.color = in.color;
    return out;
}

@fragment
fn fs_main(in: VsOut) -> @location(0) vec4<f32> {
    let edge = 1.0 - smoothstep(0.0, 1.30, abs(in.stroke.y));
    // Integrate the span inside one pixel so adjacent segments share coverage,
    // including arcs that project to less than a pixel in the edge-on view.
    let x = in.stroke.x + 0.5;
    let cap = saturate(x) - saturate(x - in.stroke.z);
    return vec4<f32>(in.color.rgb, in.color.a * edge * cap * 0.86);
}
