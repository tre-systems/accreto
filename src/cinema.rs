//! Lazy replay pass on the existing WebGPU device. Neither this pipeline nor
//! the movie controls have access to the live particle or dynamics buffers.
use crate::{AccretoApp, graphics::Graphics, shaders};
use wasm_bindgen::prelude::*;

const FLOATS: usize = 36;

pub(crate) struct Cinema {
    uniforms: wgpu::Buffer,
    scene: wgpu::RenderPipeline,
    sparks: wgpu::RenderPipeline,
    group: wgpu::BindGroup,
}

impl Cinema {
    fn new(g: &Graphics) -> Self {
        let device = &g.device;
        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Encounter close-up"),
            source: wgpu::ShaderSource::Wgsl(shaders::CINEMA.into()),
        });
        let uniforms = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Replay camera and bodies"),
            size: (FLOATS * 4) as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Replay layout"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Replay parameters"),
            layout: &layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniforms.as_entire_binding(),
            }],
        });
        let pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Replay pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });
        let pipeline = |vs, fs, blend| {
            device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some(vs),
                layout: Some(&pipe_layout),
                vertex: wgpu::VertexState {
                    module: &shader,
                    entry_point: Some(vs),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &shader,
                    entry_point: Some(fs),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: g.config.format,
                        blend,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                    compilation_options: Default::default(),
                }),
                primitive: Default::default(),
                depth_stencil: None,
                multisample: Default::default(),
                multiview_mask: None,
                cache: None,
            })
        };
        let scene = pipeline("vs_main", "fs_main", None);
        let sparks = pipeline(
            "vs_spark",
            "fs_spark",
            Some(wgpu::BlendState {
                color: wgpu::BlendComponent {
                    src_factor: wgpu::BlendFactor::One,
                    dst_factor: wgpu::BlendFactor::One,
                    operation: wgpu::BlendOperation::Add,
                },
                alpha: wgpu::BlendComponent::OVER,
            }),
        );
        Self {
            uniforms,
            scene,
            sparks,
            group,
        }
    }

    fn draw(&self, g: &Graphics, view: &wgpu::TextureView, params: &[f32]) {
        g.queue
            .write_buffer(&self.uniforms, 0, bytemuck::cast_slice(params));
        let mut encoder = g.device.create_command_encoder(&Default::default());
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Planet history and encounters"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::BLACK),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                ..Default::default()
            });
            pass.set_bind_group(0, &self.group, &[]);
            pass.set_pipeline(&self.scene);
            pass.draw(0..3, 0..1);
            if params[27] >= 0. {
                pass.set_pipeline(&self.sparks);
                pass.draw(0..6, 0..2600);
            }
        }
        g.queue.submit(Some(encoder.finish()));
    }
}

#[wasm_bindgen]
impl AccretoApp {
    /// Draw an isolated movie frame. A skipped swapchain frame is retried
    /// even when the user is paused at a particular point in the recording.
    pub fn replay_frame(&mut self, params: &[f32]) -> bool {
        if params.len() != FLOATS || self.graphics.is_device_lost() {
            return false;
        }
        let Some((frame, resize)) = self.acquire_frame() else {
            return false;
        };
        let view = frame.texture.create_view(&Default::default());
        let mut values = [0.; FLOATS];
        values.copy_from_slice(params);
        values[32] = self.graphics.size.0 as f32;
        values[33] = self.graphics.size.1 as f32;
        values[34] = f32::from(self.graphics.surface_is_srgb);
        let cinema = self
            .cinema
            .get_or_insert_with(|| Cinema::new(&self.graphics));
        cinema.draw(&self.graphics, &view, &values);
        frame.present();
        if resize {
            self.graphics.reconfigure();
        }
        true
    }
}
