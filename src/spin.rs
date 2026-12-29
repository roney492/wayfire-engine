//! What turns too fast to be seen turning: a rotor, a fan, a propeller. `add_spin` measures the meshes of
//! what turns and makes of them a disc, as much of it seen through as the blades would be passing by; `spin`
//! turns them each step, fades them into the disc as they come up to speed, and back as they run down. Faded
//! so, both cast a shadow as faint as they are seen.

use std::f32::consts::TAU;

use image::{Rgba, RgbaImage};
use rapier3d::glamx::{Mat4, Vec2, Vec3};

use crate::{DT, Mesh, Vertex, World};

/// Radians a second at which what turns begins to blur, and at which only the disc is left.
const BLURS: (f32, f32) = (7.0, 27.0);
/// How finely the blades are measured: so many rings out from the axis, each of so many parts round.
const RINGS: usize = 128;
const ROUND: usize = 360;
/// How solid a disc is for the share of its ring the blades fill, which to the eye is far more than that
/// share, and the most it may be.
const GAIN: f32 = 7.0;
const MOST: f32 = 0.3;
/// Parts of a turn that each blade trails its streak over, and how much of the disc is in the streaks.
const TRAIL: usize = ROUND / 5;
const STREAKS: f32 = 0.45;
/// Texels across its picture.
const PICTURE: u32 = 256;

pub(crate) struct Spin {
    disc: String,
    parts: Vec<String>,
    axis: Vec3,
    /// How far round the disc is: with the blades at first, and drifting once it is all there is.
    round: f32,
}

/// One ring of what the blades sweep.
#[derive(Clone, Copy)]
struct Ring {
    filled: [bool; ROUND],
    color: Vec3,
    height: f32,
    weight: f32,
}

/// The rings out to `radius` that `meshes` fill as seen along `axis`, `u` and `v` being square to it.
fn measure(meshes: &[&Mesh], axis: Vec3, u: Vec3, v: Vec3, radius: f32) -> Vec<Ring> {
    let mut rings = vec![Ring { filled: [false; ROUND], color: Vec3::ZERO, height: 0.0, weight: 0.0 }; RINGS];
    for mesh in meshes {
        for triangle in mesh.indices.chunks_exact(3) {
            let corners: [&Vertex; 3] = std::array::from_fn(|i| &mesh.vertices[triangle[i] as usize]);
            let flat = corners.map(|c| Vec2::new(Vec3::from(c.pos).dot(u), Vec3::from(c.pos).dot(v)));
            let area = (flat[1] - flat[0]).perp_dot(flat[2] - flat[0]);
            if area.abs() < 1.0e-9 {
                continue;
            }
            let inside = |p: Vec2| (0..3).all(|i| (flat[(i + 1) % 3] - flat[i]).perp_dot(p - flat[i]) * area >= 0.0);
            let near = if inside(Vec2::ZERO) {
                0.0
            } else {
                (0..3).map(|i| {
                    let (a, along) = (flat[i], flat[(i + 1) % 3] - flat[i]);
                    (a + along * (-a.dot(along) / along.length_squared().max(1.0e-12)).clamp(0.0, 1.0)).length()
                }).fold(f32::MAX, f32::min)
            };
            let far = flat.iter().map(|p| p.length()).fold(0.0, f32::max);
            let color = corners.iter().map(|c| Vec3::from(c.color)).sum::<Vec3>() / 3.0;
            let height = corners.iter().map(|c| Vec3::from(c.pos).dot(axis)).sum::<f32>() / 3.0;
            let ring_at = |r: f32| ((r / radius * RINGS as f32) as usize).min(RINGS - 1);
            for (k, ring) in rings.iter_mut().enumerate().take(ring_at(far) + 1).skip(ring_at(near)) {
                let r = (k as f32 + 0.5) / RINGS as f32 * radius;
                // where the ring crosses the triangle's edges, and which of the arcs between are in it
                let mut cuts = Vec::new();
                for i in 0..3 {
                    let (a, along) = (flat[i], flat[(i + 1) % 3] - flat[i]);
                    let (qa, qb, qc) = (along.length_squared(), a.dot(along), a.length_squared() - r * r);
                    let under = qb * qb - qa * qc;
                    if under > 0.0 && qa > 1.0e-12 {
                        for t in [(-qb - under.sqrt()) / qa, (-qb + under.sqrt()) / qa] {
                            if (0.0..1.0).contains(&t) {
                                cuts.push((a + along * t).to_angle().rem_euclid(TAU));
                            }
                        }
                    }
                }
                cuts.sort_by(f32::total_cmp);
                if cuts.is_empty() {
                    cuts.push(0.0);
                }
                for (i, &from) in cuts.iter().enumerate() {
                    let to = cuts.get(i + 1).copied().unwrap_or(cuts[0] + TAU);
                    if !inside(Vec2::from_angle((from + to) * 0.5) * r) {
                        continue;
                    }
                    let (first, last) = ((from / TAU * ROUND as f32).round() as usize, (to / TAU * ROUND as f32).round() as usize);
                    (first..last).for_each(|j| ring.filled[j % ROUND] = true);
                    let arc = to - from;
                    (ring.color, ring.height, ring.weight) = (ring.color + color * arc, ring.height + height * arc, ring.weight + arc);
                }
            }
        }
    }
    // (a ring with nothing in it takes its colour and height from the one inside it, or the first with any)
    let first = rings.iter().find(|r| r.weight > 0.0).map(|r| (r.color / r.weight, r.height / r.weight)).unwrap_or_default();
    let mut last = first;
    for ring in &mut rings {
        if ring.weight > 0.0 {
            last = (ring.color / ring.weight, ring.height / ring.weight);
        }
        (ring.color, ring.height) = last;
    }
    rings
}

