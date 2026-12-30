struct Lamp {
    at: vec4f,     // w is how far it reaches
    color: vec4f,  // w is the share of the sky's light that gets into its room
    low: vec4f,    // the room's corners: nothing outside them is lit by it
    high: vec4f,
}

struct Frame {
    view_proj: mat4x4f,   // of places told from the eye: `on_screen`
    inverse: mat4x4f,     // and back to them
    light: mat4x4f,       // the sun's view of the square close by
    far_light: mat4x4f,   // and of the wide one
    sun: vec4f,           // direction to the sun; w is seconds since the start
    eye: vec4f,
    sky_light: vec4f,     // light falling from above
    ground_light: vec4f,  // and coming back off the ground
    lamps: array<Lamp, 8>,
    lamp_count: vec4u,
    sun_color: vec4f,     // the sun's light, or the moon's
    zenith: vec4f,        // w is 1 when the sky is worked out from the hour
    horizon: vec4f,       // w is how far into the night it is
    glow: vec4f,          // toward a low sun; w is how much of it leaves and blades let through
    real_sun: vec4f,      // w is 1 when the picture is graded after
    people: vec4u,        // whom leaves give way to: x is how many
    balls: array<vec4f, 8>,  // round each of them
    spans: array<vec4u, 8>,  // where each one's limbs are: first, count
    limbs: array<Limb, 128>,
    water: vec4f,                // its level, 1 when there is water, how many rings and contacts
    rings: array<vec4f, 48>,     // x, z, seconds old, strength: above zero it threw spray
    contacts: array<vec4f, 24>,  // x, z, how thick: where someone stands through the surface
    open: mat4x4f,        // the rain's view of what it reaches
    falling: vec4f,       // the way it falls; w is how many metres deep that view is
    blown: vec4f,         // how far drops have blown along x and z, and flakes
    weather: vec4f,       // the rain, how wet it is, the cloud, how dark by night or by cloud
    haze: vec4f,          // how much thicker the haze is, seconds drops have fallen, snow in the air and lying
    fog: vec4f,           // 1 where a side's view is drawn, half the ground, what a metre is of fog_map, the ground's end on it
    surf: vec4f,          // a sea's waves (shore.wgsl): how high, seconds between, how far up they run, 1 when there are any
    sea: vec4f,           // the colour of deep water, and how thick it is
    moss_tint: vec4f,     // w is 1 where no snow lies on the heights
    rock_tint: vec4f,
    sand_tint: vec4f,     // w is 1 when ground_map says in alpha where sand is
    across: vec4f,        // metres each ground picture covers where a place has its own: earth, rock, sand and wet sand; or 0
    own: vec4f,           // the game's own light: 1 when there is one, how thick its fog is, how much light is white
    fill: vec4f,          // the way to its second light,
    fill_color: vec4f,    // that light,
    ambient: vec4f,       // the light from all round,
    mist: vec4f,          // what its fog fades into
    background: vec4f,    // and what is behind everything
    rim: vec4f,           // its light on edges
    caustic: vec4f,       // light dancing as under water: how strong, one over a patch's size, how fast, under what height
    gaze: vec4f,          // the way the camera looks; w is 1 when it has no perspective
    cover: vec4f,         // what grows over a place's own ground (cover.wgsl): its colour, and how much there is
    parch: vec4f,         // that where it is dry, and metres that its picture covers
    tufts: vec4f,         // how far off the last of the grass stands
    wind: vec4f,          // the way it blows along x and z, how hard, 0 to 1, and how many gusts have gone by (wind.wgsl)
}

struct Limb {
    a: vec4f,  // w is its radius
    b: vec4f,
}

@group(0) @binding(0) var<uniform> frame: Frame;
@group(0) @binding(1) var smp: sampler;
@group(0) @binding(2) var ground_color: texture_2d_array<f32>;  // moss, rock, sand, snow
@group(0) @binding(3) var ground_normal: texture_2d_array<f32>;
@group(0) @binding(4) var sky: texture_2d<f32>;                 // already toned for the screen
@group(0) @binding(5) var shadow_map: texture_depth_2d_array;
@group(0) @binding(6) var shadow_smp: sampler_comparison;
@group(0) @binding(7) var<storage, read> bones: array<mat4x4f>;  // of those in a pose
@group(0) @binding(8) var open_map: texture_depth_2d;  // how far the rain falls
@group(0) @binding(9) var ground_map: texture_2d<f32>;  // a metre a texel: road, how far from its middle, gravel
@group(0) @binding(10) var fog_map: texture_2d<f32>;  // red where a side has ever seen the ground, green where it does now
@group(0) @binding(11) var fine: texture_2d_array<f32>;  // what is too small for a thing's own pictures (fine.rs)
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var relief: texture_2d<f32>;
@group(1) @binding(2) var shine_map: texture_2d<f32>;  // green is roughness, blue metalness
@group(1) @binding(3) var glow_map: texture_2d<f32>;
@group(1) @binding(4) var<uniform> surface: Surface;

struct Surface {
    glow: vec4f,   // w is 1 when the material says how it shines
    shine: vec4f,  // x is its roughness, y its metalness, z how much of the ground lies on it (cover.wgsl)
    skin: vec4f,   // the colour of the face that is painted on it; w is 1 when there is one
    hair: vec4f,   // and of its hair
    eyes: array<vec4f, 2>,  // for each eye of it, what takes a way on the picture to how far across the eye and up
                            // it that goes, where half of it is 1
    pupils: vec4f,          // and the middle of each on the picture; -1 for none
    head: array<vec4f, 3>,  // what takes a place on its mesh to where that is on its head (`on_head`)
}

// How much of a pixel is skin, 0 to 1, which way it would face with no relief, and whether it is somebody's
// and no eye, that is skin, hair or cloth, which mirror next to nothing: `shaded` says.
var<private> fair: f32 = 0.0;
var<private> under: vec3f;
var<private> dull: f32 = 0.0;
// Whether it is of what is pulled by bones, as all of that is, and how much of it is under other hair, which
// leaves it dark: `fs_skinned` does. (For the others the card's compiler leaves all of this out.)
var<private> posed: bool = false;
// Where on a head it is, its height being 1: to its left, up from its joint, and ahead. Far under it for what has none.
var<private> on_head: vec3f = vec3f(0.0, -9.0, 0.0);
// And how much of it is skin, and cloth.
var<private> bare: f32 = 0.0;
var<private> cloth: f32 = 0.0;
var<private> hidden: f32 = 0.0;

// How far across an eye and up it a way on the picture goes.
fn in_eye(by: vec4f, way: vec2f) -> vec2f {
    return vec2f(dot(by.xy, way), dot(by.zw, way));
}

const PI = 3.14159265;
const BENDS = 16u;   // on thing.y, over the look
const WORN = 32u;    // and this: what its clothes have been through is just before its bones
const HAIR = 64u;    // and this: how far the ends of its hair, a tail of it, its hem, its sleeves and its hair have
                     // swung, `TOLD` matrices, is just before them, after that
const TOLD = 6u;     // (`loose.rs`)
const PICKED = 128u; // and this: lit round its edges, as something picked is
const HIT = 256u;    // and this: blinking white, as something just hit is
const WAVES = 512u;  // and this: bent by a wave, which way and how much being where others have their piece's middle
const PRESSED = 16u; // over so many bits of it, how many things press on it: as many matrices, before all of those
const STRANDS = 1024u;  // and this: hairs are drawn over its hair (strands.wgsl)
const CLEAR = 0.08;  // leaves keep this far off a limb

struct In {
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) uv: vec2f,
    @location(4) m0: vec4f,
    @location(5) m1: vec4f,
    @location(6) m2: vec4f,
    @location(7) m3: vec4f,
    @location(8) thing: vec2u,  // id for `look`, and how to treat the surface
    @location(13) piece: vec3f,  // the middle of the leaf or blade this is part of
    @location(14) tint: vec4f,   // multiplies its colours; how solid it is counts only for what is seen through
    @location(15) wave: vec4f,   // how far through its wave it is, how far it swings, the radians of wave along it; its glow
}

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) thing: vec2u,
    @location(5) thrown: vec4f,  // what `bounced` says, for grass, weed and leaves alone
    @location(7) @interpolate(flat) glow: f32,  // light it gives off in its own colours
}

// How far `p` is from the middle line of a limb, and the nearest point on it.
fn nearest(p: vec3f, limb: Limb) -> vec3f {
    let along = limb.b.xyz - limb.a.xyz;
    let t = clamp(dot(p - limb.a.xyz, along) / max(dot(along, along), 0.0001), 0.0, 1.0);
    return limb.a.xyz + along * t;
}

// The nearest points of two stretches of line: how far along the first, and the point on each.
struct Near { s: f32, on: vec3f, at: vec3f }
fn closest(p: vec3f, u: vec3f, q: vec3f, v: vec3f) -> Near {
    let r = p - q;
    let a = max(dot(u, u), 0.000001);
    let e = max(dot(v, v), 0.000001);
    let b = dot(u, v);
    let c = dot(u, r);
    let f = dot(v, r);
    let d = a * e - b * b;
    var s = 0.0;
    if d > 0.000001 {
        s = clamp((b * f - c * e) / d, 0.0, 1.0);
    }
    let t = clamp((b * s + f) / e, 0.0, 1.0);
    s = clamp((b * t - c) / a, 0.0, 1.0);
    return Near(s, p + u * s, q + v * t);
}

// A frond, a leaf or a blade goes out of the way of limbs as one piece: it is taken for the line
// through its middle from toward the root, and that line is pushed sideways, clear of them. What
// is nearer the root than where they meet it goes less far, and the root not at all.
fn aside(start: vec3f, root: vec3f, mid: vec3f) -> vec3f {
    let out = mid - root;
    let len = length(out);
    if len < 0.001 {
        return start;
    }
    let u = out / len;
    let base = mid - u * min(len, 0.6);
    let spine = u * (min(len, 0.6) + min(len, 0.5));
    let upright = abs(u.y) > 0.8;
    var side = vec2f(1.0, 0.0);
    if !upright {
        side = normalize(vec2f(-u.z, u.x));
    }
    var push = vec2f(0.0);
    var met = 1.0;
    for (var g = 0u; g < frame.people.x; g++) {
        if distance(mid, frame.balls[g].xyz) > frame.balls[g].w + 0.6 + CLEAR {
            continue;
        }
        let span = frame.spans[g];
        for (var i = span.x; i < span.x + span.y; i++) {
            let limb = frame.limbs[i];
            // (most are nowhere near the piece: seen at a glance)
            let half = (limb.b.xyz - limb.a.xyz) * 0.5;
            let gap = limb.a.xyz + half - mid;
            let far = length(half) + 0.6 + limb.a.w + CLEAR;
            if dot(gap, gap) > far * far {
                continue;
            }
            let near = closest(base + vec3f(push.x, 0.0, push.y), spine, limb.a.xyz, limb.b.xyz - limb.a.xyz);
            let d = near.on - near.at;
            let r = limb.a.w + CLEAR;
            if dot(d, d) >= r * r {
                continue;
            }
            var way = side;
            if upright {
                way = normalize(d.xz + vec2f(0.0001, 0.0));
            }
            let off = dot(d.xz, way);
            let need = sqrt(max(r * r - d.y * d.y, 0.0)) - abs(off);
            push += way * select(1.0, -1.0, off < 0.0) * max(need, 0.0) * limb.b.w;
            met = min(met, max(near.s, 0.2));
        }
    }
    let reach = max(dot(base + spine * met - root, u), 0.15);
    let w = clamp(dot(start - root, u) / reach, 0.0, 1.0);
    var p = start;
    let moved = push * w;
    p = vec3f(p.x + moved.x, max(p.y - length(moved) * 0.3, min(p.y, root.y + 0.02)), p.z + moved.y);
    return p;
}

// Whether a point is inside somebody: what was not bent out of the way is not drawn there.
fn inside(p: vec3f) -> bool {
    for (var g = 0u; g < frame.people.x; g++) {
        if distance(p, frame.balls[g].xyz) > frame.balls[g].w {
            continue;
        }
        let span = frame.spans[g];
        for (var i = span.x; i < span.x + span.y; i++) {
            // (what is only the wake of one gone by hides nothing)
            if frame.limbs[i].b.w >= 1.0 && distance(p, nearest(p, frame.limbs[i])) < frame.limbs[i].a.w {
                return true;
            }
        }
    }
    return false;
}

fn placed(in: In) -> vec3f {
    if (in.thing.y & 15u) == 3u && left_out(in.m3.xyz, in.wave.x) {
        return in.m3.xyz;
    }
    var own = in.pos;
    if (in.thing.y & WAVES) != 0u {
        // a wave runs from the end that stays to the end that swings most, which it moves by the square
        let share = length(in.piece);
        if share > 0.0001 {
            own += in.piece * (in.wave.y * share * sin(in.wave.z * share - in.wave.x));
        }
    }
    var world = (mat4x4f(in.m0, in.m1, in.m2, in.m3) * vec4f(own, 1.0)).xyz;
    let look = in.thing.y & 15u;
    if look == 3u {  // grass lies over in the wind
        world = tufted(blown(in, world, in.pos, in.uv.y), in.m3.xyz, in.wave.x);
    } else if (in.thing.y & SWAYS) != 0u {
        world = blown(in, world, in.pos, 0.0);
    }
    if look == 7u {  // weed goes with the water: a wave runs up it
        let t = frame.sun.w * 0.8 + in.m3.x * 0.5 + in.m3.z * 0.35;
        let far = in.uv.y * in.uv.y * 0.3 * length(in.m1.xyz);
        world += vec3f(sin(t - in.uv.y * 2.2) + 0.5, 0.0, cos(t * 0.7 - in.uv.y * 1.8) * 0.7) * far;
    } else if look == 8u {  // a fish wags its tail, each in its own time
        let wag = sin(frame.sun.w * 13.0 + (in.m3.x + in.m3.z) * 5.0 - in.uv.y * 2.5) * (0.06 + in.uv.y * in.uv.y);
        world += normalize(in.m0.xyz) * wag * length(in.m2.xyz) * 0.12;
    }
    if (in.thing.y & (BENDS | WAVES)) == BENDS {
        let mid = (mat4x4f(in.m0, in.m1, in.m2, in.m3) * vec4f(in.piece, 1.0)).xyz;
        world = aside(world, in.m3.xyz, blown(in, mid, in.piece, 0.5));
    }
    return world;
}

// What a skinned vertex has besides.
struct Pull {
    @location(9) first: u32,    // where its thing's bones begin
    @location(10) bones: vec4u,
    @location(11) weights: vec4f,
    @location(12) hair: f32,  // how much of the swing of its thing's hair it takes; from 2 on, how many links down
                              // a tail of it that is, past 2; below 0, of its clothes: the whole of it says which
                              // piece, and the rest how much
}

// How far a tail of hair is off its place so many links down it, by how far the end of each of its three is.
fn trailed(ends: mat4x4f, down: f32) -> vec3f {
    // a curve through all of them, from the root, which stays (Catmull and Rom's)
    let through = array(-ends[0].xyz, vec3f(0.0), ends[0].xyz, ends[1].xyz, ends[2].xyz, 2.0 * ends[2].xyz - ends[1].xyz);
    let k = min(u32(down), 2u);
    let f = down - f32(k);
    let a = through[k];
    let b = through[k + 1u];
    let c = through[k + 2u];
    let d = through[k + 3u];
    return b + 0.5 * f * (c - a + f * (2.0 * a - 5.0 * b + 4.0 * c - d + f * (3.0 * (b - c) + d - a)));
}

