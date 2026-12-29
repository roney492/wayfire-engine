//! Solids as flat convex faces, and what is done with them: joined, cut from one another, moved, and at
//! last welded into triangles. In f64, so that a cut leaves no slits.

use std::collections::HashMap;

use rapier3d::glamx::{DMat4, DVec3};

/// Nearer than this to a plane is on it, in metres.
const ON: f64 = 1.0e-6;
/// Corners this near one another are one, and an edge passes through a corner this near it.
const WELD: f64 = 1.0e-5;

/// A flat convex face, its corners counter-clockwise from outside.
#[derive(Clone, Debug)]
pub struct Face {
    pub points: Vec<DVec3>,
    pub normal: DVec3,
    /// How far its plane is from the origin, along `normal`.
    pub far: f64,
    pub paint: u16,
}

impl Face {
    /// None for one with no width.
    pub fn new(mut points: Vec<DVec3>, paint: u16) -> Option<Face> {
        points.dedup_by(|a, b| a.distance_squared(*b) < ON * ON);
        while points.len() > 1 && points[0].distance_squared(points[points.len() - 1]) < ON * ON {
            points.pop();
        }
        let normal = twice_area(&points);
        if points.len() < 3 || normal.length() < 1.0e-11 {
            return None;
        }
        let normal = normal.normalize();
        let middle = points.iter().sum::<DVec3>() / points.len() as f64;
        Some(Face { far: normal.dot(middle), normal, points, paint })
    }

    pub fn area(&self) -> f64 {
        twice_area(&self.points).length() * 0.5
    }

    fn turned(mut self) -> Face {
        self.points.reverse();
        (self.normal, self.far) = (-self.normal, -self.far);
        self
    }
}

/// The normal of what these corners go round, as long as twice its area.
pub fn twice_area(points: &[DVec3]) -> DVec3 {
    let Some(&from) = points.first() else { return DVec3::ZERO };
    points.windows(2).map(|w| (w[0] - from).cross(w[1] - from)).sum()
}

/// A closed skin of faces.
#[derive(Clone, Default, Debug)]
pub struct Solid(pub Vec<Face>);

/// The low and the high corner of these points.
pub fn bounds<'a>(points: impl Iterator<Item = &'a DVec3>) -> [DVec3; 2] {
    points.fold([DVec3::INFINITY, DVec3::NEG_INFINITY], |[l, h], &p| [l.min(p), h.max(p)])
}

fn meet(a: [DVec3; 2], b: [DVec3; 2]) -> bool {
    a[0].cmple(b[1] + WELD).all() && b[0].cmple(a[1] + WELD).all()
}

/// The planes of a solid, each with what lies before it and behind it.
struct Tree {
    normal: DVec3,
    far: f64,
    front: Option<Box<Tree>>,
    back: Option<Box<Tree>>,
}

/// What a plane makes of a face.
enum Side {
    On,
    Front,
    Back,
    Both(Option<Face>, Option<Face>),
}

fn side_of(normal: DVec3, far: f64, face: &Face) -> Side {
    let off: Vec<f64> = face.points.iter().map(|p| normal.dot(*p) - far).collect();
    let (front, back) = (off.iter().any(|&d| d > ON), off.iter().any(|&d| d < -ON));
    match (front, back) {
        (false, false) => Side::On,
        (true, false) => Side::Front,
        (false, true) => Side::Back,
        (true, true) => {
            let (mut before, mut behind) = (Vec::new(), Vec::new());
            for i in 0..off.len() {
                let j = (i + 1) % off.len();
                let (a, b) = (face.points[i], face.points[j]);
                if off[i] >= -ON {
                    before.push(a);
                }
                if off[i] <= ON {
                    behind.push(a);
                }
                if off[i] > ON && off[j] < -ON || off[i] < -ON && off[j] > ON {
                    // from the same end whichever way the edge is gone along, so that the neighbour's cut
                    // falls on the very same point
                    let (a, b, da, db) = if (a.x, a.y, a.z) < (b.x, b.y, b.z) { (a, b, off[i], off[j]) } else { (b, a, off[j], off[i]) };
                    let at = a + (b - a) * (da / (da - db));
                    before.push(at);
                    behind.push(at);
                }
            }
            let part = |points| Face::new(points, face.paint).map(|f| Face { normal: face.normal, far: face.far, ..f });
            Side::Both(part(before), part(behind))
        }
    }
}

