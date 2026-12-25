// Corners: how much of the sky each pixel can see past the things near it, from the depth picture
// alone. `fs` writes that to a picture of its own, beside what the pixel's depth leaves of one;
// `fs_smooth` averages it and multiplies the average over the finished frame. The `half` two do the
// same from a picture half the size each way.
// In the window the depth picture is many-sampled, so render.rs renames its type below.

struct Frame {  // the start of shader.wgsl's
    view_proj: mat4x4f,
    inverse: mat4x4f,
    light: mat4x4f,
    far_light: mat4x4f,
    sun: vec4f,
    eye: vec4f,  // w is how much of the usual way can be seen, less than 1 under water
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var depth: texture_depth_2d;
@group(0) @binding(2) var shade: texture_2d<f32>;

const PI = 3.14159265;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0, 1.0, 1.0);
}

// Where in the world the depth picture says this pixel is.
fn found_at(pixel: vec2f, d: f32, size: vec2f) -> vec3f {
    let ndc = vec2f(pixel.x / size.x * 2.0 - 1.0, 1.0 - pixel.y / size.y * 2.0);
    let world = frame.inverse * vec4f(ndc, d, 1.0);
    return world.xyz / world.w;
}

const REACH = 0.7;  // metres
const TAPS = 10;

// After Alchemy ambient obscurance: points near by that rise above the surface hide it.
// `own` is the pixel of the shade picture that asks, which says which way its ring is turned.
fn open_share(pixel: vec2f, size: vec2f, own: vec2i) -> f32 {
    let p = vec2i(pixel);
    let limit = vec2i(size) - 1;
    let d = textureLoad(depth, p, 0);
    if d >= 1.0 {
        return 1.0;  // sky
    }
    let pos = found_at(pixel, d, size);
    let away = length(frame.eye.xyz - pos);
    let haze = 60.0 * frame.eye.w;
    if away > haze {
        return 1.0;  // haze hides corners far off
    }
    // the surface's direction from the neighbours, taking on each axis the one nearer in depth
    var side: array<vec3f, 2>;
    for (var axis = 0; axis < 2; axis++) {
        let step = select(vec2i(0, 1), vec2i(1, 0), axis == 0);
        let after = textureLoad(depth, min(p + step, limit), 0);
        let before = textureLoad(depth, max(p - step, vec2i(0)), 0);
        if abs(after - d) < abs(before - d) {
            side[axis] = found_at(pixel + vec2f(step), after, size) - pos;
        } else {
            side[axis] = pos - found_at(pixel - vec2f(step), before, size);
        }
    }
    var normal = normalize(cross(side[1], side[0]));
    if dot(normal, frame.eye.xyz - pos) < 0.0 {
        normal = -normal;
    }
    // the reach in pixels, for a 60 degree view
    let radius = min(REACH / away * size.y * 0.866, size.y * 0.12);
    if radius < 2.0 {
        return 1.0;
    }
    // each pixel of a 4x4 square turns its ring of samples differently, so that they do not band;
    // `fs_smooth` averages such a square, which holds every turn once
    let spin = f32((own.x & 3) * 4 + (own.y & 3)) / 16.0 * 2.0 * PI;
    var hidden = 0.0;
    for (var i = 0; i < TAPS; i++) {
        let t = (f32(i) + 0.5) / f32(TAPS);
        let turn = spin + t * 2.0 * PI * 5.0;
        let q = clamp(vec2i(pixel + vec2f(cos(turn), sin(turn)) * radius * t), vec2i(0), limit);
        let other = found_at(vec2f(q) + 0.5, textureLoad(depth, q, 0), size) - pos;
        let square = dot(other, other);
        if square < REACH * REACH * 2.0 {
            hidden += max(dot(other, normal) - 0.015 - 0.002 * away, 0.0) / (square + 0.04);
        }
    }
    let open = clamp(1.0 - hidden * 0.9 / f32(TAPS), 0.4, 1.0);
    return mix(open, 1.0, smoothstep(haze * 0.5, haze, away));
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let left = 1.0 - textureLoad(depth, vec2i(at.xy), 0);
    return vec4f(open_share(at.xy, vec2f(textureDimensions(depth)), vec2i(at.xy)), left, 0.0, 1.0);
}

// A quarter of the pixels are asked about, each for the four it lies among.
@fragment
fn fs_half(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let size = vec2i(textureDimensions(depth));
    let p = min(vec2i(at.xy) * 2, size - 1);
    let left = 1.0 - textureLoad(depth, p, 0);
    return vec4f(open_share(vec2f(p) + 0.5, vec2f(size), vec2i(at.xy)), left, 0.0, 1.0);
}

// As `fs_smooth`, but what is of the same surface is told by this pixel's own depth, so that
// edges stay where they are.
@fragment
fn fs_smooth_half(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
    let left = 1.0 - textureLoad(depth, p, 0);
    if left <= 0.0 {
        return vec4f(1.0);  // sky
    }
    let limit = vec2i(textureDimensions(shade)) - 1;
    var sum = 0.0;
    var count = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let there = textureLoad(shade, clamp((p + 1) / 2 + vec2i(x, y), vec2i(0), limit), 0).rg;
            if abs(there.g - left) <= 0.04 * left {
                sum += there.r;
                count += 1.0;
            }
        }
    }
    if count == 0.0 {
        return vec4f(vec3f(textureLoad(shade, min(p / 2, limit), 0).r), 1.0);
    }
    return vec4f(vec3f(sum / count), 1.0);
}

@fragment
fn fs_smooth(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let p = vec2i(at.xy);
    let limit = vec2i(textureDimensions(shade)) - 1;
    let left = textureLoad(shade, p, 0).g;
    if left <= 0.0 {
        return vec4f(1.0);  // sky
    }
    var sum = 0.0;
    var count = 0.0;
    for (var y = -2; y < 2; y++) {
        for (var x = -2; x < 2; x++) {
            let q = clamp(p + vec2i(x, y), vec2i(0), limit);
            // only of the same surface: what is left of the depth goes as one over the distance,
            // so this is a twenty-fifth of the distance
            let there = textureLoad(shade, q, 0).rg;
            if abs(there.g - left) <= 0.04 * left {
                sum += there.r;
                count += 1.0;
            }
        }
    }
    return vec4f(vec3f(sum / max(count, 1.0)), 1.0);
}
