//! The car's shape, made here in code: a boxy four-wheel drive with its doors, glass, wheels,
//! lamps and steering wheel as parts of their own. Nothing of it is read from a file.
//!
//! Lengths are in metres from the ground under the middle of the car: +Z is forward and +X is its
//! left side.

use std::f32::consts::{FRAC_PI_2, PI, TAU};

use rapier3d::glamx::{Mat4, Quat, Vec3};

use crate::world::{Mesh, Vertex};

/// How high the middle of the car's body rests above the ground.
pub(crate) const RIDE: f32 = 0.9;
pub(crate) const WHEEL: f32 = 0.42;
/// Half the track and half the wheelbase.
pub(crate) const TRACK: f32 = 0.86;
pub(crate) const BASE: f32 = 1.35;
/// Half the width of the body.
pub(crate) const HALF: f32 = 0.9;
/// Where the driver sits: on the left, the feet on the floor.
pub(crate) const SEAT: Vec3 = Vec3::new(0.42, 0.62, -0.05);
/// The middle of the steering wheel, and its radius.
pub(crate) const HELM: Vec3 = Vec3::new(0.42, 1.28, 0.45);
pub(crate) const HELM_RADIUS: f32 = 0.19;
/// How far the steering wheel leans back.
pub(crate) const HELM_LEAN: f32 = -0.42;
/// The front and back ends of each door, front left, front right, rear left, rear right.
pub(crate) const DOORS: [(f32, f32, f32); 4] = [(1.0, 0.8, -0.3), (-1.0, 0.8, -0.3), (1.0, -0.3, -1.2), (-1.0, -0.3, -1.2)];

const SILL: f32 = 0.55;
/// The floor inside.
pub(crate) const FLOOR: f32 = SILL + 0.02;
const BELT: f32 = 1.25;
const ROOF: f32 = 1.99;
const ARCH: f32 = 0.53;
/// How fine the panels are cut, so that a knock can dent them.
const CUT: f32 = 0.14;

const INSIDE: [f32; 3] = [0.05, 0.045, 0.04];
const BLACK: [f32; 3] = [0.012, 0.012, 0.013];
const TRIM: [f32; 3] = [0.028, 0.028, 0.03];
const RUBBER: [f32; 3] = [0.016, 0.016, 0.016];
const RIM: [f32; 3] = [0.36, 0.37, 0.38];
const GLASS: [f32; 3] = [0.10, 0.16, 0.19];
const SEATS: [f32; 3] = [0.11, 0.065, 0.035];

