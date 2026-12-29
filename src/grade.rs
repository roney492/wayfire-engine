//! The colours of the finished scene, set as a photograph's are: lighter or darker, stronger, warmer, with a
//! tint for what is dark and one for what is light. A game sets `world.grade`, and may fade it by the hour or
//! the weather. The game's text and pictures are drawn after, and keep their colours. It is worked out into a
//! small table that the card reads once a pixel; a grade that changes nothing makes no pass at
//! all, and none is made unless `world.quality.grade` is on.

use crate::{Renderer, World, quality};

/// Entries along each side of the table.
const SIDE: usize = 17;
/// Settings are taken to the nearest of this many to 1: finer is not to be seen, and a slow fade then makes
/// the table anew only when it differs.
const FINE: f32 = 512.0;
/// How much of what one sees is in red, green and blue.
const SEEN: [f32; 3] = [0.2126, 0.7152, 0.0722];

/// How the finished scene is coloured. As it comes, it changes nothing.
#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Grade {
    /// Lighter above 0 and darker below, in a camera's stops, -3 to 3. White stays white and black black.
    pub exposure: f32,
    /// Light and dark further apart above 1 and nearer below, 0.5 to 2.
    pub contrast: f32,
    /// 0 is grey, 1 as it was, and at most 2.
    pub saturation: f32,
    /// Toward orange above 0 and toward blue below, -1 to 1; as light as before, and white stays white.
    pub warmth: f32,
    /// What the dark parts are multiplied by, and the light ones: red, green and blue, 0 to 2, 1 being as it
    /// was. What is between takes little of either.
    pub shadows: [f32; 3],
    pub highlights: [f32; 3],
}

impl Default for Grade {
    fn default() -> Grade {
        Grade { exposure: 0.0, contrast: 1.0, saturation: 1.0, warmth: 0.0, shadows: [1.0; 3], highlights: [1.0; 3] }
    }
}

/// From what a picture holds to light, and back.
fn light(c: f32) -> f32 {
    if c <= 0.04045 { c / 12.92 } else { ((c + 0.055) / 1.055).powf(2.4) }
}

fn held(l: f32) -> f32 {
    if l <= 0.0031308 { l * 12.92 } else { 1.055 * l.powf(1.0 / 2.4) - 0.055 }
}

impl Grade {
    /// This grade a share of the way to another: 0 is this one and 1 the other.
    pub fn toward(self, other: Grade, by: f32) -> Grade {
        let by = by.clamp(0.0, 1.0);
        let mix = |a: f32, b: f32| a + (b - a) * by;
        let each = |a: [f32; 3], b: [f32; 3]| std::array::from_fn(|i| mix(a[i], b[i]));
        Grade {
            exposure: mix(self.exposure, other.exposure),
            contrast: mix(self.contrast, other.contrast),
            saturation: mix(self.saturation, other.saturation),
            warmth: mix(self.warmth, other.warmth),
            shadows: each(self.shadows, other.shadows),
            highlights: each(self.highlights, other.highlights),
        }
    }

    /// Within what it can be, and in steps too small to see.
    fn stepped(self) -> Grade {
        let plain = Grade::default();
        let fit = |v: f32, low: f32, high: f32, plain: f32| if v.is_nan() { plain } else { (v.clamp(low, high) * FINE).round() / FINE };
        Grade {
            exposure: fit(self.exposure, -3.0, 3.0, plain.exposure),
            contrast: fit(self.contrast, 0.5, 2.0, plain.contrast),
            saturation: fit(self.saturation, 0.0, 2.0, plain.saturation),
            warmth: fit(self.warmth, -1.0, 1.0, plain.warmth),
            shadows: self.shadows.map(|v| fit(v, 0.0, 2.0, 1.0)),
            highlights: self.highlights.map(|v| fit(v, 0.0, 2.0, 1.0)),
        }
    }

