//! `--shape FILE.shape [--picture OUT.png] [--glb OUT.glb] [--open SHARE]`: read a model, say what it
//! comes to and what is wrong with it, and draw it from four sides, with no game and no window.

use std::path::{Path, PathBuf};

use image::RgbaImage;
use rapier3d::glamx::{Mat4, Quat, Vec3};

use super::{Model, check, glb};
use crate::{Mesh, Renderer, World};

pub const USAGE: &str = "--shape FILE.shape [--picture OUT.png] [--glb OUT.glb] [--open 0..1]";
/// One of the four pictures, in pixels.
const VIEW: [u32; 2] = [640, 480];

/// From the front, from its left (+X), from above, and from a corner: which way the eye is from it.
const EYES: [Vec3; 4] = [Vec3::new(0.0, 0.06, 1.0), Vec3::new(1.0, 0.06, 0.0), Vec3::new(0.0, 1.0, 0.12), Vec3::new(0.75, 0.55, 1.0)];

/// The four views in one picture: front and left side over top and corner. What turns is drawn turned
/// by `open` of its way.
fn picture(path: &Path, open: f32) -> Result<RgbaImage, String> {
    let model = Model::load(path)?;
    let mut world = World::new();
    let (mut low, mut high) = (Vec3::INFINITY, Vec3::NEG_INFINITY);
    let parts = world.add_shape(path)?;
    for (n, part) in parts.iter().enumerate() {
        let turns = model.pieces.iter().find(|p| p.name == part.name).and_then(|p| p.turns);
        let turn = turns.map_or(Quat::IDENTITY, |(axis, [from, to])| {
            let whole = if to > -from { to } else { from };
            Quat::from_axis_angle(axis.as_vec3(), (whole as f32).to_radians() * open)
        });
        let at = Mat4::from_rotation_translation(turn, part.at.translation);
        for v in &world.mesh(part.mesh).vertices {
            let p = at.transform_point3(Vec3::from_array(v.pos));
            (low, high) = (low.min(p), high.max(p));
        }
        world.add_static(&format!("{} {n}", part.name), part.mesh, at, None);
    }
    let (middle, reach) = ((low + high) * 0.5, (high - low).length() * 0.5);
    // it stands on a floor, for its shadow to show what stands and what floats
    let floor = world.add_mesh(Mesh::cuboid(Vec3::new(reach * 12.0, 0.01, reach * 12.0), [0.13, 0.135, 0.14]));
    let under = Mat4::from_translation(Vec3::new(middle.x, low.y - 0.0105, middle.z));
    world.add_static("floor", floor, under, None);
    // a clear morning, so that colours look as they do in a game
    world.hour = Some(9.5);
    let mut renderer = Renderer::offscreen();
    let mut whole = RgbaImage::new(VIEW[0] * 2, VIEW[1] * 2);
    for (k, eye) in EYES.into_iter().enumerate() {
        // the view takes in 60 degrees from top to bottom
        world.camera.fixed = Some((middle + eye.normalize() * reach * 1.8, middle));
        let frame = renderer.capture(&world, VIEW[0], VIEW[1]);
        let view = RgbaImage::from_raw(VIEW[0], VIEW[1], frame.rgba).ok_or("no picture came back")?;
        let (x, y) = (k as u32 % 2 * VIEW[0], k as u32 / 2 * VIEW[1]);
        image::imageops::replace(&mut whole, &view, i64::from(x), i64::from(y));
    }
    Ok(whole)
}

/// 0 if it is all right, 1 if something is wrong with the model, 2 if it cannot be read or written.
pub fn run(args: &[String]) -> i32 {
    let done = || -> Result<usize, String> {
        let (path, rest) = args.split_first().ok_or(USAGE)?;
        let (mut shown, mut out, mut open) = (None::<PathBuf>, None::<PathBuf>, 0.0f32);
        let mut rest = rest.iter();
        while let Some(flag) = rest.next() {
            let value = rest.next().ok_or(USAGE)?;
            match flag.as_str() {
                "--picture" => shown = Some(value.into()),
                "--glb" => out = Some(value.into()),
                "--open" => open = value.parse().map_err(|_| USAGE)?,
                _ => return Err(USAGE.into()),
            }
        }
        let path = Path::new(path);
        let model = Model::load(path)?;
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let found = std::thread::scope(|s| {
            // cut plane by plane, as it was made
            let work = std::thread::Builder::new().stack_size(256 << 20).spawn_scoped(s, || check::check(&model, &name));
            work.ok().and_then(|w| w.join().ok())
        });
        let found = found.ok_or("it cannot be checked (a fault of the engine)")?;
        print!("{}", found.told);
        if let Some(to) = out {
            glb::write(&model, &to)?;
            println!("wrote {}", to.display());
        }
        if let Some(to) = shown {
            picture(path, open)?.save(&to).map_err(|e| format!("{}: {e}", to.display()))?;
            println!("wrote {}: the front and its left side (+X), from above and from a corner", to.display());
        }
        Ok(found.wrong)
    };
    match done() {
        Ok(wrong) => i32::from(wrong > 0),
        Err(e) => {
            eprintln!("{e}");
            2
        }
    }
}
