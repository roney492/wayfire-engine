//! Two characters against each other as they are drawn, skin on skin: how deep any of one is in the
//! other, and how far a part of one is from the other. A pose is made with joints and capsules, and what
//! is done to it after that is not always what was meant; this looks at the triangles that are drawn. A
//! script reads it: `anna.in.ben`, `anna.Hand.in.ben`, `anna.Hand.off.ben` (metres; a part is any whose
//! name has that in it), and `anna.in.anna` for its arms in the rest of it. `anna.through.ben` is what is left of
//! `anna.in.ben` once clothes and flesh have given where they are pressed (`soft`): what can be seen of it.

use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use rapier3d::glamx::{Mat4, Vec3};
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

/// Somewhere one skin is in another: which part of the one is deepest there in which part of the other,
/// how deep, in metres, and where.
#[derive(Clone, Debug)]
pub struct Sunk {
    pub part: String,
    pub into: String,
    pub depth: f32,
    pub at: Vec3,
}

/// The skins last looked at, and what was found of two in one another: a script asks many things of the same ones
/// in a frame, and filing the triangles of one takes longer than all else.
#[derive(Default)]
pub(crate) struct Kept {
    /// By which thing it is, and what is left out of it.
    drawn: RefCell<HashMap<(usize, &'static str, bool), Rc<Drawn>>>,
    sunk: RefCell<Vec<(Rc<Drawn>, Rc<Drawn>, Vec<Sunk>)>>,
}

/// As many finds as are kept.
const FINDS: usize = 16;

/// What a skin is drawn from: it is the same one for as long as this is.
#[derive(PartialEq)]
struct Drawing {
    mesh: usize,
    made: [u32; 2],
    model: Mat4,
    bones: Vec<Mat4>,
    /// What presses on it, where that counts.
    presses: Vec<[[f32; 4]; 4]>,
}

/// A skin as it is drawn, its triangles filed by where they are.
struct Drawn {
    from: Drawing,
    at: Vec<Vec3>,
    faces: Vec<[Vec3; 3]>,
    /// The lowest and the highest corner of the box about each face.
    boxes: Vec<[Vec3; 2]>,
    /// The part each vertex and each face is of, as the mesh counts them.
    parts: Vec<usize>,
    of: Vec<usize>,
    names: Vec<String>,
    cells: Cells,
    low: Vec3,
    high: Vec3,
}

/// Triangles by the cubes they are in. The cubes are in one row, as they are looked in for each vertex of another
/// skin, hundreds at a time.
struct Cells {
    side: f32,
    low: [i32; 3],
    size: [i32; 3],
    /// Where in `filed` those of each cube begin.
    starts: Vec<u32>,
    filed: Vec<u32>,
}

impl Cells {
    /// So many cubes at most: a skin that is pulled out over the whole land has larger ones.
    const MOST: f32 = 4e6;

    fn of(faces: &[[Vec3; 3]], low: Vec3, high: Vec3) -> Cells {
        let mut side = CELL;
        while ((high - low) / side + 2.0).element_product() > Self::MOST && side < 1e6 {
            side *= 2.0;
        }
        let (first, last) = (cell(low, side), cell(high, side));
        let size = std::array::from_fn(|k| last[k].saturating_sub(first[k]).clamp(0, 1 << 20) + 1);
        let mut cells = Cells { side, low: first, size, starts: Vec::new(), filed: Vec::new() };
        let mut pairs: Vec<(u32, u32)> = Vec::new();
        for (f, corners) in faces.iter().enumerate() {
            let low = cell(corners[0].min(corners[1]).min(corners[2]), side);
            let high = cell(corners[0].max(corners[1]).max(corners[2]), side);
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    for z in low[2]..=high[2] {
                        pairs.extend(cells.place([x, y, z]).map(|at| (at as u32, f as u32)));
                    }
                }
            }
        }
        let mut starts = vec![0u32; size.iter().map(|&s| s as usize).product::<usize>() + 1];
        pairs.iter().for_each(|p| starts[p.0 as usize + 1] += 1);
        (1..starts.len()).for_each(|k| starts[k] += starts[k - 1]);
        // (this keeps those of one cube in the order they are drawn in)
        pairs.sort_by_key(|p| p.0);
        cells.filed = pairs.into_iter().map(|p| p.1).collect();
        cells.starts = starts;
        cells
    }

    fn place(&self, at: [i32; 3]) -> Option<usize> {
        let [x, y, z] = std::array::from_fn(|k| at[k].wrapping_sub(self.low[k]));
        let inside = [x, y, z].iter().zip(&self.size).all(|(v, size)| (0..*size).contains(v));
        inside.then(|| (x as usize * self.size[1] as usize + y as usize) * self.size[2] as usize + z as usize)
    }

    fn at(&self, at: [i32; 3]) -> &[u32] {
        self.place(at).map_or(&[], |k| &self.filed[self.starts[k] as usize..self.starts[k + 1] as usize])
    }
}

