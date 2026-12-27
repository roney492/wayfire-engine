// Text, flat rectangles and pictures over the picture. Each is a box on the screen, its colour let through by a
// picture of how much of every pixel is covered: a line of letters, or one solid pixel. A rectangle
// may have round corners, and be only its edge.

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) color: vec4f,
    @location(2) shape: vec4f,
    @location(3) at: vec2f,
}

// `place` is a corner of the box and its size, in clip space; `shape` its width and height, how
// round its corners are and how wide its edge (0 fills it), in pixels;
// `part` what of a picture is shown, from where and how much.
@vertex
fn vs(
    @builtin(vertex_index) i: u32,
    @location(0) place: vec4f,
    @location(1) color: vec4f,
    @location(2) shape: vec4f,
    @location(3) part: vec4f,
) -> Out {
    let corner = vec2f(f32(i & 1u), f32(i >> 1u));
    return Out(vec4f(place.xy + corner * place.zw, 0.0, 1.0), corner, color, shape, part.xy + corner * part.zw);
}

@group(0) @binding(0) var cover: texture_2d<f32>;
@group(0) @binding(1) var smp: sampler;

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let seen = textureSample(cover, smp, in.at);  // out here, as it needs the pixel's neighbours
    // how far outside the rounded box this pixel's middle is; inside is negative
    let half = in.shape.xy * 0.5;
    let q = abs(in.uv * in.shape.xy - half) - half + in.shape.z;
    let out_by = length(max(q, vec2f(0.0))) + min(max(q.x, q.y), 0.0) - in.shape.z;
    let within = clamp(0.5 - out_by, 0.0, 1.0);
    if in.shape.w < 0.0 {  // a picture, its own colours times the box's
        return seen * in.color * vec4f(1.0, 1.0, 1.0, within);
    }
    // letters are cut at the box's size in pixels, so this is one texel to a pixel
    let texel = vec2u(in.uv * vec2f(textureDimensions(cover)));
    var alpha = in.color.a * textureLoad(cover, texel, 0).r;
    alpha *= within;
    if in.shape.w > 0.0 {
        alpha *= clamp(out_by + in.shape.w + 0.5, 0.0, 1.0);
    }
    return vec4f(in.color.rgb, alpha);
}
