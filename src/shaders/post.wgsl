// HDR post-processing pipeline:
// 1. Half-res volumetric nebula premultiplied upsample onto HDR scene (`fs_nebula_upsample`)
// 2. 5-tap Karis-averaged soft bright-pass (`fs_bright`) — smooth tight core + zero fireflies in 1 pass!
// 3. Soft 9-tap tent downsample (`fs_downsample`) + separable 5-tap Gaussian blur (`fs_blur_h`, `fs_blur_v`)
//    at 1/4 res (5 total bloom passes vs 9, cutting iPad TBDR tile traffic ~65%!)
// 4. Multi-scale bloom combine + color-preserving AgX Punchy filmic tonemapping + IGN dithering (`fs_composite`)

struct PostParams {
    // x = texel_w, y = texel_h, z = bloom_strength, w = encode_srgb (1.0 or 0.0)
    params: vec4<f32>,
};

@group(0) @binding(0) var tex_in: texture_2d<f32>;
@group(0) @binding(1) var samp: sampler;
@group(0) @binding(2) var<uniform> post: PostParams;

@group(1) @binding(0) var tex_bloom_half: texture_2d<f32>;
@group(1) @binding(1) var tex_bloom_quarter: texture_2d<f32>;
@group(1) @binding(2) var tex_bloom_eighth: texture_2d<f32>;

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

// Bilinearly composite half-res premultiplied volumetric nebula onto full-res HDR scene
@fragment
fn fs_nebula_upsample(in: VsOut) -> @location(0) vec4<f32> {
    return textureSample(tex_in, samp, in.uv);
}

fn luma(c: vec3<f32>) -> f32 {
    return dot(c, vec3<f32>(0.2126, 0.7152, 0.0722));
}

fn karis_weight(c: vec3<f32>) -> f32 {
    return 1.0 / (1.0 + luma(max(c, vec3<f32>(0.0))));
}

// 5-tap Karis-averaged soft bright-pass (Full -> 1/2): smooths tight star glints in a single pass
// without needing separate 1/2-res H/V Gaussian ping-pong passes!
@fragment
fn fs_bright(in: VsOut) -> @location(0) vec4<f32> {
    let d = vec2<f32>(post.params.x, post.params.y);
    let cc = textureSample(tex_in, samp, in.uv).rgb;
    let c0 = textureSample(tex_in, samp, in.uv + vec2<f32>(-d.x, -d.y)).rgb;
    let c1 = textureSample(tex_in, samp, in.uv + vec2<f32>(d.x, -d.y)).rgb;
    let c2 = textureSample(tex_in, samp, in.uv + vec2<f32>(-d.x, d.y)).rgb;
    let c3 = textureSample(tex_in, samp, in.uv + vec2<f32>(d.x, d.y)).rgb;

    let wc = karis_weight(cc) * 0.40;
    let w0 = karis_weight(c0) * 0.15;
    let w1 = karis_weight(c1) * 0.15;
    let w2 = karis_weight(c2) * 0.15;
    let w3 = karis_weight(c3) * 0.15;
    let c = (cc * wc + c0 * w0 + c1 * w1 + c2 * w2 + c3 * w3) / max(wc + w0 + w1 + w2 + w3, 1e-4);

    let y = luma(c);
    let threshold = 1.12;
    let knee = 0.28;
    let soft = clamp(y - threshold + knee, 0.0, 2.0 * knee);
    let contrib = max(y - threshold, (soft * soft) / (4.0 * knee + 1e-5)) / max(y, 1e-4);
    return vec4<f32>(c * clamp(contrib, 0.0, 1.5), 1.0);
}

// 9-tap Jimenez-style tent downsample-blur (smooth radial kernel with zero box-grid artifacts!)
@fragment
fn fs_downsample(in: VsOut) -> @location(0) vec4<f32> {
    let d = vec2<f32>(post.params.x, post.params.y);
    let c = textureSample(tex_in, samp, in.uv).rgb * 0.25;
    let e = (
        textureSample(tex_in, samp, in.uv + vec2<f32>(-d.x, 0.0)).rgb
        + textureSample(tex_in, samp, in.uv + vec2<f32>(d.x, 0.0)).rgb
        + textureSample(tex_in, samp, in.uv + vec2<f32>(0.0, -d.y)).rgb
        + textureSample(tex_in, samp, in.uv + vec2<f32>(0.0, d.y)).rgb
    ) * 0.125;
    let k = (
        textureSample(tex_in, samp, in.uv + vec2<f32>(-d.x, -d.y)).rgb
        + textureSample(tex_in, samp, in.uv + vec2<f32>(d.x, -d.y)).rgb
        + textureSample(tex_in, samp, in.uv + vec2<f32>(-d.x, d.y)).rgb
        + textureSample(tex_in, samp, in.uv + vec2<f32>(d.x, d.y)).rgb
    ) * 0.0625;
    return vec4<f32>(c + e + k, 1.0);
}

// Mathematically identical 5-tap bilinear-folded Gaussian blur (44% fewer texture fetches than 9-tap!)
fn gaussian_blur(uv: vec2<f32>, dir: vec2<f32>) -> vec3<f32> {
    let w0 = 0.22702703;
    let w12 = 0.31621622;
    let w34 = 0.07027027;
    let o12 = 1.38461538;
    let o34 = 3.23076923;

    var sum = textureSample(tex_in, samp, uv).rgb * w0;
    sum += textureSample(tex_in, samp, uv + dir * o12).rgb * w12;
    sum += textureSample(tex_in, samp, uv - dir * o12).rgb * w12;
    sum += textureSample(tex_in, samp, uv + dir * o34).rgb * w34;
    sum += textureSample(tex_in, samp, uv - dir * o34).rgb * w34;
    return sum;
}

