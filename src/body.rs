//! A skinned character's body as the script watcher measures it: a capsule round what each bone
//! pulls, fitted as the skin is loaded, says where to look; the posed skin itself says whether one
//! part is in another.

use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::parry::query::ClosestPoints;
use rapier3d::parry::query::details::closest_points_segment_segment;
use rapier3d::parry::shape::Segment;
use rapier3d::prelude::Pose;

use crate::{Bone, Mesh, Vertex};

/// What a part is, by its bone's name. The first three are warned of when they go into something.
#[derive(Clone, Copy, PartialEq, Debug)]
pub(crate) enum Kind {
    Hand,
    Forearm,
    Head,
    Other,
}

#[derive(Clone)]
pub(crate) struct Part {
    /// The bone that carries it, as `set_bones` counts them.
    pub bone: usize,
    pub name: String,
    pub kind: Kind,
    /// The part this one hangs from: that of the nearest bone above that has one.
    pub joined: Option<usize>,
    /// The capsule's ends and radius, in the mesh's own space; `a` is the end nearer the joint.
    pub a: Vec3,
    pub b: Vec3,
    pub radius: f32,
    /// The vertices it pulls.
    pub vertices: Vec<u32>,
}

/// A bone whose skin, with that of every bone past it, stays this near it (as a share of the
/// model's size) is taken with the bone above: fingers with the hand, toes with the foot.
const SMALL: f32 = 0.07;
/// The share of a bone's vertices within the radius of its capsule.
const WITHIN: f32 = 0.6;
/// The most points of a part that are asked whether they are inside another.
const ASKED: usize = 16;

/// One capsule for each bone that pulls enough skin. `pulls` are the four bones that pull each
/// vertex of `rest`, and how hard.
pub(crate) fn fit(bones: &[Bone], rest: &[Vertex], pulls: &[([usize; 4], [f32; 4])]) -> Vec<Part> {
    // the bone that pulls each vertex hardest
    let strongest: Vec<usize> = pulls
        .iter()
        .map(|(by, weights)| by[(1..4).fold(0, |best, k| if weights[k] > weights[best] { k } else { best })])
        .collect();
    let mut reach = vec![0.0f32; bones.len()];
    let (mut low, mut high) = (Vec3::MAX, Vec3::MIN);
    for (v, &bone) in rest.iter().zip(&strongest) {
        let at = Vec3::from_array(v.pos);
        (low, high) = (low.min(at), high.max(at));
        let mut bone = Some(bone);
        while let Some(b) = bone {
            reach[b] = reach[b].max(at.distance(bones[b].rest));
            bone = bones[b].parent;
        }
    }
    let small = (high - low).max_element() * SMALL;
    // whose capsule each bone's skin goes into; a parent comes before its children
    let mut owner: Vec<usize> = (0..bones.len()).collect();
    for (b, bone) in bones.iter().enumerate() {
        if let Some(above) = bone.parent
            && (owner[above] != above || reach[b] < small)
        {
            owner[b] = owner[above];
        }
    }
    let mut pulled = vec![Vec::new(); bones.len()];
    for (i, &bone) in strongest.iter().enumerate().take(rest.len()) {
        pulled[owner[bone]].push(i as u32);
    }
    let mut parts: Vec<Part> = Vec::new();
    let mut part_of = vec![None; bones.len()];
    for (b, vertices) in pulled.iter().enumerate() {
        if vertices.len() < 8 {
            continue;
        }
        let points: Vec<Vec3> = vertices.iter().map(|&i| Vec3::from_array(rest[i as usize].pos)).collect();
        let mut above = bones[b].parent;
        while let Some(up) = above
            && part_of[up].is_none()
        {
            above = bones[up].parent;
        }
        // "mixamorig:LeftHand" is told as "LeftHand"
        let name = bones[b].name.rsplit(':').next().unwrap_or_default();
        let lower = name.to_lowercase();
        let has = |words: &[&str]| words.iter().any(|w| lower.contains(w));
        // ponytail: by the names rigs use; a model that names them otherwise is only ever run into
        let kind = if has(&["forearm", "lowerarm", "lower_arm"]) {
            Kind::Forearm
        } else if has(&["hand"]) {
            Kind::Hand
        } else if has(&["head"]) {
            Kind::Head
        } else {
            Kind::Other
        };
        let (mut from, mut to, radius) = capsule(&points);
        if to.distance(bones[b].rest) < from.distance(bones[b].rest) {
            (from, to) = (to, from);
        }
        let joined = above.and_then(|up| part_of[up]);
        part_of[b] = Some(parts.len());
        parts.push(Part { bone: b, name: name.into(), kind, joined, a: from, b: to, radius, vertices: vertices.clone() });
    }
    parts
}

