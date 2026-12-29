// Light that has come off something: off sunlit ground up under a porch, off a floor by a window
// into the room, off the walls round a lamp. It follows shader.wgsl in one module.
//
// What stands round the camera is drawn into two grids of blocks, a fine one and a wide one: what
// colour each block is and which way it faces (`fs_cut`). Probes hang in the air in two grids of
// their own. A few of them at a time send rays through the blocks (`trace`): what a ray meets is
// lit by the sun, the lamps and what the probes round it already know, so light goes on from wall
// to wall. A probe keeps, by direction, the light that comes to it and how far off things are; the
// second is how a wall keeps the light of one side from the other (`gathered`).

struct Bounce {
    middle: vec4f,           // what the probes hang round; w is 1 while they are in use
    first: array<vec4i, 2>,  // the lowest corner of each of their grids, in steps of that grid
    low: array<vec4f, 2>,    // the low corner of each grid of blocks; w is a block's side
    sky: vec4f,              // the sky's light when the probes were last lit
}

@group(2) @binding(0) var<uniform> bounce: Bounce;
@group(2) @binding(1) var probe_light: texture_2d<f32>;
@group(2) @binding(2) var probe_depth: texture_2d<f32>;  // how far off things are, and its square
@group(2) @binding(3) var<storage, read> probe_moved: array<u32>;  // out of a wall's way; w is 0 in the ground

// (render/bounce.rs has these too)
const PROBES = vec3i(24, 10, 24);
const PROBE_COUNT = 5760u;
const BLOCKS = vec3i(128, 64, 128);
const BLOCK_COUNT = 1048576u;
const PARTS = 4.0;  // to a side of a block of the fine grid, which knows which of them are filled
const LIGHT_TILE = 6.0;  // texels of a probe's light, each way, inside a border of one
const DEPTH_TILE = 8.0;
const LIGHT_SIZE = vec2f(1920.0, 384.0);  // of the pictures, with a tile for each probe
const DEPTH_SIZE = vec2f(2400.0, 480.0);

// Metres between probes.
fn apart(k: u32) -> f32 {
    return select(4.0, 1.0, k == 0u);
}

// A direction as a point of a square from -1 to 1, and back: an octahedron unfolded.
fn unfolded(d: vec3f) -> vec2f {
    let p = d.xz / (abs(d.x) + abs(d.y) + abs(d.z));
    let folded = (1.0 - abs(p.yx)) * select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
    return select(folded, p, d.y >= 0.0);
}

fn direction(p: vec2f) -> vec3f {
    let y = 1.0 - abs(p.x) - abs(p.y);
    let folded = (1.0 - abs(p.yx)) * select(vec2f(-1.0), vec2f(1.0), p >= vec2f(0.0));
    let xz = select(folded, p, y >= 0.0);
    return normalize(vec3f(xz.x, y, xz.y));
}

// A probe keeps its place in the store while the grid moves on past it.
fn stored_at(cell: vec3i) -> vec3u {
    return vec3u(((cell % PROBES) + PROBES) % PROBES);
}

fn probe_number(k: u32, at: vec3u) -> u32 {
    return at.x + u32(PROBES.x) * (at.y + u32(PROBES.y) * at.z) + k * PROBE_COUNT;
}

// Its tile in the pictures.
fn tile_of(k: u32, at: vec3u) -> vec2f {
    return vec2f(f32(at.x + u32(PROBES.x) * at.y), f32(at.z + u32(PROBES.z) * k));
}

struct Gathered {
    light: vec3f,
    sure: f32,  // 0 where no probe can see the place
}

// A surface that asks the probes of a grid.
struct Asking {
    k: u32,
    pos: vec3f,
    normal: vec3f,
    p: vec3f,         // a little out from it
    base: vec3f,      // the low corner of the cube of probes it is in, in steps
    home: vec3f,      // and where the store has that
    to_light: vec2f,  // its texel in a tile of light
}

