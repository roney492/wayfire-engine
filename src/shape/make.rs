//! The shapes a line can name, each standing on y = 0 in the middle of x and z, but for a ball and a hoop,
//! which are round the origin, and what is given by its points, which is where they are.

use std::f64::consts::{FRAC_PI_2, TAU};

use rapier3d::glamx::{DVec2, DVec3};

use super::NONE;
use super::solid::{Face, Solid, triangles, twice_area};

type Ring = Vec<DVec3>;

/// A skin over rings of as many points each, shut at both ends, or going round to the first again.
fn skin(rings: &[Ring], closed: bool) -> Result<Solid, String> {
    let mut faces = Vec::new();
    let count = if closed { rings.len() } else { rings.len().saturating_sub(1) };
    for r in 0..count {
        let (low, high) = (&rings[r], &rings[(r + 1) % rings.len()]);
        for k in 0..low.len() {
            let next = (k + 1) % low.len();
            let quad = [low[k], low[next], high[next], high[k]];
            let flat = Face::new(quad.to_vec(), NONE).is_some_and(|f| {
                let at = f.points.clone();
                let bent = |i: usize| (at[(i + 1) % at.len()] - at[i]).cross(at[(i + 2) % at.len()] - at[i]).dot(f.normal);
                at.iter().all(|p| (f.normal.dot(*p) - f.far).abs() < 1.0e-7) && (0..at.len()).all(|i| bent(i) > -1.0e-12)
            });
            if flat {
                faces.extend(Face::new(quad.to_vec(), NONE));
            } else {
                faces.extend(Face::new(vec![quad[0], quad[1], quad[2]], NONE));
                faces.extend(Face::new(vec![quad[0], quad[2], quad[3]], NONE));
            }
        }
    }
    if !closed && let [first, .., last] = rings {
        for (ring, turned) in [(first, true), (last, false)] {
            let mut ring = ring.clone();
            if turned {
                ring.reverse();
            }
            faces.extend(lid(&ring)?);
        }
    }
    Ok(Solid(faces).outward())
}

/// A flat face over a ring of points: one if it is convex, else triangles.
fn lid(ring: &[DVec3]) -> Result<Vec<Face>, String> {
    let Some(whole) = Face::new(ring.to_vec(), NONE) else { return Ok(Vec::new()) };
    let (at, n) = (&whole.points, whole.points.len());
    let bent = |i: usize| (at[(i + 1) % n] - at[i]).cross(at[(i + 2) % n] - at[(i + 1) % n]).dot(whole.normal);
    if (0..n).all(|i| bent(i) > -1.0e-12) {
        return Ok(vec![whole]);
    }
    let found = triangles(at, whole.normal).ok_or("the outline crosses itself")?;
    Ok(found.iter().filter_map(|t| Face::new(t.map(|i| at[i]).to_vec(), NONE)).collect())
}

/// How far in from the side and up from the end each ring of a rounded edge is, and how round.
fn edge(bevel: f64, steps: usize) -> Vec<(f64, f64)> {
    if bevel <= 0.0 {
        return vec![(0.0, 0.0)];
    }
    (0..=steps).map(|k| (FRAC_PI_2 * k as f64 / steps as f64).sin_cos()).map(|(sin, cos)| (bevel * (1.0 - sin), bevel * (1.0 - cos))).collect()
}

/// An oblong with its corners rounded.
fn oblong(half: DVec2, round: f64, steps: usize) -> Vec<DVec2> {
    let mut out = Vec::new();
    for (c, corner) in [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].into_iter().enumerate() {
        let middle = DVec2::from(corner) * (half - round);
        for k in 0..=steps {
            out.push(middle + DVec2::from_angle(FRAC_PI_2 * (c as f64 + k as f64 / steps as f64)) * round);
        }
    }
    out
}

pub fn cuboid(size: DVec3, bevel: f64, steps: usize) -> Solid {
    let edge = edge(bevel, steps);
    let ring = |inset: f64, y: f64| {
        let half = DVec2::new(size.x, size.z) * 0.5 - inset;
        let points = if bevel > 0.0 { oblong(half, bevel - inset, steps) } else { [(1.0, 1.0), (-1.0, 1.0), (-1.0, -1.0), (1.0, -1.0)].map(|c| DVec2::from(c) * half).to_vec() };
        points.into_iter().map(|p| DVec3::new(p.x, y, p.y)).collect::<Ring>()
    };
    let mut rings: Vec<Ring> = edge.iter().map(|&(inset, up)| ring(inset, up)).collect();
    rings.extend(edge.iter().rev().map(|&(inset, up)| ring(inset, size.y - up)));
    skin(&rings, false).unwrap_or_default()
}

