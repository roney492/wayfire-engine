//! Models from glTF files, and lighter copies of them for far away.

use std::error::Error;
use std::path::Path;

use image::RgbaImage;
use rapier3d::glamx::{Mat4, Vec3};

use crate::world::Picture;
use crate::{Mesh, Vertex, World};

pub(crate) const TEXTURE_LIMIT: u32 = 1024;

/// A .gltf or .glb file with the bytes of its buffers.
pub(crate) fn open(path: &Path) -> Result<(gltf::Gltf, Vec<Vec<u8>>), Box<dyn Error>> {
    let folder = path.parent().unwrap_or(Path::new("."));
    let file = gltf::Gltf::open(path).map_err(|e| format!("{}: {e}", path.display()))?;
    let mut buffers = Vec::new();
    for buffer in file.buffers() {
        buffers.push(match buffer.source() {
            gltf::buffer::Source::Bin => file.blob.clone().ok_or("the file has no binary part")?,
            gltf::buffer::Source::Uri(uri) => std::fs::read(folder.join(uri))?,
        });
    }
    Ok((file, buffers))
}

fn shrunk(picture: image::DynamicImage) -> RgbaImage {
    let picture = picture.to_rgba8();
    if picture.width() <= TEXTURE_LIMIT && picture.height() <= TEXTURE_LIMIT {
        return picture;
    }
    image::imageops::resize(&picture, TEXTURE_LIMIT, TEXTURE_LIMIT, image::imageops::FilterType::Triangle)
}

/// How to read one of a model's pictures later; none when its file is not there.
/// A cut-out picture that is a JPEG keeps its holes in a second file named like it with `_alpha_`
/// for `_diff_`, as Poly Haven ships them.
fn later(path: &Path, buffers: &[Vec<u8>], texture: gltf::Texture, cut_out: bool) -> Option<Picture> {
    let folder = path.parent().unwrap_or(Path::new("."));
    match texture.source().source() {
        gltf::image::Source::View { view, .. } => {
            let bytes = buffers.get(view.buffer().index())?.get(view.offset()..view.offset() + view.length())?.to_vec();
            Some(Box::new(move || image::load_from_memory(&bytes).ok().map(shrunk)))
        }
        gltf::image::Source::Uri { uri, .. } => {
            let file = folder.join(uri);
            if !file.is_file() {
                return None;
            }
            let holes = (cut_out && uri.contains("_diff_")).then(|| folder.join(uri.replace("_diff_", "_alpha_")));
            Some(Box::new(move || {
                let mut picture = shrunk(image::open(&file).ok()?);
                if let Some(holes) = holes.as_ref().and_then(|h| image::open(h).ok()) {
                    let size = picture.dimensions();
                    let holes = holes.resize_exact(size.0, size.1, image::imageops::FilterType::Triangle).to_luma8();
                    for (pixel, hole) in picture.pixels_mut().zip(holes.pixels()) {
                        pixel.0[3] = hole.0[0];
                    }
                }
                Some(picture)
            }))
        }
    }
}

fn color_later(path: &Path, buffers: &[Vec<u8>], material: &gltf::Material) -> Option<Picture> {
    let texture = material.pbr_metallic_roughness().base_color_texture()?.texture();
    later(path, buffers, texture, material.alpha_mode() == gltf::material::AlphaMode::Mask)
}

/// A material's colour picture, read now.
pub(crate) fn base_color(path: &Path, buffers: &[Vec<u8>], material: &gltf::Material) -> Option<RgbaImage> {
    color_later(path, buffers, material)?()
}

/// Every part of a model as a mesh of its own, placed as the file places it.
/// Returns the new meshes' ids.
pub fn load_model(world: &mut World, path: &Path) -> Result<Vec<usize>, Box<dyn Error>> {
    let (file, buffers) = open(path)?;
    let mut materials = std::collections::BTreeMap::new();
    let mut meshes = Vec::new();
    let scene = file.default_scene().or_else(|| file.scenes().next()).ok_or("no scene")?;
    let mut waiting: Vec<(gltf::Node, Mat4)> = scene.nodes().map(|n| (n, Mat4::IDENTITY)).collect();
    while let Some((node, parent)) = waiting.pop() {
        let place = parent * Mat4::from_cols_array_2d(&node.transform().matrix());
        waiting.extend(node.children().map(|child| (child, place)));
        for primitive in node.mesh().into_iter().flat_map(|m| m.primitives()) {
            let reader = primitive.reader(|b| buffers.get(b.index()).map(Vec::as_slice));
            let (Some(positions), Some(indices)) = (reader.read_positions(), reader.read_indices()) else { continue };
            let mut normals = reader.read_normals().into_iter().flatten();
            let mut uvs = reader.read_tex_coords(0).map(|t| t.into_f32()).into_iter().flatten();
            let vertices = positions
                .map(|p| Vertex {
                    pos: place.transform_point3(Vec3::from_array(p)).to_array(),
                    normal: place
                        .transform_vector3(Vec3::from_array(normals.next().unwrap_or([0.0, 1.0, 0.0])))
                        .normalize_or_zero()
                        .to_array(),
                    color: [1.0; 3],
                    uv: uvs.next().unwrap_or([0.0; 2]),
                })
                .collect();
            let material = primitive.material();
            let picture = *materials.entry(material.index()).or_insert_with(|| {
                let id = world.add_material_later(color_later(path, &buffers, &material)?);
                world.materials[id].normal =
                    material.normal_texture().and_then(|n| later(path, &buffers, n.texture(), false));
                Some(id)
            });
            meshes.push(world.add_mesh(Mesh::new(vertices, indices.into_u32().collect(), picture)));
        }
    }
    Ok(meshes)
}

/// A copy with about `ratio` of the triangles, for drawing far away.
pub fn simplified(mesh: &Mesh, ratio: f32) -> Mesh {
    let bytes: &[u8] = bytemuck::cast_slice(&mesh.vertices);
    let shape = meshopt::VertexDataAdapter::new(bytes, size_of::<Vertex>(), 0).expect("positions come first");
    let target = ((mesh.indices.len() as f32 * ratio) as usize / 3 * 3).max(12);
    let mut indices =
        meshopt::simplify(&mesh.indices, &shape, target, 0.08, meshopt::SimplifyOptions::empty(), None);
    // seams in the picture can stop the careful method early; the rough one does not care about them
    if indices.len() > target * 2 {
        indices = meshopt::simplify_sloppy(&mesh.indices, &shape, target, 0.2, None);
    }
    let mut kept = std::collections::BTreeMap::new();
    let mut vertices = Vec::new();
    for i in &mut indices {
        *i = *kept.entry(*i).or_insert_with(|| {
            vertices.push(mesh.vertices[*i as usize]);
            vertices.len() as u32 - 1
        });
    }
    Mesh::new(vertices, indices, mesh.material)
}
