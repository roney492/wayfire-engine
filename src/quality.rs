//! What a frame is drawn with: samples to a pixel, shadows, the size of the scene and light off what is lit. A game sets
//! `world.quality`; `WAYFIRE_QUALITY="msaa=1 shadows=off scale=0.5"` sets it for one run, over what
//! the game says.

use std::sync::OnceLock;

use crate::{Renderer, World};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub enum Shadows {
    Off,
    /// A shadow map of half the width, with softer and coarser edges.
    Low,
    #[default]
    High,
}

impl Shadows {
    /// The side of the shadow map in texels; with no shadows one lit texel is all that is read.
    pub(crate) fn side(self) -> u32 {
        match self {
            Shadows::Off => 1,
            Shadows::Low => 1024,
            Shadows::High => 2048,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Debug)]
pub struct Quality {
    /// Samples a pixel in the window: 1, its edges smoothed after by `edges`, or 4, which keep thin things
    /// a little finer and take a fifth more time on a weak card.
    pub msaa: u32,
    /// With one sample a pixel, edges are smoothed in the finished picture: most of what 4 samples do
    /// for a small part of what they cost. With 4 it is not asked.
    pub edges: bool,
    pub shadows: Shadows,
    /// The scene is drawn at this share of the window's width and height, 0.25 to 2, and stretched
    /// to it. The game's text is drawn after, and stays sharp.
    pub scale: f32,
    /// Light comes off what it falls on: into shade off sunlit ground, into a room by its door and
    /// windows, and round a room off its walls. Without it shade and rooms are lit evenly, as they are
    /// on low graphics.
    pub bounce: bool,
    /// Hairs over the hair of characters who are near, which without them is as solid as the rest of their
    /// model. There are none on low graphics.
    pub hair: bool,
    /// How much of a sun behind them leaves and grass let through to the eye, 0 to 2: 0 is none, and 1
    /// about as light as they are with the sun on them. In shadow they let none through.
    pub leaf_glow: f32,
    /// Whether the scene is graded as `world.grade` says. Not unless a game asks, as it takes a pass (a third of
    /// a millisecond at 1920x1080 on a weak card), though none while the grade changes nothing.
    pub grade: bool,
}

impl Default for Quality {
    fn default() -> Quality {
        // a phone has no frames to spare for it
        Quality { msaa: 1, edges: true, shadows: Shadows::High, scale: 1.0, bounce: !cfg!(target_os = "android"), hair: !cfg!(target_os = "android"), leaf_glow: 0.7, grade: false }
    }
}

impl Quality {
    /// Set `msaa`, `edges`, `shadows`, `scale`, `bounce`, `hair`, `leaf_glow` or `grade` from words; false if they are not one of those and its value.
    pub(crate) fn set(&mut self, name: &str, value: &str) -> bool {
        match (name, value) {
            ("msaa", "1") => self.msaa = 1,
            ("msaa", "4") => self.msaa = 4,
            ("edges", "off") => self.edges = false,
            ("edges", "on") => self.edges = true,
            ("shadows", "off") => self.shadows = Shadows::Off,
            ("shadows", "low") => self.shadows = Shadows::Low,
            ("shadows", "high") => self.shadows = Shadows::High,
            ("bounce", "off") => self.bounce = false,
            ("bounce", "on") => self.bounce = true,
            ("hair", "off") => self.hair = false,
            ("hair", "on") => self.hair = true,
            ("scale", value) => match value.parse() {
                Ok(scale) if (0.25..=2.0).contains(&scale) => self.scale = scale,
                _ => return false,
            },
            ("grade", "off") => self.grade = false,
            ("grade", "on") => self.grade = true,
            ("leaf_glow", value) => match value.parse() {
                Ok(glow) if (0.0..=2.0).contains(&glow) => self.leaf_glow = glow,
                _ => return false,
            },
            _ => return false,
        }
        true
    }

    /// What a script reads of it: `quality.scale`, or `quality.bounce` as 1 or 0.
    pub(crate) fn value(&self, name: &str) -> Option<f32> {
        Some(match name {
            "msaa" => self.msaa as f32,
            "edges" => self.edges as u8 as f32,
            "shadows" => self.shadows as u8 as f32,
            "scale" => self.scale,
            "bounce" => self.bounce as u8 as f32,
            "leaf_glow" => self.leaf_glow,
            "grade" => self.grade as u8 as f32,
            _ => return None,
        })
    }