// The vertex carried by the weighted mix of its bones.
fn bent(in: In, pull: Pull) -> In {
    let at = pull.first + pull.bones;
    let blend = bones[at.x] * pull.weights.x + bones[at.y] * pull.weights.y
        + bones[at.z] * pull.weights.z + bones[at.w] * pull.weights.w;
    var out = in;
    out.pos = (blend * vec4f(in.pos, 1.0)).xyz;
    out.normal = (blend * vec4f(in.normal, 0.0)).xyz;
    if (in.thing.y & HAIR) != 0u && pull.hair != 0.0 {
        if pull.hair >= 2.0 {
            out.pos += trailed(bones[pull.first - 5u], pull.hair - 2.0);
        } else if pull.hair > 0.0 {
            // the freest of it goes farther, and later
            let near = bones[pull.first - 1u];
            let ends = bones[pull.first - TOLD];
            let at = vec4f(in.pos, 1.0);
            let off = (near * at).xyz * pull.hair + (ends * at).xyz * pull.hair * pull.hair;
            // it slides over the skull and lifts off it, and never goes into it
            let was = out.pos - vec3f(near[0].w, near[1].w, near[2].w);
            let now = was + off;
            out.pos += now * max(length(was) * 0.97 / max(length(now), 0.00001), 1.0) - was;
        } else {
            let hem = bones[pull.first - 4u + u32(-pull.hair)];
            let much = fract(-pull.hair);
            let off = (hem * vec4f(in.pos, 1.0)).xyz * much;
            // cloth lies on the body, and comes away from it but not into it
            let out_of = normalize(out.normal);
            // (and ripples in the air that goes past it)
            let ripple = (0.5 + 0.5 * sin(frame.sun.w * 11.0 + dot(in.pos, vec3f(23.0, 9.0, 17.0)))) * 0.0016 * hem[3].w * much * much;
            out.pos += off - out_of * (min(dot(off, out_of), 0.0) * 0.85 - ripple);
        }
    }
    let presses = in.thing.y >> PRESSED;
    if presses != 0u {
        let sway = select(0u, TOLD, (in.thing.y & HAIR) != 0u) + select(0u, 1u, (in.thing.y & WORN) != 0u);
        // (a bone's corner says whether what is on it gives)
        if blend[0].w > 0.0 {
            out = given(out, pull, blend[0].w, pull.first - sway - presses, presses);
        }
    }
    return out;
}

// Where skin and cloth give (soft.rs), `gives` of the way: each press is the underside of something, a line with a
// width and a rounded edge, and what is over it goes down to it, the way it presses.
fn given(in: In, pull: Pull, gives: f32, first: u32, presses: u32) -> In {
    const BLEND = 0.006;  // metres over which a dent begins
    const RIM = 0.012;    // and beyond that, how far out the skin stands a little higher, once however many press
    const UNDER = 0.045;  // and under it, how far in what lies behind the skin goes along
    var out = in;
    var normal = normalize(in.normal);
    var rise = vec4f(0.0);
    creased = vec2f(0.0);
    var dented = 0.0;
    for (var i = first; i < first + presses; i++) {
        let press = bones[i];
        let into = press[2].xyz;
        let depth = press[2].w;
        let long = press[1].xyz - press[0].xyz;
        var off = out.pos - press[0].xyz;
        off -= long * clamp(dot(off, long) / max(dot(long, long), 0.0000001), 0.0, 1.0);
        let flat = off - into * dot(off, into);
        let aside = max(length(flat) - press[0].w, 0.0);
        // how far it is over the underside
        let over = -dot(off, into) - aside * aside * press[1].w;
        if over < -0.06 || over > depth + UNDER {
            continue;
        }
        // not what presses, when that is their own, nor their arm over a hand that is under it
        let by = vec4f(pull.bones);
        let own = ((by >= vec4f(press[3].x)) & (by <= vec4f(press[3].y))) | ((by >= vec4f(press[3].z)) & (by <= vec4f(press[3].w)));
        // (what is beside it and no part of the dent, as a neck beside an arm on a shoulder, stays)
        let beside = 1.0 - smoothstep(0.01, 0.03, aside - 0.5 / press[1].w);
        let much = gives * beside * (1.0 - smoothstep(depth, depth + UNDER, over)) * (1.0 - dot(pull.weights, select(vec4f(0.0), vec4f(1.0), own)));
        let soft = clamp((over + BLEND) / (2.0 * BLEND), 0.0, 1.0);
        let out_by = max(-over, 0.0) / RIM;
        let rim = 0.2 * min(depth, 0.02) * exp(1.0 - out_by) * out_by * much;
        if rim > rise.w {
            rise = vec4f(into, rim);
        }
        dented = max(dented, soft);
        // round a dent the cloth is drawn into creases, rings that die away from it
        let mine = 1.0 - dot(pull.weights, select(vec4f(0.0), vec4f(1.0), own));
        let off_it = max(-over, 0.0);
        let ring = gives * mine * smoothstep(0.003, 0.018, depth) * exp(-off_it / 0.045)
            * (1.0 - smoothstep(0.02, 0.06, aside - 0.5 / press[1].w)) * (1.0 - smoothstep(depth, depth + UNDER, over));
        if ring > creased.x {
            creased = vec2f(ring, off_it * 210.0 + 2.5 * sin(dot(in.pos, vec3f(37.0, 53.0, 29.0))));
        }
        let steep = soft * much;
        out.pos += into * select(soft * soft * BLEND, over, over > BLEND) * much;
        // the skin tilts as the dent does
        let slope = into + flat * (2.0 * press[1].w * aside / max(length(flat), 0.00001));
        normal = normalize(normal + slope * (steep * dot(into, normal) / max(1.0 - steep, 0.2)));
    }
    out.pos -= rise.xyz * rise.w * (1.0 - dented);
    out.normal = normal;
    return out;
}

// Where a place in the world is on the screen. The eye is taken off first: multiplied as it stands, a place a kilometre
// from the world's middle is a millimetre or two nearer or farther than it is, another way with each step of the camera,
// and what lies flat on a wall goes in and out of it.
fn on_screen(p: vec3f) -> vec4f {
    return frame.view_proj * vec4f(p - frame.eye.xyz, 1.0);
}

// Whether a corner is so far out of the picture that no blade or leaf it is of can reach into it: the light round it
// takes many readings, which nobody would see.
fn off_screen(clip: vec4f) -> bool {
    return max(abs(clip.x), abs(clip.y)) > clip.w * 1.3 + 3.0;
}

fn stood(in: In) -> Out {
    let world = placed(in);
    var out: Out;
    out.clip = on_screen(world);
    out.pos = world;
    out.normal = (mat4x4f(in.m0, in.m1, in.m2, in.m3) * vec4f(in.normal, 0.0)).xyz;
    out.color = in.color * in.tint.rgb;
    out.uv = in.uv;
    out.thing = in.thing;
    out.glow = in.wave.w;
    return out;
}

@vertex
fn vs(in: In) -> Out {
    var out = stood(in);
    // Blades and leaves are lit as the ground under them and the crown they are of, which is much the
    // same from one corner to the next: asked for here, and not for each pixel of all that are in a view.
    let look = in.thing.y & 15u;
    if look == 3u && left_out(in.m3.xyz, in.wave.x) || (look == 3u || look == 4u) && off_screen(out.clip) {
        return out;
    }
    if look == 3u || look == 7u {
        out.thrown = bounced(out.pos, vec3f(0.0, 1.0, 0.0), normalize(frame.eye.xyz - out.pos));
        if look == 3u {
            out.color *= 1.0 + 0.8 * sheen;
            if frame.cover.w > 0.0 {
                out.color *= growth(in.m3.xz);
            }
        }
    } else if look == 4u {
        out.thrown = bounced(out.pos, normalize(out.normal), normalize(frame.eye.xyz - out.pos));
    } else if look == 1u {
        out.color.g = sweep(out.pos.xz);
    }
    return out;
}

// ---- what is seen through: a thing less than solid, `Look::Sheer` and `Look::Shine` ----

struct ClearOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec4f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) thing: vec2u,
    @location(7) @interpolate(flat) glow: f32,
}

fn cleared(at: Out, solid: f32) -> ClearOut {
    return ClearOut(at.clip, at.pos, at.normal, vec4f(at.color, solid), at.uv, at.thing, at.glow);
}

// ---- what no light falls on: `Look::Unlit` ----

fn unlit(in: Out, texel: vec4f, cover: f32) -> Targets {
    var out: Targets;
    out.color = vec4f(hazed(toned(texel.rgb * in.color), in.pos), cover);
    out.id = in.thing.x;
    return out;
}

@fragment
fn fs_unlit(in: Out) -> Targets {
    let texel = textureSample(picture, smp, in.uv);
    let cover = clamp((texel.a - 0.4) / max(fwidth(texel.a), 0.0001) + 0.5, 0.0, 1.0);
    if cover <= 0.0 {
        discard;
    }
    return unlit(in, texel, cover);
}

@fragment
fn fs_unlit_solid(in: Out) -> Targets {
    return unlit(in, textureSample(picture, smp, in.uv), 1.0);
}

@vertex
fn vs_clear(in: In) -> ClearOut {
    return cleared(stood(in), in.tint.a);
}

@vertex
fn vs_clear_skinned(in: In, pull: Pull) -> ClearOut {
    return cleared(stood(bent(in, pull)), in.tint.a);
}

// Its colour weighted by how solid it is; what is added as light covers nothing.
@fragment
fn fs_clear(in: ClearOut, @builtin(front_facing) front: bool) -> Targets {
    let texel = textureSample(picture, smp, in.uv);
    let look = in.thing.y & 15u;
    var color = texel.rgb * in.color.rgb;
    let cover = texel.a * in.color.a;
    if look < 11u {
        var normal = normalize(in.normal);
        if !front {
            normal = -normal;
        }
        color = lit(color, normal, in.pos, 0.0, vec3f(0.0), MATTE) + color * in.glow;
    }
    color = toned(color);
    var out: Targets;
    if look == 13u {
        // the game's own fog takes of a light what it takes of anything
        let left = select(1.0, exp(-far_off(in.pos) * frame.own.y), frame.own.x > 0.5);
        out.color = vec4f(color * cover * left, 0.0);
    } else {
        out.color = vec4f(hazed(color, in.pos) * cover, cover);
    }
    out.id = in.thing.x;
    return out;
}

struct SkinnedOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) thing: vec2u,
    @location(5) @interpolate(flat) worn: vec4f,  // wet up to this height, and all over
    @location(6) height: f32,  // of this point as the body stands: 0 at the soles, 1 at the top
    @location(7) @interpolate(flat) glow: f32,
    @location(8) hair: f32,  // how much hairs are drawn over it
    @location(9) fold: vec4f,  // folds where a joint bends, and creases where something presses: how much, and where
                               // in their waves; and how many metres `rest` is
    @location(10) rest: vec3f,  // where it is on the mesh as that was made
}

// Set by `given`: how much this vertex is creased round a dent, and where in the waves of that.
var<private> creased: vec2f;

// How much the cloth on a vertex folds for the bones it hangs on being bent from one another: nothing for what does
// not give, and so for nobody who is not near (soft.rs). And how large the bones have made it.
fn folded(in: In, pull: Pull) -> vec2f {
    let at = pull.first + pull.bones;
    let w = pull.weights;
    let blend = bones[at.x] * w.x + bones[at.y] * w.y + bones[at.z] * w.z + bones[at.w] * w.w;
    // bones that part make a blend of them shorter than either: more the nearer the joint and the further bent
    // (by the size that the bones have, which is not 1 for a figure made taller or shorter)
    let size = dot(bones[at.x][0].xyz, bones[at.x][0].xyz);
    let apart = 3.0 - (dot(blend[0].xyz, blend[0].xyz) + dot(blend[1].xyz, blend[1].xyz) + dot(blend[2].xyz, blend[2].xyz)) / max(size, 0.000001);
    let much = min(blend[0].w * 1.5, 1.0) * smoothstep(0.07, 0.34, sqrt(max(apart, 0.0) * 0.25));
    return vec2f(much, sqrt(size));
}

// The folds of cloth at a place on a body, -1 to 1: aslant, as it is drawn at a joint, and uneven. By the place alone,
// worked out for each pixel: between the corners of a large triangle the weights of the bones tell nothing, and waves
// that went by those broke at each of its edges.
fn drawn_in(rest: vec3f) -> f32 {
    let aside = 1.9 * sin(dot(rest, vec3f(27.0, -39.0, 33.0))) + 0.8 * sin(dot(rest, vec3f(-61.0, 23.0, 47.0)));
    return sin(dot(rest, vec3f(58.0, 66.0, 41.0)) + aside) * (0.65 + 0.35 * sin(dot(rest, vec3f(19.0, 31.0, -23.0))));
}

@vertex
fn vs_skinned(in: In, pull: Pull) -> SkinnedOut {
    let at = stood(bent(in, pull));
    var out: SkinnedOut;
    out.clip = at.clip;
    out.pos = at.pos;
    out.normal = at.normal;
    out.color = at.color;
    out.uv = at.uv;
    out.thing = at.thing;
    out.glow = at.glow;
    if (in.thing.y & STRANDS) != 0u {
        out.hair = clamp(pull.hair * 12.0, 0.0, 1.0) * (1.0 - smoothstep(FEWER, GONE, distance(at.pos, frame.eye.xyz)));
    }
    if (in.thing.y & WORN) != 0u {
        let worn = bones[pull.first - select(1u, TOLD + 1u, (in.thing.y & HAIR) != 0u)];
        out.worn = worn[0];
        out.height = (in.pos.y - worn[1].x) / worn[1].y;
    }
    let fold = folded(in, pull);
    out.fold = vec4f(fold.x, creased, fold.y * length(in.m0.xyz));
    out.rest = in.pos;
    return out;
}

// ---- shadows ----

struct ShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
    @location(1) @interpolate(flat) solid: f32,  // under 1 for what spins, seen through (spin.rs)
}

fn cast_from(in: In) -> ShadowOut {
    var out: ShadowOut;
    out.clip = frame.light * vec4f(placed(in), 1.0);
    out.uv = in.uv;
    out.solid = in.tint.a;
    return out;
}

@vertex
fn vs_shadow(in: In) -> ShadowOut {
    return cast_from(in);
}

@vertex
fn vs_shadow_skinned(in: In, pull: Pull) -> ShadowOut {
    return cast_from(bent(in, pull));
}

@fragment
fn fs_shadow(in: ShadowOut) {
    let cover = textureSample(picture, smp, in.uv).a;
    if in.solid >= 1.0 {
        if cover < 0.4 {
            discard;
        }
    } else {
        // as many of each three by three texels as it is solid: the nine samples that soften a shadow
        // (`compared`) then give just that share of it
        let at = vec2u(in.clip.xy) % 3u;
        if cover * in.solid * 9.0 <= f32(at.x + 3u * at.y) + 0.5 {
            discard;
        }
    }
}

// 1 in the sun, 0 in shadow, softened over nine samples of one square's depth picture. Each of the
// nine is a blend of two by two texels, so they weigh four by four, by 1 - f, 1, 1 and f each way:
// four samples set between those give the same.
fn compared(clip: vec4f, layer: i32, bias: f32) -> f32 {
    let uv = clip.xy * vec2f(0.5, -0.5) + 0.5;
    let size = f32(textureDimensions(shadow_map).x);
    let place = uv * size - 0.5;
    let f = fract(place);
    let first = (floor(place) - 0.5 + 1.0 / (2.0 - f)) / size;
    let last = (floor(place) + 1.5 + f / (1.0 + f)) / size;
    let a = 2.0 - f;
    let b = 1.0 + f;
    let z = clip.z - bias;
    let sum = textureSampleCompareLevel(shadow_map, shadow_smp, first, layer, z) * a.x * a.y
        + textureSampleCompareLevel(shadow_map, shadow_smp, vec2f(last.x, first.y), layer, z) * b.x * a.y
        + textureSampleCompareLevel(shadow_map, shadow_smp, vec2f(first.x, last.y), layer, z) * a.x * b.y
        + textureSampleCompareLevel(shadow_map, shadow_smp, last, layer, z) * b.x * b.y;
    return sum / 9.0;
}

// The sharp square close by, then the wide one; past both all is lit. Each is only read where it
// is wanted.
fn sunlit(pos: vec3f, normal: vec3f) -> f32 {
    let close = frame.light * vec4f(pos + normal * 0.03, 1.0);
    let out_of_close = max(max(abs(close.x), abs(close.y)), abs(close.z * 2.0 - 1.0));
    if out_of_close < 0.85 {
        return compared(close, 0, 0.0002);
    }
    let wide = frame.far_light * vec4f(pos + normal * 0.25, 1.0);
    let out_of_wide = max(max(abs(wide.x), abs(wide.y)), abs(wide.z * 2.0 - 1.0));
    // one soft sample is plenty out there
    let uv = wide.xy * vec2f(0.5, -0.5) + 0.5;
    var shade = textureSampleCompareLevel(shadow_map, shadow_smp, uv, 1, wide.z - 0.0004);
    shade = mix(shade, 1.0, smoothstep(0.85, 1.0, out_of_wide));
    if out_of_close < 0.98 {
        shade = mix(compared(close, 0, 0.0002), shade, smoothstep(0.85, 0.98, out_of_close));
    }
    return shade;
}

// ---- light, sky and haze ----

