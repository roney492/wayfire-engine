//! Light that comes off what it falls on (`bounce.wgsl` says how it is worked out): what is drawn
//! into the blocks and when, which probes send out rays this frame, and what is kept on the card for
//! them. A game does nothing for it, and nothing is worked out before the game runs.

use rapier3d::glamx::{IVec3, Mat4, Vec3};

use super::{Instance, Renderer, SHADE, buffer, model_of, target};
use crate::world::Print;
use crate::{Graphics, Look, World};

/// The probes of a grid each way, the metres between them in the fine grid and the wide one, and the
/// same of the blocks. The shader has these too.
const PROBES: IVec3 = IVec3::new(24, 10, 24);
const PROBE_COUNT: usize = 24 * 10 * 24;
const APART: [f32; 2] = [1.0, 4.0];
const BLOCKS: IVec3 = IVec3::new(128, 64, 128);
const BLOCK_COUNT: usize = 128 * 64 * 128;
const BLOCK: [f32; 2] = [0.25, 1.0];
/// Pixels to a block when it is drawn into, each way: the parts of a block of the fine grid that are
/// told apart, of which it keeps a bit each.
const PARTS: [u32; 2] = [4, 1];
/// The blocks follow the camera in steps of so many, and are drawn anew for each step.
const STEP: i32 = 8;
/// Nothing with less than this round it, in metres, is drawn into them.
const LEAST: [f32; 2] = [0.3, 1.0];
/// Frames between two times that the blocks are drawn anew for something that moves.
const PAUSE: u64 = 6;
/// How far ahead of the camera the middle of it all is, in metres: what is behind it is not seen.
const AHEAD: f32 = 4.0;
/// Probes of each grid that send out rays in a frame, besides those the camera has just come to: all
/// of the fine grid in half a second, and of the wide one in two.
const TURN: [usize; 2] = [192, 48];
/// One of so many of the fine grid's while the light stays as it is.
const CALM: usize = 2;
/// Frames for which all of them do after it has changed: by the sky's light, a lamp, or something set
/// down, taken away or shut. A turn brings a probe four tenths of the way, and each wall the light
/// goes on to from the last takes turns of its own: a room by an open door is ten seconds growing light.
const HURRY: u64 = 600;
/// What moves after so many frames with nothing moving is something new; what goes on moving is not.
const REST: u64 = 60;
/// A number that shares no factor with `PROBE_COUNT`: probes that take turns lie far apart, so that a
/// change does not sweep through a room.
const STRIDE: usize = 2657;
/// As many probes as are worked out at a time.
const CHUNK: usize = 1024;
/// As many new probes as a frame works out as the camera goes; past that it is somewhere else.
const MOST_NEW: usize = 3 * CHUNK;
/// Times round all of the probes for a still picture, and for a camera that is suddenly elsewhere:
/// each carries light one wall on.
const ROUNDS: [usize; 2] = [8, 3];
/// Numbers to a probe in the store between the two compute shaders.
const FOUND: usize = 137;
/// On a probe's number: what it knew before does not count, and nor does what the others know.
const ANEW: u32 = 0x8000_0000;
const FIRST: u32 = 0x4000_0000;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Told {
    middle: [f32; 4],
    first: [[i32; 4]; 2],
    low: [[f32; 4]; 2],
    sky: [f32; 4],
}

/// A run of one mesh to draw into the blocks.
struct Run {
    mesh: usize,
    from: u32,
    to: u32,
    part: Option<std::ops::Range<u32>>,
    ground: bool,
}

/// What is on the card while the light is worked out.
struct Store {
    blocks: wgpu::Buffer,
    asked: wgpu::Buffer,
    /// The scene's and the rays' view of the probes.
    read: wgpu::BindGroup,
    /// By grid and axis.
    cuts: [[wgpu::BindGroup; 3]; 2],
    trace: wgpu::BindGroup,
    keep: wgpu::BindGroup,
    /// What the blocks are drawn onto; nothing is kept of it.
    onto: wgpu::TextureView,
    instances: wgpu::Buffer,
}

/// What a grid of blocks was last drawn from: its low corner in steps, the world's `still` count, how
/// things that move lay, and the frame.
#[derive(Clone, Copy, PartialEq)]
struct Drawn {
    low: IVec3,
    still: u64,
    lay: u64,
    frame: u64,
}