/// The capsule that lies the longest way through the points and holds most of them.
pub(crate) fn capsule(points: &[Vec3]) -> (Vec3, Vec3, f32) {
    let middle = points.iter().sum::<Vec3>() / points.len() as f32;
    let farthest = points.iter().map(|&p| p - middle).max_by(|a, b| a.length_squared().total_cmp(&b.length_squared()));
    let mut axis = farthest.unwrap_or(Vec3::Y).normalize_or(Vec3::Y);
    for _ in 0..16 {
        axis = points.iter().map(|&p| (p - middle) * (p - middle).dot(axis)).sum::<Vec3>().normalize_or(axis);
    }
    let ranked = |mut of: Vec<f32>| {
        of.sort_by(f32::total_cmp);
        move |share: f32| of[((of.len() - 1) as f32 * share) as usize]
    };
    let along = ranked(points.iter().map(|&p| (p - middle).dot(axis)).collect());
    let out = ranked(points.iter().map(|&p| (p - middle).reject_from_normalized(axis).length()).collect());
    let radius = out(WITHIN);
    // the round ends reach as far as the skin does, past what strays
    let (mut from, mut to) = (along(0.02) + radius, along(0.98) - radius);
    if from > to {
        from = (from + to) * 0.5;
        to = from;
    }
    (middle + axis * from, middle + axis * to, radius)
}

/// Where these vertices of a skinned mesh are, bent by `bones` as the card bends them and drawn at
/// `model`. With no bones, as the mesh was made.
pub(crate) fn bent(mesh: &Mesh, vertices: impl Iterator<Item = u32>, model: Mat4, bones: &[Mat4]) -> Vec<Vec3> {
    vertices
        .map(|i| {
            let (vertex, pull) = (&mesh.vertices[i as usize], &mesh.pulled[i as usize]);
            let mut by = Mat4::ZERO;
            for (&bone, &weight) in pull.bones.iter().zip(&pull.weights) {
                by += *bones.get(bone as usize).unwrap_or(&Mat4::IDENTITY) * weight;
            }
            (model * by).transform_point3(Vec3::from_array(vertex.pos))
        })
        .collect()
}

/// Which vertices are of the limb that ends in part `i`, and so are not the body it may be in: the
/// part, what hangs from it, and up an arm as far as the shoulder, or a head's neck.
pub(crate) fn limb(parts: &[Part], i: usize, vertices: usize) -> Vec<bool> {
    let mut of = vec![false; vertices];
    let up = match parts[i].kind {
        Kind::Hand => 2,
        Kind::Forearm | Kind::Head => 1,
        Kind::Other => 0,
    };
    let above: Vec<usize> = std::iter::successors(Some(i), |&k| parts[k].joined).take(up + 1).collect();
    for (k, part) in parts.iter().enumerate() {
        let hangs = std::iter::successors(Some(k), |&k| parts[k].joined).any(|k| k == i);
        if hangs || above.contains(&k) {
            for &v in &part.vertices {
                of[v as usize] = true;
            }
        }
    }
    of
}

