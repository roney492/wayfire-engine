//! A model as a `.glb` file, which any program that reads glTF opens.

use std::path::Path;

use serde_json::{Value, json};

use super::Model;
use super::solid::Welded;

/// The bytes of a file: a node for each part, at its pivot, and in its `extras` how it turns.
pub fn glb(model: &Model) -> Result<Vec<u8>, String> {
    let mut data: Vec<u8> = Vec::new();
    let (mut views, mut accessors, mut materials) = (Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Value>::new());
    let (mut images, mut textures, mut meshes, mut nodes) = (Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Value>::new(), Vec::<Value>::new());
    fn put(data: &mut Vec<u8>, views: &mut Vec<Value>, bytes: &[u8]) -> usize {
        data.resize(data.len().next_multiple_of(4), 0);
        views.push(json!({"buffer": 0, "byteOffset": data.len(), "byteLength": bytes.len()}));
        data.extend(bytes);
        views.len() - 1
    }
    let mut made: Vec<(String, usize)> = Vec::new();
    for piece in &model.pieces {
        let mut primitives = Vec::new();
        for drawn in model.drawn(piece, &Welded::new(&piece.solid)) {
            let paint = &model.paints[drawn.paint];
            let stuff = paint.stuff();
            let material = match made.iter().find(|m| m.0 == stuff) {
                Some(m) => m.1,
                None => {
                    let mut picture = |file: &Option<std::path::PathBuf>| -> Result<Option<Value>, String> {
                        let Some(file) = file else { return Ok(None) };
                        let bytes = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
                        let kind = if bytes.starts_with(&[0xff, 0xd8]) { "image/jpeg" } else { "image/png" };
                        let view = put(&mut data, &mut views, &bytes);
                        images.push(json!({"bufferView": view, "mimeType": kind}));
                        textures.push(json!({"source": images.len() - 1}));
                        Ok(Some(json!({"index": textures.len() - 1})))
                    };
                    let mut one = json!({"pbrMetallicRoughness": {"metallicFactor": paint.metal, "roughnessFactor": paint.rough}, "emissiveFactor": paint.glow});
                    if let Some(found) = picture(&paint.picture)? {
                        one["pbrMetallicRoughness"]["baseColorTexture"] = found;
                    }
                    if let Some(found) = picture(&paint.relief)? {
                        one["normalTexture"] = found;
                    }
                    materials.push(one);
                    made.push((stuff, materials.len() - 1));
                    materials.len() - 1
                }
            };
            let count = drawn.vertices.len();
            let mut lane = |values: Vec<f32>, kind: &str| {
                let view = put(&mut data, &mut views, bytemuck::cast_slice(&values));
                accessors.push(json!({"bufferView": view, "componentType": 5126, "count": count, "type": kind}));
                accessors.len() - 1
            };
            let of = |what: fn(&crate::Vertex) -> &[f32]| drawn.vertices.iter().flat_map(what).copied().collect::<Vec<f32>>();
            let positions = lane(of(|v| &v.pos), "VEC3");
            let (normals, colors, uvs) = (lane(of(|v| &v.normal), "VEC3"), lane(of(|v| &v.color), "VEC3"), lane(of(|v| &v.uv), "VEC2"));
            let reach = |by: fn(f32, f32) -> f32, from: f32| -> [f32; 3] { std::array::from_fn(|i| drawn.vertices.iter().map(|v| v.pos[i]).fold(from, by)) };
            accessors[positions]["min"] = json!(reach(f32::min, f32::MAX));
            accessors[positions]["max"] = json!(reach(f32::max, f32::MIN));
            let view = put(&mut data, &mut views, bytemuck::cast_slice(&drawn.indices));
            accessors.push(json!({"bufferView": view, "componentType": 5125, "count": drawn.indices.len(), "type": "SCALAR"}));
            primitives.push(json!({"attributes": {"POSITION": positions, "NORMAL": normals, "COLOR_0": colors, "TEXCOORD_0": uvs}, "indices": accessors.len() - 1, "material": material}));
        }
        meshes.push(json!({"name": piece.name, "primitives": primitives}));
        let mut node = json!({"name": piece.name, "mesh": meshes.len() - 1, "translation": piece.pivot.to_array()});
        if let Some((axis, range)) = piece.turns {
            node["extras"] = json!({"turns": {"axis": axis.to_array(), "degrees": range}});
        }
        nodes.push(node);
    }
    data.resize(data.len().next_multiple_of(4), 0);
    let mut head = json!({
        "asset": {"version": "2.0", "generator": "Wayfire Engine"}, "scene": 0,
        "scenes": [{"nodes": (0..nodes.len()).collect::<Vec<_>>()}],
        "nodes": nodes, "meshes": meshes, "materials": materials,
        "accessors": accessors, "bufferViews": views, "buffers": [{"byteLength": data.len()}],
    });
    // an empty list is not allowed
    if !images.is_empty() {
        (head["images"], head["textures"]) = (json!(images), json!(textures));
    }
    let mut head = head.to_string().into_bytes();
    head.resize(head.len().next_multiple_of(4), b' ');
    let mut out = Vec::new();
    let long = 12 + 8 + head.len() + 8 + data.len();
    for word in [0x4654_6c67, 2, long as u32, head.len() as u32, 0x4e4f_534a] {
        out.extend(u32::to_le_bytes(word));
    }
    out.extend(head);
    for word in [data.len() as u32, 0x004e_4942] {
        out.extend(u32::to_le_bytes(word));
    }
    out.extend(data);
    Ok(out)
}

pub fn write(model: &Model, to: &Path) -> Result<(), String> {
    std::fs::write(to, glb(model)?).map_err(|e| format!("{}: {e}", to.display()))
}