pub(super) struct Bounce {
    pub(super) layout: wgpu::BindGroupLayout,
    work: [wgpu::BindGroupLayout; 3],
    /// What draws into the blocks and what sends out the rays, with what they are built of. Built
    /// when light is first worked out: a game with a light of its own never has them, and a phone's
    /// card can take many seconds over the two that only count.
    pipelines: Option<([wgpu::RenderPipeline; 2], [wgpu::ComputePipeline; 2])>,
    shader: wgpu::ShaderModule,
    cut_layout: wgpu::PipelineLayout,
    compute_layouts: [wgpu::PipelineLayout; 2],
    cache: Option<wgpu::PipelineCache>,
    uniform: wgpu::Buffer,
    /// In place of the probes while they are not in use.
    none: wgpu::BindGroup,
    store: Option<Store>,
    /// The next picture is a still one: its light is to be as it would be after a long look.
    pub(super) settle: bool,
    drawn: [Option<Drawn>; 2],
    first: Option<[IVec3; 2]>,
    /// The sky's light when probes were last lit.
    sky: Vec3,
    frame: u64,
    /// The parts of a turn that probes have had, what the light was when it last changed (the sky's, and
    /// a number for the rest), whether what moves has lately, and the frame up to which there is hurry.
    turned: [usize; 2],
    lit: (Vec3, u64),
    lay: (u64, u64),
    hurry: u64,
    /// For the frame at hand: what to draw into each grid of blocks, and how many probes to ask in
    /// each go, from which place in the list.
    runs: [Option<Vec<Run>>; 2],
    goes: Vec<(u32, u32)>,
}

