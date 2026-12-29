// The finished scene through a table of colours (grade.rs), before its edges are smoothed. What falls between
// two steps of eight bits is told by a grain. The sky, where the scene's own steps would be pulled apart into
// bands, has the same grain from the start (`fs_sky`).

@group(0) @binding(0) var picture: texture_2d<f32>;  // as it is held, not turned to light
@group(0) @binding(1) var table: texture_3d<f32>;
@group(0) @binding(2) var smoothly: sampler;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    return vec4f(f32((i << 1u) & 2u) * 2.0 - 1.0, 1.0 - f32(i & 2u) * 2.0, 0.0, 1.0);
}

// Half a step of eight bits up or down, spread evenly over neighbours and different in each colour. It does
// not change from frame to frame, so that what stands still does not crawl.
fn grain(at: vec2f) -> vec3f {
    let n = dot(at, vec2f(0.7548777, 0.5698403));  // the plane's own golden ratio
    return (fract(vec3f(n, n + 0.3333333, n + 0.6666667)) - 0.5) / 255.0;
}

fn graded(at: vec4f) -> vec4f {
    let own = textureLoad(picture, vec2i(at.xy), 0);
    let side = f32(textureDimensions(table).x);
    let c = saturate(textureSampleLevel(table, smoothly, (own.rgb * (side - 1.0) + 0.5) / side, 0.0).rgb + grain(at.yx + 17.0));
    return vec4f(c, own.a);
}

// Onto a picture that takes what it is to hold, as the engine's own can.
@fragment
fn fs_held(@builtin(position) at: vec4f) -> @location(0) vec4f {
    return graded(at);
}

// Onto one that takes light.
@fragment
fn fs(@builtin(position) at: vec4f) -> @location(0) vec4f {
    let held = graded(at);
    let c = held.rgb;
    let light = select(pow((c + 0.055) / 1.055, vec3f(2.4)), c / 12.92, c <= vec3f(0.04045));
    return vec4f(light, held.a);
}
