//! Pictures as the card holds them: with their smaller copies, and in blocks of a quarter of the bytes where the
//! card reads those. Making the blocks takes a while, so they are kept in a folder of the player's, by what is in
//! the picture, and read from there the next time.

mod blocks;

use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{Duration, SystemTime};

use image::RgbaImage;

/// Part of every kept picture's name: change it when what is made of a picture changes.
const VERSION: u32 = 2;
/// A kept picture that no game has read for so long is thrown away.
const OLD: Duration = Duration::from_secs(60 * 24 * 60 * 60);
/// Smaller ones than this many texels are made again each time.
const SMALL: u32 = 64 * 64;

/// What a picture is of, and so what of it must be kept well.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) enum Kind {
    /// Colours, and holes in them.
    Colour,
    /// Which way the surface leans: only two of its three numbers go to the card, which works out the third.
    Relief,
    /// Roughness in its green and metalness in its blue.
    Shine,
}

/// What is told of a picture by the bytes in it: 128 bits, so that no two of a game's are taken for one another.
#[derive(Clone, Copy, PartialEq, Eq, Hash, Debug)]
pub(crate) struct Key(u64, u64);

impl Key {
    pub(crate) fn of(bytes: &[u8]) -> Key {
        let (mut a, mut b) = (0xcbf2_9ce4_8422_2325u64, 0x9e37_79b9_7f4a_7c15u64 ^ bytes.len() as u64);
        let mut take = |v: u64| {
            a = (a ^ v).wrapping_mul(0x9fb2_1c65_1e98_df25);
            a ^= a >> 32;
            b = (b.rotate_left(27) ^ v).wrapping_mul(0xd6e8_feb8_6659_fd93);
        };
        let words = bytes.chunks_exact(8);
        let rest = words.remainder();
        words.for_each(|w| take(u64::from_le_bytes(w.try_into().expect("eight"))));
        let mut last = [0; 8];
        last[..rest.len()].copy_from_slice(rest);
        take(u64::from_le_bytes(last));
        Key(a, b ^ b >> 29)
    }

    /// This and something else that what is made depends on.
    pub(crate) fn and(self, other: Key) -> Key {
        Key((self.0 ^ other.0.rotate_left(17)).wrapping_mul(0x9fb2_1c65_1e98_df25), (self.1.rotate_left(31) ^ other.1).wrapping_mul(0xd6e8_feb8_6659_fd93))
    }
}

/// A picture ready for the card.
#[derive(Clone, PartialEq, Debug)]
pub(crate) struct Packed {
    pub(crate) size: (u32, u32),
    /// In blocks, and not texel by texel.
    pub(crate) blocks: bool,
    pub(crate) kind: Kind,
    /// Whether it has no holes in it.
    pub(crate) whole: bool,
    /// Itself and its smaller copies.
    pub(crate) levels: Vec<Vec<u8>>,
}

/// The sizes of a picture and its smaller copies.
fn sizes((width, height): (u32, u32)) -> impl Iterator<Item = (u32, u32)> {
    (0..=width.max(height).ilog2()).map(move |level| ((width >> level).max(1), (height >> level).max(1)))
}

impl Packed {
    /// `blocks` if the card reads them; a picture whose sides are not whole blocks stays as it is.
    pub(crate) fn new(picture: RgbaImage, kind: Kind, blocks: bool) -> Packed {
        let size = picture.dimensions();
        let blocks = blocks && size.0 % 4 == 0 && size.1 % 4 == 0;
        let whole = picture.pixels().all(|p| p[3] == 255);
        let cut_out = picture.pixels().any(|p| p[3] < 250);
        let (mut levels, mut picture) = (Vec::new(), picture);
        if cut_out {
            crate::render::bleed(&mut picture);
        }
        let count = sizes(size).count();
        for level in 0..count {
            let smaller = (level + 1 < count).then(|| crate::render::halved(&picture));
            if cut_out {
                // averaging thins leaves out in the distance; give the small copies some cover back
                for p in picture.pixels_mut() {
                    p.0[3] = (p.0[3] as f32 * (1.0 + level as f32 * 0.22)).min(255.0) as u8;
                }
            }
            levels.push(match (blocks, kind) {
                (true, _) => in_blocks(&picture, kind),
                (false, Kind::Relief) => picture.pixels().flat_map(|p| lean(p.0).map(|v| (v + 0.5) as u8)).collect(),
                (false, _) => picture.into_raw(),
            });
            let Some(smaller) = smaller else { break };
            picture = smaller;
        }
        Packed { size, blocks, kind, whole, levels }
    }