fn cell(p: Vec3, side: f32) -> [i32; 3] {
    p.to_array().map(|v| (v / side).floor() as i32)
}

impl Drawn {
    /// Without the faces of its hands and of the arm on that side, unless `less` is nothing; and `dented` where it is
    /// pressed, or not.
    fn of(world: &World, name: &str, less: &'static str, dented: bool) -> Option<Rc<Drawn>> {
        let i = world.things.iter().position(|t| t.name == name)?;
        let thing = &world.things[i];
        let mesh = &world.meshes[thing.mesh];
        if mesh.parts.is_empty() || thing.bones.is_empty() {
            return None;
        }
        let (made, model) = ([mesh.revision, mesh.made], model_of(world, i));
        let presses = if dented { world.yields.told(i).0 } else { &[] };
        if let Some(kept) = world.skins.drawn.borrow().get(&(i, less, dented)).filter(|kept| {
            let was = &kept.from;
            (was.mesh, was.made, was.model) == (thing.mesh, made, model) && was.bones == thing.bones && was.presses == presses
        }) {
            return Some(kept.clone());
        }
        let from = Drawing { mesh: thing.mesh, made, model, bones: thing.bones.clone(), presses: presses.to_vec() };
        let at = if dented { world.dented(i) } else { bent(mesh, 0..mesh.vertices.len() as u32, model, &thing.bones) };
        let mut parts = vec![0; at.len()];
        for (k, part) in mesh.parts.iter().enumerate() {
            part.vertices.iter().for_each(|&v| parts[v as usize] = k);
        }
        let (mut faces, mut of) = (Vec::new(), Vec::new());
        let out = |f: &[u32]| {
            let name = &mesh.parts[parts[f[0] as usize]].name;
            !less.is_empty() && (name.contains("Hand") || name.contains("Arm") && name.contains(less))
        };
        for face in mesh.indices.chunks_exact(3).filter(|f| !out(f)) {
            let corners = [face[0], face[1], face[2]].map(|v| at[v as usize]);
            faces.push(corners);
            of.push(parts[face[0] as usize]);
        }
        let low = at.iter().fold(Vec3::MAX, |l, &p| l.min(p));
        let high = at.iter().fold(Vec3::MIN, |h, &p| h.max(p));
        let boxes = faces.iter().map(|[a, b, c]: &[Vec3; 3]| [a.min(*b).min(*c), a.max(*b).max(*c)]).collect();
        let names = mesh.parts.iter().map(|p| p.name.clone()).collect();
        let drawn = Rc::new(Drawn { from, at, cells: Cells::of(&faces, low, high), faces, boxes, parts, of, names, low, high });
        world.skins.drawn.borrow_mut().insert((i, less, dented), drawn.clone());
        Some(drawn)
    }

