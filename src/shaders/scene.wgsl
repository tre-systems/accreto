// Layout matches renderer::SceneUniforms.
struct SceneUniforms {
    view_proj: mat4x4<f32>,
    viewport: vec4<f32>, // size in pixels, half-frustum tangents
    camera_pos: vec4<f32>,
    eye_from_focus: vec4<f32>,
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
    // Up to 3 active stars (xyz = pos AU, w = physical radius; 0 if inactive)
    star_pos_rad: array<vec4<f32>, 3>,
    // Matching linear RGB + effective luminosity (xyz = RGB, w = lum; 0 if inactive)
    star_col_lum: array<vec4<f32>, 3>,
};

@group(0) @binding(0) var<uniform> scene: SceneUniforms;