// the share of the sky's light that there is under a roof, having come in sideways
const INDOORS: f32 = 0.18;
const MATTE: f32 = 2.0;  // a roughness past 1: no glints at all

// The sky at an hour: paler toward the horizon, with a glow where a low sun is.
fn worked_sky(d: vec3f) -> vec3f {
    let up = clamp(d.y, 0.0, 1.0);
    let base = mix(frame.horizon.rgb, frame.zenith.rgb, pow(up, 0.45));
    let toward = max(dot(normalize(d.xz + vec2f(1e-5)), normalize(frame.real_sun.xz + vec2f(1e-5))), 0.0);
    return base + frame.glow.rgb * pow(toward, 3.0) * pow(1.0 - up, 3.0);
}

fn sky_at(d: vec3f) -> vec3f {
    if frame.zenith.w > 0.5 {
        return worked_sky(d);
    }
    let grey = vec3f(0.33, 0.36, 0.41) * min(frame.sky_light.g * 1.7, 1.0) * (1.0 - 0.5 * frame.weather.w);
    let uv = vec2f(atan2(d.z, d.x) / (2.0 * PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI);
    return mix(textureSampleLevel(sky, smp, uv, 0.0).rgb, grey, frame.weather.z);
}

// Drifting cloud over a sky worked out from the hour, its edges `soft` for what mirrors it in a blur.
fn clouded(color: vec3f, d: vec3f, soft: f32) -> vec3f {
    let over = frame.weather.z;
    let p = d.xz / (max(d.y, 0.0) + 0.12) * 1.3 + vec2f(frame.sun.w * 0.012, 0.0);
    let thick = noise(p) * 0.6 + noise(p * 2.7) * 0.3 + noise(p * 7.1) * 0.1;
    let cloud = smoothstep(0.52 - 0.6 * over - soft, 0.8 - 0.7 * over + soft, thick) * smoothstep(0.0, 0.2, d.y);
    // a whole sheet of it is lighter where it is thin
    let sheet = mix(1.0, 1.3 - 0.6 * thick, over);
    return mix(color, (frame.horizon.rgb + frame.sun_color.rgb * 0.16) * sheet, cloud * mix(0.8, 1.0, over));
}

// The light there was before `toned` made a colour for the screen of it.
fn untoned(shown: vec3f) -> vec3f {
    let y = min(shown, vec3f(0.96));
    let a = 2.51 - 2.43 * y;
    let b = 0.03 - 0.59 * y;
    return (sqrt(b * b + 0.56 * a * y) - b) / (2.0 * a);
}

// The sky the way `d` as light, for what mirrors it: as blurred as that is rough.
fn mirrored_sky(d: vec3f, rough: f32) -> vec3f {
    if frame.zenith.w > 0.5 {
        let up = vec3f(d.x, max(d.y, 0.0), d.z);
        return untoned(clouded(worked_sky(up), up, rough));
    }
    let grey = vec3f(0.33, 0.36, 0.41) * min(frame.sky_light.g * 1.7, 1.0) * (1.0 - 0.5 * frame.weather.w);
    let uv = vec2f(atan2(d.z, d.x) / (2.0 * PI) + 0.5, acos(clamp(d.y, 0.0, 1.0)) / PI);
    // a blur of so many degrees is as many texels of it
    let blur = log2(1.0 + 0.6 * f32(textureDimensions(sky).x) * rough * rough);
    return untoned(mix(textureSampleLevel(sky, smp, uv, blur).rgb, grey, frame.weather.z));
}

// Hable's film curve, with the exposure Godot's "Filmic" gives it.
fn rolled(c: vec3f) -> vec3f {
    const A = 0.88;
    const B = 0.6;
    const C = 0.1;
    const D = 0.2;
    const E = 0.01;
    const F = 0.3;
    return (c * (A * c + C * B) + D * E) / (c * (A * c + B) + D * F) - E / F;
}

fn toned(c: vec3f) -> vec3f {  // a film-like curve (Narkowicz's fit of ACES)
    if frame.own.x > 0.5 {  // a game with its own light says how much of it is white, or shows its colours as they are
        if frame.own.z <= 0.0 {
            return clamp(c, vec3f(0.0), vec3f(1.0));
        }
        return clamp(rolled(max(c, vec3f(0.0))) / rolled(vec3f(frame.own.z)), vec3f(0.0), vec3f(1.0));
    }
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

// The fog of war: black where the side whose view this is has never seen, dim and nearly grey where
// it does not see now. Four taps round about make the edges of its squares soft.
fn fogged(color: vec3f, pos: vec3f) -> vec3f {
    if frame.fog.x < 0.5 {
        return color;
    }
    const TEXEL = 1.0 / 256.0;
    let at = (pos.xz + frame.fog.y) * frame.fog.z;
    var known = vec2f(0.0);
    for (var i = 0u; i < 4u; i++) {
        let off = (vec2f(f32(i & 1u), f32(i >> 1u)) - 0.5) * TEXEL * 1.3;
        known += textureSampleLevel(fog_map, smp, clamp(at + off, vec2f(0.5 * TEXEL), vec2f(frame.fog.w)), 0.0).rg * 0.25;
    }
    let recalled = mix(vec3f(dot(color, vec3f(0.3, 0.59, 0.11))), color, 0.35) * 0.4;
    return mix(vec3f(0.008, 0.009, 0.012), mix(recalled, color, known.g), known.r);
}

// How far into a game's own fog a place is: from where the fog starts, and to an eye with no
// perspective by how deep in the picture it is.
fn far_off(pos: vec3f) -> f32 {
    let away = pos - frame.eye.xyz;
    return max(select(length(away), dot(away, frame.gaze.xyz), frame.gaze.w > 0.5) - frame.fill_color.w, 0.0);
}

fn hazed(color: vec3f, pos: vec3f) -> vec3f {
    if frame.own.x > 0.5 {
        if frame.own.y <= 0.0 {
            return color;
        }
        return mix(color, toned(frame.mist.rgb), 1.0 - exp(-far_off(pos) * frame.own.y));
    }
    return fogged(through_air(color, pos), pos);
}

fn through_air(color: vec3f, pos: vec3f) -> vec3f {
    if eye_under() {
        return color;  // the water hides what is far off
    }
    let away = pos - frame.eye.xyz;
    let fog = 1.0 - exp(-pow(length(away) * 0.0021 * (1.0 + frame.haze.x), 1.6));
    let way = normalize(away.xz);
    if frame.zenith.w > 0.5 {
        // worked_sky() that little over the horizon, where all that changes is the way to the sun
        const UP = 0.0598923;
        let toward = max(dot(way, normalize(frame.real_sun.xz + vec2f(1e-5))), 0.0);
        let base = mix(frame.horizon.rgb, frame.zenith.rgb, pow(UP, 0.45));
        return mix(color, base + frame.glow.rgb * toward * toward * toward * pow(1.0 - UP, 3.0), fog);
    }
    return mix(color, sky_at(normalize(vec3f(way.x, 0.06, way.y))), fog);
}

// The part of a light from `to` that a surface throws at the eye as a glint (GGX, Smith's
// shadowing and Schlick's Fresnel), counted as the lights here are: without pi.
fn glint(normal: vec3f, view: vec3f, to: vec3f, f0: vec3f, rough: f32) -> vec3f {
    let half_way = normalize(view + to);
    let nl = max(dot(normal, to), 0.0);
    let nv = max(dot(normal, view), 0.001);
    let nh = max(dot(normal, half_way), 0.0);
    // no sharper than this, as the sun is not a point, or what is polished sparkles
    let a = max(rough * rough, 0.02);
    let d = nh * nh * (a * a - 1.0) + 1.0;
    let hidden = 0.5 / max(nl * (nv * (1.0 - a) + a) + nv * (nl * (1.0 - a) + a), 0.0001);
    let fresnel = f0 + (1.0 - f0) * pow(1.0 - max(dot(view, half_way), 0.0), 5.0);
    return fresnel * (a * a / (d * d)) * hidden * nl;
}

// The web of light under rippled water, at a place on the plane the sun looks down on: 0 in the
// dark between its threads to 1 on them.
fn web(p: vec2f, t: f32) -> f32 {
    let a = sin(p.x * 6.3 + sin(p.y * 4.1 + t) * 1.6 + t * 0.7);
    let b = sin(p.y * 5.7 + sin(p.x * 3.3 - t * 0.8) * 1.6 - t * 0.5);
    let near = 1.0 - abs(a + b) * 0.5;
    return near * near * near * near;
}

// By a game's own light: the same from all round, its sun where that is not in shadow, a second
// light with no shadow, the lamps and a light on the edges. Nothing comes off other things or the sky.
fn lit_plainly(albedo: vec3f, normal: vec3f, pos: vec3f, through: f32, f0: vec3f, rough: f32) -> vec3f {
    let soft = frame.fill.w;
    let facing = dot(normal, frame.sun.xyz);
    let direct = max((facing + soft) / (1.0 + soft), 0.0) + through * max(-facing, 0.0);
    var sun = frame.sun_color.rgb;
    if frame.own.w > 0.5 {
        sun *= sunlit(pos, normal);
    }
    if frame.caustic.x > 0.0 && pos.y < frame.caustic.w {
        // as the sun sees it, so that the light falls in shafts along its way
        let side = normalize(cross(frame.sun.xyz, vec3f(0.0, 0.0, 1.0)) + vec3f(1e-5, 0.0, 0.0));
        let p = vec2f(dot(pos, side), dot(pos, cross(frame.sun.xyz, side))) * frame.caustic.y;
        sun *= 1.0 + frame.caustic.x * (web(p, frame.sun.w * frame.caustic.z) * 3.0 - 0.6);
    }
    var view = normalize(frame.eye.xyz - pos);
    if frame.gaze.w > 0.5 {
        view = -frame.gaze.xyz;
    }
    var light = frame.ambient.rgb + sun * direct + frame.fill_color.rgb * max(dot(normal, frame.fill.xyz), 0.0);
    let edge = 1.0 - max(dot(normal, view), 0.0);
    light += frame.rim.rgb * (edge * edge * edge * (0.5 + 0.5 * facing));
    for (var i = 0u; i < frame.lamp_count.x; i++) {
        let lamp = frame.lamps[i];
        if all(pos >= lamp.low.xyz) && all(pos <= lamp.high.xyz) {
            let away = lamp.at.xyz - pos;
            let far = length(away);
            let fade = clamp(1.0 - pow(far / lamp.at.w, 4.0), 0.0, 1.0);
            let face = max(dot(normal, away / max(far, 0.001)) * 0.6 + 0.4, 0.0);
            light += lamp.color.rgb * face * fade * fade / max(far, 1.0);
        }
    }
    var back = vec3f(0.0);
    if rough <= 1.0 {
        back = glint(normal, view, frame.sun.xyz, f0, rough) * sun;
    }
    return albedo * light + back;
}

// `f0` is how much the surface mirrors seen head on, and `rough` how blurred; a `rough` above 1
// is matte, which gives back `albedo` alone.
fn lit(albedo: vec3f, normal: vec3f, pos: vec3f, through: f32, f0: vec3f, rough: f32) -> vec3f {
    return lit_with(bounced(pos, normal, normalize(frame.eye.xyz - pos)), albedo, normal, pos, through, 0.0, f0, rough);
}

// What a leaf or a blade between the eye and the sun lets through: the more, the straighter past it the
// eye looks at the sun. It has been through the whole of the leaf, and so is deeper in colour than what
// the leaf throws back, and warmer.
fn let_through(albedo: vec3f, view: vec3f) -> vec3f {
    let toward = max(-dot(view, frame.sun.xyz), 0.0);
    let near = toward * toward;
    // some of the green comes out as yellow and little of the blue comes out
    return vec3f(0.8 * albedo.r + 0.5 * albedo.g, albedo.g, 0.25 * albedo.b) * (near * near);
}

const THIN = 0.02;      // metres toward the sun from an ear where it is asked whether anything shades it
const THIN_SEEN = 9.0;  // and how near one has to be for that to be drawn

// The same, with what comes off other things, or in at a door, known already (bounce.wgsl), and `thin`, how
// much of a sun behind it comes through to the eye.
fn lit_with(thrown: vec4f, albedo: vec3f, normal: vec3f, pos: vec3f, through: f32, thin: f32, f0: vec3f, rough: f32) -> vec3f {
    let facing = dot(normal, frame.sun.xyz);
    // leaves let some light through from behind
    let direct = max(facing, 0.0) + through * max(-facing, 0.0);
    if frame.own.x > 0.5 {
        return lit_plainly(albedo, normal, pos, through, f0, rough);
    }
    let in_sun = sunlit(pos + frame.sun.xyz * 0.015 * fair, normal) * dappled(pos);
    var sun = direct * in_sun * frame.sun_color.rgb;
    if fair > 0.0 {
        // light goes into skin and comes out beside where it went in, red the farthest: it softens what is
        // small in the relief, and goes a little way round into the shade
        let falls = vec3f(dot(normalize(mix(normal, under, 0.75)), frame.sun.xyz), dot(normalize(mix(normal, under, 0.4)), frame.sun.xyz), facing);
        const ROUND = vec3f(0.24, 0.09, 0.05);
        var soaked = max((falls + ROUND) / (1.0 + ROUND), vec3f(0.0)) * in_sun;
        let ear = of_ear();
        if ear > 0.0 && facing < 0.2 && distance(pos, frame.eye.xyz) < THIN_SEEN {
            // an ear before the sun lets some of it through, and red
            let come = sunlit(pos - frame.sun.xyz * (0.03 - THIN), frame.sun.xyz);
            soaked += vec3f(0.5, 0.1, 0.04) * (ear * come * (0.35 + 0.65 * max(-facing, 0.0)) * (1.0 - smoothstep(0.0, 0.2, facing)));
        }
        sun = mix(sun, soaked * frame.sun_color.rgb, fair);
    }
    let shines = rough <= 1.0;
    let view = normalize(frame.eye.xyz - pos);
    var back = vec3f(0.0);  // glints and what is mirrored
    if shines {
        back = glint(normal, view, frame.sun.xyz, f0, rough);
        if fair > 0.0 {
            // skin shines twice: wide, and off the oil on it, less and sharper
            back = mix(back, glint(normal, view, frame.sun.xyz, f0, rough * 0.6), 0.2 * fair);
        }
        back *= in_sun * frame.sun_color.rgb;
    }
    if thin > 0.0 {
        back += let_through(albedo, view) * (thin * in_sun) * frame.sun_color.rgb;
    }
    var around = mix(frame.ground_light.rgb, frame.sky_light.rgb, normal.y * 0.5 + 0.5);
    var lamps = vec3f(0.0);
    var sky_share = 1.0;
    for (var i = 0u; i < frame.lamp_count.w; i++) {
        let lamp = frame.lamps[i];
        if all(pos >= lamp.low.xyz) && all(pos <= lamp.high.xyz) {
            let away = lamp.at.xyz - pos;
            let far = length(away);
            var fade = clamp(1.0 - pow(far / lamp.at.w, 4.0), 0.0, 1.0);
            // a headlight, which throws its light one way and a little down, and has no room
            let beam = vec2f(lamp.low.w, lamp.high.w);
            if any(beam != vec2f(0.0)) {
                let ahead = normalize(vec3f(beam.x, -0.1, beam.y));
                fade *= smoothstep(0.82, 0.97, dot(-away / max(far, 0.001), ahead));
            } else {
                sky_share = lamp.color.w;
            }
            // a little round the side, as light off the walls would
            let face = max(dot(normal, away / max(far, 0.001)) * 0.6 + 0.4, 0.0);
            lamps += lamp.color.rgb * face * fade * fade / max(far, 1.0);
            if shines {
                let to = away / max(far, 0.001);
                back += glint(normal, view, to, f0, rough) * lamp.color.rgb * fade * fade / max(far, 1.0);
            }
        }
    }
    // where `thrown` is not known, under a roof little of the sky gets in. A wall is asked a step out from
    // itself, past the eaves, and leaves and grass, which do not roof anything, are as open as what is
    // over them.
    if thrown.w < 1.0 && frame.lamp_count.y == 0u {  // not on low graphics
        let overhead = open_above(pos + vec3f(normal.x, 0.0, normal.z) * 0.8, normal);
        sky_share *= mix(INDOORS, 1.0, overhead);
    }
    let open = around;
    around = mix(around * sky_share, thrown.rgb * eased(thrown.rgb), thrown.w);
    sky_share = clamp(dot(around, vec3f(1.0)) / max(dot(open, vec3f(1.0)), 0.0001), 0.0, 1.0);
    if shines {
        // the sky above and the ground below, mirrored: they meet at a horizon as sharp as the
        // surface is smooth, where what stands on the land is dark
        let soft = mix(0.03, 1.0, rough);
        let bounce = reflect(-view, normal);
        let up = smoothstep(-soft, soft, bounce.y - 0.07 * (1.0 - rough));
        let land = frame.ground_light.rgb * mix(1.0, smoothstep(-0.1, 0.55, -bounce.y) * 0.65 + 0.35, 1.0 - rough);
        var over = frame.sky_light.rgb;
        if rough < 0.7 && up > 0.0 {
            // (a blur of the sky takes in the pale of its horizon too)
            over = mix(mirrored_sky(bounce, rough), over, smoothstep(0.0, 0.7, rough) * 0.7 + 0.3);
        }
        let mirrored = mix(mix(land, over, up), open, rough * rough);
        // (nor is it one at its edges, least of all at those of its relief)
        let low = pow(1.0 - max(dot(select(normal, under, dull > 0.0), view), 0.0), 5.0) * (1.0 - dull);
        back += mirrored * (f0 + (max(vec3f(1.0 - rough), f0) - f0) * low) * sky_share;
    }
    return albedo * (sun + around + lamps) + back;
}

// A relief is held as the two numbers it leans by: it is of length 1, and the third follows.
fn leaning(by: vec2f) -> vec3f {
    let two = by * 2.0 - 1.0;
    return vec3f(two, sqrt(max(1.0 - dot(two, two), 0.0)));
}

// Tilt a surface by its normal map. The directions the picture runs in are worked out from how
// position and picture change across the screen, so meshes need no tangents.
fn bumped(normal: vec3f, tilt: vec3f, dp1: vec3f, dp2: vec3f, duv1: vec2f, duv2: vec2f) -> vec3f {
    let p2 = cross(dp2, normal);
    let p1 = cross(normal, dp1);
    let side = sign(dot(dp1, p2));
    let across = (p2 * duv1.x + p1 * duv2.x) * side;
    let down = (p2 * duv1.y + p1 * duv2.y) * side;
    let scale = inverseSqrt(max(max(dot(across, across), dot(down, down)), 1e-20));
    let bent = normalize(across * scale * tilt.x - down * scale * tilt.y + normal * tilt.z);
    // the side of a groove that leans to the sun is not lit where the face itself is turned from it
    let facing = dot(normal, frame.sun.xyz);
    let more = max(dot(bent, frame.sun.xyz) - max(facing, 0.0), 0.0);
    return normalize(bent - frame.sun.xyz * more * (1.0 - smoothstep(0.0, 0.2, facing)));
}

// ---- the ground ----

// Under the water, or -1 where there is none.
fn under_water(pos: vec3f) -> f32 {
    return select(-1.0, frame.water.x - pos.y, frame.water.y > 0.5);
}

// The height of the water, or far below everything where there is none.
fn water_level() -> f32 {
    return select(-1e6, frame.water.x, frame.water.y > 0.5);
}

// The colour of deep water under this sky, as toned as what it is mixed with.
fn murk() -> vec3f {
    let light = frame.sky_light.rgb * 1.2 + frame.sun_color.rgb * max(frame.sun.y, 0.0) * 0.4;
    return toned(frame.sea.rgb * light);
}

// What is seen through water fades into its colour, red first, by how far through it the eye
// looks and how deep it lies.
fn drowned(color: vec3f, pos: vec3f) -> vec3f {
    if eye_under() {
        return sunk(color, pos);
    }
    let under = under_water(pos);
    if frame.water.y < 0.5 || under <= 0.0 {
        return color;
    }
    // the share of the way from the eye that is in the water
    let share = under / max(abs(frame.eye.y - pos.y), 0.001);
    let through = distance(pos, frame.eye.xyz) * share;
    let left = exp(-(through * vec3f(0.5, 0.27, 0.23) + under * vec3f(0.75, 0.4, 0.33)) * frame.sea.w);
    let deep = murk();
    return deep + (color - deep) * left;
}

fn hash(p: vec2f) -> f32 {
    // whole numbers in, whole-number hash: a sin() hash leaves seams between cells on some cards
    let q = vec2u(vec2i(round(p))) * vec2u(1597334673u, 3812015801u);
    return f32((q.x ^ q.y) * 1597334673u) / 4294967295.0;
}

fn noise(p: vec2f) -> f32 {
    let i = floor(p);
    var f = fract(p);
    f = f * f * (3.0 - 2.0 * f);
    return mix(mix(hash(i), hash(i + vec2f(1.0, 0.0)), f.x), mix(hash(i + vec2f(0.0, 1.0)), hash(i + vec2f(1.0, 1.0)), f.x), f.y);
}

// How a place in a picture changes across the screen, told so that it can be read inside an `if`.
struct Spot {
    at: vec2f,
    dx: vec2f,
    dy: vec2f,
}

// One picture's width to so many metres.
fn layer(s: Spot, across: f32, n: i32) -> vec3f {
    return textureSampleGrad(ground_color, smp, s.at / across, n, s.dx / across, s.dy / across).rgb;
}

fn bump(s: Spot, across: f32, n: i32) -> vec3f {
    return leaning(textureSampleGrad(ground_normal, smp, s.at / across, n, s.dx / across, s.dy / across).rg) * 0.5 + 0.5;
}

// The rock's relief from all three sides, as its colour is: what each side's normal map tilts, as
// directions in the world. Projected from above only, it smears down a steep face.
// `dx` and `dy` are how `pos` changes to the next pixel, so that it can be asked for on rock alone.
fn crags(pos: vec3f, dx: vec3f, dy: vec3f, w: vec3f, across: f32) -> vec3f {
    var sum = vec3f(0.0);
    if w.x > 0.004 {
        let x = bump(Spot(pos.zy, dx.zy, dy.zy), across, 1) * 2.0 - 1.0;
        sum += vec3f(0.0, -x.y, x.x) * w.x;
    }
    if w.y > 0.004 {
        let y = bump(Spot(pos.xz, dx.xz, dy.xz), across, 1) * 2.0 - 1.0;
        sum += vec3f(y.x, 0.0, -y.y) * w.y;
    }
    if w.z > 0.004 {
        let z = bump(Spot(pos.xy, dx.xy, dy.xy), across, 1) * 2.0 - 1.0;
        sum += vec3f(z.x, -z.y, 0.0) * w.z;
    }
    return sum;
}

// ---- what is too small for a thing's own pictures ----

const GRAIN = 0;  // layers of `fine`
const WEAVE = 1;
const PORES = 2;
const CLOSE = 7.0;  // metres past which none of it is seen

// How a surface leans besides (as its relief tells it), and how light it is: a picture of `fine`, `across` metres
// each way however large the thing's own picture lies on it. Twice as fine a one takes over where that is stretched
// to twice the size, so that it has no edges.
fn finely(kind: i32, across: f32, uv: vec2f, dp1: vec3f, dp2: vec3f, duv1: vec2f, duv2: vec2f) -> vec3f {
    let part = abs(duv1.x * duv2.y - duv1.y * duv2.x);
    let area = length(cross(dp1, dp2));
    if part <= area * 1e-7 {
        return vec3f(0.0);  // it has no picture to go by
    }
    let k = log2(sqrt(area / part) / across);
    let times = exp2(floor(k));
    let one = textureSampleGrad(fine, smp, uv * times, kind, duv1 * times, duv2 * times).rgb;
    let two = textureSampleGrad(fine, smp, uv * times * 2.0, kind, duv1 * times * 2.0, duv2 * times * 2.0).rgb;
    return mix(one, two, fract(k)) * 2.0 - 1.0;
}

struct Targets {
    @location(0) color: vec4f,
    @location(1) id: u32,
}

// ---- wet things ----

// 1 where the rain would reach, 0 under a roof. Farther off than is known, all is open.
fn open_above(pos: vec3f, normal: vec3f) -> f32 {
    let at = frame.open * vec4f(pos + normal * 0.06, 1.0);
    let edge = max(abs(at.x), abs(at.y));
    let uv = at.xy * vec2f(0.5, -0.5) + 0.5;
    let texel = 1.0 / f32(textureDimensions(open_map).x);
    var sum = 0.0;
    for (var i = 0; i < 4; i++) {
        let off = vec2f(f32(i & 1) - 0.5, f32(i >> 1u) - 0.5) * 3.0 * texel;
        sum += textureSampleCompareLevel(open_map, shadow_smp, uv + off, at.z - 0.0003);
    }
    return mix(sum * 0.25, 1.0, smoothstep(0.9, 0.98, edge));
}

// What a film of water adds: the sky at a low angle, and the sun, over the surface's own colour.
fn glossed(color: vec3f, pos: vec3f, normal: vec3f, film: f32) -> vec3f {
    let view = normalize(frame.eye.xyz - pos);
    var bounce = reflect(-view, normal);
    bounce.y = abs(bounce.y);
    let banks = toned(vec3f(0.03, 0.055, 0.04) * (frame.sky_light.rgb * 1.4 + frame.sun_color.rgb * 0.3));
    let mirrored = mix(banks, sky_at(bounce), smoothstep(0.02, 0.25, bounce.y));
    let mirror = (0.03 + 0.97 * pow(1.0 - max(dot(view, normal), 0.0), 5.0)) * film;
    let glint = pow(max(dot(bounce, frame.sun.xyz), 0.0), 60.0) * film * 0.12;
    return mix(color, mirrored, mirror) + frame.sun_color.rgb * glint * sunlit(pos, normal);
}

// The slope of the rings that drops make on standing water: one at a time in each square of two
// grids laid across each other.
fn dimpled(p: vec2f) -> vec2f {
    var slope = vec2f(0.0);
    for (var k = 0; k < 2; k++) {
        let q = p * 3.1 + f32(k) * vec2f(0.5, 0.37);
        let cell = floor(q);
        let turn = frame.haze.y * 1.5 + hash(cell + f32(k) * 57.0);
        let seed = cell + floor(turn) * vec2f(13.0, 31.0);
        let off = q - cell - 0.5 - (vec2f(hash(seed), hash(seed + vec2f(3.0, 5.0))) - 0.5) * 0.3;
        let age = fract(turn);
        let out_by = length(off) - age * 0.36;
        let there = step(hash(seed + vec2f(7.0, 1.0)), frame.weather.x);
        slope += off / max(length(off), 0.02) * cos(out_by * 60.0) * exp(-out_by * out_by * 400.0) * (1.0 - age) * there;
    }
    return slope;
}

const SNOW = vec3f(0.5, 0.53, 0.59);

// The share of a place that this much snow hides: every spot has an amount that it goes white at, and what
// leans needs more. `up` is how far it faces up.
fn settled(much: f32, p: vec2f, up: f32) -> f32 {
    let holds_out = (noise(p * 0.4) * 2.0 + noise(p * 2.9)) / 3.0;
    let left = much * 1.2 - 0.1 - max(0.8 - up, 0.0) * 4.0;
    return smoothstep(-0.1, 0.1, left - holds_out);
}

// How white snow has made a leaf or a blade: they lie every which way, and each holds some on its
// top, the more the nearer it lies flat.
fn laden(much: f32, up: f32, open: f32) -> f32 {
    return much * mix(0.78, 0.95, clamp(up, 0.0, 1.0)) * open;
}

// The picture of moss, whose own colour is a strong yellow, as the green of a meadow: `broad` is how dry it is here.
fn grassy(moss: vec3f, broad: f32) -> vec3f {
    let pale = mix(moss, vec3f(dot(moss, vec3f(0.3, 0.59, 0.11))), 0.5);
    return pale * mix(vec3f(0.36, 0.62, 0.32), vec3f(0.50, 0.68, 0.33), smoothstep(0.25, 0.75, broad));
}

// Moss, rock, sand and snow blended by height and slope, after Farpost's terrain.gdshader.
@fragment
fn fs_ground(in: Out) -> Targets {
    let base = normalize(in.normal);
    let pos = in.pos;
    var p = pos.xz;
    let under = under_water(pos);
    var ripples_of_light = 1.0;
    if under > 0.0 && !eye_under() {
        let t = frame.sun.w;
        let sway = vec2f(noise(p * 1.6 + vec2f(t * 0.9, 0.0)), noise(p * 1.6 + vec2f(31.0, t * 0.8))) - 0.5;
        let a = noise(p * 2.1 + t * vec2f(0.55, 0.35));
        let b = noise(p * 2.3 - t * vec2f(0.4, 0.6));
        let lines = pow(1.0 - abs(a - b), 14.0);
        ripples_of_light += (lines - 0.1) * exp(-under * 1.1) * smoothstep(0.0, 0.2, under);
        p += sway * 0.22 * min(under, 1.0);
    }
    let dx = dpdx(pos);
    let dy = dpdy(pos);
    let top = Spot(p, dpdx(p), dpdy(p));
    // the roads, their edges broken up
    let map = textureSample(ground_map, smp, pos.xz / vec2f(textureDimensions(ground_map)) + 0.5);
    let road = smoothstep(0.3, 0.7, map.r + (noise(p * 1.4) - 0.5) * 0.45);
    let fine = noise(p * 0.21);
    let broad = noise(p * 0.017);
    var level = base.y;
    if frame.cover.w > 0.0 {
        level = faces_up(pos, base.y, dx, dy);
    }
    let rocky = clamp(1.0 - smoothstep(0.76, 0.91, level) + smoothstep(0.66, 0.82, noise(p * 0.045)) * select(0.85, 0.0, frame.cover.w > 0.0), 0.0, 1.0);
    // the sand reaches far up in places and hardly at all in others
    let reach = (noise(p * 0.07) - 0.5) * 1.8 + (noise(p * 0.9) - 0.5) * 0.35;
    var sandy = 1.0 - smoothstep(0.6, 1.8, pos.y + fine * 0.8 - 0.4 + reach);
    if frame.sand_tint.w > 0.5 {
        sandy = drifted(p, map.a + reach * 0.12) * smoothstep(0.62, 0.8, level);
    }
    let snowy = smoothstep(46.0, 60.0, pos.y + broad * 16.0 - 8.0) * smoothstep(0.55, 0.8, base.y) * (1.0 - frame.moss_tint.w);
    // each picture is only read where some of it shows
    let covered = sandy >= 1.0 || snowy >= 1.0;
    var moss = vec3f(0.0);
    let own = frame.across.x > 0.0;
    if !covered && !own {
        moss = mix(layer(top, 6.0, 0), layer(top, 37.0, 0), 0.45);
    }
    moss = grassy(moss, broad) * frame.moss_tint.rgb;
    // (a place's own pictures are of closer by)
    let grain = select(1.0, frame.across.y / 7.0, own);
    var lies = vec3f(0.5, 0.5, 1.0);
    // turf close by, where the picture of moss is a blur: blades and small leaves, in its own light and dark
    let near_by = 1.0 - smoothstep(9.0, 30.0, distance(pos, frame.eye.xyz));
    let turfy = !own && !covered && near_by > 0.0 && rocky < 1.0;
    var patch_here = vec3f(0.0);
    if turfy {
        patch_here = patch_of(p);
        moss *= mix(vec3f(1.0), patched(top, patch_here, 2.2, 4) * 4.0, near_by * 0.85);
    }
    if own && !covered {
        let earthy = soil(top, worn_by(map.b));
        moss = earthy.color;
        lies = earthy.tilt;
    }
    // the picture from above is the one most stretched on a face, so it gives way first
    var w = pow(max(abs(base) - vec3f(0.0, 0.25, 0.0), vec3f(0.0)), vec3f(8.0));
    w /= w.x + w.y + w.z;
    // rock has ledges as broad as a house, grain a hand can feel, and the level beds it was laid
    // down in: the same picture drawn out sideways
    var broken = vec3f(0.0);
    var rock = vec3f(0.0);
    if rocky > 0.0 && !covered {
        let east = Spot(pos.zy, dx.zy, dy.zy);
        let south = Spot(pos.xy, dx.xy, dy.xy);
        // a side that hardly counts is not read: on most faces that leaves one or two of three
        var near_rock = vec3f(0.0);
        var far_rock = vec3f(0.0);
        if w.x > 0.004 {
            near_rock += layer(east, 11.0 * grain, 1) * w.x;
            far_rock += layer(east, 47.0 * grain, 1) * w.x;
        }
        if w.y > 0.004 {
            near_rock += layer(top, 11.0 * grain, 1) * w.y;
            far_rock += layer(top, 47.0 * grain, 1) * w.y;
        }
        if w.z > 0.004 {
            near_rock += layer(south, 11.0 * grain, 1) * w.z;
            far_rock += layer(south, 47.0 * grain, 1) * w.z;
        }
        // the broad picture is a blur from close by
        rock = mix(near_rock, far_rock, 0.45 * smoothstep(4.0, 40.0, distance(pos, frame.eye.xyz))) * 0.72 * frame.rock_tint.rgb;
        let bed = vec3f(0.3, 1.0, 0.3);
        broken = crags(pos, dx, dy, w, 11.0) + crags(pos, dx, dy, w, 2.3) * 0.6 + crags(pos, dx, dy, w, 37.0) * 1.3
            + crags(pos * bed, dx * bed, dy * bed, w, 4.5) * 1.2;
        broken -= base * dot(broken, base);
    }
    // moss catches on the ledges, and it is dim under them. On a face it is seen from the side too:
    // from above alone it would run down it in streaks
    var clinging = moss;
    if own {
        clinging = moss * mix(0.7, 1.0, w.y);
    } else if rocky > 0.0 && !covered && w.y < 0.996 {
        clinging *= w.y;
        if w.x > 0.004 {
            clinging += grassy(layer(Spot(pos.zy, dx.zy, dy.zy), 6.0, 0), broad) * frame.moss_tint.rgb * w.x;
        }
        if w.z > 0.004 {
            clinging += grassy(layer(Spot(pos.xy, dx.xy, dy.xy), 6.0, 0), broad) * frame.moss_tint.rgb * w.z;
        }
    }
    var stone = mix(rock, clinging * 0.8, smoothstep(0.25, 0.8, broken.y) * 0.8);
    stone *= 1.0 - 0.45 * smoothstep(0.05, 0.9, -broken.y);
    var color = swept(mix(moss, stone, rocky), in.color.g, 1.0 - rocky);
    var sand = Beach(vec3f(0.0), vec3f(0.5, 0.5, 1.0));
    if sandy > 0.0 {
        // darker and lighter drifts of it
        if own {
            sand = beach(top, pos.y);
            color = mix(color, sand.color, sandy);
        } else {
            color = mix(color, layer(top, 4.0, 2) * mix(0.55, 0.9, noise(p * 0.33)) * frame.sand_tint.rgb, sandy);
        }
    }
    // earth worn into two ruts with grass left between them, or gravel
    var middle = 0.0;
    var dug = 0.0;  // how steeply a rut's side goes down, going out from the middle
    if road > 0.0 {
        let out = map.g * 8.0;
        let gravel = step(0.5, map.b);
        let off = out - 0.8 + (noise(p * 0.8) - 0.5) * 0.25;
        let rut = 1.0 - smoothstep(0.12, 0.42, abs(off));
        let side = saturate((abs(off) - 0.12) / 0.3);
        dug = -sign(off) * side * (1.0 - side) * 1.2 * road;
        var bed = layer(top, 3.0, 2) * vec3f(0.56, 0.47, 0.37) * mix(vec3f(1.0), frame.rock_tint.rgb, 0.7) * (0.8 + noise(p * 0.6) * 0.35) * (1.0 - 0.28 * rut);
        if own {
            bed = layer(top, frame.across.x, 0) * frame.moss_tint.rgb * (0.95 + noise(p * 0.6) * 0.3) * (1.0 - 0.2 * rut);
        }
        if gravel > 0.0 {
            let stones = mix(0.17, dot(layer(top, 1.1, 1), vec3f(0.33)), 0.45);
            let pebble = noise(p * 11.0);
            bed = stones * vec3f(1.1, 1.0, 0.86) * (0.8 + smoothstep(0.55, 0.85, pebble) * 0.6) * (1.0 - 0.2 * rut);
            if frame.cover.w > 0.0 {  // it lies under what is paved: none of it shows beside that
                bed = mix(moss, bed, smoothstep(0.8, 1.0, map.r));
            }
        }
        middle = (1.0 - gravel) * (1.0 - smoothstep(0.12, 0.45, out)) * smoothstep(0.4, 0.62, noise(p * 2.6));
        color = mix(color, mix(bed, moss * 0.9, middle), road);
    }
    if snowy > 0.0 {
        color = mix(color, layer(top, 8.0, 3), snowy);
    }

    // moss, sand and snow lie on what is level enough, and are tilted from above
    var tilt = vec3f(0.5, 0.5, 1.0);
    if rocky < 1.0 && !covered {
        tilt = lies;
        if !own {
            tilt = bump(top, 6.0, 0);
            if turfy {
                tilt = mix(tilt, patched_bump(top, patch_here, 2.2, 4), near_by * 0.8);
            }
        }
    }
    if rocky > 0.0 && !covered {
        tilt = mix(tilt, bump(top, 11.0 * grain, 1), rocky);
    }
    if sandy > 0.0 {
        if own {
            tilt = mix(tilt, sand.tilt, sandy);
        } else {
            tilt = mix(tilt, bump(top, 4.0, 2), sandy);
        }
    }
    if road > 0.0 {
        if own {
            tilt = mix(tilt, bump(top, frame.across.x, 0), road * (1.0 - middle));
        } else {
            tilt = mix(tilt, bump(top, 3.0, 2), road * (1.0 - middle));
        }
    }
    if snowy > 0.0 {
        tilt = mix(tilt, bump(top, 8.0, 3), snowy);
    }
    tilt = tilt * 2.0 - 1.0;
    if dug != 0.0 {
        // which way out is, from how far off the middle it is half a metre to each side
        let metre = 0.5 / vec2f(textureDimensions(ground_map));
        let spot = pos.xz * 2.0 * metre + 0.5;
        let east = textureSampleLevel(ground_map, smp, spot + vec2f(metre.x, 0.0), 0.0).g - textureSampleLevel(ground_map, smp, spot - vec2f(metre.x, 0.0), 0.0).g;
        let south = textureSampleLevel(ground_map, smp, spot + vec2f(0.0, metre.y), 0.0).g - textureSampleLevel(ground_map, smp, spot - vec2f(0.0, metre.y), 0.0).g;
        tilt += vec3f(vec2f(east, -south) * 8.0 * dug, 0.0);
    }
    let tangent = normalize(vec3f(1.0, 0.0, 0.0) - base * base.x);
    let bitangent = normalize(vec3f(0.0, 0.0, -1.0) + base * base.z);
    let flat_way = tangent * tilt.x + bitangent * tilt.y;
    let craggy = rocky * (1.0 - sandy) * (1.0 - snowy) * (1.0 - road);
    var normal = normalize(mix(flat_way, broken, craggy) + base * max(tilt.z, 0.2));
    // the dips of the ground, askew to its squares
    let askew = vec2f(p.x * 0.88 - p.y * 0.47, p.x * 0.47 + p.y * 0.88);
    var fresh = 0.0;
    if frame.haze.w > 0.0 && pos.y > water_level() {
        let shore = 1.0 - smoothstep(0.0, 0.5, pos.y - water_level());
        fresh = settled(frame.haze.w - shore, p, base.y) * open_above(pos, base);
        color = mix(color, SNOW, fresh);
        normal = normalize(mix(normal, base, fresh * 0.8));
    }

    // wet at the waterline; a crag is dim in its hollows
    var damp = mix(0.55, 1.0, smoothstep(-0.1, 0.6, pos.y));
    var film = 0.0;
    if frame.surf.w > 0.0 && pos.y < water_level() + frame.surf.z * 2.0 {
        let waves = soaked(pos, pos.y - water_level());
        damp = mix(1.0, 0.55, waves.x);
        film = waves.y * base.y * (1.0 - smoothstep(0.0, 0.2, under));
        normal = normalize(mix(normal, base, waves.x * 0.7));
    }
    var albedo = color * damp * ripples_of_light * in.color.r;
    // rain darkens the ground and makes it shine; water stands in the level hollows
    var wet = 0.0;
    var puddle = 0.0;
    if frame.weather.y > 0.0 && under <= 0.0 {
        wet = frame.weather.y * open_above(pos, base) * (1.0 - fresh);
        // the dips fill from the deepest as it gets wetter, and what slopes holds less
        let dip = noise(askew * 0.45) * 0.62 + noise(askew * 1.9 + 7.0) * 0.38;
        let spills = (1.0 - smoothstep(0.97, 1.0, base.y)) * 0.5;
        puddle = smoothstep(0.0, 0.09, dip - spills - 0.6 - (1.0 - wet) * 0.4);
        albedo *= (1.0 - 0.4 * wet) * (1.0 - 0.5 * puddle);
        var still = vec3f(0.0, 1.0, 0.0);
        if puddle > 0.0 && frame.weather.x > 0.0 && distance(pos, frame.eye.xyz) < 25.0 {
            let ring = dimpled(p) * 0.35;
            still = normalize(vec3f(-ring.x, 1.0, -ring.y));
        }
        normal = normalize(mix(normal, still, puddle));
    }
    var shown = toned(lit(albedo, normal, pos, 0.0, vec3f(0.0), MATTE));
    if wet > 0.0 {
        shown = glossed(shown, pos, normal, mix(wet * 0.3, 1.0, puddle));
    }
    if film > 0.0 {
        shown = glossed(shown, pos, normalize(mix(normal, base, 0.8)), film);
    }
    var out: Targets;
    out.color = vec4f(hazed(drowned(shown, pos), pos), 1.0);
    out.id = in.thing.x;
    return out;
}

// ---- models and grass ----

@fragment
fn fs_mesh(in: Out, @builtin(front_facing) front: bool) -> Targets {
    return meshed(in, front, vec4f(0.0), 0.0);
}

@fragment
fn fs_skinned(in: SkinnedOut, @builtin(front_facing) front: bool) -> Targets {
    posed = true;
    hidden = in.hair;
    // folds: the light tilts as cloth that high would have it (Mikkelsen's bump), and is a little less in the hollows
    // (none on bare skin, which does not hang loose)
    var clad = 1.0;
    if surface.skin.w > 0.5 {
        let at = vec4f(in.rest, 1.0);
        on_head = vec3f(dot(surface.head[0], at), dot(surface.head[1], at), dot(surface.head[2], at));
        let texel = textureSample(picture, smp, in.uv).rgb;
        cloth = clothed(texel);
        bare = fleshed(texel);
        clad = cloth;
    }
    let waves = (0.8 * in.fold.x * drawn_in(in.rest * in.fold.w) + in.fold.y * sin(in.fold.z)) * clad;
    let high = 0.005 * waves;
    let n = normalize(in.normal);
    let sx = dpdx(in.pos);
    let sy = dpdy(in.pos);
    let r1 = cross(sy, n);
    let r2 = cross(n, sx);
    let det = dot(sx, r1);
    let tilted = abs(det) * n - sign(det) * (dpdx(high) * r1 + dpdy(high) * r2);
    let normal = select(n, normalize(tilted), abs(det) > 1e-12);
    let color = in.color * (1.0 + clamp(waves * 0.3, -0.26, 0.07));
    return meshed(Out(in.clip, in.pos, normal, color, in.uv, in.thing, vec4f(0.0), in.glow), front, in.worn, in.height);
}

// How far the tint of a texel of somebody is from that of their face.
fn unlike_skin(texel: vec3f) -> f32 {
    return distance(texel / max(dot(texel, vec3f(1.0)), 0.001), surface.skin.rgb / dot(surface.skin.rgb, vec3f(1.0)));
}

// How far a colour is from grey.
fn colourful(color: vec3f) -> f32 {
    return 1.0 - min(color.r, min(color.g, color.b)) / max(max(color.r, max(color.g, color.b)), 0.001);
}

// How much a pixel of them is on their head: before the neck that goes lower, down to the end of a beard.
fn headed() -> f32 {
    let foot = mix(-0.1, -0.5, smoothstep(0.1, 0.4, on_head.z));
    return smoothstep(foot, foot + 0.15, on_head.y) * (1.0 - smoothstep(1.0, 1.3, length(on_head.xz)));
}

// How much a texel of somebody is bare skin, by its having the tint of their face: about that on the face itself, which
// is painted lighter, redder and greyer from one side to the other. Behind and over it, what is more like the hair is hair.
fn fleshed(texel: vec3f) -> f32 {
    let on = headed();
    let more = 0.07 * on;
    let before = smoothstep(0.05, 0.2, on_head.z) * (1.0 - smoothstep(0.6, 0.75, on_head.y));
    let off = unlike_skin(texel);
    let hair = distance(texel / max(dot(texel, vec3f(1.0)), 0.001), surface.hair.rgb / max(dot(surface.hair.rgb, vec3f(1.0)), 0.001));
    return (1.0 - smoothstep(0.07 + more, 0.14 + more, off)) * (1.0 - on * (1.0 - before) * smoothstep(0.0, 0.03, off - hair))
        * smoothstep(0.12, 0.35, dot(texel, vec3f(1.0)) / dot(surface.skin.rgb, vec3f(1.0)));
}

// How much it is cloth, for certain: none of a head is, and what might be either is neither.
fn clothed(texel: vec3f) -> f32 {
    return smoothstep(0.13, 0.19, unlike_skin(texel)) * (1.0 - headed());
}

// How much of the oil of a face lies on a place on it: on the forehead, down the nose and over the upper lip.
fn oily() -> f32 {
    let side = abs(on_head.x);
    let brow = (1.0 - smoothstep(0.12, 0.38, side)) * smoothstep(0.45, 0.58, on_head.y) * (1.0 - smoothstep(0.75, 0.95, on_head.y));
    let nose = (1.0 - smoothstep(0.05, 0.13, side)) * smoothstep(0.1, 0.16, on_head.y) * (1.0 - smoothstep(0.55, 0.7, on_head.y));
    return max(brow, nose) * smoothstep(0.2, 0.4, on_head.z) * headed();
}

// Whether it is of an ear, which is thin: past the sides of the head, and behind the face.
fn of_ear() -> f32 {
    return smoothstep(0.36, 0.44, abs(on_head.x)) * (1.0 - smoothstep(0.12, 0.25, on_head.z)) * (1.0 - smoothstep(0.5, 0.65, on_head.y)) * headed();
}

// How much redder a texel is than the face: lips are, and have no pores.
fn red_lipped(texel: vec3f) -> f32 {
    return smoothstep(1.15, 1.45, texel.r * surface.skin.g / max(texel.g * surface.skin.r, 0.0001)) * headed();
}

fn meshed(in: Out, front: bool, worn: vec4f, height: f32) -> Targets {
    let texel = textureSample(picture, smp, in.uv);
    let tilt = leaning(textureSample(relief, smp, in.uv).rg);
    let shine = textureSample(shine_map, smp, in.uv);
    let glow = textureSample(glow_map, smp, in.uv).rgb;
    let dp1 = dpdx(in.pos);
    let dp2 = dpdy(in.pos);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);
    // how much of the pixel a cut-out covers: one pixel of soft edge for the window to smooth
    let cover = clamp((texel.a - 0.4) / max(fwidth(texel.a), 0.0001) + 0.5, 0.0, 1.0);
    if cover <= 0.0 || ((in.thing.y & BENDS) != 0u && inside(in.pos)) {
        discard;
    }
    return shaded(in, front, worn, height, cover, texel.rgb, tilt, shine, glow, dp1, dp2, duv1, duv2, true);
}

// The same for what has no holes and bends for nobody. A shader that can drop a pixel makes the
// card shade what is hidden too, so this one never does.
@fragment
fn fs_solid(in: Out, @builtin(front_facing) front: bool) -> Targets {
    let texel = textureSample(picture, smp, in.uv).rgb;
    let tilt = leaning(textureSample(relief, smp, in.uv).rg);
    let shine = textureSample(shine_map, smp, in.uv);
    let glow = textureSample(glow_map, smp, in.uv).rgb;
    let dp1 = dpdx(in.pos);
    let dp2 = dpdy(in.pos);
    let duv1 = dpdx(in.uv);
    let duv2 = dpdy(in.uv);
    return shaded(in, front, vec4f(0.0), 0.0, 1.0, texel, tilt, shine, glow, dp1, dp2, duv1, duv2, false);
}

fn shaded(in: Out, front: bool, worn: vec4f, height: f32, cover: f32, texel: vec3f, tilt: vec3f, shine: vec4f, glow: vec3f,
    dp1: vec3f, dp2: vec3f, duv1: vec2f, duv2: vec2f, holes: bool) -> Targets {
    let look = in.thing.y & 15u;
    var color: vec3f;
    if look == 11u {  // no light falls on it: its own colours
        color = toned(texel * in.color);
    } else if look == 3u || look == 7u {  // grass and weed: darker at the root, lit as the ground it stands on
        let rained = select(0.0, 0.3 * frame.weather.y, look == 3u);
        var albedo = in.color * mix(0.45, 1.35, in.uv.y) * (1.0 - rained);
        var thin = select(0.0, frame.glow.w, look == 3u);
        if look == 3u && frame.haze.w > 0.0 {  // weed is under water, where none lies
            // the tips go first
            let white = laden(frame.haze.w, in.uv.y, open_above(in.pos, vec3f(0.0, 1.0, 0.0)));
            albedo = mix(albedo, SNOW, white);
            thin *= 1.0 - white;
        }
        color = toned(lit_with(in.thrown, albedo, vec3f(0.0, 1.0, 0.0), in.pos, 0.0, thin, vec3f(0.0), MATTE));
    } else {
        var normal = normalize(in.normal);
        if !front && look != 4u {
            normal = -normal;
        }
        var shines = 1.0;  // how rough it is, before anything lies on it
        if surface.glow.w > 0.5 {
            shines = clamp(surface.shine.x * shine.g, 0.0, 1.0);
        }
        // grain, weave or pores close by, less of them on what is polished
        var close = vec3f(0.0);
        let away = distance(in.pos, frame.eye.xyz);
        if look == 0u && away < CLOSE {
            let much = (1.0 - smoothstep(CLOSE * 0.5, CLOSE, away)) * smoothstep(0.1, 0.6, shines) * (1.0 - hidden);
            if posed && surface.skin.w > 0.5 {
                // (between the two there is neither, so that they do not meet at an edge)
                if cloth > 0.0 {
                    close = finely(WEAVE, 0.05, in.uv, dp1, dp2, duv1, duv2) * (much * cloth) * vec3f(1.6, 1.6, 0.7);
                } else {
                    let open = bare * (1.0 - 0.85 * red_lipped(texel)) * mix(0.75, 1.0, max(oily(), 1.0 - headed()));
                    if open > 0.0 {
                        close = finely(PORES, 0.045, in.uv, dp1, dp2, duv1, duv2) * (much * open) * vec3f(1.3, 1.3, 0.13);
                    }
                }
            } else {
                close = finely(GRAIN, 0.22, in.uv, dp1, dp2, duv1, duv2) * much * vec3f(1.6, 1.6, 0.85);
            }
        }
        normal = bumped(normal, tilt + vec3f(close.xy, 0.0), dp1, dp2, duv1, duv2);
        // cut-out pictures are leaves and fronds: let the light through them
        let through = select(0.0, 0.5, holes && textureSampleLevel(picture, smp, in.uv, 8.0).a < 0.95);
        var film = 0.0;
        var white = 0.0;  // the share of it that snow hides
        if (in.thing.y & WORN) != 0u {
            // wet through, or up to a ragged line
            let edge = worn.x + (noise(in.uv * 90.0) - 0.5) * 0.06;
            film = max(worn.y, select(0.0, smoothstep(0.02, -0.02, height - edge), worn.x > 0.0));
            let weave = in.uv * 100.0;
            white = max(settled(worn.z, weave, normal.y + 0.3), settled(worn.w - height * 3.0, weave, 1.0));
        } else if look == 0u && under_water(in.pos) <= 0.0 && frame.weather.y + frame.haze.w > 0.0 && normal.y > 0.2 && through == 0.0 {
            let open = open_above(in.pos, normal);
            film = frame.weather.y * smoothstep(0.2, 0.7, normal.y) * open * 0.8;
            white = settled(frame.haze.w, in.pos.xz * 2.0, normal.y) * open;
        }
        if look == 4u && frame.haze.w > 0.0 {
            white = laden(frame.haze.w, abs(normal.y), open_above(in.pos, vec3f(0.0, 1.0, 0.0)));
        }
        film *= 1.0 - white;
        var laid = texel * in.color * (1.0 + close.z);
        if surface.shine.z > 0.0 && frame.cover.w > 0.0 && in.normal.y > 0.5 {
            let even = textureSampleLevel(picture, smp, in.uv, 6.0).rgb;
            laid = soiled(laid, dot(texel, vec3f(1.0)) / max(dot(even, vec3f(1.0)), 0.001), Spot(in.pos.xz, dp1.xz, dp2.xz));
        }
        var own = mix(laid * (1.0 - 0.45 * film), SNOW, white);
        var rough = MATTE;
        var metal = 0.0;
        if surface.glow.w > 0.5 && white <= 0.5 {  // snow hides what shines
            rough = clamp(surface.shine.x * shine.g, 0.0, 1.0);
            metal = clamp(surface.shine.y * shine.b, 0.0, 1.0);
        }
        var glance = 0.0;  // the bright spot in an eye
        if posed && surface.skin.w > 0.5 && white <= 0.5 {
            // skin is what has the tint of the face: a shirt of that colour is taken for it, which hardly shows
            fair = bare;
            under = normalize(in.normal) * select(-1.0, 1.0, front);
            rough = mix(mix(rough, mix(0.6, 0.42, max(oily(), 0.8 * red_lipped(texel))), fair * 0.85), 1.0, hidden);
            // (nor is what people wear as smooth as some of them are painted: it would look wet)
            rough = max(rough, 0.55 * cloth * (1.0 - metal));
            dull = 0.8;
            // its light is painted on it already: what is painted lighter than the face is comes most of the way back
            // to it, and no skin is so pale that the sun leaves no shape in it
            let over = max(dot(own, vec3f(1.0)) / max(dot(surface.skin.rgb, vec3f(1.0)), 0.001), 0.001);
            var even = own * (min(over, 1.0 + 0.45 * max(over - 1.0, 0.0)) / over);
            // (what shone in the picture that it was painted from is greyer than skin)
            let greyer = colourful(surface.skin.rgb) - colourful(own);
            even = mix(even, surface.skin.rgb * (dot(even, vec3f(1.0)) / max(dot(surface.skin.rgb, vec3f(1.0)), 0.001)), 0.6 * smoothstep(0.0, 0.6, over - 1.0) * smoothstep(0.02, 0.15, greyer) * headed());
            own = mix(own, even * 0.78 / (1.0 + 0.9 * max(dot(even, vec3f(0.3333)) - 0.25, 0.0)), fair);
            if hidden > 0.0 {
                // what is seen between hairs is more hair, whatever is painted there, and dark
                let as_light = clamp(dot(own, vec3f(1.0)) / dot(surface.hair.rgb, vec3f(1.0)), 0.4, 1.1);
                own = mix(own, surface.hair.rgb * as_light, hidden) * (1.0 - 0.45 * hidden);
            }
            if surface.pupils.x >= 0.0 {
                let left = distance(in.uv, surface.pupils.zw) < distance(in.uv, surface.pupils.xy);
                let by = surface.eyes[u32(left)];
                let eye = in_eye(by, in.uv - select(surface.pupils.xy, surface.pupils.zw, left));
                // a wet ball between its lids, the upper one's shade on it
                let wet = 1.0 - smoothstep(0.7, 1.2, dot(eye, eye));
                if wet > 0.0 {
                    let round = eye * vec2f(0.7, 0.3);
                    let ball = bumped(under, vec3f(round.x, -round.y, sqrt(max(1.0 - dot(round, round), 0.1))), dp1, dp2, in_eye(by, duv1), in_eye(by, duv2));
                    normal = normalize(mix(normal, ball, wet));
                    rough = mix(rough, 0.12, wet);
                    fair *= 1.0 - wet;
                    dull *= 1.0 - wet;
                    glance = wet;
                    own *= 1.0 - 0.4 * wet * smoothstep(0.0, 0.9, eye.y);
                }
            }
        }
        // a metal's colour is all in what it mirrors
        let f0 = mix(vec3f(mix(0.04, 0.028, fair)), own, metal);
        var light: vec3f;
        if look == 4u {
            // wood that is of a batch of leaves has no holes in its picture, and lets nothing through
            let thin = select(0.0, frame.glow.w * (1.0 - white), through > 0.0);
            light = lit_with(in.thrown, own * (1.0 - metal), normal, in.pos, through, thin, f0, rough);
        } else {
            light = lit(own * (1.0 - metal), normal, in.pos, through, f0, rough);
        }
        if glance > 0.0 {
            // the bright of the sky over whoever looks, caught in it
            let view = normalize(frame.eye.xyz - in.pos);
            let over = normalize(view + vec3f(0.0, 0.9, 0.0) + 0.35 * cross(vec3f(0.0, 1.0, 0.0), view));
            let caught = pow(max(dot(normal, normalize(view + over)), 0.0), 700.0);
            light += glance * caught * (0.9 * frame.sky_light.rgb + 0.1 * frame.sun_color.rgb);
        }
        color = toned(light + surface.glow.rgb * glow * (1.0 - white) + own * in.glow);
        if film > 0.0 && under_water(in.pos) <= 0.0 {  // wet things shine in the air alone
            color = glossed(color, in.pos, normal, film * 0.5);
        }
    }
    if (in.thing.y & PICKED) != 0u {
        let facing = abs(dot(normalize(in.normal), normalize(frame.eye.xyz - in.pos)));
        let breath = 1.0 - 0.35 * (0.5 + 0.5 * sin(frame.sun.w * 4.5));
        color += vec3f(0.48, 1.0, 0.66) * (pow(1.0 - min(facing, 1.0), 2.4) * 1.5 + 0.16) * breath;
    }
    if (in.thing.y & HIT) != 0u {
        color = mix(color, vec3f(1.0), 0.6);
    }
    var out: Targets;
    out.color = vec4f(hazed(drowned(color, in.pos), in.pos), cover);
    out.id = in.thing.x;
    return out;
}

// ---- by a game's own light, a material with no relief ----

// What `shaded` gives by a game's own light for a material with no relief and no picture of what it
// glows with, on a thing that is neither grass nor worn: there nothing is wet or snowed on, so two
// pictures are read where `shaded` reads four, no relief is worked out and none of that is gone
// through. `shine` is what the material's picture of its roughness and metalness says.
fn owned(in: Out, front: bool, texel: vec3f, cover: f32, through: f32, shine: vec4f) -> Targets {
    let look = in.thing.y & 15u;
    var color: vec3f;
    if look == 11u {  // no light falls on it: its own colours
        color = toned(texel * in.color);
    } else {
        var normal = normalize(in.normal);
        if !front && look != 4u {
            normal = -normal;
        }
        let own = texel * in.color;
        var rough = MATTE;
        var metal = 0.0;
        if surface.glow.w > 0.5 {
            rough = clamp(surface.shine.x * shine.g, 0.0, 1.0);
            metal = clamp(surface.shine.y * shine.b, 0.0, 1.0);
        }
        let f0 = mix(vec3f(0.04), own, metal);
        color = toned(lit_plainly(own * (1.0 - metal), normal, in.pos, through, f0, rough) + surface.glow.rgb + own * in.glow);
    }
    if (in.thing.y & PICKED) != 0u {
        let facing = abs(dot(normalize(in.normal), normalize(frame.eye.xyz - in.pos)));
        let breath = 1.0 - 0.35 * (0.5 + 0.5 * sin(frame.sun.w * 4.5));
        color += vec3f(0.48, 1.0, 0.66) * (pow(1.0 - min(facing, 1.0), 2.4) * 1.5 + 0.16) * breath;
    }
    if (in.thing.y & HIT) != 0u {
        color = mix(color, vec3f(1.0), 0.6);
    }
    var out: Targets;
    out.color = vec4f(hazed(drowned(color, in.pos), in.pos), cover);
    out.id = in.thing.x;
    return out;
}

// What both `vs` and `vs_skinned` give.
struct Either {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) thing: vec2u,
    @location(7) @interpolate(flat) glow: f32,
}

