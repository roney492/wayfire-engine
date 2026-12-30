//! Things, terrain, scenery, the player, and the check that nothing goes through anything.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::path::PathBuf;
use std::rc::Rc;

use image::RgbaImage;
use rapier3d::control::{CharacterAutostep, CharacterLength, KinematicCharacterController};
use rapier3d::glamx::{Mat4, Quat, Vec2, Vec3};
use rapier3d::parry::query::ShapeCastOptions;
use rapier3d::parry::query::details::closest_points_segment_segment_with_locations;
use rapier3d::parry::shape::{Segment, SegmentPointLocation};
use rapier3d::prelude::*;

use crate::pack::Key;
use crate::hud::{Hud, screen_of};
use crate::render::model_of;
use crate::report::Recorder;
use crate::scenery::{Scenery, Solid};
use crate::sound::{Audio, Sounds};
use crate::ways::Ways;

mod apart;
mod birds;
mod cable;
pub use cable::{Cable, Post};
pub use apart::{Meant, Posed};
pub use birds::{Bird, Birds, Deed, Did, Habit, Place, Spot};
mod boat;
mod car;
mod clear;
mod climb;
mod crag;
mod damage;
mod furnish;
mod hold;
mod impact;
mod ladder;
mod kept;
mod map;
mod pass;
pub use pass::{Doorway, Manner, Passing};
pub use map::MapView;
mod mover;
mod road;
pub(crate) mod shot;
mod spare;
mod shared;
mod stowed;
pub(crate) mod stand;
mod swim;
pub use climb::{BentLeg, Climb, ClimbLeg, Grip};
pub use ragdoll::Hold;
pub use clear::{Flesh, GroundNear};
pub use stand::{Leg, unlocked};
pub(crate) use car::keep::is_skirt;
pub use boat::{Berth, Boat, BoatBlow, BoatSeat, BoatState, Helm, Oar, Power};
pub use car::{Astride, Bike, Car, CarCrash, CarHit, CarState, Drive, Fit, Seat, Thrown};
mod ragdoll;
pub(crate) mod convoy;
pub(crate) mod pursuit;
pub(crate) mod throng;
mod tumble;
pub use tumble::{Sent, Tumble};
mod vault;
mod walls;
pub use vault::{Over, Vault};
mod wield;
pub use mover::{Mover, Stride};
pub use road::Road;
pub use swim::Swim;
pub use ladder::Rungs;

/// Metres between two people within which they are kept apart by `beside`.
const BESIDE: f32 = 0.25;
/// How fast one who finds themselves inside something is eased out of it, m/s.
const EASE: f32 = 1.2;
pub const DT: f32 = 1.0 / 60.0;
/// Side of a square piece of ground that is drawn or left out as one, in cells.
const TILE: usize = 16;
/// The character controller keeps the capsule this far off the floor: 1% of its height.
const HOVER: f32 = 0.018;
/// Where a walker's middle is put above the floor its feet are moved to.
const MIDDLE: f32 = 0.92;
/// Ground this steep, in degrees, is taken on hands and feet, until it is as gentle as `STANDS`
/// again; on what is steeper than `SHEER` there is nothing to hold.
const HANDS: f32 = 40.0;
const STANDS: f32 = 36.0;
const SHEER: f32 = 79.0;
/// How far off the face the middle of the lower end of a climber's capsule is kept.
const CLEAR: f32 = 0.3 + HOVER + 0.01;
/// Overlap a player would see, in metres.
const CLIP_DEPTH: f32 = 0.03;
/// Steps that the wake of something that moved is remembered for.
const WAKE: u64 = 72;
/// The most capsules of one posed thing that plants give way to.
const POSED_LIMBS: usize = 14;
/// A hard landing may overlap for a frame or two; only what lasts is reported.
const CLIP_FRAMES: u32 = 3;
/// The most a walker's feet push each limb of one who is limp by, newtons.
const NUDGE: f32 = 200.0;
/// A loose thing whose contact pushes this much harder than a frame ago, over its mass, was struck.
/// Things put down a few centimetres up, as a stack is, settle at about 1.1.
const HIT_SPEED: f32 = 1.3;
/// Radians a second with the right stick pushed all the way, sideways and up or down.
const TURN: f32 = 2.8;
const TILT: f32 = 1.8;
/// The collision groups of what never moves and of what turns on a hinge: a hinged thing passes
/// through both, so that it does not fight its own frame.
pub(crate) const FIXED: Group = Group::GROUP_1;
const HINGED: Group = Group::GROUP_2;
/// And of what is solid to people and loose things but not to the camera.
pub(crate) const UNSEEN: Group = Group::GROUP_3;
/// Props and loose things: a thicket lets them in.
pub(crate) const LOOSE: Group = Group::GROUP_4;
/// The camera is a ball of this size, so that it does not see past the corner of a wall.
const CAMERA_RADIUS: f32 = 0.22;
/// How fast a hinged thing loses its swing.
const SWING_DAMPING: f32 = 1.8;
/// Radians a second under which a hinged thing stays at the end it reaches.
const LATCH: f32 = 1.0;

#[repr(C)]
#[derive(Clone, Copy, Default, bytemuck::Pod, bytemuck::Zeroable)]
pub struct Vertex {
    pub pos: [f32; 3],
    pub normal: [f32; 3],
    /// Multiplies the material's picture.
    pub color: [f32; 3],
    pub uv: [f32; 2],
}

pub struct Mesh {
    pub vertices: Vec<Vertex>,
    pub indices: Vec<u32>,
    /// A picture from `World::add_material`; none is plain colour.
    pub material: Option<usize>,
    pub(crate) revision: u32,
    /// Counts the times it was made anew, by `set_mesh`.
    pub(crate) made: u32,
    /// Pieces of a large mesh that can be left out on their own; none means all or nothing.
    pub(crate) chunks: Vec<Chunk>,
    /// The bones that pull each vertex of a skinned mesh; none means it does not bend.
    pub(crate) pulled: shared::Shared<Pulled>,
    /// A skinned mesh's body, a capsule to a bone, for the script watcher.
    pub(crate) parts: shared::Shared<crate::body::Part>,
    /// And its skeleton: the bone above each, and where its joint is at rest, in the mesh's own space.
    pub(crate) skeleton: Vec<(Option<usize>, Vec3)>,
    /// How its hair swings, and its hem and sleeves, as `loose` found them.
    pub(crate) hair: Option<crate::loose::Swing>,
    /// And the tail it is tied in, and the hairs over all of it, that `tail` and `strands` made.
    pub(crate) tail: Option<Rc<crate::tail::Tail>>,
    pub(crate) strands: Option<crate::strands::Strands>,
    pub(crate) cloth: [Option<crate::loose::Swing>; crate::loose::CLOTHS],
    /// Meshes with fewer and fewer triangles, each drawn in its place where it is smaller on screen
    /// than so many pixels, from `World::thin_far_off`.
    pub(crate) lighter: Vec<(usize, f32)>,
    /// How it bends when it is waved, from `waving` and `pulsing`.
    pub(crate) wave: Option<Wave>,
    /// Its vertices and indices packed small, while no thing is drawn with it (stowed.rs).
    pub(crate) stowed: Option<Box<stowed::Stowed>>,
}

/// How a mesh bends when it is waved.
#[derive(Clone, Copy)]
pub(crate) struct Wave {
    /// From the end that stays to the end that swings most.
    pub(crate) along: Vec3,
    /// The way it swings; none for one that swells about that line.
    pub(crate) across: Option<Vec3>,
    /// Where the mesh begins along that line, and how long it is: lighter copies of it keep these.
    pub(crate) low: f32,
    pub(crate) long: f32,
}

/// The four bones that pull a vertex, as the card takes them.
#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct Pulled {
    pub(crate) bones: [u16; 4],
    pub(crate) weights: [f32; 4],
    /// How much of the swing of its thing's hair it takes: 0 for what is not hair, and for a tail
    /// 2 and how many links down it is. Below nothing it is of
    /// a piece of clothing that swings: its number, and past the point how much it does.
    pub(crate) hair: f32,
}

/// A run of a mesh's indices, and the ball round what it draws.
pub(crate) struct Chunk {
    pub(crate) indices: std::ops::Range<u32>,
    /// Steep ground in it is broken into pieces, which are drawn from near by (`Terrain::near_mesh`).
    pub(crate) broken: bool,
    pub(crate) center: Vec3,
    pub(crate) radius: f32,
}

impl Mesh {
    pub fn new(vertices: Vec<Vertex>, indices: Vec<u32>, material: Option<usize>) -> Mesh {
        Mesh { vertices, indices, material, revision: 0, made: 0, chunks: Vec::new(), pulled: Default::default(), parts: Default::default(), skeleton: Vec::new(), hair: None, tail: None, strands: None, cloth: Default::default(), lighter: Vec::new(), wave: None, stowed: None }
    }

    /// A flat square from -1 to 1 each way, for a [`Look::Smoke`] batch.
    pub fn sheet(color: [f32; 3]) -> Mesh {
        let corner = |x: f32, y: f32| Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color, uv: [0.0; 2] };
        Mesh::new(vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], vec![0, 1, 2, 0, 2, 3], None)
    }

    /// A flat picture, `half` its width and height each way from its middle, facing +Z: the whole of its
    /// material's picture, the right way up to one who looks along -Z. For `Look::Unlit`, `Look::Sheer`
    /// and `Look::Shine`: a painted backdrop, a bubble, a ray of light, a soft shadow on the ground.
    pub fn card(half: Vec2, color: [f32; 3], material: Option<usize>) -> Mesh {
        let corner = |x: f32, y: f32| Vertex {
            pos: [x * half.x, y * half.y, 0.0],
            normal: [0.0, 0.0, 1.0],
            color,
            uv: [x * 0.5 + 0.5, 0.5 - y * 0.5],
        };
        Mesh::new(vec![corner(-1.0, -1.0), corner(1.0, -1.0), corner(1.0, 1.0), corner(-1.0, 1.0)], vec![0, 1, 2, 0, 2, 3], material)
    }

    /// A flat wall facing +Z, from `-half` to `half` across, that shades from one colour to the next
    /// up its `bands` of (height, colour), lowest first: a sky, deep water. No picture is needed.
    pub fn bands(half: f32, bands: &[(f32, [f32; 3])]) -> Mesh {
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for (i, &(y, color)) in bands.iter().enumerate() {
            let v = 1.0 - i as f32 / (bands.len().max(2) - 1) as f32;
            for (x, u) in [(-half, 0.0), (half, 1.0)] {
                mesh.vertices.push(Vertex { pos: [x, y, 0.0], normal: [0.0, 0.0, 1.0], color, uv: [u, v] });
            }
            if i > 0 {
                let a = 2 * i as u32 - 2;
                mesh.indices.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
            }
        }
        mesh
    }

    /// Say how this mesh bends when it is waved by `World::set_wave`, a fish as it swims or a plant in
    /// a current: `along` goes from the end that stays still (the nose, the root) to the end that
    /// swings most (the tail, the tip), and `across` is the way it swings, both in the mesh's own space.
    /// The card bends it as it is drawn, each thing of this mesh in its own time. Say it of the mesh as
    /// it will stay: its length is measured now.
    pub fn waving(self, along: Vec3, across: Vec3) -> Mesh {
        self.waved(along.normalize_or(Vec3::Z), Some(across.normalize_or(Vec3::X)))
    }

    fn waved(mut self, along: Vec3, across: Option<Vec3>) -> Mesh {
        let at = self.vertices.iter().map(|v| Vec3::from_array(v.pos).dot(along));
        let (low, high) = at.fold((f32::MAX, f32::MIN), |(l, h), a| (l.min(a), h.max(a)));
        self.wave = Some(Wave { along, across, low, long: (high - low).max(1e-6) });
        self
    }

    /// The same for one that swells and narrows about the line `along`, least at the end that goes
    /// from and most at the end it goes to: a jellyfish's bell, something that breathes.
    pub fn pulsing(self, along: Vec3) -> Mesh {
        self.waved(along.normalize_or(Vec3::Y), None)
    }

    /// A box; its picture repeats every two metres.
    pub fn cuboid(half: Vec3, color: [f32; 3]) -> Mesh {
        let (x, y, z) = (Vec3::X, Vec3::Y, Vec3::Z);
        // (normal, u, v) with u × v = normal, so faces wind counter-clockwise from outside
        let faces = [(x, -z, y), (-x, z, y), (y, x, -z), (-y, x, z), (z, x, y), (-z, -x, y)];
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for (n, u, v) in faces {
            let at = mesh.vertices.len() as u32;
            for p in [n - u - v, n + u - v, n + u + v, n - u + v] {
                let pos = p * half;
                let uv = [pos.dot(u) * 0.5, -pos.dot(v) * 0.5];
                mesh.vertices.push(Vertex { pos: pos.to_array(), normal: n.to_array(), color, uv });
            }
            mesh.indices.extend([0, 1, 2, 0, 2, 3].map(|i| at + i));
        }
        mesh
    }

    /// A round thing turned about +Y, as on a potter's wheel: `outline` goes from the bottom up, as
    /// (radius, height). One that goes up the outside, over the rim and down the inside is hollow: a
    /// pot, a cup, a plate.
    pub fn lathe(outline: &[(f32, f32)], color: [f32; 3]) -> Mesh {
        const SIDES: u32 = 20;
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for band in outline.windows(2) {
            let ((r0, y0), (r1, y1)) = (band[0], band[1]);
            // each band has corners of its own, so that an edge of the outline stays sharp
            let from = mesh.vertices.len() as u32;
            for s in 0..=SIDES {
                let (sin, cos) = (std::f32::consts::TAU * s as f32 / SIDES as f32).sin_cos();
                let n = Vec3::new(cos * (y1 - y0), r0 - r1, sin * (y1 - y0)).normalize_or(Vec3::Y);
                for (r, y) in [(r0, y0), (r1, y1)] {
                    let uv = [s as f32 / SIDES as f32, -y];
                    mesh.vertices.push(Vertex { pos: [cos * r, y, sin * r], normal: n.to_array(), color, uv });
                }
            }
            for s in 0..SIDES {
                let a = from + s * 2;
                mesh.indices.extend([a, a + 1, a + 3, a, a + 3, a + 2]);
            }
        }
        mesh
    }

    /// This mesh with another on it, as that lies at `at`: a handle on a pot, a head on a haft. All is
    /// drawn with this one's picture.
    pub fn with(mut self, other: Mesh, at: Pose) -> Mesh {
        let from = self.vertices.len() as u32;
        self.vertices.extend(other.vertices.iter().map(|v| Vertex {
            pos: (at * Vec3::from_array(v.pos)).to_array(),
            normal: (at.rotation * Vec3::from_array(v.normal)).to_array(),
            ..*v
        }));
        self.indices.extend(other.indices.iter().map(|i| from + i));
        self
    }

    /// An upright capsule; with `half` zero it is a ball.
    pub fn capsule(half: f32, radius: f32, color: [f32; 3]) -> Mesh {
        const SEGMENTS: u32 = 20;
        const STEPS: u32 = 8;
        let mut mesh = Mesh::new(Vec::new(), Vec::new(), None);
        for (from, offset) in [(-std::f32::consts::FRAC_PI_2, -half), (0.0, half)] {
            for step in 0..=STEPS {
                let lat = from + std::f32::consts::FRAC_PI_2 * step as f32 / STEPS as f32;
                for s in 0..SEGMENTS {
                    let lon = std::f32::consts::TAU * s as f32 / SEGMENTS as f32;
                    let n = Vec3::new(lat.cos() * lon.cos(), lat.sin(), lat.cos() * lon.sin());
                    let pos = n * radius + Vec3::Y * offset;
                    mesh.vertices.push(Vertex { pos: pos.to_array(), normal: n.to_array(), color, uv: [0.0; 2] });
                }
            }
        }
        let rings = mesh.vertices.len() as u32 / SEGMENTS;
        for ring in 0..rings - 1 {
            for s in 0..SEGMENTS {
                let a = ring * SEGMENTS + s;
                let b = ring * SEGMENTS + (s + 1) % SEGMENTS;
                mesh.indices.extend([a, a + SEGMENTS, b + SEGMENTS, a, b + SEGMENTS, b]);
            }
        }
        mesh
    }
}

/// A thing that turns about the upright line through its origin.
struct Hinge {
    body: RigidBodyHandle,
    /// How it is turned when shut, and how far either way from there it turns, in radians.
    shut: Quat,
    range: [f32; 2],
}

/// The radians `now` is turned from `shut` about the upright.
fn turned(shut: Quat, now: Quat) -> f32 {
    let q = shut.inverse() * now;
    (2.0 * q.y.atan2(q.w) + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI
}

/// A lamp in a room. It lights only what is inside the room's box, so that it does not shine
/// through walls.
#[derive(Clone, Copy)]
pub struct Lamp {
    pub at: Vec3,
    /// The light it throws at a metre: red, green and blue, as much as wanted.
    pub color: [f32; 3],
    /// Metres it reaches.
    pub reach: f32,
    /// The low and the high corner of the room.
    pub room: [Vec3; 2],
    /// The share of the sky's light that gets into the room, 0 to 1, where what comes in is not worked
    /// out: on low graphics, and with `Quality::bounce` off.
    pub sky: f32,
}

/// A game's own light, in place of the sky's: `world.light`. Colours are linear red, green and blue
/// ([`linear`](crate::linear) makes them of the colours of a screen), times as much as wanted.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Light {
    /// The way to the sun, of any length.
    pub sun: Vec3,
    pub sun_color: [f32; 3],
    /// How far round to the side away from it the sun's light reaches, 0 to 1: 0 is the hard light of
    /// noon, and 0.5 the soft shading of a picture book.
    pub soft: f32,
    /// The way to a second light, which casts no shadow, and its colour: black is none.
    pub fill: Vec3,
    pub fill_color: [f32; 3],
    /// Light that falls on everything alike.
    pub ambient: [f32; 3],
    /// Light on the edges of things, where their surface turns away from the eye, most on the side the
    /// sun is on: black is none.
    pub rim: [f32; 3],
    /// What things fade into with distance from the eye, and how fast: `d` units past `fog_start`
    /// `1 - exp(-d * fog_density)` of a thing's colour is the fog's, and nearer than that none of it,
    /// so that what is in front keeps its colours. 0 is no fog. To a camera with no perspective
    /// (`camera.ortho`) the distance is how deep in the picture a thing is, the same from edge to edge.
    pub fog: [f32; 3],
    pub fog_density: f32,
    pub fog_start: f32,
    /// Where nothing is drawn.
    pub background: [f32; 3],
    /// 0 shows colours as they are worked out, and all past 1 as 1. Above 0, bright colours are
    /// rolled off as film does (Hable's curve), and this much light is white.
    pub white: f32,
    /// The sun's light dancing as it does under rippled water: how much, 0 for none and 1 for as much
    /// again where it is brightest; how many units one of its patches is across; how fast it moves, 1
    /// being a calm sea's; and the height it is under, as the water's level.
    pub caustics: f32,
    pub caustics_size: f32,
    pub caustics_speed: f32,
    pub caustics_below: f32,
}

impl Default for Light {
    /// A plain white day with no fog.
    fn default() -> Light {
        Light {
            sun: Vec3::new(0.4, 1.0, 0.3),
            sun_color: [1.0; 3],
            soft: 0.0,
            fill: Vec3::Y,
            fill_color: [0.0; 3],
            ambient: [0.4; 3],
            rim: [0.0; 3],
            fog: [0.5; 3],
            fog_density: 0.0,
            fog_start: 0.0,
            background: [0.5, 0.7, 0.9],
            white: 0.0,
            caustics: 0.0,
            caustics_size: 1.0,
            caustics_speed: 1.0,
            caustics_below: f32::MAX,
        }
    }
}

/// How much drawing is done for the look of it, `world.graphics`.
#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Graphics {
    /// For a weak card: rooms take the open sky's light, and only what stands near the player casts
    /// a shadow, so a low sun loses some of them as one moves.
    Low,
    #[default]
    High,
}

/// How the shader treats a surface.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Look {
    /// The mesh's picture times its colour; see-through parts of the picture are cut out.
    Plain,
    Ground,
    Water,
    /// Lit like the ground under it and bent by the wind (`Weather::wind`); `uv.y` is 0 at the root and 1 at the tip.
    Grass,
    /// Leaf cards whose normals round off the whole crown: lit the same from either side.
    Foliage,
    /// A pane: the mesh's colour, seen through, with the sky in it at a low angle. It casts no
    /// shadow, and `look` sees past it.
    Glass,
    /// Growing under water: lit like the ground under it and swayed slowly, all of it by `uv.y`, which
    /// is 0 at the root and 1 at a tip that goes as far as it can.
    Weed = 7,
    /// Swimming along its own +Z: its picture and colour, wagging from side to side by `uv.y`, 0 at the
    /// nose and 1 at the tail.
    Fish = 8,
    /// Smoke, dust or steam, for a batch of [`Mesh::sheet`]: each instance is a [`Batch::puff`], a soft
    /// ragged see-through sheet turned to the eye, in the mesh's colour. It casts no shadow.
    Smoke = 9,
    /// Falling water, a sheet of it seen through between its strands: `uv` is metres across it and down
    /// from its top, and the red of its colour how thick it falls there, 0 to 1. It casts no shadow, and
    /// `look` sees past it.
    Falls = 10,
    /// Its picture times its colour and tint, as bright in the dark as by day: no light falls on it and
    /// it casts no shadow. See-through parts of the picture are cut out. A backdrop, a painted sky.
    Unlit = 11,
    /// The same, seen through: as solid as its picture's alpha times its tint's. Drawn after all that is
    /// solid, the farthest first, and hides nothing behind it from what is drawn later.
    Sheer = 12,
    /// The same, but added to what is behind it and hiding none of it: a ray of light, a beam, a glow.
    Shine = 13,
    /// Drawn as nothing, but the water behind it is not either: laid over a boat's open top, it keeps the
    /// river out of what is lower than the river. For a batch. It casts no shadow, and `look` sees past it.
    Lid = 14,
    /// The ground's own colours and relief, ragged towards where `uv.x` is 1: what [`World::add_verge`] makes.
    Verge = 15,
}

impl Look {
    /// Seen through, and drawn after all that is not.
    pub(crate) fn clear(self) -> bool {
        matches!(self, Look::Glass | Look::Falls | Look::Lid)
    }

    /// Mixed over what is behind it by how solid it is.
    pub(crate) fn sheer(self) -> bool {
        matches!(self, Look::Sheer | Look::Shine)
    }
}

/// Many copies of one thing: drawn together, left out when out of sight. They stay where they are, but one
/// can be taken out, moved or put back with `World::set_instance`, and all of a batch without shadows be
/// moved at once with `World::move_batch`.
pub struct Batch {
    pub name: String,
    /// Meshes from nearest to farthest, each used up to its distance from the camera in metres.
    pub levels: Vec<(usize, f32)>,
    pub instances: Vec<Mat4>,
    pub look: Look,
    pub shadows: bool,
}

impl Batch {
    /// An instance of a [`Look::Smoke`] batch: where, how big round in metres, how thick (0 to 1), and a
    /// number of its own from 0 to 1, which keeps two puffs from looking alike.
    pub fn puff(at: Vec3, radius: f32, thick: f32, own: f32) -> Mat4 {
        Mat4::from_translation(at) * Mat4::from_scale(Vec3::new(radius, radius * thick, radius * (1.0 + own)))
    }
}

/// Grass that exists only round the player.
pub struct Grass {
    pub mesh: usize,
    /// Side of a square patch in metres, and how many patches out from the player are kept.
    pub cell: f32,
    pub radius: i32,
    /// Where the tufts of one patch stand, in no order of where in it they do: from some way off only the first
    /// of them are drawn. Must give the same answer every time.
    pub place: Box<dyn Fn(&World, i32, i32) -> Vec<Mat4>>,
    pub(crate) patches: BTreeMap<(i32, i32), Vec<Mat4>>,
}

impl Grass {
    pub fn new(mesh: usize, cell: f32, radius: i32, place: impl Fn(&World, i32, i32) -> Vec<Mat4> + 'static) -> Grass {
        Grass { mesh, cell, radius, place: Box::new(place), patches: BTreeMap::new() }
    }

    /// How far off the last tufts stand: they are fewer from a third of that on. A little less than is grown, as the eye
    /// is some way from the player.
    pub(crate) fn reach(&self) -> f32 {
        self.cell * self.radius as f32 - 3.0
    }
}

/// A square height field centred on the origin.
pub struct Terrain {
    pub cells: usize,
    pub cell: f32,
    heights: Vec<f32>,
    /// How much of a crag the ground is at each grid point, 0 to 255 (crag.rs).
    steep: Vec<u8>,
    /// What roads laid over it have left: where they are, and their bridges.
    roads: road::Roads,
    /// A colour for each grid point, from `painted`; none draws the engine's own ground.
    paint: Vec<[f32; 3]>,
    /// How much of each square metre is sand that was laid (shore.rs); none lets it lie by the water.
    pub(crate) sand: Vec<u8>,
    /// How far each square metre is worn bare (cover.rs).
    pub(crate) worn: Vec<u8>,
}

impl Terrain {
    pub fn from_fn(cells: usize, cell: f32, height: impl Fn(f32, f32) -> f32) -> Terrain {
        let half = cells as f32 * cell * 0.5;
        let mut heights = Vec::with_capacity((cells + 1) * (cells + 1));
        for j in 0..=cells {
            for i in 0..=cells {
                heights.push(height(i as f32 * cell - half, j as f32 * cell - half));
            }
        }
        let mut terrain = Terrain { cells, cell, heights, steep: Vec::new(), roads: Default::default(), paint: Vec::new(), sand: Vec::new(), worn: Vec::new() };
        terrain.weigh();
        terrain
    }

    /// Ground of the game's own colours in place of moss, rock and sand: `colour` (linear) is asked
    /// at each grid point and blended between them. Such ground is smooth, steep or not.
    pub fn painted(mut self, colour: impl Fn(f32, f32) -> [f32; 3]) -> Terrain {
        let (side, half) = (self.cells + 1, self.half());
        let at = |i: usize| i as f32 * self.cell - half;
        self.paint = (0..side * side).map(|k| colour(at(k % side), at(k / side))).collect();
        self.weigh();
        self
    }

    pub(crate) fn is_painted(&self) -> bool {
        !self.paint.is_empty()
    }

    fn half(&self) -> f32 {
        self.cells as f32 * self.cell * 0.5
    }

    /// Whether a point is over the ground, not past its edge, where `height_at` only repeats it.
    fn covers(&self, x: f32, z: f32) -> bool {
        x.abs() <= self.half() && z.abs() <= self.half()
    }

    fn grid(&self, i: isize, j: isize) -> f32 {
        let n = self.cells as isize;
        self.heights[(j.clamp(0, n) * (n + 1) + i.clamp(0, n)) as usize]
    }

    fn normal(&self, i: isize, j: isize) -> Vec3 {
        Vec3::new(
            self.grid(i - 1, j) - self.grid(i + 1, j),
            2.0 * self.cell,
            self.grid(i, j - 1) - self.grid(i, j + 1),
        )
        .normalize()
    }

}

pub(crate) struct Thing {
    pub name: String,
    pub mesh: usize,
    pub look: Look,
    pub body: RigidBodyHandle,
    /// Where the mesh sits in the body.
    pub local: Mat4,
    /// A fixed thing that has been moved: it may again, so it casts no far shadow.
    pub moved: bool,
    /// Not drawn, by `set_hidden`.
    pub hidden: bool,
    /// Where a skinned mesh's bones have gone, from `set_bones`; none is as the mesh stands.
    pub bones: Vec<Mat4>,
    /// What a character's clothes have been through.
    pub worn: crate::Worn,
    /// Where its hair and its clothes have swung to.
    pub sway: crate::loose::Sway,
    /// Multiplies its colours, and how solid it is: `set_tint`.
    pub tint: [f32; 4],
    /// How far through its wave it is, how far it swings, how many radians of wave it has along it
    /// (`set_wave`), and how much it glows (`set_glow`).
    pub wave: [f32; 4],
}

/// A person who walks: the player, or one the game steers.
struct Wake {
    body: RigidBodyHandle,
    a: Vec3,
    b: Vec3,
    r: f32,
    frame: u64,
}

/// How fast one turns on their feet at the most, in radians a second, and how fast they gather that and lose it.
const TURNS: f32 = 8.0;
const GATHERS: f32 = 60.0;

/// Turn towards where one is to face, the short way round, from as fast as they turn already: a body has weight, and
/// is not somewhere else from one step to the next.
fn turn(facing: &mut f32, turns: &mut f32, to: f32) {
    let left = (to - *facing + std::f32::consts::PI).rem_euclid(std::f32::consts::TAU) - std::f32::consts::PI;
    // no faster than they can still stop from
    let most = (12.0 * left.abs()).min((1.6 * GATHERS * left.abs()).sqrt()).min(TURNS);
    *turns += (most.copysign(left) - *turns).clamp(-GATHERS * DT, GATHERS * DT);
    *facing += *turns * DT;
}

