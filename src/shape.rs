//! Models written as text: a `.shape` file says what a thing is made of, and `load_parts` and
//! `load_model` read it as they read a glTF file. The language is in `docs/SHAPES.md`, `shape/read.rs`
//! reads it, `shape/make.rs` makes the plain shapes and `shape/solid.rs` joins and cuts them;
//! `shape/check.rs` says what is wrong with a model, `shape/glb.rs` writes it as a file for others, and
//! `shape/tool.rs` is `--shape`.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use rapier3d::glamx::DVec3;
use rapier3d::prelude::Pose;

use crate::{Mesh, Part, Surface, Vertex, World};

mod check;
mod glb;
pub(crate) mod make;
mod read;
pub(crate) mod solid;
pub(crate) mod tool;

use solid::{Solid, Welded, triangles};

/// The paint of a face that has not been given one yet.
pub(crate) const NONE: u16 = u16::MAX;
/// Steps of the world between one look at the files and the next.
const LOOKS: u64 = 30;

#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Paint {
    name: String,
    /// As the light it gives back.
    color: [f32; 3],
    rough: f32,
    metal: f32,
    glow: [f32; 3],
    picture: Option<PathBuf>,
    /// Metres from one end of its picture to the other.
    every: f64,
    relief: Option<PathBuf>,
    /// How rough and how much of a metal it is from place to place, as a share of what it says for all of it.
    shine: Option<PathBuf>,
    /// Its picture lies on its side.
    across: bool,
    /// Its picture has a quarter for each way a face can look: the sides and the front and back above, the
    /// underside and the top below. Each is `every` metres across with the model's origin in its middle.
    sheet: bool,
}

impl Paint {
    /// Whether a mesh's own colours are not enough for it.
    fn shines(&self) -> bool {
        self.picture.is_some() || self.relief.is_some() || self.shine.is_some() || self.metal > 0.0 || self.rough != 0.8 || self.glow != [0.0; 3]
    }

    /// What of it goes into a material: paints alike in all this share one, whatever their colour.
    fn stuff(&self) -> String {
        format!("{:?}", (&self.picture, &self.relief, &self.shine, self.metal, self.rough, self.glow))
    }
}

pub(crate) struct Piece {
    name: String,
    line: usize,
    /// What it turns about, or hangs from: the origin of its mesh.
    pivot: DVec3,
    /// The axis it turns about, and how far, in degrees.
    turns: Option<(DVec3, [f64; 2])>,
    solid: Solid,
}

pub(crate) struct Model {
    pieces: Vec<Piece>,
    paints: Vec<Paint>,
    crease: f64,
}

/// The corners and triangles of a piece that one material draws.
struct Drawn {
    /// One of the paints that share it.
    paint: usize,
    vertices: Vec<Vertex>,
    indices: Vec<u32>,
}

