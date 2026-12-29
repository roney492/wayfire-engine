// ---- what the wind does to what grows (wind.rs says how hard it blows and which way) ----
// All of it is worked out for each corner from the time and the place alone: nothing is kept, and a shadow or a
// mirrored picture that asks the same gets the same.

const SWAYS = 2048u;  // on thing.y: a plant that gives to the wind. Then x of `wave` is how far it is bent over a metre
                      // of its height in radians, y how far its boughs swing and z how far its leaves flutter

// How much lighter grass is for lying over in a gust: what makes the gusts seen as they cross a field.
var<private> sheen: f32 = 0.0;

// How hard it blows there now, 0 to 1.6: in gusts longer across the wind than along it, which it carries on.
fn gust(at: vec2f) -> f32 {
    let along = dot(at, frame.wind.xy) / 13.0 - frame.wind.w;
    let across = dot(at, vec2f(-frame.wind.y, frame.wind.x)) / 37.0;
    // (long crooked fronts, strong in one stretch and weak in the next. Every corner of all that grows asks this:
    // three sines are a fraction of what `noise` costs)
    let front = sin(along * 3.1 + 1.6 * sin(across * 2.6 + along * 0.9));
    let n = 0.5 + front * (0.35 + 0.15 * sin(along * 1.1 - across * 1.7));
    return frame.wind.z * (0.3 + 1.3 * smoothstep(0.4, 1.0, n));
}

// How much lighter turf is where a gust goes over it, at a corner of the ground: what is seen of it from the air, and
// between and past the tufts.
fn sweep(p: vec2f) -> f32 {
    let far = 1.0 - distance(p, frame.eye.xz) / 380.0;
    if frame.wind.z <= 0.0 || far <= 0.0 {
        return 1.0;
    }
    return 1.0 + 0.35 * (gust(p) - 0.7 * frame.wind.z) * min(far * 2.0, 1.0);
}

// Ground of that colour with this on so much of it as is green: none on bare earth.
fn swept(color: vec3f, by: f32, share: f32) -> vec3f {
    return color * mix(1.0, by, share * saturate(2.5 - 2.0 * color.r / max(color.g, 0.001)));
}

// How far a stem so tall is carried along the wind and down, bent evenly until its end leans by `lean`: an arc as
// long as it was (sines for so small an angle are not worth their cost).
fn arc(tall: f32, lean: f32) -> vec2f {
    let square = lean * lean;
    return tall * vec2f(lean * (0.5 - square / 24.0), -square / 6.0);
}

// A blade's corner `up` of the way from its root to its tip, in a tuft that stands at `root`. `own` is the middle of
// the blade in its tuft.
fn blade_blown(p: vec3f, root: vec3f, up: f32, own: vec3f) -> vec3f {
    if frame.wind.z <= 0.0 {
        return p;
    }
    let blow = gust(root.xz);
    sheen = blow - 0.7 * frame.wind.z;
    // each tuft in its own time, and each blade of it a little off that
    let t = frame.sun.w;
    let mine = dot(root.xz, vec2f(5.3, 7.1));
    let shiver = sin(t * 5.7 + mine + dot(own.xz, vec2f(23.0, 17.0)));
    let lean = blow * up * 0.62 * (0.75 + 0.3 * sin(t * 1.9 + mine * 0.37) + 0.2 * shiver);
    let off = arc(max(p.y - root.y, 0.0), lean);
    let way = frame.wind.xy + vec2f(-frame.wind.y, frame.wind.x) * 0.25 * shiver;
    return p + vec3f(way.x * off.x, off.y, way.y * off.x);
}

// A corner of a tree or a bush that stands at `root`: `pos` and `own` are its place in the mesh and the middle of the
// leaf it is of. The stem bends from the ground up, boughs swing the more the further out they reach, wood and leaves
// alike, and leaves flutter.
fn plant_blown(p: vec3f, root: vec3f, pos: vec3f, own: vec3f, gives: vec3f) -> vec3f {
    if frame.wind.z <= 0.0 {
        return p;
    }
    let t = frame.sun.w;
    let blow = gust(root.xz);
    let mine = dot(root.xz, vec2f(0.37, 0.53));
    let off = p - root;
    let high = max(off.y, 0.0);
    let lean = high * gives.x * blow * (0.6 + 0.4 * sin(t * 1.6 + mine));
    let bow = arc(high, lean);
    // what stands out from the stem tips over with it
    let along = dot(off.xz, frame.wind.xy);
    var on = bow.x - along * lean * lean * 0.5;
    var up = bow.y - along * lean;
    // (one that lies on the ground has no boughs to swing)
    let out = min(length(off.xz), 4.0) * min(high * 0.4, 1.0);
    let swing = out * gives.y * blow * sin(t * 2.4 + mine + dot(off, vec3f(0.9, 0.7, 0.8)));
    on += swing * 0.6;
    up += swing;
    var moved = vec3f(frame.wind.x * on, up, frame.wind.y * on);
    if gives.z > 0.0 {
        let flutter = gives.z * blow * min(high * 2.0, 1.0) * sin(t * 7.3 + mine + dot(own, vec3f(9.0, 7.0, 8.0)) + dot(pos, vec3f(2.3, 1.9, 2.1)));
        moved += vec3f(-frame.wind.y, 0.7, frame.wind.x) * flutter;
    }
    return p + moved;
}

// Whatever of these it is, where it stands without wind being `p`; `up` is as a blade has it.
fn blown(in: In, p: vec3f, pos: vec3f, up: f32) -> vec3f {
    if (in.thing.y & 15u) == 3u {
        return blade_blown(p, in.m3.xyz, up, in.piece);
    }
    if (in.thing.y & SWAYS) != 0u {
        return plant_blown(p, in.m3.xyz, pos, in.piece, in.wave.xyz);
    }
    return p;
}