impl Bounce {
    pub(super) fn new(
        device: &wgpu::Device,
        shader: &wgpu::ShaderModule,
        [frame, picture]: [&wgpu::BindGroupLayout; 2],
        cache: Option<&wgpu::PipelineCache>,
    ) -> Bounce {
        let entry = |binding, visibility, ty| wgpu::BindGroupLayoutEntry { binding, visibility, ty, count: None };
        let layout = |entries: &[wgpu::BindGroupLayoutEntry]| {
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries })
        };
        let of = |ty, has_dynamic_offset| wgpu::BindingType::Buffer { ty, has_dynamic_offset, min_binding_size: None };
        let uniform = of(wgpu::BufferBindingType::Uniform, false);
        let read = of(wgpu::BufferBindingType::Storage { read_only: true }, false);
        let write = of(wgpu::BufferBindingType::Storage { read_only: false }, false);
        // the list of probes is taken a chunk at a time
        let list = of(wgpu::BufferBindingType::Storage { read_only: true }, true);
        let picture_of = wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        };
        let onto = wgpu::BindingType::StorageTexture {
            access: wgpu::StorageTextureAccess::WriteOnly,
            format: wgpu::TextureFormat::Rgba16Float,
            view_dimension: wgpu::TextureViewDimension::D2,
        };
        let (all, compute) = (wgpu::ShaderStages::VERTEX_FRAGMENT | wgpu::ShaderStages::COMPUTE, wgpu::ShaderStages::COMPUTE);
        let probes = layout(&[entry(0, all, uniform), entry(1, all, picture_of), entry(2, all, picture_of), entry(3, all, read)]);
        let work = [
            layout(&[entry(0, wgpu::ShaderStages::VERTEX_FRAGMENT, uniform), entry(1, wgpu::ShaderStages::FRAGMENT, write)]),
            layout(&[entry(2, compute, read), entry(3, compute, list), entry(4, compute, write)]),
            layout(&[entry(3, compute, list), entry(4, compute, write), entry(5, compute, onto), entry(6, compute, onto), entry(7, compute, write)]),
        ];
        let pipeline_layout = |groups: [Option<&wgpu::BindGroupLayout>; 4]| {
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: None,
                bind_group_layouts: &groups,
                immediate_size: 0,
            })
        };
        let cut_layout = pipeline_layout([frame, picture, &probes, &work[0]].map(Some));
        let compute_layouts = [[Some(frame), None, Some(&probes), Some(&work[1])], [None, None, None, Some(&work[2])]].map(pipeline_layout);
        let uniform = buffer(device, size_of::<Told>() as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let none = probes_group(device, &probes, &uniform, [(1, 1); 2], 4, wgpu::TextureUsages::TEXTURE_BINDING).0;
        Bounce {
            layout: probes,
            work,
            pipelines: None,
            shader: shader.clone(),
            cut_layout,
            compute_layouts,
            cache: cache.cloned(),
            uniform,
            none,
            store: None,
            settle: false,
            drawn: [None; 2],
            first: None,
            sky: Vec3::ONE,
            frame: 0,
            turned: [0; 2],
            lit: (Vec3::ZERO, 0),
            lay: (0, 0),
            hurry: 0,
            runs: [None, None],
            goes: Vec::new(),
        }
    }

    /// What the scene reads the light from.
    pub(super) fn group(&self) -> &wgpu::BindGroup {
        self.store.as_ref().map_or(&self.none, |s| &s.read)
    }

    fn make_pipelines(&self, device: &wgpu::Device) -> ([wgpu::RenderPipeline; 2], [wgpu::ComputePipeline; 2]) {
        let cut = ["fs_cut", "fs_cut_ground"].map(|fs| {
            crate::loading::breathe();
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: None,
                layout: Some(&self.cut_layout),
                vertex: wgpu::VertexState {
                    module: &self.shader,
                    entry_point: Some("vs_cut"),
                    compilation_options: Default::default(),
                    buffers: &super::vertex_layouts()[..2],
                },
                primitive: wgpu::PrimitiveState { cull_mode: None, ..Default::default() },
                depth_stencil: None,
                multisample: Default::default(),
                // a pass has to be onto something, but what it finds goes into the blocks
                fragment: Some(wgpu::FragmentState {
                    module: &self.shader,
                    entry_point: Some(fs),
                    compilation_options: Default::default(),
                    targets: &[Some(wgpu::ColorTargetState { format: SHADE, blend: None, write_mask: wgpu::ColorWrites::empty() })],
                }),
                multiview_mask: None,
                cache: self.cache.as_ref(),
            })
        });
        let compute = [("trace", &self.compute_layouts[0]), ("store", &self.compute_layouts[1])].map(|(name, layout)| {
            crate::loading::breathe();
            device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: Some(layout),
                module: &self.shader,
                entry_point: Some(name),
                compilation_options: Default::default(),
                cache: self.cache.as_ref(),
            })
        });
        (cut, compute)
    }

    fn make_store(&mut self, device: &wgpu::Device, queue: &wgpu::Queue) {
        if self.pipelines.is_none() {
            self.pipelines = Some(self.make_pipelines(device));
        }
        use wgpu::BufferUsages as B;
        // a tile for each probe, its border included: across for x and y, down for z and the grid
        let size = |tile: u32| (240 * tile, 48 * tile);
        let usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::STORAGE_BINDING;
        let (read, [light, depth], moved) = probes_group(device, &self.layout, &self.uniform, [size(8), size(10)], 2 * PROBE_COUNT * 4, usage);
        // a word for each block of both grids, and two of bits for each of the fine one's
        let blocks = buffer(device, 4 * BLOCK_COUNT as u64 * 4, B::STORAGE | B::COPY_DST);
        // two lists of all the probes: the first time round, and after
        let asked = buffer(device, (2 * chunks() * CHUNK * 4) as u64, B::STORAGE | B::COPY_DST);
        let found = buffer(device, (CHUNK * FOUND * 4) as u64, B::STORAGE);
        let bind = |layout, entries: &[(u32, wgpu::BindingResource)]| {
            let entries: Vec<_> = entries.iter().map(|(binding, r)| wgpu::BindGroupEntry { binding: *binding, resource: r.clone() }).collect();
            device.create_bind_group(&wgpu::BindGroupDescriptor { label: None, layout, entries: &entries })
        };
        let list = wgpu::BindingResource::Buffer(wgpu::BufferBinding {
            buffer: &asked,
            offset: 0,
            size: wgpu::BufferSize::new((CHUNK * 4) as u64),
        });
        let cuts = [0u32, 1].map(|grid| {
            [0u32, 1, 2].map(|axis| {
                let told = super::filled(device, queue, bytemuck::cast_slice(&[grid, axis, 0, 0]), B::UNIFORM);
                bind(&self.work[0], &[(0, told.as_entire_binding()), (1, blocks.as_entire_binding())])
            })
        });
        let trace = bind(&self.work[1], &[(2, blocks.as_entire_binding()), (3, list.clone()), (4, found.as_entire_binding())]);
        let view = wgpu::BindingResource::TextureView;
        let keep = bind(
            &self.work[2],
            &[(3, list), (4, found.as_entire_binding()), (5, view(&light)), (6, view(&depth)), (7, moved.as_entire_binding())],
        );
        let side = BLOCKS.x as u32 * PARTS[0];
        let onto = target(device, (side, side), SHADE, wgpu::TextureUsages::RENDER_ATTACHMENT).create_view(&Default::default());
        let instances = buffer(device, 64, B::VERTEX | B::COPY_DST);
        self.store = Some(Store { blocks, asked, read, cuts, trace, keep, onto, instances });
        (self.drawn, self.first) = ([None; 2], None);
    }
}

fn chunks() -> usize {
    (2 * PROBE_COUNT).div_ceil(CHUNK)
}

/// The probes as the scene reads them: with what, the light and depth pictures and where each hangs.
fn probes_group(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform: &wgpu::Buffer,
    sizes: [(u32, u32); 2],
    places: usize,
    usage: wgpu::TextureUsages,
) -> (wgpu::BindGroup, [wgpu::TextureView; 2], wgpu::Buffer) {
    let views = sizes.map(|size| target(device, size, wgpu::TextureFormat::Rgba16Float, usage).create_view(&Default::default()));
    let moved = buffer(device, places as u64, wgpu::BufferUsages::STORAGE);
    let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: None,
        layout,
        entries: &[
            wgpu::BindGroupEntry { binding: 0, resource: uniform.as_entire_binding() },
            wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&views[0]) },
            wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::TextureView(&views[1]) },
            wgpu::BindGroupEntry { binding: 3, resource: moved.as_entire_binding() },
        ],
    });
    (group, views, moved)
}

