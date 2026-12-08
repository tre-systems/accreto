//! HDR Rgba16Float scene target + bright-pass + dual-iteration separable Gaussian bloom
//! + ACES Filmic tonemapping composite to the swapchain.

use bytemuck::{Pod, Zeroable};

pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;
const BLOOM_DIV: u32 = 4;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    // x = texel_w, y = texel_h, z = bloom_strength, w = encode_srgb (1.0 or 0.0)
    params: [f32; 4],
}

struct Targets {
    scene_view: wgpu::TextureView,
    bloom_a_view: wgpu::TextureView,
    bloom_b_view: wgpu::TextureView,
    scene_bg: wgpu::BindGroup,
    bloom_a_bg: wgpu::BindGroup,
    bloom_b_bg: wgpu::BindGroup,
    bloom_tex_bg: wgpu::BindGroup,
    bloom_size: (u32, u32),
}

pub struct PostProcess {
    single_layout: wgpu::BindGroupLayout,
    bloom_tex_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,
    uniform_buf: wgpu::Buffer,
    bright_pipeline: wgpu::RenderPipeline,
    blur_h_pipeline: wgpu::RenderPipeline,
    blur_v_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,
    surface_is_srgb: bool,
    targets: Targets,
}

impl PostProcess {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        surface_is_srgb: bool,
        size: (u32, u32),
    ) -> Self {
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Accreto Post Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/post.wgsl").into()),
        });

        let single_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Post Single Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Texture {
                        sample_type: wgpu::TextureSampleType::Float { filterable: true },
                        view_dimension: wgpu::TextureViewDimension::D2,
                        multisampled: false,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });

        let bloom_tex_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Post Bloom Tex Layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Texture {
                    sample_type: wgpu::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu::TextureViewDimension::D2,
                    multisampled: false,
                },
                count: None,
            }],
        });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Post Linear Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Post Uniform Buffer"),
            size: std::mem::size_of::<PostUniform>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let single_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Post Single Pipeline Layout"),
            bind_group_layouts: &[Some(&single_layout)],
            immediate_size: 0,
        });

        let composite_pipe_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Post Composite Pipeline Layout"),
                bind_group_layouts: &[Some(&single_layout), Some(&bloom_tex_layout)],
                immediate_size: 0,
            });

        let make_pipeline = |label: &str,
                             layout: &wgpu::PipelineLayout,
                             entry: &str,
                             format: wgpu::TextureFormat| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(label),
                layout: Some(layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some("vs_full"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(entry),
                    targets: &[Some(wgpu::ColorTargetState {
                        format,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: wgpu::PrimitiveState::default(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                multiview_mask: None,
                cache: None,
            })
        };

        let bright_pipeline = make_pipeline(
            "Post Bright Pass",
            &single_pipe_layout,
            "fs_bright",
            HDR_FORMAT,
        );
        let blur_h_pipeline =
            make_pipeline("Post Blur H", &single_pipe_layout, "fs_blur_h", HDR_FORMAT);
        let blur_v_pipeline =
            make_pipeline("Post Blur V", &single_pipe_layout, "fs_blur_v", HDR_FORMAT);
        let composite_pipeline = make_pipeline(
            "Post Composite",
            &composite_pipe_layout,
            "fs_composite",
            surface_format,
        );

        let targets = Self::create_targets(
            device,
            &single_layout,
            &bloom_tex_layout,
            &sampler,
            &uniform_buf,
            size,
        );

        Self {
            single_layout,
            bloom_tex_layout,
            sampler,
            uniform_buf,
            bright_pipeline,
            blur_h_pipeline,
            blur_v_pipeline,
            composite_pipeline,
            surface_is_srgb,
            targets,
        }
    }

    fn create_targets(
        device: &wgpu::Device,
        single_layout: &wgpu::BindGroupLayout,
        bloom_tex_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        uniform_buf: &wgpu::Buffer,
        size: (u32, u32),
    ) -> Targets {
        let w = size.0.max(1);
        let h = size.1.max(1);
        let bw = (w / BLOOM_DIV).max(1);
        let bh = (h / BLOOM_DIV).max(1);

        let make_tex = |label: &str, tw: u32, th: u32| {
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                label: Some(label),
                size: wgpu::Extent3d {
                    width: tw,
                    height: th,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: HDR_FORMAT,
                usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                    | wgpu::TextureUsages::TEXTURE_BINDING,
                view_formats: &[],
            });
            tex.create_view(&wgpu::TextureViewDescriptor::default())
        };

        let scene_view = make_tex("HDR Scene Target", w, h);
        let bloom_a_view = make_tex("Bloom A Target", bw, bh);
        let bloom_b_view = make_tex("Bloom B Target", bw, bh);

        let make_single_bg = |label: &str, view: &wgpu::TextureView| {
            device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some(label),
                layout: single_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(sampler),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: uniform_buf.as_entire_binding(),
                    },
                ],
            })
        };

        let scene_bg = make_single_bg("Post Scene BG", &scene_view);
        let bloom_a_bg = make_single_bg("Post Bloom A BG", &bloom_a_view);
        let bloom_b_bg = make_single_bg("Post Bloom B BG", &bloom_b_view);

        let bloom_tex_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Post Bloom Tex BG"),
            layout: bloom_tex_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: wgpu::BindingResource::TextureView(&bloom_a_view),
            }],
        });

        Targets {
            scene_view,
            bloom_a_view,
            bloom_b_view,
            scene_bg,
            bloom_a_bg,
            bloom_b_bg,
            bloom_tex_bg,
            bloom_size: (bw, bh),
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        self.targets = Self::create_targets(
            device,
            &self.single_layout,
            &self.bloom_tex_layout,
            &self.sampler,
            &self.uniform_buf,
            size,
        );
    }

    pub fn scene_view(&self) -> &wgpu::TextureView {
        &self.targets.scene_view
    }

    pub fn execute(
        &self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        swapchain_view: &wgpu::TextureView,
        bloom_strength: f32,
    ) {
        let (bw, bh) = self.targets.bloom_size;
        let u = PostUniform {
            params: [
                1.0 / bw.max(1) as f32,
                1.0 / bh.max(1) as f32,
                bloom_strength,
                if self.surface_is_srgb { 0.0 } else { 1.0 },
            ],
        };
        queue.write_buffer(&self.uniform_buf, 0, bytemuck::bytes_of(&u));

        // 1. Bright-pass extract: scene -> bloom_a
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Bloom Bright Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &self.targets.bloom_a_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.bright_pipeline);
            pass.set_bind_group(0, &self.targets.scene_bg, &[]);
            pass.draw(0..3, 0..1);
        }

        // 2. Two separable Gaussian blur passes for smooth wide cinematic bloom
        for _ in 0..2 {
            // Horizontal: bloom_a -> bloom_b
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Bloom Blur H"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.targets.bloom_b_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.blur_h_pipeline);
                pass.set_bind_group(0, &self.targets.bloom_a_bg, &[]);
                pass.draw(0..3, 0..1);
            }

            // Vertical: bloom_b -> bloom_a
            {
                let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Bloom Blur V"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &self.targets.bloom_a_view,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                            store: wgpu::StoreOp::Store,
                        },
                        depth_slice: None,
                    })],
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                    multiview_mask: None,
                });
                pass.set_pipeline(&self.blur_v_pipeline);
                pass.set_bind_group(0, &self.targets.bloom_b_bg, &[]);
                pass.draw(0..3, 0..1);
            }
        }

        // 3. Final ACES Filmic tonemapped composite -> swapchain
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Post Composite Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: swapchain_view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(&self.composite_pipeline);
            pass.set_bind_group(0, &self.targets.scene_bg, &[]);
            pass.set_bind_group(1, &self.targets.bloom_tex_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