// What the probe at one corner of the cube says, times its share.
fn says(a: Asking, corner: vec3f, share: f32) -> vec4f {
    let grid = vec3f(PROBES);
    let on = a.home + corner;
    let at = select(on, vec3f(0.0), on >= grid);
    let moved = unpack4x8snorm(probe_moved[u32(at.x + grid.x * (at.y + grid.y * at.z)) + a.k * PROBE_COUNT]);
    if moved.w <= 0.0 {
        return vec4f(0.0);  // buried: not worth reading what it has
    }
    let probe = (a.base + corner + moved.xyz * 0.5) * apart(a.k);
    let facing = max(dot(normalize(probe - a.pos), a.normal) * 0.5 + 0.5, 0.17);
    let out = a.p - probe;
    let tile = vec2f(at.x + grid.x * at.y, at.z + grid.z * f32(a.k));
    let in_depth = tile * (DEPTH_TILE + 2.0) + 1.0 + (unfolded(out) * 0.5 + 0.5) * DEPTH_TILE;
    let known = textureSampleLevel(probe_depth, smp, in_depth / DEPTH_SIZE, 0.0).rg;
    // the most of what lies that way that can be farther off (Chebyshev), sharpened. A wall seen aslant
    // is near and far at once, and would let through what is behind it: so much spread and no more
    let past = max(length(out) - known.x, 0.0);
    let spread = clamp(known.y - known.x * known.x, 0.000001, 0.02 * apart(a.k));
    let part = spread / (spread + past * past);
    // and one that hardly sees the place has next to no say beside one that does
    var seen = part * part * part;
    seen = select(seen, seen * seen * seen / 0.04, seen < 0.2);
    let light = textureSampleLevel(probe_light, smp, (tile * (LIGHT_TILE + 2.0) + a.to_light) / LIGHT_SIZE, 0.0).rgb;
    return vec4f(light, 1.0) * share * facing * facing * seen;
}

// What the probes round a place say comes to a surface there: each as much as it is near, in front
// of the surface, and has a clear view of it. The four are the corners of the one of the six
// tetrahedra of their cube that the place is in: half as many to ask as all eight corners. (They are
// asked one by one, not in a loop, which cards are slower at.)
fn gathered(k: u32, pos: vec3f, normal: vec3f, view: vec3f) -> Gathered {
    var sum = asked_from(k, pos, normal, (normal * 0.2 + view * 0.08) * apart(k));
    if sum.w < 0.02 {
        // in a corner all four may be behind walls: then those a step out into the room
        sum += 0.05 * asked_from(k, pos, normal, (normal * 0.6 + view * 0.3) * apart(k));
    }
    return Gathered(sum.rgb / max(sum.w, 0.0000001), smoothstep(0.0, 0.0002, sum.w));
}

fn asked_from(k: u32, pos: vec3f, normal: vec3f, out: vec3f) -> vec4f {
    let p = pos + out;
    let base = floor(p / apart(k));
    let part = p / apart(k) - base;
    let home = base - floor(base / vec3f(PROBES)) * vec3f(PROBES);
    let a = Asking(k, pos, normal, p, base, home, (unfolded(normal) * 0.5 + 0.5) * LIGHT_TILE + 1.0);
    // from the low corner to the high one, first along the axis that the place is farthest on
    let x_y = part.x >= part.y;
    let y_z = part.y >= part.z;
    let x_z = part.x >= part.z;
    let first = vec3f(vec3<bool>(x_y && x_z, !x_y && y_z, !x_z && !y_z));
    let last = vec3f(vec3<bool>(!x_y && !x_z, x_y && !y_z, x_z && y_z));
    let high = dot(part, first);
    let low = dot(part, last);
    let mid = part.x + part.y + part.z - high - low;
    return says(a, vec3f(0.0), 1.0 - high) + says(a, first, high - mid) + says(a, 1.0 - last, mid - low) + says(a, vec3f(1.0), low);
}

// The same from the fine grid, and from the wide one past its edge. The last is how much of it is
// known: 0 past both.
fn bounced(pos: vec3f, normal: vec3f, view: vec3f) -> vec4f {
    if bounce.middle.w < 0.5 {
        return vec4f(0.0);
    }
    var sum = vec3f(0.0);
    var left = 1.0;
    for (var k = 0u; k < 2u; k++) {
        // steps of the grid from here to its edge
        let within = vec3f(PROBES) * 0.5 - abs(pos - bounce.middle.xyz) / apart(k);
        let share = smoothstep(1.3, 2.8, min(within.x, within.z)) * smoothstep(1.3, 1.9, within.y);
        if share > 0.0 {
            let found = gathered(k, pos, normal, view);
            let part = left * share * found.sure;
            sum += found.light * part;
            left -= part;
        }
        if left < 0.004 {
            break;
        }
    }
    // a flash of lightning is over before the probes could take it in
    let flash = clamp(frame.sky_light.g / max(bounce.sky.g, 0.0001), 1.0, 3.0);
    return vec4f(sum * flash, 1.0 - left);
}