struct Walker {
    name: String,
    body: RigidBodyHandle,
    collider: ColliderHandle,
    controller: KinematicCharacterController,
    fall: f32,
    grounded: bool,
    facing: f32,
    /// Radians a second that they turn at.
    turns: f32,
    speed: f32,
    velocity: Vec3,
    /// Metres a second walking and running, and upwards as a jump leaves the ground.
    speeds: [f32; 3],
    steer: Steer,
    /// In a pose set by `hold_walker`, solid along its limbs in place of its capsule.
    held: bool,
    /// Walks cheaply (`set_light`).
    light: bool,
    limbs: Vec<ColliderHandle>,
    /// What the game said leaves give way to, measured from the middle of the body.
    soft: Vec<(Vec3, Vec3, f32)>,
    /// How far the two ends of each of those went when it was last told.
    swung: Vec<(Vec3, Vec3)>,
    /// For one on hands and feet: the way the face under them faces.
    climbing: Option<Vec3>,
    /// Where their hands and feet are on it, while they are.
    climb: Option<Climb>,
    /// Seconds before one who has let go can take hold again, and the way they pushed off.
    loose: (f32, Vec3),
    /// For this step, how fast they come down at the most and what they are carried along by, off the ground.
    borne: Option<(f32, Vec3)>,
    /// A stagger under way: seconds into it, how many it takes, and the metres it carries them.
    stagger: (f32, f32, Vec3),
    /// Struck or shoved, and not gone anywhere of their own accord since: src/world/walls.rs.
    reels: bool,
    /// Off their feet: `body` is a loose one meanwhile.
    tumble: Option<Tumble>,
    /// How far under `body` the lowest of them is, while the engine has their limbs.
    low: Option<f32>,
    /// For one out of their depth, how they are swimming.
    water: swim::Afloat,
    /// On their way over something they jumped at.
    vault: Option<Vault>,
    /// Getting by somebody.
    pass: pass::Pass,
}

/// A walker as the script watchers and the leaves see them.
pub(crate) struct Person<'a> {
    pub name: &'a str,
    pub feet: Vec3,
    pub to: Option<Vec3>,
    pub held: bool,
    pub climbing: bool,
    pub swimming: bool,
    /// The limbs of one held in a pose, on hands and feet or swimming, as the game gave them.
    pub limbs: Vec<(Vec3, Vec3, f32)>,
}

/// What a walker is told to do, until told otherwise. For the player it adds to the controls.
#[derive(Clone, Copy, Default)]
pub struct Steer {
    /// Where to go over the ground (`y` is not used); a length of 1 or more is full pace.
    pub go: Vec3,
    pub run: bool,
    /// The yaw to turn to; none turns the way it goes.
    pub face: Option<f32>,
    /// Leave the ground at the next step, if on it. Asked once.
    pub jump: bool,
    /// Go down, for one who swims. With `jump` one who is under goes up.
    pub dive: bool,
    /// Where it means to end up. Nothing moves it there, but one who has it goes round whoever is in
    /// the way and gives way in doorways, as [`World::passing`] tells; and a script warns of one who gets
    /// no nearer.
    pub to: Option<Vec3>,
    /// Makes no room for anybody, as one who fights, guards or is in somebody's arms.
    pub stays: bool,
}

/// The camera: behind the player, unless `fixed` takes it over.
#[derive(Clone, Copy)]
pub struct Camera {
    /// Which way it looks, as for `add_player`, and how far up (-1.2 to 0.6). The mouse and the
    /// right stick change both, and `yaw` is what `forward` means.
    pub yaw: f32,
    pub pitch: f32,
    /// Metres it keeps behind the player, and how far above the middle of the body it looks.
    pub distance: f32,
    pub height: f32,
    /// Where it is and what it looks at, in place of following the player.
    pub fixed: Option<(Vec3, Vec3)>,
    /// Metres it stands to the right of the player, as over a shoulder to aim.
    pub aside: f32,
    /// How many times nearer things look, as through a sight: 1 is the eye's own.
    pub zoom: f32,
    /// Seen without perspective, as from the side in a picture book: how many of the world's units
    /// the view is high. Things are as big however far off they are, and all from the eye to twenty
    /// such heights away is drawn. None, as at the start, is the eye's own perspective.
    pub ortho: Option<f32>,
    /// How far it leans to its right, radians about the way it looks: from the cockpit of what banks, the
    /// horizon is seen aslant. A camera that a script has placed stands level.
    pub roll: f32,
}

impl Default for Camera {
    fn default() -> Camera {
        Camera { yaw: 0.0, pitch: -0.22, distance: 4.2, height: 0.6, fixed: None, aside: 0.0, zoom: 1.0, ortho: None, roll: 0.0 }
    }
}

/// A camera a script has placed, which wins over the game's.
#[derive(Clone)]
pub(crate) enum Eye {
    /// Where it is and what it looks at.
    Fixed(Vec3, Vec3),
    /// Looking at a walker or a thing, from a yaw, a pitch and so many metres off.
    At(String, f32, f32, f32),
}

/// A loose thing struck hard this frame, or a thrown one striking something.
#[derive(Clone)]
pub struct Hit {
    pub name: String,
    /// What it met: a walker, another thing or the ground.
    pub into: String,
    pub at: Vec3,
    /// How hard, in metres a second: the jump in the contact's push over the thing's mass, or how
    /// fast a thrown thing was going.
    pub speed: f32,
    /// Its velocity: as it struck for a thrown thing, else as it is now.
    pub way: Vec3,
    /// In kilograms.
    pub mass: f32,
    /// Who threw it, if it is on its way from a throw.
    pub by: Option<String>,
}

/// What an animation needs to know about the player this frame.
#[derive(Clone, Copy)]
pub struct Motion {
    /// The way the person faces, as a yaw: zero is +Z.
    pub facing: f32,
    /// Metres a second over the ground.
    pub speed: f32,
    /// The same with its direction, which is not always the way they face: pushed, or keeping
    /// their eyes on something as they back away.
    pub velocity: Vec3,
    pub grounded: bool,
    /// Where the soles are.
    pub feet: Vec3,
}

impl Motion {
    /// How a walk cycle that only goes forwards is made to go the way the body does: how far to
    /// turn the legs from the facing (radians about +Y, a quarter turn at most), and whether to
    /// run the cycle backwards.
    pub fn legs(&self) -> (f32, bool) {
        use std::f32::consts::{PI, TAU};
        if self.velocity.x.hypot(self.velocity.z) < 0.05 {
            return (0.0, false);
        }
        let off = (self.velocity.x.atan2(self.velocity.z) - self.facing + PI).rem_euclid(TAU) - PI;
        // a little past sideways still goes forwards, so that a strafe does not flicker
        let back = off.abs() > 100f32.to_radians();
        let turn = if back { off - PI.copysign(off) } else { off };
        (turn.clamp(-PI / 2.0, PI / 2.0), back)
    }
}

#[derive(Clone, Copy, Default)]
pub struct Input {
    pub forward: f32,
    pub right: f32,
    pub run: bool,
    pub jump: bool,
    /// Go down under the water.
    pub dive: bool,
    /// Radians this frame, positive to the right.
    pub turn: f32,
    /// Radians this frame, positive up.
    pub look: f32,
}

/// The engine's own controls of the player: for each, the keys and buttons that ask it, by the
/// names `held` reads. Change a list to remap it, or empty it. The mouse and a pad's sticks look
/// and walk besides.
#[derive(Clone)]
pub struct Controls {
    /// False stops every control of the player and the camera, sticks and mouse too, for a menu.
    /// The game can still read all of them.
    pub on: bool,
    /// How fast the mouse and the right stick turn the camera: 1 as it comes, 2 twice that.
    pub look_speed: f32,
    /// True makes the right stick pushed up look down.
    pub invert_stick_y: bool,
    pub forward: Vec<String>,
    pub back: Vec<String>,
    pub left: Vec<String>,
    pub right: Vec<String>,
    pub run: Vec<String>,
    pub jump: Vec<String>,
    /// Goes under water, for one who swims.
    pub dive: Vec<String>,
    /// Gets into a car, and out of it.
    pub enter: Vec<String>,
    /// At the wheel: the throttle and the brake, besides forward and back, the horn and the lights.
    pub gas: Vec<String>,
    pub brake: Vec<String>,
    pub horn: Vec<String>,
    pub lights: Vec<String>,
}

impl Default for Controls {
    fn default() -> Controls {
        let names = |names: &[&str]| names.iter().map(|n| n.to_string()).collect();
        Controls {
            on: true,
            look_speed: 1.0,
            invert_stick_y: false,
            forward: names(&["KeyW"]),
            back: names(&["KeyS"]),
            left: names(&["KeyA"]),
            right: names(&["KeyD"]),
            run: names(&["ShiftLeft", "PadRightTrigger2", "PadLeftThumb"]),
            jump: names(&["Space", "PadSouth"]),
            dive: names(&["KeyC", "ControlLeft", "PadEast"]),
            enter: names(&["KeyE", "PadNorth"]),
            gas: names(&["PadRightTrigger2"]),
            brake: names(&["PadLeftTrigger2"]),
            horn: names(&["KeyH", "PadLeftThumb"]),
            lights: names(&["KeyL", "PadDPadRight"]),
        }
    }
}

type Animator = Box<dyn FnMut(&mut World)>;

/// FNV-1a over what goes into a fingerprint.
pub(crate) struct Print(u64);

impl Default for Print {
    fn default() -> Print {
        Print(0xcbf29ce484222325)
    }
}

impl Print {
    pub(crate) fn add(&mut self, v: u64) {
        self.0 = (self.0 ^ v).wrapping_mul(0x100000001b3);
    }

    pub(crate) fn floats(&mut self, floats: &[f32]) {
        floats.iter().for_each(|f| self.add(f.to_bits() as u64));
    }

    pub(crate) fn text(&mut self, text: &str) {
        self.add(text.len() as u64);
        text.bytes().for_each(|b| self.add(b as u64));
    }

    pub(crate) fn value(&self) -> u64 {
        self.0
    }
}

pub(crate) fn loose_groups() -> InteractionGroups {
    InteractionGroups::new(LOOSE, Group::ALL, InteractionTestMode::And)
}

fn fixed_groups() -> InteractionGroups {
    InteractionGroups::new(FIXED, Group::ALL, InteractionTestMode::And)
}

/// Metres that the two of a pair are into each other.
fn depth_of(pair: &ContactPair) -> f32 {
    pair.manifolds().iter().flat_map(|m| m.points.iter()).map(|p| -p.dist).fold(0.0, f32::max)
}

/// Have it hold no more room than it fills. (Made smaller where it is, as `shrink_to_fit` does it, a list keeps much
/// of its room from the rest of the program: Windows does not take back the end of a block.)
pub(crate) fn fit<T: Copy>(list: &mut Vec<T>) {
    if list.capacity() > list.len() {
        *list = list.to_vec();
    }
}

/// A yaw as degrees from -180 to 180.
fn degrees(yaw: f32) -> f32 {
    (yaw.to_degrees() + 180.0).rem_euclid(360.0) - 180.0
}

/// How to get a picture's pixels: asked when it is first drawn, and the pixels are not kept, so a
/// run that draws nothing decodes nothing.
#[derive(Clone)]
pub(crate) struct Picture {
    read: Rc<dyn Fn() -> Option<RgbaImage>>,
    /// What tells it apart by what it is read from, for less than reading it.
    key: Option<Rc<dyn Fn() -> Option<Key>>>,
    /// Pixels a side that it may have on the card.
    pub(crate) most: u32,
}

impl Picture {
    pub(crate) fn new(read: impl Fn() -> Option<RgbaImage> + 'static) -> Picture {
        Picture { read: Rc::new(read), key: None, most: crate::assets::TEXTURE_LIMIT }
    }

    /// One whose pixels follow from what `key` tells apart, as the bytes of its file.
    pub(crate) fn keyed(key: impl Fn() -> Option<Key> + 'static, read: impl Fn() -> Option<RgbaImage> + 'static) -> Picture {
        Picture { key: Some(Rc::new(key)), ..Picture::new(read) }
    }

    pub(crate) fn up_to(self, most: u32) -> Picture {
        Picture { most, ..self }
    }

    pub(crate) fn key(&self) -> Option<Key> {
        self.key.as_ref()?()
    }
}

/// Its pixels are had by calling it.
impl std::ops::Deref for Picture {
    type Target = dyn Fn() -> Option<RgbaImage>;

    fn deref(&self) -> &Self::Target {
        &*self.read
    }
}

pub(crate) struct Material {
    pub(crate) color: Picture,
    pub(crate) normal: Option<Picture>,
    /// None is matte: nothing has said how it shines.
    pub(crate) surface: Option<Surface>,
    /// Roughness in its green and metalness in its blue, as glTF packs them; they scale `surface`'s.
    pub(crate) shine_map: Option<Picture>,
    /// Colours that scale `surface.glow`.
    pub(crate) glow_map: Option<Picture>,
    /// The colours of a face and its hair that are painted on it, as they are seen.
    pub(crate) tints: Option<[Vec3; 2]>,
    /// The eyes of that face, as `Skin::set_eyes` found them on the picture and the shader takes them.
    pub(crate) eyes: Option<[[f32; 4]; 3]>,
    /// What takes a place on the mesh of whoever it is of to where that is on their head (complexion.rs).
    pub(crate) head: Option<[[f32; 4]; 3]>,
}

/// How a material takes light, as glTF's metallic-roughness materials say it. Without one a
/// material is matte.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Surface {
    /// 0 is a mirror, 1 has no highlight to speak of.
    pub rough: f32,
    /// 0 is paint, wood or cloth; 1 is bare metal, whose colour is all in what it reflects.
    pub metal: f32,
    /// Light it gives off of its own, linear red, green and blue. It lights nothing round it: for
    /// that add a `Lamp` there.
    pub glow: [f32; 3],
    /// How much of the ground about it lies on it, 0 to 1, where the world has a `cover`: stains, earth in its joints
    /// and over its edges, and grass in them. For paving: where that is, `World::wear` says, under it as well.
    pub soiled: f32,
}

impl Default for Surface {
    fn default() -> Surface {
        Surface { rough: 1.0, metal: 0.0, glow: [0.0; 3], soiled: 0.0 }
    }
}

pub(crate) fn from_file(file: PathBuf) -> Picture {
    let bytes = file.clone();
    Picture::keyed(move || Some(Key::of(&std::fs::read(&bytes).ok()?)), move || match image::open(&file) {
        Ok(picture) => Some(picture.to_rgba8()),
        Err(e) => {
            eprintln!("using a plain colour: {}: {e}", file.display());
            None
        }
    })
}

#[derive(Default)]
pub struct World {
    pub(crate) skins: crate::skins::Kept,
    pub(crate) physics: PhysicsWorld,
    pub(crate) meshes: stowed::Meshes,
    /// Whether the ground has gone to the card since the last step: spare.rs.
    pub(crate) ground_sent: std::cell::Cell<bool>,
    pub(crate) materials: Vec<Material>,
    pub(crate) things: Vec<Thing>,
    /// Where each was last found by its name (`thing_at`).
    known: std::cell::RefCell<HashMap<String, usize>>,
    /// The world to be made in place of this one, and how many there were before it: again.rs.
    pub(crate) next: Option<crate::again::Make>,
    pub(crate) made: u64,
    pub(crate) batches: Vec<Batch>,
    /// Bangs: where, how far off they are heard, and when.
    noises: Vec<(Vec3, f32, u64)>,
    /// Who is stopped by a blow, and the camera's nudge: impact.rs.
    impact: impact::Impact,
    /// Those that have been moved.
    batches_moved: BTreeSet<String>,
    /// The things drawn lit, from `set_highlight`.
    pub(crate) highlit: BTreeSet<String>,
    /// Showers, taps and the like: spray.rs.
    pub(crate) sprays: Vec<crate::spray::Spraying>,
    /// What blurs into a disc as it spins: spin.rs.
    pub(crate) spins: Vec<crate::spin::Spin>,
    /// What is burning and what was hit: fire.rs.
    pub(crate) fires: crate::fire::Fires,
    pub(crate) cables: cable::Cables,
    pub(crate) terrain: Option<Terrain>,
    /// What stands raised on the ground for the crowd to walk on, by half-metre squares.
    footing: HashMap<(i32, i32), f32>,
    pub(crate) water: Option<crate::water::Water>,
    walkers: Vec<Walker>,
    pub camera: Camera,
    /// The game reads `Escape` itself, so it no longer closes the window.
    pub keeps_escape: bool,
    /// The keys and buttons that move the player.
    pub controls: Controls,
    /// True shows the mouse pointer and lets it leave the window, for a menu; it then does not turn
    /// the camera. False, as at the start, hides it and keeps it in the window.
    pub free_mouse: bool,
    /// Whether the window has lost the focus; see `focused`.
    pub(crate) unfocused: bool,
    /// True stops walkers, physics, clip checks and hits, as behind a menu. Keys and the pointer
    /// are still read, `on_step` still runs and may draw, and the picture still moves.
    pub paused: bool,
    /// The most steps of 1/60 s the world moves for one picture: 15 as at the start. Time over that
    /// is let go, so a machine too slow to keep up runs slow and does not fall ever further behind.
    /// Steps that take long stop sooner, after 25 ms of them: rather a slower world than no pictures.
    pub most_steps: u32,
    /// How many times as fast as the clock a world with a window runs: 1 as at the start. 2 takes
    /// two steps of 1/60 s where it took one, so `most_steps` wants doubling with it. A script's run
    /// is not changed: it steps as its lines say.
    pub speed: f32,
    /// Seconds from one picture to the next, smoothed: 0 in a run with no window.
    pub frame_seconds: f32,
    /// How many of its meshes hold no more room than they fill.
    trimmed: usize,
    /// True fills the screen with the window.
    pub fullscreen: bool,
    /// The resolution asked for, width and height in pixels: a window is made that size, and on a
    /// full screen the scene is drawn that many pixels high and stretched. None leaves both alone.
    pub resolution: Option<[u32; 2]>,
    pub(crate) closing: bool,
    pub(crate) quitting: bool,
    /// The left and right stick, past their dead zone.
    pub(crate) sticks: [Vec2; 2],
    pub(crate) mouse: Option<Vec2>,
    /// The fingers on a touch screen, the first laid down first, and the one that is the mouse.
    fingers: Vec<(u64, Vec2)>,
    pointer: Option<u64>,
    /// The wheel's notches for this step, and those turned since.
    wheel: f32,
    pub(crate) wheel_new: f32,
    /// How far the mouse has been moved since the last step, as it says itself: no pointer, no units.
    pub(crate) drag_new: Vec2,
    /// The pixels of the window.
    pub(crate) window: (u32, u32),
    /// Pixels in from its left, top, right and bottom edges that a screen's cutout takes.
    pub(crate) cutout: [u32; 4],
    /// The seconds since 1970, and the frame at which it was that late.
    pub(crate) clock: (u64, u64),
    /// Writes down what comes in, for the bug key.
    pub(crate) recorder: Option<Recorder>,
    /// The key with which a player saves a bug report, in the folder `reports` where the game was
    /// started: `F8`, which the game then does not get to read. Empty, there is none.
    pub bug_key: String,
    pub(crate) hud: Hud,
    /// What a pad has picked of the buttons and sliders, and what the pointer drags: widgets.rs.
    pub(crate) widgets: crate::widgets::Widgets,
    /// Keys and buttons that are down, that have gone down since the last step, and before it.
    pub(crate) keys_down: BTreeSet<String>,
    pub(crate) keys_new: BTreeSet<String>,
    /// Still held, but let go of by `release_keys`.
    pub(crate) keys_dropped: BTreeSet<String>,
    keys_pressed: BTreeSet<String>,
    /// Those held at the last step, and those of them let go by this one.
    keys_were: BTreeSet<String>,
    keys_released: BTreeSet<String>,
    /// How many times the game has shaken the phone.
    buzzes: u32,
    /// Names of things that have been removed.
    pub(crate) gone: BTreeSet<String>,
    /// Counts the changes to what casts the far shadow.
    pub(crate) still: u64,
    pub grass: Option<Grass>,
    /// What else grows in patches round the player, as the grass does: weeds, reeds, whatever has a mesh of its own.
    pub undergrowth: Vec<Grass>,
    /// What grows over the ground, where its pictures are of the place's own. None leaves it bare in the engine's own patches.
    pub cover: Option<crate::Cover>,
    animators: Vec<Animator>,
    /// Moss, rock, sand and snow colour pictures for the ground, and their normal maps.
    pub textures: Option<[PathBuf; 4]>,
    pub normals: Option<[PathBuf; 4]>,
    /// What bridges are drawn with, laid along their boards, for relief on them (`add_relief_file`). Say it
    /// before `set_terrain`, which builds them.
    pub bridge_material: Option<usize>,
    /// An equirectangular .hdr photograph. The sun in it lights the world.
    pub sky: Option<PathBuf>,
    pub(crate) frame: u64,
    /// Names of everything solid, so a clip can say what went into what.
    names: Vec<String>,
    /// Whose feet `put_feet_down` put on the ground, and how.
    stood: HashMap<String, stand::Stood>,
    shuffles: HashMap<String, stand::Shuffle>,
    kept_out: HashMap<String, clear::Kept>,
    apart: HashMap<(String, String), apart::Kept>,
    pub(crate) ground: Option<usize>,
    overlapping: BTreeMap<(usize, usize), u32>,
    /// Each pair of names that went into each other, with the deepest overlap seen.
    pub(crate) clips: BTreeMap<(usize, usize), f32>,
    hinges: Vec<Hinge>,
    /// Lamps in rooms; the ones near the camera are lit.
    pub lamps: Vec<Lamp>,
    /// How far the camera has risen for want of room behind the player, 0 to 1.
    lift: f32,
    /// Where the camera and the player were in this step, once there has been one (`how_far`).
    about: Option<[Vec3; 2]>,
    pub(crate) sounds: Sounds,
    /// Steps, ambience and music, which the engine plays by itself, and the volumes.
    pub audio: Audio,
    pub(crate) scenery: Scenery,
    pub(crate) shapes: crate::shape::Shapes,
    hits: Vec<Hit>,
    /// What each touching pair pushed with in the last frame.
    pressed: HashMap<(ColliderHandle, ColliderHandle), f32>,
    /// How much the hair, the hems and the sleeves of characters swing as they go and in the wind: 1, as at
    /// the start, is as it comes, and 0 is not at all. What hangs loose on a model is found as it is loaded.
    pub loose: f32,
    /// Milliseconds a step that takes, of late: `loose_ms` in a script.
    pub(crate) loose_took: f32,
    /// How much clothes and flesh give where something lies against them: 1, as at the start, is as deep as it
    /// is in them, and 0 is not at all.
    pub give: f32,
    pub(crate) yields: crate::soft::Yields,
    /// The hour of the day, 0 to 24. Set, the sun, the moon, the sky and the lamps follow it in
    /// place of the sky photograph; none, as at the start, is the photograph's daylight.
    pub hour: Option<f32>,
    /// Seconds a whole day takes to pass; 0, as at the start, holds the hour still.
    pub day_seconds: f32,
    /// How dark nights are: 0, as at the start, is a night one can see one's way in, and at 1 one wants a
    /// lamp wherever the moon does not reach.
    pub darkness: f32,
    /// The frames gone of a skip to another hour, and the hour.
    skip: Option<(u32, f32)>,
    /// Rain, cloud and what they leave behind; none, as at the start. The game sets it, each step if
    /// it changes.
    pub weather: crate::Weather,
    /// The game's own sun, second light, light from all round, fog and background, in place of the sky
    /// photograph's or the hour's: set again whenever it changes, each step for a day of the game's own.
    /// With it nothing is taken from the sky, the weather or light off other things, and corners are not
    /// darkened: a surface shows its colour times (ambient + sun, where it is not in shadow, + fill +
    /// lamps), faded into the fog. None, as at the start, is the engine's daylight.
    pub light: Option<Light>,
    /// A tint for each instance of a batch, by the batch's name: `tint_batch`. And its wave and glow.
    pub(crate) batch_tints: HashMap<String, Vec<[f32; 4]>>,
    pub(crate) batch_waves: HashMap<String, Vec<[f32; 4]>>,
    /// High, as at the start, or low for a weak card: `world.graphics = Graphics::Low`.
    pub graphics: Graphics,
    /// Samples to a pixel, shadows and the size of the scene; see `Quality`.
    pub quality: crate::Quality,
    /// How the finished scene is coloured, but not what the game draws over it; see `Grade`.
    pub grade: crate::Grade,
    /// How far the rain has blown, and the snow.
    pub(crate) blown: [Vec2; 2],
    /// What gives to the wind, by its batch's name, and how many gusts have gone by.
    pub(crate) swaying: HashMap<String, crate::Sways>,
    pub(crate) gusts: f64,
    /// What a script's `tell` lines have said, until the game asks.
    pub(crate) told: BTreeMap<String, String>,
    reports: BTreeMap<String, f32>,
    /// What the last `bench` took, for `expect`; not in the fingerprint, as it differs every run.
    pub(crate) timed: Vec<(&'static str, f32)>,
    hands: hold::Hands,
    /// What is held or worn and must be kept out of everything: kept.rs.
    pub(crate) kept: kept::Kept,
    cars: car::Cars,
    boats: boat::Boats,
    /// What shots have done: damage.rs.
    harm: damage::Harm,
    /// Things the game moves by hand that are off their feet for now.
    flung: Vec<tumble::Flung>,
    /// Those off their feet limb by limb.
    dolls: Vec<ragdoll::Doll>,
    /// How people of each mesh are jointed, and the most each pose has asked past what a body does.
    limits: ragdoll::Limits,
    /// The most bodies off their feet that the physics moves limb by limb at once, 24 as at the start:
    /// those nearest the camera. The rest play a fall and lie, which costs next to nothing, so a battle
    /// can fell hundreds. One who has come to rest is not counted.
    pub ragdolls: usize,
    /// Drawers and cupboards.
    stores: Vec<furnish::Store>,
    ladders: ladder::Ladders,
    /// What a throw puts into a thing, in joules: how far things fly, the heavy less far.
    pub throw_energy: f32,
    /// Names of what gives way to people, besides leaves.
    soft: BTreeSet<String>,
    /// Where what moves was a moment ago, for what bends to swing back through.
    wakes: Vec<Wake>,
    /// Where each mover last left a wake.
    left: HashMap<RigidBodyHandle, Vec3>,
    /// Warnings the game has said it does not want: by kind, the names of what is met.
    allowed: BTreeMap<String, BTreeSet<String>>,
    pub(crate) eye: Option<Eye>,
    /// Mistakes of the game's that have been gone round, each once. A script that has one fails.
    pub(crate) mistakes: BTreeSet<String>,
    /// The way the player was last asked to go, over the ground; none while they are held.
    pub(crate) wish: Vec3,
    /// More bones have been posed than can be drawn.
    pub(crate) crowded: bool,
    /// What each side sees; see `set_sight`.
    pub(crate) fog: crate::fog::Fog,
}

/// Frames a skip to another hour takes: a third going dark, a third dark, a third coming back.
const SKIP: u32 = 270;

thread_local! {
    /// Set by a run without pictures before its world is made: the drawn ground is not worked out.
    pub(crate) static UNDRAWN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

impl World {
    pub fn new() -> World {
        let mut world = World::default();
        world.physics.integration_parameters.dt = DT;
        world.window = (1280, 720);
        world.most_steps = 15;
        world.speed = 1.0;
        (world.loose, world.give) = (1.0, 1.0);
        world.ragdolls = 24;
        world.bug_key = "F8".into();
        world.throw_energy = 200.0;
        world
    }

    /// Say what the game got wrong, the first time, and carry on without it.
    pub(crate) fn mistake(&mut self, said: String) {
        if self.mistakes.insert(said.clone()) {
            eprintln!("error: {said}");
        }
    }

    pub fn add_material(&mut self, picture: RgbaImage) -> usize {
        use image::codecs::png::{CompressionType, FilterType, PngEncoder};
        // it is asked for once, when it is first drawn, and held for as long as there is a game: a large one as a
        // file would have it, which for what is painted by a game is a small part of it
        let mut packed = Vec::new();
        let (width, height) = picture.dimensions();
        let kind = image::ExtendedColorType::Rgba8;
        let encoder = PngEncoder::new_with_quality(&mut packed, CompressionType::Fast, FilterType::Sub);
        if picture.len() < 1 << 20 || image::ImageEncoder::write_image(encoder, &picture, width, height, kind).is_err() {
            return self.add_material_later(Picture::new(move || Some(picture.clone())));
        }
        fit(&mut packed);
        self.add_material_later(Picture::new(move || Some(image::load_from_memory(&packed).ok()?.to_rgba8())))
    }

    /// A material whose picture is read from `file` when it is first drawn.
    pub fn add_material_file(&mut self, file: impl Into<PathBuf>) -> usize {
        self.add_material_later(from_file(file.into()))
    }

    /// Say how a material shines and glows. Set it before the material is first drawn.
    pub fn set_surface(&mut self, material: usize, surface: Surface) {
        // ponytail: read when first drawn; a glow that switches on and off needs two meshes
        let count = self.materials.len();
        match self.materials.get_mut(material) {
            Some(found) => found.surface = Some(surface),
            None => self.mistake(format!("set_surface: there is no material {material}, of {count}")),
        }
    }

    /// A material with no picture, only a way of shining, for a mesh coloured by its vertices:
    /// polished, metal, or glowing.
    pub fn add_surface(&mut self, surface: Surface) -> usize {
        let id = self.add_material_later(Picture::new(|| None));
        self.materials[id].surface = Some(surface);
        id
    }

    /// Give a material surface relief: a tangent-space normal map in the glTF (OpenGL) convention.
    pub fn set_normal_map(&mut self, material: usize, file: impl Into<PathBuf>) {
        let (file, count) = (file.into(), self.materials.len());
        match self.materials.get_mut(material) {
            Some(found) => found.normal = Some(from_file(file)),
            None => self.mistake(format!("set_normal_map {}: there is no material {material}, of {count}", file.display())),
        }
    }

    /// A copy of `material` that takes light as it does, its pictures painted over when they are
    /// read: `colour` is given its colours, `relief` its normal map and `shine` its roughness and
    /// metalness, where it has them. For the same mesh in another state, as a face with its
    /// eyes shut or a wall that has been scorched. For a patch cut from one, `repaint` costs far less.
    pub fn repainted(
        &mut self,
        material: usize,
        colour: impl Fn(&mut RgbaImage) + 'static,
        relief: impl Fn(&mut RgbaImage) + 'static,
        shine: impl Fn(&mut RgbaImage) + 'static,
    ) -> usize {
        self.painted_anew(material, None, colour, relief, shine)
    }

    /// Paint a mesh that was cut from another (`Mesh::garment`) anew: its material becomes a copy, as from
    /// `repainted`, with only the pieces of the pictures that the mesh shows, so its places on them move. They are
    /// painted before they are cut out, by where things are on the whole picture.
    pub fn repaint(
        &mut self,
        mesh: &mut Mesh,
        colour: impl Fn(&mut RgbaImage) + 'static,
        relief: impl Fn(&mut RgbaImage) + 'static,
        shine: impl Fn(&mut RgbaImage) + 'static,
    ) {
        let Some(material) = mesh.material else { return self.mistake("repaint: the mesh has no material".into()) };
        let pieces = crate::pieces::Pieces::of(mesh);
        mesh.material = Some(self.painted_anew(material, pieces, colour, relief, shine));
    }

    fn painted_anew(
        &mut self,
        material: usize,
        pieces: Option<crate::pieces::Pieces>,
        colour: impl Fn(&mut RgbaImage) + 'static,
        relief: impl Fn(&mut RgbaImage) + 'static,
        shine: impl Fn(&mut RgbaImage) + 'static,
    ) -> usize {
        // both materials read the one picture the first had. (All of a character's, which are large, need not be
        // there twice as fine as that: only pieces are.)
        let most = if pieces.is_some() { u32::MAX } else { crate::assets::TEXTURE_LIMIT };
        let painted = |picture: &Picture, paint: Rc<dyn Fn(&mut RgbaImage)>| {
            let (picture, most, pieces) = (picture.clone(), picture.most.min(most), pieces.clone());
            Picture::new(move || {
                let mut p = crate::assets::within(picture()?, crate::assets::side(most));
                paint(&mut p);
                Some(match &pieces {
                    Some(pieces) => pieces.cut(&p),
                    None => p,
                })
            })
            .up_to(most)
        };
        let count = self.materials.len();
        let Some(of) = self.materials.get(material) else {
            self.mistake(format!("repainted: there is no material {material}, of {count}"));
            return self.add_material_later(Picture::new(|| None));
        };
        let copy = Material {
            color: painted(&of.color, Rc::new(colour)),
            normal: of.normal.as_ref().map(|n| painted(n, Rc::new(relief))),
            surface: of.surface,
            shine_map: of.shine_map.as_ref().map(|s| painted(s, Rc::new(shine))),
            glow_map: of.glow_map.as_ref().map(|g| if pieces.is_some() { painted(g, Rc::new(|_| ())) } else { g.clone() }),
            tints: of.tints,
            // (they may be shut on it)
            eyes: None,
            head: of.head,
        };
        self.materials.push(copy);
        count
    }

    /// Leave a measure of the run itself for a script to read, in place of the last one of that name.
    pub(crate) fn time(&mut self, name: &'static str, value: f32) {
        self.timed.retain(|t| t.0 != name);
        self.timed.push((name, value));
    }

    pub(crate) fn add_material_later(&mut self, color: Picture) -> usize {
        crate::loading::breathe();
        self.materials.push(Material { color, normal: None, surface: None, shine_map: None, glow_map: None, tints: None, eyes: None, head: None });
        self.materials.len() - 1
    }

    pub fn add_mesh(&mut self, mut mesh: Mesh) -> usize {
        crate::loading::breathe();
        if let Some(material) = mesh.material.filter(|&m| m >= self.materials.len()) {
            let (id, count) = (self.meshes.len(), self.materials.len());
            self.mistake(format!(
                "add_mesh: mesh {id} has material {material}, and there are {count} materials (add_material and \
                 add_material_file give their ids): it is drawn in plain colour"
            ));
            mesh.material = None;
        }
        // (one made a corner at a time has room for as many again, and is kept as long as the world is)
        mesh.vertices.shrink_to_fit();
        mesh.indices.shrink_to_fit();
        self.meshes.push(mesh);
        self.meshes.len() - 1
    }

    /// A mesh as it was added or last changed. That of the ground has no vertices or indices once it has been
    /// drawn, as in a run with no pictures: ask the terrain (`height_at`).
    pub fn mesh(&self, id: usize) -> &Mesh {
        &self.meshes[id]
    }

    /// Change a mesh's shape, as a moving character does. It keeps its number of vertices.
    pub fn set_vertices(&mut self, id: usize, vertices: Vec<Vertex>) {
        let had = (id < self.meshes.len()).then(|| self.meshes[id].vertices.len());
        if had != Some(vertices.len()) {
            let by: Vec<&str> = self.things.iter().filter(|t| t.mesh == id).map(|t| t.name.as_str()).collect();
            let said = match had {
                Some(had) => format!(
                    "set_vertices: mesh {id} (drawn by {by:?}) has {had} vertices and was given {}: a mesh keeps \
                     its number, so it is left as it was",
                    vertices.len()
                ),
                None => format!("set_vertices: there is no mesh {id}"),
            };
            return self.mistake(said);
        }
        self.meshes[id].vertices = vertices;
        self.meshes[id].revision += 1;
        // copies of the shape it had
        self.meshes[id].lighter.clear();
    }

    pub(crate) fn name_id(&mut self, name: &str) -> usize {
        match self.names.iter().position(|n| n == name) {
            Some(id) => id,
            None => {
                self.names.push(name.into());
                self.names.len() - 1
            }
        }
    }

    pub(crate) fn name(&self, id: usize) -> &str {
        &self.names[id]
    }

    /// Something solid that never moves and is not drawn by itself, such as the trunk of a tree. What
    /// it gives takes it away again: `enable_solid`, `remove_solid`.
    pub fn add_solid(&mut self, name: &str, shape: SharedShape, at: Pose) -> Solid {
        crate::loading::breathe();
        let id = self.name_id(name);
        let collider = ColliderBuilder::new(shape).position(at).user_data(id as u128).collision_groups(fixed_groups());
        self.scenery.solids += i64::from(self.frame > 0);
        Solid(self.physics.insert_collider(collider, None))
    }

    /// What people meet and nothing else does, as a bush: the camera sees through it, or would
    /// jerk about, and props and loose things go into it, or a falling tree would rest on leaves.
    pub fn add_thicket(&mut self, name: &str, shape: SharedShape, at: Pose) -> Solid {
        let id = self.name_id(name);
        let groups = InteractionGroups::new(FIXED | UNSEEN, Group::ALL ^ LOOSE, InteractionTestMode::And);
        let collider = ColliderBuilder::new(shape).position(at).user_data(id as u128).collision_groups(groups);
        self.scenery.solids += i64::from(self.frame > 0);
        Solid(self.physics.insert_collider(collider, None))
    }

    /// Make whatever is drawn under this name give way to people near it, as leaves do.
    pub fn bends(&mut self, name: &str) {
        self.soft.insert(name.into());
    }

    pub(crate) fn gives_way(&self, name: &str, look: Look) -> bool {
        matches!(look, Look::Foliage | Look::Grass) || self.soft.contains(name)
    }

    /// Say that what has this name is meant to be where it is, so a script does not warn of it.
    /// `kind` is `through`: walking through it is meant; `hand`: hands and forearms are on or in it,
    /// as a tool or a rein held; `head`: it is worn on a head; `upright`: a walker of this name is
    /// meant to stand on steep ground; `pop`: it comes, goes or leaps in view; `float`: it stays in
    /// the air; `waded`: the bushes of this name are walked into; `sunk`: its soles go into the ground. What may be walked through may be
    /// in a hand.
    pub fn allow(&mut self, kind: &str, name: &str) {
        self.allowed.entry(kind.into()).or_default().insert(name.into());
    }

    /// Take back an `allow`: it is warned of again.
    pub fn disallow(&mut self, kind: &str, name: &str) {
        if let Some(names) = self.allowed.get_mut(kind) {
            names.remove(name);
        }
    }

    pub(crate) fn allowed(&self, kind: &str, name: &str) -> bool {
        self.allowed.get(kind).is_some_and(|names| names.contains(name))
    }

    /// Where the limbs of a walker's body are, as capsules (two ends and a radius in the world):
    /// leaves and whatever else bends give way to these. A walker that is never told has the capsule
    /// it walks as. Call it each step the pose moves.
    pub fn set_limbs(&mut self, name: &str, limbs: &[(Vec3, Vec3, f32)]) {
        let Some(body) = self.walker(name).map(|w| w.body) else { return };
        let middle = self.physics.bodies[body].translation();
        if let Some(w) = self.walker_mut(name) {
            let was = std::mem::replace(&mut w.soft, limbs.iter().map(|&(a, b, r)| (a - middle, b - middle, r)).collect());
            w.swung.clear();
            w.swung.extend(w.soft.iter().zip(&was).map(|(now, was)| (now.0 - was.0, now.1 - was.1)));
        }
    }

    /// The limbs of every walker but those of the names `but` that come within so many metres of `at`,
    /// as `set_limbs` was last told them: what an arm there has to keep out of ([`crate::reach_round`]).
    pub fn limbs_near(&self, at: Vec3, within: f32, but: &[&str]) -> Vec<crate::Limb> {
        let others = self.walkers.iter().filter(|w| !but.contains(&w.name.as_str()));
        let limbs = others.flat_map(|w| {
            let middle = self.physics.bodies[w.body].translation();
            w.soft.iter().map(move |&(a, b, r)| (a + middle, b + middle, r))
        });
        let far = |(a, b, r): &crate::Limb| {
            let long = *b - *a;
            let along = ((at - *a).dot(long) / long.length_squared().max(1e-9)).clamp(0.0, 1.0);
            at.distance(*a + long * along) - r
        };
        limbs.filter(|limb| far(limb) < within).collect()
    }

    /// The limbs a held walker is solid along.
    fn held_limbs(&self, w: &Walker) -> Vec<(Vec3, Vec3, f32)> {
        w.limbs
            .iter()
            .filter_map(|&c| {
                let limb = &self.physics.colliders[c];
                // (each limb of one who is limp is a body)
                let at = *self.physics.bodies[limb.parent()?].position();
                let capsule = limb.shape().as_capsule()?;
                Some((at.transform_point(capsule.segment.a), at.transform_point(capsule.segment.b), capsule.radius))
            })
            .collect()
    }

    /// Every walker's body, as what bends gives way to it.
    pub(crate) fn bodies(&self) -> Vec<Vec<(Vec3, Vec3, f32)>> {
        self.walkers
            .iter()
            .map(|w| {
                let middle = self.physics.bodies[w.body].translation();
                if !w.soft.is_empty() {
                    w.soft.iter().map(|&(a, b, r)| (a + middle, b + middle, r)).collect()
                } else if w.held {
                    self.held_limbs(w)
                } else {
                    vec![(middle - Vec3::Y * 0.6, middle + Vec3::Y * 0.6, 0.3)]
                }
            })
            .collect()
    }

    /// What moves and is not a walker, and fast enough to stir what it meets: thrown, rolling or
    /// falling, as a ball round it.
    fn stirring(&self) -> impl Iterator<Item = (RigidBodyHandle, Vec3, f32)> + '_ {
        self.things.iter().filter_map(|t| {
            let body = self.physics.bodies.get(t.body)?;
            if !body.is_dynamic() || body.is_sleeping() || body.linvel().length() < 0.8 {
                return None;
            }
            let bounds = self.physics.colliders.get(*body.colliders().first()?)?.compute_aabb();
            let half = bounds.half_extents();
            Some((t.body, bounds.center(), half.x.max(half.z).min(0.6)))
        })
    }

    /// What has bones and is posed, and is no walker's body (that is told by `set_limbs`): the
    /// parts of it that are lowest, where the plants are, each where its bone has it.
    fn posed_limbs(&self, most: usize) -> impl Iterator<Item = (RigidBodyHandle, Vec3, Vec<(Vec3, Vec3, f32)>)> + '_ {
        self.things.iter().enumerate().filter_map(move |(i, thing)| {
            let parts = &self.meshes.head(thing.mesh).parts;
            if parts.is_empty() || thing.bones.is_empty() || self.walker(&thing.name).is_some() {
                return None;
            }
            let model = crate::render::model_of(self, i);
            let mut limbs: Vec<(Vec3, Vec3, f32)> = parts
                .iter()
                .filter_map(|part| {
                    let by = model * *thing.bones.get(part.bone)?;
                    let size = [by.x_axis, by.y_axis, by.z_axis].map(|a| a.truncate().length());
                    let r = part.radius * size[0].max(size[1]).max(size[2]);
                    (r > 0.001).then(|| (by.transform_point3(part.a), by.transform_point3(part.b), r))
                })
                .collect();
            limbs.sort_by(|a, b| a.0.y.min(a.1.y).total_cmp(&b.0.y.min(b.1.y)));
            limbs.truncate(most);
            Some((thing.body, model.w_axis.truncate(), limbs))
        })
    }