fn as_out(in: Either) -> Out {
    return Out(in.clip, in.pos, in.normal, in.color, in.uv, in.thing, vec4f(0.0), in.glow);
}

@fragment
fn fs_own(in: Either, @builtin(front_facing) front: bool) -> Targets {
    let texel = textureSample(picture, smp, in.uv);
    let shine = textureSample(shine_map, smp, in.uv);
    let cover = clamp((texel.a - 0.4) / max(fwidth(texel.a), 0.0001) + 0.5, 0.0, 1.0);
    if cover <= 0.0 {
        discard;
    }
    // cut-out pictures are leaves and fronds: let the light through them
    let through = select(0.0, 0.5, textureSampleLevel(picture, smp, in.uv, 8.0).a < 0.95);
    return owned(as_out(in), front, texel.rgb, cover, through, shine);
}

// The same for a picture with no holes, also on what bends by its bones: it never drops a pixel, so
// the card need not shade what is hidden.
@fragment
fn fs_own_solid(in: Either, @builtin(front_facing) front: bool) -> Targets {
    return owned(as_out(in), front, textureSample(picture, smp, in.uv).rgb, 1.0, 0.0, textureSample(shine_map, smp, in.uv));
}

// Falling water: strands that go down as fast as they have fallen far, and part on the way.
fn falling(in: Out, normal: vec3f) -> Targets {
    let since = sqrt(max(in.uv.y, 0.0) * 0.204 + 0.05);  // seconds since it left the top
    let v = since - frame.sun.w;
    let u = in.uv.x + (noise(vec2f(in.uv.x * 0.7, v * 0.9)) - 0.5) * 0.5;
    let strands = noise(vec2f(u * 1.7, v * 1.6)) * 0.45 + noise(vec2f(u * 5.3, v * 3.4)) * 0.35 + noise(vec2f(u * 17.0, v * 7.0)) * 0.2;
    let thick = in.color.r;
    var out: Targets;
    let white = smoothstep(0.36, 0.7, strands);
    let color = toned(lit(mix(vec3f(0.16, 0.25, 0.28), vec3f(0.7, 0.76, 0.79), white), normal, in.pos, 0.0, vec3f(0.0), MATTE));
    let cover = smoothstep(0.6, 1.1, strands + thick * 0.55) * smoothstep(0.0, 0.25, thick);
    out.color = vec4f(hazed(color, in.pos), cover * 0.94);
    out.id = in.thing.x;
    return out;
}

