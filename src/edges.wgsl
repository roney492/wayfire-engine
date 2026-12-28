// Edges smoothed in the finished picture, in place of many samples to a pixel: where a pixel's
// brightness steps from its neighbours', the edge is followed both ways to its ends, and the pixel
// takes from over the edge by how near the closer end is. Flat places are left as they are.

@group(0) @binding(0) var picture: texture_2d<f32>;
@group(0) @binding(1) var smoothly: sampler;

struct Out {
    @builtin(position) at: vec4f,
    @location(0) uv: vec2f,
}

@vertex
fn vs(@builtin(vertex_index) i: u32) -> Out {
    let uv = vec2f(f32((i << 1u) & 2u), f32(i & 2u));
    return Out(vec4f(uv.x * 2.0 - 1.0, 1.0 - uv.y * 2.0, 0.0, 1.0), uv);
}

// Brightness as the eye has it; the picture is read as light.
fn bright(c: vec3f) -> f32 {
    return sqrt(dot(c, vec3f(0.299, 0.587, 0.114)));
}

fn near(uv: vec2f) -> f32 {
    return bright(textureSampleLevel(picture, smoothly, uv, 0.0).rgb);
}

const LEAST = 0.035;  // a step smaller than this is no edge
const SHARE = 0.125;  // nor one smaller than this share of the brightest
const FAR = 10;       // steps along the edge each way
const SOFT = 0.35;    // how much of a lone bright or dark pixel is spread

@fragment
fn fs(in: Out) -> @location(0) vec4f {
    let px = 1.0 / vec2f(textureDimensions(picture));
    let own = textureSampleLevel(picture, smoothly, in.uv, 0.0);
    let m = bright(own.rgb);
    let n = near(in.uv + vec2f(0.0, -px.y));
    let s = near(in.uv + vec2f(0.0, px.y));
    let w = near(in.uv + vec2f(-px.x, 0.0));
    let e = near(in.uv + vec2f(px.x, 0.0));
    let most = max(m, max(max(n, s), max(w, e)));
    let step = most - min(m, min(min(n, s), min(w, e)));
    if step < max(LEAST, most * SHARE) {
        return own;
    }
    let nw = near(in.uv + vec2f(-px.x, -px.y));
    let ne = near(in.uv + vec2f(px.x, -px.y));
    let sw = near(in.uv + vec2f(-px.x, px.y));
    let se = near(in.uv + vec2f(px.x, px.y));

    // a pixel that stands out from all round it is spread a little
    let round = (2.0 * (n + s + w + e) + nw + ne + sw + se) / 12.0;
    let alone = smoothstep(0.0, 1.0, saturate(abs(round - m) / step));
    let spread = alone * alone * SOFT;

    // which way the edge lies, and on which side of the pixel
    let level = 2.0 * abs(n + s - 2.0 * m) + abs(nw + sw - 2.0 * w) + abs(ne + se - 2.0 * e);
    let upright = 2.0 * abs(w + e - 2.0 * m) + abs(nw + ne - 2.0 * n) + abs(sw + se - 2.0 * s);
    let flat = level >= upright;
    let before = select(w, n, flat);
    let after = select(e, s, flat);
    let over = select(vec2f(px.x, 0.0), vec2f(0.0, px.y), flat);
    let back = abs(before - m) >= abs(after - m);
    let across = select(over, -over, back);
    let beside = select(after, before, back);
    let least = abs(beside - m) * 0.25;
    let middle = (beside + m) * 0.5;

    // along the line between the two rows, until its brightness is no longer that of the edge
    let along = select(vec2f(0.0, px.y), vec2f(px.x, 0.0), flat);
    let start = in.uv + across * 0.5;
    var gone = vec2f(0.0);
    var ends = vec2f(0.0);
    for (var side = 0; side < 2; side++) {
        let way = select(along, -along, side == 0);
        var far = 0.0;
        for (var i = 0; i < FAR; i++) {
            // one by one near by, and further apart further off
            far += select(select(4.0, 2.0, i < 7), 1.0, i < 4);
            ends[side] = near(start + way * far) - middle;
            if abs(ends[side]) >= least {
                break;
            }
        }
        gone[side] = far;
    }
    let closer = select(1, 0, gone.x < gone.y);
    // only a pixel on the side that the end turns to is cut by the edge
    let cut = (m - middle < 0.0) != (ends[closer] < 0.0);
    // a line one pixel wide steps alike on both sides, and is not the end of anything
    let steps = vec2f(before - m, after - m);
    let line = select(0.0, min(abs(steps.x), abs(steps.y)) / max(max(abs(steps.x), abs(steps.y)), 0.0001), steps.x * steps.y > 0.0);
    let shift = select(0.0, 0.5 - gone[closer] / (gone.x + gone.y), cut) * (1.0 - line);
    let cleaned = textureSampleLevel(picture, smoothly, in.uv + across * shift, 0.0).rgb;
    // to both sides alike: a line one pixel wide has no nearer side, and would come out in dots
    let sides = textureSampleLevel(picture, smoothly, in.uv + across, 0.0).rgb + textureSampleLevel(picture, smoothly, in.uv - across, 0.0).rgb;
    return vec4f(mix(cleaned, sides * 0.5, spread), own.a);
}
