// ---- what grows over a place's own ground (cover.rs, which has some of the same sums in Rust: change both) ----
// Nothing of it shows where `frame.cover.w` is 0.

struct Soil {
    color: vec3f,
    tilt: vec3f,
}

// How much of the ground at `p` is grown over, 0 to 1, where it is worn bare so far.
fn grown(p: vec2f, worn: f32) -> f32 {
    let lie = noise(p * 0.037 + 40.0) * 0.5 + noise(p * 0.16) * 0.3 + noise(p * 0.9) * 0.2;
    // (wider here and narrower there: no yard or shoulder ends along a line)
    let trod = worn * mix(0.45, 1.7, smoothstep(0.2, 0.8, noise(p * 0.21 + 57.0) * 0.65 + noise(p * 0.73 + 8.0) * 0.35));
    return clamp((lie - 0.5) * 2.6 + frame.cover.w * 2.0 - 0.5 - trod * 1.5, 0.0, 1.0);
}

// How dry what grows there is, 0 to 1.
fn parched(p: vec2f) -> f32 {
    return smoothstep(0.4, 0.76, noise(p * 0.0113 + 9.0) * 0.45 + noise(p * 0.071 + 3.0) * 0.37 + noise(p * 0.43) * 0.18);
}

// The colour of what grows there: some of it is deeper than the rest.
fn growth(p: vec2f) -> vec3f {
    let deep = noise(p * 0.027 + 71.0) * 0.6 + noise(p * 0.23 + 5.0) * 0.4;
    return mix(frame.cover.rgb, frame.parch.rgb, parched(p)) * mix(vec3f(1.38, 1.2, 1.15), vec3f(0.62, 0.72, 0.7), smoothstep(0.25, 0.75, deep));
}

// Earth with turf over it. Where the two meet it is the higher that shows: stones stand out of thin turf, and
// blades lie over the earth.
fn overgrown(s: Spot, worn: f32) -> Soil {
    let k = patch_of(s.at);
    let much = grown(s.at, worn);
    let flat = vec3f(0.5, 0.5, 1.0);
    var bare = Soil(vec3f(0.0), flat);
    var turf = Soil(vec3f(0.0), flat);
    if much < 0.99 {
        bare = Soil(patched(s, k, frame.across.x, 0), patched_bump(s, k, frame.across.x, 0));
    }
    if much > 0.01 {
        turf = Soil(patched(s, k, frame.parch.w, 4) * 4.0, patched_bump(s, k, frame.parch.w, 4));
    }
    let heights = dot(turf.color, vec3f(0.33)) - 1.0 - (dot(bare.color, vec3f(0.33)) / 0.068 - 1.0) * 0.6;
    let over = (much - 0.5) * 2.4 + clamp(heights, -0.9, 0.9);
    let turfed = smoothstep(-0.22, 0.22, over);
    // red and damp in places, and trodden to a pale dust in others
    let dusty = clamp(noise(s.at * 0.13 + 23.0) * 0.8 + worn * 0.45 - 0.25, 0.0, 1.0);
    var earth = bare.color * frame.moss_tint.rgb * mix(0.8, 1.12, noise(s.at * 0.37 + 3.0));
    earth = mix(earth, vec3f(dot(earth, vec3f(0.6, 0.3, 0.1))) * vec3f(1.5, 0.98, 0.62) * 1.12, dusty * 0.4);
    // in the shade of what stands beside it
    earth *= 1.0 - 0.45 * smoothstep(-0.9, 0.1, over);
    // tufts too far off to be drawn are lighter and darker still
    let clumps = 0.7 + 0.6 * (noise(s.at * 0.62 + 11.0) * 0.55 + noise(s.at * 1.9) * 0.45);
    return Soil(mix(earth, turf.color * growth(s.at) * clumps, turfed), mix(bare.tilt, turf.tilt, turfed));
}