impl Model {
    /// Read and made on a thread with room for it: a round thing is cut plane by plane, each within the last.
    pub(crate) fn load(path: &Path) -> Result<Model, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("{}: {e}", path.display()))?;
        Model::said(text, path)
    }

    /// The same from its text, with what it names looked for beside `path`.
    fn said(text: String, path: &Path) -> Result<Model, String> {
        let folder = path.parent().unwrap_or(Path::new("")).to_path_buf();
        let work = move || read::read(&text, &folder);
        let made = std::thread::Builder::new().stack_size(256 << 20).spawn(work).map_err(|e| e.to_string())?.join();
        let made = made.map_err(|_| format!("{}: it cannot be made (a fault of the engine)", path.display()))?;
        made.map_err(|(line, said)| format!("{}:{line}: {said}", path.display()))
    }

    /// The meshes of a piece, round its pivot, one for each material it needs.
    fn drawn(&self, piece: &Piece, welded: &Welded) -> Vec<Drawn> {
        let mut out: BTreeMap<String, Drawn> = BTreeMap::new();
        for ((round, normal, _, paint), normals) in welded.faces.iter().zip(welded.normals(self.crease)) {
            let id = *paint as usize;
            let paint = &self.paints[id];
            let key = if paint.shines() { paint.stuff() } else { String::new() };
            let to = out.entry(key).or_insert_with(|| Drawn { paint: id, vertices: Vec::new(), indices: Vec::new() });
            let from = to.vertices.len() as u32;
            let points: Vec<DVec3> = round.iter().map(|&c| welded.corners[c as usize]).collect();
            // a picture is laid on from the side the face looks to most, upright where it can be
            // (of a sheet more from the side, or a hull drawn in to its tail would take its front's there)
            let most = normal.abs() * if paint.sheet { DVec3::new(1.0, 0.8, 0.5) } else { DVec3::ONE };
            let (u, v) = match () {
                _ if most.x >= most.y && most.x >= most.z => (DVec3::Z * -normal.x.signum(), DVec3::Y),
                _ if most.z >= most.y => (DVec3::X * normal.z.signum(), DVec3::Y),
                _ => (DVec3::X, DVec3::Z * -normal.y.signum()),
            };
            // of a sheet, both sides have the one quarter, their front to its left
            let u = if paint.sheet && u.z != 0.0 { -DVec3::Z } else { u };
            let quarter = match () {
                _ if u.z != 0.0 => (0.25, 0.25),
                _ if v.y != 0.0 => (0.75, 0.25),
                _ if normal.y > 0.0 => (0.75, 0.75),
                _ => (0.25, 0.75),
            };
            for (p, n) in points.iter().zip(normals) {
                let (mut u, mut v) = (p.dot(u) / paint.every, -p.dot(v) / paint.every);
                if paint.sheet {
                    (u, v) = (quarter.0 + u * 0.5, quarter.1 + v * 0.5);
                }
                let uv = if paint.across { [v as f32, u as f32] } else { [u as f32, v as f32] };
                to.vertices.push(Vertex { pos: (*p - piece.pivot).as_vec3().to_array(), normal: n.as_vec3().to_array(), color: paint.color, uv });
            }
            let fan = || (2..points.len()).map(|k| [0, k - 1, k]).collect();
            let found: Vec<[usize; 3]> = triangles(&points, *normal).unwrap_or_else(fan);
            to.indices.extend(found.iter().flatten().map(|&i| from + i as u32));
        }
        out.into_values().collect()
    }
}

/// A file that is looked at again and again while the game runs.
struct Watched {
    path: PathBuf,
    changed: Option<SystemTime>,
    /// The mesh of each part, by its name and which of its materials it is, and where its pivot was.
    meshes: Vec<((String, usize), usize, DVec3)>,
    /// Its meshes are where the file has them, not each round its own pivot.
    whole: bool,
}

/// The shapes of a world.
#[derive(Default)]
pub(crate) struct Shapes {
    files: Vec<Watched>,
    /// By what is in them, so that a file read again makes none twice.
    materials: BTreeMap<String, usize>,
}

pub(crate) fn is_shape(path: &Path) -> bool {
    path.extension().is_some_and(|e| e.eq_ignore_ascii_case("shape"))
}

fn changed(path: &Path) -> Option<SystemTime> {
    std::fs::metadata(path).and_then(|m| m.modified()).ok()
}

impl World {
    fn material_for(&mut self, paint: &Paint) -> Option<usize> {
        if !paint.shines() {
            return None;
        }
        if let Some(&id) = self.shapes.materials.get(&paint.stuff()) {
            return Some(id);
        }
        let surface = Surface { rough: paint.rough, metal: paint.metal, glow: paint.glow, soiled: 0.0 };
        let id = match &paint.picture {
            Some(file) => self.add_material_file(file),
            None => self.add_surface(surface),
        };
        self.set_surface(id, surface);
        if let Some(file) = &paint.shine {
            self.materials[id].shine_map = Some(crate::world::from_file(file.clone()));
        }
        if let Some(file) = &paint.relief {
            self.set_normal_map(id, file);
        }
        self.shapes.materials.insert(paint.stuff(), id);
        Some(id)
    }

    /// The meshes of a model, by the part and which of its materials each is.
    fn shape_meshes(&mut self, model: &Model) -> Vec<((String, usize), Mesh, DVec3)> {
        let mut out = Vec::new();
        for piece in &model.pieces {
            crate::loading::breathe();
            let drawn = model.drawn(piece, &Welded::new(&piece.solid));
            for (k, Drawn { paint, vertices, indices }) in drawn.into_iter().enumerate() {
                let material = self.material_for(&model.paints[paint]);
                out.push(((piece.name.clone(), k), Mesh::new(vertices, indices, material), piece.pivot));
            }
        }
        out
    }

    /// The parts of a model whose text the program carries.
    pub(crate) fn add_shape_text(&mut self, name: &str, text: &str) -> Result<Vec<Part>, String> {
        let model = Model::said(text.into(), Path::new(name))?;
        let meshes = self.shape_meshes(&model);
        Ok(meshes.into_iter().map(|((name, _), mesh, pivot)| Part { name, mesh: self.add_mesh(mesh), at: Pose::from_translation(pivot.as_vec3()) }).collect())
    }

