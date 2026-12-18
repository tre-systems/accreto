
// A long-lens view in the recorded encounter plane. Positive z faces the viewer.
struct Movie {
    frame: vec4<f32>,      // centre in viewport UV, half-height fraction, half-span
    a: vec4<f32>,          // xyz, radius
    b: vec4<f32>,
    mat_a: vec4<f32>,      // gas, volatiles, kelvins, body ID
    mat_b: vec4<f32>,
    camera: vec4<f32>,     // animation seconds, yaw, pitch, roll
    burst: vec4<f32>,      // contact xyz, seconds since contact (negative when inactive)
    jet: vec4<f32>,        // ejection direction, strength
    screen: vec4<f32>,     // pixel dimensions, sRGB output, reserved
}
@group(0) @binding(0) var<uniform> movie: Movie;

fn rotate(p: vec2<f32>, a: f32) -> vec2<f32> {
    return p * cos(a) + vec2<f32>(-p.y, p.x) * sin(a);
}

fn project(p: vec3<f32>) -> vec3<f32> {
    let xz = rotate(p.xz, movie.camera.y);
    let yz = rotate(vec2<f32>(p.y, xz.y), movie.camera.z);
    return vec3<f32>(rotate(vec2<f32>(xz.x, yz.x), movie.camera.w), yz.y);
}

fn scale() -> f32 {
    return movie.screen.y * movie.frame.z / movie.frame.w;
}

fn grains(p: vec3<f32>) -> f32 {
    return 0.49 * noise3(p) + 0.26 * noise3(p * 2.07 + 9.3) +
           0.14 * noise3(p * 4.19) + 0.075 * noise3(p * 8.57) + 0.035 * noise3(p * 17.1);
}

fn stars(p: vec2<f32>, layer: f32) -> vec3<f32> {
    let uv = p * layer + vec2<f32>(movie.camera.y, movie.camera.z) * layer * 0.17;
    let cell = vec3<f32>(floor(uv), layer);
    let seed = hash31(cell);
    let d = fract(uv) - vec2<f32>(0.15 + 0.7 * hash31(cell + 2.0), 0.15 + 0.7 * hash31(cell + 4.0));
    let r = dot(d, d);
    let value = smoothstep(0.86, 1.0, seed);
    let light = exp(-r * 1400.0) + 0.054 * exp(-r * 61.0);
    return mix(vec3<f32>(0.64, 0.80, 1.0), vec3<f32>(1.0, 0.71, 0.47), hash31(cell + 5.0))
         * value * value * light;
}

fn sky(p: vec2<f32>) -> vec3<f32> {
    let v = rotate(p, 0.35) + vec2<f32>(0.06 * movie.camera.y, 0.12);
    let band = exp(-abs(v.y + 0.26) * 4.6);
    let fog = noise3(vec3<f32>(v * vec2<f32>(3.3, 10.0), 8.1));
    let veil = noise3(vec3<f32>(v * 32.0, fog));
    let nebula = mix(vec3<f32>(0.014, 0.043, 0.10), vec3<f32>(0.086, 0.038, 0.11), fog);
    return vec3<f32>(0.0012, 0.0027, 0.008) + nebula * band * fog * (0.18 + veil * 0.43)
        + stars(p, 25.0) + 0.49 * stars(p, 63.0) + 0.18 * stars(p, 132.0);
}

