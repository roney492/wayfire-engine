// ---- under the water ----
// The second half of shader.wgsl: how the world looks to an eye that is under the water, and the
// motes and bubbles in it. Seen from above, the water is as shader.wgsl has it.

const BUBBLES = 40u;  // to a burst, at most
const SEA = 1.333;    // how much slower light is in it

fn eye_under() -> bool {
    return under_water(frame.eye.xyz) > 0.0;
}

// The colour of the water itself, looking `up` (1 is straight up) from so deep.
fn blue(up: f32, deep: f32) -> vec3f {
    let light = frame.sky_light.rgb * 1.1 + frame.sun_color.rgb * max(frame.sun.y, 0.0) * 0.5;
    let lifted = mix(0.45, 1.7, smoothstep(-0.9, 1.0, up));
    let night = mix(1.0, 0.6, frame.horizon.w);
    return toned(vec3f(0.018, 0.105, 0.115) * frame.sea.rgb / vec3f(0.018, 0.075, 0.07) * light * lifted * night * exp(-max(deep, 0.0) * vec3f(0.2, 0.09, 0.08)));
}

// What is left of a colour through so many metres of it, with the eye so deep: at 12 m a twentieth
// in clear water near the surface, and less down where it is murkier.
fn left_of(through: f32, deep: f32) -> vec3f {
    return exp(-through * vec3f(0.34, 0.235, 0.22) * (1.0 + deep * 0.06) * frame.sea.w);
}

// A colour at `pos`, seen through the water between.
fn sunk(color: vec3f, pos: vec3f) -> vec3f {
    let deep = under_water(frame.eye.xyz);
    let under = under_water(pos);
    let away = pos - frame.eye.xyz;
    let far = length(away);
    // only the part of the way that is in the water
    let through = far * select(1.0, deep / max(deep - under, 0.001), under < 0.0);
    let dimmed = color * exp(-max(under, 0.0) * vec3f(0.12, 0.045, 0.04)) * mix(1.0, 0.8, frame.horizon.w);
    let way = away.y / max(far, 0.001);
    return mix(blue(way, deep), dimmed, left_of(through, deep));
}

// The sky behind everything, which without a surface in between is only water.
fn sunk_sky(color: vec3f, d: vec3f) -> vec3f {
    let deep = under_water(frame.eye.xyz);
    let through = select(1000.0, deep / max(d.y, 0.001), d.y > 0.0);
    return mix(blue(d.y, deep), color, left_of(through, deep));
}

// How much of the sun gets to a point, thrown together into moving lines by the waves over it.
fn dappled(pos: vec3f) -> f32 {
    let under = under_water(pos);
    if under <= 0.0 || !eye_under() {
        return 1.0;
    }
    let t = frame.sun.w;
    // where the light that is here came through the surface
    let p = pos.xz + frame.sun.xz / max(frame.sun.y, 0.3) * under * 0.7;
    let bent = p + (vec2f(noise(p * 0.9 + vec2f(t * 0.5, 0.0)), noise(p * 0.9 + vec2f(17.0, t * 0.45))) - 0.5) * 0.9;
    let a = noise(bent * 1.9 + t * vec2f(0.42, 0.3));
    let b = noise(bent * 2.1 - t * vec2f(0.33, 0.46));
    // the deeper, the softer the lines
    let lines = pow(1.0 - abs(a - b), mix(16.0, 7.0, smoothstep(0.5, 5.0, under)));
    return 1.0 + (lines * 2.6 - 0.55) * exp(-under * 0.14) * smoothstep(0.0, 0.3, under);
}

// The surface from below. Straight up, the sky comes through a round window, drawn together and
// shaking; beyond it the surface is a mirror of the water under it. Weighted by how much it covers.
fn from_below(d: vec3f, normal: vec3f, crest: f32) -> vec4f {
    let deep = under_water(frame.eye.xyz);
    let bent = refract(d, -normal, SEA);
    let open = smoothstep(0.62, 0.74, dot(d, normal));
    // light and dark of the ripples, held in where a splash has thrown them up
    let shine = crest / (1.0 + abs(crest) * 1.6);
    let mirrored = blue(0.1 - d.y * 0.5 + shine, deep * 0.3) * (1.05 + shine * 1.1);
    let glint = pow(max(dot(bent, frame.sun.xyz), 0.0), 60.0);
    let night = mix(1.0, 0.45, frame.horizon.w);
    let above = (sky_at(normalize(bent + vec3f(0.0, 0.001, 0.0))) * (1.5 + shine * 1.5) + frame.sun_color.rgb * glint * 0.9) * night;
    // the edge of the window is the brightest
    let rim = smoothstep(0.60, 0.68, dot(d, normal)) * (1.0 - smoothstep(0.68, 0.8, dot(d, normal)));
    let cover = mix(1.0, 0.7, open);
    return vec4f(mix(mirrored, above * 0.7, open) + above * rim * 0.25, cover);
}

struct SpeckOut {
    @builtin(position) clip: vec4f,
    @location(0) across: vec2f,
    @location(1) pos: vec3f,
    @location(2) strong: f32,
}

