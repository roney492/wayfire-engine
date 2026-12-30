//! Draws a world: colour and, beside it, which thing each pixel is.

use std::cell::RefCell;
use std::collections::HashMap;
use std::path::{Path, PathBuf};

use image::RgbaImage;
use rapier3d::glamx::{Mat4, Vec3, Vec4, camera};

use crate::cost::{self, MESH, PICTURE, PROBE, TARGET, of_kind};
use crate::crowd::{Kind, Sorted};
use crate::hud::Painter;
use crate::pack::{self, Key, Packed};
use crate::water::{CONTACTS, DROPS, RINGS};
use crate::weather::{OPEN_MAP, OPEN_REACH, OPEN_STEP, rain_view};
use crate::world::{Material, Picture, Pulled};
use crate::{Graphics, Lamp, Look, Mesh, Vertex, World};

mod bounce;
#[cfg(test)]
mod plain;
#[cfg(test)]
mod windy;

/// A pane with a lamp behind it, as the shader is told: one past `Look::Glass`.
const LIT_PANE: u32 = Look::Glass as u32 + 1;
/// Added to the look of what gives way to people.
const BENDS: u32 = 16;
/// And to that of a character whose clothes show what they have been through: a matrix just before its
/// bones says what.
const WORN: u32 = 32;
/// And to that of one whose hair and clothes swing: matrices just before its bones, after that, say how far.
const HAIR: u32 = 64;
/// Over this many bits of it, how many things press on one whose skin gives (`soft`): as many matrices, before all of those.
const PRESSED: u32 = 16;
/// Drawn lit, as something picked is.
const PICKED: u32 = 128;
/// Drawn blinking white, as something just hit is.
const HIT: u32 = 256;
/// Bent by a wave as it is drawn: its vertices say which way and how much, where others have the
/// middle of their piece.
const WAVES: u32 = 512;
/// Near enough for hairs to be drawn over its hair, which is darker under them.
const STRANDS: u32 = 1024;
/// Gives to the wind as it is drawn (`World::sways`): how is in its wave.
const SWAYS: u32 = 2048;
/// As many people as leaves give way to at once, the nearest to the camera, no farther off than
/// this, and as many capsules as they have between them.
const PEOPLE: usize = 8;
const NEAR_PEOPLE: f32 = 45.0;
const LIMBS: usize = 128;
const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const IDS: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
/// How open each pixel's corner is, before it is smoothed.
/// Metres beyond which water is too far off to show what it mirrors.
const MIRROR_REACH: f32 = 220.0;
/// The mirrored picture is this many times smaller than the view, each way: ripples hide it.
const MIRROR_SHRINK: u32 = 3;
/// Nothing with less than this round it is mirrored, in metres.
const MIRROR_LEAST: f32 = 1.2;
/// Metres within which steep ground is drawn as the broken rock it is, on high graphics and on low.
const CRAG_REACH: [f32; 2] = [40.0, 12.0];
/// Tiles of it kept on the card when they are not drawn, for one who looks about.
const CRAGS_KEPT: usize = 24;
const SHADE: wgpu::TextureFormat = wgpu::TextureFormat::Rg16Float;
const TEXTURE: u32 = 1024;
pub(crate) const SHADOW_MAP: u32 = 2048;
/// Half the width of the two squares round the player that shadows are drawn for, in metres:
/// a sharp one close by and a coarse one out to the hills.
const SHADOW_REACH: [f32; 2] = [45.0, 220.0];
/// The wide square holds only what never moves, so it is drawn again only when the player has
/// gone this far.
const FAR_STEP: f32 = 10.0;
/// How far past a square's side its shadows are looked for, toward the light and away.
const SHADOW_DEEP: f32 = 150.0;
/// A kept shadow picture still serves while the sun is within this angle, in radians, of where it
/// was when the picture was drawn: a running day moves it a little every step.
const SUN_STEP: f32 = 0.00175;
/// As many lamps as are lit at once, the nearest to the camera: fully to the first of these
/// distances from it, and not at all past the second.
const LAMPS: usize = 8;
const LAMP_FADE: [f32; 2] = [28.0, 36.0];
/// One that reaches farther than so many metres is a floodlight, and what it lights is seen from so many times
/// as much farther off as it reaches past them.
const FLOODS: [f32; 2] = [40.0, 1.5];
/// Bones of all the skinned things drawn in a frame, after a first run of unmoved ones for those
/// not in a pose.
// ponytail: a fixed store, 1 MB and room for 390 people of 41 bones; grow it on demand if a game has more
const BONES: usize = 16384;
const UNMOVED: usize = 256;
/// The bones that can be posed at once, over all the characters.
pub(crate) const POSABLE: usize = BONES - UNMOVED;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Uniforms {
    view_proj: [[f32; 4]; 4],
    inverse: [[f32; 4]; 4],
    light: [[f32; 4]; 4],
    far_light: [[f32; 4]; 4],
    sun: [f32; 4],
    eye: [f32; 4],
    sky_light: [f32; 4],
    ground_light: [f32; 4],
    /// Each lamp: where and how far it reaches, its colour and the sky's share, its room.
    lamps: [[[f32; 4]; 4]; LAMPS],
    /// How many of those there are.
    lamp_count: [u32; 4],
    /// The colour and strength of the sun's light, or the moon's.
    sun_color: [f32; 4],
    /// The sky at an hour: overhead (w is 1 when it is worked out and not the photograph), along the
    /// horizon (w is how far into the night it is), the glow toward a low sun and where that is.
    zenith: [f32; 4],
    horizon: [f32; 4],
    /// The w of `glow` is how much of the sun leaves let through (`Quality::leaf_glow`).
    glow: [f32; 4],
    /// (its w: whether the picture is graded after)
    real_sun: [f32; 4],
    /// What leaves give way to: how many people, a ball round each, where each one's capsules are
    /// in the list (first and count), and the list: an end and the radius, then the other end.
    people: [u32; 4],
    balls: [[f32; 4]; PEOPLE],
    spans: [[u32; 4]; PEOPLE],
    limbs: [[[f32; 4]; 2]; LIMBS],
    /// The water, as `World::water_told` gives it.
    water: [f32; 4],
    rings: [[f32; 4]; RINGS],
    contacts: [[f32; 4]; CONTACTS],
    /// The rain's view of what it reaches; the way it falls and how many metres deep that view is;
    /// how far drops and flakes have blown (`World::blown`).
    open: [[f32; 4]; 4],
    falling: [f32; 4],
    blown: [f32; 4],
    /// The rain, how wet the ground is, the cloud, and how dark it is by night or by cloud.
    weather: [f32; 4],
    /// How much thicker the haze is, the seconds that drops have fallen, the falling snow and the lying.
    haze: [f32; 4],
    /// The fog of war, as `World::fog_told` gives it.
    fog: [f32; 4],
    /// The sea's waves, its colour and the ground's, as `World::shore_told` gives them.
    shore: [[f32; 4]; 6],
    /// The game's own light (`World::light`): 1 when there is one, how thick its fog is and how much
    /// light is white; the way to its second light and that light's colour; the light from all round;
    /// what its fog fades into; and what is behind everything.
    own: [f32; 4],
    fill: [f32; 4],
    fill_color: [f32; 4],
    ambient: [f32; 4],
    mist: [f32; 4],
    background: [f32; 4],
    /// The light on edges; how strong the dancing light is, one over the size of its patches, its
    /// speed and the height it is under; and the way the camera looks, with 1 when it has no perspective.
    rim: [f32; 4],
    caustic: [f32; 4],
    gaze: [f32; 4],
    /// What grows over the ground, as `World::cover_told` gives it.
    cover: [[f32; 4]; 3],
    /// The wind on what grows, as `World::wind_told` gives it.
    wind: [f32; 4],
}

const PER_VERTEX: [wgpu::VertexAttribute; 5] =
    wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3, 3 => Float32x2, 13 => Float32x3];
const PER_THING: [wgpu::VertexAttribute; 8] = wgpu::vertex_attr_array![
    4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Float32x4, 8 => Uint32x2, 9 => Uint32, 14 => Float32x4, 15 => Float32x4
];
const PER_PULL: [wgpu::VertexAttribute; 3] = wgpu::vertex_attr_array![10 => Uint16x4, 11 => Float32x4, 12 => Float32];

/// What a pipeline is given of a mesh: its vertices, each thing drawn of it, and for one with bones
/// what pulls each vertex.
fn vertex_layouts() -> [Option<wgpu::VertexBufferLayout<'static>>; 3] {
    let layout = |array_stride: usize, step_mode, attributes| Some(wgpu::VertexBufferLayout { array_stride: array_stride as u64, step_mode, attributes });
    [
        layout(size_of::<Drawn>(), wgpu::VertexStepMode::Vertex, &PER_VERTEX[..]),
        layout(size_of::<Instance>(), wgpu::VertexStepMode::Instance, &PER_THING[..]),
        layout(size_of::<Pulled>(), wgpu::VertexStepMode::Vertex, &PER_PULL[..]),
    ]
}

/// The shader of a scene, for so many samples to a pixel.
fn scene_code(samples: u32) -> String {
    let mut code = concat!(include_str!("shader.wgsl"), include_str!("strands.wgsl"), include_str!("under.wgsl"), include_str!("shore.wgsl"), include_str!("cover.wgsl"), include_str!("wind.wgsl"), include_str!("render/bounce.wgsl")).to_string();
    if samples == 1 {
        // a pixel is a leaf's or it is not: by the half of it, or every leaf would be that much bigger
        code = code.replace("if cover <= 0.0 ", "if cover < 0.5 ");
    }
    code
}

fn scene_shader(device: &wgpu::Device, samples: u32) -> wgpu::ShaderModule {
    crate::loading::breathe();
    device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(scene_code(samples).into()) })
}

/// What the pipelines of a scene are made with: where, the shader, the layouts of a material, of what
/// the water mirrors in the place of one and of the light that comes off things, and what the card
/// has kept of compiling them before.
struct Forge<'a> {
    device: &'a wgpu::Device,
    shader: &'a wgpu::ShaderModule,
    layouts: [&'a wgpu::BindGroupLayout; 3],
    cache: Option<&'a wgpu::PipelineCache>,
}

impl Forge<'_> {
    #[allow(clippy::too_many_arguments)]
    fn pipeline(
        &self,
        frame: &wgpu::BindGroupLayout,
        vs: &str,
        fs: &str,
        buffers: &[Option<wgpu::VertexBufferLayout>],
        targets: &[Option<wgpu::ColorTargetState>],
        write: bool,
        compare: wgpu::CompareFunction,
        bias: wgpu::DepthBiasState,
        count: u32,
        cover: bool,
    ) -> wgpu::RenderPipeline {
        let [picture, mirror, bounce] = self.layouts;
        let layout = self.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            // the water has no material, and reads what it mirrors in the place of one; a shadow is not lit
            bind_group_layouts: &[Some(frame), Some(if fs == "fs_water" { mirror } else { picture }), Some(bounce).filter(|_| !vs.starts_with("vs_shadow"))],
            immediate_size: 0,
        });
        crate::loading::breathe();
        self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&layout),
            vertex: wgpu::VertexState { module: self.shader, entry_point: Some(vs), compilation_options: Default::default(), buffers },
            // both sides: leaves and grass are single sheets
            primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(write),
                depth_compare: Some(compare),
                stencil: Default::default(),
                bias,
            }),
            multisample: wgpu::MultisampleState { count, mask: !0, alpha_to_coverage_enabled: cover && count > 1 },
            // a shadow with no holes is only depth
            fragment: (!fs.is_empty()).then(|| wgpu::FragmentState {
                module: self.shader,
                entry_point: Some(fs),
                compilation_options: Default::default(),
                targets,
            }),
            multiview_mask: None,
            cache: self.cache,
        })
    }
}

/// The pipelines that are built for a number of samples to a pixel: those that draw into the scene,
/// and those that shade its corners from its depth.
pub(crate) struct Sampled {
    /// What they are built of: it is another for one sample (`scene_shader`).
    shader: wgpu::ShaderModule,
    ground: wgpu::RenderPipeline,
    verge: wgpu::RenderPipeline,
    mesh: wgpu::RenderPipeline,
    sky: wgpu::RenderPipeline,
    solid: wgpu::RenderPipeline,
    skinned: wgpu::RenderPipeline,
    strands: wgpu::RenderPipeline,
    glass: wgpu::RenderPipeline,
    water: wgpu::RenderPipeline,
    lid: wgpu::RenderPipeline,
    spray: wgpu::RenderPipeline,
    smoke: wgpu::RenderPipeline,
    clear: [wgpu::RenderPipeline; 2],
    unlit: [wgpu::RenderPipeline; 2],
    afloat: crate::under::Afloat,
    rain: [wgpu::RenderPipeline; 3],
    ao: [wgpu::RenderPipeline; 2],
    /// For what a game's own light falls on, where there is such a light.
    own: Option<[wgpu::RenderPipeline; 4]>,
}

impl Forge<'_> {
    fn sampled(&self, queue: &wgpu::Queue, frame_layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat, ids: bool, samples: u32, own: bool) -> Sampled {
        let pulled = vertex_layouts();
        let buffers = &pulled[..2];
        // ids cannot be drawn with more than one sample, so a smoothed picture goes without
        let colour = [Some(format.into()), Some(IDS.into())];
        let colour = &colour[..if ids { 2 } else { 1 }];
        let less = wgpu::CompareFunction::Less;
        let flat = wgpu::DepthBiasState::default();
        let always = wgpu::CompareFunction::Always;
        // panes are mixed over what is behind them, and leave its depth and its id alone
        let see_through = [
            Some(wgpu::ColorTargetState {
                format,
                blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                write_mask: wgpu::ColorWrites::ALL,
            }),
            Some(wgpu::ColorTargetState { format: IDS, blend: None, write_mask: wgpu::ColorWrites::empty() }),
        ];
        let see_through = &see_through[..colour.len()];
        // water and its spray give their colour already weighted by how much they cover, so that a
        // glint can add light and hide nothing
        let over = |ids: wgpu::ColorWrites| {
            [
                Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                }),
                Some(wgpu::ColorTargetState { format: IDS, blend: None, write_mask: ids }),
            ]
        };
        let (wet, spray) = (over(wgpu::ColorWrites::ALL), over(wgpu::ColorWrites::empty()));
        let (wet, spray) = (&wet[..colour.len()], &spray[..colour.len()]);
        let scene = |vs, fs, buffers: &[Option<wgpu::VertexBufferLayout>], targets, write, compare, cover| {
            self.pipeline(frame_layout, vs, fs, buffers, targets, write, compare, flat, samples, cover)
        };

        // corners are darkened afterwards, from the depth picture alone
        let mut ao_code = include_str!("ao.wgsl").to_string();
        if samples > 1 {
            ao_code = ao_code.replace("texture_depth_2d", "texture_depth_multisampled_2d");
        }
        let ao_shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(ao_code.into()),
        });
        let darken = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::Src,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::Zero,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
        };
        let ao_pipeline = |entry: &str, format, blend| {
            crate::loading::breathe();
            self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: None,
                vertex: wgpu::VertexState {
                    module: &ao_shader,
                    entry_point: Some("vs"),
                    compilation_options: Default::default(),
                    buffers: &[],
                },
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                fragment: Some(wgpu::FragmentState {
                    module: &ao_shader,
                    entry_point: Some(entry),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format, blend, write_mask: wgpu::ColorWrites::ALL })],
                }),
                multiview_mask: None,
                cache: self.cache,
            })
        };
        Sampled {
            shader: self.shader.clone(),
            ground: scene("vs", "fs_ground", buffers, colour, true, less, false),
            verge: scene("vs", "fs_verge", buffers, colour, true, less, true),
            mesh: scene("vs", "fs_mesh", buffers, colour, true, less, true),
            sky: scene("vs_sky", "fs_sky", &[], colour, false, always, false),
            solid: scene("vs", "fs_solid", buffers, colour, true, less, false),
            skinned: scene("vs_skinned", "fs_skinned", &pulled, colour, true, less, true),
            strands: scene("vs_strand", "fs_strand", &pulled, spray, false, less, false),
            glass: scene("vs", "fs_glass", buffers, see_through, false, less, false),
            water: scene("vs_water", "fs_water", buffers, wet, true, less, false),
            // what keeps the water out of a hull leaves its depth, and neither colour nor id
            lid: scene("vs", "fs_lid", buffers, spray, true, less, false),
            spray: scene("vs_spray", "fs_spray", &[], spray, false, less, false),
            smoke: scene("vs_smoke", "fs_smoke", buffers, spray, false, less, false),
            // what is seen through, and what is added as light: weighted by how solid it is, as spray is
            clear: [("vs_clear", buffers), ("vs_clear_skinned", &pulled[..])].map(|(vs, buffers)| scene(vs, "fs_clear", buffers, spray, false, less, false)),
            // what no light falls on: one that may have holes, and one that never drops a pixel
            unlit: [("fs_unlit", true), ("fs_unlit_solid", false)].map(|(fs, cover)| scene("vs", fs, buffers, colour, true, less, cover)),
            afloat: crate::under::Afloat::new(self.device, queue, |vs, fs, buffers| {
                self.pipeline(frame_layout, vs, fs, buffers, spray, false, less, flat, samples, false)
            }),
            rain: ["vs_drop", "vs_strike", "vs_flake"].map(|vs| scene(vs, "fs_drop", &[], spray, false, less, false)),
            ao: [ao_pipeline("fs", SHADE, None), ao_pipeline("fs_smooth", format, Some(darken))],
            own: own.then(|| self.own(frame_layout, format, ids, samples)),
        }
    }

    /// The pipelines for what a game's own light falls on and has no relief (`fs_own`): things that
    /// stand and things with bones, each with holes in its picture and without.
    fn own(&self, frame_layout: &wgpu::BindGroupLayout, format: wgpu::TextureFormat, ids: bool, samples: u32) -> [wgpu::RenderPipeline; 4] {
        let buffers = vertex_layouts();
        let colour = [Some(format.into()), Some(IDS.into())];
        let colour = &colour[..if ids { 2 } else { 1 }];
        let (less, flat) = (wgpu::CompareFunction::Less, wgpu::DepthBiasState::default());
        [("vs", 2, "fs_own"), ("vs", 2, "fs_own_solid"), ("vs_skinned", 3, "fs_own"), ("vs_skinned", 3, "fs_own_solid")]
            .map(|(vs, n, fs)| self.pipeline(frame_layout, vs, fs, &buffers[..n], colour, true, less, flat, samples, fs == "fs_own"))
    }
}

/// Those nearest the eye, as `Uniforms` takes them.
type Bodies = ([u32; 4], [[f32; 4]; PEOPLE], [[u32; 4]; PEOPLE], [[[f32; 4]; 2]; LIMBS]);

/// A vertex as the card has it: what a mesh says of it, and the middle of the piece it is part of.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Drawn {
    pub(crate) vertex: Vertex,
    pub(crate) piece: [f32; 3],
}

/// The piece each vertex is of, by one vertex of it: what hangs together by its triangles, vertices in
/// one place being one. A frond, a leaf or a blade of grass is such a piece, and bends as one. The
/// ground and what has bones bend by other means and are not looked into: they have none.
fn pieces(mesh: &Mesh) -> Vec<u32> {
    if !mesh.chunks.is_empty() || !mesh.pulled.is_empty() {
        return Vec::new();
    }
    let mut up: Vec<usize> = (0..mesh.vertices.len()).collect();
    fn root(up: &mut [usize], mut i: usize) -> usize {
        while up[i] != i {
            up[i] = up[up[i]];
            i = up[i];
        }
        i
    }
    let mut at = std::collections::HashMap::new();
    for (i, v) in mesh.vertices.iter().enumerate() {
        up[i] = *at.entry(v.pos.map(f32::to_bits)).or_insert(i);
    }
    for t in mesh.indices.chunks_exact(3) {
        for k in [1, 2] {
            let (a, b) = (root(&mut up, t[0] as usize), root(&mut up, t[k] as usize));
            up[a] = b;
        }
    }
    (0..up.len()).map(|i| root(&mut up, i) as u32).collect()
}

/// Each vertex with the middle of its piece, or with its own place in a mesh with none; one that waves
/// has in its place the way it swings, as long as its share of the way to the end that swings most.
fn drawn(mesh: &Mesh, pieces: &[u32]) -> Vec<Drawn> {
    if let Some(crate::world::Wave { along, across, low, long }) = mesh.wave {
        return mesh
            .vertices
            .iter()
            .map(|&vertex| {
                let at = Vec3::from_array(vertex.pos);
                let share = (at.dot(along) - low) / long;
                // what swells goes straight out from its middle line
                let way = across.unwrap_or_else(|| (at - along * at.dot(along)).normalize_or_zero());
                Drawn { vertex, piece: (way * share).to_array() }
            })
            .collect();
    }
    if pieces.is_empty() {
        return mesh.vertices.iter().map(|&vertex| Drawn { vertex, piece: vertex.pos }).collect();
    }
    let mut middles = vec![(Vec3::ZERO, 0.0f32); pieces.len()];
    for (v, &r) in mesh.vertices.iter().zip(pieces) {
        let middle = &mut middles[r as usize];
        *middle = (middle.0 + Vec3::from_array(v.pos), middle.1 + 1.0);
    }
    let piece = |r: u32| (middles[r as usize].0 / middles[r as usize].1).to_array();
    mesh.vertices.iter().zip(pieces).map(|(&vertex, &r)| Drawn { vertex, piece: piece(r) }).collect()
}