/// How solid each part round a ring is: the more the blades fill it, and more where one has just gone by.
fn solidity(ring: &Ring, k: usize) -> [f32; ROUND] {
    let full = ring.filled.iter().filter(|f| **f).count() as f32 / ROUND as f32;
    if full == 0.0 {
        return [0.0; ROUND];
    }
    // (rings a shade apart, which reads as speed)
    let grain = 1.0 + 0.14 * ((k as f32 * 2.39).sin() * (k as f32 * 0.71).sin());
    let whole = (1.0 - (1.0 - full).powf(GAIN)).min(MOST) * grain;
    let weights: f32 = (1..=TRAIL).map(|n| n as f32).sum();
    std::array::from_fn(|j| {
        // turning the positive way, a blade that is further round has just been here
        let gone: f32 = (0..TRAIL).filter(|n| ring.filled[(j + n) % ROUND]).map(|n| (TRAIL - n) as f32).sum::<f32>() / weights;
        whole * (1.0 - STREAKS + STREAKS * (gone / full).min(2.5))
    })
}

fn as_seen(light: f32) -> u8 {
    let c = light.clamp(0.0, 1.0);
    let seen = if c <= 0.003_130_8 { c * 12.92 } else { 1.055 * c.powf(1.0 / 2.4) - 0.055 };
    (seen * 255.0 + 0.5) as u8
}

/// The disc's picture, its axis in the middle and its rim at the edges.
fn picture(rings: &[Ring]) -> RgbaImage {
    let solid: Vec<[f32; ROUND]> = rings.iter().enumerate().map(|(k, ring)| solidity(ring, k)).collect();
    RgbaImage::from_fn(PICTURE, PICTURE, |x, y| {
        let at = (Vec2::new(x as f32, y as f32) + 0.5) / PICTURE as f32 * 2.0 - 1.0;
        let out = at.length();
        if out > 1.0 {
            return Rgba([0; 4]);
        }
        let ring = (out * RINGS as f32 - 0.5).clamp(0.0, RINGS as f32 - 1.0);
        let turn = at.to_angle().rem_euclid(TAU) / TAU * ROUND as f32 - 0.5 + ROUND as f32;
        let (k, f, j, g) = (ring as usize, ring.fract(), turn as usize, turn.fract());
        let next = (k + 1).min(RINGS - 1);
        let along = |k: usize| solid[k][j % ROUND] * (1.0 - g) + solid[k][(j + 1) % ROUND] * g;
        let alpha = along(k) * (1.0 - f) + along(next) * f;
        let [r, green, b] = rings[k].color.lerp(rings[next].color, f).to_array().map(as_seen);
        Rgba([r, green, b, (alpha.clamp(0.0, 1.0) * 255.0 + 0.5) as u8])
    })
}

