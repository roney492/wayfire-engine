struct Lamp {
    at: vec4f,     // w is how far it reaches
    color: vec4f,  // w is the share of the sky's light that gets into its room
    low: vec4f,    // the room's corners: nothing outside them is lit by it
    high: vec4f,
}

struct Frame {
    view_proj: mat4x4f,
    inverse: mat4x4f,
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
    glow: vec4f,          // toward a low sun
    real_sun: vec4f,
    people: vec4u,        // whom leaves give way to: x is how many
    balls: array<vec4f, 8>,  // round each of them
    spans: array<vec4u, 8>,  // where each one's limbs are: first, count
    limbs: array<Limb, 128>,
    water: vec4f,                // its level, 1 when there is water, how many rings and contacts
    rings: array<vec4f, 48>,     // x, z, seconds old, strength: above zero it threw spray
    contacts: array<vec4f, 24>,  // x, z, how thick: where someone stands through the surface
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
@group(1) @binding(0) var picture: texture_2d<f32>;
@group(1) @binding(1) var relief: texture_2d<f32>;
@group(1) @binding(2) var shine_map: texture_2d<f32>;  // green is roughness, blue metalness
@group(1) @binding(3) var glow_map: texture_2d<f32>;
@group(1) @binding(4) var<uniform> surface: Surface;

struct Surface {
    glow: vec4f,   // w is 1 when the material says how it shines
    shine: vec4f,  // x is its roughness, y its metalness
}

const PI = 3.14159265;
const BENDS = 8u;    // on thing.y, over the look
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
}

struct Out {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) normal: vec3f,
    @location(2) color: vec3f,
    @location(3) uv: vec2f,
    @location(4) @interpolate(flat) thing: vec2u,
}

// How far `p` is from the middle line of a limb, and the nearest point on it.
fn nearest(p: vec3f, limb: Limb) -> vec3f {
    let along = limb.b.xyz - limb.a.xyz;
    let t = clamp(dot(p - limb.a.xyz, along) / max(dot(along, along), 0.0001), 0.0, 1.0);
    return limb.a.xyz + along * t;
}

// Out of any limb it is in or near, to the side it is already
// on, and down a little, but not into the ground the plant at `root` grows from.
fn aside(start: vec3f, root: vec3f) -> vec3f {
    var p = start;
    for (var g = 0u; g < frame.people.x; g++) {
        if distance(p, frame.balls[g].xyz) > frame.balls[g].w + CLEAR {
            continue;
        }
        let span = frame.spans[g];
        for (var i = span.x; i < span.x + span.y; i++) {
            let limb = frame.limbs[i];
            let on = nearest(p, limb);
            let off = p - on;
            let r = limb.a.w + CLEAR;
            if dot(off, off) >= r * r {
                continue;
            }
            var away = off.xz;
            if dot(away, away) < 0.000001 {
                away = p.xz - root.xz + vec2f(0.001, 0.0);
            }
            let to = on.xz + normalize(away) * sqrt(max(r * r - off.y * off.y, 0.0));
            let moved = distance(to, p.xz);
            p = vec3f(to.x, max(p.y - moved * 0.55, min(p.y, root.y + 0.02)), to.y);
        }
    }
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
            if distance(p, nearest(p, frame.limbs[i])) < frame.limbs[i].a.w {
                return true;
            }
        }
    }
    return false;
}

fn placed(in: In) -> vec3f {
    var world = (mat4x4f(in.m0, in.m1, in.m2, in.m3) * vec4f(in.pos, 1.0)).xyz;
    if (in.thing.y & 7u) == 3u {  // grass leans with the wind, more at the tip
        let sway = sin(frame.sun.w * 1.7 + world.x * 0.7 + world.z * 0.45) * 0.07 * in.uv.y * in.uv.y;
        world += vec3f(sway, 0.0, sway * 0.6);
    }
    if (in.thing.y & BENDS) != 0u {
        world = aside(world, in.m3.xyz);
    }
    return world;
}

// What a skinned vertex has besides.
struct Pull {
    @location(9) first: u32,    // where its thing's bones begin
    @location(10) bones: vec4u,
    @location(11) weights: vec4f,
}

// The vertex carried by the weighted mix of its bones.
fn bent(in: In, pull: Pull) -> In {
    let at = pull.first + pull.bones;
    let blend = bones[at.x] * pull.weights.x + bones[at.y] * pull.weights.y
        + bones[at.z] * pull.weights.z + bones[at.w] * pull.weights.w;
    var out = in;
    out.pos = (blend * vec4f(in.pos, 1.0)).xyz;
    out.normal = (blend * vec4f(in.normal, 0.0)).xyz;
    return out;
}