    /// With what `name=value` words say, and within what a card takes, as a game may set anything.
    fn over(mut self, said: &str) -> Quality {
        for (name, value) in said.split_whitespace().filter_map(|word| word.split_once('=')) {
            self.set(name, value);
        }
        self.msaa = if self.msaa > 1 { 4 } else { 1 };
        self.scale = if self.scale.is_nan() { 1.0 } else { self.scale.clamp(0.25, 2.0) };
        self.leaf_glow = if self.leaf_glow.is_nan() { 0.0 } else { self.leaf_glow.clamp(0.0, 2.0) };
        self
    }
}

/// What this world is drawn with now.
pub(crate) fn of(world: &World) -> Quality {
    static SAID: OnceLock<String> = OnceLock::new();
    let said = SAID.get_or_init(|| {
        let run = std::env::var("WAYFIRE_QUALITY").unwrap_or_default();
        for word in run.split_whitespace() {
            if !word.split_once('=').is_some_and(|(name, value)| Quality::default().set(name, value)) {
                eprintln!("WAYFIRE_QUALITY: cannot read \"{word}\"");
            }
        }
        // a row of `--bench` has the last word
        run + " " + &std::env::var(crate::bench::ROW).unwrap_or_default()
    });
    drawn_at(world.quality.over(said), world.fullscreen, world.resolution, world.window.1)
}

/// A full screen keeps the screen's own size, so there a lower resolution is fewer lines drawn and
/// stretched to it. In a window it is the window that is made smaller.
fn drawn_at(mut quality: Quality, fullscreen: bool, resolution: Option<[u32; 2]>, screen_lines: u32) -> Quality {
    if let (true, Some([_, lines])) = (fullscreen, resolution) {
        quality.scale = (quality.scale * (lines as f32 / screen_lines as f32).min(1.0)).max(0.25);
    }
    quality
}

/// The pictures a scaled scene is drawn into before it is stretched over the whole one.
pub(crate) struct Scaled {
    size: (u32, u32),
    /// With many samples to a pixel, what is drawn into and then averaged into `one`.
    many: Option<wgpu::TextureView>,
    one: wgpu::TextureView,
    /// `one` without sRGB, as the grading draws into it.
    held: wgpu::TextureView,
    depth: wgpu::TextureView,
    stretch: wgpu::util::TextureBlitter,
    /// In its place with one sample a pixel: the same, with the edges smoothed.
    smooth: Option<(wgpu::RenderPipeline, wgpu::BindGroup)>,
}

impl Renderer {
    /// Build anew what is built for the world's settings, if they have changed. True if so: targets
    /// that the caller keeps must then be made anew. One that tells what each pixel is stays as it is.
    pub(crate) fn fit(&mut self, world: &World) -> bool {
        self.fit_by(world, true)
    }

    /// The same for a window, where no picture waits: for another number of samples to a pixel it
    /// goes on drawing with the number it has, while what the other takes is built on a thread of its
    /// own, and takes that when it is done.
    pub(crate) fn fit_soon(&mut self, world: &World) -> bool {
        self.fit_by(world, false)
    }

    fn fit_by(&mut self, world: &World, wait: bool) -> bool {
        let quality = of(world);
        if self.ids {
            return false;
        }
        // with a light of the game's own the depth of a scene is let go once drawn: a target of another kind
        let lone = world.light.is_some();
        let another = world.made != self.world;
        if another || self.shadow_side != quality.shadows.side() {
            let there = self.there.take();
            *self = Renderer::made(self.card_again(), quality.msaa, false, quality.shadows.side());
            self.lone = lone;
            self.world = world.made;
            if !another {
                // the pictures are the same ones; another world has its own, and those of the last are let go
                self.there = there.into();
            }
            return true;
        }
        let mut changed = std::mem::replace(&mut self.lone, lone) != lone;
        // (one begun for a number no longer asked for is left to end by itself)
        let begun = self.soon.take().filter(|(samples, _)| *samples == quality.msaa).map(|(_, building)| building);
        if self.samples != quality.msaa {
            let building = begun.unwrap_or_else(|| self.sample_soon(quality.msaa));
            if wait || building.is_finished() {
                let made = building.join().unwrap_or_else(|panic| std::panic::resume_unwind(panic));
                self.resample(made, quality.msaa);
                changed = true;
            } else {
                self.soon = Some((quality.msaa, building));
            }
        }
        if changed {
            self.scaled = None;
        }
        changed
    }