fn surface(p: vec2<f32>, body: vec4<f32>, mat: vec4<f32>, other: vec4<f32>) -> vec3<f32> {
    let xy = (p - body.xy) / body.w;
    let n = vec3<f32>(xy, sqrt(max(0.0, 1.0 - dot(xy, xy))));
    let seed = fract(mat.w * 0.61803);
    let tilt = rotate(n.xy, 0.28 + seed * 0.27);
    let spin = rotate(vec2<f32>(tilt.x, n.z), movie.camera.x * 0.115 + seed * 6.28 - movie.camera.y);
    let local = vec3<f32>(spin.x, tilt.y, spin.y);
    let light = normalize(vec3<f32>(-0.85, 0.51, 0.26));
    let view_pos = body.xyz + n * body.w;
    let shadow_ray = other.xyz - view_pos;
    let offset = length(shadow_ray - light * dot(shadow_ray, light));
    let eclipse = select(1.0, smoothstep(0.75, 1.12, offset / max(other.w, 1e-5)), dot(shadow_ray, light) > 0.0);
    let day = max(0.0, dot(n, light)) * eclipse;
    let gas = smoothstep(0.012, 0.29, mat.x);
    let ice = smoothstep(0.08, 0.45, mat.y);
    let molten = smoothstep(960.0, 2100.0, mat.z);
    let pos = local * 3.6 + 28.0 * seed;
    let relief = grains(pos);
    let grain = grains(pos * 6.2 + relief * 3.1);
    let detail = noise3(pos * 77.0);
    let rust = mix(vec3<f32>(0.20, 0.105, 0.065), vec3<f32>(0.65, 0.47, 0.33), seed);
    let frost = mix(vec3<f32>(0.055, 0.17, 0.25), vec3<f32>(0.84, 0.92, 0.95), smoothstep(0.36, 0.62, relief));
    var albedo = mix(rust, frost, ice);
    let rock = 0.64 * relief + 0.36 * grain;
    albedo *= (0.14 + 1.3 * smoothstep(0.30, 0.70, rock)) * (0.38 + grain + 0.28 * detail);
    if (gas > 0.001) {
        let curl = 0.20 * (relief - 0.5) + 0.079 * (grain - 0.5);
        let lat = local.y + curl;
        let belts = clamp(0.48 + 0.24 * sin(lat * 38.0) + 0.14 * sin(lat * 83.0 + grain * 4.6)
            + 0.08 * sin(lat * 210.0 + detail) + relief * 0.35, 0.0, 1.0);
        let cool = mix(vec3<f32>(0.026, 0.16, 0.33), vec3<f32>(0.61, 0.93, 0.95), belts);
        let warm = mix(vec3<f32>(0.26, 0.092, 0.043), vec3<f32>(0.98, 0.82, 0.61), belts);
        albedo = mix(albedo, mix(cool, warm, smoothstep(0.2, 0.65, mat.x)), gas);
    }
    let rim = pow(1.0 - n.z, 2.6);
    let air = mix(vec3<f32>(1.0, 0.46, 0.20), vec3<f32>(0.25, 0.63, 1.0), max(ice, gas));
    let bounce = pow(max(dot(n, -light), 0.0), 2.0);
    var color = albedo * (vec3<f32>(1.7, 1.50, 1.32) * day + vec3<f32>(0.014, 0.025, 0.062) * (0.52 + bounce));
    color += air * (0.17 + gas * 0.50) * rim * (0.16 + 1.7 * day);
    let cracks = 1.0 - smoothstep(0.003, 0.024, abs(rock - 0.485 + 0.018 * detail));
    let lava = smoothstep(0.56 - 0.17 * molten, 0.71, rock) + cracks * 0.52;
    color += vec3<f32>(3.4, 0.48, 0.035) * molten * lava * (1.0 - gas);
    if (movie.burst.w >= 0.0) {
        let t = movie.burst.w;
        let d = distance(view_pos, project(movie.burst.xyz)) / max(body.w, 0.06);
        let glow = exp(-d * 1.7 / (0.55 + 0.33 * t)) * exp(-0.40 * t);
        let sheet = exp(-abs(d - t * 1.4) * 11.0) * exp(-t * 1.8);
        let heated = mix(lava + 0.28 + 2.0 * cracks, 0.66 * (0.4 + relief), gas);
        color += vec3<f32>(6.6, 1.35, 0.12) * (glow * heated + sheet) * movie.jet.w;
    }
    return color;
}

fn front(p: vec2<f32>, b: vec4<f32>) -> f32 {
    let d = p - b.xy;
    let z = b.w * b.w - dot(d, d);
    return select(-1e6, b.z + sqrt(max(z, 0.0)), z > 0.0);
}

fn body(v: vec4<f32>) -> vec4<f32> {
    return vec4<f32>(project(v.xyz), v.w);
}

fn halo(p: vec2<f32>, b: vec4<f32>, gas: f32) -> vec3<f32> {
    let ray = p - b.xy;
    let dist = length(ray);
    let h = abs(dist - b.w) / max(b.w, 1e-6);
    let lit = clamp(dot(ray / max(dist, 1e-6), vec2<f32>(-0.85, 0.51)), 0.0, 1.0);
    return mix(vec3<f32>(1.0, 0.53, 0.26), vec3<f32>(0.31, 0.66, 1.0), smoothstep(0.01, 0.3, gas))
        * (exp(-h * 54.0) * 0.55 + exp(-h * 8.0) * 0.083) * (lit * lit + 0.04);
}

// Broken finder ring for an object smaller than a few display pixels.
fn marker(p: vec2<f32>, b: vec4<f32>) -> vec3<f32> {
    let r = b.w * scale();
    if (b.w <= 0.0 || r > 18.0 || movie.burst.w >= 0.0) { return vec3<f32>(0.0); }
    let delta = abs(p - b.xy) * scale();
    let size = clamp(movie.screen.y * 0.012, 7.0, 19.0);
    let edge = abs(length(delta) - r - size);
    let weight = (1.0 - smoothstep(0.2, 1.8, edge)) * (1.0 - smoothstep(7.0, 18.0, r));
    let gap = smoothstep(0.04, 0.27, min(delta.x,delta.y) / size);
    return vec3<f32>(0.30, 0.72, 0.97) * weight * gap;
}