    /// What of it goes for one colour (0 red, 1 green, 2 blue) whatever the others are.
    fn curve(&self, colour: usize, c: f32) -> f32 {
        const MIDDLE: f32 = 0.45;
        let turned = [0.3, 0.0, -0.45].map(|by: f32| (by * self.warmth).exp2());
        // a warm grey is as light as it was
        let more = self.exposure.exp2() * turned[colour] / turned.iter().zip(SEEN).map(|(t, s)| t * s).sum::<f32>();
        let l = light(c);
        let c = held((l * more / (1.0 + (more - 1.0) * l)).min(1.0));
        if c < MIDDLE {
            MIDDLE * (c / MIDDLE).powf(self.contrast)
        } else {
            1.0 - (1.0 - MIDDLE) * ((1.0 - c) / (1.0 - MIDDLE)).powf(self.contrast)
        }
    }

    /// The rest of it, for a colour that has been through the curves.
    fn tinted(&self, c: [f32; 3]) -> [f32; 3] {
        let bright = c.iter().zip(SEEN).map(|(c, s)| c * s).sum::<f32>();
        let (dark, light) = ((1.0 - bright).powi(2), bright * bright);
        std::array::from_fn(|i| {
            let own = bright + (c[i] - bright) * self.saturation;
            (own * (1.0 + (self.shadows[i] - 1.0) * dark + (self.highlights[i] - 1.0) * light)).clamp(0.0, 1.0)
        })
    }

    /// The table: for red, then green, then blue from none to all, ten bits of each.
    fn table(&self) -> Vec<u32> {
        let curves: [[f32; SIDE]; 3] = std::array::from_fn(|i| std::array::from_fn(|n| self.curve(i, n as f32 / (SIDE - 1) as f32)));
        let mut table = Vec::with_capacity(SIDE * SIDE * SIDE);
        for b in curves[2] {
            for g in curves[1] {
                for r in curves[0] {
                    let [r, g, b] = self.tinted([r, g, b]).map(|c| (c * 1023.0).round() as u32);
                    table.push(r | g << 10 | b << 20 | 3 << 30);
                }
            }
        }
        table
    }

    /// What a script reads of it: `grade.warmth`, `grade.shadows.r`.
    pub(crate) fn value(&self, name: &str) -> Option<f32> {
        let of = |c: [f32; 3], name: &str| ["r", "g", "b"].iter().position(|n| *n == name).map(|i| c[i]);
        match name.split_once('.') {
            Some(("shadows", name)) => of(self.shadows, name),
            Some(("highlights", name)) => of(self.highlights, name),
            Some(_) => None,
            None => match name {
                "exposure" => Some(self.exposure),
                "contrast" => Some(self.contrast),
                "saturation" => Some(self.saturation),
                "warmth" => Some(self.warmth),
                _ => None,
            },
        }
    }
}

/// The grade this world is drawn with now, or none where that changes nothing.
pub(crate) fn of(world: &World) -> Option<Grade> {
    let grade = world.grade.stepped();
    (quality::of(world).grade && grade != Grade::default()).then_some(grade)
}

/// What a scene is graded with, made when first wanted.
pub(crate) struct Grader {
    /// Onto a picture that takes light, and onto one that takes what it is to hold, which is quicker.
    pipelines: [wgpu::RenderPipeline; 2],
    layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    table: wgpu::Texture,
    /// The grade that is in the table.
    of: Option<Grade>,
    /// What the scene is drawn into in place of where it was to go, and the pass's bindings to it.
    from: Option<((u32, u32), wgpu::TextureView, wgpu::BindGroup)>,
}

impl Grader {
    fn new(device: &wgpu::Device, format: wgpu::TextureFormat) -> Grader {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("grade.wgsl").into()),
        });
        let picture = |view_dimension| wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: true },
            view_dimension,
            multisampled: false,
        };
        let kinds = [
            picture(wgpu::TextureViewDimension::D2),
            picture(wgpu::TextureViewDimension::D3),
            wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
        ];
        let mut binding = 0..;
        let entries = kinds.map(|ty| wgpu::BindGroupLayoutEntry {
            binding: binding.next().unwrap_or(0),
            visibility: wgpu::ShaderStages::FRAGMENT,
            ty,
            count: None,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor { label: None, entries: &entries });
        let whole = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipelines = [("fs", format), ("fs_held", format.remove_srgb_suffix())].map(|(entry, format)| device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: Some(&whole),
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some(entry),
                compilation_options: Default::default(),
                targets: &[Some(format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: None,
        }));
        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let side = SIDE as u32;
        let table = device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: side, height: side, depth_or_array_layers: side },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D3,
            format: wgpu::TextureFormat::Rgb10a2Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
            texture_binding_view_dimension: None,
        });
        Grader { pipelines, layout, sampler, table, of: None, from: None }
    }

    /// Where the scene goes that is to be graded.
    pub(crate) fn takes(&self) -> &wgpu::TextureView {
        &self.from.as_ref().expect("made with the grader").1
    }
}