    /// A frame of the world, its scene at the size the settings ask for.
    pub(crate) fn draw(
        &mut self,
        world: &World,
        size: (u32, u32),
        color: &wgpu::TextureView,
        resolve: Option<&wgpu::TextureView>,
        ids: Option<&wgpu::TextureView>,
        depth: &wgpu::TextureView,
    ) {
        // with one sample there is nothing to average: straight into the picture
        let (color, resolve) = match resolve {
            Some(onto) if self.samples == 1 => (onto, None),
            _ => (color, resolve),
        };
        let Quality { scale, edges, .. } = of(world);
        let grade = crate::grade::of(world);
        // what each pixel is, is told at the size asked for
        let whole = ids.is_some();
        let edges = edges && self.samples == 1 && !whole;
        if (scale == 1.0 && !edges) || whole {
            let Some(grade) = grade else { return self.draw_scene(world, size, color, resolve, ids, depth) };
            let grader = self.grader(size, grade);
            let (into, averaged) = match resolve {
                Some(_) => (color, Some(grader.takes())),
                None => (grader.takes(), None),
            };
            self.draw_scene(world, size, into, averaged, ids, depth);
            let mut encoder = self.device.create_command_encoder(&Default::default());
            self.grade(&mut encoder, &grader, resolve.unwrap_or(color), false);
            self.queue.submit([encoder.finish()]);
            self.grader = Some(grader);
            return;
        }
        let most = self.device.limits().max_texture_dimension_2d;
        let share = |side: u32| ((side as f32 * scale).round() as u32).clamp(1, most);
        let small = (share(size.0), share(size.1));
        let kept = self.scaled.take().filter(|kept| kept.size == small && kept.smooth.is_some() == edges);
        let kept = kept.unwrap_or_else(|| self.scaled_to(small, edges));
        let grader = grade.map(|grade| self.grader(small, grade));
        let drawn = grader.as_ref().map_or(&kept.one, |grader| grader.takes());
        let (into, averaged) = match &kept.many {
            Some(many) => (many, Some(drawn)),
            None => (drawn, None),
        };
        self.draw_scene(world, small, into, averaged, None, &kept.depth);
        let mut encoder = self.device.create_command_encoder(&Default::default());
        // before the edges are smoothed, which goes by what is seen
        if let Some(grader) = grader {
            self.grade(&mut encoder, &grader, &kept.held, true);
            self.grader = Some(grader);
        }
        let onto = resolve.unwrap_or(color);
        match &kept.smooth {
            Some((pipeline, group)) => {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: None,
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: onto,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations { load: wgpu::LoadOp::Clear(wgpu::Color::BLACK), store: wgpu::StoreOp::Store },
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(pipeline);
                pass.set_bind_group(0, group, &[]);
                pass.draw(0..3, 0..1);
            }
            None => kept.stretch.copy(&self.device, &mut encoder, &kept.one, onto),
        }
        self.queue.submit([encoder.finish()]);
        self.scaled = Some(kept);
    }

