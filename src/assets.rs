//! Models from glTF files, and lighter copies of them for far away.

use std::error::Error;
use std::io::{Read, Seek, SeekFrom};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU32, Ordering};

use image::RgbaImage;
use rapier3d::glamx::{Mat4, Vec3};
use rapier3d::prelude::Pose;

use crate::pack::Key;
use crate::world::Picture;
use crate::{Mesh, Surface, Vertex, World};

pub(crate) const TEXTURE_LIMIT: u32 = 1024;
/// And of the colours of a character, who is one picture from head to foot and is looked in the face: at the
/// other limit a face is no more pixels across than a thumbnail. Its relief is kept to that other limit, and how it
/// shines to half of it, which changes too slowly over a body to show: a game may have a score of them.
pub(crate) const BODY_LIMIT: u32 = 4096;

/// The side models' pictures are kept to, `limit_textures`.
static SIDE: AtomicU32 = AtomicU32::new(TEXTURE_LIMIT);

/// Keep every model's picture to this many pixels a side, as on a phone with little memory. Call it
/// before the first frame: a picture already on the card stays as it is.
pub fn limit_textures(side: u32) {
    SIDE.store(side.clamp(1, TEXTURE_LIMIT), Ordering::Relaxed);
}

/// A .gltf or .glb file with the bytes of its buffers.
pub(crate) fn open(path: &Path) -> Result<(gltf::Gltf, Vec<Vec<u8>>), Box<dyn Error>> {
    let file = document(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buffers = Vec::new();
    for buffer in file.buffers() {
        buffers.push(match buffer.source() {
            gltf::buffer::Source::Bin => file.blob.clone().ok_or("the file has no binary part")?,
            gltf::buffer::Source::Uri(uri) => bytes(path, uri)?,
        });
    }
    Ok((file, buffers))
}

/// The file's document. It may require KHR_mesh_quantization, which the glTF reader does not know
/// and so turns away. The extension only lets an attribute be stored smaller, and many tools ask for
/// it on tangents alone, which are not read here; positions and normals must still be floats.
fn document(path: &Path) -> Result<gltf::Gltf, Box<dyn Error>> {
    let gltf::Gltf { document, blob } = gltf::Gltf::from_slice_without_validation(&std::fs::read(path)?)?;
    let mut json = document.into_json();
    json.extensions_required.retain(|name| name != "KHR_mesh_quantization");
    let document = gltf::Document::from_json(json)?;
    for (semantic, stored) in document.meshes().flat_map(|m| m.primitives()).flat_map(|p| p.attributes()) {
        let read = matches!(semantic, gltf::Semantic::Positions | gltf::Semantic::Normals);
        if read && stored.data_type() != gltf::accessor::DataType::F32 {
            return Err("quantized positions and normals are not read".into());
        }
    }
    Ok(gltf::Gltf { document, blob })
}

/// What a URI in the model at `path` names: a file beside it, or what a `data:` URI carries.
fn bytes(path: &Path, uri: &str) -> Result<Vec<u8>, String> {
    if let Some(data) = uri.strip_prefix("data:") {
        let data = data.split_once(";base64,").and_then(|(_, text)| unbase64(text));
        return data.ok_or_else(|| format!("{}: a data: URI that is not base64", path.display()));
    }
    let file = path.parent().unwrap_or(Path::new(".")).join(uri);
    std::fs::read(&file).map_err(|e| format!("{}: {e}", file.display()))
}

fn unbase64(text: &str) -> Option<Vec<u8>> {
    let (mut bits, mut held, mut out) = (0u32, 0, Vec::with_capacity(text.len() / 4 * 3));
    for c in text.bytes().take_while(|&c| c != b'=') {
        let six = match c {
            b'A'..=b'Z' => c - b'A',
            b'a'..=b'z' => c - b'a' + 26,
            b'0'..=b'9' => c - b'0' + 52,
            b'+' => 62,
            b'/' => 63,
            _ => return None,
        };
        (bits, held) = (bits << 6 | u32::from(six), held + 6);
        if held >= 8 {
            held -= 8;
            out.push((bits >> held) as u8);
        }
    }
    Some(out)
}

/// The colour a model gives each of its vertices, as the light they give back: its material's base
/// colour, times the vertex's own where the file has them.
pub(crate) fn tinted<'a>(
    material: &gltf::Material,
    own: Option<gltf::mesh::util::ReadColors<'a>>,
) -> impl Iterator<Item = [f32; 3]> + use<'a> {
    let [r, g, b, _] = material.pbr_metallic_roughness().base_color_factor();
    let own = own.map(|c| c.into_rgb_f32()).into_iter().flatten().chain(std::iter::repeat([1.0; 3]));
    own.map(move |[x, y, z]| [r * x, g * y, b * z])
}