/// A mesh put together piece by piece.
#[derive(Default)]
pub(crate) struct Build {
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Build {
    pub(crate) fn mesh(self, material: Option<usize>) -> Mesh {
        Mesh::new(self.vertices, self.indices, material)
    }

    /// A grid of `n` by `m` cells through the points `at` gives for 0 to 1 each way.
    fn grid(&mut self, n: usize, m: usize, color: [f32; 3], at: impl Fn(f32, f32) -> Vec3) {
        let first = self.vertices.len() as u32;
        for j in 0..=m {
            for i in 0..=n {
                let (u, v) = (i as f32 / n as f32, j as f32 / m as f32);
                let (du, dv) = (0.5 / n as f32, 0.5 / m as f32);
                let across = at((u + du).min(1.0), v) - at((u - du).max(0.0), v);
                let up = at(u, (v + dv).min(1.0)) - at(u, (v - dv).max(0.0));
                let normal = across.cross(up).normalize_or(Vec3::Y);
                self.vertices.push(Vertex { pos: at(u, v).to_array(), normal: normal.to_array(), color, uv: [u, v] });
            }
        }
        let row = n as u32 + 1;
        for j in 0..m as u32 {
            for i in 0..n as u32 {
                let a = first + j * row + i;
                self.indices.extend([a, a + 1, a + row + 1, a, a + row + 1, a + row]);
            }
        }
    }

    /// A flat or twisted panel with these corners, in order round it.
    fn panel(&mut self, [a, b, c, d]: [Vec3; 4], color: [f32; 3]) {
        let long = |p: Vec3, q: Vec3| ((p.distance(q) / CUT).ceil() as usize).max(1);
        let (n, m) = (long(a, b).max(long(d, c)), long(a, d).max(long(b, c)));
        self.grid(n, m, color, |u, v| a.lerp(b, u).lerp(d.lerp(c, u), v));
    }

    /// A panel of the body's skin: painted, and dark on the side that faces into the car.
    fn skin(&mut self, corners: [Vec3; 4], paint: [f32; 3]) {
        let middle = (corners[0] + corners[2]) * 0.5;
        let normal = (corners[1] - corners[0]).cross(corners[3] - corners[0]).normalize_or(Vec3::Y);
        let out = normal * normal.dot(middle - Vec3::new(0.0, 1.1, middle.z * 0.6)).signum();
        self.lined(corners, paint, out);
    }

    /// The same, told which way is out of the car.
    fn lined(&mut self, corners: [Vec3; 4], paint: [f32; 3], out: Vec3) {
        self.panel(corners, paint);
        self.panel(corners.map(|p| p - out * 0.025), INSIDE);
    }

    /// The side of the body from `front` back to `back`, up to the belt, its lower edge following
    /// the wheel's arch.
    fn side(&mut self, side: f32, front: f32, back: f32, paint: [f32; 3]) {
        let n = (((front - back) / 0.07).ceil() as usize).max(1);
        for (x, color) in [(HALF, paint), (HALF - 0.035, INSIDE)] {
            self.grid(n, 6, color, |u, v| {
                let z = front + (back - front) * u;
                let out = (z.abs() - BASE).abs();
                let low = if out < ARCH { (WHEEL + (ARCH * ARCH - out * out).sqrt()).max(SILL) } else { SILL };
                Vec3::new(side * x, low + (hood(z) - low) * v, z)
            });
        }
    }

    pub(crate) fn boxed(&mut self, at: Mat4, half: Vec3, color: [f32; 3]) {
        let first = self.vertices.len() as u32;
        let cube = Mesh::cuboid(half, color);
        self.vertices.extend(cube.vertices.into_iter().map(|mut v| {
            v.pos = at.transform_point3(Vec3::from_array(v.pos)).to_array();
            v.normal = at.transform_vector3(Vec3::from_array(v.normal)).normalize_or_zero().to_array();
            v
        }));
        self.indices.extend(cube.indices.into_iter().map(|i| first + i));
    }

    fn cube(&mut self, at: [f32; 3], half: [f32; 3], color: [f32; 3]) {
        self.boxed(Mat4::from_translation(at.into()), half.into(), color);
    }

    /// A ring round the line through `at` along `axis`, from radius `inner` to `outer`, `from` and
    /// `to` as far along it: a flat one, a tube's side or a cone.
    fn ring(&mut self, at: Vec3, axis: Quat, [inner, outer]: [f32; 2], [from, to]: [f32; 2], color: impl Fn(usize) -> [f32; 3]) {
        const SIDES: usize = 24;
        for s in 0..SIDES {
            let turn = |u: f32| (s as f32 + u) / SIDES as f32 * TAU;
            self.grid(1, 1, color(s), |u, v| {
                let (sin, cos) = turn(u).sin_cos();
                let (r, along) = (inner + (outer - inner) * v, from + (to - from) * v);
                at + axis * Vec3::new(along, cos * r, sin * r)
            });
        }
    }
}

/// How high the bonnet and the belt are at `z`.
fn hood(z: f32) -> f32 {
    if z > 0.86 { BELT - 0.03 - (z - 0.86) * 0.075 } else { BELT }
}

/// The body without its doors: what is painted, what is trim and what is inside.
pub(crate) fn body(paint: [f32; 3]) -> [Build; 3] {
    let (mut skin, mut trim, mut inside) = (Build::default(), Build::default(), Build::default());
    let v = Vec3::new;
    for s in [1.0, -1.0] {
        let x = s * HALF;
        skin.side(s, 2.1, 0.8, paint);
        skin.side(s, -1.2, -2.1, paint);
        // the sill under the front door
        skin.cube([s * 0.87, SILL - 0.04, 0.25], [0.04, 0.05, 0.57], paint);
        // the pillars and the rail over the windows
        for (low, high) in [((0.86, BELT - 0.02), (0.6, ROOF)), ((-0.3, BELT), (-0.3, ROOF)), ((-1.22, BELT), (-1.22, ROOF)), ((-2.04, BELT), (-2.04, ROOF))] {
            skin.skin([v(x, low.1, low.0 + 0.05), v(x, low.1, low.0 - 0.05), v(x, high.1, high.0 - 0.05), v(x, high.1, high.0 + 0.05)], paint);
        }
        skin.skin([v(x, ROOF - 0.07, 0.62), v(x, ROOF - 0.07, -2.09), v(x, ROOF, -2.09), v(x, ROOF, 0.6)], paint);
        // below the rear window
        skin.skin([v(x, BELT, -1.22), v(x, BELT, -2.1), v(x, BELT + 0.07, -2.1), v(x, BELT + 0.07, -1.22)], paint);
        // the tail beside its window
        skin.skin([v(x, BELT, -2.1), v(s * 0.76, BELT, -2.1), v(s * 0.76, ROOF, -2.09), v(x, ROOF, -2.09)], paint);
        // and below it, beside the door at the back
        let [left, right] = if s > 0.0 { [x, s * 0.76] } else { [s * 0.76, x] };
        skin.lined([v(left, 0.68, -2.1), v(right, 0.68, -2.1), v(right, BELT + 0.07, -2.1), v(left, BELT + 0.07, -2.1)], paint, Vec3::NEG_Z);
        // the flares over the wheels
        for hub in [BASE, -BASE] {
            const STEPS: usize = 9;
            for k in 0..STEPS {
                let at = |k: usize, r: f32, x: f32| {
                    let (sin, cos) = (PI * (k as f32 / STEPS as f32) * 0.92 + PI * 0.04).sin_cos();
                    v(s * x, (WHEEL + sin * r).max(SILL - 0.03), hub + cos * r)
                };
                trim.panel([at(k, ARCH - 0.02, 1.02), at(k + 1, ARCH - 0.02, 1.02), at(k + 1, ARCH + 0.07, 1.02), at(k, ARCH + 0.07, 1.02)], TRIM);
                trim.panel([at(k, ARCH + 0.07, 1.02), at(k + 1, ARCH + 0.07, 1.02), at(k + 1, ARCH + 0.07, 0.9), at(k, ARCH + 0.07, 0.9)], TRIM);
            }
        }
        // a mirror on the front pillar, and a step under the doors
        trim.cube([s * 0.98, 1.34, 0.78], [0.08, 0.02, 0.02], TRIM);
        trim.cube([s * 1.07, 1.38, 0.76], [0.035, 0.11, 0.07], TRIM);
        trim.cube([s * 0.97, 0.47, 0.0], [0.08, 0.03, 0.72], TRIM);
        // the rails of the roof rack
        trim.cube([s * 0.72, ROOF + 0.09, -0.75], [0.022, 0.022, 1.2], BLACK);
        for z in [0.3, -0.75, -1.8] {
            trim.cube([s * 0.72, ROOF + 0.045, z], [0.02, 0.045, 0.02], BLACK);
        }
    }
    for z in [0.35, -0.2, -0.75, -1.3, -1.85] {
        trim.cube([0.0, ROOF + 0.1, z], [0.74, 0.015, 0.025], BLACK);
    }
    // bonnet, roof, nose and tail
    skin.skin([v(HALF, hood(0.86), 0.86), v(-HALF, hood(0.86), 0.86), v(-HALF, hood(2.1), 2.1), v(HALF, hood(2.1), 2.1)], paint);
    skin.skin([v(HALF, ROOF, 0.6), v(-HALF, ROOF, 0.6), v(-HALF, ROOF, -2.09), v(HALF, ROOF, -2.09)], paint);
    skin.skin([v(HALF, 0.68, 2.1), v(-HALF, 0.68, 2.1), v(-HALF, hood(2.1), 2.1), v(HALF, hood(2.1), 2.1)], paint);
    skin.skin([v(0.76, ROOF - 0.12, -2.095), v(-0.76, ROOF - 0.12, -2.095), v(-0.76, ROOF, -2.09), v(0.76, ROOF, -2.09)], paint);
    // the frame of the windscreen, and the scuttle under it
    skin.skin([v(HALF, ROOF - 0.08, 0.63), v(-HALF, ROOF - 0.08, 0.63), v(-HALF, ROOF, 0.6), v(HALF, ROOF, 0.6)], paint);
    skin.skin([v(HALF, BELT - 0.03, 0.87), v(-HALF, BELT - 0.03, 0.87), v(-HALF, BELT + 0.03, 0.845), v(HALF, BELT + 0.03, 0.845)], paint);
    // grille and bumpers
    trim.cube([0.0, 0.93, 2.1], [0.45, 0.14, 0.02], BLACK);
    for y in [0.85, 0.93, 1.01] {
        trim.cube([0.0, y, 2.125], [0.44, 0.012, 0.01], RIM);
    }
    trim.cube([0.0, 0.64, 2.16], [0.96, 0.1, 0.1], TRIM);
    trim.cube([0.0, 0.64, -2.15], [0.96, 0.1, 0.08], TRIM);
    // inside: floor, bulkhead, dashboard and seats
    inside.panel([v(0.86, SILL + 0.02, 0.86), v(-0.86, SILL + 0.02, 0.86), v(-0.86, SILL + 0.02, -2.08), v(0.86, SILL + 0.02, -2.08)], INSIDE);
    inside.panel([v(0.87, SILL + 0.02, 0.87), v(-0.87, SILL + 0.02, 0.87), v(-0.87, BELT - 0.03, 0.87), v(0.87, BELT - 0.03, 0.87)], INSIDE);
    inside.cube([0.0, 1.11, 0.74], [0.86, 0.09, 0.12], TRIM);
    inside.boxed(Mat4::from_rotation_translation(Quat::from_rotation_x(HELM_LEAN + FRAC_PI_2), HELM + v(0.0, -0.06, 0.12)), v(0.025, 0.14, 0.025), BLACK);
    for x in [0.42, -0.42] {
        inside.cube([x, 0.8, -0.14], [0.25, 0.09, 0.24], SEATS);
        inside.boxed(Mat4::from_rotation_translation(Quat::from_rotation_x(-0.12), v(x, 1.2, -0.44)), v(0.24, 0.34, 0.07), SEATS);
    }
    inside.cube([0.0, 0.8, -0.98], [0.8, 0.09, 0.2], SEATS);
    inside.cube([0.0, 1.18, -1.22], [0.8, 0.31, 0.06], SEATS);
    [skin, trim, inside]
}

/// The windows that do not open: the windscreen and the rear sides.
pub(crate) fn glass() -> Build {
    let mut glass = Build::default();
    let v = Vec3::new;
    glass.panel([v(0.85, BELT, 0.85), v(-0.85, BELT, 0.85), v(-0.85, ROOF - 0.06, 0.615), v(0.85, ROOF - 0.06, 0.615)], GLASS);
    for s in [1.0, -1.0] {
        let x = s * (HALF - 0.012);
        glass.panel([v(x, BELT + 0.07, -1.27), v(x, BELT + 0.07, -1.99), v(x, ROOF - 0.07, -1.99), v(x, ROOF - 0.07, -1.27)], GLASS);
    }
    glass
}

/// One of the `DOORS`, its paint and its glass, measured from its hinge at its front edge.
pub(crate) fn door(door: usize, paint: [f32; 3]) -> (Build, Build) {
    let (side, front, back) = DOORS[door];
    let hinge = hinge(door);
    let v = |y: f32, z: f32| Vec3::new(side * HALF, y, z) - hinge;
    let (mut skin, mut glass) = (Build::default(), Build::default());
    let rear = door >= 2;
    skin.side(side, front - 0.008, back + 0.008, paint);
    // moved to the hinge with the rest
    for p in &mut skin.vertices {
        p.pos = (Vec3::from_array(p.pos) - hinge).to_array();
    }
    // the frame round the window: the front one leans back with the windscreen
    let top = ROOF - 0.075;
    let lean = if rear { [front - 0.04, front - 0.04] } else { [front - 0.03, 0.57] };
    let posts = [(lean[0], lean[1], -0.05), (back + 0.04, back + 0.04, 0.05)];
    let out = Vec3::X * side;
    for (low, high, wide) in posts {
        skin.lined([v(BELT, low), v(BELT, low + wide), v(top, high + wide), v(top, high)], paint, out);
    }
    skin.lined([v(top - 0.045, lean[1]), v(top - 0.045, back + 0.04), v(top, back + 0.04), v(top, lean[1])], paint, out);
    skin.cube((Vec3::new(side * (HALF + 0.012), 1.1, back + 0.14) - hinge).to_array(), [0.012, 0.02, 0.07], BLACK);
    let pane = |y: f32, z: f32| v(y, z) - Vec3::X * side * 0.012;
    glass.panel([pane(BELT, lean[0] - 0.05), pane(BELT, back + 0.09), pane(top - 0.045, back + 0.09), pane(top - 0.045, lean[1] - 0.05)], GLASS);
    (skin, glass)
}

/// The line a door turns about: the one at the back, the fifth, on its right.
pub(crate) fn hinge(door: usize) -> Vec3 {
    DOORS.get(door).map_or(Vec3::new(-0.755, 0.0, -2.1), |&(side, front, _)| Vec3::new(side * HALF, 0.0, front))
}

/// The door at the back: its paint, the spare wheel it carries and its glass, from its hinge.
pub(crate) fn tailgate(paint: [f32; 3]) -> [Build; 3] {
    let hinge = hinge(4);
    let v = |x: f32, y: f32, z: f32| Vec3::new(x, y, z) - hinge;
    let (mut skin, mut spare, mut glass) = (Build::default(), Build::default(), Build::default());
    let pane = |low: f32, high: f32, z: f32| [v(0.755, low, z), v(-0.755, low, z), v(-0.755, high, z), v(0.755, high, z)];
    skin.lined(pane(0.69, BELT + 0.07, -2.1), paint, Vec3::NEG_Z);
    skin.lined(pane(ROOF - 0.17, ROOF - 0.12, -2.1), paint, Vec3::NEG_Z);
    skin.cube(v(0.62, 1.16, -2.118).to_array(), [0.07, 0.022, 0.012], BLACK);
    glass.panel(pane(BELT + 0.07, ROOF - 0.17, -2.097), GLASS);
    wheel(&mut spare, v(-0.15, 1.02, -2.27), Quat::from_rotation_y(FRAC_PI_2), 0.38, 0.11);
    [skin, spare, glass]
}

/// A wheel `radius` in size and twice `half` wide at `at`, its axle along `axis`'s X.
fn wheel(build: &mut Build, at: Vec3, axis: Quat, radius: f32, half: f32) {
    let tread = |s: usize| if s % 2 == 0 { RUBBER } else { [0.03, 0.03, 0.03] };
    let edge = radius - 0.05;
    build.ring(at, axis, [radius, radius], [-half + 0.04, half - 0.04], tread);
    for side in [1.0, -1.0] {
        let out = half * side;
        build.ring(at, axis, [radius, edge], [out - 0.04 * side, out], tread);
        build.ring(at, axis, [edge, radius * 0.62], [out, out], |_| RUBBER);
        build.ring(at, axis, [radius * 0.62, radius * 0.56], [out, out * 0.75], |_| RIM);
        build.ring(at, axis, [radius * 0.56, 0.0], [out * 0.75, out * 0.6], |_| TRIM);
        build.ring(at, axis, [0.09, 0.0], [out * 0.9, out], |_| RIM);
        // spokes, so that it is seen to turn
        for k in 0..5 {
            let turn = Quat::from_rotation_x(k as f32 / 5.0 * TAU);
            let spoke = Mat4::from_rotation_translation(axis * turn, at + axis * turn * Vec3::new(out * 0.82, radius * 0.3, 0.0));
            build.boxed(spoke, Vec3::new(0.012, radius * 0.27, 0.028), RIM);
        }
    }
}

/// A road wheel, about its own middle.
pub(crate) fn road_wheel() -> Build {
    let mut build = Build::default();
    wheel(&mut build, Vec3::ZERO, Quat::IDENTITY, WHEEL, 0.15);
    build
}

/// The steering wheel, about its own middle, in the upright plane it turns in.
pub(crate) fn helm() -> Build {
    let mut build = Build::default();
    let axis = Quat::from_rotation_y(FRAC_PI_2);
    for (r, along) in [([HELM_RADIUS - 0.025, HELM_RADIUS + 0.02], [-0.02, -0.02]), ([HELM_RADIUS - 0.025, HELM_RADIUS + 0.02], [0.02, 0.02])] {
        build.ring(Vec3::ZERO, axis, r, along, |_| BLACK);
    }
    for r in [HELM_RADIUS - 0.025, HELM_RADIUS + 0.02] {
        build.ring(Vec3::ZERO, axis, [r, r], [-0.02, 0.02], |_| BLACK);
    }
    build.cube([0.0, 0.0, 0.0], [HELM_RADIUS - 0.02, 0.018, 0.012], TRIM);
    build.cube([0.0, -HELM_RADIUS * 0.5, 0.0], [0.018, HELM_RADIUS * 0.5, 0.012], TRIM);
    build
}

/// The two headlamps' lenses and the two tail lamps', each pair as one mesh.
pub(crate) fn lamps(front: bool, color: [f32; 3]) -> Build {
    let mut build = Build::default();
    for side in [1.0, -1.0] {
        if front {
            let at = Vec3::new(side * 0.66, 0.96, 2.115);
            let axis = Quat::from_rotation_y(-FRAC_PI_2);
            build.ring(at, axis, [0.12, 0.085], [0.0, 0.015], |_| RIM);
            build.ring(at, axis, [0.085, 0.0], [0.015, 0.03], |_| color);
        } else {
            build.cube([side * 0.8, 1.05, -2.11], [0.06, 0.13, 0.015], color);
        }
    }
    build
}
