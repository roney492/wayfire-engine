// Hairs over a character's hair (strands.rs): ribbons that turn to the eye, a few hairs side by side on each.

struct StrandOut {
    @builtin(position) clip: vec4f,
    @location(0) pos: vec3f,
    @location(1) across: vec2f,                  // -1 to 1 from side to side, and 0 at the root to 1 at the end
    @location(2) @interpolate(flat) own: vec2f,  // how many hairs there are, and which ribbon it is
    @location(3) way: vec3f,
    @location(4) light: vec3f,                   // what they give back of the light round them
    @location(5) color: vec3f,
    @location(6) sun: vec3f,                     // the sun's light that they glint by, and the sky's
    @location(7) sky: vec3f,
}

// Metres from the eye where they begin to be fewer and wider, and where the last of them go (`strands::FAR`).
const FEWER = 3.0;
const GONE = 14.0;

@vertex
fn vs_strand(in: In, pull: Pull) -> StrandOut {
    var on = in;
    on.pos += in.piece;
    let which = fract(abs(in.uv.x));
    var its = pull;
    var flutter = vec3f(0.0);
    if (in.thing.y & HAIR) != 0u && pull.hair > 0.0 && pull.hair < 2.0 {
        // each lock goes its own way towards its end, and shivers in the air that goes past
        let end = in.uv.y * in.uv.y * pull.hair;
        its.hair = min(pull.hair * (1.0 + 0.8 * which * in.uv.y * in.uv.y), 1.6);
        let shake = vec3f(sin(frame.sun.w * 13.0 + which * 39.0), sin(frame.sun.w * 9.0 + which * 71.0), sin(frame.sun.w * 11.0 + which * 57.0));
        flutter = shake * 0.0012 * bones[pull.first - 1u][3].w * end;
    }
    let here = bent(in, its);
    let model = mat4x4f(in.m0, in.m1, in.m2, in.m3);
    let pos = (model * vec4f(here.pos + flutter, 1.0)).xyz;
    let piece = (model * vec4f(bent(on, its).pos - here.pos, 0.0)).xyz;
    let half = length(piece);
    let way = piece / max(half, 0.000001);
    let normal = normalize((model * vec4f(here.normal, 0.0)).xyz);
    let away = frame.eye.xyz - pos;
    let far = length(away);
    let view = away / far;

    var out: StrandOut;
    out.own = vec2f(floor(abs(in.uv.x)), which);
    let off = smoothstep(FEWER, GONE, far);
    let wide = half * (1.0 + 1.5 * off) * clamp((1.1 - 1.1 * off - out.own.y) * 10.0, 0.0, 1.0);
    let side = cross(way, view);
    out.pos = pos + side / max(length(side), 0.2) * wide * sign(in.uv.x);
    out.clip = on_screen(out.pos);
    out.across = vec2f(sign(in.uv.x), in.uv.y);
    out.way = way;

    // (its light is painted on it already, as on skin)
    var own = in.color * in.tint.rgb;
    own = mix(vec3f(dot(own, vec3f(0.3, 0.6, 0.1))), own, 0.8) * 0.85;
    if (in.thing.y & WORN) != 0u {
        let worn = bones[pull.first - select(1u, TOLD + 1u, (in.thing.y & HAIR) != 0u)];
        let height = (in.pos.y - worn[1].x) / worn[1].y;
        let wet = max(worn[0].y, select(0.0, 1.0, worn[0].x > 0.0 && height < worn[0].x));
        own = mix(own * (1.0 - 0.45 * wet), SNOW, 0.6 * clamp(worn[0].z, 0.0, 1.0) * max(normal.y, 0.0));
    }
    // light goes some way round a head of hair
    let soft = normalize(normal + frame.sun.xyz * 0.3);
    out.light = lit_with(bounced(pos + normal * 0.02, soft, view), own, soft, pos, 0.0, 0.0, vec3f(0.0), MATTE);
    out.color = own;
    out.sun = frame.sun_color.rgb * sunlit(pos, normal) * clamp(dot(normal, frame.sun.xyz) * 1.5 + 0.35, 0.0, 1.0);
    // as much of the sky as there is light here
    let share = dot(out.light, vec3f(1.0)) / max(dot(own, vec3f(1.0)), 0.001);
    out.sky = frame.sky_light.rgb * min(share / max(dot(frame.sky_light.rgb, vec3f(1.0)), 0.001), 1.0) * (0.5 + 0.5 * normal.y);
    return out;
}

// How much a hair that goes `way` glints with a light from `to`: a bright line in the light's own colour, and
// beside it a broad one in the hair's (after Kajiya and Kay, and Marschner). `one` is which hair.
fn gloss(way: vec3f, view: vec3f, to: vec3f, one: f32) -> vec2f {
    let h = dot(way, normalize(view + to));
    let first = h - 0.06 + 0.1 * (one - 0.5);
    let second = h + 0.1 + 0.1 * (one - 0.5);
    return vec2f(pow(max(1.0 - first * first, 0.0), 110.0), pow(max(1.0 - second * second, 0.0), 14.0));
}

@fragment
fn fs_strand(in: StrandOut) -> Targets {
    let y = in.across.y;
    let several = step(1.5, in.own.x);
    let place = (in.across.x * 0.5 + 0.5) * in.own.x + 0.4 * several * sin(y * 7.0 + in.own.y * 40.0);
    let n = floor(place);
    let one = hash(vec2f(n + 3.0, floor(in.own.y * 4096.0)));
    let pixel = fwidth(place);
    // each comes to a point, some sooner than others
    let end = 0.7 + 0.3 * one;
    let thick = 0.44 * (1.0 - 0.75 * smoothstep(0.3, 1.0, y / end)) * (0.4 + 0.6 * smoothstep(0.0, 0.15, y));
    let apart = clamp((thick - abs(place - n - 0.5)) / max(pixel, 0.0001) + 0.5, 0.0, 1.0);
    // too far off to be told apart, they are so much of a pixel
    let cover = mix(apart, 1.6 * thick, smoothstep(0.5, 1.3, pixel)) * clamp((end - y) * 14.0, 0.0, 1.0);
    if cover < 0.02 {
        discard;
    }
    let way = normalize(in.way);
    let view = normalize(frame.eye.xyz - in.pos);
    let sun = gloss(way, view, frame.sun.xyz, one);
    let sky = gloss(way, view, vec3f(0.0, 1.0, 0.0), one);
    var light = in.light * (0.7 + 0.6 * one);
    light += in.sun * (0.045 * sun.x + in.color * 0.45 * sun.y) + in.sky * (0.035 * sky.x + in.color * 0.3 * sky.y);
    var out: Targets;
    out.color = vec4f(hazed(drowned(toned(light), in.pos), in.pos), 1.0) * cover;
    out.id = 0u;
    return out;
}