/// A picture the model carries itself, read later, from the bytes that `held` gives.
fn carried(path: &Path, most: u32, held: impl Fn() -> Option<Vec<u8>> + 'static) -> Picture {
    let model = path.display().to_string();
    let held = std::rc::Rc::new(held);
    let bytes = held.clone();
    let read = move || match image::load_from_memory(&held()?) {
        Ok(picture) => Some(within(picture.to_rgba8(), side(most))),
        Err(e) => {
            eprintln!("using a plain colour: a picture in {model}: {e}");
            None
        }
    };
    Picture::keyed(move || Some(Key::of(&bytes()?)), read).up_to(most)
}

/// Some of the bytes of a file, read when they are asked for: a model's pictures are not held in memory for as
/// long as it is there.
fn part_of(file: PathBuf, from: u64, count: usize) -> impl Fn() -> Option<Vec<u8>> {
    move || {
        let mut bytes = vec![0; count];
        let read = std::fs::File::open(&file).and_then(|mut f| {
            f.seek(SeekFrom::Start(from))?;
            f.read_exact(&mut bytes)
        });
        read.map_err(|e| eprintln!("using a plain colour: {}: {e}", file.display())).ok()?;
        Some(bytes)
    }
}

/// Where in a .glb its binary part begins: after the 12 bytes of its head, its text, and the 8 bytes before each.
fn binary_from(path: &Path) -> Option<u64> {
    let mut head = [0; 20];
    std::fs::File::open(path).ok()?.read_exact(&mut head).ok()?;
    let text = u32::from_le_bytes(head[12..16].try_into().ok()?);
    (&head[..4] == b"glTF" && &head[16..] == b"JSON").then_some(28 + text as u64)
}

/// The side that a picture is kept to now which may be as large as `most`, unless the game has asked for less.
pub(crate) fn side(most: u32) -> u32 {
    match SIDE.load(Ordering::Relaxed) {
        TEXTURE_LIMIT => most,
        side => side.min(most),
    }
}

/// No side longer than that.
pub(crate) fn within(picture: RgbaImage, side: u32) -> RgbaImage {
    let (width, height) = picture.dimensions();
    if width <= side && height <= side {
        return picture;
    }
    image::imageops::thumbnail(&picture, width.min(side), height.min(side))
}

/// How to read one of a model's pictures later; none when its file is not there.
/// A cut-out picture that is a JPEG keeps its holes in a second file named like it with `_alpha_`
/// for `_diff_`, as Poly Haven ships them. No side of it is longer than `most`.
fn later(path: &Path, buffers: &[Vec<u8>], texture: gltf::Texture, cut_out: bool, most: u32) -> Option<Picture> {
    let folder = path.parent().unwrap_or(Path::new("."));
    match texture.source().source() {
        gltf::image::Source::View { view, .. } => {
            let held = buffers.get(view.buffer().index())?.get(view.offset()..view.offset() + view.length())?;
            let file = match view.buffer().source() {
                gltf::buffer::Source::Bin => binary_from(path).map(|from| (path.to_path_buf(), from)),
                gltf::buffer::Source::Uri(uri) => Some((folder.join(uri), 0)).filter(|_| !uri.starts_with("data:")),
            };
            // it is there again when it is wanted, or it is held
            let again = file.map(|(file, from)| part_of(file, from + view.offset() as u64, view.length()));
            match again.filter(|again| again().as_deref() == Some(held)) {
                Some(again) => Some(carried(path, most, again)),
                None => {
                    let held = held.to_vec();
                    Some(carried(path, most, move || Some(held.clone())))
                }
            }
        }
        gltf::image::Source::Uri { uri, .. } if uri.starts_with("data:") => {
            let held = bytes(path, uri).map_err(|e| eprintln!("using a plain colour: {e}")).ok()?;
            Some(carried(path, most, move || Some(held.clone())))
        }
        gltf::image::Source::Uri { uri, .. } => {
            let file = folder.join(uri);
            if !file.is_file() {
                return None;
            }
            let holes = (cut_out && uri.contains("_diff_")).then(|| folder.join(uri.replace("_diff_", "_alpha_")));
            let files = (file.clone(), holes.clone());
            let key = move || {
                let of = |f: &PathBuf| Some(Key::of(&std::fs::read(f).ok()?));
                let holes = files.1.as_ref().and_then(of);
                of(&files.0).map(|key| holes.map_or(key, |h| key.and(h)))
            };
            let read = move || {
                let mut picture = within(image::open(&file).ok()?.to_rgba8(), side(most));
                if let Some(holes) = holes.as_ref().and_then(|h| image::open(h).ok()) {
                    let size = picture.dimensions();
                    let holes = holes.resize_exact(size.0, size.1, image::imageops::FilterType::Triangle).to_luma8();
                    for (pixel, hole) in picture.pixels_mut().zip(holes.pixels()) {
                        pixel.0[3] = hole.0[0];
                    }
                }
                Some(picture)
            };
            Some(Picture::keyed(key, read).up_to(most))
        }
    }
}