// The ground of wherever this is, as it lies on what is level.
fn soil(s: Spot, worn: f32) -> Soil {
    if frame.cover.w > 0.0 {
        return overgrown(s, worn);
    }
    if frame.across.x > 0.0 {
        return Soil(earth(s), bump(s, frame.across.x, 0));
    }
    return Soil(grassy(mix(layer(s, 6.0, 0), layer(s, 37.0, 0), 0.45), noise(s.at * 0.017)) * frame.moss_tint.rgb, bump(s, 6.0, 0));
}

// How far the ground is worn bare, of what the map has in blue: over half of it is a road of chippings.
fn worn_by(blue: f32) -> f32 {
    return saturate(blue / 0.45);
}

// ---- what is paved out in the open ----

// The colour of paving with the ground about it on it: `own` is what it was laid with, and `high` how light its picture
// is here to what it is all round, which is less in its joints. The map says how near open ground is.
fn soiled(own: vec3f, high: f32, s: Spot) -> vec3f {
    let p = s.at;
    let map = textureSampleLevel(ground_map, smp, p / vec2f(textureDimensions(ground_map)) + 0.5, 0.0);
    // (on a street by how near its side is, and elsewhere by how far the ground under it is said to be worn)
    let near = min(worn_by(map.b), saturate((1.0 - map.r) * 2.0)) * surface.shine.z;
    let broad = noise(p * 0.13 + 31.0) * 0.6 + noise(p * 0.47 + 7.0) * 0.4;
    let fine = noise(p * 2.3 + 2.0) * 0.6 + noise(p * 9.0) * 0.4;
    let joint = 1.0 - smoothstep(0.6, 0.95, high);
    // feet and rain leave it darker here and paler there, and something was spilt on it
    let spilt = smoothstep(0.6, 0.78, noise(p * 0.83 + 50.0) * 0.7 + fine * 0.3);
    var color = own * mix(1.0, mix(0.72, 1.16, smoothstep(0.2, 0.8, broad)) * (1.0 - 0.28 * spilt) * (0.9 + 0.2 * fine), surface.shine.z);
    // earth fills its joints first, blows over the rest as dust, and hides it at its edge
    let earth = layer(s, frame.across.x, 0) * frame.moss_tint.rgb * mix(vec3f(1.0), vec3f(1.3, 1.45, 1.6), 0.5 * fine);
    let deep = near * 1.25 + ((broad - 0.5) * 0.9 + (fine - 0.5) * 0.5) * (0.4 + 0.6 * near);
    color = mix(color, earth, max(smoothstep(0.55, 1.15, deep), max(0.4 * smoothstep(0.1, 0.8, deep), joint * smoothstep(0.0, 0.5, deep) * 0.85)));
    // and grass comes up in them, and over the edge in tongues
    let lush = near * 1.2 + (noise(p * 0.37 + 19.0) - 0.5) * 1.8 + (fine - 0.5) * 1.1;
    let turf = layer(s, frame.parch.w, 4) * 4.0;
    let green = max(joint * smoothstep(0.35, 0.8, lush), smoothstep(-0.15, 0.25, lush - 1.35 + (dot(turf, vec3f(0.33)) - 1.0) * 0.7));
    return mix(color, turf * growth(p), green * 0.85);
}

// ---- tufts ----

// The share of the tufts that stand so far from the eye.
fn tufts_left(far: f32) -> f32 {
    let reach = frame.tufts.x;
    return (1.0 - 0.65 * smoothstep(0.2, 0.75, far / reach)) * (1.0 - smoothstep(0.75, 1.0, far / reach));
}

// Whether that tuft is one of those left out: nothing more need be asked about any corner of it.
fn left_out(root: vec3f, own: f32) -> bool {
    return frame.tufts.x > 0.0 && tufts_left(distance(root.xz, frame.eye.xz)) <= own;
}

// A blade's corner of a tuft that stands at `root`: `own` is which of the tufts it is, 0 to 1. Those that are left out
// from there on go into the ground, and the rest are the wider for it.
fn tufted(corner: vec3f, root: vec3f, own: f32) -> vec3f {
    if frame.tufts.x <= 0.0 {
        return corner;
    }
    let left = tufts_left(distance(root.xz, frame.eye.xz));
    let stands = smoothstep(0.0, 0.12, left - own);
    let off = corner - root;
    return root + vec3f(off.x, off.y, off.z) * stands * vec3f(1.0 + 0.7 * (1.0 - left), 1.0, 1.0 + 0.7 * (1.0 - left));
}