impl Tree {
    fn of(mut faces: Vec<Face>) -> Option<Box<Tree>> {
        // of a few of the faces, the one whose plane leaves the two sides most alike and cuts least
        let step = (faces.len() / 7).max(1);
        let score = |k: usize| {
            let (normal, far) = (faces[k].normal, faces[k].far);
            let (mut front, mut back, mut both) = (0i64, 0i64, 0i64);
            for face in faces.iter().step_by((faces.len() / 60).max(1)) {
                match side_of(normal, far, face) {
                    Side::On => {}
                    Side::Front => front += 1,
                    Side::Back => back += 1,
                    Side::Both(..) => both += 1,
                }
            }
            (front - back).abs() + both * 6
        };
        let best = (0..faces.len()).step_by(step).min_by_key(|&k| score(k))?;
        let Face { normal, far, .. } = faces.swap_remove(best);
        let (mut front, mut back) = (Vec::new(), Vec::new());
        for face in faces {
            match side_of(normal, far, &face) {
                Side::On => {}
                Side::Front => front.push(face),
                Side::Back => back.push(face),
                Side::Both(a, b) => {
                    front.extend(a);
                    back.extend(b);
                }
            }
        }
        Some(Box::new(Tree { normal, far, front: Tree::of(front), back: Tree::of(back) }))
    }

    /// Put into `out` what of `face` is outside of the solid, or inside of it. A face in one of its planes
    /// is taken for before it or behind it, by whether both look the same way: `lies`. True if it is
    /// all there, and then it is still in one piece.
    fn sort(&self, face: Face, inside: bool, lies: [bool; 2], out: &mut Vec<Face>) -> bool {
        let before = |face: Face, out: &mut Vec<Face>| match &self.front {
            Some(tree) => tree.sort(face, inside, lies, out),
            None if inside => false,
            None => {
                out.push(face);
                true
            }
        };
        let behind = |face: Face, out: &mut Vec<Face>| match &self.back {
            Some(tree) => tree.sort(face, inside, lies, out),
            None if !inside => false,
            None => {
                out.push(face);
                true
            }
        };
        match side_of(self.normal, self.far, &face) {
            Side::Front => before(face, out),
            Side::Back => behind(face, out),
            Side::On => match lies[usize::from(self.normal.dot(face.normal) < 0.0)] {
                true => before(face, out),
                false => behind(face, out),
            },
            Side::Both(a, b) => {
                let from = out.len();
                let all = a.is_none_or(|a| before(a, out)) & b.is_none_or(|b| behind(b, out));
                if all {
                    out.truncate(from);
                    out.push(face);
                }
                all
            }
        }
    }
}

/// The faces of `of` that are outside of `by`, or inside of it.
fn sorted(of: &Solid, by: &Solid, inside: bool, lies: [bool; 2]) -> Vec<Face> {
    let near = bounds(by.0.iter().flat_map(|f| &f.points));
    let tree = Tree::of(by.0.clone());
    let mut out = Vec::new();
    for face in &of.0 {
        match &tree {
            Some(tree) if meet(bounds(face.points.iter()), near) => drop(tree.sort(face.clone(), inside, lies, &mut out)),
            _ if inside => {}
            _ => out.push(face.clone()),
        }
    }
    out
}

impl Solid {
    pub fn bounds(&self) -> [DVec3; 2] {
        bounds(self.0.iter().flat_map(|f| &f.points))
    }

    /// In cubic metres.
    pub fn volume(&self) -> f64 {
        self.0.iter().map(|f| f.far * f.area()).sum::<f64>() / 3.0
    }

    /// With the faces looking outwards, whichever way they were made.
    pub fn outward(self) -> Solid {
        if self.volume() < 0.0 { Solid(self.0.into_iter().map(Face::turned).collect()) } else { self }
    }

    pub fn moved(&self, by: DMat4) -> Solid {
        let mirrored = by.determinant() < 0.0;
        let faces = self.0.iter().filter_map(|f| {
            let mut points: Vec<DVec3> = f.points.iter().map(|p| by.transform_point3(*p)).collect();
            if mirrored {
                points.reverse();
            }
            Face::new(points, f.paint)
        });
        Solid(faces.collect())
    }

    pub fn join(mut self, other: Solid) -> Solid {
        if self.0.is_empty() || other.0.is_empty() || !meet(self.bounds(), other.bounds()) {
            self.0.extend(other.0);
            return self;
        }
        let mut out = sorted(&self, &other, false, [true, false]);
        out.extend(sorted(&other, &self, false, [false, false]));
        Solid(out)
    }

