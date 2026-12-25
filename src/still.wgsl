// The near shadow of what never moves, kept from an earlier frame, copied into this frame's map
// `shift` whole texels over. A depth picture can only be copied whole, so it is drawn across.
@group(0) @binding(0) var kept: texture_depth_2d;
@group(0) @binding(1) var<uniform> shift: vec4i;

@vertex
fn vs(@builtin(vertex_index) i: u32) -> @builtin(position) vec4f {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return vec4f(p * 2.0 - 1.0, 0.0, 1.0);
}

@fragment
fn fs(@builtin(position) at: vec4f) -> @builtin(frag_depth) f32 {
    return textureLoad(kept, vec2i(at.xy) + shift.xy, 0);
}