pub fn cylinder(low: f64, high: f64, tall: f64, sides: usize, bevel: f64, steps: usize) -> Solid {
    let edge = edge(bevel, steps);
    let mut outline: Vec<DVec2> = edge.iter().map(|&(inset, up)| DVec2::new((low - inset).max(0.0), up)).collect();
    outline.extend(edge.iter().rev().map(|&(inset, up)| DVec2::new((high - inset).max(0.0), tall - up)));
    turned(&outline, sides).unwrap_or_default()
}

pub fn ball(half: DVec3, sides: usize) -> Solid {
    let rows = (sides / 2).max(3);
    let outline: Vec<DVec2> = (0..=rows).map(|k| (std::f64::consts::PI * k as f64 / rows as f64).sin_cos()).map(|(sin, cos)| DVec2::new(sin, -cos)).collect();
    turned(&outline, sides).unwrap_or_default().moved(rapier3d::glamx::DMat4::from_scale(half))
}

/// Turned about +Y, as on a lathe: (radius, height) after (radius, height). One that comes back to where
/// it began is a ring with nothing in the middle.
pub fn turned(outline: &[DVec2], sides: usize) -> Result<Solid, String> {
    if let Some(p) = outline.iter().find(|p| p.x < 0.0) {
        return Err(format!("a radius of {} is less than nothing", p.x));
    }
    let closed = outline.len() > 3 && outline[0].distance(outline[outline.len() - 1]) < 1.0e-9;
    let outline = &outline[..outline.len() - usize::from(closed)];
    // shut down the middle, it must not cross itself
    let mut whole = outline.to_vec();
    if !closed {
        whole.push(DVec2::new(0.0, outline[outline.len() - 1].y));
        whole.push(DVec2::new(0.0, outline[0].y));
    }
    crosses(&whole)?;
    let ring = |p: &DVec2| (0..sides).map(|s| (TAU * s as f64 / sides as f64).sin_cos()).map(|(sin, cos)| DVec3::new(cos * p.x, p.y, sin * p.x)).collect::<Ring>();
    skin(&outline.iter().map(ring).collect::<Vec<_>>(), closed)
}

pub fn hoop(radius: f64, thick: f64, sides: usize) -> Solid {
    let few = (sides / 2).max(6);
    let outline: Vec<DVec2> = (0..=few).map(|k| DVec2::new(radius, 0.0) + DVec2::from_angle(TAU * k as f64 / few as f64) * thick).collect();
    turned(&outline, sides).unwrap_or_default()
}

/// Whether two edges of a shut outline cross, and which.
fn crosses(points: &[DVec2]) -> Result<(), String> {
    let n = points.len();
    let side = |a: DVec2, b: DVec2, p: DVec2| (b - a).perp_dot(p - a);
    for i in 0..n {
        for j in i + 1..n {
            let (a, b, c, d) = (points[i], points[(i + 1) % n], points[j], points[(j + 1) % n]);
            let least = 1.0e-10;
            let apart = |x: f64, y: f64| x > least && y < -least || x < -least && y > least;
            if apart(side(a, b, c), side(a, b, d)) && apart(side(c, d, a), side(c, d, b)) {
                return Err(format!("the outline crosses itself: the edge from point {} and the one from point {}", i + 1, j + 1));
            }
        }
    }
    Ok(())
}