fn people_near(mut bodies: Vec<Vec<(Vec3, Vec3, f32, f32)>>, eye: Vec3) -> Bodies {
    let far = |body: &[(Vec3, Vec3, f32, f32)]| body.first().map_or(f32::MAX, |&(a, ..)| a.distance(eye));
    bodies.retain(|body| far(body) < NEAR_PEOPLE);
    bodies.sort_by(|a, b| far(a).total_cmp(&far(b)));
    let (mut balls, mut spans) = ([[0.0; 4]; PEOPLE], [[0; 4]; PEOPLE]);
    let mut limbs = [[[0.0; 4]; 2]; LIMBS];
    let (mut people, mut used) = (0, 0);
    for body in bodies.iter().take(PEOPLE) {
        let count = body.len().min(LIMBS - used);
        if count == 0 {
            continue;
        }
        let middle = body.iter().map(|&(a, b, ..)| (a + b) * 0.5).sum::<Vec3>() / body.len() as f32;
        let mut reach = 0.0f32;
        for (to, &(a, b, r, strength)) in limbs[used..].iter_mut().zip(&body[..count]) {
            reach = reach.max(a.distance(middle).max(b.distance(middle)) + r);
            *to = [a.extend(r).to_array(), b.extend(strength).to_array()];
        }
        balls[people] = middle.extend(reach).to_array();
        spans[people] = [used as u32, count as u32, 0, 0];
        (people, used) = (people + 1, used + count);
    }
    ([people as u32, 0, 0, 0], balls, spans, limbs)
}

/// Whether a pane at `at` shows a lamp's light: it does in the wall of a room with a lamp,
/// but to an eye indoors beside it, in that room or in the next, it is only glass.
fn pane_lit(lamps: &[Lamp], at: Vec3, eye: Vec3) -> bool {
    let holds = |l: &Lamp, p: Vec3, by: f32| p.cmpge(l.room[0] - by).all() && p.cmple(l.room[1] + by).all();
    // ponytail: "beside" is a room within this of the pane's origin, so one mesh can hold all
    // of a small building's panes; a large hall would want its panes told which rooms are theirs
    let beside = |l: &Lamp| at.distance(at.clamp(l.room[0], l.room[1])) < 6.0;
    lamps.iter().any(|l| holds(l, at, 0.4)) && !lamps.iter().any(|l| holds(l, eye, 0.0) && beside(l))
}

/// The lamps nearest the eye, as the shader takes them, each as strong as `strength` makes it.
/// An eye without perspective (`flat`) is as near to all of them as it could be.
fn lamps_near(lamps: &[Lamp], eye: Vec3, strength: f32, flat: bool) -> ([[[f32; 4]; 4]; LAMPS], u32) {
    let far = |l: &Lamp| if flat { 0.0 } else { l.at.distance(eye) };
    let more = |l: &Lamp| (l.reach - FLOODS[0]).max(0.0) * FLOODS[1];
    let mut near: Vec<(f32, &Lamp)> = lamps.iter().map(|l| (far(l), l)).filter(|&(d, l)| d < LAMP_FADE[1] + more(l)).collect();
    near.sort_by(|a, b| a.0.total_cmp(&b.0));
    let mut out = [[[0.0; 4]; 4]; LAMPS];
    for (to, &(d, lamp)) in out.iter_mut().zip(&near) {
        let share = ((LAMP_FADE[1] + more(lamp) - d) / (LAMP_FADE[1] - LAMP_FADE[0])).min(1.0);
        let [r, g, b] = lamp.color.map(|c| c * share * strength);
        *to = [
            lamp.at.extend(lamp.reach).to_array(),
            [r, g, b, 1.0 + (lamp.sky - 1.0) * share],
            lamp.room[0].extend(0.0).to_array(),
            lamp.room[1].extend(0.0).to_array(),
        ];
    }
    (out, near.len().min(LAMPS) as u32)
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Instance {
    model: [[f32; 4]; 4],
    id: u32,
    look: u32,
    /// Where a skinned thing's bones begin in the store.
    bones: u32,
    /// Multiplies its colours, and how solid it is.
    tint: [f32; 4],
    /// How far through its wave it is, how far it swings in its mesh's units, the radians of wave along
    /// it, and how much it glows.
    wave: [f32; 4],
}

struct Uploaded {
    /// Vertices and indices on the card, from the first time the mesh is drawn, and the bones that
    /// pull each vertex of a skinned one.
    buffers: Option<(wgpu::Buffer, wgpu::Buffer, Option<wgpu::Buffer>)>,
    count: u32,
    /// The same three of the hairs that grow on it, and how many indices, once it is near enough for them.
    strands: Option<([wgpu::Buffer; 3], u32)>,
    /// Distance of the farthest vertex from the mesh's origin.
    radius: f32,
    /// The heights of its lowest vertex and its highest.
    span: [f32; 2],
    /// The middle one of the three sides of the box round it: small for a stick or a blade.
    wide: f32,
    revision: u32,
    /// Its pieces, found the first time only its vertices change and kept: they hang together as they did.
    pieces: Option<Vec<u32>>,
    made: u32,
}

/// A run of instances of one mesh.
struct Run {
    mesh: usize,
    from: u32,
    to: u32,
    ground: bool,
    /// Drawn after the rest, over it.
    glass: bool,
    lid: bool,
    /// Drawn after all that is solid, over it, and before the glass.
    water: bool,
    /// Drawn last of all, soft and turned to the eye.
    smoke: bool,
    /// Which of the mesh's indices, when not all of them.
    part: Option<std::ops::Range<u32>>,
    /// The tile of steep ground drawn from its own mesh, in place of that part.
    crag: Option<usize>,
    /// Bent by its bones as it is drawn.
    skinned: bool,
    /// Some of it is bent out of somebody's way.
    bends: bool,
    /// Mixed over what is behind it, after all else: how deep in the view it is, 0 at the eye.
    sheer: Option<f32>,
    /// Of something that spins (spin.rs): its shadow is as faint as it is seen.
    faint: bool,
    /// No light falls on it.
    unlit: bool,
    /// The ragged edge of the ground.
    verge: bool,
    /// Nothing of it is grass, worn or bent out of a way: by a game's own light, `fs_own` draws it.
    lean: bool,
}

/// What the sky photograph says about the light.
struct Daylight {
    sun: Vec3,
    sky: Vec3,
    ground: Vec3,
}

struct Bound {
    frame: wgpu::BindGroup,
    /// The same as seen in the water.
    mirrored: wgpu::BindGroup,
    daylight: Daylight,
    plain: wgpu::BindGroup,
    /// What of the ground a side has ever seen, and sees now: a texel for each square of the fog.
    fog: wgpu::Texture,
    /// What `frame` and `mirrored` are made of besides what the renderer keeps: the ground's colours
    /// and relief, the sky, the roads, the fog and what is drawn close by, and how shadows are compared.
    views: [wgpu::TextureView; 6],
    compare: wgpu::Sampler,
}

/// What one frame asked of the card.
#[derive(Clone, Copy, Default)]
pub struct Stats {
    pub draws: u32,
    pub instances: u32,
    pub triangles: u64,
    pub shadow_triangles: u64,
}

/// A picture read back from the card.
pub struct Frame {
    pub rgba: Vec<u8>,
    /// For each pixel, what is there: a thing, a batch or grass, counted from one; zero is sky.
    pub ids: Vec<u32>,
}

/// The passes of a frame: near shadows, far ones, the scene, two that shade corners, the light
/// that is thrown back, and the grading.
const PASSES: usize = 7;
const GRADE: usize = PASSES - 1;

/// When each pass began and ended, as the card tells it.
struct Clock {
    marks: wgpu::QuerySet,
    told: wgpu::Buffer,
    /// The last mark read by `card_ms`.
    last: u64,
}

impl Clock {
    fn new(device: &wgpu::Device) -> Clock {
        let count = 2 * PASSES as u32;
        let marks = device.create_query_set(&wgpu::QuerySetDescriptor { label: None, ty: wgpu::QueryType::Timestamp, count });
        let usage = wgpu::BufferUsages::QUERY_RESOLVE | wgpu::BufferUsages::COPY_SRC;
        Clock { marks, told: buffer(device, count as u64 * 8, usage), last: 0 }
    }

    fn times(&self, pass: usize) -> wgpu::RenderPassTimestampWrites<'_> {
        let at = 2 * pass as u32;
        wgpu::RenderPassTimestampWrites {
            query_set: &self.marks,
            beginning_of_pass_write_index: Some(at),
            end_of_pass_write_index: Some(at + 1),
        }
    }

    /// The same for one that only counts and draws nothing.
    fn counts(&self, pass: usize) -> wgpu::ComputePassTimestampWrites<'_> {
        let at = 2 * pass as u32;
        wgpu::ComputePassTimestampWrites {
            query_set: &self.marks,
            beginning_of_pass_write_index: Some(at),
            end_of_pass_write_index: Some(at + 1),
        }
    }

    /// When each pass of the last frame began and ended, or of the last frame that had it.
    fn marks(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> [[u64; 2]; PASSES] {
        let size = self.told.size();
        let here = buffer(device, size, wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let mut encoder = device.create_command_encoder(&Default::default());
        encoder.copy_buffer_to_buffer(&self.told, 0, &here, 0, size);
        queue.submit([encoder.finish()]);
        here.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("the clock can be read"));
        device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        let marks: Vec<u64> = bytemuck::pod_collect_to_vec(&here.slice(..).get_mapped_range().expect("just mapped"));
        std::array::from_fn(|i| [marks[2 * i], marks[2 * i + 1]])
    }

    /// Milliseconds by pass, of the last frame.
    fn read(&self, device: &wgpu::Device, queue: &wgpu::Queue) -> [f32; PASSES] {
        self.marks(device, queue).map(|[from, to]| to.saturating_sub(from) as f32 * queue.get_timestamp_period() / 1e6)
    }
}

/// What still water mirrors: the scene seen from under it, at a third of the size each way.
struct Mirror {
    size: (u32, u32),
    /// With many samples to a pixel, what is drawn into and then averaged into `picture`.
    many: Option<wgpu::TextureView>,
    picture: wgpu::TextureView,
    ids: Option<wgpu::TextureView>,
    depth: wgpu::TextureView,
    /// `picture`, as the water reads it.
    read: wgpu::BindGroup,
}

/// The view from the other side of water at `level`, and what of the world it needs: its near plane
/// is the water, so that what lies under is not in the way. Left and right are swapped, which keeps
/// every triangle turning the way it did; the water reads the picture swapped back. What is mirrored
/// is turned over about the height `about`: the level too, unless places are told from the eye.
fn mirrored(view_proj: Mat4, about: f32, level: f32) -> (Mat4, Mat4) {
    let about = Mat4::from_translation(Vec3::Y * 2.0 * about) * Mat4::from_scale(Vec3::new(1.0, -1.0, 1.0));
    let plain = Mat4::from_scale(Vec3::new(-1.0, 1.0, 1.0)) * view_proj * about;
    let water = Vec4::new(0.0, 1.0, 0.0, -level);
    let inverse = plain.inverse();
    let toward = inverse.transpose() * water;
    let far = inverse * Vec4::new(toward.x.signum(), toward.y.signum(), 1.0, 1.0);
    let depth = water / water.dot(far);
    let mut rows = plain.transpose();
    rows.z_axis = depth;
    (rows.transpose(), plain)
}

/// Whether any of the water is in front of the camera, and near enough to show what it mirrors.
fn water_shows(world: &World, frustum: &[Vec4; 6], eye: Vec3, runs: &[Run]) -> bool {
    runs.iter().filter(|r| r.water).any(|run| {
        let vertices = &world.meshes[run.mesh].vertices;
        let skip = (vertices.len() / 3000).max(1);
        vertices.iter().step_by(skip).any(|v| {
            // the surface is where the thing is, and its points lie as they are in the world
            let at = Vec3::from_array(v.pos);
            at.distance(eye) < MIRROR_REACH && seen(frustum, at, 8.0)
        })
    })
}

pub struct Renderer {
    /// Only while `measure` looks.
    clock: Option<Clock>,
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) format: wgpu::TextureFormat,
    ground_pipeline: wgpu::RenderPipeline,
    verge_pipeline: wgpu::RenderPipeline,
    mesh_pipeline: wgpu::RenderPipeline,
    glass_pipeline: wgpu::RenderPipeline,
    smoke_pipeline: wgpu::RenderPipeline,
    /// What is seen through or added as light, of things that do not bend and of those that do.
    clear_pipelines: [wgpu::RenderPipeline; 2],
    /// What no light falls on, with holes and without.
    unlit_pipelines: [wgpu::RenderPipeline; 2],
    sky_pipeline: wgpu::RenderPipeline,
    water_pipeline: wgpu::RenderPipeline,
    lid_pipeline: wgpu::RenderPipeline,
    mirror_layout: wgpu::BindGroupLayout,
    mirror: Option<Mirror>,
    mirror_uniforms: wgpu::Buffer,
    spray_pipeline: wgpu::RenderPipeline,
    afloat: crate::under::Afloat,
    /// Drops in the air, where they strike, and flakes.
    rain_pipelines: [wgpu::RenderPipeline; 3],
    shadow_pipeline: wgpu::RenderPipeline,
    /// The same two for skinned things.
    skinned_pipelines: [wgpu::RenderPipeline; 2],
    /// The hairs over a character's hair.
    strand_pipeline: wgpu::RenderPipeline,
    bones: wgpu::Buffer,
    frame_layout: wgpu::BindGroupLayout,
    picture_layout: wgpu::BindGroupLayout,
    uniforms: wgpu::Buffer,
    /// The same, with the far square's view where the shadow pass looks for it.
    far_uniforms: wgpu::Buffer,
    /// And with the rain's.
    open_uniforms: wgpu::Buffer,
    /// Corner shade: worked out into `shade`, then smoothed over the frame.
    ao_pipelines: [wgpu::RenderPipeline; 2],
    /// A picture for `ao_pipelines`, and the size it was made at.
    shade: Option<((u32, u32), wgpu::TextureView)>,
    /// The game's text and rectangles.
    pub(crate) painter: Painter,
    /// Where the wide shadow picture was drawn from, the world's `still` count then and where the
    /// light came from.
    far_drawn: Option<(Vec3, Mat4, u64, Vec3)>,
    /// The last frame's list of instances, kept for the room it takes.
    gathered: Vec<Instance>,
    /// Tiles of broken rock on the card: when each was last drawn, its vertices, indices and how many.
    crags: std::collections::HashMap<usize, (u64, wgpu::Buffer, wgpu::Buffer, u32)>,
    /// Pictures drawn so far.
    drawn: u64,
    /// Where the picture of what the rain reaches was drawn from, its view, the world's `still` count
    /// then and the way the rain fell.
    open_drawn: Option<(Vec3, Mat4, u64, Vec3)>,
    open_map: wgpu::TextureView,
    sampler: wgpu::Sampler,
    shadow_binding: [wgpu::BindGroup; 3],
    /// Each square's depth picture to draw into, and both together to read.
    shadow_layers: [wgpu::TextureView; 2],
    shadow_map: wgpu::TextureView,
    instances: wgpu::Buffer,
    bound: Option<Bound>,
    meshes: Vec<Uploaded>,
    /// By material, whether it has no holes in it, and whether it has neither relief nor a picture of what glows.
    pictures: Vec<(wgpu::BindGroup, bool, bool)>,
    /// Every picture there, by what is in it, and whether it has no holes.
    pub(crate) there: RefCell<HashMap<(Key, pack::Kind, bool), (wgpu::TextureView, bool)>>,
    /// Whether the card reads pictures in blocks.
    blocks: bool,
    /// For what has no holes in its picture and bends for nobody: in the view, and its shadow.
    solid_pipelines: [wgpu::RenderPipeline; 2],
    /// Samples per pixel: 4 for the window, 1 where `look` needs to know what each pixel is.
    pub(crate) samples: u32,
    stats: Stats,
    /// The name of the software adapter drawn with, when it is not a graphics card.
    pub(crate) software: Option<String>,
    /// The name of what draws.
    pub(crate) card: String,
    /// Whether it tells what each pixel is, as `capture` needs.
    pub(crate) ids: bool,
    /// The side of the shadow map it was built with.
    pub(crate) shadow_side: u32,
    /// Whether a window can be painted on without sRGB.
    pub(crate) views: bool,
    /// Targets for a scene drawn at another size than the picture.
    pub(crate) scaled: Option<crate::quality::Scaled>,
    /// The game has a light of its own (`fit` sees it): nothing then reads the depth of a scene once it
    /// is drawn, and `depth_view` gives one that need not be kept.
    pub(crate) lone: bool,
    /// What grades a scene, once one has been.
    pub(crate) grader: Option<crate::grade::Grader>,
    bounce: bounce::Bounce,
    /// Which world's things are on the card: `World::made`.
    pub(crate) world: u64,
    shader: wgpu::ShaderModule,
    /// For what a game's own light falls on and has no relief (`fs_own`): things that stand and
    /// things with bones, each with holes in its picture and without. Made when first wanted.
    own_pipelines: Option<[wgpu::RenderPipeline; 4]>,
    /// Pipelines for another number of samples to a pixel, being built on a thread of their own.
    pub(crate) soon: Option<(u32, std::thread::JoinHandle<Sampled>)>,
    /// What the card has compiled of pipelines and the file it is kept in, and whether there is
    /// anything new in it to write there.
    pub(crate) kept: Option<(wgpu::PipelineCache, PathBuf)>,
    unkept: bool,
}

/// The graphics card, or, with none or when `software` asks, the system's software adapter.
fn adapter(
    instance: &wgpu::Instance,
    surface: Option<&wgpu::Surface>,
    software: bool,
) -> Result<wgpu::Adapter, String> {
    let ask = |force_fallback_adapter| {
        pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            // `WAYFIRE_CARD=low` takes the weaker card of two, to measure what a frame costs on it
            power_preference: if std::env::var("WAYFIRE_CARD").is_ok_and(|said| said == "low") {
                wgpu::PowerPreference::LowPower
            } else {
                wgpu::PowerPreference::HighPerformance
            },
            compatible_surface: surface,
            force_fallback_adapter,
            ..Default::default()
        }))
    };
    match (!software).then(|| ask(false)) {
        Some(Ok(card)) => Ok(card),
        _ => ask(true).map_err(|e| format!("no graphics adapter, not even a software one: {e}")),
    }
}

pub(crate) fn projection(eye: Vec3, target: Vec3, aspect: f32) -> Mat4 {
    zoomed(eye, target, aspect, 1.0, Mat4::IDENTITY)
}

/// The same with things `zoom` times as near, and what is seen turned by `leant` about the way it looks.
fn zoomed(eye: Vec3, target: Vec3, aspect: f32, zoom: f32, leant: Mat4) -> Mat4 {
    // a camera taken over may look straight down, where "up the screen" cannot be up
    let up = if (target - eye).normalize_or_zero().y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
    let fov = 2.0 * (30f32.to_radians().tan() / zoom.max(0.1)).atan();
    camera::rh::proj::directx::perspective(fov, aspect, 0.1, 2000.0)
        * leant
        * camera::rh::view::look_at_mat4(eye, target, up)
}

/// What the world's camera sees, in a picture `aspect` times as wide as it is high.
pub(crate) fn view_of(world: &World, aspect: f32) -> Mat4 {
    let (eye, target) = world.camera();
    seen_from(world, eye, target, aspect)
}

/// The same with the camera's eye and what it looks at told from any place, as from the eye itself.
fn seen_from(world: &World, eye: Vec3, target: Vec3, aspect: f32) -> Mat4 {
    let zoom = world.camera.zoom;
    let leant = Mat4::from_rotation_z(if world.eye.is_none() { world.camera.roll } else { 0.0 });
    let Some(height) = world.camera.ortho else { return zoomed(eye, target, aspect, zoom, leant) };
    let up = if (target - eye).normalize_or_zero().y.abs() > 0.999 { Vec3::Z } else { Vec3::Y };
    let high = (height / zoom.max(0.1)).max(1e-3) * 0.5;
    camera::rh::proj::directx::orthographic(-high * aspect, high * aspect, -high, high, 0.0, 20.0 * height.max(1e-3))
        * leant
        * camera::rh::view::look_at_mat4(eye, target, up)
}

/// Half the width of the two squares shadows are drawn for. An eye without perspective sees as much
/// however far off it is, so its close square takes in all of its view.
fn shadow_reach(world: &World, aspect: f32) -> [f32; 2] {
    let wide = world.camera.ortho.map_or(0.0, |height| height * aspect.max(1.0) * 0.55);
    [SHADOW_REACH[0].max(wide), SHADOW_REACH[1].max(4.0 * wide)]
}

/// Where a thing's mesh is drawn now.
pub(crate) fn model_of(world: &World, thing: usize) -> Mat4 {
    let thing = &world.things[thing];
    let pose = world.physics.bodies[thing.body].position();
    Mat4::from_rotation_translation(pose.rotation, pose.translation) * thing.local
}

/// The sun's view of the square round `at`, moved in whole texels so shadow edges do not crawl.
fn sun_view(sun: Vec3, at: Vec3, reach: f32, side: u32) -> Mat4 {
    let view = camera::rh::view::look_at_mat4(sun * 100.0, Vec3::ZERO, Vec3::Y);
    // with no shadows the map is one texel, which would move the square in great leaps
    let texel = 2.0 * reach / side.max(SHADOW_MAP / 2) as f32;
    let c = (view.transform_point3(at) / texel).floor() * texel;
    // deep enough for a hill to shade the square from outside it
    let (r, deep) = (reach, reach + SHADOW_DEEP);
    camera::rh::proj::directx::orthographic(c.x - r, c.x + r, c.y - r, c.y + r, -c.z - deep, -c.z + deep) * view
}