fn stood(in: In) -> Out {
    let world = placed(in);
    var out: Out;
    out.clip = frame.view_proj * vec4f(world, 1.0);
    out.pos = world;
    out.normal = (mat4x4f(in.m0, in.m1, in.m2, in.m3) * vec4f(in.normal, 0.0)).xyz;
    out.color = in.color;
    out.uv = in.uv;
    out.thing = in.thing;
    return out;
}

@vertex
fn vs(in: In) -> Out {
    return stood(in);
}

@vertex
fn vs_skinned(in: In, pull: Pull) -> Out {
    return stood(bent(in, pull));
}

// ---- shadows ----

struct ShadowOut {
    @builtin(position) clip: vec4f,
    @location(0) uv: vec2f,
}

fn cast_from(in: In) -> ShadowOut {
    var out: ShadowOut;
    out.clip = frame.light * vec4f(placed(in), 1.0);
    out.uv = in.uv;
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
    if textureSample(picture, smp, in.uv).a < 0.4 {
        discard;
    }
}

// 1 in the sun, 0 in shadow, softened over nine samples of one square's depth picture.
fn compared(clip: vec4f, layer: i32, bias: f32) -> f32 {
    let uv = clip.xy * vec2f(0.5, -0.5) + 0.5;
    let texel = 1.0 / f32(textureDimensions(shadow_map).x);
    var sum = 0.0;
    for (var y = -1; y <= 1; y++) {
        for (var x = -1; x <= 1; x++) {
            let at = uv + vec2f(f32(x), f32(y)) * texel;
            sum += textureSampleCompareLevel(shadow_map, shadow_smp, at, layer, clip.z - bias);
        }
    }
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
    let uv = vec2f(atan2(d.z, d.x) / (2.0 * PI) + 0.5, acos(clamp(d.y, -1.0, 1.0)) / PI);
    return textureSampleLevel(sky, smp, uv, 0.0).rgb;
}

fn toned(c: vec3f) -> vec3f {  // a film-like curve (Narkowicz's fit of ACES)
    return clamp((c * (2.51 * c + 0.03)) / (c * (2.43 * c + 0.59) + 0.14), vec3f(0.0), vec3f(1.0));
}