/// How a model's material says it shines, if it says anything: a file that leaves both factors at
/// glTF's 1 and has no picture of them, or names one that is not there (`mapped`), is taken to be
/// matte, not rough metal.
fn surface_of(material: &gltf::Material, mapped: bool) -> Option<Surface> {
    let pbr = material.pbr_metallic_roughness();
    let (rough, metal, glow) = (pbr.roughness_factor(), pbr.metallic_factor(), material.emissive_factor());
    let shines = mapped || (rough, metal) != (1.0, 1.0);
    let surface = if shines { Surface { rough, metal, glow, soiled: 0.0 } } else { Surface { glow, ..Surface::default() } };
    (shines || glow != [0.0; 3]).then_some(surface)
}

/// A model's material in the world, or none when it has no picture and nothing to say of its
/// surface: then its colour is all in the vertices, as `tinted` gives it.
pub(crate) fn material_of(
    world: &mut World,
    path: &Path,
    buffers: &[Vec<u8>],
    material: &gltf::Material,
    // whether it is a character's
    body: bool,
    // no side of its colour or normal picture is longer than this, whatever else it might be
    cap: u32,
) -> Option<usize> {
    let most = if body { BODY_LIMIT } else { TEXTURE_LIMIT }.min(cap);
    let cut_out = material.alpha_mode() == gltf::material::AlphaMode::Mask;
    let pbr = material.pbr_metallic_roughness();
    let color = pbr.base_color_texture().and_then(|t| later(path, buffers, t.texture(), cut_out, most));
    let shine_map = pbr.metallic_roughness_texture().and_then(|t| later(path, buffers, t.texture(), false, TEXTURE_LIMIT / 2));
    let surface = surface_of(material, shine_map.is_some());
    if color.is_none() && surface.is_none() {
        return None;
    }
    // with no picture it is white, and the colour is all in the vertices
    let id = world.add_material_later(color.unwrap_or_else(|| Picture::new(|| None)));
    let found = &mut world.materials[id];
    found.normal = material.normal_texture().and_then(|n| later(path, buffers, n.texture(), false, TEXTURE_LIMIT.min(cap)));
    found.surface = surface;
    found.shine_map = shine_map;
    found.glow_map = material.emissive_texture().and_then(|t| later(path, buffers, t.texture(), false, TEXTURE_LIMIT));
    Some(id)
}

/// One part of a model: what its node is called, its mesh as the node has it, and where the node
/// stands in the model.
pub struct Part {
    pub name: String,
    pub mesh: usize,
    pub at: Pose,
}