// A corner of a square that faces the eye; nothing at all if `size` is not above zero.
fn speck(i: u32, at: vec3f, size: vec2f, strong: f32) -> SpeckOut {
    var corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
                                  vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let corner = corners[i % 6u];
    var out: SpeckOut;
    if size.x <= 0.0 {
        out.clip = vec4f(0.0, 0.0, 0.0, 1.0);
        return out;
    }
    let right = normalize(cross(at - frame.eye.xyz, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-5, 0.0, 0.0));
    let up = normalize(cross(right, at - frame.eye.xyz));
    out.pos = at + right * corner.x * size.x + up * corner.y * size.y;
    out.clip = frame.view_proj * vec4f(out.pos, 1.0);
    out.across = corner;
    out.strong = strong;
    return out;
}

// Specks hanging in the water: the same few everywhere, in a box that goes with the eye, so that
// each stays where it is as the eye passes.
@vertex
fn vs_mote(@builtin(vertex_index) i: u32) -> SpeckOut {
    let n = f32(i / 6u);
    let box = vec3f(11.0, 7.0, 11.0);
    let t = frame.sun.w;
    let a = hash(vec2f(n, 3.0));
    let b = hash(vec2f(n, 5.0));
    let c = hash(vec2f(n, 7.0));
    let d = hash(vec2f(n, 11.0));
    let drift = vec3f(0.05 * t + 0.13 * sin(t * (0.3 + a * 0.4) + b * 6.0), 0.09 * sin(t * (0.25 + b * 0.3) + c * 6.0) - 0.012 * t,
                      0.03 * t + 0.13 * sin(t * (0.28 + c * 0.4) + a * 6.0));
    let start = frame.eye.xyz - box * 0.5;
    let at = start + fract((vec3f(a, b, c) * box + drift - start) / box) * box;
    let off = abs(at - frame.eye.xyz) / (box * 0.5);
    let edge = 1.0 - smoothstep(0.75, 1.0, max(off.x, max(off.y, off.z)));
    let far = distance(at, frame.eye.xyz);
    let size = (0.0018 + 0.0045 * d * d * d) * smoothstep(0.25, 0.8, far) * f32(at.y < frame.water.x - 0.05);
    return speck(i, at, vec2f(size), edge * (0.25 + 0.5 * b));
}

@fragment
fn fs_mote(in: SpeckOut) -> Targets {
    let soft = 1.0 - dot(in.across, in.across);
    if soft <= 0.0 {
        discard;
    }
    let light = frame.sky_light.rgb + frame.sun_color.rgb * 0.35 * dappled(in.pos);
    let cover = soft * in.strong;
    var out: Targets;
    out.color = vec4f(sunk(toned(vec3f(0.5, 0.62, 0.45) * light), in.pos) * cover, cover);
    out.id = 0u;
    return out;
}

// Bubbles of one burst: `start` is where and how old it is, `how` how many, how wide, and a seed.
@vertex
fn vs_bubble(@builtin(vertex_index) i: u32, @location(0) start: vec4f, @location(1) how: vec4f) -> SpeckOut {
    let n = f32(i / 6u);
    let seed = vec2f(how.z * 7.0 + n, floor((start.x + start.z) * 31.0));
    let a = hash(seed);
    let b = hash(seed + vec2f(0.0, 13.0));
    let c = hash(seed + vec2f(29.0, 0.0));
    let d = hash(seed + vec2f(17.0, 5.0));
    let age = start.w - 0.35 * d;  // they do not all leave at once
    // a few large ones and many small; the large go faster and are flat
    let size = 0.004 + 0.018 * c * c * c + 0.009 * how.y * (0.3 + c);
    let speed = 0.42 + 26.0 * size;
    let wobble = (0.012 + 0.035 * a) * min(age * 1.5, 1.0);
    let phase = age * (6.0 + 4.0 * b) + a * 2.0 * PI;
    // thrown out a little at first, and stopped at once
    let out_at = how.y * (0.35 + 0.65 * (1.0 - exp(-max(age, 0.0) * 4.0)));
    let round = vec3f(cos(a * 2.0 * PI) * sqrt(b), (c - 0.6) * 1.2, sin(a * 2.0 * PI) * sqrt(b)) * out_at;
    let at = start.xyz + round + vec3f(cos(phase) * wobble, speed * max(age, 0.0), sin(phase * 0.83) * wobble);
    let there = n < how.x && age > 0.0 && at.y < frame.water.x - size;
    let flat_by = 1.0 - 0.35 * smoothstep(0.008, 0.02, size) * (0.7 + 0.3 * sin(phase * 2.0));
    return speck(i, at, vec2f(size, size * flat_by) * f32(there), 1.0);
}

// A bright edge, a clear middle and the light over it caught at the top.
@fragment
fn fs_bubble(in: SpeckOut) -> Targets {
    let r = length(in.across);
    if r >= 1.0 {
        discard;
    }
    let rim = smoothstep(0.45, 0.95, r) * (1.0 - smoothstep(0.95, 1.0, r));
    let caught = smoothstep(0.42, 0.1, distance(in.across, vec2f(-0.3, 0.45)));
    let light = toned(vec3f(0.62, 0.8, 0.82) * (frame.sky_light.rgb * 1.1 + frame.sun_color.rgb * 0.45));
    let cover = clamp(0.1 + rim * 0.65 * (0.6 + 0.4 * in.across.y) + caught * 0.9, 0.0, 1.0);
    var out: Targets;
    out.color = vec4f(sunk(light, in.pos) * cover, cover);
    out.id = 0u;
    return out;
}