// How much more of it an eye takes in where there is little of it, as in a room by day: eyes open up
// there, and a picture does not.
fn eased(light: vec3f) -> f32 {
    let share = dot(light, vec3f(0.33)) / max(dot(frame.sky_light.rgb, vec3f(0.33)), 0.0001);
    return pow(clamp(share, 0.02, 1.0), -0.45);
}

// ---- the blocks ----

struct Cut {
    grid: u32,
    axis: u32,  // looked along
}

@group(3) @binding(0) var<uniform> cut: Cut;
@group(3) @binding(1) var<storage, read_write> blocks: array<atomic<u32>>;

struct CutOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) uv: vec2f,
}

// The grid seen flat along one axis, a block to a pixel.
@vertex
fn vs_cut(in: In) -> CutOut {
    let world = placed(in);
    let g = (world - bounce.low[cut.grid].xyz) / bounce.low[cut.grid].w;
    var flat = vec3f(g.z, g.y, g.x / f32(BLOCKS.x));
    if cut.axis == 1u {
        flat = vec3f(g.x, g.z, g.y / f32(BLOCKS.y));
    } else if cut.axis == 2u {
        flat = vec3f(g.x, g.y, g.z / f32(BLOCKS.z));
    }
    var out: CutOut;
    out.clip = vec4f(flat.xy / 64.0 - 1.0, flat.z, 1.0);
    out.pos = world;
    out.normal = (mat4x4f(in.m0, in.m1, in.m2, in.m3) * vec4f(in.normal, 0.0)).xyz;
    out.color = in.color;
    out.uv = in.uv;
    return out;
}

fn part_of(at: vec3f) -> u32 {
    let c = vec3u(clamp(at, vec3f(0.0), vec3f(PARTS - 1.0)));
    return c.x + 4u * (c.y + 4u * c.z);
}

// Each face goes in from the axis that sees most of it, so that it has no holes.
fn faces_axis(across: vec3f, down: vec3f) -> bool {
    let n = abs(cross(across, down));
    return n[cut.axis] >= max(n.x, max(n.y, n.z)) * 0.999;
}

// A block is a word: whether it is there, its colour, its normal and whether it is ground. After those
// of both grids come two words for each block of the fine one, a bit to each of its parts: a window's
// bars are thinner than a block and would shut it.
//
// Where two faces share a block the greater number stays, whichever the card draws first, so that
// a picture is the same every time.
fn set_block(pos: vec3f, normal: vec3f, albedo: vec3f, ground: bool) {
    let g = (pos - bounce.low[cut.grid].xyz) / bounce.low[cut.grid].w;
    let at = vec3i(floor(g));
    if any(at < vec3i(0)) || any(at >= BLOCKS) {
        return;
    }
    let c = vec3u(sqrt(clamp(albedo, vec3f(0.0), vec3f(0.9))) * vec3f(31.0, 63.0, 31.0) + 0.5);
    let n = vec2u((unfolded(normalize(normal)) * 0.5 + 0.5) * 127.0 + 0.5);
    let told = 0x80000000u | (c.g << 25u) | (c.r << 20u) | (c.b << 15u) | (n.x << 8u) | (n.y << 1u) | u32(ground);
    let place = u32(at.x + BLOCKS.x * (at.y + BLOCKS.y * at.z));
    atomicMax(&blocks[place + cut.grid * BLOCK_COUNT], told);
    if cut.grid == 0u {
        let part = part_of(fract(g) * PARTS);
        atomicOr(&blocks[2u * (BLOCK_COUNT + place) + (part >> 5u)], 1u << (part & 31u));
    }
}

@fragment
fn fs_cut(in: CutOut) {
    let texel = textureSample(picture, smp, in.uv);
    if !faces_axis(dpdx(in.pos), dpdy(in.pos)) || texel.a < 0.4 {
        discard;
    }
    set_block(in.pos, in.normal, texel.rgb * in.color, false);
}