// A pane: its colour seen through, and more of the sky in it at a low angle.
@fragment
fn fs_glass(in: Out) -> Targets {
    let view = normalize(frame.eye.xyz - in.pos);
    var normal = normalize(in.normal);
    if dot(normal, view) < 0.0 {
        normal = -normal;
    }
    if in.thing.y == 10u {
        return falling(in, normal);
    }
    let mirror = 0.04 + 0.96 * pow(1.0 - max(dot(view, normal), 0.0), 5.0);
    var bounce = reflect(-view, normal);
    bounce.y = abs(bounce.y);
    var over = sky_at(bounce);
    if frame.zenith.w > 0.5 {
        over = clouded(over, bounce, 0.05);
    }
    var color = mix(toned(lit(in.color, normal, in.pos, 0.0, vec3f(0.0), MATTE)), over, mirror);
    var cover = mix(0.25, 1.0, mirror);
    // the sun in it
    let spark = smoothstep(0.9985, 0.9997, dot(bounce, frame.sun.xyz)) * (1.0 - frame.weather.z) * (1.0 - frame.horizon.w);
    if spark > 0.0 {
        let bright = spark * sunlit(in.pos, normal);
        color = mix(color, vec3f(1.0, 0.97, 0.9), bright);
        cover = max(cover, bright);
    }
    if in.thing.y == 6u {  // a lamp behind it
        let glow = smoothstep(0.25, 1.0, frame.weather.w);
        color = mix(color, vec3f(1.0, 0.62, 0.28), 0.85 * glow);
        cover = max(cover, 0.8 * glow);
    }
    var out: Targets;
    out.color = vec4f(hazed(color, in.pos), cover);
    out.id = in.thing.x;
    return out;
}