    /// What smooths the edges of `one`.
    fn smoother(&self, one: &wgpu::TextureView) -> (wgpu::RenderPipeline, wgpu::BindGroup) {
        let shader = self.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: None,
            source: wgpu::ShaderSource::Wgsl(include_str!("edges.wgsl").into()),
        });
        let pipeline = self.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState { module: &shader, entry_point: Some("vs"), compilation_options: Default::default(), buffers: &[] },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(self.format.into())],
            }),
            primitive: Default::default(),
            depth_stencil: None,
            multisample: Default::default(),
            multiview_mask: None,
            cache: self.kept.as_ref().map(|(cache, _)| cache),
        });
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: wgpu::BindingResource::TextureView(one) },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::Sampler(&sampler) },
            ],
        });
        (pipeline, group)
    }

    fn scaled_to(&self, size: (u32, u32), edges: bool) -> Scaled {
        let usage = wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING;
        let picture = crate::render::target(&self.device, size, self.format, usage);
        let one = picture.create_view(&Default::default());
        let held = picture.create_view(&wgpu::TextureViewDescriptor { format: Some(self.format.remove_srgb_suffix()), ..Default::default() });
        Scaled {
            size,
            smooth: edges.then(|| self.smoother(&one)),
            many: (self.samples > 1).then(|| self.color_view(size.0, size.1)),
            one,
            held,
            depth: self.depth_view(size.0, size.1),
            stretch: wgpu::util::TextureBlitterBuilder::new(&self.device, self.format)
                .sample_type(wgpu::FilterMode::Linear)
                .build(),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_run_sets_quality_over_the_game_and_within_what_a_card_takes() {
        let game = Quality { msaa: 8, edges: true, shadows: Shadows::Low, scale: f32::NAN, bounce: true, hair: true, leaf_glow: 9.0, grade: true };
        assert_eq!(game.over(""), Quality { msaa: 4, edges: true, shadows: Shadows::Low, scale: 1.0, bounce: true, hair: true, leaf_glow: 2.0, grade: true });
        let run = game.over("shadows=off scale=0.5 msaa=1 size=64x64 graphics=low scale=9 bounce=off hair=off edges=off leaf_glow=0.5 leaf_glow=-1 grade=off");
        assert_eq!(run, Quality { msaa: 1, edges: false, shadows: Shadows::Off, scale: 0.5, bounce: false, hair: false, leaf_glow: 0.5, grade: false });
        assert!(!Quality::default().set("msaa", "2") && !Quality::default().set("shadows", "medium"));
    }

    #[test]
    fn a_lower_resolution_draws_fewer_lines_only_on_a_full_screen() {
        let drawn = |full, lines| drawn_at(Quality::default(), full, Some([0, lines]), 1080).scale;
        assert_eq!(drawn(true, 540), 0.5);
        assert_eq!(drawn(false, 540), 1.0);
        // more than the screen has is what the screen has, and very few are no fewer than a quarter
        assert_eq!((drawn(true, 2160), drawn(true, 90)), (1.0, 0.25));
    }

    /// Leaves and grass between the eye and a low sun are lighter and warmer for it, and in shade, with the
    /// sun behind the eye, or with the setting at 0, just as they were.
    #[test]
    #[ignore = "needs a graphics card: cargo test --release -- --ignored"]
    fn a_sun_behind_leaves_comes_through_them_and_not_in_shade() {
        use rapier3d::glamx::{Mat4, Quat, Vec3};
        let sun = crate::day::at_hour(7.5).to_light;
        for look in [crate::Look::Foliage, crate::Look::Grass] {
            let mut world = World::new();
            world.hour = Some(7.5);
            // a sheet square across the way to the sun, a third of its picture leaf: one much more solid is not
            // taken for leaves, as its small copies have no holes
            let picture = crate::RgbaImage::from_fn(64, 64, |x, _| image::Rgba([90, 130, 50, if x < 20 { 255 } else { 0 }]));
            let mut mesh = crate::Mesh::cuboid(Vec3::new(1.5, 1.5, 0.01), [1.0; 3]);
            mesh.material = Some(world.add_material(picture));
            let mesh = world.add_mesh(mesh);
            let at = Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Z, sun), sun * 4.0);
            world.add_batch(crate::Batch { name: "leaves".into(), levels: vec![(mesh, 100.0)], instances: vec![at], look, shadows: false });
            let mut renderer = Renderer::offscreen();
            // the mean red, green and blue of the leaves
            let mut seen = |world: &mut World, glow: f32| {
                world.quality.leaf_glow = glow;
                let frame = renderer.capture(world, 160, 90);
                let leaves: Vec<_> = (0..frame.ids.len()).filter(|&i| frame.ids[i] == 1).map(|i| &frame.rgba[4 * i..4 * i + 3]).collect();
                assert!(leaves.len() > 500, "not seen: {}", leaves.len());
                [0, 1, 2].map(|k| leaves.iter().map(|p| f32::from(p[k])).sum::<f32>() / leaves.len() as f32)
            };
            world.camera.fixed = Some((Vec3::ZERO, sun * 4.0));
            let (off, on) = (seen(&mut world, 0.0), seen(&mut world, 0.7));
            assert!(on[0] > off[0] + 15.0 && on[1] > off[1] + 10.0, "against the sun: {off:?} and {on:?}");
            assert!(on[0] - off[0] > 2.0 * (on[2] - off[2]), "and warmer: {off:?} and {on:?}");
            world.camera.fixed = Some((sun * 8.0, sun * 4.0));
            assert_eq!(seen(&mut world, 0.0), seen(&mut world, 0.7), "with the sun behind the eye");
            world.camera.fixed = Some((Vec3::ZERO, sun * 4.0));
            let slab = world.add_mesh(crate::Mesh::cuboid(Vec3::new(6.0, 6.0, 0.5), [1.0; 3]));
            world.add_static("slab", slab, Mat4::from_rotation_translation(Quat::from_rotation_arc(Vec3::Z, sun), sun * 9.0), None);
            // (the slab is a thing, and has its number before the leaves')
            let mut shaded = |glow: f32| {
                world.quality.leaf_glow = glow;
                let frame = renderer.capture(&world, 160, 90);
                (0..frame.ids.len()).filter(|&i| frame.ids[i] == 2).map(|i| frame.rgba[4 * i..4 * i + 4].to_vec()).collect::<Vec<_>>()
            };
            let (off, on) = (shaded(0.0), shaded(0.7));
            assert!(off.len() > 500 && off == on, "in shade");
        }
    }

    #[test]
    fn a_script_sets_the_quality_and_reads_it() {
        let script = "expect quality.leaf_glow > 0\nquality leaf_glow=0 bounce=off\nexpect quality.leaf_glow 0\nexpect quality.bounce 0\n";
        assert_eq!(crate::run_script(World::new(), script), 0);
        assert!(crate::script::parse("quality leaf_glow=9").is_err() && crate::script::parse("quality").is_err());
    }
}