/// The six sides of what the camera sees; a point is inside a side when its dot with it is positive.
fn sides(view_proj: Mat4) -> [Vec4; 6] {
    let m = view_proj.transpose();
    let (x, y, z, w) = (m.x_axis, m.y_axis, m.z_axis, m.w_axis);
    [w + x, w - x, w + y, w - y, z, w - z].map(|p| p / p.truncate().length())
}

/// The first `count` lamps with those whose light falls on anything the camera sees put first, in the
/// order they were in, and how many those are: no pixel need ask the rest.
fn lamps_in_view(sides: &[Vec4; 6], lamps: &mut [[[f32; 4]; 4]; LAMPS], count: u32) -> u32 {
    let lamps = &mut lamps[..count as usize];
    // (false is before true, and what is alike stays in order)
    let hidden = |[_, _, low, high]: &[[f32; 4]; 4]| {
        // the corner of its box that is farthest in, for each side of the view
        sides.iter().any(|p| (0..3).map(|k| p[k] * if p[k] > 0.0 { high[k] } else { low[k] }).sum::<f32>() + p.w < 0.0)
    };
    lamps.sort_by_key(hidden);
    lamps.iter().filter(|l| !hidden(l)).count() as u32
}

fn seen(sides: &[Vec4; 6], at: Vec3, radius: f32) -> bool {
    sides.iter().all(|p| p.truncate().dot(at) + p.w > -radius)
}

/// Whether the shadow of something at `at` can fall on anything the camera sees: whether what it
/// sweeps, away from the light and as far as the close square is deep, comes into view.
fn shades_seen(sides: &[Vec4; 6], at: Vec3, radius: f32, sun: Vec3, reach: f32) -> bool {
    let end = at - sun * 2.0 * (reach + SHADOW_DEEP);
    // the edge is soft, and looked for a little off the surface
    let radius = radius + 0.5;
    sides.iter().all(|p| p.truncate().dot(at).max(p.truncate().dot(end)) + p.w > -radius)
}

/// Whether something at `at` is near enough to somebody to be bent out of their way.
fn beside_people((people, balls, ..): &Bodies, at: Vec3, radius: f32) -> bool {
    balls[..people[0] as usize].iter().any(|&[x, y, z, r]| at.distance(Vec3::new(x, y, z)) < r + radius + 0.1)
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: cost::label(None), size, usage, mapped_at_creation: false })
}

pub(crate) fn filled(device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    crate::loading::breathe();
    let b = buffer(device, data.len().max(4) as u64, usage | wgpu::BufferUsages::COPY_DST);
    queue.write_buffer(&b, 0, data);
    b
}

pub(crate) fn target(
    device: &wgpu::Device,
    (width, height): (u32, u32),
    format: wgpu::TextureFormat,
    usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: cost::label(Some(TARGET)),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage,
        // the game's text is painted on without sRGB
        view_formats: &[format.remove_srgb_suffix()],
        texture_binding_view_dimension: None,
    })
}

/// The next mip level down. Each colour counts for as much as it is solid, so that what is cut
/// away does not darken the edges of leaves.
pub(crate) fn halved(picture: &RgbaImage) -> RgbaImage {
    let (width, height) = picture.dimensions();
    RgbaImage::from_fn((width / 2).max(1), (height / 2).max(1), |x, y| {
        let (mut sum, mut weights) = ([0.0f32; 4], 0.0);
        for (dx, dy) in [(0, 0), (1, 0), (0, 1), (1, 1)] {
            let p = picture.get_pixel((x * 2 + dx).min(width - 1), (y * 2 + dy).min(height - 1)).0;
            let weight = p[3] as f32 + 0.5;
            for c in 0..3 {
                sum[c] += p[c] as f32 * weight;
            }
            sum[3] += p[3] as f32;
            weights += weight;
        }
        let channel = |v: f32| (v + 0.5) as u8;
        image::Rgba([channel(sum[0] / weights), channel(sum[1] / weights), channel(sum[2] / weights), channel(sum[3] / 4.0)])
    })
}

/// Give each pixel that is wholly see-through the colour of the solid ones round it. It is still
/// not seen, but where the card blends it with a neighbour to draw the picture larger, the edge of a
/// shape then fades in its own colour and not through a dark rim.
pub(crate) fn bleed(picture: &mut RgbaImage) {
    let (width, height) = picture.dimensions();
    let before = picture.clone();
    for (x, y, pixel) in picture.enumerate_pixels_mut().filter(|(_, _, p)| p.0[3] == 0) {
        let (mut sum, mut weight) = ([0u32; 3], 0u32);
        for (nx, ny) in (y.saturating_sub(1)..(y + 2).min(height)).flat_map(|ny| (x.saturating_sub(1)..(x + 2).min(width)).map(move |nx| (nx, ny))) {
            let [r, g, b, a] = before.get_pixel(nx, ny).0.map(u32::from);
            sum = [sum[0] + r * a, sum[1] + g * a, sum[2] + b * a];
            weight += a;
        }
        if weight > 0 {
            *pixel = image::Rgba([(sum[0] / weight) as u8, (sum[1] / weight) as u8, (sum[2] / weight) as u8, 0]);
        }
    }
}

/// Pictures of one size and kind as the layers of a texture, with mip levels. Colours are `srgb`.
fn texture(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    layers: &[Packed],
    srgb: bool,
    dimension: wgpu::TextureViewDimension,
) -> wgpu::TextureView {
    use wgpu::TextureFormat as F;
    let first = &layers[0];
    let format = match (first.blocks, first.kind, srgb) {
        (true, pack::Kind::Relief, _) => F::Bc5RgUnorm,
        (true, _, true) => F::Bc7RgbaUnormSrgb,
        (true, _, false) => F::Bc7RgbaUnorm,
        (false, pack::Kind::Relief, _) => F::Rg8Unorm,
        (false, _, true) => F::Rgba8UnormSrgb,
        (false, _, false) => F::Rgba8Unorm,
    };
    let (width, height) = first.size;
    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some(PICTURE),
        size: wgpu::Extent3d { width, height, depth_or_array_layers: layers.len() as u32 },
        mip_level_count: first.levels.len() as u32,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    for (layer, packed) in layers.iter().enumerate() {
        for (level, data) in packed.levels.iter().enumerate() {
            let size = ((width >> level).max(1), (height >> level).max(1));
            let (row, rows) = packed.rows(size);
            // a copy smaller than a block is written as a whole one
            let [w, h] = [size.0, size.1].map(|side| if packed.blocks { side.next_multiple_of(4) } else { side });
            queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: level as u32,
                    origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                    aspect: wgpu::TextureAspect::All,
                },
                data,
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: Some(rows) },
                wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
            );
        }
    }
    texture.create_view(&wgpu::TextureViewDescriptor { dimension: Some(dimension), ..Default::default() })
}

/// The ground's four pictures, each as the card is to have it.
fn ground_pictures(paths: Option<&[PathBuf; 4]>, plain: [[u8; 3]; 4], kind: pack::Kind, blocks: bool) -> Vec<Packed> {
    // with no photographs each layer is one colour, and one texel of it is as good as a million
    let side = if paths.is_some() { TEXTURE } else { 1 };
    (0..4)
        .map(|layer| {
            let read = |path: &PathBuf| match image::open(path) {
                Ok(img) => Some(img.resize_exact(TEXTURE, TEXTURE, image::imageops::FilterType::Triangle).to_rgba8()),
                Err(e) => {
                    eprintln!("using a plain colour: {}: {e}", path.display());
                    None
                }
            };
            let loaded = paths.map(|p| &p[layer]).and_then(|path| {
                let key = std::fs::read(path).ok().map(|bytes| Key::of(&bytes).and(Key::of(b"ground"))).filter(|_| blocks);
                match key {
                    Some(key) => pack::packed(key, kind, || read(path)),
                    None => read(path).map(|picture| Packed::new(picture, kind, blocks)),
                }
            });
            let [r, g, b] = plain[layer];
            loaded.unwrap_or_else(|| Packed::new(RgbaImage::from_pixel(side, side, image::Rgba([r, g, b, 255])), kind, blocks))
        })
        .collect()
}

/// The sky as a picture for the screen, with the sun and the colour of its light read out of it.
fn sky_picture(path: Option<&Path>) -> (RgbaImage, Daylight) {
    let photo = path.and_then(|p| match image::open(p) {
        Ok(img) => Some(img.to_rgb32f()),
        Err(e) => {
            eprintln!("using a plain sky: {}: {e}", p.display());
            None
        }
    });
    let plain_sun = Vec3::new(0.45, 0.75, -0.35).normalize();
    let Some(mut photo) = photo else {
        let sky = RgbaImage::from_pixel(8, 4, image::Rgba([161, 196, 228, 255]));
        let light = Daylight { sun: plain_sun, sky: Vec3::new(0.45, 0.55, 0.72), ground: Vec3::new(0.24, 0.22, 0.18) };
        return (sky, light);
    };
    if photo.width() > 2048 {
        photo = image::imageops::resize(&photo, 2048, 1024, image::imageops::FilterType::Triangle);
    }
    let (w, h) = photo.dimensions();
    let (mut brightest, mut sun, mut total, mut weight) = (0.0f32, plain_sun, Vec3::ZERO, 0.0f32);
    for (x, y, p) in photo.enumerate_pixels().filter(|(_, y, _)| *y < h / 2) {
        let colour = Vec3::from_array(p.0);
        let theta = (y as f32 + 0.5) / h as f32 * std::f32::consts::PI;
        let phi = ((x as f32 + 0.5) / w as f32 - 0.5) * std::f32::consts::TAU;
        let bright = colour.element_sum();
        if bright > brightest {
            brightest = bright;
            sun = Vec3::new(theta.sin() * phi.cos(), theta.cos(), theta.sin() * phi.sin());
        }
        total += colour.min(Vec3::splat(4.0)) * theta.sin();
        weight += theta.sin();
    }
    let average = total / weight;
    let exposure = 0.55 / (average.element_sum() / 3.0).max(0.01);
    let encode = |v: f32| {
        let v = v * exposure;
        let v = ((v * (2.51 * v + 0.03)) / (v * (2.43 * v + 0.59) + 0.14)).clamp(0.0, 1.0);
        (if v <= 0.0031308 { v * 12.92 } else { 1.055 * v.powf(1.0 / 2.4) - 0.055 } * 255.0) as u8
    };
    let picture = RgbaImage::from_fn(w, h, |x, y| {
        let [r, g, b] = photo.get_pixel(x, y).0;
        image::Rgba([encode(r), encode(g), encode(b), 255])
    });
    // a low sun makes shadows longer than the shadow map reaches
    sun.y = sun.y.max(0.4);
    let sky = average * exposure * 1.05;
    (picture, Daylight { sun: sun.normalize(), sky, ground: sky * Vec3::new(0.5, 0.45, 0.34) })
}

#[cfg(test)]
thread_local! {
    /// Renderers built on this thread, for a check that a window builds one.
    pub(crate) static BUILT: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// A graphics card opened to draw on, with nothing built on it yet: a window is told of it and the
/// splash painted with it before there is a world to say what a renderer is built for.
pub(crate) struct Card {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) format: wgpu::TextureFormat,
    /// Whether a window can be painted on without sRGB.
    pub(crate) views: bool,
    /// Its name, when it is the software adapter and not a graphics card.
    pub(crate) software: Option<String>,
    pub(crate) name: String,
    /// What it compiled of pipelines in an earlier run, and the file that is kept in.
    kept: Option<(wgpu::PipelineCache, PathBuf)>,
}

impl Card {
    /// The graphics card, or with none the software adapter.
    pub(crate) fn open(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Result<Card, String> {
        Card::open_keeping(instance, surface, std::env::var_os("WAYFIRE_PIPELINES").map(PathBuf::from))
    }

    /// The same, keeping in `folder` what the card compiles of pipelines, if it is one that gives
    /// that out and takes it back (a phone's, by Vulkan): it then need not compile them at the next
    /// start, which takes a phone seconds. The Android start names a folder in `WAYFIRE_PIPELINES`;
    /// a PC's driver keeps its own.
    pub(crate) fn open_keeping(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>, folder: Option<PathBuf>) -> Result<Card, String> {
        // the variable tries, on a machine with a card, what one without does
        let adapter = adapter(instance, surface, std::env::var_os("WAYFIRE_SOFTWARE").is_some())?;
        let found = adapter.get_info();
        let software = (found.device_type == wgpu::DeviceType::Cpu).then(|| found.name.clone());
        let file = folder.zip(wgpu::util::pipeline_cache_key(&found)).map(|(folder, name)| folder.join(name));
        let mut features = wgpu::Features::TIMESTAMP_QUERY | wgpu::Features::TEXTURE_COMPRESSION_BC;
        if file.is_some() {
            features |= wgpu::Features::PIPELINE_CACHE;
        }
        // The default takes graphics memory in very large blocks, so one more small picture can
        // cost hundreds of megabytes; and what is asked for least of it still ends in blocks of 64 MB, the last of
        // each kind mostly empty.
        let wanted = wgpu::DeviceDescriptor {
            memory_hints: wgpu::MemoryHints::Manual { suballocated_device_memory_block_size: 8 << 20..16 << 20 },
            // so that `stats` can say what each pass took, on the cards that tell, and pictures be
            // held in blocks, on those that read them
            required_features: adapter.features() & features,
            // a phone's card may have less than is asked for by default, so ask for what it has
            #[cfg(target_os = "android")]
            required_limits: adapter.limits(),
            ..Default::default()
        };
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wanted)).map_err(|e| format!("no graphics device: {e}"))?;
        let format = match surface {
            Some(s) => s.get_default_config(&adapter, 1, 1).ok_or("the graphics card cannot draw to the window")?.format,
            None => wgpu::TextureFormat::Rgba8UnormSrgb,
        };
        // ponytail: where a window cannot be seen without sRGB, see-through colours mix a shade paler
        let views = surface.is_none()
            || adapter.get_downlevel_capabilities().flags.contains(wgpu::DownlevelFlags::SURFACE_VIEW_FORMATS);
        let kept = file.filter(|_| device.features().contains(wgpu::Features::PIPELINE_CACHE)).map(|file| {
            let data = std::fs::read(&file).ok();
            // SAFETY: the file is what `keep_pipelines` wrote of `get_data`, or nothing. wgpu looks at
            // its head, and with `fallback` begins anew where it is of another card, driver or wgpu.
            let cache = unsafe {
                device.create_pipeline_cache(&wgpu::PipelineCacheDescriptor { label: None, data: data.as_deref(), fallback: true })
            };
            (cache, file)
        });
        Ok(Card { device, queue, format, views, software, name: found.name, kept })
    }

    /// The format the game's text and the splash are painted in.
    pub(crate) fn painted(&self) -> wgpu::TextureFormat {
        if self.views { self.format.remove_srgb_suffix() } else { self.format }
    }
}

impl Renderer {
    /// One that draws with no window, one sample to a pixel. With no graphics card it draws in
    /// software.
    ///
    /// # Panics
    /// With no adapter at all, not even a software one.
    pub fn offscreen() -> Renderer {
        Renderer::try_offscreen(1).unwrap_or_else(|e| panic!("{e}"))
    }