/// The disc itself, as high at each radius as the blades are there.
fn disc(rings: &[Ring], axis: Vec3, u: Vec3, v: Vec3, radius: f32, material: usize) -> Mesh {
    const OUT: usize = 16;
    const AROUND: usize = 64;
    let (mut vertices, mut indices) = (Vec::new(), Vec::new());
    for i in 0..=OUT {
        let share = i as f32 / OUT as f32;
        let height = rings[(i * RINGS / OUT).min(RINGS - 1)].height;
        for j in 0..AROUND {
            let way = Vec2::from_angle(j as f32 / AROUND as f32 * TAU);
            let pos = (u * way.x + v * way.y) * radius * share + axis * height;
            vertices.push(Vertex { pos: pos.to_array(), normal: axis.to_array(), color: [1.0; 3], uv: (way * share * 0.5 + 0.5).to_array() });
        }
    }
    for i in 0..OUT {
        for j in 0..AROUND {
            let at = |i: usize, j: usize| (i * AROUND + j % AROUND) as u32;
            indices.extend([at(i, j), at(i + 1, j), at(i + 1, j + 1), at(i, j), at(i + 1, j + 1), at(i, j + 1)]);
        }
    }
    Mesh::new(vertices, indices, Some(material))
}

impl World {
    /// Things that turn together about `axis`, a way through their own origins, such as the blades of a
    /// rotor, are to blur as they spin. Adds a thing called `name`: the disc they are seen as. Then `spin`
    /// places them all. What does not blur, such as a hub, is left out of `parts` and placed by the game.
    pub fn add_spin(&mut self, name: &str, parts: &[&str], axis: Vec3) {
        let axis = axis.normalize_or(Vec3::Y);
        let u = axis.any_orthonormal_vector();
        let v = axis.cross(u);
        let meshes: Vec<&Mesh> = parts.iter().filter_map(|p| self.thing_at(p)).map(|i| &self.meshes[self.things[i].mesh]).collect();
        let out = |p: &Vertex| (Vec3::from(p.pos) - axis * Vec3::from(p.pos).dot(axis)).length();
        let radius = meshes.iter().flat_map(|m| &m.vertices).map(out).fold(0.0, f32::max);
        if meshes.len() < parts.len() || radius <= 0.0 {
            return eprintln!("add_spin: {name}: {parts:?} are not all things with something to them");
        }
        let rings = measure(&meshes, axis, u, v, radius);
        let material = self.add_material(picture(&rings));
        let mesh = self.add_mesh(disc(&rings, axis, u, v, radius, material));
        self.add_static(name, mesh, Mat4::IDENTITY, None);
        self.set_hidden(name, true);
        for thing in parts.iter().copied().chain([name]) {
            // it starts and stops as nothing on the ground does
            self.allow("pop", thing);
            self.allow("float", thing);
        }
        self.spins.push(Spin { disc: name.into(), parts: parts.iter().map(|p| p.to_string()).collect(), axis, round: 0.0 });
    }