    pub fn cut(self, other: &Solid) -> Solid {
        crate::loading::breathe();
        if self.0.is_empty() || other.0.is_empty() || !meet(self.bounds(), other.bounds()) {
            return self;
        }
        let mut out = sorted(&self, other, false, [false, true]);
        out.extend(sorted(other, &self, true, [true, true]).into_iter().map(Face::turned));
        Solid(out)
    }

    /// What is in both.
    pub fn keep(&self, other: &Solid) -> Solid {
        if self.0.is_empty() || other.0.is_empty() || !meet(self.bounds(), other.bounds()) {
            return Solid::default();
        }
        let mut out = sorted(self, other, true, [false, true]);
        out.extend(sorted(other, self, true, [true, true]));
        Solid(out)
    }
}

/// A solid with each corner once, and every edge ending where its neighbours' do.
#[derive(Default)]
pub struct Welded {
    pub corners: Vec<DVec3>,
    /// The corners of each face, its normal, its area and its paint.
    pub faces: Vec<(Vec<u32>, DVec3, f64, u16)>,
}

impl Welded {
    pub fn new(solid: &Solid) -> Welded {
        let mut corners: Vec<DVec3> = Vec::new();
        let mut cells: HashMap<[i64; 3], Vec<u32>> = HashMap::new();
        let cell = |p: DVec3| (p / (WELD * 4.0)).floor().to_array().map(|v| v as i64);
        let mut corner = |p: DVec3| {
            let (low, high) = (cell(p - WELD), cell(p + WELD));
            for x in low[0]..=high[0] {
                for y in low[1]..=high[1] {
                    for z in low[2]..=high[2] {
                        let held = cells.get(&[x, y, z]).into_iter().flatten();
                        if let Some(&i) = held.into_iter().find(|&&i| corners[i as usize].distance(p) < WELD) {
                            return i;
                        }
                    }
                }
            }
            corners.push(p);
            cells.entry(cell(p)).or_default().push(corners.len() as u32 - 1);
            corners.len() as u32 - 1
        };
        let mut faces = Vec::new();
        for face in &solid.0 {
            let mut round: Vec<u32> = face.points.iter().map(|p| corner(*p)).collect();
            round.dedup();
            while round.len() > 1 && round.first() == round.last() {
                round.pop();
            }
            if round.len() > 2 {
                faces.push((round, face.normal, face.area(), face.paint));
            }
        }
        // a corner of one face on the edge of another becomes a corner of that one too
        let mut along: Vec<u32> = (0..corners.len() as u32).collect();
        along.sort_by(|&a, &b| corners[a as usize].x.total_cmp(&corners[b as usize].x));
        for (round, ..) in &mut faces {
            let mut fuller = Vec::with_capacity(round.len());
            for k in 0..round.len() {
                let (i, j) = (round[k], round[(k + 1) % round.len()]);
                fuller.push(i);
                let (a, b) = (corners[i as usize], corners[j as usize]);
                let (long, [low, high]) = (a.distance(b), bounds([a, b].iter()));
                let first = along.partition_point(|&c| corners[c as usize].x < low.x - WELD);
                let mut on: Vec<(f64, u32)> = along[first..]
                    .iter()
                    .take_while(|&&c| corners[c as usize].x <= high.x + WELD)
                    .filter(|&&c| c != i && c != j)
                    .filter_map(|&c| {
                        let p = corners[c as usize];
                        if p.cmplt(low - WELD).any() || p.cmpgt(high + WELD).any() {
                            return None;
                        }
                        let t = (p - a).dot(b - a) / long;
                        (t > 0.0 && t < long && p.distance(a + (b - a) * (t / long)) < WELD * 2.0).then_some((t, c))
                    })
                    .collect();
                on.sort_by(|a, b| a.0.total_cmp(&b.0));
                fuller.extend(on.iter().map(|o| o.1));
            }
            *round = fuller;
        }
        let mut welded = Welded { corners, faces };
        welded.mend();
        welded
    }

    /// Shut the slits that are left where a sliver thinner than a weld was dropped. A hole anybody could
    /// see is left open, to be told of.
    fn mend(&mut self) {
        const SEEN: f64 = 1.0e-6;
        let mut next: HashMap<u32, Vec<u32>> = HashMap::new();
        for [a, b] in self.one_sided() {
            next.entry(b).or_default().push(a);
        }
        let mut starts: Vec<u32> = next.keys().copied().collect();
        starts.sort();
        for start in starts {
            let mut round = vec![start];
            while let Some(to) = next.get_mut(&round[round.len() - 1]).and_then(Vec::pop) {
                if let Some(k) = round.iter().position(|&c| c == to) {
                    // round to where it has been: that is a whole slit
                    let slit = round.split_off(k);
                    let points: Vec<DVec3> = slit.iter().map(|&c| self.corners[c as usize]).collect();
                    let across = twice_area(&points);
                    if slit.len() > 2 && across.length() < SEEN {
                        self.faces.push((slit, across.normalize_or(DVec3::Y), across.length() * 0.5, self.faces[0].3));
                    }
                }
                round.push(to);
            }
        }
    }