/// How deep `points` of one part are in a skin: the triangles of `skin`, whose corners are at `at`,
/// less those with a corner `left_out`. Only points near the axis of the capsule `near` are asked.
/// It is the third deepest point inside, so that one stray vertex says nothing, and each is as deep
/// as it is far from the nearest vertex. None if that is not more than `least`.
pub(crate) fn deep(points: &[Vec3], near: (Vec3, Vec3, f32), at: &[Vec3], skin: &[u32], left_out: &[bool], least: f32) -> f32 {
    let (from, to, radius) = near;
    let off = |p: Vec3| {
        let along = ((p - from).dot(to - from) / (to - from).length_squared().max(1e-9)).clamp(0.0, 1.0);
        p.distance(from.lerp(to, along))
    };
    let mut asked: Vec<(f32, Vec3)> = points.iter().map(|&p| (off(p), p)).filter(|&(d, _)| d < radius + 0.03).collect();
    if asked.len() < 3 {
        return 0.0;
    }
    asked.sort_by(|a, b| a.0.total_cmp(&b.0));
    let left = |v: u32| left_out.get(v as usize).copied().unwrap_or(false);
    let kept: Vec<Vec3> = at.iter().enumerate().filter(|&(v, _)| !left(v as u32)).map(|(_, &v)| v).collect();
    // how deep each would be if inside, which is far quicker to find than whether it is
    let depth = |p: Vec3| {
        let mut nearest = f32::MAX;
        for v in &kept {
            let far = v.distance_squared(p);
            if far < nearest {
                nearest = far;
                // no deeper than what is asked for, however near the rest are
                if far.sqrt() <= least {
                    return None;
                }
            }
        }
        Some((nearest.sqrt(), p))
    };
    let mut by_depth: Vec<(f32, Vec3)> = asked.iter().take(ASKED).filter_map(|&(_, p)| depth(p)).collect();
    if by_depth.len() < 3 {
        return 0.0;
    }
    by_depth.sort_by(|a, b| b.0.total_cmp(&a.0));
    let faces: Vec<[Vec3; 3]> = skin
        .chunks_exact(3)
        .filter(|face| !face.iter().any(|&v| left(v)))
        .map(|face| [face[0], face[1], face[2]].map(|v| at[v as usize]))
        .collect();
    let mut inside = 0;
    for (asked, &(depth, p)) in by_depth.iter().enumerate() {
        // three can no longer be found
        if inside + by_depth.len() - asked < 3 {
            break;
        }
        // how many times the skin is wound round the point: about once inside it, not at all outside
        let mut turn = 0.0;
        for face in &faces {
            let [a, b, c] = face.map(|v| v - p);
            let (la, lb, lc) = (a.length(), b.length(), c.length());
            turn += 2.0 * a.dot(b.cross(c)).atan2(la * lb * lc + a.dot(b) * lc + b.dot(c) * la + c.dot(a) * lb);
        }
        if f32::abs(turn) > std::f32::consts::TAU {
            inside += 1;
            if inside == 3 {
                return depth;
            }
        }
    }
    0.0
}