/// An outline in x and y, `deep` thick along z with its middle at z = 0.
pub fn extruded(outline: &[DVec2], deep: f64, bevel: f64, steps: usize) -> Result<Solid, String> {
    crosses(outline)?;
    let n = outline.len();
    let area = twice_area(&outline.iter().map(|p| p.extend(0.0)).collect::<Vec<_>>()).z;
    if area.abs() < 1.0e-10 {
        return Err("the outline has no area".into());
    }
    let inset = |by: f64| {
        (0..n)
            .map(|k| {
                let (before, at, after) = (outline[(k + n - 1) % n], outline[k], outline[(k + 1) % n]);
                let inward = |a: DVec2, b: DVec2| (b - a).normalize_or_zero().perp() * area.signum();
                let (one, two) = (inward(before, at), inward(at, after));
                // where the two edges, each moved in, meet
                at + (one + two) * by / (1.0 + one.dot(two)).max(0.2)
            })
            .collect::<Vec<_>>()
    };
    let edge = edge(bevel, steps);
    let mut rings = Vec::new();
    let half = deep * 0.5;
    for (k, &(by, up)) in edge.iter().chain(edge.iter().rev()).enumerate() {
        let points = inset(by);
        let turned = (0..n).any(|k| (points[(k + 1) % n] - points[k]).dot(outline[(k + 1) % n] - outline[k]) < 0.0);
        if turned || crosses(&points).is_err() {
            return Err(format!("a bevel of {bevel} is too much for this outline"));
        }
        let z = if k < edge.len() { up - half } else { half - up };
        rings.push(points.iter().map(|p| p.extend(z)).collect());
    }
    skin(&rings, false)
}

/// A rod along `path`, from `low` thick (its radius) to `high`.
pub fn pipe(path: &[DVec3], low: f64, high: f64, sides: usize) -> Result<Solid, String> {
    let ways: Vec<DVec3> = path.windows(2).map(|w| (w[1] - w[0]).normalize_or_zero()).collect();
    if let Some(k) = ways.iter().position(|w| *w == DVec3::ZERO) {
        return Err(format!("points {} and {} are the same", k + 1, k + 2));
    }
    let mut out = ways[0].any_orthonormal_vector();
    let mut rings = Vec::new();
    for (k, &at) in path.iter().enumerate() {
        let (before, after) = (ways[k.max(1) - 1], ways[k.min(ways.len() - 1)]);
        let bend = (before + after).normalize_or_zero();
        if bend.dot(before) < 0.2 {
            return Err(format!("it turns back on itself at point {}", k + 1));
        }
        let up = before.cross(out);
        let radius = low + (high - low) * k as f64 / (path.len() - 1) as f64;
        let ring = (0..sides).map(|s| TAU * (s as f64 + 0.5) / sides as f64).map(|a| {
            // on both rods where they meet: along the first one to the plane between them
            let from = (out * a.cos() + up * a.sin()) * radius;
            at + from - before * (from.dot(bend) / before.dot(bend))
        });
        rings.push(ring.collect::<Ring>());
        // carried round the bend without a twist
        out = rapier3d::glamx::DQuat::from_rotation_arc(before, after) * out;
    }
    skin(&rings, false)
}

/// One section of a loft: how high, how wide and deep, how round its corners are, and how far its middle
/// is moved.
pub struct Section {
    pub y: f64,
    pub size: DVec2,
    pub round: f64,
    pub off: DVec2,
}

pub fn loft(sections: &[Section], steps: usize) -> Result<Solid, String> {
    let round = sections.iter().any(|s| s.round > 0.0);
    let rings: Vec<Ring> = sections
        .iter()
        .map(|s| {
            let points = oblong(s.size * 0.5, s.round, if round { steps } else { 1 });
            points.into_iter().map(|p| DVec3::new(p.x + s.off.x, s.y, p.y + s.off.y)).collect()
        })
        .collect();
    skin(&rings, false)
}

/// The chordwise places of a foil's corners, closest at its two edges where it curves most.
const ALONG: usize = 14;