fn encode(rgb: vec3<f32>) -> vec3<f32> {
    return select(pow(rgb, vec3<f32>(0.4545)), rgb, movie.screen.z > 0.5);
}

@vertex
fn vs_main(@builtin(vertex_index) i: u32) -> @builtin(position) vec4<f32> {
    return vec4<f32>(f32((i << 1u) & 2u) * 2.0 - 1.0, f32(i & 2u) * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs_main(@builtin(position) px: vec4<f32>) -> @location(0) vec4<f32> {
    let uv = px.xy / movie.screen.xy;
    let d = (uv - movie.frame.xy) * movie.screen.xy * vec2<f32>(1.0, -1.0);
    let p = d / scale();
    let a = body(movie.a);
    let b = body(movie.b);
    let za = front(p, a);
    let zb = front(p, b);
    var color: vec3<f32>;
    if (max(za, zb) < -1e5) {
        color = sky(d / movie.screen.y) + halo(p, a, movie.mat_a.x);
        if (b.w > 0.0) { color += halo(p, b, movie.mat_b.x); }
    } else if (za > zb) {
        color = surface(p, a, movie.mat_a, b);
    } else {
        color = surface(p, b, movie.mat_b, a);
    }
    let t = movie.burst.w;
    if (t >= 0.0) {
        let flash = (p - project(movie.burst.xyz).xy) / movie.frame.w;
        let dist = length(flash);
        let shock = exp(-abs(dist - t * 1.46) * 90.0) * exp(-t * 2.8);
        let beam = exp(-abs(flash.y) * 102.0 - abs(flash.x) * 2.0);
        let fire = movie.jet.w * ((12.0 * exp(-dist * 5.0) + beam * 2.5) * exp(-t * 6.0)
            + 0.48 * shock + exp(-dist * 4.0) * exp(-0.8 * t));
        color += vec3<f32>(1.0, 0.32, 0.071) * fire + vec3<f32>(0.9, 0.81, 0.6) * fire * fire * 0.33;
    }
    if (b.w > 0.0) { color += marker(p, a) + marker(p, b); }
    color *= 1.0 - 0.47 * smoothstep(0.35, 0.8, length(uv - 0.5));
    let mapped = color / (color + 0.77) * 1.07;
    return vec4<f32>(encode(mapped), 1.0);
}

struct Spark {
    @builtin(position) position: vec4<f32>,
    @location(0) uv: vec2<f32>,
    @location(1) energy: f32,
}

@vertex
fn vs_spark(@builtin(vertex_index) i: u32, @builtin(instance_index) instance: u32) -> Spark {
    let key = vec3<f32>(f32(instance), movie.mat_a.w, 17.0);
    let seed = hash31(key);
    let theta = 6.283185 * hash31(key + 5.0);
    let z = hash31(key + 3.4) * 2.0 - 1.0;
    let sphere = vec3<f32>(vec2<f32>(cos(theta), sin(theta)) * sqrt(1.0 - z*z), z);
    let t = max(0.0, movie.burst.w - 0.21 * seed);
    let v = (sphere + movie.jet.xyz * (0.3 + seed)) * (0.13 + 1.86 * seed * seed);
    // Short ballistic arcs with local constant gravity, purely illustrative.
    let world = movie.burst.xyz + v * t - movie.jet.xyz * (0.16 * t * t);
    let pos = project(world);
    let a = body(movie.a);
    let b = body(movie.b);
    let occluded = max(front(pos.xy, a), front(pos.xy, b)) > pos.z;
    let motion = project(v - 0.32 * t * movie.jet.xyz).xy;
    let axis = motion / max(length(motion), 0.001);
    let corner = array<vec2<f32>, 6>(vec2<f32>(-1,-1), vec2<f32>(1,-1), vec2<f32>(-1,1),
        vec2<f32>(-1,1), vec2<f32>(1,-1), vec2<f32>(1,1))[i];
    let extent = 0.8 + 2.5 * pow(hash31(key + 9.0), 4.0);
    let local = axis * corner.x * (extent + 0.021 * length(motion) * scale())
        + vec2<f32>(-axis.y, axis.x) * corner.y * extent;
    let uv = movie.frame.xy + (pos.xy * scale() + local) * vec2<f32>(1.0, -1.0) / movie.screen.xy;
    let energy = select(movie.jet.w * exp(-t * (0.75 + seed)) * smoothstep(0.0, 0.06, t), 0.0, occluded);
    return Spark(vec4<f32>(uv * vec2<f32>(2.0,-2.0) + vec2<f32>(-1.0,1.0), 0.0, 1.0), corner, energy);
}

@fragment
fn fs_spark(in: Spark) -> @location(0) vec4<f32> {
    let glow = max(1.0 - dot(in.uv, in.uv), 0.0);
    return vec4<f32>(encode(vec3<f32>(1.0, 0.26, 0.056) * glow * glow * in.energy), 0.0);
}