/// How far two capsules, each two ends and a radius, are into each other.
pub(crate) fn overlap(one: (Vec3, Vec3, f32), other: (Vec3, Vec3, f32)) -> f32 {
    // by their axes: parry's contact of two capsules finds nothing when the axes cross
    let (axis, along) = (Segment::new(one.0, one.1), Segment::new(other.0, other.1));
    match closest_points_segment_segment(&Pose::IDENTITY, &axis, &along, f32::MAX) {
        ClosestPoints::WithinMargin(p, q) => (one.2 + other.2 - p.distance(q)).max(0.0),
        _ => 0.0,
    }
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    /// A rig's skin: its vertices, what pulls each, and its triangles.
    #[derive(Default)]
    pub(crate) struct Rigged {
        pub rest: Vec<Vertex>,
        pub pulls: Vec<([usize; 4], [f32; 4])>,
        pub faces: Vec<u32>,
    }

    /// A skin round the line from `from` to `to`, all pulled by one bone.
    pub(crate) fn tube(rig: &mut Rigged, bone: usize, from: Vec3, to: Vec3, radius: f32) {
        const ROUND: u32 = 16;
        const RINGS: u32 = 24;
        let (u, v) = (to - from).normalize().any_orthonormal_pair();
        let first = rig.rest.len() as u32;
        for ring in 0..=RINGS {
            for k in 0..ROUND {
                let turn = k as f32 * std::f32::consts::TAU / ROUND as f32;
                let out = u * turn.cos() + v * turn.sin();
                let at = from.lerp(to, ring as f32 / RINGS as f32) + out * radius;
                rig.rest.push(Vertex { pos: at.to_array(), normal: out.to_array(), color: [1.0; 3], uv: [0.0; 2] });
                rig.pulls.push(([bone, 0, 0, 0], [1.0, 0.0, 0.0, 0.0]));
                if ring < RINGS {
                    let at = |ring: u32, k: u32| first + ring * ROUND + k % ROUND;
                    rig.faces.extend([at(ring, k), at(ring, k + 1), at(ring + 1, k)]);
                    rig.faces.extend([at(ring, k + 1), at(ring + 1, k + 1), at(ring + 1, k)]);
                }
            }
        }
    }

    /// A trunk and a left arm held straight out to the side, with a finger on the hand. The joints
    /// of the arm are at x 0.16, 0.46 and 0.74, all 1.4 up.
    pub(crate) fn rig() -> (Vec<Bone>, Rigged) {
        let out = |x| Vec3::new(x, 1.4, 0.0);
        let bone = |name: &str, parent, rest| Bone { name: name.into(), parent, rest };
        let bones = vec![
            bone("rig:Spine", None, Vec3::new(0.0, 0.9, 0.0)),
            bone("rig:LeftArm", Some(0), out(0.16)),
            bone("rig:LeftForeArm", Some(1), out(0.46)),
            bone("rig:LeftHand", Some(2), out(0.74)),
            bone("rig:LeftHandIndex1", Some(3), out(0.87)),
        ];
        let mut skin = Rigged::default();
        tube(&mut skin, 0, Vec3::new(0.0, 0.9, 0.0), Vec3::new(0.0, 1.5, 0.0), 0.12);
        tube(&mut skin, 1, out(0.16), out(0.46), 0.05);
        tube(&mut skin, 2, out(0.46), out(0.74), 0.04);
        tube(&mut skin, 3, out(0.74), out(0.87), 0.035);
        tube(&mut skin, 4, out(0.87), out(0.92), 0.01);
        (bones, skin)
    }

    #[test]
    fn a_capsule_is_fitted_to_each_bone_and_fingers_go_with_the_hand() {
        let (bones, skin) = rig();
        let parts = fit(&bones, &skin.rest, &skin.pulls);
        let names: Vec<&str> = parts.iter().map(|p| p.name.as_str()).collect();
        assert_eq!(names, ["Spine", "LeftArm", "LeftForeArm", "LeftHand"]);
        let kinds: Vec<Kind> = parts.iter().map(|p| p.kind).collect();
        assert_eq!(kinds, [Kind::Other, Kind::Other, Kind::Forearm, Kind::Hand]);
        assert_eq!(parts.iter().map(|p| p.joined).collect::<Vec<_>>(), [None, Some(0), Some(1), Some(2)]);
        let forearm = &parts[2];
        assert!((forearm.radius - 0.04).abs() < 0.002, "{}", forearm.radius);
        let (low, high) = (forearm.a.x.min(forearm.b.x), forearm.a.x.max(forearm.b.x));
        assert!((low - 0.50).abs() < 0.01 && (high - 0.70).abs() < 0.01, "{low} {high}");
        assert!(forearm.a.x < forearm.b.x, "from the joint out");
        // the arm is not the body it may be in: from the hand that is up to the shoulder's end
        let hand = limb(&parts, 3, skin.rest.len());
        let taken: Vec<bool> = parts.iter().map(|p| hand[p.vertices[0] as usize]).collect();
        assert_eq!(taken, [false, true, true, true]);
    }

    #[test]
    fn what_is_inside_a_skin_is_as_deep_as_it_is_under_it() {
        let (bones, skin) = rig();
        let trunk = fit(&bones, &skin.rest, &skin.pulls)[0].vertices.len() as u32;
        let at: Vec<Vec3> = skin.rest.iter().map(|v| Vec3::from_array(v.pos)).collect();
        let faces: Vec<u32> = skin.faces.iter().copied().filter(|&v| v < trunk).collect();
        let near = (Vec3::new(0.0, 0.9, 0.0), Vec3::new(0.0, 1.5, 0.0), 0.12);
        // three points so far from the middle of a trunk 0.12 thick
        let points = |x: f32| [1.18, 1.2, 1.22].map(|y| Vec3::new(x, y, 0.0));
        let found = deep(&points(0.06), near, &at[..trunk as usize], &faces, &[], 0.0);
        assert!((found - 0.06).abs() < 0.015, "{found}");
        assert_eq!(deep(&points(0.14), near, &at[..trunk as usize], &faces, &[], 0.0), 0.0);
    }

    #[test]
    fn capsules_that_cross_are_the_sum_of_their_radii_into_each_other() {
        let one = (Vec3::new(-1.0, 0.0, 0.0), Vec3::X, 0.1);
        let other = |y| (Vec3::new(0.0, y, -1.0), Vec3::new(0.0, y, 1.0), 0.05);
        assert!((overlap(one, other(0.0)) - 0.15).abs() < 1e-3, "{}", overlap(one, other(0.0)));
        assert!((overlap(one, other(0.1)) - 0.05).abs() < 1e-3, "{}", overlap(one, other(0.1)));
        assert_eq!(overlap(one, other(0.2)), 0.0);
    }
}