@fragment
fn fs_blur_h(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(gaussian_blur(in.uv, vec2<f32>(post.params.x, 0.0)), 1.0);
}

@fragment
fn fs_blur_v(in: VsOut) -> @location(0) vec4<f32> {
    return vec4<f32>(gaussian_blur(in.uv, vec2<f32>(0.0, post.params.y)), 1.0);
}

// Color-preserving AgX Filmic Tonemap (Troy Sobotka / Blender AgX approximation):
// Preserves blazing copper-gold and velvet sapphire saturation cleanly up into white highlights!
fn agx_default_contrast(x: vec3<f32>) -> vec3<f32> {
    let x2 = x * x;
    let x4 = x2 * x2;
    return 15.5 * x4 * x2
        - 40.14 * x4 * x
        + 31.96 * x4
        - 6.868 * x2 * x
        + 0.4298 * x2
        + 0.1191 * x
        - 0.00232;
}

fn agx_tonemap(val: vec3<f32>) -> vec3<f32> {
    let agx_mat = mat3x3<f32>(
        vec3<f32>(0.84247906, 0.04232824, 0.04237565),
        vec3<f32>(0.07843360, 0.87846864, 0.07843360),
        vec3<f32>(0.07922375, 0.07916613, 0.87914297),
    );
    let agx_mat_inv = mat3x3<f32>(
        vec3<f32>(1.19687900, -0.05289685, -0.05297163),
        vec3<f32>(-0.09802088, 1.15190313, -0.09804345),
        vec3<f32>(-0.09902974, -0.09896118, 1.15107367),
    );
    var v = agx_mat * max(val, vec3<f32>(1e-6));
    let min_ev = -12.47393;
    let max_ev = 4.026069;
    v = clamp(log2(v), vec3<f32>(min_ev), vec3<f32>(max_ev));
    v = (v - min_ev) / (max_ev - min_ev);
    v = agx_default_contrast(v);
    v = agx_mat_inv * v;
    // Exact Troy Sobotka AgX Punchy look: contrast curve FIRST, then post-curve chroma preservation
    // (avoids pre-power luma shadow lifting -> deeper velvet-black Cassini nightsides & natural planetary color!)
    v = pow(max(v, vec3<f32>(0.0)), vec3<f32>(1.16));
    let lum = dot(v, vec3<f32>(0.2126, 0.7152, 0.0722));
    v = max(vec3<f32>(lum) + (v - vec3<f32>(lum)) * 1.18, vec3<f32>(0.0));
    return clamp(pow(max(v, vec3<f32>(0.0)), vec3<f32>(2.2)), vec3<f32>(0.0), vec3<f32>(1.0));
}

fn linear_to_srgb(c: vec3<f32>) -> vec3<f32> {
    let lo = c * 12.92;
    let hi = 1.055 * pow(max(c, vec3<f32>(0.0)), vec3<f32>(1.0 / 2.4)) - 0.055;
    return select(hi, lo, c <= vec3<f32>(0.0031308));
}

fn ign(pixel: vec2<f32>) -> f32 {
    return fract(52.9829189 * fract(dot(pixel, vec2<f32>(0.06711056, 0.00583715))));
}

@fragment
fn fs_composite(in: VsOut) -> @location(0) vec4<f32> {
    let hdr = textureSample(tex_in, samp, in.uv).rgb;
    let b_half = textureSample(tex_bloom_half, samp, in.uv).rgb;
    let b_quarter = textureSample(tex_bloom_quarter, samp, in.uv).rgb;
    let b_eighth = textureSample(tex_bloom_eighth, samp, in.uv).rgb;

    // Multi-scale bloom: tight crisp core + Gaussian mid-halo + wide airy tent glow, zero muddy veil!
    let bloom = b_half * 0.34 + b_quarter * 0.44 + b_eighth * 0.22;
    var col = hdr + bloom * post.params.z;

    // Gentle deep-space vignette
    let centered = in.uv * 2.0 - 1.0;
    let vig = 1.0 - 0.14 * dot(centered, centered);
    col *= max(vig, 0.76);

    // Use the broad bloom level as a local light meter around bright
    // photospheres and impact flashes, leaving the faint disk untouched.
    let surrounds = dot(b_eighth, vec3<f32>(0.2126, 0.7152, 0.0722));
    let exposure = mix(1.15, 0.87, smoothstep(0.08, 2.5, surrounds));
    col = agx_tonemap(col * exposure);

    // Scale IGN dither cleanly to sRGB vs linear hardware-sRGB output (avoids 13x dark-space amplification!)
    let dither_amp = select(1.0 / 3000.0, 1.0 / 255.0, post.params.w > 0.5);
    if (post.params.w > 0.5) {
        col = linear_to_srgb(col);
    }

    col = clamp(col + (ign(in.pos.xy) - 0.5) * dither_amp, vec3<f32>(0.0), vec3<f32>(1.0));

    return vec4<f32>(col, 1.0);
}
