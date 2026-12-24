struct Camera { view_proj: mat4x4f, light: mat4x4f, sun: vec4f, eye: vec4f, sky: vec4f }

@group(0) @binding(0) var<uniform> camera: Camera;
@group(0) @binding(1) var ground: texture_2d_array<f32>;  // moss, rock, sand, snow
@group(0) @binding(2) var smp: sampler;
@group(0) @binding(3) var shadow_map: texture_depth_2d;
@group(0) @binding(4) var shadow_smp: sampler_comparison;

/// The world as the sun sees it: only how far away each thing is.
@vertex
fn vs_shadow(
    @location(0) pos: vec3f,
    @location(3) m0: vec4f,
    @location(4) m1: vec4f,
    @location(5) m2: vec4f,
    @location(6) m3: vec4f,
) -> @builtin(position) vec4f {
    return camera.light * mat4x4f(m0, m1, m2, m3) * vec4f(pos, 1.0);
}

// 1 in the sun, 0 in shadow, softened over nine samples; past the map's edge all is lit.
fn sunlit(pos: vec3f, normal: vec3f) -> f32 {
    let clip = camera.light * vec4f(pos + normal * 0.05, 1.0);
    let uv = clip.xy * vec2f(0.5, -0.5) + 0.5;
    let texel = 1.0 / f32(textureDimensions(shadow_map).x);
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            sum += textureSampleCompareLevel(shadow_map, shadow_smp, uv + vec2f(f32(x), f32(y)) * texel, clip.z - 0.0005);
        }
    }
    if any(uv < vec2f(0.0)) || any(uv > vec2f(1.0)) || clip.z > 1.0 {
        return 1.0;
    }
    return sum / 9.0;
}

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) @interpolate(flat) thing: vec2u,  // id, is ground
}

@vertex
fn vs(
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) m0: vec4f,
    @location(4) m1: vec4f,
    @location(5) m2: vec4f,
    @location(6) m3: vec4f,
    @location(7) thing: vec2u,
) -> Out {
    let model = mat4x4f(m0, m1, m2, m3);
    let world = model * vec4f(pos, 1.0);
    var out: Out;
    out.clip = camera.view_proj * world;
    out.pos = world.xyz;
    out.normal = (model * vec4f(normal, 0.0)).xyz;
    out.color = color;
    out.thing = thing;
    return out;
}

fn hash(p: vec2f) -> f32 {
    // whole numbers in, whole-number hash: a sin() hash leaves seams between cells on some cards
    let q = vec2u(vec2i(round(p))) * vec2u(1597334673u, 3812015801u);
    return f32((q.x ^ q.y) * 1597334673u) / 4294967295.0;
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2f(1.0, 0.0)), f.x), mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), f.x), f.y);
}

fn layer(uv: vec2f, n: i32) -> vec3f {
    return textureSample(ground, smp, uv, n).rgb;
}

// Moss, rock, sand and snow blended by height and slope, after Farpost's terrain.gdshader.
fn terrain(pos: vec3f, normal: vec3f) -> vec3f {
    let p = pos.xz;
    let fine = noise(p * 0.21);
    let broad = noise(p * 0.017);
    var moss = mix(layer(p / 6.0, 0), layer(p / 37.0, 0), 0.45);
    moss *= mix(vec3f(0.34, 0.52, 0.30), vec3f(0.72, 0.64, 0.42), smoothstep(0.25, 0.75, broad));
    var w = pow(abs(normal), vec3f(4.0));
    w /= w.x + w.y + w.z;
    let rock = (layer(pos.zy / 11.0, 1) * w.x + layer(p / 11.0, 1) * w.y + layer(pos.xy / 11.0, 1) * w.z) * 0.72;
    let rocky = clamp(1.0 - smoothstep(0.76, 0.91, normal.y) + smoothstep(0.66, 0.82, noise(p * 0.045)) * 0.85, 0.0, 1.0);
    let sandy = 1.0 - smoothstep(0.6, 1.8, pos.y + fine * 0.8 - 0.4);
    let snowy = smoothstep(46.0, 60.0, pos.y + broad * 16.0 - 8.0) * smoothstep(0.55, 0.8, normal.y);
    var color = mix(moss, rock, rocky);
    color = mix(color, layer(p / 4.0, 2) * 0.8, sandy);
    color = mix(color, layer(p / 8.0, 3), snowy);
    return color * mix(0.55, 1.0, smoothstep(-0.1, 0.6, pos.y));
}

struct Targets {
    @location(0) color: vec4f,
    @location(1) id: u32,
}

@fragment
fn fs(in: Out) -> Targets {
    let normal = normalize(in.normal);
    // the ground is sampled for every pixel so that texture mip levels stay defined
    let soil = terrain(in.pos, normal);
    let albedo = select(in.color, soil, in.thing.y == 1u);
    // ponytail: one shadow map round the player; cascades when far shadows are wanted
    let sun = max(dot(normal, camera.sun.xyz), 0.0) * sunlit(in.pos, normal) * vec3f(2.0, 1.85, 1.6);
    let ambient = mix(vec3f(0.22, 0.2, 0.18), vec3f(0.42, 0.52, 0.68), normal.y * 0.5 + 0.5);
    let lit = albedo * (sun + ambient);
    let fog = 1.0 - exp(-pow(distance(in.pos, camera.eye.xyz) * 0.0022, 2.0));
    var out: Targets;
    out.color = vec4f(mix(lit, camera.sky.rgb, fog), 1.0);
    out.id = in.thing.x;
    return out;
}