    /// The parts of a `.shape` file, which is then watched: saved again while the game runs, its meshes
    /// are made anew.
    pub(crate) fn add_shape(&mut self, path: &Path) -> Result<Vec<Part>, String> {
        self.add_shape_as(path, false)
    }

    /// The same as meshes that stand where the file has them.
    pub(crate) fn add_shape_whole(&mut self, path: &Path) -> Result<Vec<usize>, String> {
        Ok(self.add_shape_as(path, true)?.iter().map(|p| p.mesh).collect())
    }

    fn add_shape_as(&mut self, path: &Path, whole: bool) -> Result<Vec<Part>, String> {
        let when = changed(path);
        let mut model = Model::load(path)?;
        if whole {
            model.pieces.iter_mut().for_each(|p| p.pivot = DVec3::ZERO);
        }
        let (mut parts, mut meshes) = (Vec::new(), Vec::new());
        for (key, mesh, pivot) in self.shape_meshes(&model) {
            let id = self.add_mesh(mesh);
            parts.push(Part { name: key.0.clone(), mesh: id, at: Pose::from_translation(pivot.as_vec3()) });
            meshes.push((key, id, pivot));
        }
        self.shapes.files.push(Watched { path: path.into(), changed: when, meshes, whole });
        Ok(parts)
    }