// ---- water ----

const DROPS = 40u;  // of spray to a splash, at most

// The ripples a breeze makes: x is how high the water stands, about 0, and yz how fast it rises each
// way. Each wave is shorter than the last, runs a little aside of it and is drawn towards its crest,
// which makes them sharp. They bend, and come in patches, each its own, or their crests would be
// ruled lines. One too short to be seen in a pixel, which is `right` by `down` metres, is left out.
fn ripples(start: vec2f, right: vec2f, down: vec2f) -> vec3f {
    let here = vec2f(noise(start * 0.37 + frame.sun.w * 0.06), noise(start.yx * 0.31 - frame.sun.w * 0.05 + 23.0));
    var p = start + (here - 0.5) * 1.3;
    var sum = vec3f(0.0);
    var k = 1.9;
    for (var i = 0; i < 7; i++) {
        let turn = 0.93 + sin(f32(i) * 2.4 + 0.6) * 1.5;
        let way = vec2f(cos(turn), sin(turn));
        let seen = 1.0 - smoothstep(0.7, 2.2, k * (abs(dot(way, right)) + abs(dot(way, down))));
        let a = k * dot(way, p) - sqrt(9.8 * k) * 0.65 * frame.sun.w + f32(i) * 1.9;
        let high = exp(sin(a) - 1.0);
        let rise = high * cos(a);
        let patchy = 0.5 + 0.5 * sin((here.x + here.y * 0.7) * 9.0 + f32(i) * 2.1);
        sum += vec3f((high - 0.47) / k, way * rise) * seen * patchy;
        p += way * rise * 0.4 / k;
        k *= 1.6;
    }
    return sum;
}