/// The number of the probe that hangs at `cell` of grid `k`, whichever way the grid has moved.
fn number(k: usize, cell: IVec3) -> u32 {
    let at = cell.rem_euclid(PROBES);
    (at.x + PROBES.x * (at.y + PROBES.y * at.z)) as u32 + (k * PROBE_COUNT) as u32
}

/// The probes to ask this frame: those that a grid now has and had not before, and those whose turn
/// it is after so many of each grid have `turned`, of the fine grid's one of so many `calm`. None when the
/// grids are somewhere else altogether.
fn turn(was: [IVec3; 2], now: [IVec3; 2], turned: &mut [usize; 2], calm: usize) -> Option<Vec<u32>> {
    let mut asked = Vec::new();
    for k in 0..2 {
        let by = (now[k] - was[k]).abs();
        if by.cmpge(PROBES).any() {
            return None;
        }
        if by != IVec3::ZERO {
            for i in 0..PROBE_COUNT as i32 {
                let cell = now[k] + IVec3::new(i % PROBES.x, i / PROBES.x % PROBES.y, i / (PROBES.x * PROBES.y));
                let had = cell - was[k];
                if had.cmplt(IVec3::ZERO).any() || had.cmpge(PROBES).any() {
                    asked.push(number(k, cell) | ANEW);
                }
            }
        }
    }
    // a step of both grids at once, up a hill, is two goes and is no reason to work out all there is
    if asked.len() > MOST_NEW {
        return None;
    }
    for (k, count) in TURN.into_iter().enumerate() {
        let from = turned[k];
        turned[k] += if k == 0 { count / calm } else { count };
        asked.extend((from..turned[k]).map(|i| ((i * STRIDE) % PROBE_COUNT + k * PROBE_COUNT) as u32));
    }
    asked.truncate(MOST_NEW);
    Some(asked)
}

/// What light is thrown back by: what is solid to look at, and not leaves, which let it through.
fn throws_back(look: Look) -> bool {
    matches!(look, Look::Plain | Look::Ground)
}

/// Whether a thing is drawn into the blocks at all: bodies that bend are not, nor people.
fn counts(world: &World, i: usize) -> bool {
    let thing = &world.things[i];
    throws_back(thing.look) && !thing.hidden && world.meshes.head(thing.mesh).pulled.is_empty() && !world.hides(i) && !world.is_person(thing.body)
}

fn stays(world: &World, i: usize) -> bool {
    let thing = &world.things[i];
    world.physics.bodies[thing.body].is_fixed() && !thing.moved
}

/// Whether a ball reaches into grid `k` of the blocks, whose low corner is `corner`.
fn reaches(k: usize, corner: Vec3, at: Vec3, radius: f32) -> bool {
    let half = BLOCKS.as_vec3() * BLOCK[k] * 0.5;
    ((at - corner - half).abs() - half).max(Vec3::ZERO).length() < radius
}