    /// Each edge, as its face goes along it, that no other face goes back along.
    fn one_sided(&self) -> Vec<[u32; 2]> {
        let mut edges: HashMap<[u32; 2], i32> = HashMap::new();
        for (round, ..) in &self.faces {
            for k in 0..round.len() {
                let (a, b) = (round[k], round[(k + 1) % round.len()]);
                if a != b {
                    *edges.entry([a.min(b), a.max(b)]).or_default() += if a < b { 1 } else { -1 };
                }
            }
        }
        let mut out: Vec<[u32; 2]> =
            edges.into_iter().flat_map(|([a, b], n)| std::iter::repeat_n(if n > 0 { [a, b] } else { [b, a] }, n.unsigned_abs() as usize)).collect();
        out.sort();
        out
    }

    /// The edges with no face on their other side, by their ends: none when it is closed.
    pub fn open(&self) -> Vec<[u32; 2]> {
        self.one_sided()
    }

    /// The faces that hang together, as lists of them.
    pub fn shells(&self) -> Vec<Vec<usize>> {
        let mut up: Vec<usize> = (0..self.corners.len()).collect();
        fn root(up: &mut [usize], mut i: usize) -> usize {
            while up[i] != i {
                up[i] = up[up[i]];
                i = up[i];
            }
            i
        }
        for (round, ..) in &self.faces {
            for w in round.windows(2) {
                let (a, b) = (root(&mut up, w[0] as usize), root(&mut up, w[1] as usize));
                up[a] = b;
            }
        }
        let mut shells: std::collections::BTreeMap<usize, Vec<usize>> = Default::default();
        for (f, (round, ..)) in self.faces.iter().enumerate() {
            shells.entry(root(&mut up, round[0] as usize)).or_default().push(f);
        }
        shells.into_values().collect()
    }

    /// The normal at each corner of each face: rounded over the faces round it that are bent from it by
    /// less than `crease` degrees, the larger ones counting for more, so that what is flat stays flat.
    pub fn normals(&self, crease: f64) -> Vec<Vec<DVec3>> {
        let least = crease.to_radians().cos();
        let mut round_corner: Vec<Vec<u32>> = vec![Vec::new(); self.corners.len()];
        for (f, (round, ..)) in self.faces.iter().enumerate() {
            round.iter().for_each(|&c| round_corner[c as usize].push(f as u32));
        }
        let at = |c: u32, own: DVec3| {
            let near = round_corner[c as usize].iter().map(|&f| &self.faces[f as usize]);
            near.filter(|(_, n, ..)| n.dot(own) > least).map(|(_, n, area, _)| *n * *area).sum::<DVec3>().normalize_or(own)
        };
        self.faces.iter().map(|(round, own, ..)| round.iter().map(|&c| at(c, *own)).collect()).collect()
    }
}