// Noise with no squares to be seen in it, -1 to 1: for edges that are not ruled.
fn ragged(p: vec2f) -> f32 {
    let a = noise(vec2f(p.x * 0.8 + p.y * 0.6, p.y * 0.8 - p.x * 0.6));
    let b = noise(vec2f(p.x * 0.5 - p.y * 0.87, p.y * 0.5 + p.x * 0.87) * 2.3 + 19.0);
    let c = noise(vec2f(p.x * 0.96 + p.y * 0.28, p.y * 0.96 - p.x * 0.28) * 5.1 + 47.0);
    return a * 1.0 + b * 0.62 + c * 0.38 - 1.0;
}

// One long wave going along `way`: its height and its slope.
fn wave(p: vec2f, way: vec2f, long: f32, high: f32) -> vec3f {
    let k = 2.0 * PI / long;
    let a = k * dot(way, p) - sqrt(9.8 * k) * 0.7 * frame.sun.w;
    return vec3f(high * sin(a), way * k * high * cos(a));
}

fn swell(p: vec2f) -> vec3f {
    return wave(p, vec2f(0.6, 0.8), 6.1, 0.026) + wave(p, vec2f(-0.87, 0.5), 3.3, 0.014)
        + wave(p, vec2f(0.96, -0.28), 1.9, 0.006);
}

// The scene as the water mirrors it, left and right swapped (`render::mirrored`), when
// `lamp_count.z` says it was drawn.
@group(1) @binding(5) var mirrored_scene: texture_2d<f32>;

// The surface rises and falls with the long waves; `color.r` is how deep the water is here,
// below zero on the sand that the waves wet, and `color.g` how much of that there is.
@vertex
fn vs_water(in: In) -> Out {
    var out = stood(in);
    // still at the very edge, so that it does not flicker in and out of the shore
    out.pos.y += swell(out.pos.xz).x * smoothstep(0.0, 0.35, in.color.r);
    if frame.surf.w > 0.0 {
        // up over the sand as far as the wave has got, and never under it
        let high = surf(out.pos.xz, in.color.b).high;
        let bed = select(water_level() - in.color.r, in.pos.y, in.color.r < 0.0);
        out.pos.y = max(bed, water_level() + high) + select(0.0, out.pos.y - in.pos.y, in.color.r > 0.0);
    }
    // what lies on the sand is drawn a little nearer than the sand is
    let nearer = select(0.0, 0.003, in.color.r < 0.1);
    out.clip = on_screen(mix(out.pos, frame.eye.xyz, nearer) + vec3f(0.0, nearer, 0.0));
    return out;
}

// A lid leaves its depth behind and nothing else: the water under it is then not drawn.
@fragment
fn fs_lid() -> Targets {
    return Targets(vec4f(0.0), 0u);
}

// Only what the surface adds to what lies under it: the mirrored sky and banks, the light and dark
// of ripples, glints and foam, and at the shore the damp of the sand. The colour comes already
// weighted by how much it covers.
@fragment
fn fs_water(in: Out) -> Targets {
    let t = frame.sun.w;
    let p = in.pos.xz;
    let right = dpdx(p);
    let down = dpdy(p);
    let off_by = vec2f(dpdx(in.color.b), dpdy(in.color.b));
    var depth = in.color.r;
    let surfs = frame.surf.w > 0.0 && in.color.b < 90.0;
    var wave_now: Surf;
    if surfs {
        wave_now = surf(p, in.color.b);
        depth += wave_now.high;
    }
    let to_eye = frame.eye.xyz - in.pos;
    let away = length(to_eye);
    let view = to_eye / away;
    let calm = 1.0 / (1.0 + away * 0.035);
    // each wave runs up the sand and back, not all along the shore at once
    let edge = ragged(p * 1.1);
    let lap = depth + edge * 0.035 + 0.03 * sin(t * 1.1 + noise(p * 0.19) * 9.0);
    let film = smoothstep(-0.05, 0.0, lap);      // 1 where there is any water
    let body = smoothstep(0.0, 0.22, lap);       // and where there is enough to stand in ripples
    // (where there are waves the ground itself is wet: `soaked`)
    let damp = select(smoothstep(-0.24, -0.08, depth + edge * 0.06) * max(in.color.g, smoothstep(-0.03, 0.05, depth)), film, frame.surf.w > 0.0);
    // the long waves, and the ripples of a breeze that comes in patches
    let breeze = mix(0.45, 1.15, noise(p * 0.07 + t * vec2f(0.05, 0.03)));
    let chop = ripples(p, right, down) * breeze * mix(0.2, 1.0, body);
    var slope = swell(p).yz * smoothstep(0.0, 0.35, depth) * mix(0.3, 1.0, calm) + chop.yz * 0.13;
    // light and dark of what moves: a side turned to the light, and one turned away; less by night
    var crest = -dot(chop.yz, normalize(frame.sun.xz + vec2f(0.001, 0.0))) * mix(0.1, 0.03, frame.horizon.w);
    var foam = 0.0;
    for (var i = 0u; i < u32(frame.water.z); i++) {
        let ring = frame.rings[i];
        let off = p - ring.xy;
        let far = length(off);
        let age = ring.z;
        let strong = abs(ring.w);
        let out_by = far - (0.1 + age * 0.75);  // from the front of the ring
        if out_by > 0.6 {
            continue;
        }
        let left = max(1.0 - age / 3.0, 0.0);
        let fade = min(0.35 + strong, 1.3) * left * left * exp(-out_by * out_by * 9.0);
        slope += off / max(far, 0.05) * cos(out_by * 16.0) * fade * 0.3;
        crest += sin(out_by * 16.0) * fade * 1.1;
        if ring.w > 0.0 && age < 0.9 {
            let white = smoothstep(0.12 + strong * 0.2 + age * 0.25, 0.0, far + edge * 0.15);
            foam += white * (1.0 - age / 0.9) * min(strong * 1.5, 1.0);
        }
    }
    for (var i = 0u; i < u32(frame.water.w); i++) {
        let body = frame.contacts[i];
        let off = p - body.xy;
        let far = length(off);
        let out_by = far - body.z;
        if out_by > 0.9 {
            continue;
        }
        // small waves working away from a leg or a body, and a thin broken line of foam round it
        let fade = exp(-max(out_by, 0.0) * 3.5) * smoothstep(-0.03, 0.05, out_by);
        let phase = out_by * 24.0 - t * 5.0 + edge * 2.5;
        slope += off / max(far, 0.05) * cos(phase) * fade * 0.18;
        crest += sin(phase) * fade * 0.7;
        foam += (1.0 - smoothstep(0.0, 0.07, abs(out_by - 0.02))) * clamp(0.45 + edge, 0.0, 1.0);
    }
    // froth where a wave ends on the sand, thick in places and none in others, and lace behind it
    let torn = ragged(p * 3.7 + vec2f(t * 0.11, -t * 0.08));
    let broken = noise(p * 0.6 + 71.0);
    let froth = clamp(0.1 + broken + torn + (noise(p * 17.0) - 0.5) * 1.6 * calm, 0.0, 1.0);
    foam += smoothstep(0.0, 0.006, lap) * exp(-max(lap, 0.0) / (0.005 + 0.03 * broken)) * froth;
    let lace = pow(1.0 - abs(noise(p * 2.7 + edge + t * vec2f(0.21, 0.13)) - noise(p * 3.1 - edge - t * vec2f(0.12, 0.2))), 12.0);
    foam += lace * smoothstep(0.0, 0.03, lap) * (1.0 - smoothstep(0.04, 0.2, lap)) * 0.55;
    if surfs {
        foam += surf_foam(wave_now, p, in.color.b, torn, pow(lace, 0.5)) * smoothstep(0.0, 0.08, lap);
        foam += smoothstep(0.0, 0.006, lap) * exp(-max(lap, 0.0) / 0.05) * clamp(0.35 + torn + broken * 0.5, 0.0, 1.0) * 0.7;
        // how the way to the shore changes along x and z, from how it does across the screen
        let area = right.x * down.y - right.y * down.x;
        var toward = vec2f(0.0);
        if abs(area) > 1e-9 {
            toward = vec2f(off_by.x * down.y - off_by.y * right.y, off_by.y * right.x - off_by.x * down.x) / area;
        }
        toward = toward / max(length(toward), 1.0);
        slope += surf_slope(p, in.color.b, toward.x, toward.y) * smoothstep(0.0, 0.1, lap);
    }
    foam = clamp(foam, 0.0, 1.0);

    if frame.weather.x > 0.0 && away < 25.0 {
        let ring = dimpled(p);
        slope += ring * 0.25;
        crest += (ring.x + ring.y) * 0.5;
    }
    // from below every ripple bends what is seen through it
    slope *= select(1.0, 2.2, eye_under());
    let normal = normalize(vec3f(-slope.x, 1.0, -slope.y));
    let sun = sunlit(in.pos, vec3f(0.0, 1.0, 0.0));
    var color: vec3f;
    var cover: f32;
    if eye_under() {
        let seen = from_below(-view, normal, crest);
        color = seen.rgb;
        cover = seen.a;
    } else {
        var bounce = reflect(-view, normal);
        bounce.y = abs(bounce.y);
        // low in the mirror are the dark of banks and trees, over them the sky
        let banks = toned(vec3f(0.03, 0.055, 0.04) * (frame.sky_light.rgb * 1.4 + frame.sun_color.rgb * 0.3));
        var mirrored = mix(banks, sky_at(bounce), smoothstep(0.02, 0.2, bounce.y));
        if frame.lamp_count.z != 0u {
            // ripples break the picture up, less far off where they are too small to see
            let at = in.clip.xy / (vec2f(textureDimensions(mirrored_scene)) * 3.0);
            let uv = vec2f(1.0 - at.x, at.y) + vec2f(-slope.x, slope.y * 2.0) * 0.16 * calm;
            // a face of a ripple that leans away mirrors lower, where it is darker
            let lean = mix(0.62, 0.95, smoothstep(0.02, 0.3, bounce.y));
            mirrored = textureSampleLevel(mirrored_scene, smp, clamp(uv, vec2f(0.002), vec2f(0.998)), 0.0).rgb * lean;
        }
        // a film of water on the sand mirrors less, and damp sand hardly at all
        let wet = damp * 0.1 + film * 0.4 + body * 0.5;
        let mirror = (0.05 + 0.95 * pow(1.0 - max(dot(view, normal), 0.0), 4.0)) * wet;
        let glint = pow(max(dot(bounce, frame.sun.xyz), 0.0), 400.0) * sun * wet;
        // the lit and shaded sides of each ripple, which show looking down, where it mirrors little
        let skylight = toned(frame.sky_light.rgb + frame.sun_color.rgb * 0.15 * sun);
        // (over a true picture of the banks the ripples need more of their own to show)
        let stronger = select(1.0, 4.0, frame.lamp_count.z != 0u);
        let shade = clamp(-crest * stronger, 0.0, 1.0) * 0.28;
        // wet sand is darker, and deep water darkest of all
        let dark = damp * 0.32 + 0.14 * smoothstep(0.1, 1.2, depth);
        cover = 1.0 - (1.0 - mirror) * (1.0 - shade * body) * (1.0 - dark);
        color = mirrored * mirror + skylight * clamp(crest * stronger, 0.0, 1.0) * 0.27 * body + frame.sun_color.rgb * glint * 0.5;
    }
    let white = toned(vec3f(0.55, 0.58, 0.6) * (frame.sky_light.rgb + frame.sun_color.rgb * 0.4 * sun));
    color = mix(color, white, foam * 0.8);
    cover = mix(cover, 1.0, foam * 0.8);
    let solid = max(cover, 0.001);
    var out: Targets;
    out.color = vec4f(hazed(drowned(color / solid, in.pos), in.pos) * solid, cover);
    out.id = in.thing.x;
    return out;
}

// ---- spray ----

struct SprayOut {
    @builtin(position) clip: vec4f,
    @location(0) across: vec2f,
    @location(1) pos: vec3f,
}

