// ---- the shore ----
// Waves that come in over the shallows, break, run up the sand and draw back (shore.rs, which has the
// same sums in Rust: change both). Nothing of it shows where `frame.surf.w` is 0.

struct Surf {
    high: f32,    // how far the water stands over its level
    since: f32,   // the share of a wave gone by since the last crest passed
    strong: f32,  // how big that wave is, of the biggest
}

// Waves differ, but one is the same all along the shore.
fn surf_strength(n: f32) -> f32 {
    return 0.62 + 0.38 * hash(vec2f(n, 5.0));
}

// The water at `p`, `off` metres from dry ground.
fn surf(p: vec2f, off: f32) -> Surf {
    let period = frame.surf.y;
    // it does not come in all along the shore at once
    let lag = noise(p * 0.013) * 0.85 + noise(p * 0.047 + 9.0) * 0.22;
    let u = (frame.sun.w + 3.4 * (sqrt(max(off, 0.0) + 1.0) - 1.0)) / period + lag;
    let n = floor(u);
    let s = u - n;
    let strong = surf_strength(n);
    // steep in front, and long behind
    let rise = smoothstep(0.84, 1.0, s) * surf_strength(n + 1.0);
    let fall = exp(-s * 5.5) * strong;
    let grown = (1.0 - smoothstep(24.0, 78.0, off)) * mix(0.3, 1.0, smoothstep(2.0, 20.0, off));
    let wave = frame.surf.x * grown * (max(rise, fall) - 0.2);
    // up the sand quickly, and slowly back
    var up = sin(s / 0.28 * PI * 0.5);
    if s > 0.28 {
        up = 0.5 + 0.5 * cos((s - 0.28) / 0.72 * PI);
    }
    return Surf(mix(frame.surf.z * strong * up, wave, smoothstep(1.0, 14.0, off)), s, strong);
}

// How it slopes along x and z.
fn surf_slope(p: vec2f, off: f32, off_x: f32, off_z: f32) -> vec2f {
    let here = surf(p, off).high;
    let step = 0.35;
    return (vec2f(surf(p + vec2f(step, 0.0), off + off_x * step).high, surf(p + vec2f(0.0, step), off + off_z * step).high) - here) / step;
}

// The white of a wave that breaks and what it leaves behind it: `torn` breaks it up, `lace` is the
// pattern it dies away in.
fn surf_foam(now: Surf, p: vec2f, off: f32, torn: f32, lace: f32) -> f32 {
    let breaks = (1.0 - smoothstep(20.0, 34.0, off)) * now.strong * now.strong;
    let front = smoothstep(0.93, 0.985, now.since) + exp(-now.since * 11.0);
    // in patches, more of it in where the water is shallow
    let patchy = smoothstep(0.3, 0.75, noise(p * 0.21) + 0.35 * (1.0 - smoothstep(2.0, 14.0, off)));
    let behind = exp(-now.since * 2.6) * (lace * 1.2 + 0.08) * patchy;
    return breaks * (min(front, 1.0) * clamp(0.75 + torn, 0.0, 1.0) + behind);
}

// Sand the waves reach: x is how wet it is, y how much of a film still stands on it and shines.
fn soaked(pos: vec3f, up: f32) -> vec2f {
    let reach = frame.surf.z;
    let edge = (noise(pos.xz * 0.6) - 0.5) * 0.3 + (noise(pos.xz * 3.1) - 0.5) * 0.1;
    let over = up / reach + edge;
    let wet = 1.0 - smoothstep(0.75, 1.45, over);
    let now = surf(pos.xz, 0.0).high;
    return vec2f(wet, wet * (1.0 - smoothstep(0.0, 0.5 * reach, up - now)));
}

// ---- a place's own ground: earth, rock, sand and wet sand ----

// Which two of eight shifts of a picture lie here, and how much of the second: patches some metres broad with
// soft edges, so that its repeat is not seen over a long beach (after Inigo Quilez).
fn patch_of(p: vec2f) -> vec3f {
    let k = noise(p * 0.19) * 5.0 + noise(p * 0.043 + 17.0) * 3.0;
    return vec3f(floor(k), floor(k) + 1.0, smoothstep(0.34, 0.66, fract(k)));
}

fn shifted(s: Spot, across: f32, n: f32) -> Spot {
    return Spot(s.at + sin(vec2f(3.0, 7.0) * n) * across * 0.61, s.dx, s.dy);
}

// (where only one of the two shows, only that is read)
fn patched(s: Spot, k: vec3f, across: f32, n: i32) -> vec3f {
    var color = vec3f(0.0);
    if k.z < 1.0 {
        color += layer(shifted(s, across, k.x), across, n) * (1.0 - k.z);
    }
    if k.z > 0.0 {
        color += layer(shifted(s, across, k.y), across, n) * k.z;
    }
    return color;
}

fn patched_bump(s: Spot, k: vec3f, across: f32, n: i32) -> vec3f {
    let one = select(k.x, k.y, k.z > 0.5);
    return mix(vec3f(0.5, 0.5, 1.0), bump(shifted(s, across, one), across, n), abs(k.z * 2.0 - 1.0));
}

// Bare earth, and what is grown over.
fn earth(s: Spot) -> vec3f {
    let bare = patched(s, patch_of(s.at), frame.across.x, 0) * frame.moss_tint.rgb * mix(0.85, 1.15, noise(s.at * 0.11));
    let over = smoothstep(0.38, 0.66, noise(s.at * 0.052 + 40.0) * 0.6 + noise(s.at * 0.31) * 0.28 + noise(s.at * 1.7) * 0.2);
    let blades = 0.55 + 0.9 * noise(s.at * 7.0) * noise(s.at * 2.3);
    let green = mix(vec3f(0.052, 0.078, 0.020), vec3f(0.105, 0.112, 0.034), noise(s.at * 0.09 + 5.0)) * blades * (0.6 + bare.g * 7.0);
    return mix(bare, green, over * 0.85);
}

// How much of the sand is what the sea has beaten flat: up to somewhat over where its waves reach.
fn beaten_flat(p: vec2f, y: f32) -> f32 {
    let over = (y - water_level()) / max(frame.surf.z, 0.15);
    return 1.0 - smoothstep(1.2, 3.4, over + (noise(p * 0.11) - 0.5) * 1.6 + (noise(p * 0.9) - 0.5) * 0.4);
}

struct Beach {
    color: vec3f,
    tilt: vec3f,
}

fn beach(s: Spot, y: f32) -> Beach {
    let flat = beaten_flat(s.at, y);
    let k = patch_of(s.at);
    var sand = Beach(vec3f(0.0), vec3f(0.0));
    if flat < 1.0 {
        sand.color += patched(s, k, frame.across.z, 2) * (1.0 - flat);
        sand.tilt += patched_bump(s, k, frame.across.z, 2) * (1.0 - flat);
    }
    if flat > 0.0 {
        sand.color += patched(s, k, frame.across.w, 3) * flat;
        sand.tilt += patched_bump(s, k, frame.across.w, 3) * flat;
    }
    // paler and darker drifts, broad ones and small
    sand.color *= frame.sand_tint.rgb * (0.86 + 0.16 * noise(s.at * 0.047) + 0.12 * noise(s.at * 0.37));
    return sand;
}
