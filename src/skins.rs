//! Two characters against each other as they are drawn, skin on skin: how deep any of one is in the
//! other, and how far a part of one is from the other. A pose is made with joints and capsules, and what
//! is done to it after that is not always what was meant; this looks at the triangles that are drawn. A
//! script reads it: `anna.in.ben`, `anna.Hand.in.ben`, `anna.Hand.off.ben` (metres; a part is any whose
//! name has that in it), and `anna.in.anna` for its arms in the rest of it.

use std::collections::HashMap;

use rapier3d::glamx::Vec3;
use rapier3d::parry::query::PointQuery;
use rapier3d::parry::shape::Triangle;

use crate::World;
use crate::body::bent;
use crate::render::model_of;

/// The side of the cubes the triangles are filed by, and how far from a skin it is looked for.
const CELL: f32 = 0.03;
const FAR: f32 = 0.3;
/// As deep as one skin is looked for in another: half the way through a trunk.
const DEEP: f32 = 0.15;
const NONE: fn(&str) -> bool = |_| false;

/// Somewhere one skin is in another: which part of the one is deepest there in which part of the other,
/// how deep, in metres, and where.
#[derive(Clone, Debug)]
pub struct Sunk {
    pub part: String,
    pub into: String,
    pub depth: f32,
    pub at: Vec3,
}

/// A skin as it is drawn, its triangles filed by where they are.
struct Drawn {
    at: Vec<Vec3>,
    faces: Vec<[Vec3; 3]>,
    /// The part each vertex and each face is of, as the mesh counts them.
    parts: Vec<usize>,
    of: Vec<usize>,
    names: Vec<String>,
    cells: HashMap<[i32; 3], Vec<u32>>,
    low: Vec3,
    high: Vec3,
}

fn cell(p: Vec3) -> [i32; 3] {
    p.to_array().map(|v| (v / CELL).floor() as i32)
}

impl Drawn {
    /// Without the faces of the parts that `but` picks by name.
    fn of(world: &World, name: &str, but: fn(&str) -> bool) -> Option<Drawn> {
        let i = world.things.iter().position(|t| t.name == name)?;
        let thing = &world.things[i];
        let mesh = &world.meshes[thing.mesh];
        if mesh.parts.is_empty() || thing.bones.is_empty() {
            return None;
        }
        let at = bent(mesh, 0..mesh.vertices.len() as u32, model_of(world, i), &thing.bones);
        let mut parts = vec![0; at.len()];
        for (k, part) in mesh.parts.iter().enumerate() {
            part.vertices.iter().for_each(|&v| parts[v as usize] = k);
        }
        let (mut faces, mut of, mut cells) = (Vec::new(), Vec::new(), HashMap::<_, Vec<u32>>::new());
        for face in mesh.indices.chunks_exact(3).filter(|f| !but(&mesh.parts[parts[f[0] as usize]].name)) {
            let corners = [face[0], face[1], face[2]].map(|v| at[v as usize]);
            let low = cell(corners[0].min(corners[1]).min(corners[2]));
            let high = cell(corners[0].max(corners[1]).max(corners[2]));
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    for z in low[2]..=high[2] {
                        cells.entry([x, y, z]).or_default().push(faces.len() as u32);
                    }
                }
            }
            faces.push(corners);
            of.push(parts[face[0] as usize]);
        }
        let low = at.iter().fold(Vec3::MAX, |l, &p| l.min(p));
        let high = at.iter().fold(Vec3::MIN, |h, &p| h.max(p));
        let names = mesh.parts.iter().map(|p| p.name.clone()).collect();
        Some(Drawn { at, faces, parts, of, names, cells, low, high })
    }

    /// The face nearest to `p` and how far it is, if one is `within` so far; and whether `p` looks to be
    /// behind it.
    fn nearest(&self, p: Vec3, within: f32) -> Option<(usize, f32, bool)> {
        if p.cmplt(self.low - within).any() || p.cmpgt(self.high + within).any() {
            return None;
        }
        let middle = cell(p);
        let mut best: Option<(usize, f32, bool)> = None;
        for ring in 0..=(within / CELL).ceil() as i32 {
            // nothing in a ring further out is nearer than this
            if best.is_some_and(|b| b.1 <= (ring - 1) as f32 * CELL) {
                break;
            }
            for x in -ring..=ring {
                for y in -ring..=ring {
                    let inner = x.abs() < ring && y.abs() < ring;
                    for z in (-ring..=ring).step_by(if inner { (2 * ring).max(1) as usize } else { 1 }) {
                        let Some(here) = self.cells.get(&[middle[0] + x, middle[1] + y, middle[2] + z]) else { continue };
                        for &f in here {
                            let [a, b, c] = self.faces[f as usize];
                            let off = p - Triangle::new(a, b, c).project_local_point(p, false).point;
                            let far = off.length();
                            if best.is_none_or(|b| far < b.1) {
                                // (over an edge or a corner it is a little before one face and behind the other)
                                let behind = off.dot((b - a).cross(c - a).normalize_or_zero()) < 0.3 * far;
                                best = Some((f as usize, far, behind));
                            }
                        }
                    }
                }
            }
        }
        best.filter(|b| b.1 < within)
    }

    /// Whether the skin is wound round `p`: about once inside it, not at all outside.
    fn holds(&self, p: Vec3) -> bool {
        let turn = self.faces.iter().fold(0.0f32, |turn, face| {
            let [a, b, c] = face.map(|v| v - p);
            let (la, lb, lc) = (a.length(), b.length(), c.length());
            turn + 2.0 * a.dot(b.cross(c)).atan2(la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb)
        });
        turn.abs() > std::f32::consts::TAU
    }
}