/// A blade, a wing or a vane: sections of an aerofoil one after another out along x. Each is how far out,
/// its chord, how thick as a share of the chord, how many degrees its nose is turned up, and how high its
/// quarter chord is, which lies on the line z = 0. The nose looks to -z, so that one laid along +x and
/// turned the positive way about +y, as a rotor is, leads with it. `nose` paints that share of the chord
/// from the front, and `end` all that is further out than so far.
pub fn foil(sections: &[[f64; 5]], nose: Option<(f64, u16)>, end: Option<(f64, u16)>) -> Result<Solid, String> {
    let mut along: Vec<f64> = (0..=ALONG).map(|i| 0.5 - 0.5 * (std::f64::consts::PI * i as f64 / ALONG as f64).cos()).collect();
    if let Some((share, _)) = nose {
        // a corner where the paint stops, in place of the one nearest to it
        let near = (1..ALONG).min_by(|&a, &b| (along[a] - share).abs().total_cmp(&(along[b] - share).abs())).expect("some");
        along[near] = share.clamp(0.005, 0.995);
        along.sort_by(f64::total_cmp);
    }
    let ring = |&[x, chord, thick, twist, rise]: &[f64; 5]| {
        let (sin, cos) = twist.to_radians().sin_cos();
        let point = |s: f64, side: f64| {
            // the four-digit NACA thickness, left a few millimetres blunt behind, on a mean line bowed by 2%
            let half = 5.0 * thick * chord * (0.2969 * s.sqrt() - s * (0.1260 + s * (0.3516 - s * (0.2843 - s * 0.1015)))) + 0.002 * s;
            let (y, z) = (0.08 * chord * s * (1.0 - s) + side * half, (s - 0.25) * chord);
            DVec3::new(x, rise + y * cos - z * sin, z * cos + y * sin)
        };
        let upper = along.iter().rev().map(|&s| point(s, 1.0));
        upper.chain(along.iter().skip(1).map(|&s| point(s, -1.0))).collect::<Ring>()
    };
    if sections.iter().any(|s| s[1] <= 0.0 || s[2] <= 0.0) {
        return Err("a chord and a thickness of more than nothing are wanted".into());
    }
    let mut solid = skin(&sections.iter().map(ring).collect::<Vec<_>>(), false)?;
    let chord_at = |x: f64| {
        let k = sections.partition_point(|s| s[0] < x).clamp(1, sections.len() - 1);
        let (a, b) = (sections[k - 1], sections[k]);
        a[1] + (b[1] - a[1]) * ((x - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0)
    };
    for face in &mut solid.0 {
        let middle = face.points.iter().sum::<DVec3>() / face.points.len() as f64;
        match (end, nose) {
            (Some((from, paint)), _) if middle.x > from => face.paint = paint,
            (_, Some((share, paint))) if middle.z / chord_at(middle.x) + 0.25 < share => face.paint = paint,
            _ => {}
        }
    }
    Ok(solid)
}

/// A smooth curve through the points, with `steps` from each to the next.
pub fn smooth<const N: usize>(points: &[[f64; N]], steps: usize) -> Vec<[f64; N]> {
    let last = points.len() - 1;
    let mut out = Vec::new();
    for k in 0..last {
        let [a, b, c, d] = [k.max(1) - 1, k, k + 1, (k + 2).min(last)].map(|i| points[i]);
        for s in 0..steps {
            let t = s as f64 / steps as f64;
            out.push(std::array::from_fn(|i| {
                let (one, two) = ((c[i] - a[i]) * 0.5, (d[i] - b[i]) * 0.5);
                let (t2, t3) = (t * t, t * t * t);
                b[i] * (2.0 * t3 - 3.0 * t2 + 1.0) + one * (t3 - 2.0 * t2 + t) + c[i] * (3.0 * t2 - 2.0 * t3) + two * (t3 - t2)
            }));
        }
    }
    out.push(points[last]);
    out
}

/// An outline whose corners are rounded by the third number of each point; `open` leaves its ends alone.
pub fn rounded(points: &[[f64; 3]], open: bool, steps: usize) -> Result<Vec<DVec2>, String> {
    let n = points.len();
    let at = |k: usize| DVec2::new(points[k % n][0], points[k % n][1]);
    let mut out = Vec::new();
    for k in 0..n {
        let (radius, here) = (points[k][2], at(k));
        if radius <= 0.0 || open && (k == 0 || k == n - 1) {
            out.push(here);
            continue;
        }
        let (to, from) = (at(k + n - 1) - here, at(k + 1) - here);
        let (one, two) = (to.normalize_or_zero(), from.normalize_or_zero());
        let half = one.angle_to(two).abs() * 0.5;
        // how far from the corner the round begins
        let back = radius / half.tan().max(1.0e-9);
        if back > to.length() * 0.5 + 1.0e-9 || back > from.length() * 0.5 + 1.0e-9 {
            // (its half of each edge is all a corner has)
            return Err(format!("a round of {radius} at point {} is more than half of an edge there", k + 1));
        }
        if half.cos() < 1.0e-6 {
            out.push(here);
            continue;
        }
        let middle = here + (one + two).normalize_or_zero() * (radius / half.sin());
        let (start, end) = (here + one * back - middle, here + two * back - middle);
        let sweep = start.angle_to(end);
        out.extend((0..=steps).map(|s| middle + DVec2::from_angle(sweep * s as f64 / steps as f64).rotate(start)));
    }
    Ok(out)
}
