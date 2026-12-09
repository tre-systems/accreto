//! HDR Rgba16Float scene target + half-res premultiplied nebula target + 3-level progressive
//! Karis-averaged bloom pyramid (1/2 -> 1/4 -> 1/8) + AgX filmic tonemapping composite.
//!
//! Each pyramid level holds its own dedicated 16-byte uniform buffer (eliminating WebGPU
//! `queue.write_buffer` intra-frame overwrite hazards!) and explicitly `.destroy()`s old
//! `wgpu::Texture`s on resize to avoid VRAM spikes.

use bytemuck::{Pod, Zeroable};

pub const HDR_FORMAT: wgpu::TextureFormat = wgpu::TextureFormat::Rgba16Float;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
struct PostUniform {
    // x = texel_w, y = texel_h, z = bloom_strength, w = encode_srgb (1.0 or 0.0)
    params: [f32; 4],
}

struct Targets {
    // Keep texture handles so we can explicitly `.destroy()` them on resize!
    textures: Vec<wgpu::Texture>,
    scene_view: wgpu::TextureView,
    nebula_half_view: wgpu::TextureView,

    bloom_h_a: wgpu::TextureView,
    bloom_h_b: wgpu::TextureView,
    bloom_q_a: wgpu::TextureView,
    bloom_q_b: wgpu::TextureView,
    bloom_e_a: wgpu::TextureView,
    bloom_e_b: wgpu::TextureView,

    nebula_upsample_bg: wgpu::BindGroup,
    scene_bright_bg: wgpu::BindGroup,
    scene_composite_bg: wgpu::BindGroup,

    bloom_h_a_bg: wgpu::BindGroup,
    bloom_h_b_bg: wgpu::BindGroup,
    bloom_q_a_bg: wgpu::BindGroup,
    bloom_q_b_bg: wgpu::BindGroup,
    bloom_e_a_bg: wgpu::BindGroup,
    bloom_e_b_bg: wgpu::BindGroup,

    bloom_combine_bg: wgpu::BindGroup,
}

impl Targets {
    fn destroy_textures(&mut self) {
        for tex in self.textures.drain(..) {
            tex.destroy();
        }
    }
}

pub struct PostProcess {
    single_layout: wgpu::BindGroupLayout,
    bloom_combine_layout: wgpu::BindGroupLayout,
    sampler: wgpu::Sampler,

    u_full: wgpu::Buffer,
    u_half: wgpu::Buffer,
    u_quarter: wgpu::Buffer,
    u_eighth: wgpu::Buffer,
    u_composite: wgpu::Buffer,

    nebula_upsample_pipeline: wgpu::RenderPipeline,
    bright_pipeline: wgpu::RenderPipeline,
    downsample_pipeline: wgpu::RenderPipeline,
    blur_h_pipeline: wgpu::RenderPipeline,
    blur_v_pipeline: wgpu::RenderPipeline,
    composite_pipeline: wgpu::RenderPipeline,

    surface_is_srgb: bool,
    size: (u32, u32),
    last_bloom_strength: f32,
    targets: Targets,
}

impl PostProcess {
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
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