impl Renderer {
    /// The grader for a scene of this size, with this grade in its table: taken out, to be put back.
    pub(crate) fn grader(&mut self, size: (u32, u32), grade: Grade) -> Grader {
        let mut grader = self.grader.take().unwrap_or_else(|| Grader::new(&self.device, self.format));
        if grader.of != Some(grade) {
            let side = SIDE as u32;
            self.queue.write_texture(
                grader.table.as_image_copy(),
                bytemuck::cast_slice(&grade.table()),
                wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * side), rows_per_image: Some(side) },
                grader.table.size(),
            );
            grader.of = Some(grade);
        }
        if grader.from.as_ref().is_none_or(|(kept, ..)| *kept != size) {
            let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
            let scene = crate::render::target(&self.device, size, self.format, usage);
            let raw = scene.create_view(&wgpu::TextureViewDescriptor { format: Some(self.format.remove_srgb_suffix()), ..Default::default() });
            let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &grader.layout,
                entries: &[
                    wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(&raw) },
                    wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&grader.table.create_view(&Default::default())) },
                    wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&grader.sampler) },
                ],
            });
            grader.from = Some((size, scene.create_view(&Default::default()), group));
        }
        grader
    }

    /// What `grader` took, graded, onto a picture of its size; `held` if that is a view of it without sRGB.
    pub(crate) fn grade(&self, encoder: &mut wgpu::CommandEncoder, grader: &Grader, onto: &wgpu::TextureView, held: bool) {
        let Some((_, _, group)) = &grader.from else { return };
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            label: None,
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: onto,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: self.grade_times(),
            occlusion_query_set: None,
            multiview_mask: None,
        });
        pass.set_pipeline(&grader.pipelines[usize::from(held)]);
        pass.set_bind_group(0, group, &[]);
        pass.draw(0..3, 0..1);
        drop(pass);
        self.tell_grade_times(encoder);
    }
}

#[cfg(test)]
mod tests {
    use rapier3d::glamx::Vec3;

    use super::*;
    use crate::Quality;

    /// A grade with something of everything.
    const DUSK: Grade =
        Grade { exposure: 0.4, contrast: 1.2, saturation: 1.15, warmth: 0.4, shadows: [0.95, 1.0, 1.15], highlights: [1.0, 0.97, 0.88] };

    /// The grade of one colour with no table between.
    fn exact(grade: &Grade, c: [f32; 3]) -> [f32; 3] {
        grade.tinted(std::array::from_fn(|i| grade.curve(i, c[i])))
    }