    /// The bytes of a row of texels, or of blocks, in one of its sizes, and how many of those rows there are.
    pub(crate) fn rows(&self, (width, height): (u32, u32)) -> (u32, u32) {
        match (self.blocks, self.kind) {
            (true, _) => (16 * width.div_ceil(4), height.div_ceil(4)),
            (false, Kind::Relief) => (2 * width, height),
            (false, _) => (4 * width, height),
        }
    }

    /// Kept under `name`; that it cannot be is no harm.
    fn keep(&self, folder: &Path, name: &str) -> std::io::Result<()> {
        std::fs::create_dir_all(folder)?;
        // under a name of its own first: another game may be reading, or making the same one
        let making = folder.join(format!("{name}.{}", std::process::id()));
        let mut file = std::fs::File::create(&making)?;
        let head = [self.size.0, self.size.1, self.blocks as u32, self.whole as u32];
        let wrote = file.write_all(bytemuck::cast_slice(&head)).and_then(|()| self.levels.iter().try_for_each(|l| file.write_all(l)));
        drop(file);
        wrote.and_then(|()| std::fs::rename(&making, folder.join(name))).inspect_err(|_| {
            let _ = std::fs::remove_file(&making);
        })
    }

    /// What was kept under `name`, if it is whole.
    fn kept(folder: &Path, name: &str, kind: Kind) -> Option<Packed> {
        let path = folder.join(name);
        let mut file = std::fs::File::open(&path).ok()?;
        let mut head = [0u32; 4];
        file.read_exact(bytemuck::cast_slice_mut(&mut head)).ok()?;
        let [width, height, blocks, whole] = head;
        if !(1..=16384).contains(&width) || !(1..=16384).contains(&height) {
            return None;
        }
        let mut found = Packed { size: (width, height), blocks: blocks == 1, kind, whole: whole == 1, levels: Vec::new() };
        for size in sizes(found.size) {
            let (row, rows) = found.rows(size);
            let mut level = vec![0; (row * rows) as usize];
            file.read_exact(&mut level).ok()?;
            found.levels.push(level);
        }
        if file.read(&mut [0]).ok()? != 0 {
            return None;
        }
        // so that those still in use can be told from the old
        let used = file.metadata().and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > OLD / 4));
        if used {
            let _ = std::fs::File::options().write(true).open(&path).and_then(|f| f.set_modified(SystemTime::now()));
        }
        Some(found)
    }
}

/// A picture for the card, in blocks: the one kept from an earlier run where there is one, and else made from what
/// `read` gives and kept. None where `read` gives none.
pub(crate) fn packed(key: Key, kind: Kind, read: impl FnOnce() -> Option<RgbaImage>) -> Option<Packed> {
    packed_in(folder(), key, kind, read)
}

fn packed_in(folder: Option<&Path>, key: Key, kind: Kind, read: impl FnOnce() -> Option<RgbaImage>) -> Option<Packed> {
    let name = format!("{:016x}{:016x}-{}", key.0, key.1, kind as u8);
    if let Some(found) = folder.and_then(|f| Packed::kept(f, &name, kind)) {
        return Some(found);
    }
    let picture = read()?;
    let small = picture.width() * picture.height() < SMALL;
    let made = Packed::new(picture, kind, true);
    if let Some(folder) = folder.filter(|_| !small) {
        // a full disk or a folder that cannot be written costs time at the next start and nothing else
        let _ = made.keep(folder, &name);
    }
    Some(made)
}

/// Which build of the program this is: what one worked out may not be what another would.
fn build() -> Key {
    static BUILD: OnceLock<Key> = OnceLock::new();
    *BUILD.get_or_init(|| {
        let file = std::env::current_exe().and_then(std::fs::metadata).ok();
        let made = file.as_ref().and_then(|f| f.modified().ok()).and_then(|t| t.duration_since(SystemTime::UNIX_EPOCH).ok());
        let told = [file.map_or(0, |f| f.len()), made.map_or(0, |t| t.as_nanos() as u64)];
        Key::of(bytemuck::cast_slice(&told)).and(Key::of(env!("CARGO_PKG_VERSION").as_bytes()))
    })
}

/// Something slow to work out, which all that `key` is made of says: the bytes kept from an earlier run of this same
/// build, if they are `good`, and else those that `make` gives, kept in the place of another build's.
pub(crate) fn worked_out(key: Key, good: impl Fn(&[u8]) -> bool, make: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    worked_out_in(folder(), key, good, make)
}