impl World {
    /// Where the skins of two characters are in one another as they are drawn now, the deepest place of
    /// each two parts, deepest first. Their hair counts as it hangs, not as it swings. For checking: it
    /// goes by every triangle, which takes longer than a step has. Of a character in itself it tells the
    /// forearms and the hands that are in the rest of it, but for hands in each other.
    pub fn skins_in(&self, one: &str, other: &str) -> Vec<Sunk> {
        let mut found: HashMap<(usize, usize), (f32, Vec3)> = HashMap::new();
        let mut look = |from: &Drawn, to: &Drawn, turned: bool, of: &dyn Fn(&str) -> bool| {
            for (&p, &part) in from.at.iter().zip(&from.parts) {
                if p.cmplt(to.low).any() || p.cmpgt(to.high).any() || !of(&from.names[part]) {
                    continue;
                }
                let Some((face, depth, true)) = to.nearest(p, DEEP) else { continue };
                let pair = if turned { (to.of[face], part) } else { (part, to.of[face]) };
                // only what would be the deepest yet is asked whether it is inside at all
                if depth > 0.001 && found.get(&pair).is_none_or(|f| f.0 < depth) && to.holds(p) {
                    found.insert(pair, (depth, p));
                }
            }
        };
        let of = |name: &str, but: fn(&str) -> bool| Drawn::of(self, name, but);
        let (one, other) = if one == other {
            // each forearm and hand in all but its own arm and the other hand, which it may hold
            let (left, right) = (of(one, |part| part.contains("Hand") || part.contains("Arm") && part.contains("Left")), of(one, |part| part.contains("Hand") || part.contains("Arm") && part.contains("Right")));
            let (Some(all), Some(left), Some(right)) = (of(one, NONE), left, right) else { return Vec::new() };
            for (rest, side) in [(&left, "Left"), (&right, "Right")] {
                look(&all, rest, false, &|part| part.contains(side) && (part.contains("ForeArm") || part.contains("Hand")));
            }
            (all, left)
        } else {
            let (Some(one), Some(other)) = (of(one, NONE), of(other, NONE)) else { return Vec::new() };
            look(&one, &other, false, &|_| true);
            look(&other, &one, true, &|_| true);
            (one, other)
        };
        let told = |((a, b), (depth, at)): ((usize, usize), (f32, Vec3))| Sunk { part: one.names[a].clone(), into: other.names[b].clone(), depth, at };
        let mut found: Vec<Sunk> = found.into_iter().map(told).collect();
        found.sort_by(|a, b| b.depth.total_cmp(&a.depth).then_with(|| (&a.part, &a.into).cmp(&(&b.part, &b.into))));
        found
    }