    /// The same, with so many samples to a pixel: 4 draws as a window does, for pictures that show
    /// what a player sees, and cannot say what is where.
    pub(crate) fn try_offscreen(samples: u32) -> Result<Renderer, String> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Renderer::new(&instance, None, samples)
    }

    pub(crate) fn new(
        instance: &wgpu::Instance,
        surface: Option<&wgpu::Surface>,
        samples: u32,
    ) -> Result<Renderer, String> {
        Ok(Renderer::made(Card::open(instance, surface)?, samples, samples == 1, SHADOW_MAP))
    }

    /// The card it draws on, to build another on: this one is of no use after.
    pub(crate) fn card_again(&mut self) -> Card {
        Card {
            device: self.device.clone(),
            queue: self.queue.clone(),
            format: self.format,
            views: self.views,
            software: self.software.take(),
            name: std::mem::take(&mut self.card),
            kept: self.kept.take(),
        }
    }

    /// One for a window, built as this world's settings ask: once, where building one before there
    /// is a world would have it built again as soon as there is.
    pub(crate) fn fitted(card: Card, world: &World) -> Renderer {
        let quality = crate::quality::of(world);
        let mut made = Renderer::made(card, quality.msaa, false, quality.shadows.side());
        made.lone = world.light.is_some();
        made.world = world.made;
        made
    }

    /// The pipelines and targets on a card, built anew when a setting they are built with changes.
    pub(crate) fn made(card: Card, samples: u32, ids: bool, shadow_side: u32) -> Renderer {
        #[cfg(test)]
        BUILT.with(|built| built.set(built.get() + 1));
        let Card { device, queue, format, views, software, name: card, kept } = card;
        let shader = scene_shader(&device, samples);
        let painter = Painter::new(&device, &queue, if views { format.remove_srgb_suffix() } else { format });

        let entry = |binding, ty| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE,
            ty,
            count: None,
        };
        let uniform = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let filtering = wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering);
        let picture = |sample_type, view_dimension| wgpu::BindingType::Texture {
            sample_type,
            view_dimension,
            multisampled: false,
        };
        let float = wgpu::TextureSampleType::Float { filterable: true };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
        };
        let storage = wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: true },
            has_dynamic_offset: false,
            min_binding_size: None,
        };
        let bone_entry = wgpu::BindGroupLayoutEntry { visibility: wgpu::ShaderStages::VERTEX, ..entry(7, storage) };
        let frame_layout = layout(&[
            entry(0, uniform),
            entry(1, filtering),
            entry(2, picture(float, wgpu::TextureViewDimension::D2Array)),
            entry(3, picture(float, wgpu::TextureViewDimension::D2Array)),
            entry(4, picture(float, wgpu::TextureViewDimension::D2)),
            entry(5, picture(wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2Array)),
            entry(6, wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Comparison)),
            bone_entry,
            entry(8, picture(wgpu::TextureSampleType::Depth, wgpu::TextureViewDimension::D2)),
            entry(9, picture(float, wgpu::TextureViewDimension::D2)),
            entry(10, picture(float, wgpu::TextureViewDimension::D2)),
            entry(11, picture(float, wgpu::TextureViewDimension::D2Array)),
        ]);
        // drawing into the shadow map may not also read it, so that pass has a shorter list
        let shadow_layout = layout(&[entry(0, uniform), entry(1, filtering), bone_entry]);
        let flat_picture = picture(float, wgpu::TextureViewDimension::D2);
        // a material: colour, relief, shine, glow, and the numbers for the last two
        let picture_layout = layout(&[
            entry(0, flat_picture),
            entry(1, flat_picture),
            entry(2, flat_picture),
            entry(3, flat_picture),
            entry(4, uniform),
        ]);

        let mirror_layout = layout(&[entry(5, flat_picture)]);

        let pulled = vertex_layouts();
        let buffers = [pulled[0].clone(), pulled[1].clone()];
        let cache = kept.as_ref().map(|(cache, _)| cache);
        let bounce = bounce::Bounce::new(&device, &shader, [&frame_layout, &picture_layout], cache);
        let forge = Forge { device: &device, shader: &shader, layouts: [&picture_layout, &mirror_layout, &bounce.layout], cache };
        let less = wgpu::CompareFunction::Less;
        let slope = wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 };
        let shadow_pipeline =
            forge.pipeline(&shadow_layout, "vs_shadow", "fs_shadow", &buffers, &[], true, less, slope, 1, false);
        let shadow_solid = forge.pipeline(&shadow_layout, "vs_shadow", "", &buffers, &[], true, less, slope, 1, false);
        let shadow_skinned = forge.pipeline(&shadow_layout, "vs_shadow_skinned", "fs_shadow", &pulled, &[], true, less, slope, 1, false);
        let Sampled {
            shader,
            ground: ground_pipeline,
            verge: verge_pipeline,
            mesh: mesh_pipeline,
            sky: sky_pipeline,
            solid,
            skinned,
            glass: glass_pipeline,
            water: water_pipeline,
            lid: lid_pipeline,
            spray: spray_pipeline,
            strands: strand_pipeline,
            smoke: smoke_pipeline,
            clear: clear_pipelines,
            unlit: unlit_pipelines,
            afloat,
            rain: rain_pipelines,
            ao: ao_pipelines,
            own: own_pipelines,
        } = forge.sampled(&queue, &frame_layout, format, ids, samples, false);
        let (solid_pipelines, skinned_pipelines) = ([solid, shadow_solid], [skinned, shadow_skinned]);
        let bones = buffer(&device, (BONES * size_of::<Mat4>()) as u64, wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST);
        let unmoved = [Mat4::IDENTITY.to_cols_array_2d(); UNMOVED];
        queue.write_buffer(&bones, 0, bytemuck::cast_slice(&unmoved));

        let uniform_buffer = || {
            buffer(&device, size_of::<Uniforms>() as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST)
        };
        let [uniforms, far_uniforms, open_uniforms, mirror_uniforms] = [(); 4].map(|_| uniform_buffer());
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let shadow_binding = [&uniforms, &far_uniforms, &open_uniforms].map(|uniforms| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &shadow_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
                    wgpu::BindGroupEntry { binding: 7, resource: bones.as_entire_binding() },
                ],
            })
        });
        let depths = |side, layers| device.create_texture(&wgpu::TextureDescriptor {
            label: Some(TARGET),
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: layers },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: DEPTH,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let shadows = depths(shadow_side, 2);
        // one texel until the rain's view is first drawn, which with a light of the game's own is never
        let open_map = depths(1, 1).create_view(&Default::default());
        let shadow_layers = [0, 1].map(|layer| {
            shadows.create_view(&wgpu::TextureViewDescriptor {
                dimension: Some(wgpu::TextureViewDimension::D2),
                base_array_layer: layer,
                array_layer_count: Some(1),
                ..Default::default()
            })
        });
        let shadow_map = shadows.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let instances = buffer(&device, 64, wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST);
        let blocks = device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC);
        Renderer {
            device,
            queue,
            format,
            ground_pipeline,
            verge_pipeline,
            mesh_pipeline,
            glass_pipeline,
            smoke_pipeline,
            clear_pipelines,
            unlit_pipelines,
            sky_pipeline,
            water_pipeline,
            lid_pipeline,
            mirror_layout,
            mirror: None,
            mirror_uniforms,
            spray_pipeline,
            afloat,
            rain_pipelines,
            shadow_pipeline,
            skinned_pipelines,
            strand_pipeline,
            solid_pipelines,
            bones,
            frame_layout,
            picture_layout,
            uniforms,
            far_uniforms,
            open_uniforms,
            ao_pipelines,
            shade: None,
            painter,
            far_drawn: None,
            gathered: Vec::new(),
            crags: Default::default(),
            drawn: 0,
            open_drawn: None,
            open_map,
            clock: None,
            sampler,
            shadow_binding,
            shadow_layers,
            shadow_map,
            instances,
            bound: None,
            meshes: Vec::new(),
            pictures: Vec::new(),
            there: RefCell::default(),
            blocks,
            samples,
            stats: Stats::default(),
            software,
            card,
            ids,
            shadow_side,
            views,
            scaled: None,
            lone: false,
            grader: None,
            bounce,
            world: 0,
            shader,
            own_pipelines,
            soon: None,
            unkept: kept.is_some(),
            kept,
        }
    }

    /// A picture on the card, and whether it has no holes: one there already serves every material that has it.
    fn on_card(&self, picture: &Picture, kind: pack::Kind, srgb: bool) -> Option<(wgpu::TextureView, bool)> {
        let side = crate::assets::side(picture.most);
        let mut pixels = None;
        let key = picture.key().or_else(|| {
            // made by the game as it runs: what is in it tells it apart
            let made = crate::assets::within(picture()?, side);
            let key = Key::of(&made).and(Key::of(&made.width().to_le_bytes()));
            pixels = Some(made);
            Some(key)
        })?;
        let key = key.and(Key::of(&side.to_le_bytes()));
        if let Some(there) = self.there.borrow().get(&(key, kind, srgb)) {
            return Some(there.clone());
        }
        let read = || pixels.or_else(|| picture().map(|p| crate::assets::within(p, side)));
        let packed = if self.blocks { pack::packed(key, kind, read)? } else { Packed::new(read()?, kind, false) };
        let view = texture(&self.device, &self.queue, std::slice::from_ref(&packed), srgb, wgpu::TextureViewDimension::D2);
        self.there.borrow_mut().insert((key, kind, srgb), (view.clone(), packed.whole));
        Some((view, packed.whole))
    }

    /// A material on the card: its colours, its relief (flat when it has none), and how it shines;
    /// none is plain white and matte.
    fn picture(&self, material: Option<&Material>) -> (wgpu::BindGroup, bool, bool) {
        crate::loading::breathe();
        let one = |picture: Option<&Picture>, plain: [u8; 4], kind, srgb| {
            let plain = || Picture::new(move || Some(RgbaImage::from_pixel(1, 1, image::Rgba(plain))));
            let made = picture.and_then(|p| self.on_card(p, kind, srgb));
            made.unwrap_or_else(|| self.on_card(&plain(), kind, srgb).expect("a plain colour"))
        };
        let (color, whole) = one(material.map(|m| &m.color), [255; 4], pack::Kind::Colour, true);
        let (normal, _) = one(material.and_then(|m| m.normal.as_ref()), [128, 128, 255, 255], pack::Kind::Relief, false);
        let (shine, _) = one(material.and_then(|m| m.shine_map.as_ref()), [255; 4], pack::Kind::Shine, false);
        let (glow, _) = one(material.and_then(|m| m.glow_map.as_ref()), [255; 4], pack::Kind::Colour, true);
        let surface = material.and_then(|m| m.surface);
        let said = surface.unwrap_or_default();
        let [r, g, b] = said.glow;
        // (as it is painted, not as light is counted)
        let [skin, hair] = material.and_then(|m| m.tints).map_or([[0.0; 4]; 2], |t| t.map(|c| c.powf(2.2).extend(1.0).to_array()));
        let eyes = material.and_then(|m| m.eyes).unwrap_or([[0.0; 4], [0.0; 4], [-1.0; 4]]);
        let head = material.and_then(|m| m.head).unwrap_or(crate::complexion::NO_HEAD);
        let told = [[r, g, b, surface.is_some() as u8 as f32], [said.rough, said.metal, said.soiled, 0.0], skin, hair, eyes[0], eyes[1], eyes[2], head[0], head[1], head[2]];
        let told = filled(&self.device, &self.queue, bytemuck::cast_slice(&told), wgpu::BufferUsages::UNIFORM);
        let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
        let bind = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.picture_layout,
            entries: &[
                view(0, &color),
                view(1, &normal),
                view(2, &shine),
                view(3, &glow),
                wgpu::BindGroupEntry { binding: 4, resource: told.as_entire_binding() },
            ],
        });
        let one = material.is_none_or(|m| m.normal.is_none() && m.glow_map.is_none());
        (bind, whole, one)
    }

    /// The ground pictures and the sky, loaded once.
    fn bind(&self, world: &World) -> Bound {
        let array = wgpu::TextureViewDimension::D2Array;
        let colours = ground_pictures(
            world.textures.as_ref(),
            [[86, 100, 55], [110, 105, 98], [170, 150, 110], [230, 232, 236]],
            pack::Kind::Colour,
            self.blocks,
        );
        let [turf, turfs_relief] = crate::cover::turf_packed(world.textures.is_some(), self.blocks);
        let colours: Vec<Packed> = colours.into_iter().chain([turf]).collect();
        let colours = texture(&self.device, &self.queue, &colours, true, array);
        let normals = ground_pictures(world.normals.as_ref(), [[128, 128, 255]; 4], pack::Kind::Relief, self.blocks);
        let normals: Vec<Packed> = normals.into_iter().chain([turfs_relief]).collect();
        let normals = texture(&self.device, &self.queue, &normals, false, array);
        let (sky, daylight) = sky_picture(world.sky.as_deref());
        let sky = match self.blocks {
            true => pack::packed(Key::of(&sky).and(Key::of(b"sky")), pack::Kind::Colour, || Some(sky)).expect("a sky"),
            false => Packed::new(sky, pack::Kind::Colour, false),
        };
        let sky = texture(&self.device, &self.queue, std::slice::from_ref(&sky), true, wgpu::TextureViewDimension::D2);
        // where the roads are, for the ground to be painted from. ponytail: taken once, when first
        // drawn, as roads are laid before there is a ground
        let map = world.terrain.as_ref().map_or_else(|| RgbaImage::from_pixel(1, 1, image::Rgba([0, 255, 0, 255])), |t| t.road_picture());
        let map = Packed::new(map, pack::Kind::Shine, false);
        let map = texture(&self.device, &self.queue, std::slice::from_ref(&map), false, wgpu::TextureViewDimension::D2);
        let most = crate::fog::MOST as u32;
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST;
        let fog = target(&self.device, (most, most), wgpu::TextureFormat::Rg8Unorm, usage);
        let fog_view = fog.create_view(&Default::default());
        let compare = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        let fine = texture(&self.device, &self.queue, &crate::fine::pictures(), false, array);
        let views = [colours, normals, sky, map, fog_view, fine];
        let [frame, mirrored] = self.frames(&views, &compare);
        Bound { frame, mirrored, daylight, plain: self.picture(None).0, fog, views, compare }
    }

    /// What every draw of the scene reads, as the camera sees it and as the water mirrors it.
    fn frames(&self, [colours, normals, sky, map, fog, fine]: &[wgpu::TextureView; 6], compare: &wgpu::Sampler) -> [wgpu::BindGroup; 2] {
        let view = |binding, view| wgpu::BindGroupEntry { binding, resource: wgpu::BindingResource::TextureView(view) };
        [&self.uniforms, &self.mirror_uniforms].map(|uniforms| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &self.frame_layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: uniforms.as_entire_binding() },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&self.sampler) },
                    view(2, colours),
                    view(3, normals),
                    view(4, sky),
                    view(5, &self.shadow_map),
                    view(8, &self.open_map),
                    view(9, map),
                    view(10, fog),
                    view(11, fine),
                    wgpu::BindGroupEntry { binding: 6, resource: wgpu::BindingResource::Sampler(compare) },
                    wgpu::BindGroupEntry { binding: 7, resource: self.bones.as_entire_binding() },
                ],
            })
        })
    }

    /// Meshes and pictures go to the card when first seen; a mesh that changed goes again.
    fn upload(&mut self, world: &World) {
        if self.bound.is_none() {
            self.bound = Some(self.bind(world));
        }
        for material in &world.materials[self.pictures.len()..] {
            let bind = self.picture(Some(material));
            self.pictures.push(bind);
            // flush each as it goes, or all of them wait in upload buffers at once, doubling the peak
            self.queue.submit([]);
            let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
        }
        for (i, mesh) in world.meshes.iter().enumerate() {
            let span = |v: &[Vertex]| v.iter().fold([f32::MAX, f32::MIN], |[l, h], v| [l.min(v.pos[1]), h.max(v.pos[1])]);
            let radius = |v: &[Vertex]| v.iter().map(|v| Vec3::from_array(v.pos).length_squared()).fold(0.0, f32::max).sqrt();
            let wide = |v: &[Vertex]| {
                let ends = |to: fn(Vec3, Vec3) -> Vec3, from: f32| v.iter().fold(Vec3::splat(from), |e, v| to(e, Vec3::from_array(v.pos)));
                let size = ends(Vec3::max, f32::MIN) - ends(Vec3::min, f32::MAX);
                size.element_sum() - size.max_element() - size.min_element()
            };
            if i == self.meshes.len() {
                let stowed = mesh.stowed.as_deref();
                self.meshes.push(Uploaded {
                    buffers: None,
                    count: stowed.map_or(mesh.indices.len(), |s| s.index_count) as u32,
                    strands: None,
                    radius: stowed.map_or_else(|| radius(&mesh.vertices), |s| s.reach),
                    span: stowed.map_or_else(|| span(&mesh.vertices), |s| [s.low.y, s.high.y]),
                    wide: stowed.map_or_else(
                        || wide(&mesh.vertices),
                        |s| (s.high - s.low).element_sum() - (s.high - s.low).max_element() - (s.high - s.low).min_element(),
                    ),
                    revision: mesh.revision,
                    pieces: None,
                    made: mesh.made,
                });
            } else if self.meshes[i].revision != mesh.revision {
                // made anew, it goes to the card as if first seen; else only its vertices have changed
                if self.meshes[i].made != mesh.made {
                    let held = &mut self.meshes[i];
                    (held.buffers, held.count, held.made) = (None, mesh.indices.len() as u32, mesh.made);
                    held.strands = None;
                    held.pieces = None;
                }
                let held = &mut self.meshes[i];
                if let Some((on_card, ..)) = &held.buffers {
                    let pieces = held.pieces.get_or_insert_with(|| pieces(mesh));
                    self.queue.write_buffer(on_card, 0, bytemuck::cast_slice(&drawn(mesh, pieces)));
                }
                self.meshes[i].radius = radius(&mesh.vertices);
                self.meshes[i].span = span(&mesh.vertices);
                self.meshes[i].wide = wide(&mesh.vertices);
                self.meshes[i].revision = mesh.revision;
            }
        }
    }

    /// Those of the meshes that are not on the card yet.
    fn put_on_card(&mut self, world: &World, meshes: impl Iterator<Item = usize>) {
        let mut waiting = 0;
        for id in meshes {
            waiting += self.put_one(world, id);
            // as with pictures: a whole world of them at once waits in as much memory again
            if waiting > 16 << 20 {
                self.queue.submit([]);
                let _ = self.device.poll(wgpu::PollType::wait_indefinitely());
                waiting = 0;
            }
        }
    }

    /// A mesh's vertices and indices, the first time it is drawn. Gives how many bytes went.
    fn put_one(&mut self, world: &World, id: usize) -> u64 {
        if self.meshes[id].buffers.is_some() {
            return 0;
        }
        // ground is let go once it is on a card, and made again for the next
        let again = world.terrain.as_ref().filter(|_| world.meshes.head(id).is_let_go()).map(|t| t.mesh());
        // one that is stowed is unpacked for this and let go
        let again = again.or_else(|| world.meshes.passing(id));
        let mesh = again.as_ref().unwrap_or_else(|| &world.meshes[id]);
        if !mesh.chunks.is_empty() && world.things.iter().any(|t| t.mesh == id && t.look == Look::Ground) {
            world.ground_sent.set(true);
        }
        let put = |data: &[u8], usage| of_kind(MESH, || filled(&self.device, &self.queue, data, usage));
        let vertices = put(bytemuck::cast_slice(&drawn(mesh, &pieces(mesh))), wgpu::BufferUsages::VERTEX);
        let indices = put(bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX);
        let pulled = (!mesh.pulled.is_empty()).then(|| put(bytemuck::cast_slice(&mesh.pulled), wgpu::BufferUsages::VERTEX));
        let went = vertices.size() + indices.size() + pulled.as_ref().map_or(0, |p| p.size());
        self.meshes[id].buffers = Some((vertices, indices, pulled));
        went
    }

    /// The hairs of those people near enough for them to be seen: which mesh's, and whose instance.
    fn hairs_near(&mut self, world: &World, visible: &[Run], instances: &[Instance]) -> Vec<(usize, u32)> {
        let mut near = Vec::new();
        for run in visible.iter().filter(|r| r.skinned && r.sheer.is_none() && !r.unlit) {
            let Some(strands) = &world.meshes.head(run.mesh).strands else { continue };
            near.extend((run.from..run.to).filter(|&i| instances[i as usize].look & STRANDS != 0).map(|i| (run.mesh, i)));
            if near.last().is_some_and(|n| n.0 == run.mesh) && self.meshes[run.mesh].strands.is_none() {
                let strands = strands.ribbons();
                let put = |data: &[u8], usage| of_kind(MESH, || filled(&self.device, &self.queue, data, usage));
                let put = [
                    put(bytemuck::cast_slice(&strands.drawn), wgpu::BufferUsages::VERTEX),
                    put(bytemuck::cast_slice(&strands.pulled), wgpu::BufferUsages::VERTEX),
                    put(bytemuck::cast_slice(&strands.indices), wgpu::BufferUsages::INDEX),
                ];
                self.meshes[run.mesh].strands = Some((put, strands.indices.len() as u32));
            }
        }
        // those who have gone are let go of; in a town there is always another
        let mut over = self.meshes.iter().filter(|m| m.strands.is_some()).count().saturating_sub(crate::strands::KEPT);
        for (id, mesh) in self.meshes.iter_mut().enumerate() {
            if over > 0 && mesh.strands.is_some() && near.iter().all(|n| n.0 != id) {
                mesh.strands = None;
                over -= 1;
            }
        }
        near
    }

    /// The tiles of broken rock that are asked for, put on the card: made as they are come near, so
    /// that a whole land's need not be held. Those longest not drawn go.
    fn make_crags(&mut self, world: &World, asked: impl Iterator<Item = usize>) {
        let Some(terrain) = &world.terrain else { return };
        self.drawn += 1;
        for tile in asked {
            let (device, queue) = (&self.device, &self.queue);
            let crag = self.crags.entry(tile).or_insert_with(|| {
                let mesh = terrain.near_mesh(tile);
                let put = |data: &[u8], usage| of_kind(MESH, || filled(device, queue, data, usage));
                let vertices = put(bytemuck::cast_slice(&drawn(&mesh, &pieces(&mesh))), wgpu::BufferUsages::VERTEX);
                let indices = put(bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX);
                (0, vertices, indices, mesh.indices.len() as u32)
            });
            crag.0 = self.drawn;
        }
        while self.crags.len() > CRAGS_KEPT
            && let Some((&tile, _)) = self.crags.iter().filter(|(_, c)| c.0 != self.drawn).min_by_key(|(_, c)| c.0)
        {
            self.crags.remove(&tile);
        }
    }

    /// What to draw from the camera, and what casts a shadow, as runs over one list of instances,
    /// with the bones of those in a pose. `dark` lights the panes of rooms with a lamp. The third of
    /// those that cast is what keeps the rain off, asked for round `open`: all that stays where it is
    /// but leaves, which let it through.
    #[allow(clippy::type_complexity)]
    fn gather(
        &self,
        world: &World,
        eye: Vec3,
        // what the shadow squares are round
        at: Vec3,
        // the sun's two squares, near and far: what casts into one is what its view takes in, however
        // far that is towards the sun
        lit: [Mat4; 2],
        view_proj: Mat4,
        dark: f32,
        sun: Vec3,
        // whether the far square is to be drawn, or the last one kept
        far: bool,
        bodies: &Bodies,
        open: Option<Vec3>,
        // the water's level and the sides of its mirrored view, when that is to be drawn
        mirror: Option<(f32, [Vec4; 6])>,
        // the picture's, in pixels
        height: u32,
        // half the width of the sun's two squares
        reach: [f32; 2],
        // empty, with the room that the last frame's list took: asked for anew it is megabytes a frame
        mut all: Vec<Instance>,
    ) -> (Vec<Instance>, Vec<Run>, [Vec<Run>; 3], Vec<[[f32; 4]; 4]>, Vec<Run>) {
        let mut bones: Vec<[[f32; 4]; 4]> = Vec::new();
        let (mut visible, mut casters) = (Vec::new(), [Vec::new(), Vec::new(), Vec::new()]);
        let mut shown = Vec::new();
        // what is mirrored stands over the water, and is solid
        let in_water = |look: Look, center: Vec3, radius: f32| {
            !look.clear() && !matches!(look, Look::Water | Look::Grass | Look::Fish | Look::Smoke | Look::Sheer | Look::Shine)
                // small things and far ones are lost among the ripples
                && center.distance(eye) - radius < MIRROR_REACH
                && radius > MIRROR_LEAST
                && mirror.is_some_and(|(level, sides)| center.y + radius > level && seen(&sides, center, radius))
        };
        let lone = world.light.is_some();
        let run = |mesh: usize, ground: bool, from: u32, to: usize, bends: bool, lean: bool| Run {
            mesh, from, to: to as u32, ground, glass: false, lid: false, water: false, smoke: false, part: None, crag: None, skinned: false, bends, sheer: None, faint: false, unlit: false, verge: false, lean,
        };
        let mut push = |runs: &mut Vec<Run>, mesh: usize, ground: bool, found: Vec<Instance>| {
            if !found.is_empty() {
                let from = all.len() as u32;
                let bends = found.iter().any(|i| i.look & BENDS != 0);
                let lean = lone && !bends && found.iter().all(|i| i.look & WORN == 0 && !matches!(i.look & 15, 3 | 7));
                all.extend(found);
                runs.push(run(mesh, ground, from, all.len(), bends, lean));
            }
        };
        let instance = |model: Mat4, id: usize, look: Look, bends: bool| {
            let at = model.w_axis.truncate();
            let lit = look == Look::Glass && dark > 0.0 && pane_lit(&world.lamps, at, eye);
            let look = if lit { LIT_PANE } else { look as u32 };
            let look = if bends { look | BENDS } else { look };
            Instance { model: model.to_cols_array_2d(), id: id as u32, look, bones: 0, tint: [1.0; 4], wave: [0.0; 4] }
        };
        let keeps_off = |look: Look, place: Vec3, radius: f32| {
            let solid = !look.clear() && !matches!(look, Look::Water | Look::Foliage | Look::Grass | Look::Weed | Look::Fish | Look::Smoke | Look::Sheer | Look::Shine);
            solid && open.is_some_and(|eye| place.distance(eye) < OPEN_REACH * 1.5 + radius)
        };
        let frustum = sides(view_proj);
        let lit = lit.map(sides);
        let low = world.graphics == Graphics::Low;
        let shadows = crate::quality::of(world).shadows != crate::Shadows::Off;
        let hairs = crate::quality::of(world).hair && !low;
        // what casts into square `k`; low, only what is also near what the square is round
        let casts = |side: &[Vec4; 6], center: Vec3, radius: f32, k: usize| {
            shadows && seen(side, center, radius) && (!low || center.distance(at) < reach[k] * 1.5 + radius)
        };
        // under water nothing is seen from farther than this
        let sight = if world.eye_under() { crate::under::SIGHT } else { f32::MAX };
        let seen = |sides: &_, center: Vec3, radius: f32| center.distance(eye) - radius < sight && seen(sides, center, radius);
        // the pixels of a metre, a metre from the eye, and in each of the sun's squares
        let near_pixels = height as f32 * 0.5 / 30f32.to_radians().tan();
        let shade_pixels = reach.map(|reach| self.shadow_side as f32 / (2.0 * reach));
        // how deep in the view a place is, for what is mixed over what is behind it
        let deep = |at: Vec3| view_proj.project_point3(at).z;
        // things of one mesh, whatever they are posed as, by the list they are for: what is seen, what
        // casts in each of the squares, and what is mirrored
        const SHOWN: usize = 4;
        let mut sorted = Sorted::default();
        // painted ground is lit as a plain mesh is, in its own colours
        let painted = world.terrain.as_ref().is_some_and(|t| t.is_painted());
        for (i, thing) in world.things.iter().enumerate().filter(|(i, thing)| !thing.hidden && !world.hides(*i)) {
            let model = model_of(world, i);
            let skinned = !world.meshes.head(thing.mesh).pulled.is_empty();
            let scale = [model.x_axis, model.y_axis, model.z_axis].map(|a| a.truncate().length());
            let mut radius = self.meshes[thing.mesh].radius * scale[0].max(scale[1]).max(scale[2]);
            let bends = world.gives_way(&thing.name, thing.look)
                && (skinned || beside_people(bodies, model.w_axis.truncate(), radius));
            let mut one = instance(model, i + 1, thing.look, bends);
            one.tint = thing.tint;
            one.wave = thing.wave;
            if let Some(wave) = world.meshes.head(thing.mesh).wave {
                // the card is told how far in the mesh's units, of a share of its length
                one.wave[1] *= wave.long;
                one.look |= WAVES;
            }
            let sheer = thing.look.sheer() || thing.tint[3] < 1.0;
            if world.highlit.contains(&thing.name) {
                one.look |= PICKED;
            }
            if world.flashing(&thing.name) {
                one.look |= HIT;
            }
            // (its hair is some way from where it stands)
            if hairs && world.meshes.head(thing.mesh).strands.is_some() && model.w_axis.truncate().distance(eye) < crate::strands::FAR + 2.0 {
                one.look |= STRANDS;
            }
            if skinned && !thing.bones.is_empty() && UNMOVED + bones.len() + thing.bones.len() <= BONES {
                let (presses, gives) = world.yields.told(i);
                if UNMOVED + bones.len() + presses.len() + crate::loose::TOLD + 1 + thing.bones.len() <= BONES {
                    bones.extend(presses);
                    one.look |= (presses.len() as u32) << PRESSED;
                }
                // ponytail: with the store full to the last bone, one more person's clothes show dry
                let room = UNMOVED + bones.len() + thing.bones.len() < BONES;
                if let Some(worn) = thing.worn.told().filter(|_| room) {
                    let [low, high] = self.meshes[thing.mesh].span;
                    bones.push([worn, [low, (high - low).max(0.001), 0.0, 0.0], [0.0; 4], [0.0; 4]]);
                    one.look |= WORN;
                }
                if thing.sway.on && UNMOVED + bones.len() + crate::loose::TOLD - 1 + thing.bones.len() < BONES {
                    bones.extend(thing.sway.told());
                    one.look |= HAIR;
                }
                one.bones = (UNMOVED + bones.len()) as u32;
                let from = bones.len();
                bones.extend(thing.bones.iter().map(Mat4::to_cols_array_2d));
                // the corner of a bone that is always 0
                bones[from..].iter_mut().zip(gives).for_each(|(bone, gives)| bone[0][3] = *gives);
            }
            let ground = thing.look == Look::Ground && !painted;
            let chunks = &world.meshes.head(thing.mesh).chunks;
            if chunks.is_empty() {
                let mut big = radius;
                if skinned {
                    // its bones may size it, and a pose may reach past where it stood at rest
                    let size = thing.bones.first().map_or(1.0, |b| b.x_axis.truncate().length());
                    big = radius * size;
                    radius = (big * 1.5).max(2.5);
                }
                let center = model.w_axis.truncate();
                let pixels = match world.camera.ortho {
                    Some(tall) => big * height as f32 / tall.max(1e-3),
                    None => big * near_pixels / center.distance(eye).max(0.01),
                };
                // panes and water are drawn in their turn, and the ground as ground
                let apart = (thing.look.clear() || sheer || matches!(thing.look, Look::Water | Look::Ground | Look::Unlit)).then_some(i);
                let faint = sheer && world.spun(&thing.name);
                let mut keep = |list: usize, pixels: f32| {
                    sorted.add(Kind { list, mesh: world.as_light_as(thing.mesh, pixels), bends, apart }, one);
                };
                if thing.look != Look::Water && !thing.look.clear() && (!sheer || faint) && thing.look != Look::Unlit {
                    // ponytail: what can move casts no shadow beyond the close square
                    let stays = world.physics.bodies[thing.body].is_fixed() && !thing.moved;
                    for (k, side) in lit.iter().enumerate() {
                        let falls = if k == 0 { shades_seen(&frustum, center, radius, sun, reach[0]) } else { far && stays };
                        if falls && casts(side, center, radius, k) {
                            keep(1 + k, pixels.min(big * shade_pixels[k]));
                        }
                    }
                    if stays && !skinned && keeps_off(thing.look, center, radius) {
                        keep(3, pixels);
                    }
                }
                if !sheer && in_water(thing.look, center, radius) {
                    keep(SHOWN, pixels / MIRROR_SHRINK as f32);
                }
                if seen(&frustum, center, radius) {
                    keep(0, pixels);
                }
                continue;
            }
            // steep ground is broken only where it is near enough for that to be seen
            let near = CRAG_REACH[usize::from(low)];
            for (tile, chunk) in chunks.iter().enumerate() {
                let center = model.transform_point3(chunk.center);
                let crag = (chunk.broken && center.distance(eye) - chunk.radius < near).then_some(tile);
                let mut push = |list: &mut Vec<Run>, ground: bool, crag: Option<usize>| {
                    // tiles that follow one another are one draw
                    if let Some(Run { mesh, part: Some(part), crag: None, .. }) = list.last_mut()
                        && crag.is_none()
                        && (*mesh, part.end) == (thing.mesh, chunk.indices.start)
                    {
                        part.end = chunk.indices.end;
                        return;
                    }
                    push(list, thing.mesh, ground, vec![one]);
                    let run = list.last_mut().expect("just pushed");
                    (run.part, run.crag, run.water) = (Some(chunk.indices.clone()), crag, thing.look == Look::Water);
                };
                for (k, (square, side)) in casters.iter_mut().zip(&lit).enumerate() {
                    let falls = if k == 0 { shades_seen(&frustum, center, chunk.radius, sun, reach[0]) } else { far };
                    if falls && thing.look != Look::Water && casts(side, center, chunk.radius, k) {
                        // the far square is too wide to show what the pieces would add
                        push(square, false, crag.filter(|_| k == 0));
                    }
                }
                if keeps_off(thing.look, center, chunk.radius) {
                    push(&mut casters[2], false, None);
                }
                if in_water(thing.look, center, chunk.radius) {
                    push(&mut shown, ground, None);
                }
                if seen(&frustum, center, chunk.radius) {
                    push(&mut visible, ground, crag);
                }
            }
        }
        for (Kind { list, mesh, apart, .. }, found) in sorted.runs {
            let look = apart.map_or(Look::Plain, |i| world.things[i].look);
            let runs = match list {
                0 => &mut visible,
                SHOWN => &mut shown,
                _ => &mut casters[list - 1],
            };
            push(runs, mesh, look == Look::Ground && !painted, found);
            let run = runs.last_mut().expect("just pushed");
            run.skinned = !world.meshes.head(mesh).pulled.is_empty();
            (run.glass, run.water) = (look.clear(), look == Look::Water);
            let sheer = apart.filter(|&i| list == 0 && (world.things[i].look.sheer() || world.things[i].tint[3] < 1.0));
            run.sheer = sheer.map(|i| deep(model_of(world, i).w_axis.truncate()));
            run.faint = apart.is_some_and(|i| world.spun(&world.things[i].name));
            run.unlit = look == Look::Unlit;
        }
        for (b, batch) in world.batches.iter().enumerate() {
            let id = world.things.len() + 1 + b;
            let bends = world.gives_way(&batch.name, batch.look);
            let mut near: Vec<Vec<Instance>> = batch.levels.iter().map(|_| Vec::new()).collect();
            let mut shade = [Vec::new(), Vec::new(), Vec::new()];
            let mut reflected = Vec::new();
            let tints = world.batch_tints.get(&batch.name);
            let waves = world.batch_waves.get(&batch.name);
            let long = world.meshes.head(batch.levels[0].0).wave.map(|wave| wave.long);
            let gives = world.swaying(&batch.name).filter(|_| long.is_none());
            let instance = |j: usize, model: Mat4, bends: bool, distance: f32| {
                let mut one = instance(model, id, batch.look, bends);
                one.tint = tints.and_then(|t| t.get(j)).copied().unwrap_or([1.0; 4]);
                one.wave = waves.and_then(|w| w.get(j)).copied().unwrap_or([0.0; 4]);
                if let Some(long) = long {
                    one.wave[1] *= long;
                    one.look |= WAVES;
                }
                if let Some([bend, boughs, leaves]) = gives && distance < crate::wind::FADES[1] {
                    let left = crate::wind::left(distance);
                    one.look |= SWAYS;
                    // (its glow stays; leaves are too small to be seen to flutter so far off)
                    let leaves = if distance < crate::wind::LEAVES { leaves } else { 0.0 };
                    one.wave[..3].copy_from_slice(&[bend * left, boughs * left, leaves]);
                }
                one
            };
            let flat = batch.look.sheer() || batch.look == Look::Unlit;
            // one that has been taken out is all zeros
            for (j, model) in batch.instances.iter().enumerate().filter(|(_, m)| **m != Mat4::ZERO) {
                let place = model.w_axis.truncate();
                let distance = place.distance(eye);
                let Some(level) = batch.levels.iter().position(|&(_, reach)| distance <= reach) else { continue };
                let radius = self.meshes[batch.levels[0].0].radius * model.x_axis.truncate().length();
                let bends = bends && beside_people(bodies, place, radius);
                if seen(&frustum, place, radius) {
                    near[level].push(instance(j, *model, bends, distance));
                }
                if in_water(batch.look, place, radius) {
                    reflected.push(instance(j, *model, false, distance));
                }
                for (k, (square, side)) in shade.iter_mut().zip(&lit).enumerate() {
                    if batch.shadows
                        && !batch.look.clear()
                        && !flat
                        && batch.look != Look::Smoke
                        && casts(side, place, radius, k)
                        && if k == 0 { shades_seen(&frustum, place, radius, sun, reach[0]) } else { far }
                    {
                        square.push(instance(j, *model, bends, distance));
                    }
                }
                if keeps_off(batch.look, place, radius) {
                    shade[2].push(instance(j, *model, bends, f32::INFINITY)); // (kept for a while, so out of the wind)
                }
            }
            for (found, &(mesh, _)) in near.into_iter().zip(&batch.levels) {
                if found.is_empty() {
                    continue;
                }
                let far_off = deep(Mat4::from_cols_array_2d(&found[0].model).w_axis.truncate());
                push(&mut visible, mesh, false, found);
                visible.last_mut().expect("just pushed").sheer = batch.look.sheer().then_some(far_off);
                visible.last_mut().expect("just pushed").unlit = batch.look == Look::Unlit;
                visible.last_mut().expect("just pushed").verge = batch.look == Look::Verge;
                visible.last_mut().expect("just pushed").glass = batch.look.clear() && batch.look != Look::Lid;
                visible.last_mut().expect("just pushed").lid = batch.look == Look::Lid;
                visible.last_mut().expect("just pushed").water = batch.look == Look::Water;
                visible.last_mut().expect("just pushed").smoke = batch.look == Look::Smoke;
            }
            // a ripple hides what the coarsest level lacks
            push(&mut shown, batch.levels[batch.levels.len() - 1].0, false, reflected);
            // shadows are soft, so a middle level of detail will do close by, and the coarsest far off
            let middle = batch.levels.len().min(2) - 1;
            let casting = [middle, batch.levels.len() - 1, middle];
            for ((square, found), level) in casters.iter_mut().zip(shade).zip(casting) {
                push(square, batch.levels[level].0, false, found);
            }
        }
        let mut opens = Vec::new();
        for grass in world.grass.iter().chain(&world.undergrowth) {
            let id = world.things.len() + 1 + world.batches.len();
            // (the few tufts by somebody are drawn apart: the rest keep the quick way of what bends
            // for nobody. Low, grass stands still.)
            let (mut found, mut beside, mut open) = (Vec::new(), Vec::new(), Vec::new());
            let bends = !low && world.gives_way("grass", Look::Grass);
            let reach = grass.reach();
            for (&(x, z), tufts) in &grass.patches {
                let (x, z) = ((x as f32 + 0.5) * grass.cell, (z as f32 + 0.5) * grass.cell);
                let middle = Vec3::new(x, world.height_at(x, z).unwrap_or(0.0), z);
                if seen(&frustum, middle, grass.cell * 1.5) {
                    // (what of it is left at its nearest corner; which one each is of them all is told, so that the
                    // card takes the rest away little by little)
                    let nearest = (middle.with_y(0.0).distance(eye.with_y(0.0)) - grass.cell * 0.71).max(0.0);
                    let (count, tufts) = (tufts.len() as f32, &tufts[..(crate::cover::left(nearest, reach) * tufts.len() as f32).ceil() as usize]);
                    // (most of it is by nobody, and is not asked about tuft by tuft)
                    if !bends || !beside_people(bodies, middle, grass.cell * 1.5 + 0.6) {
                        open.push((count, tufts));
                        continue;
                    }
                    let near = |m: Mat4| beside_people(bodies, m.w_axis.truncate(), 0.6);
                    for (k, &m) in tufts.iter().enumerate() {
                        let near = near(m);
                        let mut one = instance(m, id, Look::Grass, near);
                        one.wave[0] = k as f32 / count;
                        if near { &mut beside } else { &mut found }.push(one);
                    }
                }
            }
            push(&mut visible, grass.mesh, false, found);
            // (their corners move, and that is all: nothing of them is cut out where it is in a body,
            // which would cost the quick way for the tufts that fill most of the view)
            let any = !beside.is_empty();
            push(&mut visible, grass.mesh, false, beside);
            if let Some(run) = visible.last_mut().filter(|_| any) {
                run.bends = false;
            }
            opens.push((grass.mesh, id, open));
        }
        for (mesh, id, open) in opens {
            // (and straight into the list: it is most of what there is)
            let from = all.len() as u32;
            for (count, tufts) in open {
                all.extend(tufts.iter().enumerate().map(|(k, &m)| Instance { wave: [k as f32 / count, 0.0, 0.0, 0.0], ..instance(m, id, Look::Grass, false) }));
            }
            if all.len() as u32 > from {
                visible.push(run(mesh, false, from, all.len(), false, lone && !matches!(Look::Grass as u32, 3 | 7)));
            }
        }
        (all, visible, casters, bones, shown)
    }

    /// A frame at the size of its targets; `draw` in `quality.rs` is what to call.
    pub(crate) fn draw_scene(
        &mut self,
        world: &World,
        (width, height): (u32, u32),
        color: &wgpu::TextureView,
        // where a many-sampled `color` is averaged into, and where ids go: one or the other
        resolve: Option<&wgpu::TextureView>,
        ids: Option<&wgpu::TextureView>,
        depth: &wgpu::TextureView,
    ) {
        self.upload(world);
        let (eye, target) = world.camera();
        let view_proj = view_of(world, width as f32 / height as f32);
        // what the shader has: of places told from the eye, or too little is left of a number far from the world's middle
        let from_eye = seen_from(world, Vec3::ZERO, target - eye, width as f32 / height as f32);
        let reach = shadow_reach(world, width as f32 / height as f32);
        // shadows are drawn round what is looked at, but a camera taken over may look far off
        let at = if eye.distance(target) > reach[0] { eye + (target - eye).normalize() * 20.0 } else { target };
        let weather = &world.weather;
        // an eye under the water sees none of it fall
        let drops = if world.eye_under() { [0; 3] } else { weather.drops() };
        let day = world.hour.map(|hour| crate::day::at_hour(hour).darker(world.darkness).under(weather));
        let night = day.as_ref().map_or(0.0, |d| d.night);
        // under heavy cloud lamps are lit before the night
        let dark = night.max(weather.gloom.clamp(0.0, 1.0) * 0.7);
        let (held, falling) = (world.still, weather.falling());
        let open_kept = self
            .open_drawn
            .filter(|&(from, _, then, way)| then == held && way == falling && from.distance(eye) < OPEN_STEP);
        // what is roofed is wanted in any weather: it is what keeps the sky's light out of rooms
        // low, rooms take the open sky's light, and the map is wanted for rain and snow alone
        let own = world.light;
        // (a game with a light of its own has no weather in it)
        let open_again = open_kept.is_none() && own.is_none() && (world.graphics == Graphics::High || weather.reaches());
        if open_again && self.open_drawn.is_none() {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            self.open_map = self::target(&self.device, (OPEN_MAP, OPEN_MAP), DEPTH, usage).create_view(&Default::default());
            if let Some(bound) = self.bound.take() {
                let [frame, mirrored] = self.frames(&bound.views, &bound.compare);
                self.bound = Some(Bound { frame, mirrored, ..bound });
            }
        }
        let Some(photo_sun) = self.bound.as_ref().map(|b| b.daylight.sun) else { return };
        let sun = match &own {
            Some(light) => light.sun.normalize_or(Vec3::Y),
            None => day.as_ref().map_or(photo_sun, |d| d.to_light),
        };
        // (low, only what is there now pushes: wakes would be more to go through for every vertex)
        let mut pushers = world.pushers();
        if world.graphics == Graphics::Low {
            for body in &mut pushers {
                body.retain(|limb| limb.3 >= 1.0);
            }
        }
        let bodies = people_near(pushers, eye);
        let kept = self.far_drawn.filter(|&(from, _, then, lit)| then == held && lit.distance(sun) < SUN_STEP && from.distance(at) < FAR_STEP);
        let far_view = kept.map_or_else(|| sun_view(sun, at, reach[1], self.shadow_side), |(_, view, ..)| view);
        if kept.is_none() {
            self.far_drawn = Some((at, far_view, held, sun));
        }
        let near_view = sun_view(sun, at, reach[0], self.shadow_side);
        let (near_light, far_light) = (near_view.to_cols_array_2d(), far_view.to_cols_array_2d());
        // still water mirrors the scene, but not on low graphics nor to an eye under it
        let level = world.water_level().filter(|&y| world.graphics == Graphics::High && !world.eye_under() && eye.y > y + 0.05);
        let reflection = level.map(|y| mirrored(view_proj, y, y).0);
        let mirror = level.zip(reflection).map(|(y, clipped)| (y, sides(clipped)));
        let mut room = std::mem::take(&mut self.gathered);
        room.clear();
        let (instances, visible, casters, bones, shown) =
            self.gather(world, eye, at, [near_view, far_view], view_proj, dark, sun, kept.is_none(), &bodies, open_again.then_some(eye), mirror, height, reach, room);
        let mirroring = level.is_some() && water_shows(world, &sides(view_proj), eye, &visible);
        let past = (UNMOVED * size_of::<Mat4>()) as u64;
        self.queue.write_buffer(&self.bones, past, bytemuck::cast_slice(&bones));
        let small = (width.div_ceil(MIRROR_SHRINK), height.div_ceil(MIRROR_SHRINK));
        // made when water first comes into view, and kept
        if self.mirror.as_ref().is_none_or(|m| m.size != small) {
            self.mirror = visible.iter().any(|r| r.water).then(|| self.make_mirror(small));
        }
        self.put_on_card(world, visible.iter().chain(casters.iter().flatten()).chain(&shown).map(|run| run.mesh));
        if own.is_some() && self.own_pipelines.is_none() {
            self.own_pipelines = Some(self.forge().own(&self.frame_layout, self.format, self.ids, self.samples));
            self.unkept = self.kept.is_some();
        }
        self.make_crags(world, visible.iter().chain(casters.iter().flatten()).filter_map(|r| r.crag));
        let bytes: &[u8] = bytemuck::cast_slice(&instances);
        if bytes.len() as u64 > self.instances.size() {
            let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
            self.instances = buffer(&self.device, (bytes.len() as u64).next_power_of_two(), usage);
        }
        self.queue.write_buffer(&self.instances, 0, bytes);
        let hairs = self.hairs_near(world, &visible, &instances);
        self.gathered = instances;
        let sky_light = day.as_ref().map_or_else(|| self.bound.as_ref().map_or(Vec3::ONE, |b| b.daylight.sky), |d| d.sky_light);
        let sky_light = own.map_or(sky_light, |light| Vec3::from_array(light.ambient));
        of_kind(PROBE, || self.plan_bounce(world, eye, target - eye, sky_light));

        let Some(bound) = &self.bound else { return };
        let photo = &bound.daylight;
        // lamps are faint by day and come into their own after dark
        let strength = day.as_ref().map_or(1.0, |_| 0.3 + 1.05 * dark);
        let (mut lamps, mut lamp_count) = lamps_near(&world.lit(), eye, strength, world.camera.ortho.is_some());
        // headlights after the lamps, or in place of the farthest: their low and high say which way
        for (j, (at, way)) in world.car_beams().take(2).enumerate() {
            let k = if (lamp_count as usize) < LAMPS { lamp_count += 1; lamp_count as usize - 1 } else { LAMPS - 1 - j };
            let far = 1.0e9;
            lamps[k] = [at.extend(34.0).to_array(), [9.0, 8.2, 6.6, 1.0], [-far, -far, -far, way.x], [far, far, far, way.y]];
        }
        let lamps_seen = lamps_in_view(&sides(view_proj), &mut lamps, lamp_count);
        let (open_view, deep) = rain_view(falling, eye);
        let open_view = open_kept.map_or(open_view, |(_, view, ..)| view);
        if open_again {
            self.open_drawn = Some((eye, open_view, held, falling));
        }
        let ground_light = day.as_ref().map_or(photo.ground, |d| d.sky_light * Vec3::new(0.5, 0.45, 0.34));
        let ground_light = own.map_or(ground_light, |_| sky_light);
        let lights = |of: fn(&crate::Light) -> [f32; 3]| own.as_ref().map_or([0.0; 4], |l| Vec3::from_array(of(l)).extend(0.0).to_array());
        let (people, balls, spans, limbs) = bodies;
        let (water, rings, contacts) = world.water_told(eye);
        let mut fog = [0.0; 4];
        if let Some((told, count, squares)) = world.fog_told() {
            fog = told;
            self.queue.write_texture(
                bound.fog.as_image_copy(),
                bytemuck::cast_slice(squares),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(2 * count), rows_per_image: None },
                wgpu::Extent3d { width: count, height: count, depth_or_array_layers: 1 },
            );
        }
        let hourly = |v: fn(&crate::day::Day) -> Vec3, w: f32| day.as_ref().map_or([0.0; 4], |d| v(d).extend(w).to_array());
        let mut glow = hourly(|d| d.glow, 0.0);
        glow[3] = crate::quality::of(world).leaf_glow;
        let mut real_sun = hourly(|d| d.sun, 0.0);
        real_sun[3] = f32::from(crate::grade::of(world).is_some());
        let mut uniforms = Uniforms {
            view_proj: from_eye.to_cols_array_2d(),
            inverse: from_eye.inverse().to_cols_array_2d(),
            light: near_light,
            far_light,
            sun: sun.extend(world.frame as f32 * crate::DT).to_array(),
            eye: eye.extend(if world.eye_under() { 0.15 } else { 1.0 }).to_array(),
            sky_light: sky_light.extend(1.0).to_array(),
            ground_light: ground_light.extend(1.0).to_array(),
            lamps,
            lamp_count: [lamp_count, u32::from(world.graphics == Graphics::Low), u32::from(mirroring), lamps_seen],
            sun_color: match &own {
                Some(light) => Vec3::from_array(light.sun_color),
                None => day.as_ref().map_or(Vec3::new(2.5, 2.25, 1.9) * weather.sun_left(), |d| d.light),
            }
            .extend(1.0)
            .to_array(),
            zenith: hourly(|d| d.zenith, 1.0),
            horizon: hourly(|d| d.horizon, night),
            glow,
            real_sun,
            people,
            balls,
            spans,
            limbs,
            water,
            rings,
            contacts,
            open: open_view.to_cols_array_2d(),
            falling: falling.extend(deep).to_array(),
            blown: world.blown(),
            weather: [weather.rain, weather.wet, weather.overcast, dark].map(|v| v.clamp(0.0, 1.0)),
            haze: [weather.haze.max(0.0), world.fallen(), weather.snow.clamp(0.0, 1.0), weather.snowed.clamp(0.0, 1.0)],
            fog,
            shore: world.shore_told(),
            own: own.map_or([0.0; 4], |l| {
                let shadows = crate::quality::of(world).shadows != crate::Shadows::Off;
                [1.0, l.fog_density.max(0.0), l.white.max(0.0), f32::from(u8::from(shadows))]
            }),
            fill: own.map_or([0.0; 4], |l| l.fill.normalize_or(Vec3::Y).extend(l.soft.clamp(0.0, 1.0)).to_array()),
            fill_color: own.map_or([0.0; 4], |l| Vec3::from_array(l.fill_color).extend(l.fog_start.max(0.0)).to_array()),
            ambient: lights(|l| l.ambient),
            mist: lights(|l| l.fog),
            background: lights(|l| l.background),
            rim: lights(|l| l.rim),
            caustic: own.map_or([0.0; 4], |l| [l.caustics.max(0.0), 1.0 / l.caustics_size.max(1e-6), l.caustics_speed, l.caustics_below]),
            gaze: (target - eye).normalize_or(Vec3::Z).extend(f32::from(u8::from(world.camera.ortho.is_some()))).to_array(),
            cover: world.cover_told(),
            wind: world.wind_told(),
        };
        self.queue.write_buffer(&self.uniforms, 0, bytemuck::bytes_of(&uniforms));
        if let Some(y) = level.filter(|_| mirroring) {
            let (clipped, plain) = mirrored(from_eye, 0.0, eye.y - y);
            let under = Vec3::new(eye.x, 2.0 * y - eye.y, eye.z);
            let seen_there = Uniforms {
                view_proj: clipped.to_cols_array_2d(),
                inverse: plain.inverse().to_cols_array_2d(),
                eye: under.extend(1.0).to_array(),
                lamp_count: [lamp_count, 0, 0, lamp_count],
                // what is in the mirror is above the water and seen through none of it
                water: [water[0], 0.0, 0.0, 0.0],
                ..uniforms
            };
            self.queue.write_buffer(&self.mirror_uniforms, 0, bytemuck::bytes_of(&seen_there));
        }
        uniforms.light = far_light;
        // these two are kept for a while: plants stand upright in them
        uniforms.wind = [0.0; 4];
        self.queue.write_buffer(&self.far_uniforms, 0, bytemuck::bytes_of(&uniforms));
        if open_again {
            uniforms.light = uniforms.open;
            self.queue.write_buffer(&self.open_uniforms, 0, bytemuck::bytes_of(&uniforms));
        }

        let draw = |pass: &mut wgpu::RenderPass, run: &Run| {
            let mesh = &self.meshes[run.mesh];
            let picture = world.meshes.head(run.mesh).material.map_or(&bound.plain, |m| &self.pictures[m].0);
            if let Some((_, vertices, indices, count)) = run.crag.and_then(|tile| self.crags.get(&tile)) {
                pass.set_bind_group(1, picture, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(0..*count, 0, run.from..run.to);
                return;
            }
            let Some((vertices, indices, pulled)) = &mesh.buffers else { return };
            if let Some(pulled) = pulled.as_ref().filter(|_| run.skinned) {
                pass.set_vertex_buffer(2, pulled.slice(..));
            }
            pass.set_bind_group(1, picture, &[]);
            pass.set_vertex_buffer(0, vertices.slice(..));
            pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(run.part.clone().unwrap_or(0..mesh.count), 0, run.from..run.to);
        };
        // what bends is looked for in the leaves' way
        let solid_run = |run: &Run| {
            !run.skinned && !run.bends && world.meshes.head(run.mesh).material.is_none_or(|m| self.pictures[m].1)
        };
        let mut encoder = self.device.create_command_encoder(&Default::default());
        let clock = self.clock.as_ref();
        // whether corners are shaded after the scene, from its depth: not when that was made to be let go
        let cornered = own.is_none() && !self.lone;
        let depth_for = |view, store| {
            Some(wgpu::RenderPassDepthStencilAttachment {
                view,
                depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store }),
                stencil_ops: None,
            })
        };
        let clear_depth = |view| depth_for(view, wgpu::StoreOp::Store);
        // the many samples of a pixel are wanted no more once they are averaged: a phone's card then
        // never writes them out of its tiles, and need not have room for them
        fn attach<'a>(view: &'a wgpu::TextureView, resolve_target: Option<&'a wgpu::TextureView>) -> Option<wgpu::RenderPassColorAttachment<'a>> {
            Some(wgpu::RenderPassColorAttachment {
                view,
                depth_slice: None,
                resolve_target,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: if resolve_target.is_some() { wgpu::StoreOp::Discard } else { wgpu::StoreOp::Store },
                },
            })
        }
        let again = [true, kept.is_none(), open_again];
        let layers = self.shadow_layers.iter().chain([&self.open_map]);
        for (i, (((layer, binding), casting), again)) in layers.zip(&self.shadow_binding).zip(&casters).zip(again).enumerate() {
            if !again {
                continue;
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[],
                depth_stencil_attachment: clear_depth(layer),
                // what the rain reaches is drawn again only now and then, and is not timed
                timestamp_writes: clock.filter(|_| i < 2).map(|c| c.times(i)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, binding, &[]);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            for run in casting {
                pass.set_pipeline(match run.skinned {
                    true => &self.skinned_pipelines[1],
                    false if solid_run(run) && !run.faint => &self.solid_pipelines[1],
                    false => &self.shadow_pipeline,
                });
                draw(&mut pass, run);
            }
        }
        self.encode_bounce(&mut encoder, world, clock.map(|c| c.counts(5)));
        let glass = self.mirror.as_ref();
        if mirroring && let Some(glass) = glass {
            let (onto, resolve) = match &glass.many {
                Some(many) => (many, Some(&glass.picture)),
                None => (&glass.picture, None),
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &match &glass.ids {
                    Some(ids) => vec![attach(onto, resolve), attach(ids, None)],
                    None => vec![attach(onto, resolve)],
                },
                // nothing reads the mirror's depth
                depth_stencil_attachment: depth_for(&glass.depth, wgpu::StoreOp::Discard),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &bound.mirrored, &[]);
            pass.set_bind_group(1, &bound.plain, &[]);
            pass.set_bind_group(2, self.bounce.group(), &[]);
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            let solid = |ground: bool| shown.iter().filter(move |r| r.ground == ground);
            for run in solid(false).chain(solid(true)) {
                pass.set_pipeline(match (run.ground, run.skinned) {
                    (true, _) => &self.ground_pipeline,
                    (false, true) => &self.skinned_pipelines[0],
                    (false, false) if solid_run(run) => &self.solid_pipelines[0],
                    (false, false) => &self.mesh_pipeline,
                });
                draw(&mut pass, run);
            }
        }
        {
            // the depth is wanted only by the corners that follow
            let depth_kept = depth_for(depth, if cornered { wgpu::StoreOp::Store } else { wgpu::StoreOp::Discard });
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &match ids {
                    Some(ids) => vec![attach(color, resolve), attach(ids, None)],
                    None => vec![attach(color, resolve)],
                },
                depth_stencil_attachment: depth_kept,
                timestamp_writes: clock.map(|c| c.times(2)),
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_bind_group(0, &bound.frame, &[]);
            pass.set_bind_group(1, &bound.plain, &[]);
            pass.set_bind_group(2, self.bounce.group(), &[]);
            pass.set_pipeline(&self.sky_pipeline);
            pass.draw(0..3, 0..1);
            pass.set_vertex_buffer(1, self.instances.slice(..));
            // the ground last: it costs the most to colour, and most of it is behind something
            let solid = |ground: bool| {
                visible.iter().filter(move |r| !r.glass && !r.lid && !r.water && !r.smoke && r.sheer.is_none() && r.ground == ground)
            };
            // by a game's own light, what has no relief and nothing odd about it is drawn the short way
            let lean = |run: &Run| {
                let (whole, one) = world.meshes.head(run.mesh).material.map_or((true, true), |m| (self.pictures[m].1, self.pictures[m].2));
                self.own_pipelines.as_ref().filter(|_| run.lean && one && !run.unlit).map(|own| &own[2 * usize::from(run.skinned) + usize::from(whole)])
            };
            for run in solid(false).chain(solid(true)) {
                pass.set_pipeline(match (lean(run), run.ground, run.skinned) {
                    _ if run.verge => &self.verge_pipeline,
                    (_, true, _) => &self.ground_pipeline,
                    (Some(own), ..) => own,
                    (_, false, true) => &self.skinned_pipelines[0],
                    (_, false, false) if run.unlit => &self.unlit_pipelines[usize::from(solid_run(run))],
                    (_, false, false) if solid_run(run) => &self.solid_pipelines[0],
                    (_, false, false) => &self.mesh_pipeline,
                });
                draw(&mut pass, run);
            }
            for run in visible.iter().filter(|r| r.lid) {
                pass.set_pipeline(&self.lid_pipeline);
                draw(&mut pass, run);
            }
            pass.set_pipeline(&self.water_pipeline);
            for run in visible.iter().filter(|r| r.water) {
                let (Some((vertices, indices, _)), Some(glass)) = (&self.meshes[run.mesh].buffers, glass) else { continue };
                pass.set_bind_group(1, &glass.read, &[]);
                pass.set_vertex_buffer(0, vertices.slice(..));
                pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                pass.draw_indexed(run.part.clone().unwrap_or(0..self.meshes[run.mesh].count), 0, run.from..run.to);
            }
            if water[2] > 0.0 {
                pass.set_pipeline(&self.spray_pipeline);
                pass.set_bind_group(1, &bound.plain, &[]);
                pass.draw(0..water[2] as u32 * DROPS * 6, 0..1);
            }
            pass.set_bind_group(1, &bound.plain, &[]);
            if !hairs.is_empty() {
                pass.set_pipeline(&self.strand_pipeline);
                for &(mesh, i) in &hairs {
                    let Some(([vertices, pulled, indices], count)) = &self.meshes[mesh].strands else { continue };
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.set_vertex_buffer(2, pulled.slice(..));
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(0..*count, 0, i..i + 1);
                }
            }
            self.afloat.draw(&self.queue, &mut pass, world);
            for (pipeline, count) in self.rain_pipelines.iter().zip(drops).filter(|(_, count)| *count > 0) {
                pass.set_pipeline(pipeline);
                pass.draw(0..count, 0..1);
            }
            pass.set_pipeline(&self.glass_pipeline);
            for run in visible.iter().filter(|r| r.glass && r.sheer.is_none()) {
                draw(&mut pass, run);
            }
            pass.set_pipeline(&self.smoke_pipeline);
            for run in visible.iter().filter(|r| r.smoke) {
                draw(&mut pass, run);
            }
            // the farthest first, so that each is mixed over all that is behind it
            let mut sheer: Vec<&Run> = visible.iter().filter(|r| r.sheer.is_some()).collect();
            sheer.sort_by(|a, b| b.sheer.partial_cmp(&a.sheer).unwrap_or(std::cmp::Ordering::Equal));
            for run in sheer {
                pass.set_pipeline(&self.clear_pipelines[usize::from(run.skinned)]);
                draw(&mut pass, run);
            }
        }
        // a game with a light of its own has its corners as bright as the rest, and no picture of them
        if cornered {
            // (asked about at half the size each way: what comes of it is soft, and looks the same)
            let shaded = (width.div_ceil(2), height.div_ceil(2));
            if self.shade.as_ref().is_none_or(|(size, _)| *size != shaded) {
                let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
                let view = self::target(&self.device, shaded, SHADE, usage).create_view(&Default::default());
                self.shade = Some((shaded, view));
            }
            let Some((_, shade)) = &self.shade else { return };
            let seen = wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(depth) };
            let inputs = [
                vec![wgpu::BindGroupEntry { binding: 0, resource: self.uniforms.as_entire_binding() }, seen.clone()],
                vec![wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(shade) }, seen],
            ];
            let shading = self.ao_pipelines.iter().zip(&inputs).zip([shade, resolve.unwrap_or(color)]);
            for (i, ((pipeline, entries), onto)) in shading.enumerate() {
                let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                    label: None,
                    layout: &pipeline.get_bind_group_layout(0),
                    entries,
                });
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: onto,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Load, store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: clock.map(|c| c.times(3 + i)),
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, &group, &[]);
                pass.draw(0..3, 0..1);
            }
        } else {
            self.shade = None;
        }
        if let Some(clock) = clock {
            // (the grading is still to come, and may never)
            encoder.resolve_query_set(&clock.marks, 0..2 * GRADE as u32, &clock.told, 0);
        }
        self.queue.submit([encoder.finish()]);
        self.keep_pipelines();

        let count = |runs: &[Run]| {
            let triangles = |r: &Run| {
                let crag = r.crag.and_then(|tile| self.crags.get(&tile)).map(|c| c.3);
                let indices = crag.unwrap_or_else(|| r.part.as_ref().map_or(self.meshes[r.mesh].count, |p| p.len() as u32));
                (indices / 3) as u64 * (r.to - r.from) as u64
            };
            runs.iter().map(triangles).sum::<u64>()
        };
        self.stats = Stats {
            draws: visible.len() as u32 + 1 + drops.iter().filter(|&&n| n > 0).count() as u32,
            instances: visible.iter().map(|r| r.to - r.from).sum(),
            triangles: count(&visible) + drops.map(|n| n as u64 / 3).iter().sum::<u64>(),
            shadow_triangles: casters.iter().zip(again).filter(|(_, again)| *again).map(|(c, _)| count(c)).sum(),
        };
    }

    fn forge(&self) -> Forge<'_> {
        Forge {
            device: &self.device,
            shader: &self.shader,
            layouts: [&self.picture_layout, &self.mirror_layout, &self.bounce.layout],
            cache: self.kept.as_ref().map(|(cache, _)| cache),
        }
    }

    /// Begin to build, on a thread of its own, what is built for a number of samples to a pixel.
    pub(crate) fn sample_soon(&self, samples: u32) -> std::thread::JoinHandle<Sampled> {
        let (device, queue) = (self.device.clone(), self.queue.clone());
        let layouts = [&self.picture_layout, &self.mirror_layout, &self.bounce.layout, &self.frame_layout].map(Clone::clone);
        let cache = self.kept.as_ref().map(|(cache, _)| cache.clone());
        let (format, ids, own) = (self.format, self.ids, self.own_pipelines.is_some());
        std::thread::spawn(move || {
            let [picture, mirror, bounce, frame] = &layouts;
            let shader = scene_shader(&device, samples);
            let forge = Forge { device: &device, shader: &shader, layouts: [picture, mirror, bounce], cache: cache.as_ref() };
            forge.sampled(&queue, frame, format, ids, samples, own)
        })
    }

    /// Take what `sample_soon` built. All else stays as it is: what of the world is on the card, the
    /// game's text and pictures, the shadows. So nothing is read and sent to the card again.
    pub(crate) fn resample(&mut self, made: Sampled, samples: u32) {
        self.ground_pipeline = made.ground;
        self.verge_pipeline = made.verge;
        self.mesh_pipeline = made.mesh;
        self.sky_pipeline = made.sky;
        self.solid_pipelines[0] = made.solid;
        self.skinned_pipelines[0] = made.skinned;
        self.strand_pipeline = made.strands;
        self.glass_pipeline = made.glass;
        self.water_pipeline = made.water;
        self.lid_pipeline = made.lid;
        self.spray_pipeline = made.spray;
        self.smoke_pipeline = made.smoke;
        self.clear_pipelines = made.clear;
        self.unlit_pipelines = made.unlit;
        self.afloat = made.afloat;
        self.rain_pipelines = made.rain;
        self.ao_pipelines = made.ao;
        self.shader = made.shader;
        self.own_pipelines = made.own;
        // and what was made for the other number goes
        (self.mirror, self.scaled) = (None, None);
        self.samples = samples;
        self.unkept = self.kept.is_some();
    }

    /// Write what the card has compiled since the last time to its file, for the next start.
    // ponytail: written at once, in the frame that had to wait for the compiling anyway; on a thread
    // of its own if a phone is seen to wait for the file
    fn keep_pipelines(&mut self) {
        if !std::mem::take(&mut self.unkept) {
            return;
        }
        let Some((cache, file)) = &self.kept else { return };
        let Some(data) = cache.get_data() else { return };
        // whole or not at all: a file half written is one the card may be given
        let new = file.with_extension("new");
        let written = file.parent().map_or(Ok(()), std::fs::create_dir_all).and_then(|()| std::fs::write(&new, data)).and_then(|()| std::fs::rename(&new, file));
        if let Err(e) = written {
            eprintln!("cannot keep the card's pipelines in {}: {e}", file.display());
        }
    }

    fn make_mirror(&self, size: (u32, u32)) -> Mirror {
        let drawn = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let view = |format, samples, usage| {
            let made = self.device.create_texture(&wgpu::TextureDescriptor {
                label: Some(TARGET),
                size: wgpu::Extent3d { width: size.0, height: size.1, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage,
                view_formats: &[],
                texture_binding_view_dimension: None,
            });
            made.create_view(&Default::default())
        };
        let picture = view(self.format, 1, drawn | wgpu::TextureUsages::TEXTURE_BINDING);
        let read = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.mirror_layout,
            entries: &[wgpu::BindGroupEntry { binding: 5, resource: wgpu::BindingResource::TextureView(&picture) }],
        });
        let let_go = drawn | wgpu::TextureUsages::TRANSIENT_ATTACHMENT;
        Mirror {
            size,
            many: (self.samples > 1).then(|| view(self.format, self.samples, let_go)),
            ids: self.ids.then(|| view(IDS, 1, drawn)),
            depth: view(DEPTH, self.samples, let_go),
            picture,
            read,
        }
    }

    /// The game's text and rectangles, over a finished picture.
    pub(crate) fn overlay(&mut self, world: &World, on: &wgpu::Texture) {
        self.painter.paint(&self.device, &self.queue, &world.hud, on);
    }

    /// The same over a picture in memory, at its own size.
    pub(crate) fn overlay_picture(&mut self, world: &World, picture: &mut RgbaImage) {
        let (width, height) = picture.dimensions();
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT
            | wgpu::TextureUsages::COPY_SRC
            | wgpu::TextureUsages::COPY_DST;
        let on = target(&self.device, (width, height), self.format, usage);
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: None };
        self.queue.write_texture(on.as_image_copy(), picture, layout, on.size());
        self.overlay(world, &on);
        picture.copy_from_slice(&self.read(&on, width, height));
    }

    /// The depth of a scene. With a light of the game's own (`fit`) it is let go as soon as the scene
    /// is drawn, and on a card that can (a phone's) takes no memory.
    pub(crate) fn depth_view(&self, w: u32, h: u32) -> wgpu::TextureView {
        self.attachment(w, h, DEPTH)
    }

    /// The many-sampled picture the window draws into before averaging: let go once averaged, so it
    /// too takes no memory where a card can do without. With one sample nothing is drawn into it, and
    /// it is one pixel.
    pub(crate) fn color_view(&self, w: u32, h: u32) -> wgpu::TextureView {
        let (w, h) = if self.samples > 1 { (w, h) } else { (1, 1) };
        self.attachment(w, h, self.format)
    }

    fn attachment(&self, width: u32, height: u32, format: wgpu::TextureFormat) -> wgpu::TextureView {
        self.device
            .create_texture(&wgpu::TextureDescriptor {
                label: Some(TARGET),
                size: wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: self.samples,
                dimension: wgpu::TextureDimension::D2,
                format,
                usage: match format {
                    DEPTH if !self.lone => wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                    _ => wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TRANSIENT_ATTACHMENT,
                },
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default())
    }

    pub(crate) fn grade_times(&self) -> Option<wgpu::RenderPassTimestampWrites<'_>> {
        self.clock.as_ref().map(|clock| clock.times(GRADE))
    }

    /// The marks again with those of the grading, which is after the rest.
    pub(crate) fn tell_grade_times(&self, encoder: &mut wgpu::CommandEncoder) {
        if let Some(clock) = &self.clock {
            encoder.resolve_query_set(&clock.marks, 0..2 * PASSES as u32, &clock.told, 0);
        }
    }

    /// Have the passes of the frames from now on timed, where the card tells, or no longer.
    pub(crate) fn time_passes(&mut self, on: bool) {
        if !on {
            self.clock = None;
        } else if self.clock.is_none() && self.device.features().contains(wgpu::Features::TIMESTAMP_QUERY) {
            self.clock = Some(Clock::new(&self.device));
        }
    }

    /// What the card worked on the last frame's passes, in milliseconds: only on those it had, as one that is not
    /// drawn leaves the marks of the time before. Another program's work goes between frames and not into a pass.
    pub(crate) fn card_ms(&mut self) -> Option<f32> {
        let marks = self.clock.as_ref()?.marks(&self.device, &self.queue);
        let clock = self.clock.as_mut()?;
        let new = marks.iter().filter(|m| m[0] > clock.last && m[1] >= m[0]);
        let worked = new.map(|m| m[1] - m[0]).sum::<u64>() as f32 * self.queue.get_timestamp_period() / 1e6;
        clock.last = marks.iter().map(|m| m[1]).fold(clock.last, u64::max);
        Some(worked)
    }

    /// Draw `frames` times with no window, the game's text and rectangles included. Returns the
    /// last frame's counts and the milliseconds a frame took, once the pictures are on the card.
    pub fn measure(&mut self, world: &World, width: u32, height: u32, frames: u32) -> (Stats, f32) {
        let (counts, ms, _) = self.measure_passes(world, width, height, frames);
        (counts, ms)
    }

    /// The same, with the milliseconds of the parts of a frame by name: `cpu`, to make the frame
    /// ready, and on a card that tells, what each pass took there. Far shadows are drawn only when
    /// the view has moved on, so theirs are those of the one time.
    pub fn measure_passes(&mut self, world: &World, width: u32, height: u32, frames: u32) -> (Stats, f32, Vec<(&'static str, f32)>) {
        self.fit(world);
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT;
        let out = target(&self.device, (width, height), self.format, usage);
        let out_view = out.create_view(&Default::default());
        let depth = self.depth_view(width, height);
        // one sample draws straight into the picture, with what each pixel is beside it; many are
        // averaged into it, as in the window
        let many = (self.samples > 1).then(|| self.color_view(width, height));
        let ids = self.ids.then(|| self.id_target(width, height).create_view(&Default::default()));
        let (color, resolve) = match &many {
            Some(many) => (many, Some(&out_view)),
            None => (&out_view, None),
        };
        let frame = |r: &mut Renderer| {
            r.draw(world, (width, height), color, resolve, ids.as_ref(), &depth);
            r.overlay(world, &out);
            r.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        };
        self.clock = self.device.features().contains(wgpu::Features::TIMESTAMP_QUERY).then(|| Clock::new(&self.device));
        frame(self);
        self.far_drawn = None;
        frame(self);
        let far = self.clock.as_ref().map(|c| c.read(&self.device, &self.queue)[1]);
        let mut passes = [0.0; PASSES];
        // reading the clock takes time of its own, so those frames are apart
        for _ in 0..10 {
            frame(self);
            if let Some(clock) = &self.clock {
                passes.iter_mut().zip(clock.read(&self.device, &self.queue)).for_each(|(sum, ms)| *sum += ms / 10.0);
            }
        }
        self.clock = None;
        let started = std::time::Instant::now();
        let mut cpu = 0.0;
        for _ in 0..frames {
            let began = std::time::Instant::now();
            self.draw(world, (width, height), color, resolve, ids.as_ref(), &depth);
            cpu += began.elapsed().as_secs_f32() * 1000.0 / frames as f32;
            self.overlay(world, &out);
            self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        }
        let ms = started.elapsed().as_secs_f32() * 1000.0 / frames as f32;
        let mut parts = vec![("cpu", cpu)];
        if let Some(far) = far {
            parts.extend([("shadow", passes[0]), ("far_shadow", far), ("scene", passes[2]), ("corners", passes[3]), ("smooth", passes[4]), ("bounce", passes[5]), ("grade", passes[GRADE])]);
        }
        (self.stats, ms, parts)
    }

    /// A draw that is not seen, so that what the first picture needs is on the card before it is.
    pub(crate) fn warm_up(&mut self, world: &World, size: (u32, u32), color: &wgpu::TextureView, depth: &wgpu::TextureView) {
        let unseen = target(&self.device, size, self.format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        self.draw(world, size, color, Some(&unseen.create_view(&Default::default())), None, depth);
    }

    pub(crate) fn id_target(&self, w: u32, h: u32) -> wgpu::Texture {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        target(&self.device, (w, h), IDS, usage)
    }

    /// A picture at its own size, drawn as a window does, by a renderer of 4 samples.
    pub(crate) fn capture_as_window(&mut self, world: &World, width: u32, height: u32) -> RgbaImage {
        self.fit(world);
        self.bounce.settle = true;
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let out = target(&self.device, (width, height), self.format, usage);
        let (color, depth) = (self.color_view(width, height), self.depth_view(width, height));
        self.draw(world, (width, height), &color, Some(&out.create_view(&Default::default())), None, &depth);
        self.overlay(world, &out);
        let mut rgba = self.read(&out, width, height);
        rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        RgbaImage::from_raw(width, height, rgba).expect("a whole picture")
    }

    /// The same as the window has just shown it, by the window's own renderer; none where the window's
    /// pixels are not of four bytes.
    pub(crate) fn capture_window(&mut self, world: &World, (width, height): (u32, u32)) -> Option<RgbaImage> {
        use wgpu::TextureFormat as F;
        let blue_first = match self.format {
            F::Rgba8Unorm | F::Rgba8UnormSrgb => false,
            F::Bgra8Unorm | F::Bgra8UnormSrgb => true,
            _ => return None,
        };
        let mut picture = self.capture_as_window(world, width, height);
        if blue_first {
            picture.pixels_mut().for_each(|p| p.0.swap(0, 2));
        }
        Some(picture)
    }

    /// Draw with no window and bring the pixels back.
    pub fn capture(&mut self, world: &World, width: u32, height: u32) -> Frame {
        self.bounce.settle = true;
        self.next_frame(world, width, height)
    }

    /// The same with its light as far as it has come, as one frame after another in a window.
    fn next_frame(&mut self, world: &World, width: u32, height: u32) -> Frame {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC;
        let color = target(&self.device, (width, height), self.format, usage);
        let ids = self.id_target(width, height);
        let depth = self.depth_view(width, height);
        let (color_at, ids_at) = (color.create_view(&Default::default()), ids.create_view(&Default::default()));
        self.draw(world, (width, height), &color_at, None, Some(&ids_at), &depth);
        self.overlay(world, &color);
        let mut rgba = self.read(&color, width, height);
        // edge coverage is left in the alpha channel; a saved picture should be solid
        rgba.iter_mut().skip(3).step_by(4).for_each(|a| *a = 255);
        Frame {
            rgba,
            ids: bytemuck::pod_collect_to_vec(&self.read(&ids, width, height)),
        }
    }

    fn read(&self, texture: &wgpu::Texture, width: u32, height: u32) -> Vec<u8> {
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let usage = wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ;
        let staging = buffer(&self.device, (row * height) as u64, usage);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        encoder.copy_texture_to_buffer(
            texture.as_image_copy(),
            wgpu::TexelCopyBufferInfo {
                buffer: &staging,
                layout: wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(row), rows_per_image: None },
            },
            wgpu::Extent3d { width, height, depth_or_array_layers: 1 },
        );
        self.queue.submit([encoder.finish()]);
        staging.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("cannot read the picture back"));
        self.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        let mapped = staging.slice(..).get_mapped_range().expect("cannot read the picture back");
        mapped.chunks(row as usize).flat_map(|r| &r[..(width * 4) as usize]).copied().collect()
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::{Vec2, Vec3};

    use super::*;
    use crate::{Mesh, Pose, Surface, Terrain};

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn what_shines_glints_and_what_glows_is_bright_in_the_dark() {
        let mut world = World::new();
        // red paint: matte, polished, and matte with a green light of its own
        let surfaces = [
            None,
            Some(Surface { rough: 0.25, ..Default::default() }),
            Some(Surface { glow: [0.0, 1.0, 0.0], ..Default::default() }),
        ];
        for (i, surface) in surfaces.into_iter().enumerate() {
            let mut ball = Mesh::capsule(0.0, 0.5, [0.3, 0.02, 0.02]);
            ball.material = surface.map(|s| world.add_surface(s));
            let ball = world.add_mesh(ball);
            let at = Vec3::new(1.2 - 1.2 * i as f32, 10.0, 0.0);
            world.add_static(&format!("ball{i}"), ball, Mat4::from_translation(at), None);
        }
        world.camera.fixed = Some((Vec3::new(0.0, 10.5, -4.0), Vec3::new(0.0, 10.0, 0.0)));
        let mut renderer = Renderer::offscreen();
        // the most green of any pixel of a thing, of which a red ball has little
        let green = |frame: &Frame, id: u32| {
            let of_it = frame.ids.iter().zip(frame.rgba.chunks(4)).filter(|(at, _)| **at == id);
            of_it.map(|(_, p)| p[1]).max().expect("on screen")
        };
        let day = renderer.capture(&world, 320, 180);
        let (matte, polished) = (green(&day, 1), green(&day, 2));
        assert!(polished > matte.saturating_add(60), "a glint: {matte} matte, {polished} polished");
        world.hour = Some(0.0);
        let night = renderer.capture(&world, 320, 180);
        let (matte, glowing) = (green(&night, 1), green(&night, 3));
        assert!(glowing > 180 && matte < 80, "{matte} matte, {glowing} glowing");
    }

    #[test]
    fn a_pane_glows_to_one_outside_and_not_to_one_in_the_house() {
        let room = |from: f32, to: f32| [Vec3::new(from, 0.0, -2.0), Vec3::new(to, 3.0, 2.0)];
        let lamp = |room| Lamp { at: Vec3::ZERO, color: [1.0; 3], reach: 5.0, room, sky: 1.0 };
        // two rooms side by side, the panes of both in one mesh whose origin is in the first
        let house = [lamp(room(-4.0, 1.0)), lamp(room(1.0, 4.0))];
        let lit = |eye: Vec3| pane_lit(&house, Vec3::Y, eye);
        assert!(lit(Vec3::new(0.0, 1.5, 9.0)), "from the yard");
        assert!(!lit(Vec3::new(-2.0, 1.5, 0.0)), "from the room");
        assert!(!lit(Vec3::new(3.0, 1.5, 0.0)), "from the next room");
        assert!(!pane_lit(&house, Vec3::new(60.0, 1.0, 0.0), Vec3::ZERO), "no lamp by it");
    }

    /// With no card: the shader is sound for one sample and for many, and what a pixel is worked out from is
    /// what the corners before it give, place for place.
    #[test]
    fn what_a_pixel_takes_is_what_its_corners_give() {
        use wgpu::naga::{self, Binding, TypeInner, valid};
        for samples in [1, 4] {
            let module = naga::front::wgsl::parse_str(&scene_code(samples)).expect("a shader");
            valid::Validator::new(valid::ValidationFlags::all(), valid::Capabilities::all()).validate(&module).expect("a sound one");
            let places = |ty, binding: &Option<Binding>| {
                let parts = match &module.types[ty].inner {
                    TypeInner::Struct { members, .. } => members.iter().map(|m| (m.ty, m.binding.clone())).collect(),
                    _ => vec![(ty, binding.clone())],
                };
                let place = |(ty, binding): (_, Option<Binding>)| match binding {
                    Some(Binding::Location { location, interpolation, .. }) => Some((location, interpolation, module.types[ty].inner.clone())),
                    _ => None,
                };
                parts.into_iter().filter_map(place).collect::<Vec<_>>()
            };
            let entry = |name: &str| &module.entry_points.iter().find(|e| e.name == name).expect(name).function;
            let from = |vs: &'static str, all: &[&'static str]| all.iter().map(|&fs| (vs, fs)).collect::<Vec<_>>();
            let pairs = [
                from("vs", &["fs_ground", "fs_verge", "fs_mesh", "fs_solid", "fs_glass", "fs_unlit", "fs_unlit_solid", "fs_own", "fs_own_solid"]),
                from("vs_skinned", &["fs_skinned", "fs_own", "fs_own_solid"]),
                from("vs_strand", &["fs_strand"]),
                from("vs_water", &["fs_water"]),
                from("vs_clear", &["fs_clear"]),
                from("vs_clear_skinned", &["fs_clear"]),
            ];
            for (vs, fs) in pairs.concat() {
                let given = entry(vs).result.as_ref().map(|r| places(r.ty, &r.binding)).expect("corners");
                for taken in entry(fs).arguments.iter().flat_map(|a| places(a.ty, &a.binding)) {
                    assert!(given.contains(&taken), "{fs} takes {taken:?}, and {vs} gives {given:?}");
                }
            }
        }
    }

    #[test]
    fn lamps_that_light_nothing_in_view_are_put_last() {
        let view = camera::rh::proj::directx::perspective(1.0, 1.0, 0.1, 2000.0) * camera::rh::view::look_to_mat4(Vec3::ZERO, Vec3::NEG_Z, Vec3::Y);
        let room = |z: f32| [Vec3::new(-2.0, -1.0, z - 2.0), Vec3::new(2.0, 1.0, z + 2.0)];
        // behind, ahead, about the eye, and behind
        let many = [5.0, -6.0, 1.0, 8.0].map(|z| Lamp { at: Vec3::new(0.0, 0.0, z), color: [1.0; 3], reach: 8.0, room: room(z), sky: 1.0 });
        let (mut lamps, count) = lamps_near(&many, Vec3::ZERO, 1.0, false);
        assert_eq!(count, 4);
        assert_eq!(lamps_in_view(&sides(view), &mut lamps, count), 2);
        assert_eq!([0, 1, 2, 3].map(|i| lamps[i][0][2]), [1.0, -6.0, 5.0, 8.0]);
    }

    #[test]
    fn the_nearest_lamps_are_lit_and_fade_with_distance() {
        let lamp = |x| Lamp { at: Vec3::X * x, color: [2.0; 3], reach: 5.0, room: [Vec3::ZERO; 2], sky: 0.5 };
        let many: Vec<Lamp> = (0..12).rev().map(|i| lamp(i as f32)).chain([lamp(32.0), lamp(100.0)]).collect();
        let (out, count) = lamps_near(&many, Vec3::ZERO, 1.0, false);
        assert_eq!(count, LAMPS as u32);
        assert_eq!(out.map(|l| l[0][0]), [0.0, 1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0]);
        let (out, count) = lamps_near(&many[12..], Vec3::ZERO, 1.0, false);
        // half way through the fade: half the light, and half way back to the whole sky
        assert_eq!((count, out[0][1]), (1, [1.0, 1.0, 1.0, 0.75]));
        // a floodlight is seen from farther, and keeps none of the near ones from their place
        let flood = Lamp { reach: 90.0, ..lamp(90.0) };
        let (out, count) = lamps_near(&[&[flood][..], &many[4..]].concat(), Vec3::ZERO, 1.0, false);
        assert_eq!((count, out[LAMPS - 1][0][0]), (LAMPS as u32, 7.0));
        let (out, count) = lamps_near(&[flood, lamp(100.0)], Vec3::ZERO, 1.0, false);
        assert_eq!((count, out[0][1]), (1, [2.0, 2.0, 2.0, 0.5]));
    }

    /// A lamp lights the inside of its room and nothing outside it, and a pane is seen through.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_lamp_stays_in_its_room_and_glass_is_seen_through() {
        let mut world = World::new();
        world.add_box("near", Vec3::new(-1.5, 0.0, 4.0), Vec3::new(1.0, 1.0, 0.1), [0.2; 3], false);
        world.add_box("far", Vec3::new(1.5, 0.0, 4.0), Vec3::new(1.0, 1.0, 0.1), [0.2; 3], false);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        let mut renderer = Renderer::offscreen();
        let dark = renderer.capture(&world, 320, 180);
        // the box on the screen's left is at +x
        let room = [Vec3::new(0.0, -2.0, 0.0), Vec3::new(3.0, 2.0, 5.0)];
        world.lamps.push(Lamp { at: Vec3::new(0.0, 0.0, 2.0), color: [4.0; 3], reach: 8.0, room, sky: 1.0 });
        let lit = renderer.capture(&world, 320, 180);
        let light = |f: &Frame, x: usize| f.rgba[4 * (90 * 320 + x)..][..3].iter().map(|&v| v as i32).sum::<i32>();
        assert!(light(&lit, 80) > light(&dark, 80) + 30, "lit: {} {}", light(&lit, 80), light(&dark, 80));
        assert_eq!(light(&lit, 240), light(&dark, 240), "the lamp shone through its room's side");
        let mut pane = crate::Mesh::cuboid(Vec3::new(4.0, 3.0, 0.01), [1.0, 0.0, 0.0]);
        pane.material = None;
        let pane = world.add_mesh(pane);
        let glass = crate::Batch {
            name: "pane".into(),
            levels: vec![(pane, 100.0)],
            instances: vec![Mat4::from_translation(Vec3::Z * 3.0)],
            look: Look::Glass,
            shadows: true,
        };
        world.add_batch(glass);
        let seen = renderer.capture(&world, 320, 180);
        assert!(seen.ids[90 * 320 + 80] == lit.ids[90 * 320 + 80], "what is behind is what is seen");
        let red = |f: &Frame| i32::from(f.rgba[4 * (90 * 320 + 80)]) - i32::from(f.rgba[4 * (90 * 320 + 80) + 2]);
        assert!(red(&seen) > red(&lit) + 5, "tinted: {} {}", red(&seen), red(&lit));
    }

    /// Smoke is soft: it greys what is behind its middle, and not what is behind its sheet's corners.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn smoke_is_soft_and_seen_through() {
        let mut world = World::new();
        world.add_box("wall", Vec3::new(0.0, 0.0, 4.0), Vec3::new(4.0, 3.0, 0.1), [0.8, 0.0, 0.0], false);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        let mut renderer = Renderer::offscreen();
        let clear = renderer.capture(&world, 320, 180);
        let mesh = world.add_mesh(crate::Mesh::sheet([0.3; 3]));
        let instances = vec![crate::Batch::puff(Vec3::Z * 3.0, 0.8, 0.6, 0.3)];
        world.add_batch(crate::Batch { name: "smoke".into(), levels: vec![(mesh, 50.0)], instances, look: Look::Smoke, shadows: true });
        let seen = renderer.capture(&world, 320, 180);
        let red = |f: &Frame, x: usize, y: usize| i32::from(f.rgba[4 * (y * 320 + x)]);
        let (before, after) = (red(&clear, 160, 90), red(&seen, 160, 90));
        assert!(after < before - 10 && after > before / 5, "greyed, not hidden: {before} {after}");
        // a card drawn in software may round one step of colour otherwise
        assert!((red(&clear, 188, 62) - red(&seen, 188, 62)).abs() <= 1, "the sheet's corner shows");
    }

    #[test]
    fn what_is_cut_away_does_not_colour_the_smaller_copies() {
        let mut picture = RgbaImage::from_pixel(2, 2, image::Rgba([0, 0, 0, 0]));
        picture.put_pixel(0, 0, image::Rgba([200, 100, 0, 255]));
        let [r, g, b, a] = halved(&picture).get_pixel(0, 0).0;
        assert!(r > 195 && g > 97 && b == 0, "the leaf keeps its colour: {r} {g} {b}");
        assert_eq!(a, 64);
    }

    /// The wide shadow picture is kept between frames, so a thing that moves has to have it drawn again.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_far_shadow_goes_when_its_thing_does() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 0.0));
        // floating, far past the close shadow square, so that its shadow shows apart from it
        world.add_box("roof", Vec3::new(0.0, 30.0, 150.0), Vec3::new(15.0, 1.0, 15.0), [1.0; 3], false);
        world.camera.fixed = Some((Vec3::new(0.0, 100.0, 0.0), Vec3::new(0.0, 0.0, 150.0)));
        let mut renderer = Renderer::offscreen();
        let before = renderer.capture(&world, 640, 360);
        world.move_thing("roof", Pose::from_translation(Vec3::new(0.0, 30.0, -200.0)));
        let after = renderer.capture(&world, 640, 360);
        let light = |f: &Frame, i: usize| f.rgba[4 * i..4 * i + 3].iter().map(|&v| v as i32).sum::<i32>();
        let ground = |i: &usize| before.ids[*i] == 1 && after.ids[*i] == 1;
        let lit = (0..before.ids.len()).filter(ground).filter(|&i| light(&after, i) > light(&before, i) + 40).count();
        assert!(lit > 500, "the shadow stayed: {lit} pixels of ground got lighter");
    }

    /// A low sun throws a long shadow: what casts it counts however far towards the sun it stands.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_low_sun_keeps_the_shadow_of_what_stands_far_off() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |_, _| 0.0));
        world.hour = Some(17.3);
        let sun = crate::day::at_hour(17.3).to_light;
        let along = Vec3::new(sun.x, 0.0, sun.z).normalize();
        // a tall slab 110 m towards the sun from what is looked at, its shadow lying back over it
        let tall = 110.0 * sun.y / Vec3::new(sun.x, 0.0, sun.z).length() + 6.0;
        let across = Vec3::new(-along.z, 0.0, along.x);
        let turn = rapier3d::glamx::Quat::from_rotation_y(along.x.atan2(along.z));
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(2.0, tall / 2.0, 0.5), [1.0; 3]));
        let place = Mat4::from_rotation_translation(turn, along * 110.0 + Vec3::Y * tall / 2.0);
        world.add_static("slab", mesh, place, None);
        world.camera.fixed = Some((Vec3::Y * 30.0 + across * 2.0, Vec3::ZERO));
        let frame = Renderer::offscreen().capture(&world, 320, 180);
        let light = |at: Vec3| {
            let p = projection(Vec3::Y * 30.0 + across * 2.0, Vec3::ZERO, 320.0 / 180.0).project_point3(at);
            let (x, y) = (((p.x * 0.5 + 0.5) * 320.0) as usize, ((0.5 - p.y * 0.5) * 180.0) as usize);
            frame.rgba[4 * (y * 320 + x)..][..3].iter().map(|&v| i32::from(v)).sum::<i32>()
        };
        let (behind, beside) = (light(Vec3::ZERO), light(across * 6.0));
        assert!(behind + 30 < beside, "no shadow: {behind} behind the slab, {beside} beside it");
    }

    /// A camera that leans half the way round sees the same upside down: the sky, the shadows, the fog and all that is
    /// worked out from the depth of a picture lean with it.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_camera_on_its_head_sees_the_same_upside_down() {
        const ALL: usize = 320 * 180;
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(256, 2.0, |x, z| (x * 0.05).sin() * 3.0 + (z * 0.04).cos() * 2.0));
        world.hour = Some(16.0);
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(2.0, 6.0, 1.0), [0.7, 0.3, 0.2]));
        world.add_static("post", mesh, Mat4::from_translation(Vec3::new(5.0, 6.0, 0.0)), None);
        world.camera.fixed = Some((Vec3::new(-4.0, 12.0, 30.0), Vec3::new(2.0, 9.0, 0.0)));
        let mut seen = |roll: f32| {
            world.camera.roll = roll;
            Renderer::offscreen().capture(&world, 320, 180).rgba
        };
        let (level, turned) = (seen(0.0), seen(std::f32::consts::PI));
        let off = |i: usize, j: usize| (0..3).map(|c| (i32::from(level[4 * i + c]) - i32::from(turned[4 * j + c])).abs()).max().unwrap_or(0);
        let changed = (0..ALL).filter(|&i| off(i, i) > 24).count();
        let wrong = (0..ALL).filter(|&i| off(i, ALL - 1 - i) > 24).count();
        assert!(changed > ALL / 3 && wrong < ALL / 50, "{changed} pixels changed, {wrong} of them not to what is across from them, of {ALL}");
    }

    /// A bare wall is as even a kilometre from the world's middle as it is there: its corners are looked for from the
    /// eye, or what is lost of large numbers would lie over it as a pattern of dark lines.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_wall_far_from_the_worlds_middle_has_no_pattern_on_it() {
        let mut renderer = Renderer::offscreen();
        let mut spread = |at: Vec3| {
            let mut world = World::new();
            world.hour = Some(12.0);
            world.quality.bounce = false;
            let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(40.0, 40.0, 1.0), [0.6; 3]));
            world.add_static("wall", mesh, Mat4::from_translation(at), None);
            world.camera.fixed = Some((at + Vec3::new(12.0, 2.0, 14.0), at));
            let frame = renderer.capture(&world, 640, 360);
            let light = |i: usize| frame.rgba[4 * i..4 * i + 3].iter().map(|&v| i32::from(v)).sum::<i32>();
            // (from one pixel to the next but one, for the light to be let change slowly)
            (0..640 * 360 - 2).filter(|i| i % 640 < 638).map(|i| (light(i) - light(i + 2)).abs()).sum::<i32>() as f32 / (640.0 * 360.0)
        };
        let (here, there) = (spread(Vec3::ZERO), spread(Vec3::new(1000.0, 80.0, 700.0)));
        assert!(there < here + 0.3, "{there} from pixel to pixel far off, {here} in the middle");
    }

    /// What lies flat on a wall half a millimetre thick stays on it as the camera creeps, however far from the
    /// world's middle: a picture's paint went in and out of its board.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn what_lies_flat_on_a_wall_is_drawn_whole_far_from_the_middle() {
        let mut renderer = Renderer::offscreen();
        let mut world = World::new();
        world.hour = Some(12.0);
        let at = Vec3::new(1000.0, 80.0, 700.0);
        let mut wall = crate::Mesh::cuboid(Vec3::new(2.0, 2.0, 0.5), [0.0, 0.0, 0.6]);
        let paint = crate::Mesh::cuboid(Vec3::new(1.9, 1.9, 0.5005), [0.6, 0.0, 0.0]);
        wall.indices.extend(paint.indices.iter().map(|i| i + wall.vertices.len() as u32));
        wall.vertices.extend(paint.vertices);
        let mesh = world.add_mesh(wall);
        world.add_static("wall", mesh, Mat4::from_translation(at), None);
        for step in 0..12 {
            let eye = at + Vec3::new(0.3 + 0.013 * step as f32, 0.1, 3.5);
            world.camera.fixed = Some((eye, at + Vec3::new(0.2, 0.0, 0.5)));
            let frame = renderer.capture(&world, 320, 180);
            let gone = (0..320 * 180).filter(|i| (90..230).contains(&(i % 320)) && frame.rgba[4 * i] < frame.rgba[4 * i + 2]).count();
            assert_eq!(gone, 0, "pixels of the wall that show through its paint, step {step}");
        }
    }

    /// The sky's light does not get under a roof, by night either, when no sun's shadow says so.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn under_a_roof_it_is_darker_than_beside_it_and_a_room_is_darker_at_night() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        world.add_box("roof", Vec3::new(0.0, 3.0, 0.0), Vec3::new(3.0, 0.1, 7.0), [1.0; 3], false);
        let (eye, at) = (Vec3::new(0.0, 1.6, -9.0), Vec3::new(2.0, 0.0, 0.0));
        world.camera.fixed = Some((eye, at));
        let mut renderer = Renderer::offscreen();
        let mut floor = |world: &mut World, hour: f32| {
            world.hour = Some(hour);
            let frame = renderer.capture(world, 320, 180);
            [Vec3::ZERO, Vec3::X * 6.0].map(|on| {
                let p = projection(eye, at, 320.0 / 180.0).project_point3(on);
                let (x, y) = (((p.x * 0.5 + 0.5) * 320.0) as usize, ((0.5 - p.y * 0.5) * 180.0) as usize);
                frame.rgba[4 * (y * 320 + x)..][..3].iter().map(|&v| i32::from(v)).sum::<i32>()
            })
        };
        // low graphics does without: only the moon shades what is under the roof
        world.graphics = Graphics::Low;
        let [dim, _] = floor(&mut world, 0.0);
        world.graphics = Graphics::High;
        let [under, beside] = floor(&mut world, 0.0);
        assert!(dim > under + 10, "low {dim}, high {under}");
        assert!(under * 10 < beside * 6, "{under} under the roof by night, {beside} beside it");
        let [noon, _] = floor(&mut world, 12.0);
        assert!(under < noon, "{under} under the roof by night, {noon} at noon");
    }

    /// Snow lies on leaves and grass too: a green wood does not stay green through a blizzard.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn snow_greys_leaves_and_grass() {
        let mut world = World::new();
        world.hour = Some(12.0);
        world.camera.fixed = Some((Vec3::new(0.0, 4.0, -6.0), Vec3::ZERO));
        for (name, look, x) in [("leaves", Look::Foliage, 1.5), ("grass", Look::Grass, -1.5)] {
            let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(1.0, 1.0, 1.0), [0.1, 0.4, 0.05]));
            world.add_batch(crate::Batch {
                name: name.into(),
                levels: vec![(mesh, 100.0)],
                instances: vec![Mat4::from_translation(Vec3::X * x)],
                look,
                shadows: false,
            });
        }
        let mut renderer = Renderer::offscreen();
        // the mean of how far from grey the pixels of each are
        let mut coloured = |world: &World| {
            let frame = renderer.capture(world, 320, 180);
            [1, 2].map(|id| {
                let of: Vec<f32> = (0..frame.ids.len())
                    .filter(|&i| frame.ids[i] == id)
                    .map(|i| {
                        let p = &frame.rgba[4 * i..4 * i + 3];
                        let (low, high) = (p.iter().min().unwrap(), p.iter().max().unwrap());
                        f32::from(high - low) / f32::from(*high).max(1.0)
                    })
                    .collect();
                assert!(of.len() > 500, "not seen: {}", of.len());
                of.iter().sum::<f32>() / of.len() as f32
            })
        };
        let green = coloured(&world);
        world.weather.snowed = 1.0;
        let white = coloured(&world);
        for (i, what) in ["leaves", "grass"].into_iter().enumerate() {
            assert!(white[i] < green[i] * 0.5, "{what}: {:.2} green, {:.2} snowed on", green[i], white[i]);
        }
    }

    /// A frond with a leg standing across it goes to one side of the leg as a whole, its root where
    /// it was, and comes back when the leg has gone.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_plant_gives_way_to_a_leg_as_one_piece() {
        let mut world = World::new();
        world.hour = Some(12.0);
        world.camera.fixed = Some((Vec3::new(0.5, 3.0, -0.01), Vec3::new(0.5, 0.0, 0.0)));
        // a strip 0.9 long and 0.06 wide from the root along +x, in ten joined lengths
        let mut mesh = crate::Mesh::new(Vec::new(), Vec::new(), None);
        for i in 0..=10 {
            let x = i as f32 * 0.09;
            for z in [-0.03, 0.03] {
                mesh.vertices.push(Vertex { pos: [x, 0.02, z], normal: [0.0, 1.0, 0.0], color: [0.1, 0.5, 0.1], uv: [0.0; 2] });
            }
        }
        for i in 0..10 {
            let a = i * 2;
            mesh.indices.extend([a, a + 1, a + 2, a + 2, a + 1, a + 3]);
        }
        assert!(super::drawn(&mesh, &pieces(&mesh)).iter().all(|v| (v.piece[0] - 0.45).abs() < 0.001), "one piece");
        let mesh = world.add_mesh(mesh);
        world.add_batch(crate::Batch {
            name: "frond".into(),
            levels: vec![(mesh, 100.0)],
            instances: vec![Mat4::IDENTITY],
            look: Look::Foliage,
            shadows: false,
        });
        world.add_walker("leg", Vec3::new(50.0, 0.0, 0.0), 0.0);
        let mut renderer = Renderer::offscreen();
        // the mean row of the strip's pixels in each fifth of its length, root end first
        let mut rows = |world: &World| {
            let frame = renderer.capture(world, 320, 320);
            let of: Vec<(usize, usize)> =
                (0..frame.ids.len()).filter(|&i| frame.ids[i] != 0).map(|i| (i % 320, i / 320)).collect();
            assert!(of.len() > 300, "not seen: {}", of.len());
            let (low, high) = of.iter().fold((320, 0), |(l, h), p| (l.min(p.0), h.max(p.0)));
            let root_right = of.iter().any(|p| p.0 == high) && world_x_grows_leftward(world);
            let mut sums = [(0.0f32, 0.0f32); 5];
            for (x, y) in of {
                let k = ((x - low) * 5 / (high - low + 1)).min(4);
                let k = if root_right { 4 - k } else { k };
                sums[k] = (sums[k].0 + y as f32, sums[k].1 + 1.0);
            }
            sums.map(|(s, n)| s / n.max(1.0))
        };
        fn world_x_grows_leftward(world: &World) -> bool {
            let (eye, at) = world.camera();
            (at - eye).cross(Vec3::Y).x < 0.0
        }
        let free = rows(&world);
        // a shin across the outer part of it, a little to one side of its middle
        world.set_limbs("leg", &[(Vec3::new(0.55, 0.0, 0.02), Vec3::new(0.55, 0.8, 0.02), 0.05)]);
        let shoved = rows(&world);
        assert!((shoved[0] - free[0]).abs() < 4.0, "the root moved: {free:?} {shoved:?}");
        let tip = shoved[4] - free[4];
        assert!(tip.abs() > 8.0, "it did not give way: {free:?} {shoved:?}");
        assert!((shoved[3] - free[3]) * tip > 0.0, "it was torn: {free:?} {shoved:?}");
        world.set_limbs("leg", &[(Vec3::new(9.0, 0.0, 0.0), Vec3::new(9.0, 0.8, 0.0), 0.05)]);
        let back = rows(&world);
        assert!((back[4] - free[4]).abs() < 1.0, "it did not come back: {free:?} {back:?}");
    }

    /// A skinned thing is drawn where its bones put it, and the others sharing its mesh are not moved.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn bones_carry_what_is_drawn() {
        let mut world = World::new();
        let mut mesh = crate::Mesh::cuboid(Vec3::splat(0.5), [1.0; 3]);
        mesh.pulled = vec![Pulled { bones: [1, 0, 0, 0], weights: [1.0, 0.0, 0.0, 0.0], hair: 0.0 }; mesh.vertices.len()].into();
        let mesh = world.add_mesh(mesh);
        for name in ["one", "two"] {
            world.add_static(name, mesh, Mat4::from_translation(Vec3::Z * 5.0), None);
        }
        // the second bone goes off to the side; the camera looks along +Z, so +x is to the left
        world.set_bones("one", vec![Mat4::IDENTITY, Mat4::from_translation(Vec3::X * 2.0)]);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        let frame = Renderer::offscreen().capture(&world, 320, 180);
        let seen = |x: usize| frame.ids[90 * 320 + x];
        assert_eq!((seen(160), seen(98)), (2, 1), "the unposed one in the middle, the posed one aside");
    }

    /// Leaves give way to a body: nothing of them is drawn inside it, and all of them without one.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn leaves_are_not_drawn_inside_a_body() {
        let mut world = World::new();
        // a wall of leaves, seen face on, with someone standing in it
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(2.0, 2.0, 0.005), [1.0; 3]));
        let at = Mat4::from_translation(Vec3::new(0.0, 1.0, 4.0));
        let leaves = crate::Batch {
            name: "leaves".into(),
            levels: vec![(mesh, 100.0)],
            instances: vec![at],
            look: Look::Foliage,
            shadows: false,
        };
        world.add_batch(leaves);
        world.camera.fixed = Some((Vec3::new(0.0, 1.0, 0.0), Vec3::new(0.0, 1.0, 4.0)));
        let mut renderer = Renderer::offscreen();
        let middle = |f: &Frame| f.ids[90 * 320 + 160];
        assert_eq!(middle(&renderer.capture(&world, 320, 180)), 1);
        world.add_walker("anna", Vec3::new(0.0, 0.0, 4.0), 0.0);
        // the walker itself is left out, to see what is drawn of the leaves where it is
        world.place_thing("anna", Mat4::from_scale(Vec3::ZERO));
        let frame = renderer.capture(&world, 320, 180);
        assert_eq!(middle(&frame), 0, "leaves inside the body");
        // ids are things first, so the leaves are number 2 now that there is a walker
        assert_eq!(frame.ids[90 * 320 + 110], 2, "and the rest of them as they were");
        // limbs the game gives take the place of the capsule
        world.set_limbs("anna", &[(Vec3::new(-0.6, 1.0, 4.0), Vec3::new(0.6, 1.0, 4.0), 0.1)]);
        let frame = renderer.capture(&world, 320, 180);
        assert_eq!((middle(&frame), frame.ids[50 * 320 + 160]), (0, 2));
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_picture_larger_than_the_card_takes_is_shrunk() {
        let mut world = World::new();
        let wide = world.add_material(RgbaImage::from_pixel(10_000, 4, image::Rgba([255, 0, 0, 255])));
        let mut mesh = crate::Mesh::cuboid(Vec3::ONE, [1.0; 3]);
        mesh.material = Some(wide);
        let mesh = world.add_mesh(mesh);
        world.add_static("box", mesh, Mat4::from_translation(Vec3::Z * 4.0), None);
        world.camera.fixed = Some((Vec3::ZERO, Vec3::Z));
        let frame = Renderer::offscreen().capture(&world, 64, 64);
        let middle = &frame.rgba[4 * (32 * 64 + 32)..][..3];
        assert!(middle[0] > 40 && middle[0] / 2 > middle[1], "red: {middle:?}");
    }

    #[test]
    fn no_graphics_card_is_an_error_that_says_so() {
        let mut none = wgpu::InstanceDescriptor::new_without_display_handle();
        none.backends = wgpu::Backends::empty();
        let made = Renderer::new(&wgpu::Instance::new(none), None, 1);
        assert!(made.err().is_some_and(|e| e.starts_with("no graphics adapter")));
    }

    /// The way taken with no graphics card, forced.
    #[test]
    #[ignore = "needs a software graphics adapter, as Windows has: cargo test --release -- --ignored"]
    fn with_no_graphics_card_the_software_adapter_is_taken() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let found = adapter(&instance, None, true).expect("a software adapter");
        assert_eq!(found.get_info().device_type, wgpu::DeviceType::Cpu);
    }

    /// Just after sunset the light still comes from the sun's side, and the moon is not up there.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn there_is_no_second_disc_in_the_sky_at_dusk() {
        let mut world = World::new();
        world.hour = Some(18.1);
        world.camera.fixed = Some((Vec3::ZERO, crate::day::at_hour(18.1).to_light));
        let frame = Renderer::offscreen().capture(&world, 320, 180);
        let light = |x: usize, y: usize| frame.rgba[4 * (y * 320 + x)..][..3].iter().map(|&v| v as i32).sum::<i32>();
        // a disc there would be some 6 pixels across
        let around = [light(150, 90), light(170, 90), light(160, 80), light(160, 100)].iter().sum::<i32>() / 4;
        let middle = light(160, 90);
        assert!((middle - around).abs() < 15, "a disc: {middle} in {around}");
    }

    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn what_a_card_compiles_is_kept_for_the_next_start_where_it_gives_that_out() {
        let mut world = World::new();
        world.add_box("box", Vec3::ZERO, Vec3::ONE, [1.0; 3], false);
        world.add_player(Vec3::new(0.0, 0.0, -6.0), 0.0);
        world.light = Some(crate::Light::default());
        let folder = std::env::temp_dir().join(format!("wayfire-pipelines-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut sizes = Vec::new();
        for _ in 0..2 {
            let card = Card::open_keeping(&instance, None, Some(folder.clone())).expect("a graphics card");
            let file = card.kept.as_ref().map(|(_, file)| file.clone());
            let mut renderer = Renderer::made(card, 1, true, 1);
            assert!(renderer.capture(&world, 64, 64).ids.contains(&1));
            // only Vulkan gives it out: elsewhere nothing is asked for and nothing written
            match file {
                Some(file) => sizes.push(std::fs::metadata(&file).expect("written after the first picture").len()),
                None => assert!(!folder.exists(), "a folder for nothing"),
            }
            assert!(!renderer.unkept);
        }
        println!("kept: {sizes:?} bytes");
        // more than Vulkan's 32-byte header: a software card gives out little else (84 bytes on CI)
        assert!(sizes.iter().all(|&size| size > 32), "{sizes:?}");
        let _ = std::fs::remove_dir_all(folder);
    }

    /// The graphics card's own checks refuse a wrong pipeline, so drawing once is the test.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn draws_for_the_window_and_for_pictures() {
        let mut world = World::new();
        world.add_box("box", Vec3::ZERO, Vec3::ONE, [1.0; 3], false);
        world.add_player(Vec3::new(0.0, 0.0, -6.0), 0.0);
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        let mut window = Renderer::new(&instance, None, 4).expect("a graphics card");
        let out = target(&window.device, (64, 64), window.format, wgpu::TextureUsages::RENDER_ATTACHMENT);
        let (color, depth) = (window.color_view(64, 64), window.depth_view(64, 64));
        window.draw(&world, (64, 64), &color, Some(&out.create_view(&Default::default())), None, &depth);
        world.draw_text("Hi", Vec2::ZERO, 200.0, [1.0; 4]);
        world.draw_rect(Vec2::ZERO, Vec2::splat(100.0), [1.0; 4]);
        window.overlay(&world, &out);

        let (stats, _) = Renderer::offscreen().measure(&world, 64, 64, 1);
        assert!(stats.triangles >= 12, "the box was not drawn");
        assert!(Renderer::offscreen().capture(&world, 64, 64).ids.contains(&1));
    }
}