/// The parts of a model by name, so that a drawer or a door can be worked apart from the rest
/// (`World::add_furniture`). A part of several materials is drawn with its first one. The file may be a
/// `.shape`, a model written as text (docs/SHAPES.md): there a part of several materials comes as several
/// parts of one name, and saved again while the game runs, it is made anew.
pub fn load_parts(world: &mut World, path: &Path) -> Result<Vec<Part>, Box<dyn Error>> {
    if crate::shape::is_shape(path) {
        return Ok(world.add_shape(path)?);
    }
    let (file, buffers) = open(path)?;
    let scene = file.default_scene().or_else(|| file.scenes().next()).ok_or("no scene")?;
    let mut parts = Vec::new();
    let mut waiting: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = waiting.pop() {
        let place = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        waiting.extend(node.children().map(|child| (child, place)));
        let Some(of) = node.mesh() else { continue };
        let (scale, turn, at) = place.to_scale_rotation_translation();
        let (mut vertices, mut indices, mut picture) = (Vec::new(), Vec::<u32>::new(), None);
        for primitive in of.primitives() {
            let Some((more, order)) = read(&buffers, &primitive, Mat4::from_scale(scale)) else { continue };
            indices.extend(order.iter().map(|i| i + vertices.len() as u32));
            if vertices.is_empty() {
                picture = material_of(world, path, &buffers, &primitive.material(), false, u32::MAX);
            }
            vertices.extend(more);
        }
        let mesh = world.add_mesh(Mesh::new(vertices, indices, picture));
        parts.push(Part { name: node.name().unwrap_or_default().into(), mesh, at: Pose::from_parts(at, turn) });
    }
    Ok(parts)
}

/// The corners and triangles of one piece of a mesh, placed by `place`.
fn read(buffers: &[Vec<u8>], primitive: &gltf::Primitive, place: Mat4) -> Option<(Vec<Vertex>, Vec<u32>)> {
    let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
    let (positions, indices) = (reader.read_positions()?, reader.read_indices()?);
    let mut normals = reader.read_normals().into_iter().flatten();
    let mut uvs = reader.read_tex_coords(0).map(|t| t.into_f32()).into_iter().flatten();
    let vertices = positions
        .zip(tinted(&primitive.material(), reader.read_colors(0)))
        .map(|(p, color)| Vertex {
            pos: place.transform_point3(Vec3::from_array(p)).to_array(),
            normal: place
                .transform_vector3(Vec3::from_array(normals.next().unwrap_or([0.0, 1.0, 0.0])))
                .normalize_or_zero()
                .to_array(),
            color,
            uv: uvs.next().unwrap_or([0.0; 2]),
        })
        .collect();
    Some((vertices, indices.into_u32().collect()))
}

/// Every part of a model as a mesh of its own, placed as the file places it. It may be a `.shape` too.
/// Returns the new meshes' ids.
pub fn load_model(world: &mut World, path: &Path) -> Result<Vec<usize>, Box<dyn Error>> {
    if crate::shape::is_shape(path) {
        return Ok(world.add_shape_whole(path)?);
    }
    let (file, buffers) = open(path)?;
    let mut materials = std::collections::BTreeMap::new();
    let mut meshes = Vec::new();
    let scene = file.default_scene().or_else(|| file.scenes().next()).ok_or("no scene")?;
    let mut waiting: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = waiting.pop() {
        let place = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        waiting.extend(node.children().map(|child| (child, place)));
        for primitive in node.mesh().into_iter().flat_map(|m| m.primitives()) {
            let Some((vertices, indices)) = read(&buffers, &primitive, place) else { continue };
            let material = primitive.material();
            let picture = *materials
                .entry(material.index())
                .or_insert_with(|| material_of(world, path, &buffers, &material, false, u32::MAX));
            meshes.push(world.add_mesh(Mesh::new(vertices, indices, picture)));
        }
    }
    Ok(meshes)
}

/// A copy with about `ratio` of the triangles, for drawing far away. A skinned mesh stays skinned:
/// draw the copy in place of the whole one and the same bones bend it.
pub fn simplified(mesh: &Mesh, ratio: f32) -> Mesh {
    thinned(mesh, ratio, 0.0)
}

/// The same for what is seen from close by, of flat panels and sharp edges, like a car: the light on it is kept as
/// well as its outline, where `simplified` leaves its panels looking dented.
pub fn simplified_smooth(mesh: &Mesh, ratio: f32) -> Mesh {
    thinned(mesh, ratio, 0.5)
}

/// How much the way a face is lit, its colour and its place in the picture count beside where it is, once seams have
/// to be crossed. By eye, on cars 15 to 40 m off.
const ACROSS: [f32; 8] = [0.5, 0.5, 0.5, 0.1, 0.1, 0.1, 0.02, 0.02];