fn worked_out_in(folder: Option<&Path>, key: Key, good: impl Fn(&[u8]) -> bool, make: impl FnOnce() -> Vec<u8>) -> Vec<u8> {
    let Some(folder) = folder else { return make() };
    let name = format!("{:016x}{:016x}-w", key.0, key.1);
    let path = folder.join(&name);
    let mine = [build().0, build().1];
    if let Ok(mut bytes) = std::fs::read(&path)
        && bytes.len() >= 32
    {
        let body = bytes.split_off(32);
        let sum = Key::of(&body);
        if bytes == bytemuck::cast_slice::<u64, u8>(&[mine[0], mine[1], sum.0, sum.1]) && good(&body) {
            return body;
        }
    }
    let made = make();
    let sum = Key::of(&made);
    let making = folder.join(format!("{name}.{}", std::process::id()));
    let head = [mine[0], mine[1], sum.0, sum.1];
    let wrote = std::fs::create_dir_all(folder).and_then(|()| std::fs::write(&making, [bytemuck::cast_slice(&head), &made[..]].concat()));
    if wrote.and_then(|()| std::fs::rename(&making, &path)).is_err() {
        // it is worked out again at the next start, and that is all
        let _ = std::fs::remove_file(&making);
    }
    made
}

/// Where pictures made for the card are kept: a folder in the one the system has for what can be made again, or
/// in what `WAYFIRE_CACHE` names; none if that is empty. Asked first before a script's run is given a home of its own.
pub(crate) fn folder() -> Option<&'static Path> {
    static FOLDER: OnceLock<Option<PathBuf>> = OnceLock::new();
    FOLDER
        .get_or_init(|| {
            let var = |v| std::env::var_os(v).filter(|v| !v.is_empty()).map(PathBuf::from);
            let base = match std::env::var_os("WAYFIRE_CACHE") {
                Some(said) if said.is_empty() => return None,
                Some(said) => PathBuf::from(said),
                None if cfg!(test) => std::env::temp_dir().join("wayfire-test-cache"),
                None => var("LOCALAPPDATA")
                    .or_else(|| var("XDG_CACHE_HOME"))
                    .or_else(|| var("HOME").map(|h| h.join(if cfg!(target_os = "macos") { "Library/Caches" } else { ".cache" })))?
                    .join("wayfire-engine"),
            };
            let folder = base.join(format!("pictures-{VERSION}"));
            tidy(&base, &folder);
            Some(folder)
        })
        .as_deref()
}

/// What an older engine kept, and what nobody has read for long, thrown away.
fn tidy(base: &Path, folder: &Path) {
    let within = |f: &Path| std::fs::read_dir(f).into_iter().flatten().flatten().map(|e| e.path()).collect::<Vec<_>>();
    for old in within(base).iter().filter(|p| p.as_path() != folder) {
        if old.file_name().is_some_and(|n| n.to_string_lossy().strip_prefix("pictures-").is_some_and(|v| v.parse::<u32>().is_ok_and(|v| v < VERSION))) {
            let _ = std::fs::remove_dir_all(old);
        }
    }
    for kept in within(folder) {
        if std::fs::metadata(&kept).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().is_ok_and(|e| e > OLD)) {
            let _ = std::fs::remove_file(kept);
        }
    }
}

/// The two numbers of 0 to 255 that a texel of a normal map leans by, of a whole length and never backwards: the
/// third follows from them.
fn lean([x, y, z, _]: [u8; 4]) -> [f32; 2] {
    let [x, y, z] = [x, y, z].map(|v| v as f32 / 127.5 - 1.0);
    let z = z.max(0.0);
    let long = (x * x + y * y + z * z).sqrt();
    if long < 0.01 { [127.5; 2] } else { [x, y].map(|v| (v / long + 1.0) * 127.5) }
}