    /// How near the skin of any part of `one` whose name has `part` in it comes to the skin of `other`,
    /// as they are drawn now. None if that is 30 cm or more.
    pub fn skins_off(&self, one: &str, part: &str, other: &str) -> Option<f32> {
        let (one, other) = (Drawn::of(self, one, NONE)?, Drawn::of(self, other, NONE)?);
        let mine = one.at.iter().zip(&one.parts).filter(|&(_, &k)| one.names[k].contains(part));
        let near = mine.fold(FAR, |near, (&p, _)| other.nearest(p, near).map_or(near, |n| n.1));
        (near < FAR).then_some(near)
    }

    /// Those of a character's vertices, as `Skin::load` had them, where they are drawn now.
    pub fn skin_of(&self, name: &str, vertices: impl Iterator<Item = u32>) -> Vec<Vec3> {
        let Some(i) = self.things.iter().position(|t| t.name == name) else { return Vec::new() };
        bent(&self.meshes[self.things[i].mesh], vertices, model_of(self, i), &self.things[i].bones)
    }

    /// `anna.in.ben`, `anna.Hand.in.ben`, `anna.Hand.off.ben`: what comes after the first point.
    pub(crate) fn skins_value(&self, one: &str, asked: &str) -> Option<f32> {
        let words: Vec<&str> = asked.split('.').collect();
        let (part, how, other) = match words[..] {
            [how, other] => ("", how, other),
            [part, how, other] => (part, how, other),
            _ => return None,
        };
        match how {
            "in" => {
                Drawn::of(self, one, NONE).and(Drawn::of(self, other, NONE))?;
                Some(self.skins_in(one, other).iter().filter(|s| s.part.contains(part)).map(|s| s.depth).fold(0.0, f32::max))
            }
            "off" => {
                Drawn::of(self, one, NONE).and(Drawn::of(self, other, NONE))?;
                Some(self.skins_off(one, part, other).unwrap_or(FAR))
            }
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::body::tests::rig;
    use crate::{Mesh, Skin};
    use rapier3d::glamx::Mat4;

    #[test]
    fn one_skin_is_as_deep_in_another_as_it_is_drawn() {
        let (mut world, (bones, skin)) = (World::new(), rig());
        let count = bones.len();
        let skin = Skin::new(&mut world, bones, Mesh::new(skin.rest, skin.faces, None), skin.pulls);
        for name in ["anna", "ben"] {
            world.add_static(name, skin.mesh, Mat4::IDENTITY, None);
            skin.bend(&mut world, name, &vec![Mat4::IDENTITY; count]);
        }
        // the end of her hand, at x 0.92, against his trunk, which is 0.12 thick and closed at no end
        for (far, deep) in [(1.10, 0.0), (1.02, 0.02), (0.99, 0.05)] {
            world.place_thing("ben", Mat4::from_translation(Vec3::X * far));
            let got = world.value("anna.Hand.in.ben").expect("both are there");
            assert!((got - deep).abs() < 0.008, "{got} m in him at {far}, not {deep}");
            let off = world.value("anna.Hand.off.ben").expect("both are there");
            assert!((off - (far - 0.92 - 0.12)).abs() < 0.008 || deep > 0.0, "{off} m off him at {far}");
        }
        assert_eq!(world.value("anna.Head.in.ben"), Some(0.0));
        assert_eq!(world.value("anna.in.nobody"), None);
    }
}