    /// The face nearest to `p` and how far it is, if one is `within` so far; and whether `p` looks to be
    /// behind it.
    fn nearest(&self, p: Vec3, within: f32) -> Option<(usize, f32, bool)> {
        if p.cmplt(self.low - within).any() || p.cmpgt(self.high + within).any() {
            return None;
        }
        let (middle, side) = (cell(p, self.cells.side), self.cells.side);
        let mut best: Option<(usize, f32, bool)> = None;
        for ring in 0..=(within / side).ceil() as i32 {
            // nothing in a ring further out is nearer than this
            if best.is_some_and(|b| b.1 <= (ring - 1) as f32 * side) {
                break;
            }
            for x in -ring..=ring {
                for y in -ring..=ring {
                    let inner = x.abs() < ring && y.abs() < ring;
                    for z in (-ring..=ring).step_by(if inner { (2 * ring).max(1) as usize } else { 1 }) {
                        for &f in self.cells.at([middle[0] + x, middle[1] + y, middle[2] + z]) {
                            // one whose box is further off than the best is not nearer, and that is soon seen
                            let [low, high] = self.boxes[f as usize];
                            if best.is_some_and(|b| p.distance(p.clamp(low, high)) > b.1 + 1e-5) {
                                continue;
                            }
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
        self.skins_sunk(one, other, false)
    }

    pub(crate) fn skins_sunk(&self, one: &str, other: &str, dented: bool) -> Vec<Sunk> {
        let own = one == other;
        // (of itself, each arm in all but that arm)
        let sides = if own { ["Left", "Right"] } else { [""; 2] };
        let (Some(one), Some(other), Some(right)) = (Drawn::of(self, one, "", dented), Drawn::of(self, other, sides[0], dented), Drawn::of(self, other, sides[1], dented)) else { return Vec::new() };
        let same = |f: &&(Rc<Drawn>, Rc<Drawn>, Vec<Sunk>)| Rc::ptr_eq(&f.0, &one) && Rc::ptr_eq(&f.1, &other);
        if let Some(kept) = self.skins.sunk.borrow().iter().find(same) {
            return kept.2.clone();
        }
        let mut looked: Vec<(f32, (usize, usize), Vec3, &Drawn)> = Vec::new();
        let second = if own { (&*one, &*right, false) } else { (&*other, &*one, true) };
        for ((from, to, turned), side) in [(&*one, &*other, false), second].into_iter().zip(sides) {
            for (&p, &part) in from.at.iter().zip(&from.parts) {
                let name = &from.names[part];
                if own && !(name.contains(side) && ["ForeArm", "Hand"].iter().any(|lower| name.contains(lower))) {
                    continue;
                }
                if p.cmplt(to.low).any() || p.cmpgt(to.high).any() {
                    continue;
                }
                let Some((face, depth, true)) = to.nearest(p, DEEP) else { continue };
                let pair = if turned { (to.of[face], part) } else { (part, to.of[face]) };
                if depth > 0.001 {
                    looked.push((depth, pair, p, to));
                }
            }
        }
        // whether it is inside at all takes longest to say, so the deepest are asked first and the rest not at all
        looked.sort_by(|a, b| b.0.total_cmp(&a.0));
        let mut found: HashMap<(usize, usize), (f32, Vec3)> = HashMap::new();
        for (depth, pair, p, to) in looked {
            if !found.contains_key(&pair) && to.holds(p) {
                found.insert(pair, (depth, p));
            }
        }
        let told = |((a, b), (depth, at)): ((usize, usize), (f32, Vec3))| Sunk { part: one.names[a].clone(), into: other.names[b].clone(), depth, at };
        let mut found: Vec<Sunk> = found.into_iter().map(told).collect();
        found.sort_by(|a, b| b.depth.total_cmp(&a.depth).then_with(|| (&a.part, &a.into).cmp(&(&b.part, &b.into))));
        let mut kept = self.skins.sunk.borrow_mut();
        // those of skins that have moved since are of no use to anybody
        kept.retain(|f| [&f.0, &f.1].iter().all(|d| self.skins.drawn.borrow().values().any(|now| Rc::ptr_eq(d, now))));
        if kept.len() == FINDS {
            kept.remove(0);
        }
        kept.push((one, other, found.clone()));
        found
    }

    /// How near the skin of any part of `one` whose name has `part` in it comes to the skin of `other`,
    /// as they are drawn now. None if that is 30 cm or more.
    pub fn skins_off(&self, one: &str, part: &str, other: &str) -> Option<f32> {
        let (one, other) = (Drawn::of(self, one, "", false)?, Drawn::of(self, other, "", false)?);
        let mine = one.at.iter().zip(&one.parts).filter(|&(_, &k)| one.names[k].contains(part));
        let near = mine.fold(FAR, |near, (&p, _)| other.nearest(p, near).map_or(near, |n| n.1));
        (near < FAR).then_some(near)
    }

    /// Those of a character's vertices, as `Skin::load` had them, where they are drawn now.
    pub fn skin_of(&self, name: &str, vertices: impl Iterator<Item = u32>) -> Vec<Vec3> {
        let Some(i) = self.things.iter().position(|t| t.name == name) else { return Vec::new() };
        bent(&self.meshes[self.things[i].mesh], vertices, model_of(self, i), &self.things[i].bones)
    }

    /// `anna.in.ben`, `anna.Hand.in.ben`, `anna.Hand.off.ben`, `anna.Hand.in.ground`: what comes after the first point.
    pub(crate) fn skins_value(&self, one: &str, asked: &str) -> Option<f32> {
        let words: Vec<&str> = asked.split('.').collect();
        let (part, how, other) = match words[..] {
            [how, other] => ("", how, other),
            [part, how, other] => (part, how, other),
            _ => return None,
        };
        match how {
            "in" if other == "ground" => {
                let drawn = Drawn::of(self, one, "", false)?;
                let mine = drawn.at.iter().zip(&drawn.parts).filter(|&(_, &k)| drawn.names[k].contains(part));
                Some(mine.filter_map(|(&p, _)| Some(self.ground_at(p)? - p.y)).fold(0.0, f32::max))
            }
            "in" | "through" => {
                Drawn::of(self, one, "", false).and(Drawn::of(self, other, "", false))?;
                Some(self.skins_sunk(one, other, how == "through").iter().filter(|s| s.part.contains(part)).map(|s| s.depth).fold(0.0, f32::max))
            }
            "off" => {
                Drawn::of(self, one, "", false).and(Drawn::of(self, other, "", false))?;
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

    #[test]
    fn a_triangle_is_in_every_cube_it_reaches_and_in_no_other() {
        let faces: Vec<[Vec3; 3]> = (0..200)
            .map(|i| [0.618034, 0.754878, 0.569840].map(|k: f32| Vec3::new((i as f32 * k).fract(), (i as f32 * k * k).fract(), k) * 0.3 - 0.1))
            .collect();
        let (low, high) = faces.iter().flatten().fold((Vec3::MAX, Vec3::MIN), |(l, h), &p| (l.min(p), h.max(p)));
        let cells = Cells::of(&faces, low, high);
        assert_eq!(cells.side, CELL);
        let mut met = 0;
        let (from, to) = (cell(low - 0.1, CELL), cell(high + 0.1, CELL));
        for x in from[0]..=to[0] {
            for y in from[1]..=to[1] {
                for z in from[2]..=to[2] {
                    let reaches = |f: &[Vec3; 3]| {
                        let (l, h) = (cell(f[0].min(f[1]).min(f[2]), CELL), cell(f[0].max(f[1]).max(f[2]), CELL));
                        [x, y, z].iter().enumerate().all(|(k, v)| (l[k]..=h[k]).contains(v))
                    };
                    let due: Vec<u32> = (0..faces.len() as u32).filter(|&f| reaches(&faces[f as usize])).collect();
                    assert_eq!(cells.at([x, y, z]), due, "in the order they are drawn");
                    met += due.len();
                }
            }
        }
        assert!(met > 200, "{met}");
        // one pulled out over the land takes no more room than another
        let far = Cells::of(&[[Vec3::ZERO, Vec3::splat(3000.0), Vec3::X]], Vec3::ZERO, Vec3::splat(3000.0));
        assert!(far.side > CELL && far.starts.len() < 5_000_000, "{} of {}", far.starts.len(), far.side);
    }

    #[test]
    fn a_skin_is_kept_until_it_moves_or_bends_and_no_longer() {
        let (mut world, (bones, skin)) = (World::new(), rig());
        let count = bones.len();
        let skin = Skin::new(&mut world, bones, Mesh::new(skin.rest, skin.faces, None), skin.pulls);
        for name in ["anna", "ben"] {
            world.add_static(name, skin.mesh, Mat4::IDENTITY, None);
            skin.bend(&mut world, name, &vec![Mat4::IDENTITY; count]);
        }
        let drawn = |world: &World| Drawn::of(world, "anna", "", false).expect("she is there");
        let first = drawn(&world);
        assert!(Rc::ptr_eq(&first, &drawn(&world)), "she has not moved");
        world.place_thing("ben", Mat4::from_translation(Vec3::X * 1.02));
        assert!(Rc::ptr_eq(&first, &drawn(&world)), "only he has");
        let deep = world.value("anna.Hand.in.ben").expect("both are there");
        assert_eq!(world.value("anna.Hand.in.ben"), Some(deep));
        assert_eq!(world.skins.sunk.borrow().len(), 1, "looked for once");
        // in the same frame, moved and then bent
        world.place_thing("anna", Mat4::from_translation(Vec3::X * 0.02));
        assert!(!Rc::ptr_eq(&first, &drawn(&world)) && world.value("anna.Hand.in.ben").expect("both") > deep + 0.01);
        let second = drawn(&world);
        let mut bent = vec![Mat4::IDENTITY; count];
        bent[count - 1] = Mat4::from_rotation_z(0.3);
        skin.bend(&mut world, "anna", &bent);
        assert!(!Rc::ptr_eq(&second, &drawn(&world)));
        world.value("anna.in.ben");
        assert_eq!(world.skins.sunk.borrow().len(), 1, "what was found of them before is gone");
    }
}