    /// Note where everything that moves is, each time it has gone a little way.
    fn leave_wakes(&mut self) {
        let frame = self.frame;
        self.wakes.retain(|w| frame - w.frame < WAKE);
        let walkers = self.walkers.iter().map(|w| {
            let at = self.physics.bodies[w.body].translation();
            (w.body, at, 0.25, 0.6)
        });
        let things = self.stirring().map(|(body, at, r)| (body, at, r, 0.0));
        let posed = self.posed_limbs(POSED_LIMBS).map(|(body, at, _)| (body, at + Vec3::Y * 0.4, 0.3, 0.4));
        let movers: Vec<_> = walkers.chain(things).chain(posed).collect();
        for (body, at, r, tall) in movers {
            let was = *self.left.entry(body).or_insert(at);
            if was.distance(at) > 0.2 {
                self.wakes.push(Wake { body, a: at - Vec3::Y * tall, b: at + Vec3::Y * tall, r, frame });
                self.left.insert(body, at);
            }
        }
    }

    /// Everything that what bends gives way to, a body at a time: walkers, what is thrown or
    /// falling, and the wake of each, which pushes less and less and swings back. A capsule, and how
    /// hard it pushes: 1 for what is there now.
    pub(crate) fn pushers(&self) -> Vec<Vec<(Vec3, Vec3, f32, f32)>> {
        let whole = |v: Vec<(Vec3, Vec3, f32)>| v.into_iter().map(|(a, b, r)| (a, b, r, 1.0)).collect::<Vec<_>>();
        let mut all: Vec<(RigidBodyHandle, _)> =
            self.walkers.iter().map(|w| w.body).zip(self.bodies().into_iter().map(whole)).collect();
        all.extend(self.posed_limbs(POSED_LIMBS).map(|(body, _, limbs)| (body, whole(limbs))));
        all.extend(self.stirring().map(|(body, at, r)| (body, vec![(at, at, r, 1.0)])));
        for wake in &self.wakes {
            let age = (self.frame - wake.frame) as f32 * crate::DT;
            // (while it is so new the body itself is still there)
            if age < 0.1 {
                continue;
            }
            let strength = (-3.0 * age).exp() * (10.0 * (age - 0.1)).cos();
            let ghost = (wake.a, wake.b, wake.r, strength.min(0.99));
            match all.iter_mut().find(|(body, _)| *body == wake.body) {
                Some((_, of)) => of.push(ghost),
                None => all.push((wake.body, vec![ghost])),
            }
        }
        all.into_iter().map(|(_, of)| of).collect()
    }