        let bloom_combine_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("Post Bloom Combine Layout"),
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
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                    wgpu::BindGroupLayoutEntry {
                        binding: 2,
                        visibility: wgpu::ShaderStages::FRAGMENT,
                        ty: wgpu::BindingType::Texture {
                            sample_type: wgpu::TextureSampleType::Float { filterable: true },
                            view_dimension: wgpu::TextureViewDimension::D2,
                            multisampled: false,
                        },
                        count: None,
                    },
                ],
            });

        let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Post Linear Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::ClampToEdge,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });

        let make_ubuf = |label: &str| {
            device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: std::mem::size_of::<PostUniform>() as u64,
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };

        let u_full = make_ubuf("Post U Full");
        let u_half = make_ubuf("Post U Half");
        let u_quarter = make_ubuf("Post U Quarter");
        let u_eighth = make_ubuf("Post U Eighth");
        let u_composite = make_ubuf("Post U Composite");

        let single_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Post Single Pipeline Layout"),
            bind_group_layouts: &[Some(&single_layout)],
            immediate_size: 0,
        });

        let composite_pipe_layout =
            device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Post Composite Pipeline Layout"),
                bind_group_layouts: &[Some(&single_layout), Some(&bloom_combine_layout)],
                immediate_size: 0,
            });

        let premul_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::OneMinusSrcAlpha,
                operation: wgpu::BlendOperation::Add,
            },
        };

        let make_pipeline = |label: &str,
                             layout: &wgpu::PipelineLayout,
                             entry: &str,
                             format: wgpu::TextureFormat,
                             blend: Option<wgpu::BlendState>| {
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
                        blend,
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

        let nebula_upsample_pipeline = make_pipeline(
            "Nebula Half->Full Premul Upsample",
            &single_pipe_layout,
            "fs_nebula_upsample",
            HDR_FORMAT,
            Some(premul_blend),
        );
        let bright_pipeline = make_pipeline(
            "Bloom Bright Pass",
            &single_pipe_layout,
            "fs_bright",
            HDR_FORMAT,
            None,
        );
        let downsample_pipeline = make_pipeline(
            "Bloom Downsample",
            &single_pipe_layout,
            "fs_downsample",
            HDR_FORMAT,
            None,
        );
        let blur_h_pipeline = make_pipeline(
            "Bloom Blur H",
            &single_pipe_layout,
            "fs_blur_h",
            HDR_FORMAT,
            None,
        );
        let blur_v_pipeline = make_pipeline(
            "Bloom Blur V",
            &single_pipe_layout,
            "fs_blur_v",
            HDR_FORMAT,
            None,
        );
        let composite_pipeline = make_pipeline(
            "Post Composite",
            &composite_pipe_layout,
            "fs_composite",
            surface_format,
            None,
        );

        let targets = Self::create_targets(
            device,
            &single_layout,
            &bloom_combine_layout,
            &sampler,
            &u_full,
            &u_half,
            &u_quarter,
            &u_eighth,
            &u_composite,
            size,
        );

        let this = Self {
            single_layout,
            bloom_combine_layout,
            sampler,
            u_full,
            u_half,
            u_quarter,
            u_eighth,
            u_composite,
            nebula_upsample_pipeline,
            bright_pipeline,
            downsample_pipeline,
            blur_h_pipeline,
            blur_v_pipeline,
            composite_pipeline,
            surface_is_srgb,
            size,
            last_bloom_strength: 0.38,
            targets,
        };
        this.upload_level_uniforms(queue, 0.38);
        this
    }

    #[allow(clippy::too_many_arguments)]
    fn create_targets(
        device: &wgpu::Device,
        single_layout: &wgpu::BindGroupLayout,
        bloom_combine_layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        u_full: &wgpu::Buffer,
        u_half: &wgpu::Buffer,
        u_quarter: &wgpu::Buffer,
        u_eighth: &wgpu::Buffer,
        u_composite: &wgpu::Buffer,
        size: (u32, u32),
    ) -> Targets {
        let w = size.0.max(1);
        let h = size.1.max(1);
        let hw = (w / 2).max(1);
        let hh = (h / 2).max(1);
        let qw = (w / 4).max(1);
        let qh = (h / 4).max(1);
        let ew = (w / 8).max(1);
        let eh = (h / 8).max(1);

        let mut textures = Vec::with_capacity(8);
        let mut make_tex = |label: &str, tw: u32, th: u32| {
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
            let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
            textures.push(tex);
            view
        };

        let scene_view = make_tex("HDR Scene Target", w, h);
        let nebula_half_view = make_tex("Half-Res Nebula Target", hw, hh);
        let bloom_h_a = make_tex("Bloom Half A", hw, hh);
        let bloom_h_b = make_tex("Bloom Half B", hw, hh);
        let bloom_q_a = make_tex("Bloom Quarter A", qw, qh);
        let bloom_q_b = make_tex("Bloom Quarter B", qw, qh);
        let bloom_e_a = make_tex("Bloom Eighth A", ew, eh);
        let bloom_e_b = make_tex("Bloom Eighth B", ew, eh);

        let make_bg = |label: &str, view: &wgpu::TextureView, ubuf: &wgpu::Buffer| {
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
                        resource: ubuf.as_entire_binding(),
                    },
                ],
            })
        };

        let nebula_upsample_bg = make_bg("Nebula Upsample BG", &nebula_half_view, u_half);
        let scene_bright_bg = make_bg("Scene Bright BG", &scene_view, u_full);
        let scene_composite_bg = make_bg("Scene Composite BG", &scene_view, u_composite);

        let bloom_h_a_bg = make_bg("Bloom Half A BG", &bloom_h_a, u_half);
        let bloom_h_b_bg = make_bg("Bloom Half B BG", &bloom_h_b, u_half);
        let bloom_q_a_bg = make_bg("Bloom Quarter A BG", &bloom_q_a, u_quarter);
        let bloom_q_b_bg = make_bg("Bloom Quarter B BG", &bloom_q_b, u_quarter);
        let bloom_e_a_bg = make_bg("Bloom Eighth A BG", &bloom_e_a, u_eighth);
        let bloom_e_b_bg = make_bg("Bloom Eighth B BG", &bloom_e_b, u_eighth);

        let bloom_combine_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Bloom Combine BG"),
            layout: bloom_combine_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&bloom_h_a),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&bloom_q_a),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(&bloom_e_a),
                },
            ],
        });

        Targets {
            textures,
            scene_view,
            nebula_half_view,
            bloom_h_a,
            bloom_h_b,
            bloom_q_a,
            bloom_q_b,
            bloom_e_a,
            bloom_e_b,
            nebula_upsample_bg,
            scene_bright_bg,
            scene_composite_bg,
            bloom_h_a_bg,
            bloom_h_b_bg,
            bloom_q_a_bg,
            bloom_q_b_bg,
            bloom_e_a_bg,
            bloom_e_b_bg,
            bloom_combine_bg,
        }
    }

    fn upload_level_uniforms(&self, queue: &wgpu::Queue, bloom_strength: f32) {
        let (w, h) = (self.size.0.max(1), self.size.1.max(1));
        let (hw, hh) = ((w / 2).max(1), (h / 2).max(1));
        let (qw, qh) = ((w / 4).max(1), (h / 4).max(1));
        let (ew, eh) = ((w / 8).max(1), (h / 8).max(1));
        let srgb = if self.surface_is_srgb { 0.0 } else { 1.0 };

        let write = |buf: &wgpu::Buffer, tw: u32, th: u32| {
            let u = PostUniform {
                params: [1.0 / tw as f32, 1.0 / th as f32, bloom_strength, srgb],
            };
            queue.write_buffer(buf, 0, bytemuck::bytes_of(&u));
        };
        write(&self.u_full, w, h);
        write(&self.u_half, hw, hh);
        write(&self.u_quarter, qw, qh);
        write(&self.u_eighth, ew, eh);
        write(&self.u_composite, w, h);
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        bloom_strength: f32,
    ) {
        let new_targets = Self::create_targets(
            device,
            &self.single_layout,
            &self.bloom_combine_layout,
            &self.sampler,
            &self.u_full,
            &self.u_half,
            &self.u_quarter,
            &self.u_eighth,
            &self.u_composite,
            size,
        );
        self.size = size;
        self.last_bloom_strength = bloom_strength;
        let mut old = std::mem::replace(&mut self.targets, new_targets);
        old.destroy_textures();
        self.upload_level_uniforms(queue, bloom_strength);
    }

    pub fn scene_view(&self) -> &wgpu::TextureView {
        &self.targets.scene_view
    }

    pub fn nebula_half_view(&self) -> &wgpu::TextureView {
        &self.targets.nebula_half_view
    }

    /// Composite the half-res premultiplied volumetric nebula onto the currently open full-res HDR scene pass.
    pub fn composite_nebula<'a>(&'a self, pass: &mut wgpu::RenderPass<'a>) {
        pass.set_pipeline(&self.nebula_upsample_pipeline);
        pass.set_bind_group(0, &self.targets.nebula_upsample_bg, &[]);
        pass.draw(0..3, 0..1);
    }

    /// Execute the 3-level Karis progressive bloom pyramid and final AgX composite to the swapchain.
    pub fn execute(
        &mut self,
        queue: &wgpu::Queue,
        encoder: &mut wgpu::CommandEncoder,
        swapchain_view: &wgpu::TextureView,
        bloom_strength: f32,
    ) {
        if (bloom_strength - self.last_bloom_strength).abs() > 1e-5 {
            self.last_bloom_strength = bloom_strength;
            let srgb = if self.surface_is_srgb { 0.0 } else { 1.0 };
            let u_comp = PostUniform {
                params: [
                    1.0 / self.size.0.max(1) as f32,
                    1.0 / self.size.1.max(1) as f32,
                    bloom_strength,
                    srgb,
                ],
            };
            queue.write_buffer(&self.u_composite, 0, bytemuck::bytes_of(&u_comp));
        }

        let run_pass = |enc: &mut wgpu::CommandEncoder,
                        label: &str,
                        target: &wgpu::TextureView,
                        pipe: &wgpu::RenderPipeline,
                        bg0: &wgpu::BindGroup| {
            let mut pass = enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some(label),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: target,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                    depth_slice: None,
                })],
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
                multiview_mask: None,
            });
            pass.set_pipeline(pipe);
            pass.set_bind_group(0, bg0, &[]);
            pass.draw(0..3, 0..1);
        };

        // 1. 4-tap Karis bright-pass: full scene -> bloom_h_a (1/2)
        run_pass(
            encoder,
            "Bloom Karis Bright",
            &self.targets.bloom_h_a,
            &self.bright_pipeline,
            &self.targets.scene_bright_bg,
        );

        // 2. Blur Half: h_a -> h_b -> h_a
        run_pass(
            encoder,
            "Bloom Half Blur H",
            &self.targets.bloom_h_b,
            &self.blur_h_pipeline,
            &self.targets.bloom_h_a_bg,
        );
        run_pass(
            encoder,
            "Bloom Half Blur V",
            &self.targets.bloom_h_a,
            &self.blur_v_pipeline,
            &self.targets.bloom_h_b_bg,
        );

        // 3. Downsample & Blur Quarter: h_a -> q_a -> q_b -> q_a
        run_pass(
            encoder,
            "Bloom Down Quarter",
            &self.targets.bloom_q_a,
            &self.downsample_pipeline,
            &self.targets.bloom_h_a_bg,
        );
        run_pass(
            encoder,
            "Bloom Quarter Blur H",
            &self.targets.bloom_q_b,
            &self.blur_h_pipeline,
            &self.targets.bloom_q_a_bg,
        );
        run_pass(
            encoder,
            "Bloom Quarter Blur V",
            &self.targets.bloom_q_a,
            &self.blur_v_pipeline,
            &self.targets.bloom_q_b_bg,
        );

        // 4. Downsample & Blur Eighth: q_a -> e_a -> e_b -> e_a
        run_pass(
            encoder,
            "Bloom Down Eighth",
            &self.targets.bloom_e_a,
            &self.downsample_pipeline,
            &self.targets.bloom_q_a_bg,
        );
        run_pass(
            encoder,
            "Bloom Eighth Blur H",
            &self.targets.bloom_e_b,
            &self.blur_h_pipeline,
            &self.targets.bloom_e_a_bg,
        );
        run_pass(
            encoder,
            "Bloom Eighth Blur V",
            &self.targets.bloom_e_a,
            &self.blur_v_pipeline,
            &self.targets.bloom_e_b_bg,
        );

        // 5. Final multi-scale AgX filmic + IGN dithered composite -> swapchain
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Post AgX Composite"),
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
            pass.set_bind_group(0, &self.targets.scene_composite_bg, &[]);
            pass.set_bind_group(1, &self.targets.bloom_combine_bg, &[]);
            pass.draw(0..3, 0..1);
        }
    }
}