/// `light`: how much the way a face is lit counts beside its place.
fn thinned(mesh: &Mesh, ratio: f32, light: f32) -> Mesh {
    crate::loading::breathe();
    let bytes: &[u8] = bytemuck::cast_slice(&mesh.vertices);
    let shape = meshopt::VertexDataAdapter::new(bytes, size_of::<Vertex>(), 0).expect("positions come first");
    let target = ((mesh.indices.len() as f32 * ratio) as usize / 3 * 3).max(12);
    let plain = meshopt::SimplifyOptions::empty();
    let mut indices = if light > 0.0 {
        // (the normals come next after the places, a whole vertex apart)
        let normals: &[f32] = &bytemuck::cast_slice(bytes)[3..];
        let free = vec![false; mesh.vertices.len()];
        meshopt::simplify_with_attributes_and_locks(&mesh.indices, &shape, normals, &[light; 3], size_of::<Vertex>(), &free, target, 1.0, plain, None)
    } else {
        meshopt::simplify(&mesh.indices, &shape, target, 0.08, plain, None)
    };
    // seams in the picture can stop the careful method early, with all that is not by one worn away: then across
    // them too, and after that at any price
    if indices.len() > if light > 0.0 { target * 9 / 8 } else { target * 2 } {
        let free = vec![false; mesh.vertices.len()];
        let rest: &[f32] = &bytemuck::cast_slice(bytes)[3..];
        let how = meshopt::SimplifyOptions::Permissive | meshopt::SimplifyOptions::Prune;
        indices = meshopt::simplify_with_attributes_and_locks(&mesh.indices, &shape, rest, &ACROSS, size_of::<Vertex>(), &free, target, 1.0, how, None);
    }
    if indices.len() > target * 2 {
        indices = meshopt::simplify_sloppy(&mesh.indices, &shape, target, 0.2, None);
    }
    let pictured = on_one_piece(mesh, &indices);
    // every vertex that is left, by which it was and whose place in the picture it has
    let mut kept = std::collections::BTreeMap::new();
    let mut vertices = Vec::new();
    let mut pulled = Vec::new();
    for (i, seen) in indices.iter_mut().zip(pictured) {
        *i = *kept.entry((*i, seen)).or_insert_with(|| {
            vertices.push(Vertex { uv: mesh.vertices[seen as usize].uv, ..mesh.vertices[*i as usize] });
            pulled.extend(mesh.pulled.get(*i as usize).copied());
            vertices.len() as u32 - 1
        });
    }
    let mut light = Mesh::new(vertices, indices, mesh.material);
    light.pulled = pulled.into();
    light.wave = mesh.wave;
    // the body the watcher knows, by the vertices that are left
    let left = |p: &crate::body::Part| crate::body::Part { vertices: p.vertices.iter().flat_map(|&i| kept.range((i, 0)..=(i, u32::MAX)).map(|(_, &at)| at)).collect(), ..p.clone() };
    light.parts = mesh.parts.iter().map(left).collect();
    light
}