/// A flat outline as triangles, by the numbers of its corners; it may have hollows, and corners in the
/// middle of a straight edge. None if it crosses itself.
pub fn triangles(points: &[DVec3], normal: DVec3) -> Option<Vec<[usize; 3]>> {
    let mut left: Vec<usize> = (0..points.len()).collect();
    let mut out = Vec::with_capacity(points.len());
    let whole = twice_area(points).length();
    let least = whole * 1.0e-9;
    let turn = |a: usize, b: usize, c: usize| (points[b] - points[a]).cross(points[c] - points[a]).dot(normal);
    while left.len() > 3 {
        let n = left.len();
        let ear = (0..n)
            .filter_map(|k| {
                let [a, b, c] = [left[(k + n - 1) % n], left[k], left[(k + 1) % n]];
                let area = turn(a, b, c);
                let clear = area > least
                    && left.iter().all(|&p| {
                        [a, b, c].contains(&p)
                            // (another corner in the same place, as where an outline touches itself)
                            || [a, b, c].iter().any(|&q| points[q].distance_squared(points[p]) < ON * ON)
                            || turn(a, b, p) < -least || turn(b, c, p) < -least || turn(c, a, p) < -least
                            // on the new edge itself it would be cut off
                            || (turn(a, b, p) < least && turn(b, c, p) > least && turn(c, a, p) > least)
                    });
                if !clear {
                    return None;
                }
                let rest: Vec<DVec3> = left.iter().filter(|&&p| p != b).map(|&p| points[p]).collect();
                let long = [(a, b), (b, c), (c, a)].map(|(p, q)| points[p].distance_squared(points[q])).into_iter().fold(0.0, f64::max);
                (twice_area(&rest).length() > least).then_some((area / long, k))
            })
            .max_by(|a, b| a.0.total_cmp(&b.0))?
            .1;
        out.push([left[(ear + n - 1) % n], left[ear], left[(ear + 1) % n]]);
        left.remove(ear);
    }
    out.push([left[0], left[1], left[2]]);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::shape::make;

    fn cube(at: DVec3, size: f64) -> Solid {
        make::cuboid(DVec3::splat(size), 0.0, 1).moved(DMat4::from_translation(at))
    }

    fn sound(solid: &Solid, volume: f64) {
        assert!((solid.volume() - volume).abs() < 1.0e-6, "{} for {volume}", solid.volume());
        assert_eq!(Welded::new(solid).open(), Vec::<[u32; 2]>::new());
    }

    #[test]
    fn joined_cut_and_kept_solids_are_closed_and_hold_what_they_should() {
        let (a, b) = (cube(DVec3::ZERO, 1.0), cube(DVec3::splat(0.5), 1.0));
        sound(&a.clone().join(b.clone()), 1.875);
        sound(&a.clone().cut(&b), 0.875);
        sound(&a.keep(&b), 0.125);
        // side by side, flush, one in the other, and apart
        sound(&a.clone().join(cube(DVec3::X, 1.0)), 2.0);
        sound(&a.clone().join(cube(DVec3::new(0.25, 0.0, 0.0), 0.5)), 1.0);
        sound(&a.clone().cut(&cube(DVec3::new(0.0, 0.5, 0.0), 0.5)), 0.875);
        sound(&a.clone().cut(&cube(DVec3::new(0.0, 0.25, 0.0), 0.5)), 0.875);
        sound(&a.clone().join(cube(DVec3::X * 3.0, 1.0)), 2.0);
        sound(&a.clone().cut(&cube(DVec3::X, 1.0)), 1.0);
        sound(&a.clone().cut(&a), 0.0);
        sound(&a.keep(&a), 1.0);
    }

    #[test]
    fn round_things_cut_through_one_another_leave_no_slits() {
        let rod = make::cylinder(0.3, 0.3, 2.0, 24, 0.0, 1).moved(DMat4::from_translation(DVec3::Y * -0.6));
        let across = rod.moved(DMat4::from_rotation_z(1.1)).moved(DMat4::from_translation(DVec3::new(0.4, 0.4, 0.07)));
        let ball = make::ball(DVec3::new(0.6, 0.5, 0.6), 24).moved(DMat4::from_translation(DVec3::Y * 0.3));
        let all = [ball.clone().cut(&rod), ball.clone().join(rod.clone()).cut(&across), ball.keep(&rod).join(across)];
        for solid in all {
            let open = Welded::new(&solid).open();
            assert!(open.is_empty() && solid.volume() > 0.01, "{} open edges of {}", open.len(), solid.0.len());
        }
    }

    #[test]
    fn an_outline_with_hollows_is_cut_into_triangles_that_cover_it() {
        let at = |p: &[[f64; 2]]| p.iter().map(|p| DVec3::new(p[0], p[1], 0.0)).collect::<Vec<_>>();
        // a U, and a triangle with corners along one edge
        for outline in [
            at(&[[0.0, 0.0], [3.0, 0.0], [3.0, 2.0], [2.0, 2.0], [2.0, 1.0], [1.0, 1.0], [1.0, 2.0], [0.0, 2.0]]),
            at(&[[0.0, 0.0], [1.0, 0.0], [2.0, 0.0], [3.0, 0.0], [0.0, 1.0]]),
        ] {
            let found = triangles(&outline, DVec3::Z).expect("does not cross itself");
            assert_eq!(found.len(), outline.len() - 2);
            let areas: Vec<f64> = found.iter().map(|t| twice_area(&t.map(|i| outline[i])).z).collect();
            assert!(areas.iter().all(|&a| a > 1.0e-6), "{areas:?}");
            assert!((areas.iter().sum::<f64>() - twice_area(&outline).z).abs() < 1.0e-9);
        }
    }
}
