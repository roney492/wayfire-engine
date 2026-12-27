//! What a model comes to, and what is wrong with it, in words.

use rapier3d::glamx::{DMat4, DVec3};
use rapier3d::parry;
use rapier3d::prelude::{Pose, TriMesh};

use super::solid::{Face, Solid, Welded, triangles, twice_area};
use super::{Model, Paint};

/// Nearer than this, two things touch.
const TOUCH: f64 = 0.0005;
/// What opens hangs in a gap, so that it does not scrape.
const HANGS: f64 = 0.02;

/// Something that hangs together, of one part.
struct Shell {
    piece: usize,
    solid: Solid,
    mesh: Option<TriMesh>,
    bounds: [DVec3; 2],
}

pub struct Found {
    /// The whole report.
    pub told: String,
    pub wrong: usize,
}

fn at(p: DVec3) -> String {
    format!("{:.3} {:.3} {:.3}", p.x, p.y, p.z)
}

fn size(b: [DVec3; 2]) -> String {
    let s = b[1] - b[0];
    format!("{:.3} x {:.3} x {:.3} m", s.x, s.y, s.z)
}

fn mesh_of(welded: &Welded, faces: &[usize]) -> Option<TriMesh> {
    let corners = welded.corners.iter().map(|p| p.as_vec3()).collect();
    let mut found = Vec::new();
    for &f in faces {
        let (round, normal, ..) = &welded.faces[f];
        let points: Vec<DVec3> = round.iter().map(|&c| welded.corners[c as usize]).collect();
        found.extend(triangles(&points, *normal).into_iter().flatten().map(|t| t.map(|i| round[i])));
    }
    TriMesh::new(corners, found).ok()
}

/// How much of two faces in one plane lies over one another, in square metres.
fn shared(a: &Face, b: &Face) -> f64 {
    let mut left = a.points.clone();
    for k in 0..b.points.len() {
        let (from, to) = (b.points[k], b.points[(k + 1) % b.points.len()]);
        let inward = b.normal.cross(to - from).normalize_or_zero();
        let off: Vec<f64> = left.iter().map(|p| (*p - from).dot(inward)).collect();
        let mut kept = Vec::new();
        for i in 0..left.len() {
            let j = (i + 1) % left.len();
            if off[i] >= 0.0 {
                kept.push(left[i]);
            }
            if (off[i] > 0.0) != (off[j] > 0.0) && off[i] != off[j] {
                kept.push(left[i] + (left[j] - left[i]) * (off[i] / (off[i] - off[j])));
            }
        }
        left = kept;
        if left.len() < 3 {
            return 0.0;
        }
    }
    twice_area(&left).length() * 0.5
}

