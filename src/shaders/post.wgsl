// HDR post-processing pipeline:
// 1. Bright-pass extraction with soft knee
// 2. Separable 9-tap Gaussian bloom blur (horizontal + vertical at 1/4 res)
// 3. ACES Filmic tonemapping + subtle vignette + sRGB output

struct PostParams {
    // x = texel_w, y = texel_h, z = bloom_strength, w = encode_srgb (1.0 or 0.0)
    params: vec4<f32>,
};

@group(0) @binding(0) var tex_in: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> post: PostParams;

@group(1) @binding(0) var tex_bloom: texture_2d<f32>;

struct VsOut {
    @builtin(position) pos: vec4<f32>,
    @location(0) uv: vec2<f32>,
};

@vertex
fn vs_full(@builtin(vertex_index) vi: u32) -> VsOut {
    var verts = array<vec2<f32>, 3>(
        vec2<f32>(-1.0, -1.0),
        vec2<f32>(3.0, -1.0),
        vec2<f32>(-1.0, 3.0),
    );
    let p = verts[vi];
    var out: VsOut;
    out.pos = vec4<f32>(p, 0.0, 1.0);
    out.uv = vec2<f32>(p.x * 0.5 + 0.5, 0.5 - p.y * 0.5);
    return out;
}

@fragment
fn fs_bright(in: VsOut) -> @location(0) vec4<f32> {
    let c = textureSample(tex_in, samp, in.uv).rgb;
    let luma = dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
    // Soft-knee bright threshold keeps subtle nebula intact while giving star, inner rim & impacts rich glow
    let threshold = 0.72;
    let knee = 0.45;
    let soft = clamp(luma - threshold + knee, 0.0, 2.0 * knee);
    let contrib = max(luma - threshold, (soft * soft) / (4.0 * knee + 1e-5)) / max(luma, 1e-4);
    return vec4<f32>(c * clamp(contrib, 0.0, 1.6), 1.0);
}

fn gaussian_blur(uv: vec2<f32>, dir: vec2<f32>) -> vec3<f32> {
    let w0 = 0.22702703;
    let w1 = 0.19459459;
    let w2 = 0.12162162;
    let w3 = 0.05405405;
    let w4 = 0.01621622;

    var sum = textureSample(tex_in, samp, uv).rgb * w0;
    sum += textureSample(tex_in, samp, uv + dir * 1.4).rgb * w1;
    sum += textureSample(tex_in, samp, uv - dir * 1.4).rgb * w1;
    sum += textureSample(tex_in, samp, uv + dir * 3.1).rgb * w2;
    sum += textureSample(tex_in, samp, uv - dir * 3.1).rgb * w2;
    sum += textureSample(tex_in, samp, uv + dir * 5.2).rgb * w3;
    sum += textureSample(tex_in, samp, uv - dir * 5.2).rgb * w3;
    sum += textureSample(tex_in, samp, uv + dir * 7.6).rgb * w4;
    sum += textureSample(tex_in, samp, uv - dir * 7.6).rgb * w4;
    return sum;
}

@fragment
fn fs_blur_h(in: VsOut) -> @location(0) vec4<f32> {
    let col = gaussian_blur(in.uv, vec2<f32>(post.params.x, 0.0));
    return vec4<f32>(col, 1.0);
}

@fragment
fn fs_blur_v(in: VsOut) -> @location(0) vec4<f32> {
    let col = gaussian_blur(in.uv, vec2<f32>(0.0, post.params.y));
    return vec4<f32>(col, 1.0);
}

fn aces_filmic(x: vec3<f32>) -> vec3<f32> {
    let a = 2.51;
    let b = 0.03;
    let c = 2.43;
    let d = 0.59;
    let e = 0.14;
    return clamp((x * (a * x + b)) / (x * (c * x + d) + e), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let hdr = textureSample(tex_in, samp, in.uv).rgb;
    let bloom = textureSample(tex_bloom, samp, in.uv).rgb;

    var col = hdr + bloom * post.params.z;

    // Very subtle observatory vignette so the central system pops cleanly
    let centered = in.uv * 2.0 - 1.0;
    let vig = 1.0 - 0.16 * dot(centered, centered);
    col *= max(vig, 0.72);

    // ACES Filmic tonemapping
    col = aces_filmic(col * 1.08);

    if (post.params.w > 0.5) {
        col = linear_to_srgb(col);
    }

    return vec4<f32>(col, 1.0);
}