impl Renderer {
    /// Work out what of the light is to be done this frame, and put what it takes on the card.
    pub(super) fn plan_bounce(&mut self, world: &World, eye: Vec3, toward: Vec3, sky: Vec3) {
        let settle = std::mem::take(&mut self.bounce.settle);
        self.bounce.goes.clear();
        self.bounce.runs = [None, None];
        let on = world.graphics == Graphics::High && crate::quality::of(world).bounce && world.light.is_none();
        if !on {
            // its memory is given back
            if self.bounce.store.take().is_some() {
                self.queue.write_buffer(&self.bounce.uniform, 0, &[0; size_of::<Told>()]);
            }
            return;
        }
        if self.bounce.store.is_none() {
            self.bounce.make_store(&self.device, &self.queue);
        }
        self.bounce.frame += 1;
        let frame = self.bounce.frame;
        let middle = eye + Vec3::new(toward.x, 0.0, toward.z).normalize_or_zero() * AHEAD;
        let first = APART.map(|apart| (middle / apart).floor().as_ivec3() - PROBES / 2 + 1);
        let calm = self.calm(world, middle, sky, frame);
        let turned = &mut self.bounce.turned;
        let goes = self.bounce.first.filter(|_| !settle).and_then(|was| turn(was, first, turned, calm));
        let anew = goes.is_none();

        let mut all: Vec<Instance> = Vec::new();
        for k in 0..2 {
            let step = BLOCK[k] * STEP as f32;
            let low = (middle / step).round().as_ivec3() - BLOCKS / STEP / 2;
            let corner = low.as_vec3() * step;
            // the wide grid has only what stays where it is
            let lay = if k == 0 { self.bounce.lay.0 } else { 0 };
            let same = |was: &Drawn| (was.low, was.still, was.lay) == (low, world.still, lay);
            // what moves may wait a little, and so may the wide grid when the fine one is drawn
            let waits = |was: &Drawn| {
                was.low == low && frame < was.frame + PAUSE || k == 1 && self.bounce.runs[0].is_some() && (was.low - low).abs().max_element() < 3
            };
            if anew || !self.bounce.drawn[k].as_ref().is_some_and(|was| same(was) || waits(was)) {
                self.bounce.drawn[k] = Some(Drawn { low, still: world.still, lay, frame });
                self.bounce.runs[k] = Some(self.gather_blocks(world, k, corner, &mut all));
            }
        }
        let meshes: Vec<usize> = self.bounce.runs.iter().flatten().flatten().map(|r| r.mesh).collect();
        self.put_on_card(world, meshes.into_iter());

        let Some(store) = &mut self.bounce.store else { return };
        let bytes: &[u8] = bytemuck::cast_slice(&all);
        if bytes.len() as u64 > store.instances.size() {
            let usage = wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST;
            store.instances = buffer(&self.device, (bytes.len() as u64).next_power_of_two(), usage);
        }
        if !bytes.is_empty() {
            self.queue.write_buffer(&store.instances, 0, bytes);
        }
        match goes {
            Some(asked) => {
                self.queue.write_buffer(&store.asked, 0, bytemuck::cast_slice(&asked));
                // a flash of lightning is not taken in: `bounced` adds it
                if world.weather.flash <= 0.0 || self.bounce.first != Some(first) {
                    self.bounce.goes.extend((0..asked.len()).step_by(CHUNK).map(|at| (at as u32, CHUNK.min(asked.len() - at) as u32)));
                }
            }
            None => {
                let count = 2 * PROBE_COUNT;
                let mut asked: Vec<u32> = (0..count as u32).map(|n| n | ANEW | FIRST).collect();
                asked.resize(chunks() * CHUNK, 0);
                asked.extend((0..count as u32).map(|n| n | ANEW));
                self.queue.write_buffer(&store.asked, 0, bytemuck::cast_slice(&asked));
                // drawn in software a round takes seconds, and two are most of it
                let rounds = if self.software.is_some() { 2 } else { ROUNDS[usize::from(!settle)] };
                for round in 0..rounds {
                    let list = if round == 0 { 0 } else { chunks() * CHUNK };
                    self.bounce.goes.extend((0..count).step_by(CHUNK).map(|at| ((list + at) as u32, CHUNK.min(count - at) as u32)));
                }
            }
        }
        if world.weather.flash <= 0.0 || anew {
            self.bounce.sky = sky;
        }
        self.bounce.first = Some(first);
        let low = |k: usize| {
            let step = BLOCK[k] * STEP as f32;
            (self.bounce.drawn[k].map_or(Vec3::ZERO, |d| d.low.as_vec3() * step)).extend(BLOCK[k]).to_array()
        };
        let told = Told {
            middle: middle.extend(1.0).to_array(),
            first: first.map(|c| c.extend(0).to_array()),
            low: [low(0), low(1)],
            sky: self.bounce.sky.extend(0.0).to_array(),
        };
        self.queue.write_buffer(&self.bounce.uniform, 0, bytemuck::bytes_of(&told));
    }

    /// The part of its probes that a frame needs ask, one of so many: all for a while after the light
    /// has changed. What moves all the time counts for nothing new.
    fn calm(&mut self, world: &World, middle: Vec3, sky: Vec3, frame: u64) -> usize {
        let step = BLOCK[0] * STEP as f32;
        let corner = ((middle / step).round().as_ivec3() - BLOCKS / STEP / 2).as_vec3() * step;
        let lay = self.lie_of_movers(world, corner);
        let mut lamps = Print::default();
        lamps.add(world.still);
        for lamp in world.lit().iter() {
            // a flame that flickers is the same flame
            lamps.floats(&(lamp.at * 2.0).round().to_array());
            lamps.add(u64::from(lamp.color.iter().any(|&c| c > 0.02)));
        }
        let bounce = &mut self.bounce;
        let (was, rest) = bounce.lit;
        let darker = (sky - was).abs().max_element() > 0.03 * was.max_element().max(0.01);
        if darker || rest != lamps.value() {
            bounce.lit = (sky, lamps.value());
            bounce.hurry = frame + HURRY;
        }
        let (lay_was, moved) = bounce.lay;
        if lay != lay_was {
            if frame > moved + REST {
                bounce.hurry = frame + HURRY;
            }
            bounce.lay = (lay, frame);
        }
        if frame < bounce.hurry { 1 } else { CALM }
    }

    /// How far a thing reaches from its middle as it lies.
    fn radius_of(&self, world: &World, i: usize, model: &Mat4) -> f32 {
        let scale = [model.x_axis, model.y_axis, model.z_axis].map(|a| a.truncate().length());
        self.meshes[world.things[i].mesh].radius * scale[0].max(scale[1]).max(scale[2])
    }