fn hazed(color: vec3f, pos: vec3f) -> vec3f {
    let away = pos - frame.eye.xyz;
    let fog = 1.0 - exp(-pow(length(away) * 0.0021, 1.6));
    let flat_way = normalize(vec3f(away.x, 0.0, away.z));
    return mix(color, sky_at(normalize(flat_way + vec3f(0.0, 0.06, 0.0))), fog);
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

// `f0` is how much the surface mirrors seen head on, and `rough` how blurred; a `rough` above 1
// is matte, which gives back `albedo` alone.
fn lit(albedo: vec3f, normal: vec3f, pos: vec3f, through: f32, f0: vec3f, rough: f32) -> vec3f {
    let facing = dot(normal, frame.sun.xyz);
    // leaves let some light through from behind
    let direct = max(facing, 0.0) + through * max(-facing, 0.0);
    let in_sun = sunlit(pos, normal);
    let sun = direct * in_sun * frame.sun_color.rgb;
    let shines = rough <= 1.0;
    let view = normalize(frame.eye.xyz - pos);
    var back = vec3f(0.0);  // glints and what is mirrored
    if shines {
        back = glint(normal, view, frame.sun.xyz, f0, rough) * in_sun * frame.sun_color.rgb;
    }
    var around = mix(frame.ground_light.rgb, frame.sky_light.rgb, normal.y * 0.5 + 0.5);
    var lamps = vec3f(0.0);
    var sky_share = 1.0;
    for (var i = 0u; i < frame.lamp_count.x; i++) {
        let lamp = frame.lamps[i];
        if all(pos >= lamp.low.xyz) && all(pos <= lamp.high.xyz) {
            sky_share = lamp.color.w;
            let away = lamp.at.xyz - pos;
            let far = length(away);
            let fade = clamp(1.0 - pow(far / lamp.at.w, 4.0), 0.0, 1.0);
            // a little round the side, as light off the walls would
            let face = max(dot(normal, away / max(far, 0.001)) * 0.6 + 0.4, 0.0);
            lamps += lamp.color.rgb * face * fade * fade / max(far, 1.0);
            if shines {
                let to = away / max(far, 0.001);
                back += glint(normal, view, to, f0, rough) * lamp.color.rgb * fade * fade / max(far, 1.0);
            }
        }
    }
    if shines {
        // the sky above and the ground below, mirrored: they meet at a horizon as sharp as the
        // surface is smooth
        let soft = mix(0.03, 1.0, rough);
        let up = smoothstep(-soft, soft, reflect(-view, normal).y);
        let mirrored = mix(mix(frame.ground_light.rgb, frame.sky_light.rgb, up), around, rough * rough);
        let low = pow(1.0 - max(dot(normal, view), 0.0), 5.0);
        back += mirrored * (f0 + (max(vec3f(1.0 - rough), f0) - f0) * low) * sky_share;
    }
    return albedo * (sun + around * sky_share + lamps) + back;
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
    return normalize(across * scale * tilt.x - down * scale * tilt.y + normal * tilt.z);
}

// ---- the ground ----

// Under the water, or -1 where there is none.
fn under_water(pos: vec3f) -> f32 {
    return select(-1.0, frame.water.x - pos.y, frame.water.y > 0.5);
}

// The colour of deep water under this sky, as toned as what it is mixed with.
fn murk() -> vec3f {
    let light = frame.sky_light.rgb * 1.2 + frame.sun_color.rgb * max(frame.sun.y, 0.0) * 0.4;
    return toned(vec3f(0.018, 0.075, 0.07) * light);
}

// What is seen through water fades into its colour, red first, by how far through it the eye
// looks and how deep it lies.
fn drowned(color: vec3f, pos: vec3f) -> vec3f {
    let under = under_water(pos);
    let eye_under = under_water(frame.eye.xyz);
    if frame.water.y < 0.5 || (under <= 0.0 && eye_under <= 0.0) {
        return color;
    }
    // the share of the way from the eye that is in the water
    var share = 1.0;
    if under <= 0.0 || eye_under <= 0.0 {
        share = max(under, eye_under) / max(abs(frame.eye.y - pos.y), 0.001);
    }
    let through = distance(pos, frame.eye.xyz) * share;
    // an eye under the water sees farther through it than one looking down into it
    let thick = select(1.0, 0.35, eye_under > 0.0);
    let left = exp(-(through * vec3f(0.5, 0.27, 0.23) + max(under, 0.0) * vec3f(0.75, 0.4, 0.33)) * thick);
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

fn layer(uv: vec2f, n: i32) -> vec3f {
    return textureSample(ground_color, smp, uv, n).rgb;
}

fn bump(uv: vec2f, n: i32) -> vec3f {
    return textureSample(ground_normal, smp, uv, n).rgb;
}

// The rock's relief from all three sides, as its colour is: what each side's normal map tilts, as
// directions in the world. Projected from above only, it smears down a steep face.
// `dx` and `dy` are how `pos` changes to the next pixel, so that it can be asked for on rock alone.
fn crags(pos: vec3f, dx: vec3f, dy: vec3f, w: vec3f, across: f32) -> vec3f {
    let x = textureSampleGrad(ground_normal, smp, pos.zy / across, 1, dx.zy / across, dy.zy / across).rgb * 2.0 - 1.0;
    let y = textureSampleGrad(ground_normal, smp, pos.xz / across, 1, dx.xz / across, dy.xz / across).rgb * 2.0 - 1.0;
    let z = textureSampleGrad(ground_normal, smp, pos.xy / across, 1, dx.xy / across, dy.xy / across).rgb * 2.0 - 1.0;
    return vec3f(0.0, -x.y, x.x) * w.x + vec3f(y.x, 0.0, -y.y) * w.y + vec3f(z.x, -z.y, 0.0) * w.z;
}

struct Targets {
    @location(0) color: vec4f,
    @location(1) id: u32,
}

// Moss, rock, sand and snow blended by height and slope, after Farpost's terrain.gdshader.
@fragment
fn fs_ground(in: Out) -> Targets {
    let base = normalize(in.normal);
    let pos = in.pos;
    var p = pos.xz;
    let under = under_water(pos);
    var ripples_of_light = 1.0;
    if under > 0.0 {
        let t = frame.sun.w;
        let sway = vec2f(noise(p * 1.6 + vec2f(t * 0.9, 0.0)), noise(p * 1.6 + vec2f(31.0, t * 0.8))) - 0.5;
        let a = noise(p * 2.1 + t * vec2f(0.55, 0.35));
        let b = noise(p * 2.3 - t * vec2f(0.4, 0.6));
        let lines = pow(1.0 - abs(a - b), 14.0);
        ripples_of_light += (lines - 0.1) * exp(-under * 1.1) * smoothstep(0.0, 0.2, under);
        p += sway * 0.22 * min(under, 1.0);
    }
    let fine = noise(p * 0.21);
    let broad = noise(p * 0.017);
    var moss = mix(layer(p / 6.0, 0), layer(p / 37.0, 0), 0.45);
    moss *= mix(vec3f(0.34, 0.52, 0.30), vec3f(0.52, 0.62, 0.34), smoothstep(0.25, 0.75, broad));
    // the picture from above is the one most stretched on a face, so it gives way first
    var w = pow(max(abs(base) - vec3f(0.0, 0.25, 0.0), vec3f(0.0)), vec3f(8.0));
    w /= w.x + w.y + w.z;
    let near_rock = layer(pos.zy / 11.0, 1) * w.x + layer(p / 11.0, 1) * w.y + layer(pos.xy / 11.0, 1) * w.z;
    let far_rock = layer(pos.zy / 47.0, 1) * w.x + layer(p / 47.0, 1) * w.y + layer(pos.xy / 47.0, 1) * w.z;
    let rock = mix(near_rock, far_rock, 0.45) * 0.72;
    let rocky = clamp(1.0 - smoothstep(0.76, 0.91, base.y) + smoothstep(0.66, 0.82, noise(p * 0.045)) * 0.85, 0.0, 1.0);
    let sandy = 1.0 - smoothstep(0.6, 1.8, pos.y + fine * 0.8 - 0.4);
    let snowy = smoothstep(46.0, 60.0, pos.y + broad * 16.0 - 8.0) * smoothstep(0.55, 0.8, base.y);
    // rock has ledges as broad as a house, grain a hand can feel, and the level beds it was laid
    // down in: the same picture drawn out sideways
    var broken = vec3f(0.0);
    let dx = dpdx(pos);
    let dy = dpdy(pos);
    if rocky > 0.0 {
        let bed = vec3f(0.3, 1.0, 0.3);
        broken = crags(pos, dx, dy, w, 11.0) + crags(pos, dx, dy, w, 2.3) * 0.6 + crags(pos, dx, dy, w, 37.0) * 1.3
            + crags(pos * bed, dx * bed, dy * bed, w, 4.5) * 1.2;
        broken -= base * dot(broken, base);
    }
    // moss catches on the ledges, and it is dim under them
    var stone = mix(rock, moss * 0.8, smoothstep(0.25, 0.8, broken.y) * 0.8);
    stone *= 1.0 - 0.45 * smoothstep(0.05, 0.9, -broken.y);
    var color = mix(moss, stone, rocky);
    color = mix(color, layer(p / 4.0, 2) * 0.8, sandy);
    color = mix(color, layer(p / 8.0, 3), snowy);

    // moss, sand and snow lie on what is level enough, and are tilted from above
    var tilt = mix(bump(p / 6.0, 0), bump(p / 11.0, 1), rocky);
    tilt = mix(tilt, bump(p / 4.0, 2), sandy);
    tilt = mix(tilt, bump(p / 8.0, 3), snowy) * 2.0 - 1.0;
    let tangent = normalize(vec3f(1.0, 0.0, 0.0) - base * base.x);
    let bitangent = normalize(vec3f(0.0, 0.0, -1.0) + base * base.z);
    let flat_way = tangent * tilt.x + bitangent * tilt.y;
    let craggy = rocky * (1.0 - sandy) * (1.0 - snowy);
    let normal = normalize(mix(flat_way, broken, craggy) + base * max(tilt.z, 0.2));

    let albedo = color * mix(0.55, 1.0, smoothstep(-0.1, 0.6, pos.y)) * ripples_of_light;  // wet at the waterline
    var out: Targets;
    out.color = vec4f(hazed(drowned(toned(lit(albedo, normal, pos, 0.0, vec3f(0.0), MATTE)), pos), pos), 1.0);
    out.id = in.thing.x;
    return out;
}

// ---- models and grass ----

@fragment
fn fs_mesh(in: Out, @builtin(front_facing) front: bool) -> Targets {
    let texel = textureSample(picture, smp, in.uv);
    let tilt = textureSample(relief, smp, in.uv).xyz * 2.0 - 1.0;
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
    let look = in.thing.y & 7u;
    var color: vec3f;
    if look == 3u {  // grass: darker at the root, lit as the ground it stands on
        let albedo = in.color * mix(0.45, 1.35, in.uv.y);
        color = toned(lit(albedo, vec3f(0.0, 1.0, 0.0), in.pos, 0.0, vec3f(0.0), MATTE));
    } else {
        var normal = normalize(in.normal);
        if !front && look != 4u {
            normal = -normal;
        }
        normal = bumped(normal, tilt, dp1, dp2, duv1, duv2);
        // cut-out pictures are leaves and fronds: let the light through them
        let through = select(0.0, 0.5, textureSampleLevel(picture, smp, in.uv, 8.0).a < 0.95);
        let base = texel.rgb * in.color;
        var rough = MATTE;
        var metal = 0.0;
        if surface.glow.w > 0.5 {
            rough = clamp(surface.shine.x * shine.g, 0.0, 1.0);
            metal = clamp(surface.shine.y * shine.b, 0.0, 1.0);
        }
        // a metal's colour is all in what it mirrors
        let f0 = mix(vec3f(0.04), base, metal);
        color = toned(lit(base * (1.0 - metal), normal, in.pos, through, f0, rough) + surface.glow.rgb * glow);
    }
    var out: Targets;
    out.color = vec4f(hazed(drowned(color, in.pos), in.pos), cover);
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
    let mirror = 0.04 + 0.96 * pow(1.0 - max(dot(view, normal), 0.0), 5.0);
    var bounce = reflect(-view, normal);
    bounce.y = abs(bounce.y);
    var color = mix(toned(lit(in.color, normal, in.pos, 0.0, vec3f(0.0), MATTE)), sky_at(bounce), mirror);
    var cover = mix(0.25, 1.0, mirror);
    if in.thing.y == 6u {  // a lamp behind it
        let glow = smoothstep(0.25, 1.0, frame.horizon.w);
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

// Value noise with its slope: x is the value, yz how fast it rises each way.
fn sloped(p: vec2f) -> vec3f {
    let i = floor(p);
    let f = fract(p);
    let u = f * f * (3.0 - 2.0 * f);
    let a = hash(i);
    let b = hash(i + vec2f(1.0, 0.0));
    let c = hash(i + vec2f(0.0, 1.0));
    let k = a - b - c + hash(i + vec2f(1.0, 1.0));
    let rise = 6.0 * f * (1.0 - f) * (vec2f(b - a, c - a) + k * u.yx);
    return vec3f(a + (b - a) * u.x + (c - a) * u.y + k * u.x * u.y, rise);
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

// The surface rises and falls with the long waves; `color.r` is how deep the water is here.
@vertex
fn vs_water(in: In) -> Out {
    var out = stood(in);
    // still at the very edge, so that it does not flicker in and out of the shore
    out.pos.y += swell(out.pos.xz).x * smoothstep(0.0, 0.35, in.color.r);
    out.clip = frame.view_proj * vec4f(out.pos, 1.0);
    return out;
}

// Only what the surface adds to what lies under it: the mirrored sky and banks, the light and dark
// of ripples, glints and foam. The colour comes already weighted by how much it covers.
@fragment
fn fs_water(in: Out) -> Targets {
    let t = frame.sun.w;
    let p = in.pos.xz;
    let depth = in.color.r;
    let to_eye = frame.eye.xyz - in.pos;
    let away = length(to_eye);
    let view = to_eye / away;
    // the long waves, and two sheets of chop drifting across each other, calmer far off, where
    // they would only glitter
    let calm = 1.0 / (1.0 + away * 0.035);
    let broad = sloped(p * 1.15 + t * vec2f(0.42, 0.25));
    let fine = sloped(p.yx * 3.2 - t * vec2f(0.7, -0.45));
    var slope = swell(p + vec2f(broad.x, fine.x) * 0.7).yz * smoothstep(0.0, 0.35, depth) * mix(0.3, 1.0, calm)
        + (broad.yz * 0.075 + fine.zy * 0.05) * calm;
    let ragged = broad.x - fine.x;  // -1 to 1, for edges that are not ruled
    var crest = (broad.x + fine.x - 1.0) * 0.12 * calm;  // light and dark of what moves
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
            let white = smoothstep(0.12 + strong * 0.2 + age * 0.25, 0.0, far + ragged * 0.15);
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
        let phase = out_by * 24.0 - t * 5.0 + ragged * 2.5;
        slope += off / max(far, 0.05) * cos(phase) * fade * 0.18;
        crest += sin(phase) * fade * 0.7;
        foam += (1.0 - smoothstep(0.0, 0.07, abs(out_by - 0.02))) * clamp(0.45 + ragged, 0.0, 1.0);
    }
    // foam lapping along the shore
    let lap = depth + ragged * 0.09 - 0.035 * sin(t * 1.4 + p.x * 0.7 + p.y * 0.9);
    foam += (1.0 - smoothstep(0.01, 0.11, lap)) * smoothstep(-0.05, 0.6, ragged + 0.3 * sin(depth * 60.0 - t * 2.6)) * 0.8;
    foam = clamp(foam, 0.0, 1.0);

    let normal = normalize(vec3f(-slope.x, 1.0, -slope.y));
    let sun = sunlit(in.pos, vec3f(0.0, 1.0, 0.0));
    var color: vec3f;
    var cover: f32;
    if frame.eye.y < frame.water.x {
        // from below: the sky comes through overhead, and further out it is a dim mirror
        cover = smoothstep(0.85, 0.55, abs(dot(view, normal)));
        color = murk() * 1.4 * cover;
    } else {
        var bounce = reflect(-view, normal);
        bounce.y = abs(bounce.y);
        // low in the mirror are the dark of banks and trees, over them the sky
        let banks = toned(vec3f(0.03, 0.055, 0.04) * (frame.sky_light.rgb * 1.4 + frame.sun_color.rgb * 0.3));
        let mirrored = mix(banks, sky_at(bounce), smoothstep(0.02, 0.2, bounce.y));
        let mirror = 0.09 + 0.91 * pow(1.0 - max(dot(view, normal), 0.0), 4.0);
        let glint = pow(max(dot(bounce, frame.sun.xyz), 0.0), 250.0) * sun;
        // the lit and shaded sides of each ripple, which show looking down, where it mirrors little
        let skylight = toned(frame.sky_light.rgb + frame.sun_color.rgb * 0.15 * sun);
        let shade = clamp(-crest, 0.0, 1.0) * 0.28;
        cover = mirror + (1.0 - mirror) * shade;
        color = mirrored * mirror + skylight * clamp(crest, 0.0, 1.0) * 0.27 + frame.sun_color.rgb * glint * 0.5;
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
    out.clip = frame.view_proj * vec4f(out.pos, 1.0);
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
    let far = frame.inverse * vec4f(in.ndc, 1.0, 1.0);
    let d = normalize(far.xyz / far.w - frame.eye.xyz);
    var color = sky_at(d);
    if frame.zenith.w > 0.5 {
        let night = frame.horizon.w;
        // the sun, or at night the moon, where the light comes from
        color += smoothstep(0.9995, 0.9998, dot(d, frame.real_sun.xyz)) * vec3f(4.0, 3.2, 2.2);
        // until the moon has taken over, the light comes from the sun's side and there is no moon there
        let moon = night * f32(dot(frame.sun.xyz, frame.real_sun.xyz) < 0.0);
        color = mix(color, vec3f(0.75, 0.8, 0.9), smoothstep(0.9996, 0.9998, dot(d, frame.sun.xyz)) * moon);
        let cell = floor(d * 220.0);
        // one in a few hundred cells of the sky holds a star, round about the cell's middle
        let off = d * 220.0 - cell - 0.5;
        let dot_of = 1.0 - smoothstep(0.2, 0.45, length(off - d * dot(off, d)));
        let star = step(0.9975, hash(vec2f(cell.x + cell.z * 449.0, cell.y))) * dot_of;
        color += vec3f(star * night * smoothstep(0.0, 0.25, d.y) * 1.4);
        // drifting cloud
        let p = d.xz / (max(d.y, 0.0) + 0.12) * 1.3 + vec2f(frame.sun.w * 0.012, 0.0);
        let thick = noise(p) * 0.6 + noise(p * 2.7) * 0.3 + noise(p * 7.1) * 0.1;
        let cloud = smoothstep(0.52, 0.8, thick) * smoothstep(0.0, 0.2, d.y);
        color = mix(color, frame.horizon.rgb + frame.sun_color.rgb * 0.16, cloud * 0.8);
    }
    let sunk = under_water(frame.eye.xyz);
    if sunk > 0.0 {
        // from under the water the sky is only a paleness overhead
        color = mix(murk(), color, 0.7 * exp(-sunk / max(d.y, 0.05) * 0.3));
    }
    var out: Targets;
    out.color = vec4f(color, 1.0);
    out.id = 0u;
    return out;
}