    /// Make anew what has been saved again since it was read. What is solid of it, and where it stands,
    /// is as the game made it.
    pub(crate) fn watch_shapes(&mut self) {
        if self.shapes.files.is_empty() || !self.frame.is_multiple_of(LOOKS) {
            return;
        }
        for i in 0..self.shapes.files.len() {
            let file = &mut self.shapes.files[i];
            let now = changed(&file.path);
            if now.is_none() || now == file.changed {
                continue;
            }
            file.changed = now;
            let path = file.path.clone();
            let whole = file.whole;
            let model = match Model::load(&path) {
                Ok(mut model) => {
                    if whole {
                        model.pieces.iter_mut().for_each(|p| p.pivot = DVec3::ZERO);
                    }
                    model
                }
                // half saved, or with a mistake in it: what is there stays
                Err(e) => {
                    eprintln!("{e} (it stays as it was)");
                    continue;
                }
            };
            let mut new = self.shape_meshes(&model);
            for (key, id, pivot) in self.shapes.files[i].meshes.clone() {
                let found = new.iter().position(|n| n.0 == key).map(|k| new.swap_remove(k));
                if found.as_ref().is_some_and(|(_, _, now)| now.distance(pivot) > 1.0e-6) {
                    eprintln!("{}: the pivot of \"{}\" has moved: start the game again to see it there", path.display(), key.0);
                }
                // one that is gone is a triangle with no width, which draws nothing
                let nothing = || Mesh::new(vec![Vertex { pos: [0.0; 3], normal: [0.0, 1.0, 0.0], color: [0.0; 3], uv: [0.0; 2] }; 3], vec![0, 1, 2], None);
                self.set_mesh(id, found.map_or_else(nothing, |f| f.1));
            }
            for ((name, _), ..) in new {
                eprintln!("{}: \"{name}\" has a new part or a new kind of paint: start the game again to see it", path.display());
            }
            println!("made anew: {}", path.display());
        }
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::Vec3;

    use super::*;

    fn read(text: &str) -> Result<Model, (usize, String)> {
        read::read(text, Path::new(""))
    }

    fn told(text: &str) -> String {
        check::check(&read(text).expect("understood"), "it").told
    }

    fn file(name: &str) -> PathBuf {
        std::env::temp_dir().join(format!("wayfire-shape-{}-{name}", std::process::id()))
    }

    #[test]
    fn a_mistake_names_its_line_and_says_what_was_meant() {
        let start = "paint oak #a07040\npart leg oak\n";
        for (text, line, said) in [
            ("  boxx 1 1 1", 3, "did you mean \"box\"?"),
            ("  box 1 1", 3, "3 numbers wanted, and there are 2"),
            ("  box 1 1 0", 3, "must be more than nothing"),
            ("  box 1 1 1\n  cut ball 0.2 at 3 0 0", 4, "it cuts nothing away"),
            ("  box 1 1 (wide+1)", 3, "nothing is called \"wide\""),
            ("  box 1 1 1 bevel 0.7", 3, "more than half of its smallest side"),
            ("  box 1 1 1 turm 0 0 1", 3, "nothing is called \"turm\""),
            ("  box 1 1 1 at 0 0 0 paint oka", 3, "did you mean \"oak\"?"),
            ("  outline 1 0 0, 1 1, 1 0, 0 1", 3, "crosses itself"),
            ("  box 1 1 1\n      ball 1", 4, "nothing can be set in under \"box\""),
            ("\tbox 1 1 1", 3, "a tab"),
            ("  define peg\n    box 1 1 1", 3, "at the edge of the page"),
            ("", 2, "nothing is set in under it"),
            ("  clay 0.1 0.1\n    ball 1", 4, "under clay come lines of: strand"),
            ("  clay 0.1 0.001\n    strand 0 0 0 1", 3, "too fine"),
            ("  repeat i 3\n    box 1 (1/i) 1", 4, "divides by nothing"),
            ("  ball 1 sides 64 row 1000 3 0 0", 3, "too many faces"),
        ] {
            let (at, what) = read(&format!("{start}{text}")).err().unwrap_or_else(|| panic!("{text:?} was taken"));
            assert!(at == line && what.contains(said), "{text:?} gave {at}: {what}");
        }
        assert_eq!(read("part leg oak\n  box 1 1 1").err().map(|e| e.0), Some(1), "no such paint");
        assert!(read("box 1 1 1").err().is_some_and(|e| e.1.contains("belongs in a part")));
        assert!(read("define a\n  a\npaint p 1 1 1\npart q p\n  a").err().is_some_and(|e| e.0 == 2 && e.1.contains("made of itself")));
    }

    #[test]
    fn what_floats_flickers_or_turns_into_the_rest_is_told() {
        let start = "paint a #808080\npaint b #ff0000\npart floor a\n  box 2 0.1 2\n";
        assert!(told(&format!("{start}part post b\n  box 0.1 1 0.1 at 0 0.1 0")).ends_with("\nok\n"));
        let floats = told(&format!("{start}part lamp b\n  box 0.1 1 0.1 at 0 0.1 0\n  ball 0.1 at 0 1.3 0"));
        assert!(floats.contains("line 5: a piece of part lamp floats") && floats.contains("it is 10.0 cm from lamp"), "{floats}");
        let flush = told(&format!("{start}part rug b\n  box 1 0.02 1 at 0 0.08 0"));
        assert!(flush.contains("will flicker"), "{flush}");
        let door = "part door b pivot 0 0 0 turns z 0 90\n  box 0.5 0.1 0.1 at 0.35 0.1 0";
        assert!(told(&format!("{start}{door}")).ends_with("\nok\n"));
        assert!(told(&format!("{start}{}", door.replace("0 90", "-90 0"))).contains("goes through floor"));
        assert!(told("paint a 1 1 1\npart p a\n  box 1 1 1\n  cut box 0.5 0.5 0.5 at 0 0.25 0").contains("875000 cm3, watertight"), "a hollow in it is no thing that floats");
    }

    #[test]
    fn words_of_the_language_do_what_the_guide_says() {
        let volume = |body: &str| read(&format!("sides 64\npaint a 1 1 1\nlet w 0.5\ndefine peg\n  box w w w\npart p a\n{body}")).unwrap_or_else(|e| panic!("{body}: {e:?}")).pieces[0].solid.volume();
        for (body, wanted) in [
            ("  box (w*2) 1 1", 1.0),
            ("  peg at 1 0 0 mirror x", 0.25),
            ("  peg row 3 1 0 0", 0.375),
            ("  peg at 2 0 0 around 4", 0.5),
            ("  peg scale 2 1 1 turn 0 30 0", 0.25),
            ("  repeat i 3\n    box 0.5 0.5 (0.5+i*0.5) at (i*2) 0 0", 0.75),
            ("  box 1 1 1\n  keep peg", 0.125),
            ("  group at 0 5 0\n    box 1 1 1\n    cut peg\n  cut box 9 9 9 at 0 5.5 0", 0.375),
            ("  cylinder 1 1", 3.1365),
            ("  cylinder 1 1 to 0", 1.0455),
            ("  ball 1", 4.172),
            ("  turned 1 0, 1 1, 0.5 1, 0.5 0, 1 0", 2.3524),
            ("  outline 1 0 0, 2 0, 0 2", 2.0),
            ("  pipe 1 0 0 0, 0 1 0, 1 1 0 sides 64", 6.273),
            ("  loft 0 1 1, 1 1 1, 2 0 0", 1.3333),
            // an aerofoil 12% thick is about 0.084 of its chord squared in section
            ("  foil 0 1 0.12, 10 1 0.12", 0.8353),
            ("  box 1 1 1 bevel 0.1", 0.9453),
            // a hundredth under a true ball and capsule, which is what a coarse skin cuts off
            ("  clay 0.1 0.1\n    strand 0 0 0 1", 4.141),
            ("  clay 0.1 0.1\n    strand 0 0 0 1, 0 1 0 1", 7.27),
        ] {
            let found = volume(body);
            assert!((found - wanted).abs() < 0.003, "{body}: {found}, not {wanted}");
        }
    }

    #[test]
    fn a_sheet_has_a_quarter_for_each_way_a_face_looks() {
        let model = read("paint a 1 1 1 every 4 sheet\npart p a\n  box 1 1 2").expect("understood");
        let piece = &model.pieces[0];
        for v in &model.drawn(piece, &Welded::new(&piece.solid))[0].vertices {
            let ([x, y, z], [u, w]) = (v.normal, v.uv);
            assert_eq!([u > 0.5, w > 0.5], [z.abs() > 0.5 || y > 0.5, y.abs() > 0.5], "{:?}", v.normal);
            // the front of either side is to the left
            assert!(x == 0.0 || (v.pos[2] > 0.0) == (u < 0.25));
        }
    }

    #[test]
    fn the_examples_are_whole_and_go_out_as_a_glb_and_come_back() {
        for name in ["chair", "axe", "hay_rack", "hut", "saddle"] {
            let path = Path::new(env!("CARGO_MANIFEST_DIR")).join(format!("examples/shapes/{name}.shape"));
            let model = Model::load(&path).expect("made");
            let found = check::check(&model, name);
            assert_eq!(found.wrong, 0, "{}", found.told);
            let to = file(&format!("{name}.glb"));
            glb::write(&model, &to).expect("written");
            let (mut one, mut two) = (World::new(), World::new());
            let (mut ours, mut back) = (crate::load_parts(&mut one, &path).expect("parts"), crate::load_parts(&mut two, &to).expect("read back"));
            std::fs::remove_file(&to).expect("removed");
            // a part of two materials is two of ours and one of the file's
            ours.sort_by(|a, b| a.name.cmp(&b.name));
            back.sort_by(|a, b| a.name.cmp(&b.name));
            for b in &back {
                let same: Vec<&Part> = ours.iter().filter(|a| a.name == b.name).collect();
                assert!(same.iter().all(|a| a.at.translation.distance(b.at.translation) < 1.0e-6) && !same.is_empty());
                let all = same.iter().flat_map(|a| &one.mesh(a.mesh).vertices);
                let back = &two.mesh(b.mesh).vertices;
                assert_eq!(all.clone().count(), back.len(), "{}", b.name);
                assert!(all.zip(back).all(|(a, b)| a.pos == b.pos && a.color == b.color && Vec3::from_array(a.normal).distance(Vec3::from_array(b.normal)) < 1.0e-5), "{}", b.name);
            }
        }
    }

    #[test]
    fn a_file_saved_again_is_made_anew_and_one_with_a_mistake_is_not() {
        let path = file("live.shape");
        let save = |text: &str, late: u64| {
            std::fs::write(&path, text).expect("written");
            let when = SystemTime::now() + std::time::Duration::from_secs(late);
            std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(when)).expect("timed");
        };
        let text = |tall: &str| format!("paint a #808080\npart post a\n  box 1 {tall} 1");
        save(&text("1"), 0);
        let mut world = World::new();
        let mesh = crate::load_parts(&mut world, &path).expect("made")[0].mesh;
        let tall = |world: &mut World| {
            (0..LOOKS).for_each(|_| world.step(&crate::Input::default()));
            world.mesh(mesh).vertices.iter().map(|v| v.pos[1]).fold(0.0, f32::max)
        };
        assert_eq!(tall(&mut world), 1.0);
        save(&text("2"), 5);
        assert_eq!(tall(&mut world), 2.0);
        save(&text("oops"), 10);
        assert_eq!(tall(&mut world), 2.0, "it stays as it was");
        save(&text("3"), 15);
        assert_eq!(tall(&mut world), 3.0);
        std::fs::remove_file(&path).expect("removed");
        assert_eq!(tall(&mut world), 3.0, "nor does it go with its file");
    }
}