    /// Whether a thing that can move is narrower than a block: a tool at work would have it all drawn anew
    /// over and over, and hides next to no light.
    fn slight(&self, world: &World, i: usize) -> bool {
        !stays(world, i) && self.meshes[world.things[i].mesh].wide < BLOCK[0]
    }

    /// A number that is another one when anything in the fine grid that can move has: a door, a crate.
    fn lie_of_movers(&self, world: &World, corner: Vec3) -> u64 {
        let mut lay = Print::default();
        for i in (0..world.things.len()).filter(|&i| !stays(world, i) && counts(world, i) && !self.slight(world, i)) {
            let model = model_of(world, i);
            let radius = self.radius_of(world, i, &model);
            if radius >= LEAST[0] && reaches(0, corner, model.w_axis.truncate(), radius) {
                lay.add(i as u64);
                lay.floats(&model.to_cols_array().map(|v| (v * 50.0).round()));
            }
        }
        lay.value()
    }

    /// What stands in grid `k` of the blocks, whose low corner is `corner`.
    fn gather_blocks(&self, world: &World, k: usize, corner: Vec3, all: &mut Vec<Instance>) -> Vec<Run> {
        let within = |at: Vec3, radius: f32| reaches(k, corner, at, radius);
        let mut runs: Vec<Run> = Vec::new();
        let mut push = |mesh: usize, model: Mat4, part: Option<std::ops::Range<u32>>, ground: bool| {
            let at = all.len() as u32;
            // tiles of ground that follow one another are one draw, and so are copies of one mesh
            match (runs.last_mut(), &part) {
                (Some(Run { mesh: last, part: Some(had), .. }), Some(part)) if (*last, had.end) == (mesh, part.start) => {
                    had.end = part.end;
                    return;
                }
                (Some(Run { mesh: last, to, part: None, .. }), None) if (*last, *to) == (mesh, at) => *to += 1,
                _ => runs.push(Run { mesh, from: at, to: at + 1, part, ground }),
            }
            all.push(Instance { model: model.to_cols_array_2d(), id: 0, look: Look::Plain as u32, bones: 0, tint: [1.0; 4], wave: [0.0; 4] });
        };
        let painted = world.terrain.as_ref().is_some_and(|t| t.is_painted());
        for (i, thing) in world.things.iter().enumerate() {
            if !counts(world, i) || self.slight(world, i) {
                continue;
            }
            let mesh = world.meshes.head(thing.mesh);
            let model = model_of(world, i);
            if !mesh.chunks.is_empty() {
                for chunk in &mesh.chunks {
                    if within(model.transform_point3(chunk.center), chunk.radius) {
                        push(thing.mesh, model, Some(chunk.indices.clone()), thing.look == Look::Ground && !painted);
                    }
                }
                continue;
            }
            let radius = self.radius_of(world, i, &model);
            if radius < LEAST[k] || k == 1 && !stays(world, i) || !within(model.w_axis.truncate(), radius) {
                continue;
            }
            push(world.as_light_as(thing.mesh, radius / BLOCK[k]), model, None, false);
        }
        for batch in world.batches.iter().filter(|b| b.shadows && throws_back(b.look)) {
            // a middle level of detail will do close by, and the coarsest far off
            let last = batch.levels.len() - 1;
            let mesh = batch.levels[if k == 0 { last.min(1) } else { last }].0;
            let wide = self.meshes[batch.levels[0].0].radius;
            for model in &batch.instances {
                let radius = wide * model.x_axis.truncate().length();
                if radius >= LEAST[k] && within(model.w_axis.truncate(), radius) {
                    push(mesh, *model, None, false);
                }
            }
        }
        runs
    }