    #[test]
    fn a_plain_grade_is_none_and_the_table_is_near_the_sum_it_stands_for() {
        let mut world = World::new();
        world.quality.grade = true;
        assert!(of(&world).is_none(), "nothing asked for");
        world.grade.contrast = 1.0004;
        assert!(of(&world).is_none(), "nor anything that could be seen");
        world.grade = DUSK;
        assert!(of(&world).is_some());
        world.quality = Quality::default();
        assert!(of(&world).is_none(), "nor unless a game asks");

        let plain = Grade::default();
        for c in [[0.0, 0.0, 0.0], [0.2, 0.5, 0.9], [1.0, 1.0, 1.0]] {
            let got = exact(&plain, c);
            assert!((0..3).all(|i| (got[i] - c[i]).abs() < 1e-3), "{c:?} came out {got:?}");
        }
        for grade in [DUSK, Grade { exposure: -0.5, saturation: 0.8, warmth: -0.5, ..plain }] {
            let table = grade.table();
            let at = |r: usize, g: usize, b: usize| {
                let p = table[r + SIDE * (g + SIDE * b)];
                [p & 1023, p >> 10 & 1023, p >> 20 & 1023].map(|c| c as f32 / 1023.0)
            };
            let (mut worst, mut sum) = (0f32, 0f32);
            for n in 0..4096 {
                let c = [n & 15, n >> 4 & 15, n >> 8].map(|v| (v as f32 + 0.5) / 16.0);
                let cell = c.map(|c| (c * (SIDE - 1) as f32) as usize);
                let part: [f32; 3] = std::array::from_fn(|i| c[i] * (SIDE - 1) as f32 - cell[i] as f32);
                let mut read = [0.0; 3];
                for corner in 0..8 {
                    let on = [corner & 1, corner >> 1 & 1, corner >> 2];
                    let weight: f32 = (0..3).map(|i| if on[i] == 1 { part[i] } else { 1.0 - part[i] }).product();
                    let found = at(cell[0] + on[0], cell[1] + on[1], cell[2] + on[2]);
                    (0..3).for_each(|i| read[i] += found[i] * weight);
                }
                let want = exact(&grade, c);
                for i in 0..3 {
                    let off = (read[i] - want[i]).abs() * 255.0;
                    (worst, sum) = (worst.max(off), sum + off);
                }
            }
            // the most is where a colour as strong as can be is cut off at none or all of red, green or blue
            let mean = sum / (3.0 * 4096.0);
            assert!(mean < 0.4 && worst < 6.0, "{mean:.2} steps of eight bits off, and {worst:.2} at the most");
        }
    }

    #[test]
    fn a_grade_does_what_its_words_say_and_fades() {
        let grey = [0.4; 3];
        let with = |change: fn(&mut Grade)| {
            let mut grade = Grade::default();
            change(&mut grade);
            grade
        };
        let lighter = with(|g| g.exposure = 1.0);
        assert!(exact(&lighter, grey)[1] > 0.5 && exact(&lighter, [1.0; 3])[1] > 0.999, "and white is still white");
        let strong = with(|g| g.contrast = 1.5);
        assert!(exact(&strong, [0.2; 3])[0] < 0.18 && exact(&strong, [0.8; 3])[0] > 0.82);
        let [r, _, b] = exact(&with(|g| g.warmth = 0.5), grey);
        assert!(r > 0.41 && b < 0.38, "warm: {r} {b}");
        let [r, g, b] = exact(&with(|g| g.saturation = 0.0), [0.8, 0.3, 0.1]);
        assert!((r - g).abs() < 1e-5 && (g - b).abs() < 1e-5);
        let blue = with(|g| g.shadows = [0.8, 0.9, 1.3]);
        let (dark, bright) = (exact(&blue, [0.1; 3]), exact(&blue, [0.9; 3]));
        assert!(dark[2] / dark[0] > 1.4 && bright[2] / bright[0] < 1.02, "the dark is blue and the light is not");
        assert_eq!(Grade::default().toward(DUSK, 1.0).stepped(), DUSK.stepped());
        assert!((Grade::default().toward(DUSK, 0.5).warmth - 0.2).abs() < 1e-6);
        assert_eq!(Grade { exposure: f32::NAN, ..Grade::default() }.stepped(), Grade::default());
    }

    /// A box on grass under the sky of a morning, with a mark of the game's own on the screen.
    fn scene() -> World {
        let mut world = World::new();
        world.hour = Some(9.0);
        let mesh = world.add_mesh(crate::Mesh::cuboid(Vec3::new(4.0, 1.0, 4.0), [0.3, 0.4, 0.2]));
        world.add_batch(crate::Batch {
            name: "box".into(),
            levels: vec![(mesh, 100.0)],
            instances: vec![rapier3d::glamx::Mat4::IDENTITY],
            look: crate::Look::Plain,
            shadows: false,
        });
        world.camera.fixed = Some((Vec3::new(0.0, 3.0, -9.0), Vec3::new(0.0, 2.5, 0.0)));
        world.draw_rect(crate::math::Vec2::new(40.0, 40.0), crate::math::Vec2::new(240.0, 120.0), [0.2, 0.5, 0.8, 1.0]);
        world
    }