// Droplets thrown up by each splash, worked out from how old it is: nothing is kept for them.
@vertex
fn vs_spray(@builtin(vertex_index) i: u32) -> SprayOut {
    var corners = array<vec2f, 6>(vec2f(-1.0, -1.0), vec2f(1.0, -1.0), vec2f(1.0, 1.0),
                                  vec2f(-1.0, -1.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    let corner = corners[i % 6u];
    let drop = i / 6u % DROPS;
    let ring = frame.rings[i / 6u / DROPS];
    let strong = ring.w;
    let seed = vec2f(floor(ring.x * 37.0) + f32(drop) * 13.0, floor(ring.y * 37.0));
    let a = hash(seed);
    let b = hash(seed + vec2f(0.0, 7.0));
    let c = hash(seed + vec2f(11.0, 0.0));
    let age = ring.z - 0.09 * hash(seed + vec2f(5.0, 3.0));  // they do not all leave at once
    let out_at = 0.04 + 0.16 * c * c + (0.2 + strong * 0.6) * (0.2 + 0.8 * b) * max(age, 0.0);
    var at = vec3f(ring.x, frame.water.x, ring.y) + vec3f(cos(a * 2.0 * PI), 0.0, sin(a * 2.0 * PI)) * out_at;
    at.y += (0.8 + strong * 1.6) * (0.2 + 0.8 * c) * age - 4.9 * age * age;
    var out: SprayOut;
    if strong <= 0.0 || age < 0.0 || f32(drop) > 8.0 + strong * 40.0 || at.y < frame.water.x {
        out.clip = vec4f(0.0, 0.0, 0.0, 1.0);  // a triangle of no size
        return out;
    }
    let right = normalize(cross(at - frame.eye.xyz, vec3f(0.0, 1.0, 0.0)));
    let up = normalize(cross(right, at - frame.eye.xyz));
    let size = (0.006 + 0.005 * strong) * (0.4 + 1.2 * hash(seed + vec2f(2.0, 9.0)));
    out.pos = at + (right * corner.x + up * corner.y * 2.0) * size;
    out.clip = on_screen(out.pos);
    out.across = corner;
    return out;
}

@fragment
fn fs_spray(in: SprayOut) -> Targets {
    let soft = 1.0 - dot(in.across, in.across);
    if soft <= 0.0 {
        discard;
    }
    let cover = min(soft * 1.5, 1.0) * 0.75;
    let color = toned(vec3f(0.7, 0.76, 0.8) * (frame.sky_light.rgb + frame.sun_color.rgb * 0.4));
    var out: Targets;
    out.color = vec4f(hazed(drowned(color, in.pos), in.pos) * cover, cover);
    out.id = 0u;
    return out;
}

// ---- smoke ----

struct SmokeOut {
    @builtin(position) clip: vec4f,
    @location(0) across: vec2f,
    @location(1) pos: vec3f,
    @location(2) color: vec3f,
    @location(3) grain: vec2f,  // where in the noise this is
    @location(4) @interpolate(flat) thick: f32,
    // of a flame, half its width in metres and a number of its own; 0 for a puff
    @location(5) @interpolate(flat) flame: vec2f,
}

// One puff: a sheet turned to the eye, as `Batch::puff` tells it. Or one flame (fire.rs), told the same way
// with its foot as the place and its heat as the thickness.
@vertex
fn vs_smoke(in: In) -> SmokeOut {
    let at = in.m3.xyz;
    let size = length(in.m0.xyz);
    let own = length(in.m2.xyz) / size - 1.0;
    if in.uv.x > 0.5 {
        return flame_sheet(in, at, size, own);
    }
    let right = normalize(cross(at - frame.eye.xyz, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-6, 0.0, 0.0));
    let up = normalize(cross(right, at - frame.eye.xyz));
    var out: SmokeOut;
    out.pos = at + (right * in.pos.x + up * in.pos.y) * size;
    out.clip = on_screen(out.pos);
    out.across = in.pos.xy;
    // each turned its own way, so that no two are alike
    let turn = own * 2.0 * PI;
    out.grain = mat2x2f(cos(turn), sin(turn), -sin(turn), cos(turn)) * in.pos.xy * 2.2 + vec2f(own * 97.0, own * 53.0);
    out.color = in.color;
    // one on the lens would hide everything
    out.thick = length(in.m1.xyz) / size * smoothstep(0.3, 1.5, distance(at, frame.eye.xyz));
    return out;
}

fn flame_sheet(in: In, at: vec3f, size: f32, own: f32) -> SmokeOut {
    let heat = length(in.m1.xyz) / size;
    let to = at - frame.eye.xyz;
    let far = max(length(to), 1e-3);
    let right = normalize(cross(to, vec3f(0.0, 1.0, 0.0)) + vec3f(1e-6, 0.0, 0.0));
    // it stands, and from above leans back enough to be seen
    let up = normalize(vec3f(0.0, 1.4, 0.0) + normalize(cross(right, to)));
    var out: SmokeOut;
    out.pos = at + right * in.pos.x * size + up * (in.pos.y * 0.5 + 0.5) * size * (1.7 + 1.4 * heat);
    // a little nearer than it is, so that what burns does not cut it in two
    let near = out.pos + (frame.eye.xyz - out.pos) * min(0.35 * size / far, 0.3);
    out.clip = on_screen(near);
    out.across = in.pos.xy;
    out.color = in.color;
    out.flame = vec2f(size, own);
    out.thick = heat * smoothstep(0.2, 1.2, far / (size * 2.0 + 0.15));
    return out;
}

// A flame as it is at `x` across it, -1 to 1, and `y` up it, 0 to 1: noise that rises through a standing tongue
// tears it, the more the larger it is, and that of a candle only leans.
fn fs_flame(in: SmokeOut) -> Targets {
    let x = in.across.x;
    let y = in.across.y * 0.5 + 0.5;
    let heat = in.thick;
    let own = in.flame.y;
    let wild = smoothstep(0.025, 0.12, in.flame.x);
    // (large ones flicker slower)
    let rise = frame.sun.w * 1.5 / sqrt(max(in.flame.x, 0.12)) + own * 31.0;
    let q = vec2f(x * 1.7 + own * 97.0, y * 2.6 - rise);
    let big = noise(q);
    let small = noise(vec2f(q.x * 2.3 + 7.0, q.y * 2.2 - rise * 0.7));
    let torn = big * 0.45 + small * 0.35 + noise(vec2f(q.x * 5.1 + 3.0, q.y * 3.6 - rise * 1.4)) * 0.2 - 0.5;
    let lean = (big - 0.5) * 1.3 * wild * y + 0.12 * (1.0 - wild) * sin(frame.sun.w * 5.3 + own * 9.0) * y * y;
    let half = 0.78 * sqrt(smoothstep(-0.1, 0.25, y)) * pow(1.0 - y, 0.7);
    let edge = 1.0 - smoothstep(0.85, 1.0, abs(x));
    var f = (1.0 - abs(x + lean) / max(half, 0.02)) * 1.15 + torn * (1.3 + 2.2 * y) * wild - 0.3 * y * wild;
    f = clamp(f, 0.0, 1.2) * smoothstep(0.0, 0.05 + 0.13 * wild, y + 0.08 * wild * (small - 0.3)) * edge * (1.0 - smoothstep(0.8, 1.0, y));
    let body = smoothstep(0.0, 0.62, f) * min(heat * 1.7, 1.0);
    let hot = clamp(f * 0.95 - y * 0.5 + torn * 1.1 * wild - (1.0 - heat) * 0.45, 0.0, 1.0);
    let color = mix(mix(vec3f(0.55, 0.05, 0.004), vec3f(1.5, 0.3, 0.02), smoothstep(0.0, 0.4, hot)), vec3f(2.3, 0.85, 0.11), smoothstep(0.35, 1.05, hot));
    // the air about it glows
    let rim = max(abs(x), abs(in.across.y));
    let halo = exp(-(x * x * 4.0 + (y - 0.35) * (y - 0.35) * 9.0)) * (1.0 - rim * rim * rim * rim) * 0.1 * heat;
    if body + halo <= 0.004 {
        discard;
    }
    var out: Targets;
    // it hides the less of what is behind it the thinner it is, and adds its own light to that
    let light = hazed(drowned(toned(color), in.pos), in.pos) * body + toned(vec3f(1.2, 0.4, 0.06)) * halo;
    out.color = vec4f(light, body * (0.35 + 0.45 * smoothstep(0.1, 0.7, hot)));
    out.id = 0u;
    return out;
}

@fragment
fn fs_smoke(in: SmokeOut) -> Targets {
    if in.flame.x > 0.0 {
        return fs_flame(in);
    }
    let wisps = noise(in.grain) * 0.65 + noise(in.grain * 2.7) * 0.35;
    // ragged and uneven, thickest in the middle, and gone before the sheet's edge
    let middle = length(in.across);
    let shape = smoothstep(1.0, 0.15, middle + (wisps - 0.5) * 0.9) * smoothstep(1.0, 0.8, middle);
    let cover = min(in.thick * shape * (0.5 + wisps), 1.0);
    if cover <= 0.004 {
        discard;
    }
    let lit = toned(in.color * (frame.sky_light.rgb + frame.sun_color.rgb * 0.4) * (0.75 + 0.5 * wisps));
    var out: Targets;
    out.color = vec4f(hazed(drowned(lit, in.pos), in.pos) * cover, cover);
    out.id = 0u;
    return out;
}

// ---- rain ----

const RAIN_BOX = 24.0;   // sides of the box round the eye that drops fall in, and how tall it is
const RAIN_TALL = 16.0;
const STREAK = 0.6;

struct DropOut {
    @builtin(position) clip: vec4f,
    @location(0) across: vec2f,  // from side to side, and along from the tail to the head
    @location(1) cover: f32,
    @location(2) pos: vec3f,
    @location(3) @interpolate(flat) flake: u32,  // round and white, and not a streak
}

fn no_drop() -> DropOut {
    var out: DropOut;
    out.clip = vec4f(0.0, 0.0, 0.0, 1.0);  // a triangle of no size
    return out;
}

// A thin strip from `tail` to `head`, turned to the eye. One finer than a pixel is drawn a pixel
// wide and as much fainter, so that it does not sparkle.
fn strip(tail: vec3f, head: vec3f, corner: vec2f, cover: f32) -> DropOut {
    let far = distance(head, frame.eye.xyz);
    let half = max(0.0045, far * 0.0007);
    let side = normalize(cross(head - tail, head - frame.eye.xyz) + vec3f(1e-6, 0.0, 0.0));
    var out: DropOut;
    out.pos = mix(tail, head, corner.y) + side * corner.x * half;
    out.clip = on_screen(out.pos);
    out.across = corner;
    // one by the lens would be a bar, and the last ones off thin out
    out.cover = cover * 0.0045 / half * smoothstep(0.6, 4.0, far) * smoothstep(RAIN_BOX * 0.5, RAIN_BOX * 0.36, far);
    return out;
}

fn corner_of(i: u32) -> vec2f {
    var corners = array<vec2f, 6>(vec2f(-1.0, 0.0), vec2f(1.0, 0.0), vec2f(1.0, 1.0),
                                  vec2f(-1.0, 0.0), vec2f(1.0, 1.0), vec2f(-1.0, 1.0));
    return corners[i % 6u];
}

fn wrapped(x: vec3f, size: vec3f) -> vec3f {
    return x - floor(x / size) * size;
}

// How many metres of the way down are left from here to whatever the rain strikes on this line;
// below zero under a roof.
fn left_to_fall(p: vec3f) -> f32 {
    let at = frame.open * vec4f(p, 1.0);
    let side = f32(textureDimensions(open_map).x);
    let spot = vec2i((at.xy * vec2f(0.5, -0.5) + 0.5) * side);
    if any(spot < vec2i(0)) || any(spot >= vec2i(i32(side))) {
        return -1.0;
    }
    return (textureLoad(open_map, spot, 0) - at.z) * frame.falling.w;
}

// Each drop is at its own place in a box that repeats without end; the one drawn is that nearest
// the eye, so drops stay on their lines however the eye moves.
@vertex
fn vs_drop(@builtin(vertex_index) i: u32) -> DropOut {
    let n = f32(i / 6u);
    let size = vec3f(RAIN_BOX, RAIN_TALL, RAIN_BOX);
    // quarters of a metre a second, so that all have fallen whole boxes when the time starts again
    let speed = 10.0 + floor(hash(vec2f(n, 1.0)) * 8.0) * 0.25;
    let start = vec3f(hash(vec2f(n, 2.0)), hash(vec2f(n, 3.0)), hash(vec2f(n, 4.0))) * size;
    let gone = vec3f(frame.blown.x, -speed * frame.haze.y, frame.blown.y);
    let low = frame.eye.xyz - size * vec3f(0.5, 0.4, 0.5);
    let head = low + wrapped(start + gone - low, size);
    if left_to_fall(head) < 0.0 || head.y < water_level() {
        return no_drop();
    }
    return strip(head - frame.falling.xyz * STREAK, head, corner_of(i), 0.34);
}

// Where drops strike, on whatever is topmost there: three flicks thrown up, soon gone.
@vertex
fn vs_strike(@builtin(vertex_index) i: u32) -> DropOut {
    const LIFE = 0.14;
    let n = f32(i / 18u);
    let turn = frame.haze.y / LIFE + hash(vec2f(n, 5.0));
    let seed = vec2f(n, 6.0 + 8.0 * floor(turn));
    let age = fract(turn) * LIFE;
    let size = vec3f(RAIN_BOX);
    let low = frame.eye.xyz - size * 0.5;
    var at = low + wrapped(vec3f(hash(seed), 0.0, hash(seed + vec2f(0.0, 1.0))) * RAIN_BOX - low, size);
    at.y = frame.eye.y;
    let down = left_to_fall(at);
    at += frame.falling.xyz * down;
    if at.y < water_level() {
        at -= frame.falling.xyz * (water_level() - at.y) / -frame.falling.y;
    }
    if abs(down) > 60.0 {
        return no_drop();
    }
    let one = seed + vec2f(f32(i / 6u % 3u) * 8191.0, 2.0);
    let kick = vec3f(hash(one) * 1.3 - 0.65, 0.8 + hash(one + vec2f(0.0, 1.0)) * 0.6, hash(one + vec2f(0.0, 2.0)) * 1.3 - 0.65);
    let pos = at + kick * age - vec3f(0.0, 4.9 * age * age - 0.01, 0.0);
    let way = normalize(kick - vec3f(0.0, 9.8 * age, 0.0));
    return strip(pos - way * 0.0275, pos + way * 0.0275, corner_of(i), 0.55);
}

const SNOW_BOX = 32.0;

// Flakes fall the same way, slowly, and wander.
@vertex
fn vs_flake(@builtin(vertex_index) i: u32) -> DropOut {
    let n = f32(i / 6u);
    let size = vec3f(SNOW_BOX, RAIN_TALL, SNOW_BOX);
    let speed = 1.0 + floor(hash(vec2f(n, 31.0)) * 7.0) * 0.125;
    let start = vec3f(hash(vec2f(n, 32.0)), hash(vec2f(n, 33.0)), hash(vec2f(n, 34.0))) * size;
    let gone = vec3f(frame.blown.z, -speed * frame.haze.y, frame.blown.w);
    let low = frame.eye.xyz - size * vec3f(0.5, 0.4, 0.5);
    var at = low + wrapped(start + gone - low, size);
    let own = hash(vec2f(n, 35.0)) * 2.0 * PI;
    at += vec3f(sin(frame.sun.w * 1.2 + own), 0.0, cos(frame.sun.w * 0.9 + own * 2.0)) * 0.35;
    if left_to_fall(at) < 0.0 || at.y < water_level() {
        return no_drop();
    }
    let far = distance(at, frame.eye.xyz);
    let half = max(0.022 + 0.012 * hash(vec2f(n, 36.0)), far * 0.0012);
    let right = normalize(cross(at - frame.eye.xyz, vec3f(0.0, 1.0, 0.0)));
    let up = normalize(cross(right, at - frame.eye.xyz));
    let corner = corner_of(i) * vec2f(1.0, 2.0) - vec2f(0.0, 1.0);
    var out: DropOut;
    out.pos = at + (right * corner.x + up * corner.y) * half;
    out.clip = on_screen(out.pos);
    out.across = corner;
    out.cover = 0.9 * smoothstep(0.5, 2.5, far) * smoothstep(SNOW_BOX * 0.5, SNOW_BOX * 0.36, far);
    out.flake = 1u;
    return out;
}

@fragment
fn fs_drop(in: DropOut) -> Targets {
    let along = min(in.across.y / 0.7, (1.0 - in.across.y) / 0.3);
    var cover = in.cover * along * (1.0 - in.across.x * in.across.x * 0.6);
    if in.flake == 1u {
        cover = in.cover * smoothstep(1.0, 0.35, length(in.across));
    }
    let light = (frame.sky_light.rgb * 1.3 + frame.sun_color.rgb * 0.4) * (1.0 - 0.75 * frame.horizon.w);
    let color = toned(select(vec3f(0.72, 0.76, 0.8), vec3f(1.0, 1.02, 1.07), in.flake == 1u) * light);
    var out: Targets;
    out.color = vec4f(hazed(color, in.pos) * cover, cover);
    out.id = 0u;
    return out;
}

// ---- the sky behind everything ----

struct SkyOut {
    @builtin(position) clip: vec4f,
    @location(0) ndc: vec2f,
}

@vertex
fn vs_sky(@builtin(vertex_index) i: u32) -> SkyOut {
    let p = vec2f(f32((i << 1u) & 2u), f32(i & 2u)) * 2.0 - 1.0;
    var out: SkyOut;
    out.clip = vec4f(p, 1.0, 1.0);
    out.ndc = p;
    return out;
}

@fragment
fn fs_sky(in: SkyOut) -> Targets {
    if frame.own.x > 0.5 {
        var plain: Targets;
        plain.color = vec4f(toned(frame.background.rgb), 1.0);
        plain.id = 0u;
        return plain;
    }
    let far = frame.inverse * vec4f(in.ndc, 1.0, 1.0);
    let d = normalize(far.xyz / far.w);
    var color = sky_at(d);
    if frame.zenith.w > 0.5 {
        let night = frame.horizon.w;
        // the sun, or at night the moon, where the light comes from
        let over = frame.weather.z;
        let clear = 1.0 - over;  // what the cloud leaves of sun, moon and stars
        color += smoothstep(0.9995, 0.9998, dot(d, frame.real_sun.xyz)) * vec3f(4.0, 3.2, 2.2) * clear;
        // until the moon has taken over, the light comes from the sun's side and there is no moon there
        let moon = night * f32(dot(frame.sun.xyz, frame.real_sun.xyz) < 0.0);
        color = mix(color, vec3f(0.75, 0.8, 0.9), smoothstep(0.9996, 0.9998, dot(d, frame.sun.xyz)) * moon * clear);
        let cell = floor(d * 220.0);
        // one in a few hundred cells of the sky holds a star, round about the cell's middle
        let off = d * 220.0 - cell - 0.5;
        let dot_of = 1.0 - smoothstep(0.2, 0.45, length(off - d * dot(off, d)));
        let star = step(0.9975, hash(vec2f(cell.x + cell.z * 449.0, cell.y))) * dot_of;
        color += vec3f(star * night * smoothstep(0.0, 0.25, d.y) * 1.4 * clear);
        color = clouded(color, d, 0.0);
    }
    if eye_under() {
        color = sunk_sky(color, d);
    }
    if frame.real_sun.w > 0.0 {
        // half a step of eight bits up or down, or the grading pulls the steps apart into bands (grade.wgsl);
        // a step is so much light the more of it there is, by about its root
        let grain = (fract(dot(in.clip.xy, vec2f(0.7548777, 0.5698403))) - 0.5) / 255.0;
        color = max(color + grain * 2.0 * sqrt(max(color, vec3f(0.0))), vec3f(0.0));
    }
    var out: Targets;
    out.color = vec4f(color, 1.0);
    out.id = 0u;
    return out;
}