    /// One step of what `add_spin` named `name`: `at` is where its parts are unturned (their origin), `turned`
    /// how far round they are, in radians, and `speed` how fast they turn, in radians a second the positive
    /// way about the axis.
    pub fn spin(&mut self, name: &str, at: Mat4, turned: f32, speed: f32) {
        let Some(i) = self.spins.iter().position(|s| s.disc == name) else { return self.unknown("spin", name) };
        let share = ((speed.abs() - BLURS.0) / (BLURS.1 - BLURS.0)).clamp(0.0, 1.0);
        let blur = share * share * (3.0 - 2.0 * share);
        let spin = &mut self.spins[i];
        // the streaks trail the blades while those are seen, and creep round once they are not
        spin.round = if blur == 0.0 { turned } else { (spin.round + (speed * DT * (1.0 - 0.9 * blur)).clamp(-0.11, 0.11)).rem_euclid(TAU) };
        let (axis, round) = (spin.axis, spin.round);
        let parts = std::mem::take(&mut spin.parts);
        let disc = std::mem::take(&mut spin.disc);
        for (thing, angle, solid) in parts.iter().map(|p| (p, turned, 1.0 - blur)).chain([(&disc, round, blur)]) {
            self.place_thing(thing, at * Mat4::from_axis_angle(axis, angle));
            let [r, g, b, _] = self.tint(thing).unwrap_or([1.0; 4]);
            // (the disc is never wholly solid, so that it is always drawn as what is seen through is)
            self.set_tint(thing, [r, g, b, if thing == &disc { solid.min(0.996) } else { solid }]);
            self.set_hidden(thing, solid <= 0.0);
        }
        (self.spins[i].parts, self.spins[i].disc) = (parts, disc);
    }

    /// Whether this is of something that spins: seen through, it casts a shadow as faint as it is.
    pub(crate) fn spun(&self, thing: &str) -> bool {
        self.spins.iter().any(|s| s.disc == thing || s.parts.iter().any(|p| p == thing))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A flat blade from `from` to `to` along +x, so wide.
    fn blade(from: f32, to: f32, wide: f32) -> Mesh {
        let at = |x: f32, z: f32| Vertex { pos: [x, 0.0, z], normal: [0.0, 1.0, 0.0], color: [0.5; 3], uv: [0.0; 2] };
        let half = wide * 0.5;
        Mesh::new(vec![at(from, -half), at(from, half), at(to, half), at(to, -half)], vec![0, 1, 2, 0, 2, 3], None)
    }

    #[test]
    fn a_blade_fills_its_share_of_each_ring_and_blurs_into_a_disc_as_it_speeds_up() {
        let mesh = blade(1.0, 4.0, 0.2);
        let rings = measure(&[&mesh], Vec3::Y, Vec3::X, Vec3::NEG_Z, 4.0);
        let full = |r: f32| rings[(r / 4.0 * RINGS as f32) as usize].filled.iter().filter(|f| **f).count() as f32 / ROUND as f32;
        for r in [1.5, 2.0, 3.5] {
            assert!((full(r) - 0.2 / (TAU * r)).abs() < 0.004, "{} of the ring at {r}", full(r));
        }
        assert_eq!(full(0.5), 0.0);
        // solid where the blade has just been, faint but there on the other side
        let solid = solidity(&rings[64], 64);
        assert!(solid[ROUND - 20] > solid[ROUND / 2] * 1.5 && solid[ROUND / 2] > 0.02 && solid[ROUND - 20] < 0.7, "{} and {}", solid[ROUND - 20], solid[ROUND / 2]);

        let mut world = World::new();
        let mesh = world.add_mesh(mesh);
        world.add_static("blade", mesh, Mat4::IDENTITY, None);
        world.add_spin("disc", &["blade"], Vec3::Y);
        let seen = |world: &World, name: &str| {
            let thing = &world.things[world.thing_at(name).expect("there")];
            if thing.hidden { 0.0 } else { thing.tint[3] }
        };
        world.spin("disc", Mat4::IDENTITY, 0.3, 0.0);
        assert_eq!((seen(&world, "blade"), seen(&world, "disc")), (1.0, 0.0));
        world.spin("disc", Mat4::IDENTITY, 0.6, 17.0);
        assert!((seen(&world, "blade") - 0.5).abs() < 0.01 && (seen(&world, "disc") - 0.5).abs() < 0.01);
        world.spin("disc", Mat4::IDENTITY, 0.9, 40.0);
        assert!(seen(&world, "blade") == 0.0 && seen(&world, "disc") > 0.99);
        assert!(world.spun("blade") && world.spun("disc") && !world.spun("other"));
    }
}