    /// With each way of drawing there is: the scene is graded and what the game writes on it is not, and
    /// without a grade, or with grading off, not a pixel differs.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn the_scene_is_graded_however_it_is_drawn_and_the_text_is_not() {
        let mut world = scene();
        let mut drawn = Renderer::try_offscreen(4).unwrap();
        for (what, quality, close) in [
            ("one sample", Quality { edges: false, ..Quality::default() }, true),
            ("smoothed edges", Quality::default(), false),
            ("four samples", Quality { msaa: 4, ..Quality::default() }, true),
            ("half the size", Quality { scale: 0.5, ..Quality::default() }, false),
            ("half the size of four", Quality { scale: 0.5, msaa: 4, ..Quality::default() }, false),
        ] {
            (world.quality, world.grade) = (quality, Grade::default());
            let plain = drawn.capture_as_window(&world, 320, 180);
            world.grade = DUSK;
            world.quality.grade = false;
            assert!(drawn.capture_as_window(&world, 320, 180) == plain, "{what}: off is not as before");
            world.quality.grade = true;
            let graded = drawn.capture_as_window(&world, 320, 180);
            assert_eq!(graded.get_pixel(30, 20), plain.get_pixel(30, 20), "{what}: the text has changed colour");
            check(what, plain.as_raw(), graded.as_raw(), close);
            world.grade = Grade::default();
            assert!(drawn.capture_as_window(&world, 320, 180) == plain, "{what}: it does not go away again");
        }
        // and where it is told what each pixel is
        let mut told = Renderer::offscreen();
        let plain = told.capture(&world, 320, 180);
        world.grade = DUSK;
        let graded = told.capture(&world, 320, 180);
        assert!(plain.ids == graded.ids, "what is where has changed");
        check("told", &plain.rgba, &graded.rgba, true);
    }

    /// `after` is `before` graded: pixel by pixel, or where edges are smoothed between, on the whole.
    fn check(what: &str, before: &[u8], after: &[u8], close: bool) {
        let (mut sum, mut worst, mut n) = (0.0, 0f32, 0);
        for (i, (from, got)) in before.chunks(4).zip(after.chunks(4)).enumerate() {
            if i / 320 < 45 && i % 320 < 75 {
                continue; // the game's own mark
            }
            let want = exact(&DUSK.stepped(), std::array::from_fn(|k| f32::from(from[k]) / 255.0));
            for k in 0..3 {
                let off = (f32::from(got[k]) - want[k] * 255.0).abs();
                (sum, worst, n) = (sum + off, worst.max(off), n + 1);
            }
        }
        let mean = sum / n as f32;
        assert!(mean < 1.5, "{what}: {mean:.2} off on the whole");
        assert!(!close || worst < 4.5, "{what}: a pixel is {worst:.1} off");
    }

    /// A sky pulled apart by a strong grade has no step in it that the one before did not have.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_strong_grade_leaves_no_bands_in_the_sky() {
        let mut world = World::new();
        world.hour = Some(9.0);
        (world.quality.edges, world.quality.grade) = (false, true);
        world.camera.fixed = Some((Vec3::new(0.0, 3.0, -9.0), Vec3::new(0.0, 9.0, 0.0)));
        world.grade = Grade { contrast: 2.0, ..Grade::default() };
        let mut drawn = Renderer::try_offscreen(4).unwrap();
        let picture = drawn.capture_as_window(&world, 320, 180);
        // the green of patches 16 wide, down the picture: what the eye makes of the grain
        let rows: Vec<f32> = (0..90).map(|y| (0..64).map(|x| f32::from(picture.get_pixel(x, y).0[1])).sum::<f32>() / 64.0).collect();
        let whole = (rows[89] - rows[0]).abs();
        // a band's edge is a row that goes up more than those before and after it
        let edge = rows.windows(3).map(|r| (r[2] - 2.0 * r[1] + r[0]).abs()).fold(0.0, f32::max);
        assert!(whole > 10.0, "no sky to speak of: {whole:.1}");
        assert!(edge < 0.8, "an edge of {edge:.2} in {whole:.1} over 90 rows");
    }
}