    pub(crate) fn people(&self) -> Vec<Person<'_>> {
        self.walkers
            .iter()
            .map(|w| {
                let climbing = w.climbing.is_some() || w.vault.is_some() || self.on_ladder(&w.name).is_some();
                let swimming = self.swimming(&w.name).is_some();
                let middle = self.physics.bodies[w.body].translation();
                let limbs = if climbing || swimming {
                    let limbs = w.soft.iter().map(|&(a, b, r)| (a + middle, b + middle, r));
                    limbs.filter(|&limb| !w.vault.is_some_and(|v| v.holds(limb))).collect()
                } else {
                    self.held_limbs(w)
                };
                Person { name: &w.name, feet: self.feet_of(w), to: w.steer.to, held: w.held, climbing, swimming, limbs }
            })
            .collect()
    }

    /// The names of what turns on a hinge.
    pub(crate) fn hinged(&self) -> Vec<&str> {
        let hinged = |t: &&Thing| self.hinges.iter().any(|h| h.body == t.body);
        self.things.iter().filter(hinged).map(|t| t.name.as_str()).collect()
    }

    /// How far the ground goes from the middle.
    pub fn ground_half(&self) -> Option<f32> {
        self.terrain.as_ref().map(|t| t.cells as f32 * t.cell * 0.5)
    }

    pub(crate) fn is_person(&self, body: RigidBodyHandle) -> bool {
        self.walkers.iter().any(|w| w.body == body)
    }

    /// The names of loose things whose middles are within `reach` metres of a point over the ground.
    pub(crate) fn loose_near(&self, at: Vec3, reach: f32) -> impl Iterator<Item = &str> {
        self.things.iter().filter_map(move |t| {
            let body = &self.physics.bodies[t.body];
            let p = body.translation() - at;
            (body.is_dynamic() && Vec2::new(p.x, p.z).length() < reach && p.y.abs() < 2.0).then_some(t.name.as_str())
        })
    }

    /// Something that stays put, drawn at `at`, solid if it has a shape.
    pub fn add_static(&mut self, name: &str, mesh: usize, at: Mat4, shape: Option<(SharedShape, Pose)>) {
        crate::loading::breathe();
        let body = self.physics.insert_body(RigidBodyBuilder::fixed());
        if let Some((shape, pose)) = shape {
            let id = self.name_id(name);
            let collider = ColliderBuilder::new(shape).position(pose).user_data(id as u128).collision_groups(fixed_groups());
            self.physics.insert_collider(collider, Some(body));
        }
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: at, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        self.still += 1;
    }

    /// Something that can be pushed about, its mesh centred on `at`.
    pub fn add_prop(&mut self, name: &str, mesh: usize, at: Vec3, shape: ColliderBuilder) {
        let id = self.name_id(name);
        let body = self.physics.insert_body(RigidBodyBuilder::dynamic().translation(at).ccd_enabled(true));
        self.physics.insert_collider(shape.user_data(id as u128).collision_groups(loose_groups()), Some(body));
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
    }

    /// Something that turns about the upright line through its origin, as a door or a gate does.
    /// `at` is where that line stands and how the thing is turned when shut; the mesh and `shape`
    /// are placed from there. `range` is the radians it turns either way from shut, such as
    /// `[-1.75, 0.0]`. Walkers and loose things push it and stand in its way; what never moves and
    /// other hinged things do not, so give it a range that keeps it clear of them.
    pub fn add_hinged(&mut self, name: &str, mesh: usize, at: Pose, shape: ColliderBuilder, mass: f32, range: [f32; 2]) {
        let id = self.name_id(name);
        let groups = InteractionGroups::new(HINGED, Group::ALL ^ (FIXED | HINGED), InteractionTestMode::And);
        let collider = shape.density(0.0).user_data(id as u128).collision_groups(groups).build();
        // as a flat plate held by one edge: a third of the mass times its reach squared
        let around = collider.compute_aabb();
        let reach = Vec2::new(around.mins.x.abs().max(around.maxs.x.abs()), around.mins.z.abs().max(around.maxs.z.abs()));
        let inertia = Vec3::new(1.0, mass * reach.length_squared() / 3.0, 1.0);
        let body = RigidBodyBuilder::dynamic()
            .pose(at)
            .locked_axes(LockedAxes::TRANSLATION_LOCKED | LockedAxes::ROTATION_LOCKED_X | LockedAxes::ROTATION_LOCKED_Z)
            .gravity_scale(0.0)
            .angular_damping(SWING_DAMPING)
            .ccd_enabled(true)
            // so that it meets what is in its way before it is in it
            .soft_ccd_prediction(0.2)
            .additional_mass_properties(MassProperties::new(Vec3::ZERO, mass, inertia));
        let body = self.physics.insert_body(body);
        self.physics.insert_collider(collider, Some(body));
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        self.hinges.push(Hinge { body, shut: at.rotation, range });
    }

    fn hinge(&self, name: &str) -> Option<&Hinge> {
        let body = self.things.iter().find(|t| t.name == name)?.body;
        self.hinges.iter().find(|h| h.body == body)
    }

    /// Set a hinged thing turning at so many radians a second. It slows of its own accord, over
    /// about `speed / 1.8` radians, and stops at the end of its range or against what is in its way.
    pub fn swing(&mut self, name: &str, speed: f32) -> bool {
        let Some(body) = self.hinge(name).map(|h| h.body) else { return false };
        // a locked one stays
        if self.physics.bodies[body].is_kinematic() {
            return false;
        }
        self.physics.bodies[body].set_angvel(Vec3::Y * speed, true);
        true
    }

    /// How far a hinged thing is turned from shut, in radians, and how fast it is turning.
    pub fn swung(&self, name: &str) -> Option<(f32, f32)> {
        let hinge = self.hinge(name)?;
        let body = &self.physics.bodies[hinge.body];
        Some((turned(hinge.shut, *body.rotation()), body.angvel().y))
    }

    /// Lock a hinged thing that is shut, or unlock it. Locked, nothing swings it: not `swing`, not
    /// whoever walks into it, nor what is thrown at it. False if it has no hinge or stands open. A
    /// script reads it as `name.locked`.
    pub fn lock(&mut self, name: &str, locked: bool) -> bool {
        let Some((body, shut)) = self.hinge(name).map(|h| (h.body, h.shut)) else { return false };
        let body = &mut self.physics.bodies[body];
        if locked {
            // as near shut as a door comes to rest
            if turned(shut, *body.rotation()).abs() > 0.05 {
                return false;
            }
            body.set_rotation(shut, true);
            body.set_angvel(Vec3::ZERO, true);
            body.set_body_type(RigidBodyType::KinematicPositionBased, true);
        } else {
            body.set_body_type(RigidBodyType::Dynamic, true);
        }
        true
    }

    /// Hold the hinged things to their ranges. One that reaches an end slowly stays there, as a door
    /// latches; a slammed one bounces a little.
    fn keep_in_range(&mut self) {
        for hinge in &self.hinges {
            let body = &mut self.physics.bodies[hinge.body];
            if body.is_sleeping() {
                continue;
            }
            let (angle, spin) = (turned(hinge.shut, *body.rotation()), body.angvel().y);
            let [low, high] = hinge.range;
            let at_end = (angle >= high && spin > 0.0) || (angle <= low && spin < 0.0);
            let slow = spin.abs() < LATCH;
            if at_end {
                body.set_angvel(Vec3::Y * if slow { 0.0 } else { -spin * 0.15 }, false);
            }
            if (at_end && slow) || angle > high + 0.002 || angle < low - 0.002 {
                body.set_rotation(hinge.shut * Quat::from_rotation_y(angle.clamp(low, high)), false);
                // its shape at once too: walkers move before the next step would bring it along, and
                // one leaning on it would sink into it
                let at = *body.position();
                for &collider in body.colliders() {
                    let collider = &mut self.physics.colliders[collider];
                    let local = collider.position_wrt_parent().copied().unwrap_or(Pose::IDENTITY);
                    collider.set_position(at * local);
                }
            }
        }
    }

    /// Gives the batch's number, by which `set_instance` changes a copy in it.
    pub fn add_batch(&mut self, mut batch: Batch) -> usize {
        crate::loading::breathe();
        batch.instances.shrink_to_fit();
        self.batches.push(batch);
        self.still += 1;
        self.batches.len() - 1
    }

    /// Put the copies of a batch somewhere else, as a school of fish is every step. Only for a batch
    /// without shadows.
    pub fn move_batch(&mut self, name: &str, instances: Vec<Mat4>) {
        match self.batches.iter_mut().find(|b| b.name == name) {
            Some(batch) if !batch.shadows => {
                self.batches_moved.insert(name.into());
                batch.instances = instances;
            }
            Some(_) => eprintln!("move_batch: {name} casts shadows, which are not drawn again"),
            None => eprintln!("move_batch: no batch named {name}"),
        }
    }

    /// The ground, its solid and its mesh. A second one takes the first's place.
    pub fn set_terrain(&mut self, terrain: Terrain) {
        // ponytail: the renderer keeps what it made of broken rock by place, so ground with crags is
        // not to be replaced; painted ground has none
        if let Some(at) = self.things.iter().position(|t| t.look == Look::Ground) {
            let old = self.things.remove(at);
            self.physics.remove_body(old.body);
            if self.meshes[old.mesh].is_let_go() {
                self.meshes[old.mesh].chunks.clear();
            }
        }
        // its drawn mesh takes a third of the time a world is made in: it waits until something is drawn
        let mesh = if UNDRAWN.get() { Mesh::new(Vec::new(), Vec::new(), None) } else { terrain.mesh() };
        let mut solid = terrain.solid().into_iter();
        let mesh = self.add_mesh(mesh);
        self.add_static("ground", mesh, Mat4::IDENTITY, solid.next());
        let body = self.things.last().expect("just added").body;
        let id = self.name_id("ground");
        for (shape, pose) in solid {
            let collider = ColliderBuilder::new(shape).position(pose).user_data(id as u128).collision_groups(fixed_groups());
            self.physics.insert_collider(collider, Some(body));
        }
        self.things.last_mut().expect("just added").look = Look::Ground;
        self.ground = self.names.iter().position(|n| n == "ground");
        self.terrain = Some(terrain);
        // what a side saw was of other ground
        self.fog.count = 0;
        self.build_bridges();
    }

    /// Make the ground's mesh if it was left out, before the first thing is drawn.
    pub(crate) fn draw_ground(&mut self) {
        let ground = self.things.iter().find(|t| t.look == Look::Ground).map(|t| t.mesh);
        if let (Some(mesh), Some(terrain)) = (ground, &self.terrain)
            && self.meshes[mesh].vertices.is_empty()
            && !self.meshes[mesh].is_let_go()
        {
            self.meshes[mesh] = terrain.mesh();
        }
    }

    pub fn height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.terrain.as_ref().map(|t| t.height_at(x, z))
    }

    /// Paving that stands `by` over the ground about a point, a footpath or a deck: the crowd walks on it.
    /// ponytail: one height to each half-metre square, and only the crowd asks; decks over decks need more.
    pub fn raise_footing(&mut self, at: Vec2, by: f32) {
        self.footing.insert(((at.x * 2.0).floor() as i32, (at.y * 2.0).floor() as i32), by);
    }

    /// The height one on foot stands at: the ground's, and whatever paving is raised on it there.
    pub fn footing_at(&self, x: f32, z: f32) -> Option<f32> {
        let by = self.footing.get(&((x * 2.0).floor() as i32, (z * 2.0).floor() as i32));
        self.height_at(x, z).map(|h| h + by.copied().unwrap_or(0.0))
    }

    /// The height of the ground here as it is drawn from near by: steep ground is as broken there as it
    /// is solid, so it is that of `height_at`.
    pub fn drawn_height_at(&self, x: f32, z: f32) -> Option<f32> {
        self.height_at(x, z)
    }

    /// The height of whatever solid is under a point, the player aside: ground, a step, a crate.
    pub fn floor_below(&self, from: Vec3) -> Option<f32> {
        self.solid_below(from).map(|(_, y)| y)
    }

    /// The name of that solid: what is underfoot.
    pub fn name_below(&self, from: Vec3) -> Option<&str> {
        self.solid_below(from).map(|(collider, _)| self.name(self.physics.colliders[collider].user_data as usize))
    }

    fn solid_below(&self, from: Vec3) -> Option<(ColliderHandle, f32)> {
        let (collider, down) = self.cast(from, -Vec3::Y, 100.0)?;
        Some((collider, from.y - down))
    }

    /// The first solid thing along a way, people aside: its name and how many metres off it is.
    /// What a hand or a crosshair is on.
    pub fn first_hit(&self, from: Vec3, toward: Vec3, reach: f32) -> Option<(&str, f32)> {
        let (collider, far) = self.cast(from, toward.normalize_or_zero(), reach)?;
        Some((self.name(self.physics.colliders[collider].user_data as usize), far))
    }

    fn cast(&self, from: Vec3, way: Vec3, reach: f32) -> Option<(ColliderHandle, f32)> {
        // people are not floors, and a hand is on what is past them
        let not_a_walker = |c: ColliderHandle, collider: &Collider| !self.is_walker(c) && !self.in_hands(collider);
        let filter = QueryFilter::default().predicate(&not_a_walker);
        self.physics.cast_ray(&Ray::new(from, way), reach, true, filter)
    }

    /// Whether anything solid is met within `reach` of a point going `way`, walkers and `but` aside.
    pub(crate) fn solid_near(&self, from: Vec3, way: Vec3, reach: f32, but: Option<RigidBodyHandle>) -> bool {
        let other = |c: ColliderHandle, co: &Collider| !self.is_walker(c) && but.is_none_or(|b| co.parent() != Some(b));
        let filter = QueryFilter::default().predicate(&other);
        self.physics.cast_ray(&Ray::new(from, way), reach, true, filter).is_some()
    }

    /// Upward part of the ground's direction here: 1 is level, 0 a cliff.
    pub fn level_at(&self, x: f32, z: f32) -> f32 {
        self.normal_at(x, z).y
    }

    /// The way the ground faces here, taken a metre to each side, and not of the rock it is broken into.
    pub(crate) fn normal_at(&self, x: f32, z: f32) -> Vec3 {
        let h = |x, z| self.terrain.as_ref().map_or(0.0, |t| t.lie_at(x, z));
        Vec3::new(h(x - 1.0, z) - h(x + 1.0, z), 2.0, h(x, z - 1.0) - h(x, z + 1.0)).normalize()
    }

    /// The way the face faces under a walker who is on hands and feet; none for one who is not. A
    /// walker takes to them on ground of 40 degrees and up, and stands again under 36: pose them
    /// so, by the holds that `climb` tells. `walker_motion`'s `feet` is then the point of the face they
    /// are at, its ledges and knobs evened out.
    pub fn climbing(&self, name: &str) -> Option<Vec3> {
        self.walker(name)?.climbing
    }

    /// Where a walker's soles are: under the body, or for one on hands and feet the point of the
    /// face they are at.
    fn feet_of(&self, w: &Walker) -> Vec3 {
        let body = self.physics.bodies[w.body].translation();
        if let Some(low) = w.low {
            return body + Vec3::Y * low;
        }
        let Some(n) = w.climbing else { return body - Vec3::Y * (0.9 + HOVER) };
        body - Vec3::Y * 0.6 - w.climb.map_or(n, |c| c.out) * CLEAR
    }

    /// Water at `level`, `half` metres each way from the middle: drawn with waves, and nothing
    /// bumps into it, but it slows who wades and rings and splashes where they do. Call it after
    /// `set_terrain`: the surface is made only where the ground is under it, and fits its shores.
    pub fn add_water(&mut self, level: f32, half: f32) {
        let mesh = crate::water::surface(level, half, |x, z| self.height_at(x, z));
        self.lay_water(mesh, level);
    }

    pub(crate) fn lay_water(&mut self, mesh: Mesh, level: f32) {
        let mesh = self.add_mesh(mesh);
        self.add_static("water", mesh, Mat4::IDENTITY, None);
        self.things.last_mut().expect("just added").look = Look::Water;
        self.water = Some(crate::water::Water::at(level));
    }

    pub fn add_box(&mut self, name: &str, at: Vec3, half: Vec3, color: [f32; 3], loose: bool) {
        let mesh = self.add_mesh(Mesh::cuboid(half, color));
        if loose {
            self.add_prop(name, mesh, at, ColliderBuilder::cuboid(half.x, half.y, half.z).density(120.0));
        } else {
            let shape = SharedShape::cuboid(half.x, half.y, half.z);
            self.add_static(name, mesh, Mat4::from_translation(at), Some((shape, Pose::from_translation(at))));
        }
    }

    pub fn add_ball(&mut self, name: &str, at: Vec3, radius: f32, color: [f32; 3]) {
        let mesh = self.add_mesh(Mesh::capsule(0.0, radius, color));
        self.add_prop(name, mesh, at, ColliderBuilder::ball(radius).density(60.0).restitution(0.4));
    }

    /// A 1.8 m person at `feet`, looking along +Z when `yaw` is zero.
    pub fn add_player(&mut self, feet: Vec3, yaw: f32) {
        self.add_walker("player", feet, yaw);
        self.camera.yaw = yaw;
    }

    /// Another such person, steered by the game with `steer`. Give each its own name: clips,
    /// scripts and the calls below go by it.
    pub fn add_walker(&mut self, name: &str, feet: Vec3, yaw: f32) {
        let (half, radius) = (0.6, 0.3);
        let id = self.name_id(name);
        let color = if name == "player" { [0.55, 0.12, 0.08] } else { [0.1, 0.2, 0.45] };
        let mesh = self.add_mesh(Mesh::capsule(half, radius, color));
        let body = RigidBodyBuilder::kinematic_position_based().translation(feet + Vec3::Y * (half + radius + 0.02));
        let body = self.physics.insert_body(body);
        let shape = ColliderBuilder::capsule_y(half, radius)
            .active_collision_types(ActiveCollisionTypes::all())
            .collision_groups(car::keep::walking_groups())
            .solver_groups(car::keep::stepping_groups())
            .user_data(id as u128);
        let collider = self.physics.insert_collider(shape, Some(body));
        self.things.push(Thing { name: name.into(), mesh, look: Look::Plain, body, local: Mat4::IDENTITY, moved: false, bones: Vec::new(), worn: Default::default(), sway: Default::default(), hidden: false, tint: [1.0; 4], wave: [0.0; 4] });
        let controller = KinematicCharacterController {
            autostep: Some(CharacterAutostep {
                max_height: CharacterLength::Absolute(0.35),
                min_width: CharacterLength::Absolute(0.2),
                include_dynamic_bodies: false,
            }),
            snap_to_ground: Some(CharacterLength::Absolute(0.3)),
            ..Default::default()
        };
        self.walkers.push(Walker {
            name: name.into(),
            body,
            collider,
            controller,
            fall: 0.0,
            grounded: false,
            facing: yaw,
            turns: 0.0,
            speed: 0.0,
            velocity: Vec3::ZERO,
            speeds: [1.8, 4.8, 4.5],
            steer: Steer::default(),
            held: false,
            light: false,
            limbs: Vec::new(),
            soft: Vec::new(),
            swung: Vec::new(),
            climbing: None,
            climb: None,
            loose: (0.0, Vec3::ZERO), borne: None,
            stagger: (0.0, 0.0, Vec3::ZERO),
            reels: false,
            tumble: None,
            low: None,
            water: Default::default(),
            vault: None,
            pass: Default::default(),
        });
    }

    /// Where the heads of the walkers are, all but `but`'s.
    pub(crate) fn heads(&self, but: &str) -> Vec<Vec3> {
        self.walkers.iter().filter(|w| w.name != but).map(|w| self.physics.bodies[w.body].translation() + Vec3::Y * 0.7).collect()
    }

    fn walker(&self, name: &str) -> Option<&Walker> {
        self.walkers.iter().find(|w| w.name == name)
    }

    fn walker_mut(&mut self, name: &str) -> Option<&mut Walker> {
        let found = self.walkers.iter_mut().find(|w| w.name == name);
        if found.is_none() {
            eprintln!("no walker named {name}");
        }
        found
    }

    fn walker_thing(&mut self, name: &str) -> Option<&mut Thing> {
        let body = self.walker(name)?.body;
        self.things.iter_mut().find(|t| t.body == body)
    }

    /// Tell a walker what to do from the next step on.
    pub fn steer(&mut self, name: &str, steer: Steer) {
        if let Some(w) = self.walker_mut(name) {
            w.steer = steer;
        }
    }

    /// Metres a second walking and running, and upwards as a jump leaves the ground. A walker
    /// starts with 1.8, 4.8 and 4.5.
    pub fn set_speeds(&mut self, name: &str, walk: f32, run: f32, jump: f32) {
        if let Some(w) = self.walker_mut(name) {
            w.speeds = [walk, run, jump];
        }
    }

    /// Cheaper walking, for one of very many that keeps to the terrain: it is held to the ground by
    /// its height rather than cast against it, still meets all else that is solid, and while it stands
    /// with nowhere to go it is not stepped at all. It is not for one that walks on floors or decks.
    pub fn set_light(&mut self, name: &str) {
        if let Some(w) = self.walker_mut(name) {
            w.light = true;
        }
    }

    /// Draw a walker as this mesh instead of a capsule. Its place is set with `place_walker_model`.
    pub fn set_walker_model(&mut self, name: &str, mesh: usize) {
        if let Some(thing) = self.walker_thing(name) {
            thing.mesh = mesh;
        }
    }

    /// Draw a thing as another mesh of about the size of its own, as one scorched or painted: a `Mesh::dyed` of
    /// it. What is solid of it stays as it was. Gives the mesh it had.
    pub fn set_thing_mesh(&mut self, name: &str, mesh: usize) -> Option<usize> {
        let count = self.meshes.len();
        if mesh >= count {
            self.mistake(format!("set_thing_mesh: there is no mesh {mesh}, of {count}"));
            return None;
        }
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name) else {
            self.unknown("set_thing_mesh", name);
            return None;
        };
        Some(std::mem::replace(&mut thing.mesh, mesh))
    }

    /// The mesh the thing of this name is drawn as.
    pub fn thing_mesh(&self, name: &str) -> Option<usize> {
        self.things.iter().find(|t| t.name == name).map(|t| t.mesh)
    }

    /// `at` is where the model is drawn in the world.
    pub fn place_walker_model(&mut self, name: &str, at: Mat4) {
        self.place_thing(name, at);
    }

    /// A name no thing has is told, unless it is of one that has been removed.
    pub(crate) fn unknown(&mut self, call: &str, name: &str) {
        if !self.gone.contains(name) {
            self.mistake(format!("{call}: no thing named {name}"));
        }
    }

    /// Which thing has this name. Where it was last found is looked at first: a game asks after the same
    /// ones hundreds of times a step, and there may be thousands to go through.
    pub(crate) fn thing_at(&self, name: &str) -> Option<usize> {
        let mut known = self.known.borrow_mut();
        if let Some(&i) = known.get(name).filter(|&&i| self.things.get(i).is_some_and(|t| t.name == name)) {
            return Some(i);
        }
        let i = self.things.iter().position(|t| t.name == name)?;
        known.insert(name.into(), i);
        Some(i)
    }

    /// Draw a thing's mesh at `at` without moving what is solid: for what has no shape, as a tool in
    /// a hand. A scale of zero hides it.
    pub fn place_thing(&mut self, name: &str, at: Mat4) {
        let Some(i) = self.thing_at(name) else { return self.unknown("place_thing", name) };
        let thing = &mut self.things[i];
        let body = &self.physics.bodies[thing.body];
        thing.local = Mat4::from_rotation_translation(*body.rotation(), body.translation()).inverse() * at;
        if body.is_fixed() && !thing.moved {
            thing.moved = true;
            self.still += 1;
        }
    }

    /// Draw a thing, or not. One that is not drawn keeps its place and the pose `set_bones` gave it,
    /// so whatever asks after those still finds it: the checks of a script on a body's own hands, and
    /// rays at it. A character who is drawn as something else for a while, as out of their coat, is
    /// hidden this way and not scaled to nothing.
    pub fn set_hidden(&mut self, name: &str, on: bool) {
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name) else { return self.unknown("set_hidden", name) };
        // one that stays put is in the far shadow and in what the rain reaches
        if std::mem::replace(&mut thing.hidden, on) != on && !thing.moved && self.physics.bodies[thing.body].is_fixed() {
            self.still += 1;
        }
    }

    /// How a thing's surface is drawn: `Look::Plain` at first. `Look::Unlit` for what no light falls on,
    /// `Look::Sheer` and `Look::Shine` for what is seen through.
    pub fn set_look(&mut self, name: &str, look: Look) {
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name) else { return self.unknown("set_look", name) };
        thing.look = look;
    }

    /// Multiply a thing's colours by red, green and blue, and say how solid it is: `[1.0; 4]`, as at the
    /// start, leaves it as it is. Under 1 solid, a thing of any look is seen through as `Look::Sheer`
    /// is, lit as it was: one that fades out, a jellyfish.
    pub fn set_tint(&mut self, name: &str, tint: [f32; 4]) {
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name) else { return self.unknown("set_tint", name) };
        thing.tint = tint;
    }

    /// The tint of a thing, as `set_tint` left it.
    pub fn tint(&self, name: &str) -> Option<[f32; 4]> {
        self.things.iter().find(|t| t.name == name).map(|t| t.tint)
    }

    /// Bend a thing whose mesh says how it waves (`Mesh::waving`, `Mesh::pulsing`): `phase` is how far
    /// through the wave it is, in radians, which the game moves on each step as fast as the thing swims;
    /// `reach` how far the far end swings, as a share of the mesh's length; and `turns` how many radians
    /// of wave lie along it at once: 0 swings all of it together, as a plant sways, and 4 is a fish.
    /// The far end goes `reach * sin(turns - phase)`, and what is nearer the still end less, by the square.
    pub fn set_wave(&mut self, name: &str, phase: f32, reach: f32, turns: f32) {
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name) else { return self.unknown("set_wave", name) };
        thing.wave = [phase, reach, turns, thing.wave[3]];
    }

    /// Light a thing gives off in its own colours, besides what falls on it: 0, as at the start, is
    /// none, and 1 as bright as its picture. It lights nothing round it.
    pub fn set_glow(&mut self, name: &str, glow: f32) {
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name) else { return self.unknown("set_glow", name) };
        thing.wave[3] = glow;
    }

    /// `set_wave` and `set_glow` for each instance of a batch, in the order of its instances: phase,
    /// reach, turns and glow. So a shoal is one batch, drawn at once, each fish in its own time.
    pub fn wave_batch(&mut self, name: &str, waves: Vec<[f32; 4]>) {
        if !self.batches.iter().any(|b| b.name == name) {
            return self.unknown("wave_batch", name);
        }
        self.batch_waves.insert(name.into(), waves);
    }

    /// The same for each instance of a batch, in the order of its instances; those past the end of
    /// the list are left as they are. How solid one is counts in a `Look::Sheer` or `Look::Shine` batch.
    pub fn tint_batch(&mut self, name: &str, tints: Vec<[f32; 4]>) {
        if !self.batches.iter().any(|b| b.name == name) {
            return self.unknown("tint_batch", name);
        }
        self.batch_tints.insert(name.into(), tints);
    }

    /// Bend a skinned thing's mesh on the card: `bones[i]` takes what hangs on bone `i` from where it
    /// is in the mesh to where it is now. Things that share a mesh each have their own. `Skin::bend`
    /// does this from the moves `Skin::pose` takes.
    pub fn set_bones(&mut self, name: &str, bones: Vec<Mat4>) {
        let Some(i) = self.thing_at(name) else {
            return self.unknown("set_bones", name);
        };
        self.things[i].bones = bones;
        if !self.crowded {
            let posed: usize = self.things.iter().map(|t| t.bones.len()).sum();
            if posed > crate::render::POSABLE {
                self.crowded = true;
                let limit = crate::render::POSABLE;
                eprintln!("warn: {posed} bones are posed and {limit} can be drawn: the characters past that stand at rest");
            }
        }
    }

    /// Hang bones of somebody who is drawn already on others of theirs: each `(bone, on, by)` goes where `on` has
    /// it, moved `by` so much on the mesh as it was loaded. This is for one that a `Throng` or a `Convoy` poses, as
    /// for the jaw of a passer-by who talks: call it after these have been stepped.
    pub fn hang_bones(&mut self, name: &str, hung: &[(usize, usize, Mat4)]) {
        let Some(i) = self.thing_at(name) else { return };
        let bones = &mut self.things[i].bones;
        for &(bone, on, by) in hung {
            if let Some(&under) = bones.get(on)
                && let Some(bone) = bones.get_mut(bone)
            {
                *bone = under * by;
            }
        }
    }

    /// Hold a walker in a pose, as sitting or lying: it no longer walks or falls, its feet are put at
    /// `feet`, and in place of the capsule it is solid along `limbs`, each two ends and a radius in
    /// the world, so that the clip check measures the body itself. Call it each step the pose moves.
    pub fn hold_walker(&mut self, name: &str, feet: Vec3, facing: f32, limbs: &[(Vec3, Vec3, f32)]) {
        self.leave_water(name);
        self.end_tumble(name);
        self.let_go(name);
        let id = self.name_id(name) as u128;
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) else {
            eprintln!("no walker named {name}");
            return;
        };
        let at = feet + Vec3::Y * (0.9 + HOVER);
        (w.facing, w.turns, w.fall, w.speed, w.grounded, w.held, w.steer) = (facing, 0.0, 0.0, 0.0, true, true, Steer::default());
        w.velocity = Vec3::ZERO;
        w.pass = Default::default();
        (w.climbing, w.loose, w.stagger.1) = (None, (0.0, Vec3::ZERO), 0.0);
        self.physics.colliders[w.collider].set_enabled(false);
        let body = &mut self.physics.bodies[w.body];
        // a step is carried, so that it pushes what is loose; a jump is just made
        if body.translation().distance(at) < 0.5 {
            body.set_next_kinematic_translation(at);
        } else {
            body.set_translation(at, true);
        }
        while w.limbs.len() > limbs.len() {
            let extra = w.limbs.pop().expect("more than none");
            self.physics.remove_collider(extra);
        }
        for (i, &(a, b, radius)) in limbs.iter().enumerate() {
            let shape = SharedShape::capsule(a - at, b - at, radius);
            match w.limbs.get(i) {
                Some(&limb) => self.physics.colliders[limb].set_shape(shape),
                None => {
                    let limb = ColliderBuilder::new(shape).active_collision_types(ActiveCollisionTypes::all()).collision_groups(car::keep::walking_groups()).user_data(id);
                    w.limbs.push(self.physics.insert_collider(limb, Some(w.body)));
                }
            }
        }
    }

    /// Let a held walker stand and walk again, from where it is.
    pub fn release_walker(&mut self, name: &str) {
        self.end_tumble(name);
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name && w.held) else { return };
        w.held = false;
        for limb in w.limbs.drain(..) {
            self.physics.remove_collider(limb);
        }
        let capsule = &mut self.physics.colliders[w.collider];
        capsule.set_enabled(true);
        capsule.set_position(*self.physics.bodies[w.body].position());
    }

    /// Hold a loose thing where it is, or let it go. Held, it moves only when `move_thing` moves it,
    /// and is checked for clips against what never moves too: a chair while it is drawn out.
    pub fn pin(&mut self, name: &str, held: bool) -> bool {
        let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return false };
        let taken = self.hands.holds_body(body);
        if taken || self.physics.bodies[body].is_fixed() || self.walkers.iter().any(|w| w.body == body) {
            return false;
        }
        let (kind, checked) = if held {
            (RigidBodyType::KinematicPositionBased, ActiveCollisionTypes::all())
        } else {
            (RigidBodyType::Dynamic, ActiveCollisionTypes::default())
        };
        self.physics.bodies[body].set_body_type(kind, true);
        for &c in self.physics.bodies[body].colliders() {
            self.physics.colliders[c].set_active_collision_types(checked);
        }
        true
    }

    /// Draw the thing of this name lit round its edges and washed faintly, breathing, as something
    /// picked is; `on` false draws it plain again.
    pub fn set_highlight(&mut self, name: &str, on: bool) {
        if !self.things.iter().any(|t| t.name == name) {
            return self.unknown("set_highlight", name);
        }
        if on {
            self.highlit.insert(name.into());
        } else {
            self.highlit.remove(name);
        }
    }

    /// Whether the thing of this name stands in the way. False lets everything through it until told
    /// otherwise: a tool taken up from where it leant.
    pub fn set_solid(&mut self, name: &str, solid: bool) {
        let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else {
            return self.unknown("set_solid", name);
        };
        for &c in self.physics.bodies[body].colliders() {
            self.physics.colliders[c].set_enabled(solid);
        }
    }

    /// Whether a person `radius` wide could stand with their feet at `feet`: nothing solid from knee
    /// to head. People and hinged things are not counted. Nothing is found before the first step.
    pub fn room_at(&self, feet: Vec3, radius: f32) -> bool {
        self.room_but(feet, radius, None)
    }

    /// `room_at`, with the body `but` not counted.
    fn room_but(&self, feet: Vec3, radius: f32, but: Option<RigidBodyHandle>) -> bool {
        let solid = |c: ColliderHandle, collider: &Collider| {
            let swings = collider.parent().is_some_and(|b| self.hinges.iter().any(|h| h.body == b));
            !swings && !self.is_walker(c) && !self.in_hands(collider) && but.is_none_or(|b| collider.parent() != Some(b))
        };
        let filter = QueryFilter::default().predicate(&solid);
        let person = Capsule::new(Vec3::Y * (0.35 + radius), Vec3::Y * (1.7 - radius), radius);
        let queries = self.physics.query_pipeline_with_filter(filter);
        queries.intersect_shape(Pose::from_translation(feet), &person).next().is_none()
    }

    /// The ground from `low` to `high` (x, z) in squares `cell` wide, open where `floor` gives a
    /// height and there is `room_at` it for someone `radius` wide. Ask after the first step.
    pub fn ways(&self, low: Vec2, high: Vec2, cell: f32, radius: f32, floor: impl Fn(Vec2) -> Option<f32>) -> Ways {
        Ways::new(low, high, cell, |p| floor(p).is_some_and(|y| self.room_at(Vec3::new(p.x, y, p.y), radius)))
    }

    /// A value of the game's own, for a script to `print` or `expect` by this name. A name the
    /// engine has a value of, such as `frame` or `clips`, reads as the engine's.
    pub fn report(&mut self, name: &str, value: f32) {
        match self.reports.get_mut(name) {
            Some(held) => *held = value,
            None => {
                if self.engine_value(name).is_some() {
                    eprintln!("error: report {name}: the engine has a value of this name, and scripts read that one");
                }
                self.reports.insert(name.into(), value);
            }
        }
    }

    /// The game's reports that a script can read by their names.
    pub(crate) fn reported(&self) -> impl Iterator<Item = (&str, f32)> {
        self.reports.iter().filter(|(name, _)| self.engine_value(name).is_none()).map(|(n, &v)| (n.as_str(), v))
    }

    pub(crate) fn is_walker(&self, c: ColliderHandle) -> bool {
        // (told by a mark on the limbs of whoever is limp, of whom there may be hundreds)
        let limp = self.physics.colliders.get(c).is_some_and(|c| c.user_data & ragdoll::LIMP != 0);
        limp || self.walkers.iter().any(|w| w.collider == c || w.limbs.contains(&c))
    }

    pub fn set_player_model(&mut self, mesh: usize) {
        self.set_walker_model("player", mesh);
    }

    pub fn place_player_model(&mut self, at: Mat4) {
        self.place_walker_model("player", at);
    }

    pub fn walker_motion(&self, name: &str) -> Option<Motion> {
        let w = self.walker(name)?;
        Some(Motion { facing: w.facing, speed: w.speed, velocity: w.velocity, grounded: w.grounded, feet: self.feet_of(w) })
    }

    pub fn player_motion(&self) -> Option<Motion> {
        self.walker_motion("player")
    }

    /// Where the thing of this name is, as `move_thing` would take it back: the origin of its mesh
    /// and how it is turned; for a walker its feet and the way it faces. None for the ground.
    pub fn thing_pose(&self, name: &str) -> Option<Pose> {
        let thing = Some(&self.things[self.thing_at(name)?]).filter(|t| t.look != Look::Ground)?;
        let body = &self.physics.bodies[thing.body];
        if let Some(w) = self.walkers.iter().find(|w| w.body == thing.body) {
            return Some(Pose::from_parts(body.translation() - Vec3::Y * MIDDLE, Quat::from_rotation_y(w.facing)));
        }
        // (a car or a bike is parked as what is moved by hand is, and a bike is drawn leaning in its body)
        if body.is_dynamic() || self.car(name).is_some() {
            return Some(*body.position());
        }
        let (_, turned, at) = thing.local.to_scale_rotation_translation();
        Some(*body.position() * Pose::from_parts(at, turned))
    }

    /// How a loose thing is moving: metres a second, and radians a second about each axis of the world.
    pub fn thing_motion(&self, name: &str) -> Option<(Vec3, Vec3)> {
        let body = &self.physics.bodies[self.things.iter().find(|t| t.name == name)?.body];
        body.is_dynamic().then(|| (body.linvel(), body.angvel()))
    }

    /// Set a loose thing moving so, whatever it weighs. Said each step it is flown or driven: what it meets
    /// still stops it, and `thing_motion` a step later tells by how much. (What it is told is before gravity.)
    pub fn set_thing_motion(&mut self, name: &str, going: Vec3, turning: Vec3) -> bool {
        let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return false };
        let body = &mut self.physics.bodies[body];
        if !body.is_dynamic() || !going.is_finite() || !turning.is_finite() {
            return false;
        }
        body.set_linvel(going, true);
        body.set_angvel(turning, true);
        true
    }

    /// Lay a loose thing to rest where it is, until something moves it. Things come to rest by themselves,
    /// but a long one that rocks on two or three points may tremble on for ever, and creep along as it does.
    pub fn rest_thing(&mut self, name: &str) -> bool {
        let Some(body) = self.things.iter().find(|t| t.name == name).map(|t| t.body) else { return false };
        let body = &mut self.physics.bodies[body];
        if !body.is_dynamic() {
            return false;
        }
        body.sleep();
        true
    }

    /// A walker in the air is borne up this step: they come down at `sinks` metres a second at the most, and
    /// are carried `along` at so many, as by a parachute or the way they were going when they jumped. Say it
    /// each step it lasts; on the ground it does nothing, and all else about how they move is as ever.
    pub fn bear_up(&mut self, name: &str, sinks: f32, along: Vec3) {
        let Some(w) = self.walkers.iter_mut().find(|w| w.name == name) else { return self.unknown("bear_up", name) };
        if sinks.is_finite() && along.is_finite() {
            w.borne = Some((sinks.max(0.0), along));
        }
    }

    /// Put the thing of this name somewhere else: the origin of its mesh goes to `to`, turned as
    /// `to` is; a walker's feet go there. A loose thing is left at rest. The ground stays put.
    pub fn move_thing(&mut self, name: &str, to: Pose) -> bool {
        self.leave_water(name);
        if self.tumbling(name).is_some() || self.rising(name).is_some() {
            self.end_tumble(name);
            self.release_walker(name);
        }
        self.take_from_hands(name);
        self.eject(name);
        let Some(thing) = self.things.iter_mut().find(|t| t.name == name && t.look != Look::Ground) else {
            return false;
        };
        let body = &mut self.physics.bodies[thing.body];
        if let Some(w) = self.walkers.iter_mut().find(|w| w.body == thing.body) {
            let middle = Pose::from_translation(to.translation + Vec3::Y * MIDDLE);
            let ahead = to.rotation * Vec3::Z;
            w.facing = ahead.x.atan2(ahead.z);
            body.set_position(middle, true);
            // it looks about from its collider, which otherwise follows only at the next step
            self.physics.colliders[w.collider].set_position(middle);
            (w.fall, w.speed, w.grounded, w.climbing) = (0.0, 0.0, false, None);
            w.pass = Default::default();
        } else if !body.is_fixed() {
            body.set_position(to, true);
            body.set_linvel(Vec3::ZERO, true);
            body.set_angvel(Vec3::ZERO, true);
        } else {
            let (_, turned, at) = thing.local.to_scale_rotation_translation();
            body.set_position(to * Pose::from_parts(at, turned).inverse(), true);
            // what else moves this frame must find it where it now is, not at the next step
            for &c in body.colliders() {
                let held = &mut self.physics.colliders[c];
                let on = held.position_wrt_parent().copied().unwrap_or_default();
                held.set_position(*body.position() * on);
            }
            if !thing.moved {
                thing.moved = true;
                self.still += 1;
            }
        }
        self.stand_ladder(name);
        true
    }

    /// Take the thing of this name out of the world, walkers included. The ground stays.
    pub fn remove_thing(&mut self, name: &str) -> bool {
        let Some(at) = self.things.iter().position(|t| t.name == name && t.look != Look::Ground) else {
            return false;
        };
        self.let_go(name);
        self.take_from_hands(name);
        // out of its car's seat or boot
        self.eject(name);
        // a car goes whole, by any of its parts
        if self.is_car(self.things[at].body) {
            self.remove_car(self.things[at].body);
            return true;
        }
        self.remove_boat(self.things[at].body);
        let thing = self.things.remove(at);
        if !thing.moved && self.physics.bodies[thing.body].is_fixed() {
            self.still += 1;
        }
        // its limbs go with its body
        self.walkers.retain(|w| w.body != thing.body);
        self.hinges.retain(|h| h.body != thing.body);
        self.physics.remove_body(thing.body);
        self.forget_sight(&thing.name);
        self.gone.insert(thing.name);
        true
    }

    /// Whether a key or button is down: `KeyE`, `ShiftLeft`, `ArrowUp`, `MouseLeft`, `PadSouth` ...
    /// The names are winit's `KeyCode`, and `Mouse` or `Pad` before the name of a button.
    pub fn held(&self, key: &str) -> bool {
        self.keys_down.contains(key) || self.keys_pressed.contains(key)
    }

    /// Whether it went down for this frame.
    pub fn pressed(&self, key: &str) -> bool {
        self.keys_pressed.contains(key)
    }

    /// Whether it was let go by this frame: `released("MouseLeft")` is a finger lifted, or the mouse's
    /// button, at the end of a tap or a drag.
    pub fn released(&self, key: &str) -> bool {
        self.keys_released.contains(key)
    }

    /// Shake the phone for so many milliseconds, as an answer to a touch. A computer has nothing to
    /// shake; a script counts them (`expect buzzes 1`). On Android the game's Cargo.toml must say
    /// `vibrates = true` under `[package.metadata.apk]`.
    pub fn buzz(&mut self, milliseconds: u32) {
        self.buzzes += 1;
        #[cfg(target_os = "android")]
        crate::android::buzz(milliseconds);
        let _ = milliseconds;
    }

    /// Whether the window has the focus: a game may pause when it does not. A script says with
    /// `focus off` and `focus on`.
    pub fn focused(&self) -> bool {
        !self.unfocused
    }

    /// The window gained or lost the focus. What was down is let go, as its release goes elsewhere.
    pub(crate) fn focus(&mut self, has: bool) {
        self.unfocused = !has;
        if !has {
            self.keys_down.clear();
            self.keys_dropped.clear();
            self.fingers.clear();
            self.pointer = None;
        }
    }

    /// Let go of every key and button, whatever is still held: each counts again when it is next
    /// pressed. For when a screen opens or shuts, so that nobody walks on by a key that was for it.
    pub fn release_keys(&mut self) {
        self.keys_dropped.append(&mut self.keys_down);
        self.keys_new.clear();
    }

    pub(crate) fn hold(&mut self, key: &str) {
        if self.keys_dropped.contains(key) {
            return;
        }
        if self.keys_down.insert(key.into()) {
            self.keys_new.insert(key.into());
        }
    }

    pub(crate) fn release(&mut self, key: &str) {
        self.keys_down.remove(key);
        self.keys_dropped.remove(key);
    }

    /// How far in from the left, top, right and bottom edges of [`screen`](World::screen), in its
    /// units, a phone's screen is cut into by its camera or its round corners: keep buttons and words
    /// out of those strips, and draw the picture behind them all the same. All zero on a PC and on a
    /// screen with nothing cut out of it; a script says `insets 80 0 0 0`, in pixels of its window.
    /// It changes as a phone is turned round, so ask at each step.
    pub fn insets(&self) -> [f32; 4] {
        let units = self.hud.screen / Vec2::new(self.window.0.max(1) as f32, self.window.1.max(1) as f32);
        let [left, top, right, bottom] = self.cutout.map(|pixels| pixels as f32);
        [left * units.x, top * units.y, right * units.x, bottom * units.y]
    }

    /// The window has this many pixels.
    pub(crate) fn resized(&mut self, width: u32, height: u32) {
        self.window = (width, height);
        self.hud.screen = screen_of(width, height);
    }

    /// Steps taken since the world began: for what must know whether it was asked at the last one.
    pub fn frame(&self) -> u64 {
        self.frame
    }

    /// The seconds since 1970, for the time of a saved game: a replay is told the same as the player
    /// was, where the system's own clock would not. A script starts at 0.
    pub fn clock(&self) -> u64 {
        self.clock.0 + (self.frame - self.clock.1) / 60
    }

    /// Put the clock right, if it is out by more than a second.
    pub(crate) fn set_clock(&mut self, now: u64) {
        if self.clock().abs_diff(now) > 1 {
            self.clock = (now, self.frame);
        }
    }

    /// Hold these and nothing else, as a line of a script does.
    pub(crate) fn hold_only(&mut self, keys: &[String]) {
        // (a finger a script has laid down stays down until it is lifted, and is the mouse's button)
        let finger = self.pointer.is_some();
        self.keys_down.retain(|k| keys.contains(k) || (finger && k == "MouseLeft"));
        self.keys_dropped.retain(|k| keys.contains(k));
        keys.iter().for_each(|k| self.hold(k));
    }

    /// Leave the game: the window closes, and a script steps no further.
    pub fn quit(&mut self) {
        self.quitting = true;
    }

    /// True for the one step after the player has asked to close the window: a game saves then.
    /// The window goes when that step ends.
    pub fn closing(&self) -> bool {
        self.closing
    }

    /// What the window's close button does.
    pub(crate) fn close(&mut self) {
        self.closing = true;
        self.step(&Input::default());
        self.quitting = true;
    }

    /// The left stick of a pad, right and up positive: no longer than 1, and zero at rest.
    pub fn left_stick(&self) -> Vec2 {
        self.sticks[0]
    }

    pub fn right_stick(&self) -> Vec2 {
        self.sticks[1]
    }

    /// Where the mouse pointer is, in the units of `screen`; none until it has been over the window.
    /// Its buttons are read with `held` and `pressed`.
    pub fn mouse(&self) -> Option<Vec2> {
        self.mouse
    }

    /// Where the fingers on a touch screen are, in the units of `screen`, the first laid down
    /// first. A finger laid on a bare screen is the mouse and its left button too, so that what is
    /// made for a mouse can be tapped; what takes two, to pan or pinch, looks here. A script says
    /// `touch 1 400 300` and `touch 1 off`.
    pub fn touches(&self) -> impl ExactSizeIterator<Item = Vec2> + '_ {
        self.fingers.iter().map(|f| f.1)
    }

    /// A finger came down or moved to `at`, or with none was lifted.
    // ponytail: a bug report replays the mouse only, so not a pinch
    pub(crate) fn touch(&mut self, id: u64, at: Option<Vec2>) {
        if self.fingers.is_empty() && at.is_some() {
            self.pointer = Some(id);
        }
        match at {
            Some(at) => match self.fingers.iter_mut().find(|f| f.0 == id) {
                Some(finger) => finger.1 = at,
                None => self.fingers.push((id, at)),
            },
            None => self.fingers.retain(|f| f.0 != id),
        }
        if self.pointer == Some(id) {
            match at {
                Some(at) => {
                    self.mouse = Some(at);
                    self.hold("MouseLeft");
                }
                None => {
                    self.release("MouseLeft");
                    self.pointer = None;
                }
            }
        }
    }

    /// The notches the wheel was turned for this step, away from you positive.
    pub fn wheel(&self) -> f32 {
        self.wheel
    }

    /// What is asked of the player and the camera this step: `input`, with the controls added.
    pub(crate) fn controlled(&self, mut input: Input) -> Input {
        let controls = &self.controls;
        if !controls.on {
            return Input::default();
        }
        let any = |keys: &[String]| keys.iter().any(|k| self.held(k));
        let axis = |plus, minus| any(plus) as i8 as f32 - any(minus) as i8 as f32;
        let [walk, look] = self.sticks;
        input.forward = (input.forward + axis(&controls.forward, &controls.back) + walk.y).clamp(-1.0, 1.0);
        input.right = (input.right + axis(&controls.right, &controls.left) + walk.x).clamp(-1.0, 1.0);
        input.run |= any(&controls.run);
        input.jump |= any(&controls.jump);
        input.dive |= any(&controls.dive);
        let speed = controls.look_speed / self.camera.zoom.max(1.0);
        input.turn += look.x * TURN * DT * speed;
        input.look += look.y * TILT * DT * speed * if controls.invert_stick_y { -1.0 } else { 1.0 };
        input
    }

    /// Let time pass, as in sleep or a long wait: the screen goes dark, the clock is turned to `hour`
    /// while it is, and the dark lifts, over `SKIP` frames. One skip at a time.
    pub fn skip_to(&mut self, hour: f32) {
        self.skip.get_or_insert((0, hour.rem_euclid(24.0)));
    }

    /// Whether such a skip is under way.
    pub fn skipping(&self) -> bool {
        self.skip.is_some()
    }

    /// A frame of the skip, drawn over all that the game drew.
    fn pass_time(&mut self) {
        let Some((frame, hour)) = self.skip else { return };
        let frame = frame + 1;
        if frame == SKIP / 2 {
            self.hour = self.hour.map(|_| hour);
        }
        self.skip = (frame < SKIP).then_some((frame, hour));
        let dark = (frame.min(SKIP - frame) as f32 / (SKIP / 3) as f32).min(1.0);
        let screen = self.screen();
        self.draw_rect(Vec2::ZERO, screen, [0.02, 0.02, 0.03, dark]);
    }

    /// Run `animate` after every frame.
    pub fn on_step(&mut self, animate: impl FnMut(&mut World) + 'static) {
        self.animators.push(Box::new(animate));
    }

    /// One frame of 1/60 s. The same inputs always give the same result.
    pub fn step(&mut self, input: &Input) {
        if let Some(mut recorder) = self.recorder.take() {
            recorder.before_step(self);
            self.recorder = Some(recorder);
        }
        let input = self.looked(*input);
        self.frame += 1;
        self.spare();
        // (built up a piece at a time, a mesh has room for up to twice what is in it)
        for mesh in self.meshes.iter_mut().skip(self.trimmed) {
            fit(&mut mesh.vertices);
            fit(&mut mesh.indices);
            mesh.pulled.fit();
        }
        self.stow_meshes(self.trimmed);
        self.restow();
        self.trimmed = self.meshes.len();
        self.watch_shapes();
        self.blow();
        self.carry_gusts();
        self.keys_pressed = std::mem::take(&mut self.keys_new);
        // (with nothing held, as mostly, none of this asks for memory)
        let held: BTreeSet<String> = self.keys_down.union(&self.keys_pressed).cloned().collect();
        self.keys_released = self.keys_were.difference(&held).cloned().collect();
        self.keys_were = held;
        self.wheel = std::mem::take(&mut self.wheel_new);
        self.hud.draws.clear();
        self.hud.clip = None;
        self.turn_widgets();
        if self.paused {
            // what was struck has been told, and is not struck again
            self.hits.clear();
            self.hush_water();
            self.hush_cars();
        } else {
            if let Some(hour) = &mut self.hour {
                if self.day_seconds > 0.0 {
                    *hour = (*hour + 24.0 * DT / self.day_seconds).rem_euclid(24.0);
                }
            }
            let input = self.controlled(input);
            // cleared before anything can add to them: a swung tool lands in `carry`
            self.hits.clear();
            self.pass_impacts();
            self.walk(&input);
            self.carry();
            self.work_stores();
            self.float();
            self.drive_cars(&input);
            self.work_boats(&input);
            self.limbs_over();
            self.physics.step();
            self.tumbles();
            self.limbs_go();
            self.keep_out_of_cars(false);
            self.show_limbs();
            self.keep_in_range();
            self.cars_after(&input);
            self.hang_cables();
            self.boats_after(&input);
            self.raise_camera();
            let eye = self.camera().0;
            self.about = Some([eye, self.walker("player").map_or(eye, |w| self.physics.bodies[w.body].translation())]);
            self.check_clips();
            self.find_hits();
            self.leave_wakes();
            self.blows();
            self.move_dents();
            self.draw_harm();
            self.wade();
            self.look_about();
        }
        let grass = self.grass.take().map(|grass| self.grown(grass));
        self.grass = grass;
        self.undergrowth = std::mem::take(&mut self.undergrowth).into_iter().map(|grass| self.grown(grass)).collect();
        let mut animators = std::mem::take(&mut self.animators);
        for animate in &mut animators {
            animate(self);
        }
        animators.append(&mut self.animators);
        self.animators = animators;
        // after the game has posed and placed them
        if !self.paused {
            // (an arm it has swung into a car since)
            self.keep_out_of_cars(true);
            self.ease_up();
            self.swing_loose();
            self.press_soft();
            self.fly();
            self.burn();
            self.pass_time();
        }
        self.sound_around();
        while let Some((name, what)) = self.told.pop_first() {
            self.mistake(format!("tell {name} {what}: the game does not ask for {name}"));
        }
        if let Some(mut recorder) = self.recorder.take() {
            recorder.after_step(self);
            self.recorder = Some(recorder);
        }
    }

    /// `input` with what the mouse's movement asks of the camera: nothing while the pointer is free,
    /// and as much less as the view is zoomed, so that a sight is as steady under the hand.
    pub(crate) fn looked(&mut self, mut input: Input) -> Input {
        let drag = std::mem::take(&mut self.drag_new);
        if !self.free_mouse {
            let speed = 0.0025 * self.controls.look_speed / self.camera.zoom.max(1.0);
            input.turn += drag.x * speed;
            input.look -= drag.y * speed;
        }
        input
    }

    /// The loose things struck in the last frame, and what thrown ones struck.
    pub fn hits(&self) -> &[Hit] {
        &self.hits
    }

    fn find_hits(&mut self) {
        let mut pressed = HashMap::new();
        for pair in self.physics.contact_pairs() {
            let push = pair.total_impulse_magnitude();
            if push <= 0.0 {
                continue;
            }
            let key = (pair.collider1, pair.collider2);
            let jump = push - self.pressed.get(&key).copied().unwrap_or(0.0);
            pressed.insert(key, push);
            let pairs = [(pair.collider1, pair.collider2), (pair.collider2, pair.collider1)];
            let loose = pairs.into_iter().find_map(|(c, other)| {
                let collider = &self.physics.colliders[c];
                let body = &self.physics.bodies[collider.parent()?];
                body.is_dynamic().then_some((collider, body, other))
            });
            // what a thrown thing strikes is told by `blows`
            let thrown = |c: &Collider| c.parent().is_some_and(|b| self.flies(b));
            let Some((collider, body, other)) = loose.filter(|&(c, ..)| !thrown(c)) else { continue };
            // nor one off their feet, whom `Tumble::struck` tells of
            if [collider.parent(), self.physics.colliders[other].parent()].into_iter().flatten().any(|b| self.tumbles_as(b)) {
                continue;
            }
            let (at, speed) = (body.translation(), jump / body.mass());
            if speed <= HIT_SPEED {
                continue;
            }
            // one blow for a thing, however many it touches at once
            let into = self.names[self.physics.colliders[other].user_data as usize].clone();
            match self.hits.iter_mut().find(|h| h.at == at) {
                Some(hit) if speed > hit.speed => (hit.speed, hit.into) = (speed, into),
                Some(_) => {}
                None => {
                    let name = self.names[collider.user_data as usize].clone();
                    let (way, mass) = (body.linvel(), body.mass());
                    self.hits.push(Hit { name, into, at, speed, way, mass, by: None });
                }
            }
        }
        self.pressed = pressed;
    }

    /// Grass with the patches it is to have round the player now, or round an eye that is set elsewhere.
    fn grown(&self, mut grass: Grass) -> Grass {
        let set = match &self.eye {
            Some(Eye::Fixed(from, _)) => Some(*from),
            Some(Eye::At(name, ..)) => self.middle_of(name),
            None => self.camera.fixed.map(|(from, _)| from),
        };
        let Some(at) = set.or_else(|| self.player_motion().map(|m| m.feet)) else { return grass };
        let (cx, cz) = ((at.x / grass.cell).floor() as i32, (at.z / grass.cell).floor() as i32);
        let r = grass.radius;
        grass.patches.retain(|&(x, z), _| (x - cx).abs() <= r && (z - cz).abs() <= r);
        for z in cz - r..=cz + r {
            for x in cx - r..=cx + r {
                if !grass.patches.contains_key(&(x, z)) {
                    let mut tufts = (grass.place)(self, x, z);
                    tufts.retain(|at| !self.road_near(at.w_axis.x, at.w_axis.z, 0.15));
                    grass.patches.insert((x, z), tufts);
                }
            }
        }
        grass
    }

    fn walk(&mut self, input: &Input) {
        let camera = &mut self.camera;
        camera.yaw -= input.turn;
        camera.pitch = (camera.pitch + input.look).clamp(-1.2, 0.6);
        let forward = Vec3::new(camera.yaw.sin(), 0.0, camera.yaw.cos());
        let right = Vec3::new(-forward.z, 0.0, forward.x);
        // known before anybody moves: others make way for it
        let asked = forward * input.forward + right * input.right;
        let player = self.walker("player").filter(|w| !w.held);
        self.wish = player.map_or(Vec3::ZERO, |w| w.steer.go + asked);
        for i in 0..self.walkers.len() {
            let w = &mut self.walkers[i];
            if w.held {
                continue;
            }
            let mut order = w.steer;
            w.steer.jump = false;
            if w.name == "player" {
                order.go += asked;
                order.run |= input.run;
                order.jump |= input.jump;
                order.dive |= input.dive;
            }
            let order = self.pass_by(i, order);
            self.advance(i, order);
        }
    }

    /// How high the middle of a walker is when they rest on the ground at `x`, `z`, coming down to
    /// it from `from`: the lower end of the capsule is over all of it, over an edge too.
    fn resting(&self, x: f32, z: f32, from: f32) -> f32 {
        let ground = |_: ColliderHandle, c: &Collider| Some(c.user_data as usize) == self.ground;
        let filter = QueryFilter::default().predicate(&ground);
        let queries = self.physics.query_pipeline_with_filter(filter);
        let options = ShapeCastOptions { max_time_of_impact: 8.0, stop_at_penetration: false, ..Default::default() };
        let start = Vec3::new(x, from + 2.0, z);
        queries
            .cast_shape(&Pose::from_translation(start), -Vec3::Y, &Ball::new(CLEAR), options)
            .map_or(from, |(_, hit)| start.y - hit.time_of_impact + 0.6)
    }

    /// Whether there is something to stand on under the middle of a walker, their feet at `feet`,
    /// no further than `below` them.
    fn footed(&self, body: RigidBodyHandle, feet: Vec3, below: f32) -> bool {
        let filter = QueryFilter::default().exclude_rigid_body(body);
        let queries = self.physics.query_pipeline_with_filter(filter);
        let options = ShapeCastOptions { max_time_of_impact: 0.3 + below, ..Default::default() };
        let from = Pose::from_translation(feet + Vec3::Y * 0.4);
        queries.cast_shape(&from, -Vec3::Y, &Ball::new(0.1), options).is_some()
    }

    /// Take hold of a steep face, keep hold of it, or let go, before a walker moves. True if
    /// `jump` was spent in letting go.
    fn take_hold(&mut self, i: usize, wish: Vec3, jump: bool) -> bool {
        let w = &self.walkers[i];
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z).normalize_or_zero();
        let steep = |n: Vec3, from: f32| (from..=SHEER).contains(&n.y.clamp(-1.0, 1.0).acos().to_degrees());
        let face = |p: Vec3| self.normal_at(p.x, p.z);
        let height = |p: Vec3| self.height_at(p.x, p.z).unwrap_or(f32::MIN);
        let held = match w.climbing {
            None => {
                let body = self.physics.bodies[w.body].translation();
                // the point of the ground that a body resting on it is at
                let under = face(body);
                let at = body - Vec3::Y * 0.6 - under * CLEAR;
                // (or on a ledge that juts out over it)
                let ledge = if self.terrain.as_ref().is_some_and(|t| t.broken_at(body.x, body.z)) { 0.45 } else { 0.0 };
                let resting = body.y - height(body) < 0.6 + CLEAR / under.y.max(0.2) + 0.15 + ledge;
                // and a face that starts right in front, too steep to have been walked onto
                let (near, ahead) = (body + wish * 0.4, body + wish * 1.0);
                let rises = height(near) - height(at) > 0.2 && height(ahead) - height(at) > 0.6;
                let into = rises && wish.dot(-flat(face(ahead))) > 0.6;
                if w.loose.0 > 0.0 || w.fall > 0.0 || !resting {
                    None
                } else if steep(face(at), HANDS) {
                    Some(face(at))
                } else {
                    (w.grounded && into && steep(face(ahead), HANDS)).then(|| face(ahead))
                }
            }
            Some(n) => {
                let at = self.feet_of(w);
                let up = -flat(n);
                let mut under = face(at);
                // on the way up, the face the hands are on counts too
                let further = face(at + up * 0.6);
                if wish.dot(up) > 0.1 && further.y < under.y {
                    under = further;
                }
                let now = n.lerp(under, 1.0 - (-10.0 * DT).exp()).normalize();
                (!jump && steep(now, STANDS)).then_some(now)
            }
        };
        let w = &mut self.walkers[i];
        let let_go = w.climbing.filter(|_| jump);
        if let Some(n) = let_go {
            (w.loose, w.fall) = ((0.4, Vec3::new(n.x, 0.0, n.z) * 3.0), 1.5);
        }
        w.climbing = held;
        let_go.is_some()
    }

    /// What a walker is inside of, such as a body that fell or is held across them, or a thing put or
    /// swung to where they stand, and the step along the ground that eases them out of it. The
    /// controller holds fast one who is in anything, so these are not its business. With each that
    /// never moves, which way it is: they may walk any way but further into it.
    fn inside(&self, i: usize) -> (Vec<(ColliderHandle, Option<Vec3>)>, Vec3) {
        let w = &self.walkers[i];
        let me = &self.physics.colliders[w.collider];
        let (shape, pose) = (me.shape(), *me.position());
        let filter = QueryFilter::default().exclude_rigid_body(w.body).exclude_sensors();
        let queries = self.physics.query_pipeline_with_filter(filter);
        let dispatcher = self.physics.narrow_phase.query_dispatcher();
        let flat = |v: Vec3| Vec3::new(v.x, 0.0, v.z);
        let (mut found, mut out, mut deepest) = (Vec::new(), Vec3::ZERO, 0.0f32);
        for (c, other) in queries.intersect_shape(pose, shape) {
            // standing walkers are `beside`'s, and the ground is a floor
            if !other.is_enabled() || Some(other.user_data as usize) == self.ground || self.in_hands(other) || self.walkers.iter().any(|w| w.collider == c) {
                continue;
            }
            let pos12 = pose.inv_mul(other.position());
            let Some(touch) = dispatcher.contact(&pos12, shape, other.shape(), 0.0).ok().flatten() else { continue };
            let body = other.parent().map(|b| &self.physics.bodies[b]);
            let (depth, way) = (-touch.dist, pose.rotation * touch.normal1);
            let side = flat(way).normalize_or_zero();
            // a door is a wall once it is locked, or as far as it turns the way they push it
            let stands = other.parent().and_then(|b| self.hinges.iter().find(|h| h.body == b)).is_some_and(|hinge| {
                let leaf = &self.physics.bodies[hinge.body];
                let angle = turned(hinge.shut, *leaf.rotation());
                let push = (pose.transform_point(touch.point1) - leaf.translation()).cross(way).y;
                !leaf.is_dynamic() || if push > 0.0 { angle > hinge.range[1] - 0.02 } else { angle < hinge.range[0] + 0.02 }
            });
            match body.filter(|_| !stands) {
                // a loose thing leans into them a little: it is what gives way, so they are not moved
                Some(body) if body.is_dynamic() => {
                    if depth > CLIP_DEPTH {
                        found.push((c, None));
                    }
                }
                Some(body) if !body.is_fixed() => {
                    if depth > 1e-3 {
                        found.push((c, None));
                        // away from it, and from the middle of all of that body: astride two
                        // legs, the ways off the two cancel
                        let all = body.colliders().iter().filter_map(|&c| self.physics.colliders.get(c)).filter(|c| c.is_enabled());
                        let middle = all.fold(Aabb::new_invalid(), |all, c| all.merged(&c.compute_aabb())).center();
                        let clear = flat(pose.translation - middle).normalize_or(Vec3::X);
                        out += (clear * 0.5 - side) * depth;
                        deepest = deepest.max(depth);
                    }
                }
                // what is under their feet is a floor, and holds them up
                _ => {
                    if depth > CLIP_DEPTH && way.y.abs() < 0.7 {
                        found.push((c, Some(side)));
                        out -= side * depth;
                        deepest = deepest.max(depth);
                    }
                }
            }
        }
        (found, out.normalize_or_zero() * (EASE * DT).min(deepest))
    }

    /// The people right beside a walker, and what is left of a step along the ground with them there.
    /// To the controller they would be moving platforms, which carry along whoever is near, and it
    /// holds one who is in something by a hair fast, whichever way they go. So these are not its
    /// business, and here only the part of the step that goes into them is lost. Of each: which way
    /// they are and how far one may go that way.
    fn beside(&self, i: usize, step: Vec3) -> (Vec<(ColliderHandle, Vec3, f32)>, Vec3) {
        // a walker's shape is a capsule: the line through its middle, and how far it reaches from that
        let body = |w: &Walker| {
            let collider = &self.physics.colliders[w.collider];
            let capsule = collider.shape().as_capsule().filter(|_| collider.is_enabled())?;
            Some((capsule.segment.transformed(collider.position()), capsule.radius))
        };
        let on = |line: &Segment, at: SegmentPointLocation| {
            let [a, b] = at.barycentric_coordinates();
            line.a * a + line.b * b
        };
        let (mut near, mut left) = (Vec::new(), step);
        let Some((me, wide)) = body(&self.walkers[i]) else { return (near, left) };
        for (_, w) in self.walkers.iter().enumerate().filter(|(j, _)| *j != i) {
            let Some((other, width)) = body(w).filter(|(o, _)| o.a.distance(me.a) < 4.0) else { continue };
            let (from, to) = closest_points_segment_segment_with_locations(&Pose::IDENTITY, &me, &other);
            let between = on(&other, to) - on(&me, from);
            let gap = between.length() - wide - width;
            // not one underfoot
            if gap < BESIDE && between.y.abs() < 0.5 * between.length() {
                // each comes half of the way that is between them
                let side = Vec3::new(between.x, 0.0, between.z).normalize_or_zero();
                let room = ((gap - 0.01) * 0.5).max(0.0);
                left -= side * (left.dot(side) - room).max(0.0);
                // two who are in one another, as when one gets up under the other, come apart
                if gap < -CLIP_DEPTH {
                    left -= side * (EASE * DT).min(-gap * 0.5);
                }
                near.push((w.collider, side, room));
            }
        }
        // between two of them, past one may be into the other
        if near.iter().any(|(_, side, room)| left.dot(*side) > room + 1e-4) {
            left = Vec3::ZERO;
        }
        (near, left)
    }

    /// One frame of one walker's way.
    fn advance(&mut self, i: usize, order: Steer) {
        if self.swim(i, &order) || self.climb_ladder(i, &order) || self.get_over(i, &order) {
            return;
        }
        // (one who walks is stopped by the capsule alone: an elbow at the edge of an open door is no wall,
        // nor is one who takes aim with his nose to a wall put back from it)
        self.walkers[i].reels &= order.go == Vec3::ZERO || self.stopped(&self.walkers[i].name);
        let walls = if self.walkers[i].reels { self.walls(&self.walkers[i], 1.0) } else { Vec::new() };
        let clear = walls::keep_clear(&walls, Vec3::ZERO);
        let w = &mut self.walkers[i];
        let light = w.light;
        let still = order.go == Vec3::ZERO && !order.jump && w.speed < 0.01 && clear == Vec3::ZERO;
        if light && still && w.grounded && w.fall <= 0.0 && w.loose.0 <= 0.0 && w.stagger.0 >= w.stagger.1 && w.climbing.is_none() {
            // stood with nowhere to go: at most to turn
            if let Some(to) = order.face {
                turn(&mut w.facing, &mut w.turns, to);
            } else {
                w.turns = 0.0;
            }
            (w.velocity, w.speed) = (Vec3::ZERO, 0.0);
            return;
        }
        // water drags at whoever wades: under half their pace with it up to the chest
        let feet = self.physics.bodies[self.walkers[i].body].translation() - Vec3::Y * (0.9 + HOVER);
        let depth = self.water_depth(feet);
        let under = ((depth - 0.1) / 1.1).clamp(0.0, 1.0);
        let drag = 1.0 - 0.55 * under * under * (3.0 - 2.0 * under);
        let wish = Vec3::new(order.go.x, 0.0, order.go.z).clamp_length_max(1.0);
        let stopped = self.stopped(&self.walkers[i].name);
        let wish = if stopped { Vec3::ZERO } else { wish };
        let let_go = self.take_hold(i, wish, order.jump);
        let jump = order.jump && !let_go;
        // the round of a capsule can rest on an edge with nothing under the middle: one who is not
        // getting anywhere like that slides off it, rather than standing on air. One on the move
        // may be part way up a step, which is higher than what one standing still can be over
        let w = &self.walkers[i];
        let below = if wish == Vec3::ZERO { 0.25 } else { 0.4 };
        let slow = w.climbing.is_none() && w.fall <= 0.0 && w.speed < 0.3;
        let hanging = slow && !light && !self.footed(w.body, feet, below);
        let body = w.body;
        // on hands and feet: from hold to hold
        let climbed = match self.walkers[i].climbing {
            Some(lean) => Some(self.climb_on(i, lean, wish)),
            None => {
                // who gets off the face stands on its ledges, not in them
                if self.walkers[i].climb.take().is_some() {
                    let mut at = self.physics.bodies[body].translation();
                    at.y = at.y.max(self.resting(at.x, at.z, at.y));
                    self.physics.bodies[body].set_translation(at, true);
                }
                None
            }
        };

        let load = self.load(&self.walkers[i].name);
        let [walk, run, leap] = Self::laden(self.walkers[i].speeds, load.map(|l| l.1));
        // knocked, or pushed off a face: carried that way for a moment
        let borne = self.walkers[i].borne.take().filter(|_| !self.walkers[i].grounded);
        let push = match stopped {
            true => Vec3::ZERO,
            false => (if self.walkers[i].loose.0 > 0.0 { self.walkers[i].loose.1 } else { Vec3::ZERO }) + self.staggers(i) + borne.map_or(Vec3::ZERO, |b| b.1.with_y(0.0)),
        };
        let (beside, step) = self.beside(i, (wish * if order.run { run } else { walk } * drag + push) * DT);
        let (inside, ease) = self.inside(i);
        // at a face with nothing to hold, the round of a capsule pressed to it rides up it and the
        // controller calls that standing: with nothing under their middle there, it is not
        let sheer = climbed.is_none() && !light && self.sheer_beside(feet);
        let aloft = sheer && !self.footed(body, feet, 0.25);
        let w = &mut self.walkers[i];
        if w.loose.0 > 0.0 && !stopped {
            w.loose.0 -= DT;
        }
        if w.grounded && jump {
            w.fall = leap;
        }
        w.fall = if climbed.is_some() { 0.0 } else { w.fall - 9.81 * DT };
        if let Some((sinks, _)) = borne {
            // (slowed as cloth that fills slows them, not stopped dead)
            w.fall = w.fall.max((-sinks).min(w.fall + 45.0 * DT));
        }
        let mut controller = w.controller;
        if hanging {
            (controller.max_slope_climb_angle, controller.min_slope_slide_angle) = (0.0, 0.0);
            (controller.snap_to_ground, controller.autostep) = (None, None);
        }
        let desired = match climbed {
            Some(along) => {
                let steep = 89f32.to_radians();
                (controller.max_slope_climb_angle, controller.min_slope_slide_angle) = (steep, steep);
                (controller.snap_to_ground, controller.autostep) = (None, None);
                along
            }
            None => walls::keep_clear(&walls, step + ease) + Vec3::Y * w.fall * DT,
        };

        let shape = self.physics.colliders[w.collider].shared_shape().clone();
        // a hair inside the skin of the ground, rapier can hold one fast: cast from a hair over where
        // they rest, which the pull downward takes back in the same move
        let lift = Vec3::Y * if w.grounded && climbed.is_none() { 0.002 } else { 0.0 };
        let pose = Pose::from_translation(lift) * *self.physics.colliders[w.collider].position();
        let filter = QueryFilter::default().exclude_rigid_body(body);
        let mut hits = Vec::new();
        // what is in their own hands is moved with them, not met
        let own = load.map(|l| l.0);
        // one walking light on level ground is not cast against the terrain: its height says where the
        // ground is. (On a slope the round of the capsule would be in the hill: there it is cast.)
        let level = |g: &Terrain| {
            let rise = |x: f32, z: f32| g.height_at(feet.x + x, feet.z + z) - g.height_at(feet.x - x, feet.z - z);
            g.covers(feet.x, feet.z) && rise(0.4, 0.0).abs() < 0.12 && rise(0.0, 0.4).abs() < 0.12
        };
        // (one in the air comes down as anybody does: its height would put it back mid jump)
        let flat = light && w.grounded && climbed.is_none() && depth <= 0.0 && !jump && self.terrain.as_ref().is_some_and(level);
        let ground = self.ground.filter(|_| climbed.is_some() || flat);
        let others = |c: ColliderHandle, collider: &Collider| {
            // one on hands and feet is held to the face by them, and not turned aside by its knobs
            (ground.is_none() || Some(collider.user_data as usize) != ground)
                && beside.iter().all(|(other, ..)| *other != c)
                && inside.iter().all(|(other, _)| *other != c)
                && (own.is_none() || collider.parent() != own)
                && !car::keep::is_giving(collider)
        };
        let queries = self.physics.query_pipeline_with_filter(filter.predicate(&others));
        // (only wading: on dry ground the lift is left in, or a step up onto a floor is missed)
        let asked = if depth > 0.0 { desired - lift } else { desired };
        // whoever lies in the way is stepped over, as a stair is
        let reach = shape.compute_aabb(&pose).loosened(0.3);
        if let Some(step) = &mut controller.autostep {
            step.include_dynamic_bodies = queries.intersect_aabb_conservative(reach).any(|(_, c)| car::keep::is_lying(c));
        }
        let mut moved = controller.move_shape(DT, &queries, shape.as_ref(), &pose, asked, |hit| hits.push(hit));
        moved.translation += lift;
        if flat && let Some(ground) = self.terrain.as_ref() {
            let from = self.physics.bodies[body].translation();
            moved.translation.y = ground.height_at(from.x + moved.translation.x, from.z + moved.translation.z) + 0.9 + HOVER - from.y;
            moved.grounded = true;
        }
        // what never moves is not gone any further into
        for side in inside.iter().filter_map(|(_, side)| *side) {
            let into = moved.translation.dot(side).max(0.0);
            moved.translation -= side * into;
        }
        // what turned them aside, a wall or an edge, may have turned them into somebody
        for (_, side, room) in &beside {
            let into = moved.translation.dot(*side);
            if into > room + 1e-4 {
                let part = room / into;
                (moved.translation.x, moved.translation.z) = (moved.translation.x * part, moved.translation.z * part);
            }
        }
        let mut queries = self.physics.broad_phase.as_query_pipeline_mut(
            self.physics.narrow_phase.query_dispatcher(),
            &mut self.physics.bodies,
            &mut self.physics.colliders,
            filter,
        );
        // It shoves every loose body within reach, moving or not. One who stands still does not shove
        // a door away: it stops against them, so its swing is put back.
        let hinges = if wish == Vec3::ZERO { self.hinges.as_slice() } else { &[] };
        let swinging: Vec<_> = hinges.iter().map(|h| (h.body, queries.bodies[h.body].angvel())).collect();
        // (one who lies there is nudged by their feet, and no harder than legs are)
        let around = queries.as_ref();
        let near = around.intersect_aabb_conservative(reach).filter_map(|(_, c)| c.parent());
        let limp = near.map(|b| (b, &queries.bodies[b])).filter(|(_, b)| b.user_data & ragdoll::LIMP != 0);
        let limp: Vec<_> = limp.map(|(b, limb)| (b, limb.linvel(), limb.angvel())).collect();
        controller.solve_character_collision_impulses(DT, &mut queries, shape.as_ref(), 70.0, &hits);
        for (limb, went, turned) in limp {
            let limb = &mut queries.bodies[limb];
            let kept = (NUDGE * DT / (limb.mass() * limb.linvel().distance(went)).max(1e-6)).min(1.0);
            limb.set_linvel(went.lerp(limb.linvel(), kept), false);
            limb.set_angvel(turned.lerp(limb.angvel(), kept), false);
        }
        for (body, spin) in swinging {
            queries.bodies[body].set_angvel(spin, false);
        }

        // and they go no higher there than they were, or than the ground under them
        if let Some(ground) = self.terrain.as_ref().filter(|_| sheer && w.fall <= 0.0) {
            let from = self.physics.bodies[body].translation();
            let under = ground.height_at(from.x + moved.translation.x, from.z + moved.translation.z) + 0.9 + HOVER;
            moved.translation.y = moved.translation.y.min(under.max(from.y) - from.y);
        }
        // (one wedged, who cannot slide down at all, stands where they are)
        w.grounded = climbed.is_some() || (!aloft && moved.grounded && (!hanging || moved.translation.y > -1e-4));
        if w.grounded && w.fall < 0.0 {
            w.fall = 0.0;
        }
        // a head that meets something stops rising, and does not hang there
        if w.fall > 0.0 && moved.translation.y < desired.y - 0.001 {
            w.fall = 0.0;
        }
        let from = self.physics.bodies[body].translation();
        let (mut next, mut went) = (from + moved.translation, moved.translation);
        if let Some(ground) = self.terrain.as_ref().filter(|g| g.covers(from.x, from.z)) {
            // the ground's edge is a wall, a walker's width in
            let edge = (ground.half() - 0.3).max(0.0);
            let (x, z) = (next.x.clamp(-edge, edge), next.z.clamp(-edge, edge));
            if (x, z) != (next.x, next.z) {
                (next.x, next.z) = (x, z);
                went = next - from;
            }
            // the controller's snap downward can slip through the ground mesh and there is no coming
            // back up: the ground is a height, so nobody's feet go under it
            let floor = ground.height_at(next.x, next.z);
            if climbed.is_none() && next.y < floor + 0.9 - CLIP_DEPTH {
                next.y = floor + 0.9 + HOVER;
            }
        }
        // (put clear of a wall they lean into, they do not walk)
        let walked = went - clear * if climbed.is_none() { 1.0 } else { 0.0 };
        w.velocity = Vec3::new(walked.x, 0.0, walked.z) / DT;
        w.speed = w.velocity.length();
        // a climber faces into the face; others the way they are told, or are going
        let going = (wish.length_squared() > 0.01).then(|| wish.x.atan2(wish.z));
        if let Some(to) = w.climbing.map(|n| w.climb.map_or(n, |c| c.out)).map(|n| (-n.x).atan2(-n.z)).or(order.face).or(going) {
            turn(&mut w.facing, &mut w.turns, to);
        } else {
            w.turns = 0.0;
        }
        self.physics.bodies[body].set_next_kinematic_translation(next);
    }

    /// Whether ground too steep to hold on to stands within reach of the body of one with these feet.
    fn sheer_beside(&self, feet: Vec3) -> bool {
        let Some(ground) = &self.terrain else { return false };
        (0..8).any(|k| {
            let (s, c) = (k as f32 * std::f32::consts::FRAC_PI_4).sin_cos();
            // (of the hillside: a ledge of its rock is no face)
            let [near, far] = [0.45, 0.65].map(|r| ground.lie_at(feet.x + s * r, feet.z + c * r));
            (far - near) / 0.2 > SHEER.to_radians().tan()
        })
    }

    /// Metres that the walker or thing of this name was, at the last step, into whatever else is solid,
    /// the ground aside: a clip is more than 3 cm of it for more than a frame or two.
    pub fn how_far_in(&self, name: &str) -> f32 {
        let Some(me) = self.names.iter().position(|n| n == name) else { return 0.0 };
        // (what has been taken away since is in its pairs until the next step)
        let whose = |c: ColliderHandle| self.physics.colliders.get(c).map(|c| c.user_data as usize);
        let mine = self.physics.contact_pairs().filter(|pair| {
            let both = [whose(pair.collider1), whose(pair.collider2)];
            both.contains(&Some(me)) && !both.contains(&None) && !(self.ground.is_some() && both.contains(&self.ground))
        });
        mine.map(depth_of).fold(0.0, f32::max)
    }

    /// Whether these two are somebody on hands and feet and the face they are held to, whose ledges
    /// and knobs are among their limbs.
    fn hugs(&self, a: ColliderHandle, b: ColliderHandle) -> bool {
        let ground = |c: ColliderHandle| Some(self.physics.colliders[c].user_data as usize) == self.ground;
        let on_it = |c: ColliderHandle| self.walkers.iter().any(|w| w.climbing.is_some() && (w.collider == c || w.limbs.contains(&c)));
        ground(a) && on_it(b) || ground(b) && on_it(a)
    }

    fn check_clips(&mut self) {
        let mut now: BTreeMap<(usize, usize), f32> = BTreeMap::new();
        let mut note = |a: usize, b: usize, depth: f32| {
            let worst = now.entry((a.min(b), a.max(b))).or_insert(0.0);
            *worst = worst.max(depth);
        };
        for pair in self.physics.contact_pairs() {
            let depth = depth_of(pair);
            let one = |c: ColliderHandle| self.physics.colliders[c].user_data;
            // (the limbs of one who is limp lie on one another as flesh does)
            let own = one(pair.collider1) == one(pair.collider2) && one(pair.collider1) & ragdoll::LIMP != 0;
            if depth > CLIP_DEPTH && !own && !self.holds(pair.collider1, pair.collider2) && !self.climbs(pair.collider1, pair.collider2) && !self.hugs(pair.collider1, pair.collider2) {
                let a = self.physics.colliders[pair.collider1].user_data as usize;
                let b = self.physics.colliders[pair.collider2].user_data as usize;
                note(a, b, depth);
            }
        }
        // The ground is a skin with no inside, so what is wholly under it touches nothing.
        if let (Some(ground), Some(terrain)) = (self.ground, &self.terrain) {
            for (handle, body) in self.physics.bodies.iter().filter(|(_, body)| !body.is_fixed()) {
                // (a thing that has gone over is not where its feet were)
                let over = (body.position().rotation * Vec3::Y).y < 0.7;
                let p = if over || self.tumbles_as(handle) { body.center_of_mass() } else { body.translation() };
                let under = terrain.height_at(p.x, p.z) - p.y;
                if under > CLIP_DEPTH && terrain.covers(p.x, p.z) {
                    for &c in body.colliders() {
                        let id = self.physics.colliders[c].user_data as usize;
                        // (one buried is meant to be there; and one who is limp is looked at limb by limb)
                        let whole = body.user_data & ragdoll::LIMP == 0 && self.limp(self.name(id)).is_some();
                        if !whole && !self.allowed("sunk", self.name(id)) {
                            note(ground, id, under);
                        }
                    }
                }
            }
        }
        self.overlapping.retain(|pair, _| now.contains_key(pair));
        for (pair, depth) in now {
            let frames = self.overlapping.entry(pair).or_insert(0);
            *frames += 1;
            if *frames >= CLIP_FRAMES {
                let worst = self.clips.entry(pair).or_insert(0.0);
                *worst = worst.max(depth);
            }
        }
    }

    /// How far a place is from the camera, as near as a sight brings it, or from the player if that is less:
    /// as they were in this step, for the camera's own place is not found for nothing. 0 before the first.
    pub(crate) fn how_far(&self, at: Vec3) -> f32 {
        self.about.map_or(0.0, |[eye, player]| (eye.distance(at) / self.camera.zoom.max(1.0)).min(player.distance(at)))
    }

    /// Whether one who stands there is too far from the camera and from the player for anybody to see an
    /// arm that goes a little into its own side, or a boot a little into the ground. A pose is let be then:
    /// putting that right is most of the work of posing somebody, and a world has far more people in it than
    /// are ever near. They are put right again by the time they are come to.
    pub(crate) fn far_off(&self, at: Vec3) -> bool {
        self.how_far(at) > crate::loose::FAR
    }

    /// What the camera looks at, as it follows the player.
    fn camera_target(&self) -> Option<Vec3> {
        let player = self.walker("player")?;
        // at the wheel it is the car that is followed, from over its roof
        if let Some(car) = self.riding("player").and_then(|c| self.car(c)) {
            return Some(car.at.translation + Vec3::Y * (self.camera.height + 0.7));
        }
        if let Some(boat) = self.in_boat("player").and_then(|b| self.boat(b)) {
            return Some(boat.at.translation + Vec3::Y * (self.camera.height + 1.0));
        }
        Some(self.physics.bodies[player.body].translation() + Vec3::Y * (self.camera.height + player.water.eye))
    }

    /// How far a camera can go that way from `from`, up to `far`: walls, hills and doors stop it;
    /// loose things do not, or it would jump about.
    fn clear_behind(&self, from: Vec3, way: Vec3, far: f32) -> f32 {
        let stops = |_: ColliderHandle, c: &Collider| {
            !c.collision_groups().memberships.contains(UNSEEN)
                && c.parent().is_none_or(|b| self.physics.bodies[b].is_fixed() || self.hinges.iter().any(|h| h.body == b))
        };
        let filter = QueryFilter::default().predicate(&stops);
        let queries = self.physics.query_pipeline_with_filter(filter);
        let options = ShapeCastOptions { max_time_of_impact: far, stop_at_penetration: false, ..Default::default() };
        queries
            .cast_shape(&Pose::from_translation(from), way, &Ball::new(CAMERA_RADIUS), options)
            .map_or(far, |(_, hit)| hit.time_of_impact)
    }

    /// With no room behind, as with one's back to a wall, the camera rises and looks down. Not while
    /// it is over a shoulder to aim: raised, it could not be aimed level.
    fn raise_camera(&mut self) {
        let Some(target) = self.camera_target() else { return };
        let (yaw, pitch) = (self.camera.yaw, self.camera.pitch);
        let back = -Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
        let far = self.camera.distance.max(0.01);
        let crowded = ((far.min(1.5) - self.clear_behind(target, back, far)) / 1.1).clamp(0.0, 1.0);
        let want = if self.camera.aside == 0.0 { crowded } else { 0.0 };
        self.lift += (want - self.lift) * (1.0 - (-8.0 * DT).exp());
    }

    /// Where the camera is and what it looks at.
    pub(crate) fn camera(&self) -> (Vec3, Vec3) {
        match &self.eye {
            Some(Eye::Fixed(eye, target)) => return (*eye, *target),
            Some(Eye::At(name, yaw, pitch, far)) => {
                if let Some(target) = self.middle_of(name) {
                    let look = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
                    return (target - look * *far, target);
                }
            }
            None => {}
        }
        let ((eye, target), by) = (self.games_camera(), self.nudged());
        (eye + by, target + by * 0.5)
    }

    /// The same as the game has it, whatever a script has placed.
    fn games_camera(&self) -> (Vec3, Vec3) {
        self.camera.fixed.unwrap_or_else(|| self.following())
    }

    /// Where the camera is and what it looks at as it follows the player, whatever `camera.fixed` says: for a game
    /// that takes the camera over to bring it from there, and back, with no jump.
    pub fn following(&self) -> (Vec3, Vec3) {
        let camera = self.camera;
        let Some(target) = self.camera_target() else {
            return (Vec3::new(0.0, 4.0, -8.0), Vec3::ZERO);
        };
        let (yaw, pitch) = (camera.yaw, camera.pitch + (camera.pitch.min(-1.45) - camera.pitch) * self.lift);
        let look = Vec3::new(yaw.sin() * pitch.cos(), pitch.sin(), yaw.cos() * pitch.cos());
        // over the shoulder, but not through a wall that is at it
        let right = Vec3::new(-yaw.cos(), 0.0, yaw.sin()) * camera.aside.signum();
        let target = if camera.aside == 0.0 { target } else { target + right * self.clear_behind(target, right, camera.aside.abs()) };
        // a car is seen from further off
        let far = camera.distance.max(if self.riding("player").is_some() { 7.0 } else { 0.01 });
        let mut eye = target - look * self.clear_behind(target, -look, far);
        if let Some(level) = self.water_at(eye.x, eye.z) {
            eye.y = crate::under::same_side(eye.y, target.y, level, far);
        }
        if let Some(ground) = self.height_at(eye.x, eye.z) {
            eye.y = eye.y.max(ground + 0.3);
        }
        (eye, target)
    }

    /// Where a place in the world is on the screen the game writes on (see `screen`), for a label or a
    /// pointer over it; none behind the eye. It may be off the screen's edge.
    pub fn to_screen(&self, at: Vec3) -> Option<Vec2> {
        let screen = self.hud.screen;
        let clip = crate::render::view_of(self, screen.x / screen.y) * at.extend(1.0);
        (clip.w > 0.0).then(|| (Vec2::new(clip.x, -clip.y) / clip.w * 0.5 + 0.5) * screen)
    }

    /// The line of sight through a place on that screen, as under the pointer or a finger: where it
    /// starts and the way it goes, a unit long. What is `t` along it is at `start + way * t`. With
    /// `camera.ortho` every such line goes the way the camera looks.
    pub fn screen_ray(&self, at: Vec2) -> (Vec3, Vec3) {
        let screen = self.hud.screen;
        let back = crate::render::view_of(self, screen.x / screen.y).inverse();
        let ndc = (at / screen * 2.0 - 1.0) * Vec2::new(1.0, -1.0);
        let (near, far) = (back.project_point3(ndc.extend(0.0)), back.project_point3(ndc.extend(1.0)));
        (near, (far - near).normalize_or(Vec3::Z))
    }

    /// Where the game's camera is and the way it looks, a unit long: what is at the middle of the
    /// screen is along this. A shot is aimed by it.
    pub fn aim(&self) -> (Vec3, Vec3) {
        let (eye, target) = self.games_camera();
        (eye, (target - eye).normalize_or(Vec3::Z))
    }

    /// Turn the game's camera to have a point in the middle of the screen, as far up and down as it
    /// goes.
    pub fn aim_at(&mut self, at: Vec3) {
        // the camera moves as it turns, so go by turns towards it
        for _ in 0..16 {
            let want = (at - self.games_camera().0).normalize_or(Vec3::Z);
            self.camera.yaw = want.x.atan2(want.z);
            self.camera.pitch = want.y.asin().clamp(-1.2, 0.6);
        }
    }

    /// The point a script's camera looks at for a walker or a thing: the chest, or where it is drawn.
    pub(crate) fn middle_of(&self, name: &str) -> Option<Vec3> {
        if let Some((who, part)) = name.split_once('.') {
            return self.part_middle(who, part);
        }
        let found = self.things.iter().position(|t| t.name == name)?;
        match self.walker(name) {
            Some(w) => Some(self.physics.bodies[w.body].translation() + Vec3::Y * 0.3),
            None => Some(model_of(self, found).w_axis.truncate()),
        }
    }

    /// Where the middle of a part of a skinned body now is, as of `farmer0` its `LeftHand`.
    fn part_middle(&self, who: &str, part: &str) -> Option<Vec3> {
        let found = self.things.iter().position(|t| t.name == who)?;
        let thing = &self.things[found];
        let part = self.meshes.head(thing.mesh).parts.iter().find(|p| p.name == part)?;
        let by = model_of(self, found) * *thing.bones.get(part.bone)?;
        Some(by.transform_point3((part.a + part.b) * 0.5))
    }

    /// A value a script can print or expect: `x`, `grounded`, `clips`, `barrel0.z`, `anna.facing`
    /// (degrees), `door.swung` (degrees from shut), `door.there` (0 once removed), `heard.knock` (times played), `wind` (how hard it blows on plants, 0 to 1), `loop.wind`
    /// (volume now), `ragdolls` (how many the physics moves limb by limb) and `anna.ragdoll` (see `limp_value`), `anna.seen` (1 where the side whose view is drawn sees her), `camera.yaw`, `camera.pitch` (degrees), `paused`, `fullscreen`, `splashes` (in water),
    /// `bubbles` (bursts of them made), `camera.depth` (metres the camera is under water), `anna.under` (1 with her mouth under), `anna.depth` (of water over her feet),
    /// `anna.trunk_in` (metres her head or trunk is in a wall), `anna.in.ben`, `anna.Hand.in.ben` and `anna.Hand.off.ben` (metres one skin is in or off another, see skins.rs), `anna.through.ben` (what is left of that once both have given) and `anna.pressed` (metres, where that is deepest, see soft.rs), `walls.relief` (degrees the relief on a thing or batch leans) ...
    pub(crate) fn value(&self, name: &str) -> Option<f32> {
        let timed = || self.timed.iter().find(|t| t.0 == name).map(|t| t.1);
        self.engine_value(name).or_else(timed).or_else(|| self.reports.get(name).copied())
    }

    fn engine_value(&self, name: &str) -> Option<f32> {
        if let Some(sound) = name.strip_prefix("heard.") {
            return self.sounds.known.get(sound).map(|s| s.played as f32);
        }
        if let Some(sound) = name.strip_prefix("loop.") {
            return self.loop_volume(sound);
        }
        if let Some(sound) = name.strip_prefix("pitch.") {
            return self.pitch(sound);
        }
        if let Some(setting) = name.strip_prefix("quality.") {
            return crate::quality::of(self).value(setting);
        }
        if let Some(value) = name.strip_prefix("grade.").and_then(|setting| self.grade.value(setting)) {
            return Some(value);
        }
        match name {
            "frame" => return Some(self.frame as f32),
            "ragdolls" => return Some(self.limp_now() as f32),
            "dents" => return Some(self.hands.dents.len() as f32),
            "camera.zoom" => return Some(self.camera.zoom),
            "camera.roll" => return Some(self.camera.roll),
            "marks" | "holes" | "cracks" | "patches" | "broken" => return self.harm_count(name).map(|n| n as f32),
            "hour" => return self.hour,
            "wind" => return Some(self.blowing()),
            "loose_ms" => return Some(self.loose_took),
            "soft_ms" => return Some(self.yields.took),
            "clips" => return Some(self.clips.len() as f32),
            "quit" => return Some(self.quitting as u8 as f32),
            "free_mouse" => return Some(self.free_mouse as u8 as f32),
            "paused" => return Some(self.paused as u8 as f32),
            "focused" => return Some(self.focused() as u8 as f32),
            "fullscreen" => return Some(self.fullscreen as u8 as f32),
            "buzzes" => return Some(self.buzzes as f32),
            "splashes" => return self.water.as_ref().map(|w| w.splashed as f32),
            "bubbles" => return self.water.as_ref().map(|w| w.bubbles.made as f32),
            "camera.depth" => return Some(self.water_depth(self.camera().0)),
            "rain" => return Some(self.weather.rain),
            "overcast" => return Some(self.weather.overcast),
            "wet" => return Some(self.weather.wet),
            "snow" => return Some(self.weather.snow),
            "snowed" => return Some(self.weather.snowed),
            "flash" => return Some(self.weather.flash),
            "camera.yaw" => return Some(degrees(self.camera.yaw)),
            "camera.pitch" => return Some(self.camera.pitch.to_degrees()),
            _ => {}
        }
        let (thing, axis) = name.split_once('.').unwrap_or(("player", name));
        let found = self.things.iter().position(|t| t.name == thing);
        if let Some(value) = self.car_value(thing, axis).or_else(|| self.cable_value(thing, axis)).or_else(|| self.boat_value(thing, axis)) {
            return Some(value);
        }
        match axis {
            "relief" => return self.relief_value(thing),
            "holding" => return self.walker(thing).map(|w| self.holding(&w.name).is_some() as u8 as f32),
            "trunk_in" => return self.trunk_in_walls(thing),
            "held" => return found.map(|i| self.hands.holds_body(self.things[i].body) as u8 as f32),
            "open" => return self.opened(thing),
            "drops" => return self.sprays.iter().find(|s| s.name == thing).map(|s| s.live as f32),
            "locked" => return self.hinge(thing).map(|h| self.physics.bodies[h.body].is_kinematic() as u8 as f32),
            "kept" => return self.store(thing).map(|_| self.contents(thing).len() as f32),
            "stowed" => return found.map(|_| self.kept_in(thing).is_some() as u8 as f32),
            "struck" => return found.map(|_| *self.hands.struck.get(thing).unwrap_or(&0) as f32),
            "tilt" => {
                let body = &self.physics.bodies[self.things[found?].body];
                return Some((*body.rotation() * Vec3::Y).angle_between(Vec3::Y).to_degrees());
            }
            "ragdoll" | "bears" | "lain" | "strained" | "apart" | "asked" => return found.and_then(|_| self.limp_value(thing, axis)),
            "grounded" => return self.walker(thing).map(|w| w.grounded as u8 as f32),
            "facing" => return self.walker(thing).map(|w| degrees(w.facing)),
            "passing" => return self.walker(thing).map(|w| self.passing(&w.name).map_or(0.0, |p| p.how as u8 as f32 + 1.0)),
            "seen" => return found.and_then(|i| self.seen_value(i)),
            "climbing" => return self.walker(thing).map(|w| (w.climbing.is_some() || self.on_ladder(&w.name).is_some()) as u8 as f32),
            "vaulting" => return self.walker(thing).map(|w| w.vault.map_or(0.0, |v| v.how as u8 as f32 + 1.0)),
            "swimming" => return self.walker(thing).map(|w| self.swimming(&w.name).is_some() as u8 as f32),
            "under" => return self.walker(thing).map(|w| self.swimming(&w.name).is_some_and(|s| s.under) as u8 as f32),
            "depth" => return self.walker_motion(thing).map(|m| self.water_depth(m.feet)),
            "soak" => return found.map(|i| self.things[i].worn.soak),
            "line" => return found.map(|i| self.things[i].worn.line),
            "top" => return found.map(|i| self.things[i].worn.top),
            "legs" => return found.map(|i| self.things[i].worn.legs),
            "hair" => return found.filter(|&i| self.meshes.head(self.things[i].mesh).hair.is_some()).and_then(|i| self.hair_off(i)).map(|off| off.0),
            "tail" => return found.filter(|&i| self.meshes.head(self.things[i].mesh).tail.is_some()).map(|i| self.things[i].sway.tail()),
            "cloth" => return found.filter(|&i| self.meshes.head(self.things[i].mesh).cloth.iter().any(Option::is_some)).and_then(|i| self.swung_off(i, |hair| hair < 0.0).last().map(|off| off.length())),
            "trail" => return found.filter(|&i| self.meshes.head(self.things[i].mesh).hair.is_some()).and_then(|i| self.hair_off(i)).map(|off| off.1),
            // only with a name before it: a bare `pressed` is left for a game to report
            "pressed" if name.contains('.') => return found.map(|i| self.yields.deepest(i)),
            "swung" => return self.swung(thing).map(|(angle, _)| angle.to_degrees()),
            "there" => return found.map(|_| 1.0).or_else(|| self.gone.contains(thing).then_some(0.0)),
            _ => {}
        }
        let found = found?;
        if let Some(value) = self.skins_value(thing, axis) {
            return Some(value);
        }
        let body = &self.physics.bodies[self.things[found].body];
        // a fixed thing is where it is drawn: its body is at the origin until it is moved
        let p = if body.is_fixed() { model_of(self, found).w_axis.truncate() } else { body.translation() };
        match axis {
            "x" => Some(p.x),
            "y" => Some(p.y),
            "z" => Some(p.z),
            _ => None,
        }
    }

    /// A fingerprint of what a player would see and hear now, of all that has been played, and of
    /// what the game reports: two runs that agree here are taken to have done the same. What the
    /// game was made with is not in it (colours, pictures, meshes that have not been changed), nor
    /// is a camera a script has placed.
    pub(crate) fn fingerprint(&self) -> u64 {
        let mut print = Print::default();
        for thing in &self.things {
            print.text(&thing.name);
            let pose = self.physics.bodies[thing.body].position();
            print.floats(&pose.translation.to_array());
            print.floats(&pose.rotation.to_array());
            // where it is drawn from there, as what, and in which pose
            print.floats(&thing.local.to_cols_array());
            print.add(thing.mesh as u64);
            print.add(thing.look as u64);
            thing.bones.iter().for_each(|bone| print.floats(&bone.to_cols_array()));
            if thing.sway.on {
                thing.sway.numbers().for_each(|n| print.floats(&n));
            }
        }
        self.yields.numbers().for_each(|n| print.floats(n));
        for id in (0..self.meshes.len()).filter(|&id| self.meshes.head(id).revision > 0) {
            let passing = self.meshes.passing(id);
            let mesh = passing.as_ref().unwrap_or_else(|| &self.meshes[id]);
            bytemuck::cast_slice::<_, u32>(&mesh.vertices).iter().for_each(|&v| print.add(v as u64));
        }
        for batch in &self.batches {
            print.add(batch.instances.len() as u64);
            if self.batches_moved.contains(&batch.name) {
                batch.instances.iter().for_each(|at| print.floats(&at.to_cols_array()));
            }
        }
        self.scenery.print(&self.batches, self.grass.as_ref(), &mut print);
        self.walkers.iter().for_each(|w| print.floats(&[w.facing]));
        let (eye, target) = self.games_camera();
        print.floats(&eye.to_array());
        print.floats(&target.to_array());
        print.floats(&[self.camera.yaw, self.camera.pitch]);
        print.add(self.hour.map_or(u64::MAX, |hour| hour.to_bits() as u64));
        if self.darkness != 0.0 {
            print.floats(&[self.darkness]);
        }
        // only what there is of it, so that dry weather leaves the fingerprint as it was
        let wind = if self.weather.rain + self.weather.snow > 0.0 { self.weather.wind } else { Vec2::ZERO };
        let weather = crate::Weather { wind, ..self.weather };
        if weather != Default::default() {
            print.text(&format!("{weather:?}"));
        }
        self.harm_numbers().for_each(|n| print.floats(&n));
        for thing in self.things.iter().filter(|t| t.worn != Default::default()) {
            print.text(&format!("{} {:?}", thing.name, thing.worn));
        }
        for lamp in &self.lamps {
            for v in [lamp.at, Vec3::from_array(lamp.color), lamp.room[0], lamp.room[1]] {
                print.floats(&v.to_array());
            }
            print.floats(&[lamp.reach, lamp.sky]);
        }
        for (name, &value) in &self.reports {
            print.text(name);
            print.floats(&[value]);
        }
        self.fog.print().for_each(|v| print.add(v));
        self.hud.print(&mut print);
        self.sounds.print(&mut print);
        for flag in [self.paused, self.fullscreen, self.free_mouse, self.quitting] {
            print.add(flag as u64);
        }
        print.value()
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::FRAC_PI_2;

    use rapier3d::glamx::Quat;

    use super::*;
    use crate::run_script;

    #[test]
    fn a_place_on_the_screen_and_a_place_in_the_world_are_each_found_from_the_other() {
        let mut world = World::new();
        world.camera.fixed = Some((Vec3::new(3.0, 2.0, 10.0), Vec3::new(3.0, 2.0, 0.0)));
        for ortho in [None, Some(720.0), Some(9.0)] {
            world.camera.ortho = ortho;
            for at in [Vec2::new(640.0, 360.0), Vec2::new(100.0, 50.0), Vec2::new(1200.0, 700.0)] {
                let (from, way) = world.screen_ray(at);
                let back = world.to_screen(from + way * 7.0).expect("in front of the eye");
                assert!((back - at).length() < 0.05, "{ortho:?}: {at} came back as {back}");
                // with no perspective every line of sight goes the camera's way, a unit of the world a unit of the screen
                if ortho == Some(720.0) {
                    assert!((way + Vec3::Z).length() < 1e-4, "{way}");
                    let there = Vec3::new(3.0 + at.x - 640.0, 2.0 + 360.0 - at.y, 0.0);
                    assert!((from + way * 10.0 - there).length() < 0.01, "{}", from + way * 10.0);
                }
            }
        }
        assert_eq!(world.to_screen(Vec3::new(3.0, 2.0, 5.0)), Some(Vec2::new(640.0, 360.0)));
        world.camera.ortho = None;
        assert_eq!(world.to_screen(Vec3::new(3.0, 2.0, 11.0)), None, "behind the eye");
    }

    #[test]
    fn a_camera_that_leans_sees_the_horizon_aslant_and_finds_places_on_it() {
        let mut world = World::new();
        // looking to -z, its right is +x
        world.camera.fixed = Some((Vec3::new(0.0, 2.0, 10.0), Vec3::new(0.0, 2.0, 0.0)));
        let middle = Vec2::new(640.0, 360.0);
        for ortho in [None, Some(9.0)] {
            (world.camera.ortho, world.camera.roll) = (ortho, 0.0);
            let level = world.to_screen(Vec3::new(3.0, 2.0, 0.0)).unwrap() - middle;
            assert!(level.x > 50.0 && level.y.abs() < 0.01, "{level}");
            world.camera.roll = 0.5;
            let leant = world.to_screen(Vec3::new(3.0, 2.0, 0.0)).unwrap() - middle;
            // leaning to its right, what is on that side of it comes up the picture, as far from the middle as it was
            assert!((leant - Vec2::new(0.5f32.cos(), -0.5f32.sin()) * level.x).length() < 0.05, "{ortho:?}: {level} became {leant}");
            assert!((world.to_screen(Vec3::new(0.0, 2.0, 0.0)).unwrap() - middle).length() < 0.01, "what it looks at stays");
            let at = Vec2::new(200.0, 640.0);
            let (from, way) = world.screen_ray(at);
            assert!((world.to_screen(from + way * 7.0).unwrap() - at).length() < 0.05);
        }
        world.eye = Some(Eye::Fixed(Vec3::new(0.0, 2.0, 10.0), Vec3::new(0.0, 2.0, 0.0)));
        assert!((world.to_screen(Vec3::new(3.0, 2.0, 0.0)).unwrap() - middle).y.abs() < 0.01, "a script's camera stands level");
    }

    #[test]
    fn what_has_gone_by_leaves_a_wake_that_swings_and_dies_away() {
        let mut world = flat();
        world.add_walker("anna", Vec3::ZERO, 0.0);
        let strengths = |world: &World| world.pushers().concat().iter().map(|l| l.3).filter(|&k| k < 1.0).collect::<Vec<_>>();
        for i in 0..60 {
            world.hold_walker("anna", Vec3::X * i as f32 * 0.05, 0.0, &[]);
            world.step(&Input::default());
        }
        let moving = strengths(&world);
        assert!(moving.iter().any(|&k| k > 0.3) && moving.iter().any(|&k| k < -0.05), "{moving:?}");
        for _ in 0..90 {
            world.step(&Input::default());
        }
        assert_eq!(strengths(&world), Vec::<f32>::new(), "still swinging");
    }

    #[test]
    fn paving_raises_the_footing_where_it_lies_and_nowhere_else() {
        let mut world = flat();
        world.raise_footing(Vec2::new(1.2, 1.2), 0.15);
        assert_eq!(world.footing_at(1.4, 1.4), world.height_at(1.4, 1.4).map(|h| h + 0.15));
        assert_eq!(world.footing_at(3.0, 3.0), world.height_at(3.0, 3.0));
    }

    fn flat() -> World {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world
    }

    /// Flat, then a face of so many degrees from z = 2 up to a flat top 4 m over it.
    fn hillside(degrees: f32) -> World {
        let mut world = World::new();
        let rise = degrees.to_radians().tan();
        world.set_terrain(Terrain::from_fn(64, 0.5, move |_, z| ((z - 2.0) * rise).clamp(0.0, 4.0)));
        world.add_player(Vec3::ZERO, 0.0);
        world
    }

    #[test]
    fn a_light_walker_keeps_to_the_ground_meets_a_wall_and_stands_where_it_is() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(32, 1.0, |x, _| (x * 0.3).max(0.0)));
        world.add_walker("one", Vec3::ZERO, 0.0);
        world.set_light("one");
        world.add_box("wall", Vec3::new(8.0, 3.0, 0.0), Vec3::new(0.5, 4.0, 4.0), [1.0; 3], false);
        let run = |world: &mut World, frames| (0..frames).for_each(|_| world.step(&Input::default()));
        let feet = |world: &World| world.walker_motion("one").expect("it").feet;
        run(&mut world, 60);
        world.steer("one", Steer { go: Vec3::X, ..Default::default() });
        run(&mut world, 120);
        // up the slope, on the ground all the way
        let at = feet(&world);
        assert!(at.x > 2.0 && (at.y - world.height_at(at.x, at.z).expect("ground")).abs() < 0.1, "{at}");
        run(&mut world, 600);
        // and no further than the wall, which is solid to it still
        let at = feet(&world);
        assert!(at.x > 6.0 && at.x < 7.4, "{at}");
        world.steer("one", Steer { face: Some(1.0), ..Default::default() });
        run(&mut world, 120);
        let stood = feet(&world);
        run(&mut world, 120);
        let motion = world.walker_motion("one").expect("it");
        assert!(motion.feet == stood && motion.speed == 0.0 && (motion.facing - 1.0).abs() < 0.01, "{stood} {}", motion.feet);
        // on the level it still leaves the ground when told to jump, and comes down again
        world.add_walker("two", Vec3::new(-5.0, 0.0, 0.0), 0.0);
        world.set_light("two");
        run(&mut world, 60);
        let height = |world: &World| world.walker_motion("two").expect("it").feet.y;
        world.steer("two", Steer { jump: true, ..Default::default() });
        run(&mut world, 20);
        assert!(height(&world) > 0.5, "{}", height(&world));
        run(&mut world, 120);
        assert!(height(&world).abs() < 0.1, "{}", height(&world));
    }

    #[test]
    fn a_steep_face_is_taken_on_hands_and_feet() {
        for degrees in [43.0, 55.0, 70.0] {
            let mut world = hillside(degrees);
            // up it, resting on it part way, and over the top to stand again
            let script = "wait 30\nexpect climbing 0\nforward 400\nexpect climbing 1\nexpect y > 1.4\n\
                          wait 60\nexpect climbing 1\nexpect facing > -12\nexpect facing < 12\nforward 1500\n\
                          expect climbing 0\nexpect grounded true\nexpect y > 4.7\nexpect clips 0\nexpect warnings 0";
            assert_eq!(run_script(world, script), 0, "{degrees} degrees");
            // on it, the soles are on the face; down to the foot, and stood up there
            world = hillside(degrees);
            world.move_thing("player", Pose::from_translation(Vec3::new(0.0, 2.0, 2.0 + 2.0 / degrees.to_radians().tan())));
            (0..60).for_each(|_| world.step(&Input::default()));
            let feet = world.walker_motion("player").expect("the player").feet;
            assert!(world.climbing("player").is_some(), "{degrees}");
            // (its ledges and knobs evened out)
            assert!((feet.y - world.height_at(feet.x, feet.z).expect("ground")).abs() < 0.5, "{degrees}: {feet}");
            let script = "back 1200\nexpect climbing 0\nexpect grounded true\nexpect y < 1\nexpect clips 0";
            assert_eq!(run_script(world, script), 0, "down {degrees} degrees");
        }
        // gentle ground is walked, and one jumps off a face to let go of it
        assert_eq!(run_script(hillside(30.0), "wait 30\nforward 200\nexpect climbing 0\nexpect y > 1.4"), 0);
        let script = "wait 30\nforward 200\nexpect climbing 1\njump 2\nexpect climbing 0\nexpect clips 0";
        assert_eq!(run_script(hillside(55.0), script), 0);
    }

    #[test]
    fn nobody_creeps_up_a_face_with_nothing_to_hold() {
        // pressed to it for a long while, straight on and slantwise, then jumping at it again and again:
        // hands may take hold at the foot and lose it where the face turns sheer, and that is as far as it goes
        for (degrees, yaw) in [(82.0f32, 0.0f32), (85.0, 0.0), (85.0, 55.0)] {
            let mut world = World::new();
            let rise = degrees.to_radians().tan();
            world.set_terrain(Terrain::from_fn(128, 0.5, move |_, z| ((z - 2.0) * rise).clamp(0.0, 30.0)));
            world.add_player(Vec3::ZERO, yaw.to_radians());
            let jumps = "forward+jump 2\nforward 40\n".repeat(30);
            let script = format!("wait 30\nforward 3000\nexpect y < 2.5\n{jumps}wait 120\nexpect y < 2.5\nexpect grounded true\nexpect clips 0");
            assert_eq!(run_script(world, &script), 0, "{degrees} degrees, yaw {yaw}");
        }
    }

    #[test]
    fn what_is_drawn_is_what_is_collided_with() {
        let mut world = World::new();
        // twisted cells, so that splitting them the other way would show
        world.set_terrain(Terrain::from_fn(8, 2.0, |x, z| (x * 0.7).sin() * 2.0 + (z * 1.1).cos() + x * z * 0.05));
        world.step(&Input::default());
        // the tiles it is drawn in hold every cell once
        let ground = Terrain::from_fn(100, 2.0, |_, _| 0.0).mesh();
        assert_eq!(ground.chunks.iter().map(|c| c.indices.len()).sum::<usize>(), 100 * 100 * 6);
        assert_eq!(ground.indices.len(), 100 * 100 * 6);
        for i in 0..200 {
            let (x, z) = ((i as f32 * 0.37) % 15.0 - 7.5, (i as f32 * 0.71) % 15.0 - 7.5);
            let ray = Ray::new(Vec3::new(x, 50.0, z), -Vec3::Y);
            let (_, toi) = world.physics.cast_ray(&ray, 100.0, true, QueryFilter::default()).expect("ground everywhere");
            let drawn = world.height_at(x, z).unwrap();
            assert!((50.0 - toi - drawn).abs() < 0.001, "at {x},{z}: hit {}, drawn {drawn}", 50.0 - toi);
        }
    }

    #[test]
    fn ground_left_undrawn_is_solid_and_is_made_when_asked_for() {
        let world = |undrawn: bool| {
            UNDRAWN.set(undrawn);
            let mut world = World::new();
            world.set_terrain(Terrain::from_fn(16, 2.0, |x, z| (x + z) * 0.5));
            UNDRAWN.set(false);
            world.add_player(Vec3::ZERO, 0.0);
            (0..30).for_each(|_| world.step(&Input::default()));
            world
        };
        let (drawn, mut undrawn) = (world(false), world(true));
        assert!(undrawn.meshes[0].vertices.is_empty());
        assert_eq!(undrawn.fingerprint(), drawn.fingerprint());
        undrawn.draw_ground();
        assert_eq!(undrawn.meshes[0].indices, drawn.meshes[0].indices);
        assert_eq!(undrawn.meshes[0].vertices.len(), drawn.meshes[0].vertices.len());
    }

    #[test]
    fn a_resting_box_and_a_walking_player_do_not_clip() {
        let mut world = flat();
        world.add_box("crate", Vec3::new(0.0, 0.52, 3.0), Vec3::splat(0.5), [1.0; 3], true);
        world.add_player(Vec3::ZERO, 0.0);
        for _ in 0..300 {
            world.step(&Input { forward: 1.0, ..Default::default() });
        }
        assert!(world.clips.is_empty(), "{:?}", world.clips);
        assert!(world.value("crate.z").unwrap() > 3.5, "the player pushes the crate along");
        world.add_box("post", Vec3::new(5.0, 1.0, 4.0), Vec3::ONE, [1.0; 3], false);
        assert_eq!(world.value("post.z"), Some(4.0), "a fixed thing is where it was put");
        assert!(world.value("grounded") == Some(1.0));
        let floor = world.player_motion().expect("a player").feet.y;
        assert!(floor.abs() < 0.005, "the feet are on the floor, not {floor} above it");
        let crate_top = world.floor_below(Vec3::new(0.0, 5.0, world.value("crate.z").unwrap())).unwrap();
        assert!((crate_top - 1.0).abs() < 0.02, "the crate is what is under a point above it: {crate_top}");
    }

    #[test]
    fn walkers_go_where_they_are_told_and_are_checked_for_clips() {
        let mut world = flat();
        world.add_player(Vec3::ZERO, 0.0);
        for (name, x, z) in [("anna", -4.0, 6.0), ("bo", 4.0, 6.0), ("cy", 0.0, -4.0), ("di", 8.0, -4.0)] {
            world.add_walker(name, Vec3::new(x, 0.0, z), 0.0);
        }
        // head on
        world.steer("anna", Steer { go: Vec3::X, ..Default::default() });
        world.steer("bo", Steer { go: -Vec3::X, ..Default::default() });
        world.set_speeds("di", 3.0, 6.0, 4.5);
        world.steer("di", Steer { go: Vec3::Z, ..Default::default() });
        world.on_step(|w| {
            if w.frame == 20 {
                w.steer("cy", Steer { face: Some(FRAC_PI_2), jump: true, ..Default::default() });
            }
        });
        // cy's one jump is over by frame 110, and one asked over and over would not be; at frame 150
        // the two walking at each other have met and stopped short
        let script = "wait 40\nexpect cy.grounded false\nwait 20\nexpect di.z > -1.2\nexpect di.z < -0.8\nwait 50\n\
                      expect cy.grounded true\nexpect cy.facing 90\nexpect cy.x 0\nexpect cy.z -4\nwait 40\n\
                      expect anna.x > -0.5\nexpect anna.x < -0.2\nexpect bo.x > 0.2\nexpect bo.x < 0.5\n\
                      expect anna.facing 90\nexpect bo.facing -90\nexpect anna.grounded true\n\
                      expect z 0\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);

        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 0.0), Vec3::ONE, [1.0; 3], false);
        world.add_walker("anna", Vec3::new(5.0, 0.0, 0.0), 0.0);
        // queries find nothing before the first step
        world.step(&Input::default());
        assert!(world.floor_below(Vec3::new(5.0, 4.0, 0.0)).unwrap().abs() < 0.01, "a person is not a floor");
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::splat(0.2), [1.0; 3]));
        world.set_walker_model("anna", mesh);
        let at = Mat4::from_translation(Vec3::new(5.0, 0.3, 0.0));
        world.place_walker_model("anna", at);
        let anna = world.things.iter().position(|t| t.name == "anna").unwrap();
        assert!(world.things[anna].mesh == mesh && model_of(&world, anna).abs_diff_eq(at, 1e-5));
        // moved to where the wall is, she is in it, and the model has gone with her
        assert!(world.move_thing("anna", Pose::IDENTITY));
        assert!(model_of(&world, anna).w_axis.truncate().distance(Vec3::new(0.0, 0.3, 0.0)) < 0.01);
        for _ in 0..10 {
            world.step(&Input::default());
        }
        let clips: Vec<_> = world.clips.keys().map(|&(a, b)| (world.name(a), world.name(b))).collect();
        assert_eq!(clips, [("wall", "anna")]);
        assert!(world.remove_thing("anna") && world.walker_motion("anna").is_none());
        assert_eq!(world.value("anna.there"), Some(0.0));
        world.step(&Input::default());
    }

    #[test]
    fn things_move_and_go_while_the_game_runs() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 3.0), Vec3::new(2.0, 1.0, 0.2), [1.0; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        world.on_step(|w| {
            if w.pressed("KeyE") {
                w.remove_thing("wall");
            }
        });
        // stopped by the wall, then through where it was
        let script = "forward 200\nexpect z < 3\nexpect wall.there 1\nKeyE 1\nexpect wall.there 0\n\
                      forward 100\nexpect z > 4\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);

        // one placed with a size keeps it, and what is drawn and what is solid turn together
        let mut world = flat();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::new(1.0, 1.0, 0.2), [1.0; 3]));
        let at = Vec3::new(10.0, 1.0, 0.0);
        let placed = Mat4::from_scale_rotation_translation(Vec3::new(2.0, 1.0, 1.0), Quat::IDENTITY, at);
        let shape = (SharedShape::cuboid(2.0, 1.0, 0.2), Pose::from_translation(at));
        world.add_static("door", mesh, placed, Some(shape));
        let turned = Pose::from_parts(Vec3::new(0.0, 1.0, 4.0), Quat::from_rotation_y(FRAC_PI_2));
        let before = world.still;
        assert!(world.move_thing("door", turned) && world.move_thing("door", turned));
        assert_eq!(world.still, before + 1, "the far shadow is drawn again once");
        world.step(&Input::default());
        let door = world.things.len() - 1;
        let end = model_of(&world, door).transform_point3(Vec3::X);
        assert!(end.distance(Vec3::new(0.0, 1.0, 2.0)) < 1e-5, "{end}");
        assert!((world.floor_below(Vec3::new(0.0, 5.0, 2.5)).unwrap() - 2.0).abs() < 0.01);
        assert!(world.floor_below(Vec3::new(10.0, 5.0, 0.0)).unwrap().abs() < 0.01);
        assert!(world.value("door.x").unwrap().abs() < 1e-5 && (world.value("door.z").unwrap() - 4.0).abs() < 1e-5);
    }

    #[test]
    fn what_rested_on_a_moved_or_removed_thing_falls() {
        let mut world = flat();
        for (name, ball, x) in [("shelf", "a", 0.0), ("ledge", "b", 6.0)] {
            world.add_box(name, Vec3::new(x, 2.0, 0.0), Vec3::new(1.0, 0.2, 1.0), [1.0; 3], false);
            world.add_ball(ball, Vec3::new(x, 2.7, 0.0), 0.5, [1.0; 3]);
        }
        for _ in 0..600 {
            world.step(&Input::default());
        }
        assert!(world.physics.bodies.iter().filter(|(_, b)| b.is_dynamic()).all(|(_, b)| b.is_sleeping()));
        assert!(world.value("a.y").unwrap() > 2.5 && world.value("b.y").unwrap() > 2.5);
        assert!(world.move_thing("shelf", Pose::from_translation(Vec3::new(-8.0, 2.0, 0.0))));
        assert!(world.remove_thing("ledge"));
        assert!(!world.remove_thing("ledge") && !world.move_thing("ledge", Pose::IDENTITY));
        assert!(!world.remove_thing("ground") && !world.move_thing("ground", Pose::IDENTITY));
        for _ in 0..90 {
            world.step(&Input::default());
        }
        assert!(world.value("a.y").unwrap() < 1.0 && world.value("b.y").unwrap() < 1.0);
        // a loose thing is put down somewhere else, at rest
        assert!(world.move_thing("a", Pose::from_translation(Vec3::new(3.0, 0.52, 3.0))));
        world.step(&Input::default());
        assert!((world.value("a.x").unwrap() - 3.0).abs() < 0.01 && world.value("a.z") == Some(3.0));
        assert!(world.clips.is_empty(), "{:?}", world.clips);
    }

    #[test]
    fn the_camera_is_the_games_and_so_are_the_speeds() {
        let mut world = flat();
        world.add_player(Vec3::ZERO, 0.0);
        let (eye, target) = world.camera();
        assert!((eye.distance(target) - 4.2).abs() < 1e-4);
        (world.camera.distance, world.camera.height) = (2.0, 1.0);
        (world.camera.yaw, world.camera.pitch) = (FRAC_PI_2, 0.0);
        let (eye, target) = world.camera();
        assert!((target.y - 0.92 - 1.0).abs() < 1e-4 && eye.distance(target - Vec3::X * 2.0) < 1e-4, "{eye} {target}");
        let taken = (Vec3::new(1.0, 9.0, 2.0), Vec3::new(1.0, 0.0, 2.0));
        world.camera.fixed = Some(taken);
        assert_eq!(world.camera(), taken);
        // straight down is a view like any other
        assert!(crate::render::projection(taken.0, taken.1, 1.0).is_finite());

        // yaw 90, so forward is +X: 3 m in a second walking, 6 running, and a jump of 2.5 m
        world.set_speeds("player", 3.0, 6.0, 7.0);
        let script = "wait 30\nforward 60\nexpect x > 2.8\nexpect x < 3.2\nback+run 60\nexpect x < -2.8\n\
                      expect x > -3.2\njump 1\nwait 40\nexpect y > 3";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn the_controls_can_be_remapped_and_turned_off() {
        let mut world = flat();
        world.add_player(Vec3::ZERO, 0.0);
        world.controls.jump = vec!["KeyJ".into(), "PadWest".into()];
        world.controls.run = vec!["PadSouth".into()];
        world.controls.back.clear();
        world.on_step(|w| {
            if w.pressed("KeyM") {
                w.controls.on = !w.controls.on;
            }
        });
        // the old names do nothing, the new ones do
        let script = "wait 30\nSpace 5\nexpect grounded true\nKeyS 60\nexpect z 0\nKeyW+ShiftLeft 60\n\
                      expect z < 2\nKeyW+PadSouth 60\nexpect z > 5\nexpect grounded true\nPadWest 5\n\
                      expect grounded false\nwait 60\nexpect grounded true\nKeyJ 5\nexpect grounded false\nwait 60";
        assert_eq!(run_script(world, script), 0);

        let mut world = flat();
        world.add_player(Vec3::ZERO, 0.0);
        world.on_step(|w| w.controls.on = w.frame < 30 || w.frame > 250);
        // off: keys, the script's own words, sticks and a turn all do nothing, though they can be read
        let script = "wait 60\nKeyW 30\nforward+run+jump 30\nstick left 0 1\nstick right 1 0\nturn 90\n\
                      wait 60\nexpect z 0\nexpect x 0\nexpect grounded true\nstick left 0 0\n\
                      stick right 0 0\nwait 100\nforward 60\nexpect z > 1.7\nexpect x 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn where_a_thing_is_can_be_read_and_given_back() {
        let mut world = flat();
        world.add_box("crate", Vec3::new(0.0, 0.5, 3.0), Vec3::splat(0.5), [1.0; 3], true);
        world.add_box("post", Vec3::new(5.0, 1.0, 4.0), Vec3::ONE, [1.0; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        for _ in 0..90 {
            world.step(&Input { forward: 1.0, right: 0.2, ..Default::default() });
        }
        let names = ["crate", "post", "player"];
        let left = names.map(|n| world.thing_pose(n).expect(n));
        assert!(left[0].translation.z > 3.1, "the crate was pushed: {}", left[0].translation);
        assert!(left[1].translation.abs_diff_eq(Vec3::new(5.0, 1.0, 4.0), 1e-5));
        assert!(left[2].translation.y.abs() < 0.01, "a walker's place is its feet: {}", left[2].translation);
        for name in names {
            assert!(world.move_thing(name, Pose::from_translation(Vec3::new(-6.0, 3.0, -6.0))));
        }
        for (name, pose) in names.into_iter().zip(left) {
            assert!(world.move_thing(name, pose));
            let back = world.thing_pose(name).expect(name);
            assert!(back.translation.abs_diff_eq(pose.translation, 1e-4), "{name}: {} {}", back.translation, pose.translation);
            assert!(back.rotation.angle_between(pose.rotation) < 1e-3, "{name} is turned back");
        }
        assert!(world.thing_pose("ground").is_none() && world.thing_pose("nothing").is_none());
    }

    #[test]
    fn a_paused_world_stands_still_but_is_still_read() {
        let mut world = flat();
        world.add_box("crate", Vec3::new(0.0, 3.0, 3.0), Vec3::splat(0.5), [1.0; 3], true);
        world.add_player(Vec3::ZERO, 0.0);
        world.on_step(|w| {
            if w.pressed("KeyP") {
                w.paused = !w.paused;
            }
        });
        let script = "KeyP 1\nexpect paused true\nforward+run+jump 60\nturn 90\nwait 60\nexpect z 0\n\
                      expect camera.yaw 0\nexpect crate.y > 2.9\nKeyP 1\nexpect paused false\nwait 90\n\
                      forward 30\nturn 90\nexpect camera.yaw -90\nexpect crate.y < 0.6\nexpect z > 0.5";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn the_right_stick_looks_as_fast_and_the_way_the_game_says() {
        let looked = |speed, invert| {
            let mut world = flat();
            world.add_player(Vec3::ZERO, 0.0);
            world.camera.pitch = 0.0;
            (world.controls.look_speed, world.controls.invert_stick_y) = (speed, invert);
            world.sticks[1] = Vec2::new(0.5, 0.5);
            for _ in 0..30 {
                world.step(&Input::default());
            }
            (world.value("camera.yaw").unwrap(), world.value("camera.pitch").unwrap())
        };
        let (yaw, pitch) = looked(1.0, false);
        assert!(yaw < -30.0 && pitch > 20.0, "{yaw} {pitch}");
        let (fast, inverted) = looked(2.0, true);
        assert!((fast - 2.0 * yaw).abs() < 0.01 && inverted < -30.0, "{fast} {inverted}");
    }

    #[test]
    fn the_clock_is_turned_while_a_skip_has_the_screen_dark() {
        let mut world = World::new();
        world.hour = Some(13.0);
        world.skip_to(7.0);
        let run = |world: &mut World, frames: u32| (0..frames).for_each(|_| world.step(&Input::default()));
        run(&mut world, SKIP / 2 - 1);
        assert_eq!(world.hour, Some(13.0));
        run(&mut world, 1);
        assert_eq!(world.hour, Some(7.0));
        run(&mut world, SKIP / 2);
        assert!(!world.skipping());
        // a world with no clock is not given one
        world.hour = None;
        world.skip_to(7.0);
        run(&mut world, SKIP);
        assert_eq!(world.hour, None);
    }

    #[test]
    fn a_repainted_material_is_a_copy_and_the_first_is_as_it_was() {
        let mut world = World::new();
        let first = world.add_material(RgbaImage::from_pixel(1, 1, image::Rgba([10, 20, 30, 255])));
        world.set_surface(first, Surface { rough: 0.4, ..Surface::default() });
        let red = world.repainted(
            first,
            |p| p.pixels_mut().for_each(|p| p.0[0] = 200),
            |_| panic!("no normal map"),
            |_| panic!("no shine map"),
        );
        let seen = |world: &World, of: usize| (world.materials[of].color)().map(|p| p.get_pixel(0, 0).0);
        assert_eq!((seen(&world, first), seen(&world, red)), (Some([10, 20, 30, 255]), Some([200, 20, 30, 255])));
        assert!(world.materials[red].normal.is_none() && world.materials[red].surface.is_some_and(|s| s.rough == 0.4));
        assert!(world.mistakes.is_empty());
        world.repainted(99, |_| (), |_| (), |_| ());
        assert_eq!(world.mistakes.len(), 1);
        // a patch of it has the same painted on, of its piece alone
        let wide = world.add_material(RgbaImage::from_pixel(1024, 1024, image::Rgba([10, 20, 30, 255])));
        let mut patch = Mesh::new(Mesh::cuboid(Vec3::ONE, [1.0; 3]).vertices[..4].to_vec(), vec![0, 1, 2, 0, 2, 3], Some(wide));
        patch.vertices.iter_mut().for_each(|v| v.uv = v.uv.map(|x| 0.5 + x * 0.05));
        world.repaint(&mut patch, |p| p.get_pixel_mut(520, 520).0[0] = 200, |_| (), |_| ());
        let made = (world.materials[patch.material.unwrap()].color)().unwrap();
        assert!(made.width() <= 256 && made.pixels().filter(|p| p.0 == [200, 20, 30, 255]).count() == 1, "{:?}", made.dimensions());
    }

    #[test]
    fn a_name_nothing_has_is_told() {
        let mut world = World::new();
        world.add_box("crate", Vec3::ZERO, Vec3::ONE, [1.0; 3], false);
        world.add_box("door", Vec3::X * 4.0, Vec3::ONE, [1.0; 3], false);
        world.remove_thing("door");
        world.set_solid("door", false);
        assert!(world.mistakes.is_empty(), "what was removed is no mistake");
        world.place_thing("crat", Mat4::IDENTITY);
        world.set_solid("crat", false);
        world.set_bones("crat", Vec::new());
        assert_eq!(world.mistakes.len(), 3, "{:?}", world.mistakes);
    }

    #[test]
    fn a_game_is_told_the_window_is_closing() {
        let mut world = flat();
        world.add_player(Vec3::ZERO, 0.0);
        world.add_sound("saved", ["a.wav"]);
        world.on_step(|w| {
            if w.closing() {
                w.play("saved", Vec3::ZERO, 1.0);
            }
        });
        // one step to say so, and nothing is played on after it
        let script = "wait 10\nexpect heard.saved 0\nclose\nexpect heard.saved 1\nexpect quit true\n\
                      wait 30\nclose\nexpect heard.saved 1\nexpect frame 11";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_tap_between_two_frames_is_still_seen() {
        let mut world = World::new();
        world.hold("KeyQ");
        world.release("KeyQ");
        world.step(&Input::default());
        assert!(world.pressed("KeyQ") && world.held("KeyQ"));
        world.step(&Input::default());
        assert!(!world.pressed("KeyQ") && !world.held("KeyQ"));
    }

    /// A door in a wall across the way at z = 2: its hinge at x = -0.6, the leaf running to 0.6.
    fn with_door() -> World {
        let mut world = flat();
        for x in [-1.7, 1.7] {
            world.add_box(if x < 0.0 { "left" } else { "right" }, Vec3::new(x, 1.1, 2.0), Vec3::new(1.05, 1.1, 0.08), [1.0; 3], false);
        }
        let mut leaf = Mesh::cuboid(Vec3::new(0.6, 1.05, 0.035), [1.0; 3]);
        for v in &mut leaf.vertices {
            v.pos[0] += 0.6;
        }
        let mesh = world.add_mesh(leaf);
        // it opens towards +Z, away from whoever comes from z = 0
        let shut = Pose::from_translation(Vec3::new(-0.6, 0.03, 2.0));
        let shape = ColliderBuilder::cuboid(0.6, 1.05, 0.035).translation(Vec3::new(0.6, 1.05, 0.0));
        world.add_hinged("door", mesh, shut, shape, 18.0, [-1.75, 0.0]);
        world.add_player(Vec3::ZERO, 0.0);
        world.on_step(|w| {
            if w.pressed("KeyO") {
                w.swing("door", -3.4);
            }
            if w.pressed("KeyC") {
                w.swing("door", 3.6);
            }
        });
        world
    }

    #[test]
    fn a_door_swings_on_its_hinge_and_is_pushed() {
        // shut and left alone it stays put; walked into, it gives way and is walked through
        let script = "wait 60\nexpect door.swung 0\nexpect door.x -0.6\nexpect door.z 2\nforward 200\n\
                      expect door.swung < -45\nexpect z > 2.8\nexpect door.x -0.6\nexpect door.z 2\nexpect clips 0";
        assert_eq!(run_script(with_door(), script), 0);
        // told to open and to shut, it goes to the ends of its range and no further
        let script = "wait 30\nKeyO 1\nwait 150\nexpect door.swung < -97\nexpect door.swung >= -101\n\
                      KeyC 1\nwait 150\nexpect door.swung > -0.2\nexpect door.swung <= 0.2\nexpect clips 0";
        assert_eq!(run_script(with_door(), script), 0);
    }

    #[test]
    fn a_locked_door_is_not_pushed_or_swung() {
        let mut world = with_door();
        world.on_step(|w| {
            if w.frame == 40 || w.pressed("KeyU") {
                w.lock("door", w.frame == 40);
            }
        });
        let script = "wait 60\nexpect door.locked 1\nforward 200\nexpect door.swung > -0.5\nexpect door.swung < 0.5\n\
                      expect z < 2.0\nKeyO 1\nwait 60\nexpect door.swung > -0.5\nexpect clips 0\n\
                      KeyU 1\nwait 30\nexpect door.locked 0\nforward 200\nexpect door.swung < -45\nexpect z > 2.8";
        assert_eq!(run_script(world, script), 0);
        // one that stands open cannot be locked
        let mut world = with_door();
        world.on_step(|w| {
            if w.pressed("KeyL") {
                let done = w.lock("door", true);
                w.report("done", done as u8 as f32);
            }
        });
        assert_eq!(run_script(world, "wait 30\nKeyO 1\nwait 150\nKeyL 1\nwait 5\nexpect done 0\nexpect door.locked 0"), 0);
    }

    #[test]
    fn a_door_stops_against_who_is_in_its_way() {
        // open it, step through to where it swings, and shut it: it stops against the player, who is
        // not moved, and nothing goes into anything
        let script = "wait 30\nKeyO 1\nwait 150\nput player 0 0 2.6\nwait 30\nKeyC 1\nwait 150\n\
                      expect door.swung < -15\nexpect door.swung > -95\nexpect z > 2.55\nexpect z < 2.65\n\
                      expect x > -0.05\nexpect x < 0.05\nexpect clips 0";
        assert_eq!(run_script(with_door(), script), 0);
        // opened into someone standing there, it stops against them and stays: it is not thrown back.
        // They stand on a floor, as in a house: the walker's controller has that to hit, and with a
        // hit it shoves whatever else is in reach
        let mut world = with_door();
        world.add_box("floor", Vec3::new(0.0, 0.02, 2.6), Vec3::new(1.5, 0.02, 1.5), [1.0; 3], false);
        let script = "wait 30\nput player 0.2 0.05 2.45\nwait 30\nKeyO 1\nwait 300\n\
                      expect door.swung < -5\nexpect door.swung > -12\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn people_who_overlap_can_walk_apart_and_not_further_in() {
        for apart in [0.4, 0.55, 0.598, 0.605, 0.62] {
            let gone = |way: &str| {
                let mut world = flat();
                world.add_player(Vec3::ZERO, 0.0);
                world.add_walker("anna", Vec3::new(0.0, 0.0, 3.0), 0.0);
                let feet = |w: &World, name: &str| w.walker_motion(name).expect("a walker").feet;
                let end = std::rc::Rc::new(std::cell::Cell::new((Vec3::ZERO, 0.0)));
                let seen = end.clone();
                world.on_step(move |w| {
                    let (me, her) = (feet(w, "player"), feet(w, "anna"));
                    seen.set((me, me.distance(her)));
                });
                assert_eq!(run_script(world, &format!("wait 10\nput anna 0 0 {apart}\nput player 0 0 0 0\n{way} 60")), 0);
                end.get()
            };
            for way in ["back", "back+left", "left", "forward+right"] {
                let (at, _) = gone(way);
                assert!(at.length() > 0.6, "{way} from {apart}: {at}");
            }
            let (_, left) = gone("forward");
            assert!(left > apart - 0.02, "{apart} became {left}");
        }
        // one who stands there is not carried off by who leaves
        let mut world = flat();
        world.add_player(Vec3::ZERO, 0.0);
        world.add_walker("anna", Vec3::new(0.0, 0.0, 3.0), 0.0);
        let script = "wait 10\nput anna 0 0 0.62\nput player 0 0 0 0\nback 60\nexpect z < -1\nexpect anna.z > 0.61\nexpect anna.z < 0.63";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_wall_does_not_turn_anybody_into_who_stands_by_it() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.5, 1.0, 0.0), Vec3::new(0.15, 1.0, 6.0), [1.0; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        // just off the player's way along the wall, with no room to pass
        world.add_walker("anna", Vec3::new(-0.35, 0.0, 2.0), 0.0);
        assert_eq!(run_script(world, "wait 5\nput player 0 0 0 10\nforward 200\nexpect clips 0\nexpect z < 1.7\nexpect anna.z > 1.99"), 0);
    }

    #[test]
    fn people_who_walk_into_each_other_stop_without_a_clip() {
        for way in ["forward 90", "forward+run 90"] {
            let mut world = flat();
            world.add_player(Vec3::ZERO, 0.0);
            world.add_walker("anna", Vec3::new(0.0, 0.0, 4.0), 180.0);
            world.on_step(|w| {
                w.steer("anna", Steer { go: -Vec3::Z, run: true, ..Default::default() });
            });
            assert_eq!(run_script(world, &format!("wait 1\n{way}\nexpect clips 0")), 0, "{way}");
        }
    }

    #[test]
    fn a_door_at_its_stop_is_not_sunk_into() {
        // open as far as it goes, and walked along by someone who leans on it
        let script = "wait 30\nKeyO 1\nwait 150\nput player 0 0 2.2 -25\nforward 60\nexpect door.swung < -99\nexpect clips 0";
        assert_eq!(run_script(with_door(), script), 0);
        let script = "wait 30\nKeyO 1\nwait 150\nput player 0 0 2.6 -60\nforward+run 60\nexpect door.swung < -99\nexpect clips 0";
        assert_eq!(run_script(with_door(), script), 0);
        // nor is one gone further into by who is some way in it already, and once they stop they come out
        // of it: shut, from the side it opens to, and locked, from the other
        let script = "wait 30\nput player 0 0 2.27 180\nforward 60\nexpect door.swung > -0.5\nexpect z > 2.26\nwait 30\nexpect z > 2.3";
        assert_eq!(run_script(with_door(), script), 0);
        let mut world = with_door();
        world.on_step(|w| {
            if w.frame == 20 {
                w.lock("door", true);
            }
        });
        let script = "wait 30\nput player 0 0 1.73 0\nforward 60\nexpect z < 1.74\nwait 30\nexpect z < 1.7";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_door_pushes_loose_things_and_keeps_to_its_range_when_put_back() {
        let mut world = with_door();
        world.add_box("crate", Vec3::new(0.2, 0.27, 2.6), Vec3::splat(0.25), [1.0; 3], true);
        let script = "wait 30\nKeyO 1\nwait 150\nexpect door.swung < -15\nexpect door.swung > -101\nexpect crate.z > 2.7\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
        let mut world = with_door();
        let open = world.thing_pose("door").map(|p| Pose::from_parts(p.translation, p.rotation * Quat::from_rotation_y(-1.0)));
        assert!(world.move_thing("door", open.expect("a door")));
        assert!((world.swung("door").unwrap().0 + 1.0).abs() < 1e-4);
        assert!(world.first_hit(Vec3::new(0.0, 1.0, 0.5), Vec3::Z, 0.1).is_none());
        assert!(world.remove_thing("door") && world.swung("door").is_none() && !world.swing("door", 1.0));
    }

    #[test]
    fn a_ray_says_what_is_ahead_and_a_camera_with_a_wall_behind_looks_down() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 2.0, -0.6), Vec3::new(3.0, 2.0, 0.1), [1.0; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        for _ in 0..90 {
            world.step(&Input::default());
        }
        let (name, far) = world.first_hit(Vec3::new(0.0, 1.0, 1.0), -Vec3::Z, 3.0).expect("the wall");
        assert!(name == "wall" && (far - 1.5).abs() < 0.001, "{name} {far}");
        assert!(world.first_hit(Vec3::new(0.0, 1.0, 1.0), Vec3::Z, 3.0).is_none());
        let (eye, target) = world.camera();
        assert!(eye.y - target.y > 1.0 && eye.z > -0.5, "above, not in or past the wall: {eye} {target}");
    }

    #[test]
    fn a_walker_does_not_hang_on_an_edge_by_the_round_of_their_capsule() {
        // let go of with the middle 0.2 m past the edge of something 0.9 high: the round of the capsule
        // is on the edge and nothing is under them, so they slide off and fall the rest of the way
        let mut world = flat();
        world.add_box("cabinet", Vec3::new(0.7, 0.45, 0.0), Vec3::new(0.5, 0.45, 0.5), [1.0; 3], false);
        world.add_player(Vec3::new(0.0, 1.0, 0.0), 0.0);
        let script = "wait 150\nexpect grounded true\nexpect y < 0.97\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_walker_that_has_slipped_under_the_ground_comes_up_onto_it() {
        let mut world = World::new();
        world.set_terrain(Terrain::from_fn(16, 2.0, |_, _| 0.0));
        world.add_walker("anna", Vec3::ZERO, 0.0);
        world.move_thing("anna", Pose::from_translation(Vec3::new(0.0, -0.2, 0.0)));
        assert_eq!(crate::run_script(world, "wait 30\nexpect anna.y > 0.89\nexpect clips 0"), 0);
    }

    #[test]
    fn a_walker_stops_at_the_grounds_edge_and_one_put_past_it_falls() {
        // 32 m of ground, so 16 m from the middle to an edge
        let mut world = flat();
        world.add_box("crate", Vec3::new(30.0, 1.0, 0.0), Vec3::splat(0.25), [1.0; 3], true);
        world.add_player(Vec3::ZERO, 0.0);
        let script = "forward+run 300\nexpect z > 15\nexpect z < 16\nexpect grounded true\nexpect y < 1\n\
                      put player 40 0 0\nwait 90\nexpect y < -3\nexpect grounded false\nexpect crate.y < -3\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_head_that_meets_a_ceiling_comes_straight_down() {
        let mut world = flat();
        // its underside is at 2 m, a hand's width over a head that could rise a metre
        world.add_box("ceiling", Vec3::new(0.0, 2.2, 0.0), Vec3::new(1.0, 0.2, 1.0), [1.0; 3], false);
        world.add_player(Vec3::ZERO, 0.0);
        let script = "wait 30\njump 1\nwait 20\nexpect grounded true\nexpect y < 0.95\nexpect clips 0";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn a_games_mistake_is_told_and_fails_the_script() {
        let mut world = flat();
        let mut mesh = Mesh::cuboid(Vec3::ONE, [1.0; 3]);
        mesh.material = Some(7);
        let id = world.add_mesh(mesh);
        assert_eq!(world.mesh(id).material, None);
        world.set_normal_map(9, "bark.jpg");
        world.set_vertices(id, Vec::new());
        world.set_vertices(99, Vec::new());
        assert_eq!(world.mesh(id).vertices.len(), 24);
        for named in ["material 7", "no material 9", "mesh 1 (drawn by []) has 24 vertices", "no mesh 99"] {
            assert!(world.mistakes.iter().any(|said| said.contains(named)), "{named}: {:?}", world.mistakes);
        }
        assert_eq!(run_script(world, "wait 1\nexpect frame 1"), 1);
    }

    #[test]
    fn a_held_walker_is_solid_along_its_limbs() {
        let mut world = flat();
        // a wall as a mesh, as furniture is, whose near face is at z = 1.9
        let points = vec![Vec3::new(-2.0, 0.0, 1.9), Vec3::new(2.0, 0.0, 1.9), Vec3::new(2.0, 3.0, 1.9), Vec3::new(-2.0, 3.0, 1.9)];
        let wall = SharedShape::trimesh(points, vec![[0, 1, 2], [0, 2, 3]]).expect("two triangles");
        world.add_solid("wall", wall, Pose::IDENTITY);
        world.add_player(Vec3::new(5.0, 0.0, 0.0), 0.0);
        world.add_walker("anna", Vec3::ZERO, 0.0);
        world.on_step(|w| {
            let z = w.value("reach").unwrap_or(1.0);
            // lying along z at the height of a bed, the head at its far end
            if w.frame >= 10 && w.frame < 100 {
                w.hold_walker("anna", Vec3::ZERO, 1.0, &[(Vec3::new(0.0, 0.6, 0.0), Vec3::new(0.0, 0.6, z), 0.15)]);
            }
            if w.frame == 40 {
                w.report("reach", 1.85);
            }
            if w.frame == 100 {
                w.release_walker("anna");
            }
        });
        // she does not walk or fall while held; the limb short of the wall is clear of it
        let script = "wait 30\nexpect anna.facing > 57\nexpect anna.facing < 58\nexpect anna.y >= 0.9\nexpect clips 0\n\
                      wait 30\nexpect clips 1\nwait 60\nexpect anna.grounded true\nexpect anna.y < 0.95";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn one_stood_over_a_lying_body_is_eased_off_and_walks_any_way() {
        // legs towards -z and the trunk towards +z, on the ground
        let lying = [
            (Vec3::new(-0.13, 0.1, -0.9), Vec3::new(-0.1, 0.12, 0.0), 0.1),
            (Vec3::new(0.13, 0.1, -0.9), Vec3::new(0.1, 0.12, 0.0), 0.1),
            (Vec3::new(0.0, 0.18, 0.0), Vec3::new(0.0, 0.18, 0.6), 0.2),
        ];
        let under = |world: &World| {
            let me = &world.physics.colliders[world.walker("player").unwrap().collider];
            let depth = world.walker("anna").unwrap().limbs.iter().map(|&limb| {
                let limb = &world.physics.colliders[limb];
                let pos12 = me.position().inv_mul(limb.position());
                let dispatcher = world.physics.narrow_phase.query_dispatcher();
                dispatcher.contact(&pos12, me.shape(), limb.shape(), 0.0).ok().flatten().map_or(0.0, |c| -c.dist)
            });
            depth.fold(0.0, f32::max)
        };
        // over the legs, astride them, on the trunk; standing still, and off each of four ways
        for start in [Vec3::new(0.05, 0.0, -0.45), Vec3::new(0.0, 0.0, -0.45), Vec3::new(0.05, 0.0, 0.25)] {
            for way in [Vec3::X, -Vec3::X, Vec3::Z, -Vec3::Z, Vec3::ZERO] {
                let mut world = flat();
                world.add_player(start, 0.0);
                world.add_walker("anna", Vec3::new(5.0, 0.0, 0.0), 0.0);
                for _ in 0..30 {
                    world.step(&Input::default());
                }
                let from = world.feet_of(world.walker("player").unwrap());
                for _ in 0..90 {
                    world.hold_walker("anna", Vec3::ZERO, 0.0, &lying);
                    world.steer("player", Steer { go: way, ..Default::default() });
                    world.step(&Input::default());
                }
                let gone = world.feet_of(world.walker("player").unwrap()) - from;
                assert!(way == Vec3::ZERO || gone.dot(way) > 1.0, "{start} going {way}: only got {gone}");
                assert!(under(&world) < 0.02, "{start} going {way}: still {} deep in it", under(&world));
                assert!(gone.y.abs() < 0.3, "{start} going {way}: {gone}");
            }
        }
    }

    #[test]
    fn a_pinned_thing_stays_put_and_is_checked() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 3.0), Vec3::new(2.0, 1.0, 0.2), [1.0; 3], false);
        world.add_box("crate", Vec3::new(0.0, 0.52, 1.0), Vec3::splat(0.5), [1.0; 3], true);
        for _ in 0..60 {
            world.step(&Input::default());
        }
        assert!(world.pin("crate", true) && !world.pin("wall", true));
        assert!(world.move_thing("crate", Pose::from_translation(Vec3::new(0.0, 2.0, 1.0))));
        for _ in 0..60 {
            world.step(&Input::default());
        }
        assert!((world.value("crate.y").unwrap() - 2.0).abs() < 1e-4 && world.clips.is_empty(), "held in the air");
        world.move_thing("crate", Pose::from_translation(Vec3::new(0.0, 1.0, 2.5)));
        for _ in 0..10 {
            world.step(&Input::default());
        }
        assert_eq!(world.clips.len(), 1, "drawn into the wall");
        world.move_thing("crate", Pose::from_translation(Vec3::new(0.0, 2.0, 0.0)));
        assert!(world.pin("crate", false));
        for _ in 0..90 {
            world.step(&Input::default());
        }
        assert!(world.value("crate.y").unwrap() < 0.6, "let go, it falls");
    }

    #[test]
    fn ways_go_round_what_stands_on_the_floor() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 2.0), Vec3::new(2.0, 1.0, 0.2), [1.0; 3], false);
        world.add_box("step", Vec3::new(-4.0, 0.1, 2.0), Vec3::new(1.0, 0.1, 1.0), [1.0; 3], false);
        world.add_walker("anna", Vec3::new(3.0, 0.0, 2.0), 0.0);
        world.step(&Input::default());
        let ways = world.ways(Vec2::splat(-6.0), Vec2::splat(6.0), 0.2, 0.3, |p| (p.x < 5.0).then_some(0.0));
        assert!(!ways.open_at(Vec2::new(0.0, 2.0)) && !ways.open_at(Vec2::new(5.5, 0.0)), "the wall, and no floor");
        assert!(ways.open_at(Vec2::new(-4.0, 2.0)), "a low step is walked onto");
        assert!(ways.open_at(Vec2::new(3.0, 2.0)), "a person is not part of the ground");
        let route = ways.route(Vec2::ZERO, Vec2::new(0.0, 4.0));
        assert!(route.iter().any(|p| p.x.abs() > 2.2), "{route:?}");
        world.set_solid("wall", false);
        world.step(&Input::default());
        assert!(world.room_at(Vec3::new(0.0, 0.0, 2.0), 0.3), "nothing in the way of it now");
    }

    #[test]
    fn the_hour_passes_and_stands_while_paused() {
        let mut world = flat();
        (world.hour, world.day_seconds) = (Some(23.0), 24.0);
        world.on_step(|w| {
            if w.pressed("KeyP") {
                w.paused = !w.paused;
            }
        });
        // an hour a second, and round past midnight
        let script = "wait 90\nexpect hour > 0.45\nexpect hour < 0.55\nKeyP 1\nwait 120\nexpect hour < 0.56\n\
                      hour 12\nwait 1\nexpect hour 12\nKeyP 1\nwait 60\nexpect hour > 12.9\nexpect hour < 13.1";
        assert_eq!(run_script(world, script), 0);
    }

    #[test]
    fn the_fingerprint_covers_what_is_seen_and_heard() {
        let print = |change: fn(&mut World)| {
            let mut world = flat();
            world.add_player(Vec3::ZERO, 0.0);
            world.add_box("post", Vec3::new(5.0, 1.0, 4.0), Vec3::ONE, [1.0; 3], false);
            world.add_sound("knock", ["a.wav"]);
            world.step(&Input::default());
            change(&mut world);
            world.fingerprint()
        };
        let still = print(|_| {});
        assert_eq!(still, print(|_| {}), "the same twice");
        assert_eq!(still, print(|w| w.eye = Some(Eye::Fixed(Vec3::ONE, Vec3::ZERO))), "a script's camera is not the game's");
        let changes: &[(&str, fn(&mut World))] = &[
            ("camera yaw", |w| w.camera.yaw = 1.0),
            ("camera distance", |w| w.camera.distance = 8.0),
            ("a taken camera", |w| w.camera.fixed = Some((Vec3::ONE, Vec3::ZERO))),
            ("hour", |w| w.hour = Some(2.0)),
            ("the weather", |w| w.weather.rain = 0.5),
            ("a darker night", |w| w.darkness = 0.5),
            ("wet clothes", |w| w.set_worn("post", crate::Worn { soak: 0.5, ..Default::default() })),
            ("facing", |w| w.walkers[0].facing = 1.0),
            ("a model placed", |w| w.place_thing("post", Mat4::from_translation(Vec3::ONE))),
            ("a model changed", |w| w.set_walker_model("player", 0)),
            ("vertices", |w| {
                let mut vertices = w.mesh(0).vertices.clone();
                vertices[0].color = [0.0; 3];
                w.set_vertices(0, vertices);
            }),
            ("a report", |w| w.report("score", 1.0)),
            ("text", |w| w.draw_text("Score 1", Vec2::ZERO, 20.0, [1.0; 4])),
            ("a bar", |w| w.draw_rect(Vec2::ZERO, Vec2::splat(9.0), [1.0; 4])),
            ("a sound", |w| w.play("knock", None, 1.0)),
            ("a sound elsewhere", |w| w.play("knock", Vec3::ONE, 1.0)),
            ("a loop", |w| w.set_loop("knock", None, 0.5)),
            ("a lamp", |w| {
                w.lamps.push(Lamp { at: Vec3::ZERO, color: [1.0; 3], reach: 3.0, room: [Vec3::ZERO; 2], sky: 1.0 })
            }),
            ("paused", |w| w.paused = true),
        ];
        let mut seen = vec![still];
        for (what, change) in changes {
            let now = print(*change);
            assert!(!seen.contains(&now), "{what} is not told apart");
            seen.push(now);
        }
    }

    #[test]
    fn a_thing_flies_as_it_is_told_until_something_stops_it() {
        let mut world = flat();
        world.add_box("kite", Vec3::Y * 5.0, Vec3::splat(0.5), [1.0; 3], true);
        world.add_box("wall", Vec3::new(0.0, 5.0, 6.0), Vec3::new(3.0, 5.0, 0.5), [1.0; 3], false);
        let up = Vec3::Y * 9.81 * DT;
        let fly = |world: &mut World, steps: usize| {
            for _ in 0..steps {
                assert!(world.set_thing_motion("kite", Vec3::Z * 3.0 + up, Vec3::ZERO));
                world.step(&Default::default());
            }
            (world.thing_pose("kite").unwrap().translation, world.thing_motion("kite").unwrap().0)
        };
        let (at, going) = fly(&mut world, 60);
        assert!((at - Vec3::new(0.0, 5.0, 3.0)).length() < 0.1 && (going.z - 3.0).abs() < 0.01, "{at} {going}");
        let (at, going) = fly(&mut world, 120);
        assert!(at.z < 5.1 && going.z < 0.5, "stopped by the wall: {at} {going}");
        assert!(!world.set_thing_motion("wall", Vec3::X, Vec3::ZERO) && world.thing_motion("wall").is_none());
    }

    #[test]
    fn a_thing_laid_to_rest_lies_still_until_it_is_hit() {
        let mut world = flat();
        world.add_box("chest", Vec3::Y * 0.5, Vec3::splat(0.5), [1.0; 3], true);
        world.add_box("ball", Vec3::new(0.0, 0.5, -3.0), Vec3::splat(0.4), [1.0; 3], true);
        let run = |world: &mut World, steps: usize| {
            (0..steps).for_each(|_| world.step(&Default::default()));
            (world.thing_pose("chest").unwrap().translation, world.thing_motion("chest").unwrap().0)
        };
        world.set_thing_motion("chest", Vec3::X * 0.5, Vec3::ZERO);
        assert!(run(&mut world, 1).1.x > 0.1 && world.rest_thing("chest"));
        let (there, going) = run(&mut world, 30);
        assert!(going == Vec3::ZERO, "{going}");
        world.set_thing_motion("ball", Vec3::Z * 8.0, Vec3::ZERO);
        let (at, _) = run(&mut world, 60);
        assert!(at.z > there.z + 0.1, "{at} from {there}");
        assert!(!world.rest_thing("nothing"));
    }

    #[test]
    fn one_who_is_borne_up_comes_down_slowly_and_along() {
        let down = |borne: bool| {
            let mut world = flat();
            world.add_player(Vec3::Y * 30.0, 0.0);
            for step in 1.. {
                if borne && step > 60 {
                    world.bear_up("player", 4.0, Vec3::X * 2.0);
                }
                world.step(&Default::default());
                let m = world.player_motion().unwrap();
                if m.grounded || step > 2000 {
                    return (step, m.feet);
                }
            }
            unreachable!()
        };
        let (fell, _) = down(false);
        let (steps, at) = down(true);
        assert!(fell < 160, "a fall of thirty metres takes {fell} steps");
        // five metres of it before, then four a second
        assert!((350..450).contains(&steps) && (at.x - (steps - 60) as f32 * DT * 2.0).abs() < 0.3, "{steps} steps, to {at}");
    }

    #[test]
    fn a_thing_is_drawn_as_another_mesh_and_stays_where_it_is() {
        let mut world = flat();
        world.add_box("crate", Vec3::Y * 0.5, Vec3::splat(0.5), [1.0; 3], true);
        let had = world.thing_mesh("crate").unwrap();
        let black = world.mesh(had).dyed(|_, _| [0.0; 3]);
        let black = world.add_mesh(black);
        assert_eq!(world.set_thing_mesh("crate", black), Some(had));
        assert_eq!((world.thing_mesh("crate"), world.set_thing_mesh("crate", 999)), (Some(black), None));
        assert_eq!(world.thing_pose("crate").unwrap().translation, Vec3::Y * 0.5);
        assert_eq!(world.thing_mesh("nobody"), None);
    }

    #[test]
    fn going_into_something_is_reported() {
        let mut world = flat();
        world.add_box("wall", Vec3::new(0.0, 1.0, 0.0), Vec3::splat(1.0), [1.0; 3], false);
        world.add_player(Vec3::new(0.0, 0.0, 0.0), 0.0); // starts inside the wall
        for _ in 0..10 {
            world.step(&Input::default());
        }
        assert!(!world.clips.is_empty());
    }

    #[test]
    fn a_mesh_built_up_a_piece_at_a_time_holds_no_more_than_is_in_it() {
        let mut world = World::new();
        let brick = || Mesh::cuboid(Vec3::ONE, [1.0; 3]);
        let mesh = world.add_mesh((0..5).fold(brick(), |wall, n| wall.with(brick(), Pose::from_translation(Vec3::X * n as f32))));
        let whole = world.meshes[mesh].vertices.len();
        world.step(&Input::default());
        let Mesh { vertices, indices, .. } = &world.meshes[mesh];
        assert_eq!((vertices.capacity(), vertices.len(), indices.capacity()), (whole, whole, indices.len()));
    }

    #[test]
    fn a_script_looks_at_a_part_of_a_body_where_its_bone_has_it() {
        let mut world = World::new();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::splat(0.2), [1.0; 3]));
        let hand = crate::body::Part { bone: 0, name: "LeftHand".into(), kind: crate::body::Kind::Hand, joined: None, a: Vec3::ZERO, b: Vec3::X, radius: 0.05, vertices: Vec::new() };
        world.meshes[mesh].parts = vec![hand].into();
        world.add_prop("anna", mesh, Vec3::new(3.0, 0.0, 0.0), ColliderBuilder::ball(0.1));
        world.set_bones("anna", vec![Mat4::from_translation(Vec3::Y * 2.0)]);
        assert_eq!(world.middle_of("anna.LeftHand"), Some(Vec3::new(3.5, 2.0, 0.0)));
        assert_eq!(world.middle_of("anna.RightHand"), None);
    }

    #[test]
    fn a_bone_hung_on_another_goes_where_that_one_is() {
        let mut world = World::new();
        let mesh = world.add_mesh(Mesh::cuboid(Vec3::ONE, [1.0; 3]));
        world.add_static("who", mesh, Mat4::IDENTITY, None);
        let head = Mat4::from_translation(Vec3::Y * 2.0);
        world.set_bones("who", vec![head, Mat4::IDENTITY]);
        let down = Mat4::from_rotation_x(0.1);
        // again and again, and it is no further down; nor is anything done for a bone there is not
        for _ in 0..3 {
            world.hang_bones("who", &[(1, 0, down), (7, 0, down), (1, 9, down)]);
        }
        let bones = &world.things.iter().find(|t| t.name == "who").unwrap().bones;
        assert_eq!(bones[..], [head, head * down]);
        world.hang_bones("nobody", &[(1, 0, down)]);
    }
}