// The ground in plain: which of its pictures it wears, told as fs_ground does without the detail.
@fragment
fn fs_cut_ground(in: CutOut) {
    let map = textureSample(ground_map, smp, in.pos.xz / vec2f(textureDimensions(ground_map)) + 0.5);
    if !faces_axis(dpdx(in.pos), dpdy(in.pos)) {
        discard;
    }
    let base = normalize(in.normal);
    let p = in.pos.xz;
    let worn = array<vec3f, 4>(
        textureSampleLevel(ground_color, smp, p / 37.0, 0, 6.0).rgb,
        textureSampleLevel(ground_color, smp, p / 47.0, 1, 6.0).rgb,
        textureSampleLevel(ground_color, smp, p / 4.0, 2, 8.0).rgb,
        textureSampleLevel(ground_color, smp, p / 8.0, 3, 8.0).rgb,
    );
    let broad = noise(p * 0.017);
    var moss = frame.moss_tint.rgb * worn[0] * mix(vec3f(0.34, 0.52, 0.30), vec3f(0.52, 0.62, 0.34), smoothstep(0.25, 0.75, broad));
    if frame.cover.w > 0.0 {
        moss = mix(frame.moss_tint.rgb * worn[0], growth(p), grown(p, worn_by(map.b)));
    }
    let rocky = clamp(1.0 - smoothstep(0.76, 0.91, base.y) + smoothstep(0.66, 0.82, noise(p * 0.045)) * 0.85, 0.0, 1.0);
    let sandy = select(1.0 - smoothstep(0.6, 1.8, in.pos.y + (noise(p * 0.07) - 0.5) * 1.8), map.a, frame.sand_tint.w > 0.5);
    var color = mix(mix(moss, worn[1] * 0.72 * frame.rock_tint.rgb, rocky), worn[2] * 0.72 * frame.sand_tint.rgb, sandy);
    color = mix(color, worn[2] * vec3f(0.5, 0.42, 0.34), smoothstep(0.3, 0.7, map.r));
    color = mix(color, worn[3], smoothstep(46.0, 60.0, in.pos.y + broad * 16.0 - 8.0) * smoothstep(0.55, 0.8, base.y) * (1.0 - frame.moss_tint.w));
    set_block(in.pos, base, color * in.color.r, true);
}

// ---- the rays ----

@group(3) @binding(2) var<storage, read> there_are: array<u32>;   // the blocks, to be read
@group(3) @binding(3) var<storage, read> asked: array<u32>;   // which probes, and how
@group(3) @binding(4) var<storage, read_write> found: array<u32>;  // what they found, until `store` has it
@group(3) @binding(5) var light_out: texture_storage_2d<rgba16float, write>;
@group(3) @binding(6) var depth_out: texture_storage_2d<rgba16float, write>;
@group(3) @binding(7) var<storage, read_write> moved_out: array<u32>;

const RAYS = 256u;
const ANEW = 0x80000000u;   // on a probe's number: what it knew before does not count
const FIRST = 0x40000000u;  // nor does what the others know
const FOUND = 137u;         // numbers to a probe in `found`: its place, 36 lights and 64 depths

struct Met {
    t: f32,
    what: u32,  // the block, or 0 for nothing
}

fn block_at(k: u32, at: vec3i) -> u32 {
    return there_are[u32(at.x + BLOCKS.x * (at.y + BLOCKS.y * at.z)) + k * BLOCK_COUNT];
}

// How far into a block of the fine grid a ray meets a filled part of it, in blocks, or -1. It comes in
// at `p`, from 0 to 1 each way.
fn part_met(at: vec3i, p: vec3f, way: vec3f, per: vec3f) -> f32 {
    let place = 2u * (BLOCK_COUNT + u32(at.x + BLOCKS.x * (at.y + BLOCKS.y * at.z)));
    let filled = vec2u(there_are[place], there_are[place + 1u]);
    let q = p * PARTS;
    var c = clamp(floor(q), vec3f(0.0), vec3f(PARTS - 1.0));
    let steps = sign(way);
    var next = select(q - c, c + 1.0 - q, way > vec3f(0.0)) * per;
    var t = 0.0;
    for (var i = 0; i < 10; i++) {
        let part = part_of(c);
        if (filled[part >> 5u] & (1u << (part & 31u))) != 0u {
            return t / PARTS;
        }
        if next.x <= next.y && next.x <= next.z {
            t = next.x;
            next.x += per.x;
            c.x += steps.x;
        } else if next.y <= next.z {
            t = next.y;
            next.y += per.y;
            c.y += steps.y;
        } else {
            t = next.z;
            next.z += per.z;
            c.z += steps.z;
        }
        if any(c < vec3f(0.0)) || any(c >= vec3f(PARTS)) {
            break;
        }
    }
    return -1.0;
}

