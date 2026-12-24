// Text and flat rectangles over the picture. Each is a box on the screen, its colour let through by a
// picture of how much of every pixel is covered: a line of letters, or one solid pixel.

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
}

// `place` is a corner of the box and its size, in clip space.
@vertex
fn vs(@builtin(vertex_index) i: u32, @location(0) place: vec4f, @location(1) color: vec4f) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    return Out(vec4f(place.xy + corner * place.zw, 0.0, 1.0), corner, color);
}

@group(0) @binding(0) var cover: texture_2d<f32>;

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    // letters are cut at the box's size in pixels, so this is one texel to a pixel
    let texel = vec2u(in.uv * vec2f(textureDimensions(cover)));
    return vec4f(in.color.rgb, in.color.a * textureLoad(cover, texel, 0).r);
}