// ---- the ragged edge of the ground over what lies on it ----

// A strip of `World::add_verge`: `uv.x` is 0 where all of it is ground and 1 where none is, and `uv.y` is 0 where it
// comes out of the ground, to be no other than that is there.
@fragment
fn fs_verge(in: Out) -> Targets {
    let up = normalize(in.normal);
    let p = in.pos.xz;
    let ragged = noise(p * 0.8 + 3.0) * 0.4 + noise(p * 3.1) * 0.35 + noise(p * 13.0) * 0.25;
    let much = 1.0 - in.uv.x * 1.35 + (ragged - 0.5) * 1.5 + (noise(p * 47.0) - 0.5) * 0.35;
    let cover = clamp((much - 0.5) / max(fwidth(much), 0.0001) + 0.5, 0.0, 1.0);
    let map = textureSample(ground_map, smp, in.pos.xz / vec2f(textureDimensions(ground_map)) + 0.5);
    let top = Spot(p, dpdx(p), dpdy(p));
    if cover <= 0.0 {
        discard;
    }
    // (what rain has washed against a wall is earth alone)
    let lies = soil(top, max(worn_by(map.b), (0.5 + 2.5 * (1.0 - up.y)) * in.uv.y));
    let tilt = lies.tilt * 2.0 - 1.0;
    let tangent = normalize(vec3f(1.0, 0.0, 0.0) - up * up.x + vec3f(0.0, 0.0, 0.0001));
    let normal = normalize(tangent * tilt.x + cross(tangent, up) * tilt.y + up * max(tilt.z, 0.2));
    // thinner towards its end, where what it lies on shows through as dust does
    var albedo = lies.color * in.color.r * mix(1.0, 1.25, in.uv.x);
    let open = open_above(in.pos, up);
    let wet = frame.weather.y * open;
    albedo = mix(albedo * (1.0 - 0.4 * wet), SNOW, settled(frame.haze.w, p, up.y) * open * step(0.001, frame.haze.w));
    let shown = toned(lit(albedo, normal, in.pos, 0.0, vec3f(0.0), MATTE));
    var out: Targets;
    out.color = vec4f(hazed(drowned(shown, in.pos), in.pos), cover);
    out.id = in.thing.x;
    return out;
}

// The sand of a beach where the map has so much of it: over turf it runs out in drifts among the tufts.
fn drifted(p: vec2f, much: f32) -> f32 {
    if frame.cover.w <= 0.0 {
        return smoothstep(0.25, 0.75, much);
    }
    let ragged = (noise(p * 0.8 + 13.0) - 0.5) * 0.35 + (noise(p * 3.7) - 0.5) * 0.3 + (noise(p * 17.0) - 0.5) * 0.25;
    return smoothstep(0.4, 0.62, much + ragged * smoothstep(0.02, 0.2, much) * smoothstep(0.02, 0.2, 1.0 - much));
}

// How far up the ground faces, for what lies on it: sand and turf on what is level enough, and rock elsewhere. `up` is
// its normal's, which is made up between the corners of its triangles: along the foot of a cliff, by it alone, every
// other one would have sand on it, in a row of teeth. There the triangle's own way counts (`dx` and `dy` lie in it),
// and what lies there ends in drifts of its own shape.
fn faces_up(pos: vec3f, up: f32, dx: vec3f, dy: vec3f) -> f32 {
    let own = abs(normalize(cross(dx, dy) + vec3f(0.0, 1e-9, 0.0)).y);
    let foot = smoothstep(0.08, 0.25, abs(own - up));
    let p = pos.xz + pos.y * vec2f(0.7, 0.4);
    let ragged = (noise(p * 0.55) - 0.5) * 0.5 + (noise(p * 2.3) - 0.5) * 0.3 + (noise(p * 9.0) - 0.5) * 0.15;
    return mix(up, own, foot * 0.9) + ragged * mix(0.25, 1.0, foot);
}