// From block to block along a ray, until one that is there or the grid's edge. The one it starts in
// does not count.
fn march(k: u32, start: vec3f, way: vec3f, most: f32) -> Met {
    let size = bounce.low[k].w;
    let p = (start - bounce.low[k].xyz) / size;
    var at = vec3i(floor(p));
    if any(at < vec3i(0)) || any(at >= BLOCKS) {
        return Met(0.0, 0u);
    }
    let steps = vec3i(sign(way));
    let per = 1.0 / max(abs(way), vec3f(0.00001));
    var next = select(p - floor(p), 1.0 - (p - floor(p)), way > vec3f(0.0)) * per;
    let end = most / size;
    for (var i = 0; i < 320; i++) {
        var t = next.z;
        if next.x <= next.y && next.x <= next.z {
            t = next.x;
            next.x += per.x;
            at.x += steps.x;
        } else if next.y <= next.z {
            t = next.y;
            next.y += per.y;
            at.y += steps.y;
        } else {
            next.z += per.z;
            at.z += steps.z;
        }
        if t > end || any(at < vec3i(0)) || any(at >= BLOCKS) {
            return Met(min(t, end) * size, 0u);
        }
        let what = block_at(k, at);
        if what != 0u {
            var into = 0.0;
            if k == 0u {
                into = part_met(at, clamp(p + way * t - vec3f(at), vec3f(0.0), vec3f(1.0)), way, per);
            }
            if into >= 0.0 {
                return Met((t + into) * size, what);
            }
        }
    }
    return Met(end * size, 0u);
}

// The light that comes off a block towards where a ray came from.
fn thrown_back(k: u32, met: Met, pos: vec3f, way: vec3f, first: bool) -> vec3f {
    let w = met.what;
    let c = vec3f(f32((w >> 20u) & 31u) / 31.0, f32((w >> 25u) & 63u) / 63.0, f32((w >> 15u) & 31u) / 31.0);
    var albedo = c * c;
    var normal = direction(vec2f(f32((w >> 8u) & 127u), f32((w >> 1u) & 127u)) / 127.0 * 2.0 - 1.0);
    // a wall may be thinner than a block, and is then known by one of its sides
    if dot(normal, way) > 0.0 {
        normal = -normal;
    }
    let size = bounce.low[k].w;
    let out = pos + normal * size * select(1.0, 0.5, k == 0u);
    if frame.haze.w > 0.0 && normal.y > 0.5 && out.y > water_level() {
        albedo = mix(albedo, SNOW, frame.haze.w * open_above(out, normal));
    }
    // the bed of deep water is dim
    albedo *= exp(-1.2 * max(under_water(pos), 0.0));
    var light = vec3f(0.0);
    let facing = dot(normal, frame.sun.xyz);
    if facing > 0.0 {
        let wide = frame.far_light * vec4f(pos + normal * 0.25, 1.0);
        let uv = wide.xy * vec2f(0.5, -0.5) + 0.5;
        var shade = 1.0;
        if all(abs(wide.xy) < vec2f(1.0)) {
            shade = textureSampleCompareLevel(shadow_map, shadow_smp, uv, 1, wide.z - 0.0004);
        }
        // doors and all else that moves are in the blocks alone
        if shade > 0.0 && march(k, out, frame.sun.xyz, 32.0 * size).what == 0u {
            light += frame.sun_color.rgb * facing * shade;
        }
    }
    for (var i = 0u; i < frame.lamp_count.x; i++) {
        let lamp = frame.lamps[i];
        if all(out >= lamp.low.xyz) && all(out <= lamp.high.xyz) {
            let away = lamp.at.xyz - out;
            let far = max(length(away), 0.001);
            var fade = clamp(1.0 - pow(far / lamp.at.w, 4.0), 0.0, 1.0);
            let beam = vec2f(lamp.low.w, lamp.high.w);
            if any(beam != vec2f(0.0)) {
                fade *= smoothstep(0.82, 0.97, dot(-away / far, normalize(vec3f(beam.x, -0.1, beam.y))));
            }
            light += lamp.color.rgb * max(dot(normal, away / far), 0.0) * fade * fade / max(far, 1.0);
        }
    }
    if !first {
        let more = bounced(out, normal, normal);
        light += more.rgb * more.w;
    }
    return albedo * light;
}