pub fn check(model: &Model, name: &str) -> Found {
    let (mut told, mut wrongs, mut notes) = (String::new(), Vec::new(), Vec::new());
    let mut shells: Vec<Shell> = Vec::new();
    let mut whole = [DVec3::INFINITY, DVec3::NEG_INFINITY];
    let mut all = 0;
    for (n, piece) in model.pieces.iter().enumerate() {
        let welded = Welded::new(&piece.solid);
        let (bounds, open) = (piece.solid.bounds(), welded.open());
        whole = [whole[0].min(bounds[0]), whole[1].max(bounds[1])];
        let count: usize = welded.faces.iter().map(|f| f.0.len() - 2).sum();
        all += count;
        let mut line = format!("part {}: {count} triangles, {}, from {} to {}", piece.name, size(bounds), at(bounds[0]), at(bounds[1]));
        line += &format!(", {:.0} cm3, ", piece.solid.volume() * 1.0e6);
        line += &if open.is_empty() { "watertight".into() } else { format!("OPEN at {} edges", open.len()) };
        if let Some((_, [from, to])) = piece.turns {
            line += &format!(", turns {from} to {to} degrees about {}", at(piece.pivot));
        }
        told += &(line + "\n");
        if let Some([a, _]) = open.first() {
            wrongs.push(format!("line {}: part {} is not watertight: {} open edges, one at {}", piece.line, piece.name, open.len(), at(welded.corners[*a as usize])));
        }
        for shell in welded.shells() {
            let faces = shell.iter().filter_map(|&f| {
                let (round, _, _, paint) = &welded.faces[f];
                Face::new(round.iter().map(|&c| welded.corners[c as usize]).collect(), *paint)
            });
            let solid = Solid(faces.collect());
            // a skin that looks inwards is a hollow of the part, and no thing by itself
            if solid.volume() > 0.0 {
                shells.push(Shell { piece: n, bounds: solid.bounds(), mesh: mesh_of(&welded, &shell), solid });
            }
        }
    }
    let ground = whole[0].y;
    // what touches what, from what stands on the ground up
    let apart = |a: &Shell, b: &Shell| -> f64 {
        let gap = (a.bounds[0] - b.bounds[1]).max(b.bounds[0] - a.bounds[1]).max(DVec3::ZERO).length();
        if gap > 0.5 {
            return gap;
        }
        let (Some(one), Some(two)) = (&a.mesh, &b.mesh) else { return gap };
        parry::query::distance(&Pose::IDENTITY, one, &Pose::IDENTITY, two).map_or(gap, |d| f64::from(d.distance))
    };
    let (mut stands, mut near) = (vec![false; shells.len()], vec![(f64::MAX, 0usize); shells.len()]);
    let mut todo: Vec<usize> = (0..shells.len()).filter(|&i| shells[i].bounds[0].y < ground + TOUCH).collect();
    todo.iter().for_each(|&i| stands[i] = true);
    while let Some(i) = todo.pop() {
        for j in 0..shells.len() {
            if stands[j] {
                continue;
            }
            let far = apart(&shells[i], &shells[j]);
            let hangs = shells[i].piece != shells[j].piece && [i, j].iter().any(|&k| model.pieces[shells[k].piece].turns.is_some());
            // one wholly in the other touches none of its skin
            if far <= if hangs { HANGS } else { TOUCH } || shells[i].solid.keep(&shells[j].solid).volume() > 1.0e-10 {
                stands[j] = true;
                todo.push(j);
            } else if far < near[j].0 {
                near[j] = (far, i);
            }
        }
    }
    let name_of = |s: &Shell| model.pieces[s.piece].name.as_str();
    for (i, shell) in shells.iter().enumerate().filter(|(i, _)| !stands[*i]) {
        let (far, by) = near[i];
        let piece = &model.pieces[shell.piece];
        let what = if shells.iter().filter(|s| s.piece == shell.piece).count() > 1 { "a piece of part" } else { "part" };
        wrongs.push(format!(
            "line {}: {what} {} floats, from {} to {}: it is {:.1} cm from {}, the nearest that stands on something",
            piece.line, piece.name, at(shell.bounds[0]), at(shell.bounds[1]), far * 100.0, name_of(&shells[by])
        ));
    }
    for a in 0..model.pieces.len() {
        for b in a + 1..model.pieces.len() {
            let (one, two) = (&model.pieces[a], &model.pieces[b]);
            let both = one.solid.keep(&two.solid);
            let volume = both.volume();
            let small = one.solid.volume().min(two.solid.volume());
            if volume > small * 0.97 {
                let (inner, outer) = if one.solid.volume() < two.solid.volume() { (one, two) } else { (two, one) };
                wrongs.push(format!("line {}: part {} is all inside of {}", inner.line, inner.name, outer.name));
            } else if volume > 1.0e-8 {
                notes.push(format!("{} and {} share {:.1} cm3", one.name, two.name, volume * 1.0e6));
            }
            // two paints in one place flicker as the eye moves
            let look = |p: u16| -> &Paint { &model.paints[p as usize] };
            let mut flicker = (0.0, DVec3::ZERO);
            for f in &one.solid.0 {
                for g in two.solid.0.iter().filter(|g| g.normal.dot(f.normal) > 0.99999 && (g.far - f.far).abs() < 0.0002) {
                    let alike = look(f.paint).color == look(g.paint).color && look(f.paint).stuff() == look(g.paint).stuff();
                    let area = if alike { 0.0 } else { shared(f, g) };
                    if area > 0.0 {
                        flicker = (flicker.0 + area, f.points[0]);
                    }
                }
            }
            if flicker.0 > 1.0e-6 {
                wrongs.push(format!(
                    "line {}: {} and {} have faces in one place ({:.1} cm2, by {}), which will flicker: move one of them by 1 mm or more",
                    two.line, one.name, two.name, flicker.0 * 1.0e4, at(flicker.1)
                ));
            }
        }
    }
    // what turns, turned: it should come clear of the rest, not go through it
    for (n, piece) in model.pieces.iter().enumerate() {
        let Some((axis, range)) = piece.turns else { continue };
        for degrees in [range[0] * 0.5, range[0], range[1] * 0.5, range[1]].into_iter().filter(|d| *d != 0.0) {
            let turn = DMat4::from_translation(piece.pivot) * DMat4::from_axis_angle(axis, degrees.to_radians()) * DMat4::from_translation(-piece.pivot);
            let turned = piece.solid.moved(turn);
            let through = model.pieces.iter().enumerate().filter(|(k, _)| *k != n).map(|(_, other)| {
                (turned.keep(&other.solid).volume() - piece.solid.keep(&other.solid).volume(), other)
            });
            if let Some((volume, other)) = through.max_by(|a, b| a.0.total_cmp(&b.0)).filter(|t| t.0 > 1.0e-6) {
                wrongs.push(format!("line {}: turned {degrees} degrees, {} goes through {} ({:.0} cm3)", piece.line, piece.name, other.name, volume * 1.0e6));
                break;
            }
        }
    }
    for (k, paint) in model.paints.iter().enumerate() {
        if model.pieces.iter().all(|p| p.solid.0.iter().all(|f| f.paint as usize != k)) {
            notes.push(format!("nothing shows the paint {}", paint.name));
        }
    }
    let wrong = wrongs.len();
    let mut out = format!("shape {name}: {} parts, {all} triangles, {}, standing at y {ground:.3}\n{told}", model.pieces.len(), size(whole));
    notes.iter().for_each(|n| out += &format!("note: {n}\n"));
    wrongs.iter().for_each(|w| out += &format!("wrong: {w}\n"));
    out += &if wrong == 0 { "ok\n".into() } else { format!("{wrong} wrong\n") };
    Found { told: out, wrong }
}