/// A picture in blocks, by as many hands as there are.
fn in_blocks(picture: &RgbaImage, kind: Kind) -> Vec<u8> {
    let (width, height) = picture.dimensions();
    let (across, down) = (width.div_ceil(4) as usize, height.div_ceil(4) as usize);
    let block = |n: usize| {
        let (left, top) = ((n % across * 4) as u32, (n / across * 4) as u32);
        // past the edge of one smaller than a block, its last texels again
        let texels = std::array::from_fn(|i| picture.get_pixel((left + i as u32 % 4).min(width - 1), (top + i as u32 / 4).min(height - 1)).0);
        match kind {
            Kind::Colour => blocks::colours(&texels),
            // its red is not read, so it goes with the green and costs nothing
            Kind::Shine => blocks::colours(&texels.map(|[_, g, b, _]| [g, g, b, 255])),
            Kind::Relief => {
                let lean = texels.map(lean);
                blocks::pairs(&lean.map(|l| l[0]), &lean.map(|l| l[1]))
            }
        }
    };
    let mut out = vec![[0u8; 16]; across * down];
    let hands = std::thread::available_parallelism().map_or(1, usize::from).min(out.len().div_ceil(256));
    if hands < 2 {
        out.iter_mut().enumerate().for_each(|(n, to)| *to = block(n));
    } else {
        // in small pieces, as some of a picture takes far longer than the rest
        let pieces = std::sync::Mutex::new(out.chunks_mut(128).enumerate());
        std::thread::scope(|s| {
            for _ in 0..hands {
                s.spawn(|| {
                    loop {
                        let Some((k, piece)) = pieces.lock().expect("no hand panics").next() else { break };
                        piece.iter_mut().enumerate().for_each(|(n, to)| *to = block(128 * k + n));
                    }
                });
            }
        });
    }
    out.concat()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_was_worked_out_is_not_worked_out_again_unless_it_was_spoilt() {
        let folder = std::env::temp_dir().join(format!("wayfire-worked-{}", std::process::id()));
        let (key, times) = (Key::of(b"a walk"), std::cell::Cell::new(0));
        let make = || {
            times.set(times.get() + 1);
            vec![7u8; 100]
        };
        for _ in 0..3 {
            assert_eq!(worked_out_in(Some(&folder), key, |b| b.len() == 100, make), [7; 100]);
        }
        assert_eq!(times.get(), 1);
        let file = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
        let mut bytes = std::fs::read(&file).unwrap();
        bytes[60] ^= 1;
        std::fs::write(&file, bytes).unwrap();
        assert_eq!(worked_out_in(Some(&folder), key, |b| b.len() == 100, make), [7; 100]);
        assert_eq!((times.get(), worked_out_in(None, key, |_| true, make).len(), times.get()), (2, 100, 3));
        std::fs::remove_dir_all(folder).unwrap();
    }

    fn picture(side: u32) -> RgbaImage {
        RgbaImage::from_fn(side, side, |x, y| image::Rgba([(x * 3 % 256) as u8, (y * 2 % 256) as u8, ((x + y) % 256) as u8, 255]))
    }

    #[test]
    fn a_picture_is_made_once_and_kept_with_all_its_sizes() {
        let folder = std::env::temp_dir().join(format!("wayfire-kept-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let key = Key::of(b"a picture");
        let made = packed_in(Some(&folder), key, Kind::Colour, || Some(picture(128))).expect("made");
        assert_eq!((made.blocks, made.whole, made.levels.len()), (true, true, 8));
        assert_eq!(made.levels.iter().map(Vec::len).collect::<Vec<_>>(), [16384, 4096, 1024, 256, 64, 16, 16, 16]);
        let again = packed_in(Some(&folder), key, Kind::Colour, || panic!("it is kept"));
        assert_eq!(again.as_ref(), Some(&made));
        // another kind, other bytes and a file cut short are made anew
        assert!(packed_in(Some(&folder), key, Kind::Relief, || None).is_none());
        assert!(packed_in(Some(&folder), Key::of(b"b picture"), Kind::Colour, || None).is_none());
        let file = std::fs::read_dir(&folder).unwrap().next().unwrap().unwrap().path();
        std::fs::File::options().write(true).open(&file).unwrap().set_len(5000).unwrap();
        assert_eq!(packed_in(Some(&folder), key, Kind::Colour, || Some(picture(128))), Some(made));
        // and a folder that cannot be is no harm
        assert!(packed_in(Some(&file.join("no")), key, Kind::Colour, || Some(picture(128))).is_some());
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_picture_not_of_whole_blocks_or_for_a_card_without_them_stays_as_it_is() {
        let odd = Packed::new(picture(6), Kind::Colour, true);
        assert!(!odd.blocks && odd.levels[0] == picture(6).into_raw());
        let plain = Packed::new(picture(8), Kind::Colour, false);
        assert!(!plain.blocks && plain.levels.len() == 4);
        // a relief is two numbers a texel, of a lean of whole length
        let leaning = RgbaImage::from_pixel(8, 8, image::Rgba([255, 128, 255, 255]));
        let relief = Packed::new(leaning, Kind::Relief, false);
        assert_eq!((relief.levels[0].len(), relief.rows((8, 8))), (128, (16, 8)));
        assert_eq!(relief.levels[0][..2], [218, 128], "45 degrees to the right");
    }

    /// Every sort of block, each way of halving one among them, as this card reads them.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn the_card_reads_blocks_as_they_are_read_here() {
        let r = crate::Renderer::offscreen();
        if !r.device.features().contains(wgpu::Features::TEXTURE_COMPRESSION_BC) {
            return;
        }
        let made = blocks::tests::every_way();
        let (width, height) = (4 * made.len() as u32, 4);
        let size = wgpu::Extent3d { width, height, depth_or_array_layers: 1 };
        let texture = r.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Bc7RgbaUnorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * width), rows_per_image: None };
        r.queue.write_texture(texture.as_image_copy(), &made.concat(), layout, size);
        // each texel into a list of numbers
        let code = "@group(0) @binding(0) var blocks: texture_2d<f32>;
            @group(0) @binding(1) var<storage, read_write> to: array<u32>;
            @compute @workgroup_size(1) fn told(@builtin(global_invocation_id) at: vec3u) {
                to[at.x * 16u + at.y] = pack4x8unorm(textureLoad(blocks, vec2u(at.x * 4u + at.y % 4u, at.y / 4u), 0));
            }";
        let module = r.device.create_shader_module(wgpu::ShaderModuleDescriptor { label: None, source: wgpu::ShaderSource::Wgsl(code.into()) });
        let pipeline = r.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: None,
            module: &module,
            entry_point: Some("told"),
            compilation_options: Default::default(),
            cache: None,
        });
        let buffer = |usage| r.device.create_buffer(&wgpu::BufferDescriptor { label: None, size: 64 * made.len() as u64, usage, mapped_at_creation: false });
        let to = buffer(wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC);
        let here = buffer(wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST);
        let bound = r.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&texture.create_view(&Default::default())) },
                wgpu::BindGroupEntry { binding: 1, resource: to.as_entire_binding() },
            ],
        });
        let mut encoder = r.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_compute_pass(&Default::default());
            pass.set_pipeline(&pipeline);
            pass.set_bind_group(0, &bound, &[]);
            pass.dispatch_workgroups(made.len() as u32, 16, 1);
        }
        encoder.copy_buffer_to_buffer(&to, 0, &here, 0, here.size());
        r.queue.submit([encoder.finish()]);
        here.slice(..).map_async(wgpu::MapMode::Read, |r| r.expect("read"));
        r.device.poll(wgpu::PollType::wait_indefinitely()).expect("the graphics device stopped");
        let read: Vec<[u8; 4]> = bytemuck::pod_collect_to_vec(&here.slice(..).get_mapped_range().expect("just mapped"));
        for (n, (block, card)) in made.iter().zip(read.chunks(16)).enumerate() {
            assert_eq!(blocks::tests::read_colours(*block), card, "block {n}, mode {}", u128::from_le_bytes(*block).trailing_zeros());
        }
    }

    #[test]
    #[ignore = "says how long it takes: cargo test --release how_long_a_picture_takes -- --ignored --nocapture"]
    fn how_long_a_picture_takes() {
        let mut seed = 1u32;
        let mut any = move || {
            seed = seed.wrapping_mul(1664525).wrapping_add(1013904223);
            (seed >> 27) as u8
        };
        let rough = RgbaImage::from_fn(1024, 1024, |x, y| image::Rgba([(x / 8) as u8 + any(), (y / 8) as u8 + any(), any() * 3, 255]));
        for kind in [Kind::Colour, Kind::Relief, Kind::Shine] {
            let began = std::time::Instant::now();
            assert!(Packed::new(rough.clone(), kind, true).blocks);
            println!("{kind:?}: {:.0} ms", began.elapsed().as_secs_f32() * 1000.0);
        }
    }

    #[test]
    fn keys_tell_bytes_apart() {
        let keys: std::collections::HashSet<Key> = (0..1000u32).map(|n| Key::of(&n.to_le_bytes())).chain([Key::of(b""), Key::of(&[0; 8]), Key::of(&[0; 9])]).collect();
        assert_eq!(keys.len(), 1003);
        assert_ne!(Key::of(b"a").and(Key::of(b"b")), Key::of(b"b").and(Key::of(b"a")));
    }
}