// How many of the blocks round a place are there.
fn crowded(k: u32, p: vec3f) -> f32 {
    let at = vec3i(floor((p - bounce.low[k].xyz) / bounce.low[k].w));
    var sum = 0.0;
    for (var i = 0; i < 27; i++) {
        let by = at + vec3i(i % 3, i / 3 % 3, i / 9) - 1;
        if all(by >= vec3i(0)) && all(by < BLOCKS) && block_at(k, by) != 0u {
            sum += select(1.0, 4.0, i == 13);
        }
    }
    return sum;
}

// Where a probe hangs, as shares of half a step from its place in the grid: out of the ground and
// clear of walls. The last is 0 for one too deep in the ground to be of use.
fn hung(k: u32, cell: vec3i) -> vec4f {
    let side = apart(k);
    let size = bounce.low[k].w;
    var home = vec3f(cell) * side;
    var lift = 0.0;
    let over = march(k, home, normalize(vec3f(0.001, 1.0, 0.0013)), 1000.0);
    if (over.what & 1u) != 0u {
        lift = over.t + size * 1.6;
        if lift > side * 0.5 {
            return vec4f(0.0);
        }
    }
    var best = vec3f(0.0, lift, 0.0);
    var least = crowded(k, home + best);
    for (var i = 0; i < 27 && least > 0.0; i++) {
        let by = vec3f(vec3i(i % 3, i / 3 % 3, i / 9) - 1) * side * 0.3 + vec3f(0.0, lift, 0.0);
        if by.y > side * 0.5 {
            continue;
        }
        // (a clear place farther off is worth more than a crowded one at hand)
        let cost = crowded(k, home + by) + length(by) / side * 0.5;
        if cost < least {
            least = cost;
            best = by;
        }
    }
    return vec4f(best / (side * 0.5), 1.0);
}

var<workgroup> rays: array<vec4f, 256>;  // the light along each, and how far it went
var<workgroup> ways: array<vec3f, 256>;
var<workgroup> place: vec4f;

// Evenly over the sphere, the same for every probe and every time, so that light does not flicker.
fn ray_way(i: u32) -> vec3f {
    let y = 1.0 - (2.0 * f32(i) + 1.0) / f32(RAYS);
    let turn = f32(i) * 2.399963 + 0.4;
    let r = sqrt(1.0 - y * y);
    return vec3f(cos(turn) * r, y, sin(turn) * r);
}

fn cell_of(k: u32, number: u32) -> vec3i {
    let n = i32(number);
    let at = vec3i(n % PROBES.x, n / PROBES.x % PROBES.y, n / (PROBES.x * PROBES.y));
    let corner = bounce.first[k].xyz;
    return corner + (((at - corner) % PROBES) + PROBES) % PROBES;
}

