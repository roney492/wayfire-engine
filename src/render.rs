//! Draws a world: one pipeline that writes colour and, beside it, which thing each pixel is.

use std::path::Path;

use rapier3d::glamx::{Mat4, Vec3, camera};

use crate::{Vertex, World};

const DEPTH: wgpu::TextureFormat = wgpu::TextureFormat::Depth32Float;
const IDS: wgpu::TextureFormat = wgpu::TextureFormat::R32Uint;
const SKY: [f32; 3] = [0.36, 0.55, 0.78];
const TEXTURE: u32 = 1024;
const SHADOW_MAP: u32 = 2048;
/// Half the width of the square round the player that casts shadows, in metres.
const SHADOW_REACH: f32 = 40.0;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Camera {
    view_proj: [[f32; 4]; 4],
    light: [[f32; 4]; 4],
    sun: [f32; 4],
    eye: [f32; 4],
    sky: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct Instance {
    model: [[f32; 4]; 4],
    id: u32,
    ground: u32,
}

struct Uploaded {
    vertices: wgpu::Buffer,
    indices: wgpu::Buffer,
    count: u32,
}

/// A picture read back from the card.
pub struct Frame {
    pub rgba: Vec<u8>,
    /// For each pixel, the thing's index plus one; zero is sky.
    pub ids: Vec<u32>,
}

pub struct Renderer {
    pub(crate) device: wgpu::Device,
    pub(crate) queue: wgpu::Queue,
    pub(crate) format: wgpu::TextureFormat,
    pipeline: wgpu::RenderPipeline,
    shadow_pipeline: wgpu::RenderPipeline,
    shadow_binding: wgpu::BindGroup,
    shadow_map: wgpu::TextureView,
    camera: wgpu::Buffer,
    binding: Option<wgpu::BindGroup>,
    meshes: Vec<Uploaded>,
}

pub(crate) fn projection(eye: Vec3, target: Vec3, aspect: f32) -> Mat4 {
    camera::rh::proj::directx::perspective(60f32.to_radians(), aspect, 0.1, 2000.0) * camera::rh::view::look_at_mat4(eye, target, Vec3::Y)
}

/// The sun's view of the square round `at`, moved in whole texels so shadow edges do not crawl.
fn sun_view(sun: Vec3, at: Vec3) -> Mat4 {
    let view = camera::rh::view::look_at_mat4(sun, Vec3::ZERO, Vec3::Y);
    let texel = 2.0 * SHADOW_REACH / SHADOW_MAP as f32;
    let c = (view.transform_point3(at) / texel).floor() * texel;
    let r = SHADOW_REACH;
    camera::rh::proj::directx::orthographic(c.x - r, c.x + r, c.y - r, c.y + r, -c.z - 100.0, -c.z + 100.0) * view
}

fn buffer(device: &wgpu::Device, size: u64, usage: wgpu::BufferUsages) -> wgpu::Buffer {
    device.create_buffer(&wgpu::BufferDescriptor { label: None, size, usage, mapped_at_creation: false })
}

fn filled(device: &wgpu::Device, queue: &wgpu::Queue, data: &[u8], usage: wgpu::BufferUsages) -> wgpu::Buffer {
    let b = buffer(device, data.len() as u64, usage | wgpu::BufferUsages::COPY_DST);
    queue.write_buffer(&b, 0, data);
    b
}

pub(crate) fn target(device: &wgpu::Device, w: u32, h: u32, format: wgpu::TextureFormat) -> wgpu::Texture {
    device.create_texture(&wgpu::TextureDescriptor {
        label: None,
        size: wgpu::Extent3d { width: w, height: h, depth_or_array_layers: 1 },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format,
        usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::COPY_SRC,
        view_formats: &[],
        texture_binding_view_dimension: None,
    })
}

impl Renderer {
    pub fn offscreen() -> Renderer {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle());
        Renderer::new(&instance, None)
    }

    pub(crate) fn new(instance: &wgpu::Instance, surface: Option<&wgpu::Surface>) -> Renderer {
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: surface,
            ..Default::default()
        }))
        .expect("no graphics adapter");
        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
            .expect("no graphics device");
        let format = match surface {
            Some(s) => s.get_default_config(&adapter, 1, 1).expect("the window cannot be drawn to").format,
            None => wgpu::TextureFormat::Rgba8UnormSrgb,
        };
        let shader = device.create_shader_module(wgpu::include_wgsl!("shader.wgsl"));
        let vertex = wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x3];
        let per_thing = wgpu::vertex_attr_array![
            3 => Float32x4, 4 => Float32x4, 5 => Float32x4, 6 => Float32x4, 7 => Uint32x2
        ];
        let pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &per_thing,
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: Default::default(),
            }),
            multisample: Default::default(),
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("fs"),
                compilation_options: Default::default(),
                targets: &[Some(format.into()), Some(IDS.into())],
            }),
            multiview_mask: None,
            cache: None,
        });
        let camera = buffer(&device, size_of::<Camera>() as u64, wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST);
        let shadow_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: None,
            layout: None,
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_shadow"),
                compilation_options: Default::default(),
                buffers: &[
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Vertex>() as u64,
                        step_mode: wgpu::VertexStepMode::Vertex,
                        attributes: &vertex,
                    }),
                    Some(wgpu::VertexBufferLayout {
                        array_stride: size_of::<Instance>() as u64,
                        step_mode: wgpu::VertexStepMode::Instance,
                        attributes: &per_thing,
                    }),
                ],
            },
            primitive: wgpu::PrimitiveState { cull_mode: Some(wgpu::Face::Back), ..Default::default() },
            depth_stencil: Some(wgpu::DepthStencilState {
                format: DEPTH,
                depth_write_enabled: Some(true),
                depth_compare: Some(wgpu::CompareFunction::Less),
                stencil: Default::default(),
                bias: wgpu::DepthBiasState { constant: 2, slope_scale: 2.0, clamp: 0.0 },
            }),
            multisample: Default::default(),
            fragment: None,
            multiview_mask: None,
            cache: None,
        });
        let shadow_binding = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &shadow_pipeline.get_bind_group_layout(0),
            entries: &[wgpu::BindGroupEntry { binding: 0, resource: camera.as_entire_binding() }],
        });
        let shadow_map = device
            .create_texture(&wgpu::TextureDescriptor {
                label: None,
                size: wgpu::Extent3d { width: SHADOW_MAP, height: SHADOW_MAP, depth_or_array_layers: 1 },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: DEPTH,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
                texture_binding_view_dimension: None,
            })
            .create_view(&Default::default());
        Renderer {
            device,
            queue,
            format,
            pipeline,
            shadow_pipeline,
            shadow_binding,
            shadow_map,
            camera,
            binding: None,
            meshes: Vec::new(),
        }
    }

    /// The four ground pictures as one layered texture with mip levels.
    fn bind(&self, paths: Option<&[std::path::PathBuf; 4]>) -> wgpu::BindGroup {
        let levels = TEXTURE.ilog2() + 1;
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: None,
            size: wgpu::Extent3d { width: TEXTURE, height: TEXTURE, depth_or_array_layers: 4 },
            mip_level_count: levels,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8UnormSrgb,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        texture_binding_view_dimension: None,
        });
        let plain = [[86, 100, 55], [110, 105, 98], [170, 150, 110], [230, 232, 236]];
        for layer in 0..4 {
            let load = |p: &Path| match image::open(p) {
                Ok(img) => Some(img.resize_exact(TEXTURE, TEXTURE, image::imageops::FilterType::Triangle).to_rgba8()),
                Err(e) => {
                    eprintln!("using a plain colour: {}: {e}", p.display());
                    None
                }
            };
            let [r, g, b] = plain[layer];
            let mut picture = paths
                .and_then(|p| load(&p[layer]))
                .unwrap_or_else(|| image::RgbaImage::from_pixel(TEXTURE, TEXTURE, image::Rgba([r, g, b, 255])));
            for level in 0..levels {
                let size = picture.width();
                self.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &texture,
                        mip_level: level,
                        origin: wgpu::Origin3d { x: 0, y: 0, z: layer as u32 },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &picture,
                    wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(4 * size), rows_per_image: Some(size) },
                    wgpu::Extent3d { width: size, height: size, depth_or_array_layers: 1 },
                );
                if size > 1 {
                    picture = image::imageops::resize(&picture, size / 2, size / 2, image::imageops::FilterType::Triangle);
                }
            }
        }
        let view = texture.create_view(&wgpu::TextureViewDescriptor {
            dimension: Some(wgpu::TextureViewDimension::D2Array),
            ..Default::default()
        });
        let sampler = self.device.create_sampler(&wgpu::SamplerDescriptor {
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::Repeat,
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            mipmap_filter: wgpu::MipmapFilterMode::Linear,
            anisotropy_clamp: 8,
            ..Default::default()
        });
        let compare = self.device.create_sampler(&wgpu::SamplerDescriptor {
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            compare: Some(wgpu::CompareFunction::LessEqual),
            ..Default::default()
        });
        self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &self.pipeline.get_bind_group_layout(0),
            entries: &[
                wgpu::BindGroupEntry { binding: 0, resource: self.camera.as_entire_binding() },
                wgpu::BindGroupEntry { binding: 1, resource: wgpu::BindingResource::TextureView(&view) },
                wgpu::BindGroupEntry { binding: 2, resource: wgpu::BindingResource::Sampler(&sampler) },
                wgpu::BindGroupEntry { binding: 3, resource: wgpu::BindingResource::TextureView(&self.shadow_map) },
                wgpu::BindGroupEntry { binding: 4, resource: wgpu::BindingResource::Sampler(&compare) },
            ],
        })
    }

    /// Meshes are sent to the card once, the first time they are seen.
    fn upload(&mut self, world: &World) {
        if self.binding.is_none() {
            self.binding = Some(self.bind(world.textures.as_ref()));
        }
        for mesh in &world.meshes[self.meshes.len()..] {
            self.meshes.push(Uploaded {
                vertices: filled(&self.device, &self.queue, bytemuck::cast_slice(&mesh.vertices), wgpu::BufferUsages::VERTEX),
                indices: filled(&self.device, &self.queue, bytemuck::cast_slice(&mesh.indices), wgpu::BufferUsages::INDEX),
                count: mesh.indices.len() as u32,
            });
        }
    }

    pub(crate) fn draw(
        &mut self,
        world: &World,
        (width, height): (u32, u32),
        color: &wgpu::TextureView,
        ids: &wgpu::TextureView,
        depth: &wgpu::TextureView,
    ) {
        self.upload(world);
        let (eye, at) = world.camera();
        let sun = Vec3::new(0.45, 0.75, -0.35).normalize();
        let camera = Camera {
            light: sun_view(sun * 100.0, at).to_cols_array_2d(),
            sun: sun.extend(0.0).to_array(),
            view_proj: projection(eye, at, width as f32 / height as f32).to_cols_array_2d(),
            eye: eye.extend(1.0).to_array(),
            sky: [SKY[0], SKY[1], SKY[2], 1.0],
        };
        self.queue.write_buffer(&self.camera, 0, bytemuck::bytes_of(&camera));
        let instances: Vec<Instance> = world
            .things
            .iter()
            .enumerate()
            .map(|(i, thing)| {
                let pose = world.physics.bodies[thing.body].position();
                Instance {
                    model: Mat4::from_rotation_translation(pose.rotation, pose.translation).to_cols_array_2d(),
                    id: i as u32 + 1,
                    ground: thing.ground as u32,
                }
            })
            .collect();
        if instances.is_empty() {
            return;
        }
        let instances = filled(&self.device, &self.queue, bytemuck::cast_slice(&instances), wgpu::BufferUsages::VERTEX);

        let mut encoder = self.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: &self.shadow_map,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.shadow_pipeline);
            pass.set_bind_group(0, &self.shadow_binding, &[]);
            self.draw_things(&mut pass, world, &instances);
        }
        {
            let sky = wgpu::Color { r: SKY[0] as f64, g: SKY[1] as f64, b: SKY[2] as f64, a: 1.0 };
            let attach = |view, clear| {
                Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations { load: wgpu::LoadOp::Clear(clear), store: wgpu::StoreOp::Store },
                })
            };
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: None,
                color_attachments: &[attach(color, sky), attach(ids, wgpu::Color::TRANSPARENT)],
                depth_stencil_attachment: Some(wgpu::RenderPassDepthStencilAttachment {
                    view: depth,
                    depth_ops: Some(wgpu::Operations { load: wgpu::LoadOp::Clear(1.0), store: wgpu::StoreOp::Store }),
                    stencil_ops: None,
                }),
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, self.binding.as_ref(), &[]);
            self.draw_things(&mut pass, world, &instances);
        }
        self.queue.submit([encoder.finish()]);
    }

    fn draw_things(&self, pass: &mut wgpu::RenderPass, world: &World, instances: &wgpu::Buffer) {
        pass.set_vertex_buffer(1, instances.slice(..));
        for (i, thing) in world.things.iter().enumerate() {
            let mesh = &self.meshes[thing.mesh];
            pass.set_vertex_buffer(0, mesh.vertices.slice(..));
            pass.set_index_buffer(mesh.indices.slice(..), wgpu::IndexFormat::Uint32);
            pass.draw_indexed(0..mesh.count, 0, i as u32..i as u32 + 1);
        }
    }

    pub(crate) fn depth_view(&self, w: u32, h: u32) -> wgpu::TextureView {
        target(&self.device, w, h, DEPTH).create_view(&Default::default())
    }

    pub(crate) fn id_target(&self, w: u32, h: u32) -> wgpu::Texture {
        target(&self.device, w, h, IDS)
    }

    /// Draw with no window and bring the pixels back.
    pub fn capture(&mut self, world: &World, width: u32, height: u32) -> Frame {
        let color = target(&self.device, width, height, self.format);
        let ids = self.id_target(width, height);
        let depth = self.depth_view(width, height);
        self.draw(
            world,
            (width, height),
            &color.create_view(&Default::default()),
            &ids.create_view(&Default::default()),
            &depth,
        );
        Frame {
            rgba: self.read(&color, width, height),
            ids: bytemuck::pod_collect_to_vec(&self.read(&ids, width, height)),
        }
    }

    fn read(&self, texture: &wgpu::Texture, width: u32, height: u32) -> Vec<u8> {
        let row = (width * 4).next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let staging = buffer(&self.device, (row * height) as u64, wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ);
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