    /// Do what was planned: before the scene is drawn, which reads it, and after the shadows, which it
    /// reads.
    pub(super) fn encode_bounce(&self, encoder: &mut wgpu::CommandEncoder, world: &World, times: Option<wgpu::ComputePassTimestampWrites>) {
        let (Some(store), Some(bound), Some((cut, compute))) = (&self.bounce.store, &self.bound, &self.bounce.pipelines) else { return };
        for (k, runs) in self.bounce.runs.iter().enumerate() {
            let Some(runs) = runs else { continue };
            let bytes = BLOCK_COUNT as u64 * 4;
            encoder.clear_buffer(&store.blocks, k as u64 * bytes, Some(bytes));
            if k == 0 {
                encoder.clear_buffer(&store.blocks, 2 * bytes, None);
            }
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &store.onto,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Discard },
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            let side = (BLOCKS.x as u32 * PARTS[k]) as f32;
            pass.set_viewport(0.0, 0.0, side, side, 0.0, 1.0);
            pass.set_bind_group(0, &bound.frame, &[]);
            pass.set_bind_group(2, &self.bounce.none, &[]);
            pass.set_vertex_buffer(1, store.instances.slice(..));
            for axis in &store.cuts[k] {
                pass.set_bind_group(3, axis, &[]);
                for run in runs {
                    let Some((vertices, indices, _)) = &self.meshes[run.mesh].buffers else { continue };
                    let picture = world.meshes.head(run.mesh).material.map_or(&bound.plain, |m| &self.pictures[m].0);
                    pass.set_pipeline(&cut[usize::from(run.ground)]);
                    pass.set_bind_group(1, picture, &[]);
                    pass.set_vertex_buffer(0, vertices.slice(..));
                    pass.set_index_buffer(indices.slice(..), wgpu::IndexFormat::Uint32);
                    pass.draw_indexed(run.part.clone().unwrap_or(0..self.meshes[run.mesh].count), 0, run.from..run.to);
                }
            }
        }
        if self.bounce.goes.is_empty() {
            return;
        }
        let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor { label: None, timestamp_writes: times });
        for &(from, count) in &self.bounce.goes {
            for (pipeline, work) in compute.iter().zip([&store.trace, &store.keep]) {
                pass.set_pipeline(pipeline);
                pass.set_bind_group(3, work, &[from * 4]);
                if std::ptr::eq(work, &store.trace) {
                    pass.set_bind_group(0, &bound.frame, &[]);
                    pass.set_bind_group(2, &store.read, &[]);
                }
                pass.dispatch_workgroups(count, 1, 1);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{Lamp, Terrain};
    use rapier3d::prelude::Pose;

    /// A room of white walls, 6 m each way and 3 high, with one of another colour on the side of -x.
    /// It has a doorway in the side of -z and a loose door that stands in it.
    fn room(left: [f32; 3]) -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(64, 2.0, |_, _| 0.0));
        world.hour = Some(12.0);
        let white = [0.8; 3];
        let mut wall = |name: &str, at: [f32; 3], half: [f32; 3], color| world.add_box(name, at.into(), half.into(), color, false);
        wall("floor", [0.0, 0.05, 0.0], [3.0, 0.05, 3.0], white);
        wall("roof", [0.0, 3.1, 0.0], [3.2, 0.1, 3.2], white);
        wall("left", [-3.1, 1.5, 0.0], [0.1, 1.5, 3.2], left);
        wall("right", [3.1, 1.5, 0.0], [0.1, 1.5, 3.2], white);
        wall("back", [0.0, 1.5, 3.1], [3.0, 1.5, 0.1], white);
        wall("front left", [-1.8, 1.5, -3.1], [1.2, 1.5, 0.1], white);
        wall("front right", [1.8, 1.5, -3.1], [1.2, 1.5, 0.1], white);
        wall("over the door", [0.0, 2.6, -3.1], [0.6, 0.4, 0.1], white);
        world.add_box("door", Vec3::new(0.0, 1.16, -3.1), Vec3::new(0.62, 1.05, 0.05), white, true);
        world
    }

    /// The colour in the middle of what is seen from `eye` towards `at`, from 0 to 255.
    fn seen(renderer: &mut Renderer, world: &mut World, eye: [f32; 3], at: [f32; 3]) -> Vec3 {
        world.camera.fixed = Some((eye.into(), at.into()));
        let frame = renderer.capture(world, 96, 54);
        let middle = (20..34).flat_map(|y| (38..58).map(move |x| 4 * (y * 96 + x)));
        middle.map(|i| Vec3::from_array([0, 1, 2].map(|c| f32::from(frame.rgba[i + c])))).sum::<Vec3>() / 280.0
    }

    /// By day a room is lit through its door, darker than outdoors, and is dark when the door shuts:
    /// nothing comes through the walls.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_room_is_lit_through_its_door() {
        let mut world = room([0.8; 3]);
        let mut renderer = Renderer::offscreen();
        let mut back = |world: &mut World| seen(&mut renderer, world, [0.0, 1.6, -1.0], [0.0, 1.4, 3.0]).y;
        let shut = back(&mut world);
        assert!(world.move_thing("door", Pose::from_translation(Vec3::new(9.0, 1.2, 0.0))));
        let open = back(&mut world);
        assert!(shut < 25.0, "{shut} with the door shut");
        assert!(open > shut + 30.0, "{open} with the door open, {shut} with it shut");
        world.quality.bounce = false;
        let even = back(&mut world);
        world.move_thing("door", Pose::from_translation(Vec3::new(0.0, 1.16, -3.1)));
        assert_eq!(even, back(&mut world), "a door makes no difference without it");
        world.quality.bounce = true;
        assert_eq!(shut, back(&mut world), "the same again");
    }

    /// Frame after frame, as in a window, a room grows light when its door opens as fast as if all the probes
    /// had their turn in every frame, though fewer do when nothing has changed for a while.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_room_grows_light_as_fast_as_ever_when_its_door_opens() {
        let grown = |always: bool| {
            let mut world = room([0.8; 3]);
            let mut renderer = Renderer::offscreen();
            let mut back = |world: &mut World| {
                if always {
                    renderer.bounce.hurry = u64::MAX;
                }
                world.camera.fixed = Some((Vec3::new(0.0, 1.6, -1.0), Vec3::new(0.0, 1.4, 3.0)));
                let frame = renderer.next_frame(world, 96, 54);
                frame.rgba.chunks(4).map(|p| f32::from(p[1])).sum::<f32>() / (96.0 * 54.0)
            };
            (0..300).for_each(|_| _ = back(&mut world));
            assert!(world.move_thing("door", Pose::from_translation(Vec3::new(9.0, 1.2, 0.0))));
            (0..1200).map(|_| back(&mut world)).collect::<Vec<f32>>()
        };
        let (new, old) = (grown(false), grown(true));
        for i in [0, 30, 60, 120, 240, 420, 599, 700, 800, 1000, 1199] {
            println!("frame {i}: {:.2} and {:.2} with all of them always", new[i], old[i]);
        }
        let apart = new.iter().zip(&old).map(|(a, b)| (a - b).abs()).fold(0.0, f32::max);
        assert!(new[1199] > new[0] + 15.0, "{} to {}", new[0], new[1199]);
        assert!(apart < 1.5, "{apart} of 255 apart");
    }

    /// What a lamp shines on lights the rest, in its own colour: a white floor is red by a red wall,
    /// and so is the way out, where the lamp does not shine.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_red_wall_reddens_what_is_by_it() {
        let mut world = room([0.8, 0.05, 0.05]);
        world.hour = Some(0.0);
        world.move_thing("door", Pose::from_translation(Vec3::new(9.0, 1.2, 0.0)));
        world.lamps.push(Lamp {
            at: Vec3::new(0.0, 2.4, 0.5),
            color: [0.5; 3],
            reach: 9.0,
            room: [Vec3::new(-3.0, 0.0, -3.0), Vec3::new(3.0, 3.0, 3.0)],
            sky: 1.0,
        });
        let mut renderer = Renderer::offscreen();
        let red = |c: Vec3| c.x / c.y.max(1.0);
        let mut floor = |world: &mut World, x: f32| seen(&mut renderer, world, [x, 1.6, 0.0], [x, 0.1, 0.4]);
        let (by_red, by_white) = (floor(&mut world, -2.6), floor(&mut world, 2.6));
        assert!(red(by_red) > red(by_white) * 1.08, "{by_red} by the red wall, {by_white} by the white one");
        let mut outside = |world: &mut World| seen(&mut renderer, world, [0.0, 1.6, -5.5], [0.0, 0.0, -4.2]);
        world.lamps[0].color = [4.0; 3];
        let lit = outside(&mut world);
        world.lamps.clear();
        let unlit = outside(&mut world);
        assert!(lit.x > unlit.x + 8.0, "{lit} before the door of a lit room, {unlit} of a dark one");
    }

    #[test]
    fn a_grid_that_moves_asks_the_probes_it_has_come_to_and_no_others() {
        let at = [IVec3::new(-3, 2, 7), IVec3::new(0, 0, 0)];
        let still = turn(at, at, &mut [960, 240], 1).expect("near");
        assert_eq!(still.len(), TURN[0] + TURN[1]);
        assert!(still.iter().all(|n| n & ANEW == 0));
        let on = turn(at, [at[0] + IVec3::X, at[1]], &mut [960, 240], 1).expect("near");
        let anew: Vec<u32> = on.iter().filter(|&n| n & ANEW != 0).map(|n| n & !ANEW).collect();
        assert_eq!(anew.len() as i32, PROBES.y * PROBES.z);
        // they take the places in the store of those left behind
        let left: std::collections::BTreeSet<u32> =
            (0..PROBES.y * PROBES.z).map(|i| number(0, at[0] + IVec3::new(0, i % PROBES.y, i / PROBES.y))).collect();
        assert_eq!(left, anew.into_iter().collect());
        // up a hill both grids go a step at once, and the frame does those and no more
        let up = turn(at, at.map(|a| a + IVec3::Y), &mut [960, 240], 1).expect("near");
        assert_eq!((up.iter().filter(|&&n| n & ANEW != 0).count(), up.len()), (2 * 24 * 24, 2 * 24 * 24 + TURN[0] + TURN[1]));
        assert!(turn(at, [at[0] + IVec3::X * 40, at[1]], &mut [960, 240], 1).is_none(), "somewhere else altogether");
        // everyone has a turn, in the calm too
        let rounds = PROBE_COUNT.div_ceil(TURN[1]);
        for calm in [1, CALM] {
            let mut turned = [0; 2];
            let all: std::collections::BTreeSet<u32> = (0..rounds).flat_map(|_| turn(at, at, &mut turned, calm).expect("near")).collect();
            assert_eq!((all.len(), turned), (2 * PROBE_COUNT, [rounds * TURN[0] / calm, rounds * TURN[1]]));
        }
    }
}