@compute @workgroup_size(64)
fn trace(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_index) me: u32) {
    let told = asked[group.x];
    let number = told & 0xffffffu;
    let k = number / PROBE_COUNT;
    let cell = cell_of(k, number % PROBE_COUNT);
    if me == 0u {
        place = hung(k, cell);
    }
    let there = workgroupUniformLoad(&place);
    let hangs = (vec3f(cell) + there.xyz * 0.5) * apart(k);
    let to = group.x * FOUND;
    if me == 0u {
        found[to] = pack4x8snorm(there);
    }
    if there.w > 0.0 {
        for (var i = me; i < RAYS; i += 64u) {
            let way = ray_way(i);
            ways[i] = way;
            var grid = k;
            var met = march(k, hangs, way, select(1000.0, 8.0, k == 0u));
            if met.what == 0u && k == 0u {
                // on through the wide grid, in longer strides
                grid = 1u;
                let on = met.t + 0.5;
                met = march(1u, hangs + way * on, way, 1000.0);
                met.t += on;
            }
            var light = mix(frame.ground_light.rgb, frame.sky_light.rgb, smoothstep(-0.05, 0.05, way.y));
            if met.what != 0u {
                light = thrown_back(grid, met, hangs + way * met.t, way, (told & FIRST) != 0u);
            } else {
                met.t = 1000.0;
            }
            rays[i] = vec4f(light, met.t);
        }
    }
    workgroupBarrier();
    let old = select(0.6, 0.0, (told & ANEW) != 0u);
    let tile = vec2i(tile_of(k, stored_at(cell)));
    for (var i = me; i < 100u; i += 64u) {
        let deep = i >= 36u;
        let n = select(i32(i), i32(i) - 36, deep);
        let wide = select(i32(LIGHT_TILE), i32(DEPTH_TILE), deep);
        let texel = vec2i(n % wide, n / wide);
        let way = direction((vec2f(texel) + 0.5) / f32(wide) * 2.0 - 1.0);
        var sum = vec4f(0.0);
        for (var j = 0u; j < RAYS; j++) {
            var share = max(dot(way, ways[j]), 0.0);
            if deep {
                share = pow(share, 90.0);
                // (to the middle of what was met: the face it was made of is somewhere in it)
                let far = min(rays[j].w + select(0.5, 0.03, k == 0u), apart(k) * 2.0);
                sum += vec4f(far, far * far, 0.0, 1.0) * share;
            } else {
                sum += vec4f(rays[j].rgb, 1.0) * share;
            }
        }
        var now = sum.rgb / max(sum.w, 0.00001);
        let at = tile * (wide + 2) + 1 + texel;
        if deep {
            now = mix(now, textureLoad(probe_depth, at, 0).rgb, old);
            found[to + 73u + u32(n)] = pack2x16float(now.rg);
        } else {
            now = mix(now, textureLoad(probe_light, at, 0).rgb, old);
            found[to + 1u + 2u * u32(n)] = pack2x16float(now.rg);
            found[to + 2u + 2u * u32(n)] = pack2x16float(vec2f(now.b, 0.0));
        }
    }
}

// The texel inside a tile that a texel of its border stands for: over the edge of the unfolded
// octahedron is the same edge, the other way about.
fn wrapped_in(p: vec2i, wide: i32) -> vec2i {
    var at = p - 1;
    if at.x < 0 || at.x >= wide {
        at = vec2i(clamp(at.x, 0, wide - 1), wide - 1 - at.y);
    }
    if at.y < 0 || at.y >= wide {
        at = vec2i(wide - 1 - at.x, clamp(at.y, 0, wide - 1));
    }
    return at;
}

// What `trace` found goes into the pictures, which it reads and so could not write.
@compute @workgroup_size(10, 10)
fn store(@builtin(workgroup_id) group: vec3u, @builtin(local_invocation_id) me: vec3u) {
    let number = asked[group.x] & 0xffffffu;
    let k = number / PROBE_COUNT;
    let n = number % PROBE_COUNT;
    let at = vec3u(n % u32(PROBES.x), n / u32(PROBES.x) % u32(PROBES.y), n / u32(PROBES.x * PROBES.y));
    let tile = vec2i(tile_of(k, at));
    let first = group.x * FOUND;
    if all(me.xy == vec2u(0u)) {
        moved_out[number] = found[first];
    }
    let p = vec2i(me.xy);
    let deep = wrapped_in(p, i32(DEPTH_TILE));
    let far = unpack2x16float(found[first + 73u + u32(deep.x + deep.y * i32(DEPTH_TILE))]);
    textureStore(depth_out, tile * (i32(DEPTH_TILE) + 2) + p, vec4f(far, 0.0, 0.0));
    if all(p < vec2i(i32(LIGHT_TILE) + 2)) {
        let lit = wrapped_in(p, i32(LIGHT_TILE));
        let i = first + 1u + 2u * u32(lit.x + lit.y * i32(LIGHT_TILE));
        textureStore(light_out, tile * (i32(LIGHT_TILE) + 2) + p, vec4f(unpack2x16float(found[i]), unpack2x16float(found[i + 1u]).x, 0.0));
    }
}