/// For every corner of these triangles, the vertex whose place in the picture it is to have. A picture is laid on in
/// pieces, and a triangle with its corners on two of them would have all that lies between drawn across it: that one
/// is put on the piece that most of its corners are on, and a corner that is not on it takes the place of one that is.
fn on_one_piece(mesh: &Mesh, triangles: &[u32]) -> Vec<u32> {
    // vertices are of one piece that whole triangles join
    let mut piece: Vec<u32> = (0..mesh.vertices.len() as u32).collect();
    fn of(piece: &mut [u32], mut i: u32) -> u32 {
        while piece[i as usize] != i {
            piece[i as usize] = piece[piece[i as usize] as usize];
            i = piece[i as usize];
        }
        i
    }
    for t in mesh.indices.chunks_exact(3) {
        let first = of(&mut piece, t[0]);
        for &i in &t[1..] {
            let other = of(&mut piece, i);
            piece[other as usize] = first;
        }
    }
    // a vertex on a seam is there once for each piece
    let mut here = std::collections::HashMap::<[u32; 3], Vec<u32>>::new();
    for (i, v) in mesh.vertices.iter().enumerate() {
        here.entry(v.pos.map(f32::to_bits)).or_default().push(i as u32);
    }
    let mut seen = triangles.to_vec();
    for t in seen.chunks_exact_mut(3) {
        let pieces = [0, 1, 2].map(|k| of(&mut piece, t[k]));
        if pieces[0] == pieces[1] && pieces[1] == pieces[2] {
            continue;
        }
        let on = pieces.map(|p| [0, 1, 2].map(|k: usize| here[&mesh.vertices[t[k] as usize].pos.map(f32::to_bits)].iter().copied().find(|&i| of(&mut piece, i) == p)));
        let best = on.into_iter().max_by_key(|found| found.iter().flatten().count()).unwrap_or_default();
        let any = best.iter().flatten().next().copied().unwrap_or(t[0]);
        (0..3).for_each(|k| t[k] = best[k].unwrap_or(any));
    }
    seen
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Skin;

    #[test]
    fn a_panel_thinned_smoothly_is_lit_as_it_was() {
        // a flat sheet with a crease of light across its middle, as a panel's edge is drawn on a model
        let lit = |x: f32| Vec3::new(((x - 10.0) * 1.5).clamp(-1.0, 1.0), 1.0, 0.0).normalize();
        let at = |i: usize| Vec3::new((i % 21) as f32, 0.0, (i / 21) as f32);
        let vertices = (0..441).map(|i| Vertex { pos: at(i).to_array(), normal: lit(at(i).x).to_array(), color: [1.0; 3], uv: [0.0; 2] });
        let corners = (0..400u32).map(|q| q + q / 20).flat_map(|a| [a, a + 21, a + 1, a + 1, a + 21, a + 22]);
        let sheet = Mesh::new(vertices.collect(), corners.collect(), None);
        // how far the light in the middle of each triangle is from what it was there
        let off = |m: &Mesh| {
            let one = |t: &[u32]| {
                let v = [0, 1, 2].map(|k| m.vertices[t[k] as usize]);
                let middle = v.iter().map(|v| Vec3::from_array(v.pos)).sum::<Vec3>() / 3.0;
                v.iter().map(|v| Vec3::from_array(v.normal)).sum::<Vec3>().normalize().distance(lit(middle.x))
            };
            m.indices.chunks_exact(3).map(one).fold(0.0, f32::max)
        };
        let (rough, smooth) = (simplified(&sheet, 0.1), simplified_smooth(&sheet, 0.1));
        assert!(smooth.indices.len() * 5 <= sheet.indices.len(), "{} of {}", smooth.indices.len(), sheet.indices.len());
        assert!(off(&smooth) < off(&rough) * 0.5, "{} against {}", off(&smooth), off(&rough));
    }

    #[test]
    fn a_picture_in_many_pieces_is_not_smeared_by_thinning() {
        // a wavy sheet of 20 by 20 squares, every four of them a piece of their own somewhere else in the picture
        let (mut vertices, mut indices) = (Vec::new(), Vec::new());
        for piece in 0..100 {
            let (x, z, there) = (piece % 10 * 2, piece / 10 * 2, piece * 37 % 100);
            let from = vertices.len() as u32;
            for k in 0..9 {
                let (i, j) = (k % 3, k / 3);
                let pos = [(x + i) as f32, ((x + i) as f32 * 0.7).sin() * 0.3, (z + j) as f32];
                let uv = [((there % 10) as f32 + i as f32 * 0.4) / 10.0, ((there / 10) as f32 + j as f32 * 0.4) / 10.0];
                vertices.push(Vertex { pos, normal: [0.0, 1.0, 0.0], color: [1.0; 3], uv });
            }
            indices.extend([0, 1, 3, 4].into_iter().flat_map(|a| [a, a + 3, a + 1, a + 1, a + 3, a + 4]).map(|i| from + i));
        }
        let sheet = Mesh::new(vertices, indices, None);
        for thin in [simplified(&sheet, 0.1), simplified_smooth(&sheet, 0.1)] {
            assert!(thin.indices.len() * 5 <= sheet.indices.len(), "{} of {}", thin.indices.len(), sheet.indices.len());
            for t in thin.indices.chunks_exact(3) {
                let at = [0, 1, 2].map(|k| thin.vertices[t[k] as usize].uv.map(|u| (u * 10.0 + 0.05) as u32));
                assert!(at[0] == at[1] && at[1] == at[2], "a triangle over {at:?} of the picture");
            }
        }
    }

    #[test]
    fn a_picture_is_kept_to_the_side_asked() {
        assert_eq!(within(RgbaImage::new(32, 4), 8).dimensions(), (8, 4));
        assert_eq!(within(RgbaImage::new(8, 4), 8).dimensions(), (8, 4));
    }

    /// A triangle three times over, coloured by its material and vertex colours, by a picture, and
    /// by nothing, hung on one bone; all it needs is inside the file.
    const MODEL: &str = r#"{"asset":{"version":"2.0"},"scene":0,"scenes":[{"nodes":[0,1]}],
"nodes":[{"mesh":0,"skin":0},{"name":"root"}],"skins":[{"joints":[1],"inverseBindMatrices":5}],
"meshes":[{"primitives":[
{"attributes":{"POSITION":0,"COLOR_0":1,"NORMAL":2,"JOINTS_0":3,"WEIGHTS_0":4},"indices":6,"material":0},
{"attributes":{"POSITION":0},"indices":6,"material":1},
{"attributes":{"POSITION":0},"indices":6}]}],
"materials":[{"pbrMetallicRoughness":{"baseColorFactor":[0.5,0.25,1,1]}},
{"pbrMetallicRoughness":{"baseColorTexture":{"index":0}}}],
"textures":[{"source":0}],
"images":[{"uri":"data:image/png;base64,iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAADUlEQVR4nGP4z8DwHwAFAAH/iZk9HQAAAABJRU5ErkJggg=="}],
"accessors":[
{"bufferView":0,"componentType":5126,"count":3,"type":"VEC3","min":[0,0,0],"max":[1,1,0]},
{"bufferView":1,"componentType":5126,"count":3,"type":"VEC3"},
{"bufferView":2,"componentType":5126,"count":3,"type":"VEC3"},
{"bufferView":3,"componentType":5121,"count":3,"type":"VEC4"},
{"bufferView":4,"componentType":5126,"count":3,"type":"VEC4"},
{"bufferView":5,"componentType":5126,"count":1,"type":"MAT4"},
{"bufferView":6,"componentType":5123,"count":3,"type":"SCALAR"}],
"bufferViews":[
{"buffer":0,"byteOffset":0,"byteLength":36},{"buffer":0,"byteOffset":36,"byteLength":36},
{"buffer":0,"byteOffset":72,"byteLength":36},{"buffer":0,"byteOffset":108,"byteLength":12},
{"buffer":0,"byteOffset":120,"byteLength":48},{"buffer":0,"byteOffset":168,"byteLength":64},
{"buffer":0,"byteOffset":232,"byteLength":6}],
"buffers":[{"byteLength":238,"uri":"data:application/octet-stream;base64,AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAACAPwAAgD8AAIA/AAAAPwAAAD8AAAA/AAAAAAAAgD8AAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAAAAIA/AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAgD8AAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAAAAAACAPwAAAAAAAAAAAAAAAAAAAAAAAIA/AAAAAAAAAAAAAAAAAAAAAAAAgD8AAAAAAAAAAAAAAAAAAAAAAACAPwAAAQACAA=="}]}"#;

    #[test]
    fn a_model_keeps_its_colours_and_reads_what_it_carries_inside() {
        let file = std::env::temp_dir().join(format!("wayfire-model-{}.gltf", std::process::id()));
        std::fs::write(&file, MODEL).expect("written");
        let mut world = World::new();
        let meshes = load_model(&mut world, &file).expect("a model");
        let skin = Skin::load(&mut world, &file).expect("a skin");
        std::fs::remove_file(&file).expect("removed");
        let colours = |mesh: usize| world.mesh(mesh).vertices.iter().map(|v| v.color).collect::<Vec<_>>();
        let tinted = [[0.5, 0.25, 1.0], [0.25, 0.125, 0.5], [0.0, 0.25, 0.0]];
        assert_eq!(colours(meshes[0]), tinted);
        assert_eq!(colours(skin.mesh), tinted, "and a character's");
        assert_eq!(colours(meshes[1]), [[1.0; 3]; 3]);
        assert_eq!(colours(meshes[2]), [[1.0; 3]; 3], "no material is white");
        let picture = world.mesh(meshes[1]).material.expect("a picture");
        let picture = (world.materials[picture].color)().expect("decoded");
        assert_eq!(picture.get_pixel(0, 0).0, [255, 0, 0, 255]);
    }

    #[test]
    fn a_model_says_how_it_shines_and_glows_and_one_that_says_nothing_is_matte() {
        let mut world = World::new();
        let load = |world: &mut World, name: &str, text: &str| {
            let file = std::env::temp_dir().join(format!("wayfire-shine-{}-{name}.gltf", std::process::id()));
            std::fs::write(&file, text).expect("written");
            let meshes = load_model(world, &file).expect("a model");
            std::fs::remove_file(&file).expect("removed");
            meshes.iter().map(|&m| world.mesh(m).material).collect::<Vec<_>>()
        };
        // as it was: a colour alone makes no material, and a picture alone a matte one
        let plain = load(&mut world, "plain", MODEL);
        assert!(plain[0].is_none() && plain[2].is_none());
        assert_eq!(world.materials[plain[1].expect("a picture")].surface, None);

        let said = MODEL
            .replace("[0.5,0.25,1,1]}}", "[0.5,0.25,1,1],\"metallicFactor\":0,\"roughnessFactor\":0.3}}")
            .replace(
                "{\"baseColorTexture\":{\"index\":0}}}",
                "{\"metallicRoughnessTexture\":{\"index\":0}},\"emissiveFactor\":[1,0,0]}",
            );
        let said = load(&mut world, "said", &said);
        let painted = &world.materials[said[0].expect("no picture, but it shines")];
        assert_eq!(painted.surface, Some(Surface { rough: 0.3, ..Surface::default() }));
        assert!((painted.color)().is_none() && painted.shine_map.is_none(), "white, its colour in the vertices");
        let mapped = &world.materials[said[1].expect("a picture of its shine")];
        assert_eq!(mapped.surface, Some(Surface { metal: 1.0, glow: [1.0, 0.0, 0.0], ..Surface::default() }));
        assert!(mapped.shine_map.is_some() && said[2].is_none());
    }

    #[test]
    fn a_model_whose_picture_of_its_shine_is_not_there_is_matte() {
        let file = std::env::temp_dir().join(format!("wayfire-gone-{}.gltf", std::process::id()));
        let gone = MODEL
            .replace("{\"index\":0}}}]", "{\"index\":0},\"metallicRoughnessTexture\":{\"index\":1}}}]")
            .replace("[{\"source\":0}]", "[{\"source\":0},{\"source\":1}]")
            .replace("==\"}],\n\"accessors\"", "==\"},{\"uri\":\"wayfire-gone_arm_1k.jpg\"}],\n\"accessors\"");
        std::fs::write(&file, gone).expect("written");
        let mut world = World::new();
        let meshes = load_model(&mut world, &file).expect("a model");
        std::fs::remove_file(&file).expect("removed");
        let found = &world.materials[world.mesh(meshes[1]).material.expect("a picture")];
        assert!((found.color)().is_some() && found.shine_map.is_none());
        assert_eq!(found.surface, None, "not bare metal: both factors are glTF's 1 with no picture of them");
    }

    #[test]
    fn a_lighter_copy_of_a_character_still_bends() {
        let file = std::env::temp_dir().join(format!("wayfire-light-{}.gltf", std::process::id()));
        std::fs::write(&file, MODEL).expect("written");
        let mut world = World::new();
        let skin = Skin::load(&mut world, &file).expect("a skin");
        std::fs::remove_file(&file).expect("removed");
        let (whole, light) = (world.mesh(skin.mesh), simplified(world.mesh(skin.mesh), 0.5));
        assert_eq!(light.pulled.len(), light.vertices.len(), "each vertex with its bones");
        for (v, pull) in light.vertices.iter().zip(&light.pulled) {
            let was = whole.vertices.iter().position(|w| w.pos == v.pos).expect("one of the whole");
            assert_eq!((pull.bones, pull.weights), (whole.pulled[was].bones, whole.pulled[was].weights));
        }
    }

    #[test]
    fn a_model_may_require_quantization_but_not_of_its_positions() {
        let file = std::env::temp_dir().join(format!("wayfire-quantized-{}.gltf", std::process::id()));
        let required = MODEL.replacen('{', r#"{"extensionsRequired":["KHR_mesh_quantization"],"#, 1);
        std::fs::write(&file, &required).expect("written");
        load_model(&mut World::new(), &file).expect("its attributes are floats");
        let packed = required.replacen(r#""componentType":5126"#, r#""componentType":5123"#, 1);
        std::fs::write(&file, packed).expect("written");
        assert!(load_model(&mut World::new(), &file).is_err());
        std::fs::remove_file(&file).expect("removed");
    }
}
