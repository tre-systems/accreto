//! Multi-pass HDR WebGPU renderer & GPU compute orchestrator for Accreto.
//!
//! Pipeline order per frame:
//! 1. Compute pass (`disk_compute.wgsl`): advances 16k-131k dust/pebble/ice/ejecta particles under
//!    central star + top-32 massive planet gravity, aerodynamic drag, Kanagawa gap pressure traps,
//!    and giant-impact ejecta injection.
//! 2. Render Pass (HDR Rgba16Float target):
//!    a) Procedural deep-space starfield & molecular cloud backdrop (`backdrop.wgsl`)
//!    b) Volumetric 3D protoplanetary gas disk + ALMA dark gaps + spiral wakes + T-Tauri jets (`nebula_disk.wgsl`)
//!    c) Additive HDR particle swarm (`particles.wgsl`)
//!    d) 3D scientific overlays: Snow Line, Habitable Zone, Keplerian orbits, impact shockwaves, reticle (`overlays.wgsl`)
//!    e) Back-to-front sorted analytic 3D raycast protostar, planets & shadowed rings (`planets.wgsl`)
//! 3. Post-processing (`postprocess.rs`): bright-pass -> separable Gaussian bloom -> ACES filmic tonemap.

use crate::camera::Camera;
use crate::physics::{BodyKind, GAP_BINS, MAX_GPU_BODIES, Simulation};
use crate::postprocess::{HDR_FORMAT, PostProcess};
use crate::units::{
    CODE_TIME_PER_YEAR, blackbody_rgb, effective_luminosity, hill_radius_au, star_effective_temp_k,
};
use bytemuck::{Pod, Zeroable};
use glam::{Vec3, Vec3Swizzles, Vec4};
use rand::rngs::StdRng;
use rand::{RngExt, SeedableRng};
use std::f32::consts::TAU;
use wgpu::util::DeviceExt;

const WORKGROUP_SIZE: u32 = 64;
const MAX_GRAV_BODIES: usize = 32;
const MAX_GIANT_WAKES: usize = 12;
const MAX_OVERLAY_VERTS: usize = 24_576;

pub const DEFAULT_PARTICLE_COUNT: u32 = 49_152;
pub const MIN_PARTICLE_COUNT: u32 = 16_384;
pub const MAX_PARTICLE_COUNT: u32 = 131_072;

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SceneUniforms {
    pub view_proj: [[f32; 4]; 4],
    pub inv_view_proj: [[f32; 4]; 4],
    pub camera_pos: [f32; 4],
    pub camera_right: [f32; 4],
    pub camera_up: [f32; 4],
    pub camera_forward: [f32; 4],
    /// x = time_sec, y = age_myr, z = gas_fraction, w = snow_line_au
    pub time_and_disk: [f32; 4],
    /// xyz = star linear RGB, w = star_visual_radius
    pub star_color_rad: [f32; 4],
    /// x = star_luminosity, y = star_flare, z = hz_inner, w = hz_outer
    pub star_and_hz: [f32; 4],
    /// x = show_nebula, y = show_snow_line, z = show_hz, w = giant_wake_count
    pub flags: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SimComputeUniforms {
    /// x = dt_orb, y = dt_myr, z = star_mass_solar, w = gas_fraction
    pub dt_and_star: [f32; 4],
    /// x = snow_line_au, y = disk_mass_mmsn, z = time_sec, w = particle_count as f32
    pub disk_and_time: [f32; 4],
    /// x = grav_body_count, y = impact_active, z = impact_radius_bits, w = frame_index
    pub counts: [u32; 4],
    /// xyz = impact pos (AU), w = intensity
    pub impact_pos: [f32; 4],
    /// xyz = impact vel, w = reserved
    pub impact_vel: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuGravBody {
    /// xyz = pos (AU), w = mass_solar
    pub pos_mass: [f32; 4],
    /// x = capture_radius, y = hill_radius, z = total_mass_me, w = flags
    pub radii: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuGiantWake {
    /// x = pos.x, y = pos.z, z = radius_au, w = mass_me
    pub pos_r_mass: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuParticle {
    /// xyz = pos (AU), w = heat
    pub pos_temp: [f32; 4],
    /// xyz = vel, w = visual_size
    pub vel_size: [f32; 4],
    /// x = comp (0=rock, 1=ice, 2=ejecta), y = stokes, z = brightness, w = seed
    pub meta: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuPlanet {
    /// xyz = pos (AU), w = visual_radius (AU)
    pub pos_rad: [f32; 4],
    /// x = iron_frac, y = silicate_frac, z = water_frac, w = gas_frac
    pub comp: [f32; 4],
    /// x = temp_k, y = excess_heat_k, z = spin_angle, w = axial_tilt
    pub thermal_spin: [f32; 4],
    /// x = kind (0..7, 8=protostar), y = seed, z = ring_strength, w = selected (0/1)
    pub meta: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct OverlayVertex {
    pub pos: [f32; 3],
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct VisualSettings {
    pub show_nebula: bool,
    pub show_snow_line: bool,
    pub show_habitable_zone: bool,
    pub show_orbits: bool,
    pub bloom_strength: f32,
}

impl Default for VisualSettings {
    fn default() -> Self {
        Self {
            show_nebula: true,
            show_snow_line: true,
            show_habitable_zone: true,
            show_orbits: true,
            bloom_strength: 0.68,
        }
    }
}

pub struct Renderer {
    scene_buf: wgpu::Buffer,
    compute_uniform_buf: wgpu::Buffer,
    grav_body_buf: wgpu::Buffer,
    gap_buf: wgpu::Buffer,
    giant_wake_buf: wgpu::Buffer,
    planet_buf: wgpu::Buffer,
    overlay_buf: wgpu::Buffer,
    particle_buf: wgpu::Buffer,
    particle_count: u32,

    compute_layout: wgpu::BindGroupLayout,
    compute_bg: wgpu::BindGroup,
    compute_pipeline: wgpu::ComputePipeline,

    backdrop_bg: wgpu::BindGroup,
    backdrop_pipeline: wgpu::RenderPipeline,

    nebula_bg: wgpu::BindGroup,
    nebula_pipeline: wgpu::RenderPipeline,

    particle_layout: wgpu::BindGroupLayout,
    particle_bg: wgpu::BindGroup,
    particle_pipeline: wgpu::RenderPipeline,

    overlay_bg: wgpu::BindGroup,
    overlay_pipeline: wgpu::RenderPipeline,

    planet_bg: wgpu::BindGroup,
    planet_pipeline: wgpu::RenderPipeline,

    post: PostProcess,

    // Reusable scratch vectors to prevent per-frame heap churn
    planet_scratch: Vec<(f32, GpuPlanet)>,
    planet_upload: Vec<GpuPlanet>,
    overlay_verts: Vec<OverlayVertex>,
    frame_index: u32,
    elapsed_sec: f32,
}

impl Renderer {
    pub fn new(
        device: &wgpu::Device,
        surface_format: wgpu::TextureFormat,
        surface_is_srgb: bool,
        size: (u32, u32),
        sim: &Simulation,
        particle_count: u32,
    ) -> Self {
        let p_count = particle_count.clamp(MIN_PARTICLE_COUNT, MAX_PARTICLE_COUNT);

        let scene_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Scene Uniform Buffer"),
            size: std::mem::size_of::<SceneUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let compute_uniform_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Sim Compute Uniform Buffer"),
            size: std::mem::size_of::<SimComputeUniforms>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let grav_body_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Grav Bodies Storage Buffer"),
            size: (MAX_GRAV_BODIES * std::mem::size_of::<GpuGravBody>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let gap_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Gap Profile Storage Buffer"),
            size: (GAP_BINS * std::mem::size_of::<f32>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let giant_wake_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Giant Wake Storage Buffer"),
            size: (MAX_GIANT_WAKES * std::mem::size_of::<GpuGiantWake>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        // +1 slot for the central protostar
        let planet_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Planets Storage Buffer"),
            size: ((MAX_GPU_BODIES + 1) * std::mem::size_of::<GpuPlanet>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let overlay_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Overlays Vertex Buffer"),
            size: (MAX_OVERLAY_VERTS * std::mem::size_of::<OverlayVertex>()) as u64,
            usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let initial_particles = seed_disk_particles(sim, p_count);
        let particle_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("Disk Particles Storage Buffer"),
            contents: bytemuck::cast_slice(&initial_particles),
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
        });

        // === 1. GPU COMPUTE PIPELINE ===
        let compute_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Disk Compute Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/disk_compute.wgsl").into()),
        });
        let compute_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Compute Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 3,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: false },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let compute_bg = make_compute_bg(
            device,
            &compute_layout,
            &compute_uniform_buf,
            &grav_body_buf,
            &gap_buf,
            &particle_buf,
        );
        let compute_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Compute Pipeline Layout"),
            bind_group_layouts: &[Some(&compute_layout)],
            immediate_size: 0,
        });
        let compute_pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("Disk Compute Pipeline"),
            layout: Some(&compute_pipe_layout),
            module: &compute_shader,
            entry_point: Some("main"),
            compilation_options: Default::default(),
            cache: None,
        });

        // === 2. BACKDROP PIPELINE ===
        let backdrop_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Backdrop Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/backdrop.wgsl").into()),
        });
        let scene_only_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Scene Only Layout"),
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
        let backdrop_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Backdrop BG"),
            layout: &scene_only_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buf.as_entire_binding(),
            }],
        });
        let backdrop_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Backdrop Pipeline Layout"),
            bind_group_layouts: &[Some(&scene_only_layout)],
            immediate_size: 0,
        });
        let backdrop_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Backdrop Pipeline"),
            layout: Some(&backdrop_pipe_layout),
            vertex: wgpu::VertexState {
                module: &backdrop_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &backdrop_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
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
        });

        // === 3. VOLUMETRIC NEBULA DISK PIPELINE (ADDITIVE) ===
        let nebula_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Nebula Disk Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/nebula_disk.wgsl").into()),
        });
        let nebula_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Nebula Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let nebula_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Nebula BG"),
            layout: &nebula_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: gap_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: giant_wake_buf.as_entire_binding(),
                },
            ],
        });
        let nebula_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Nebula Pipeline Layout"),
            bind_group_layouts: &[Some(&nebula_layout)],
            immediate_size: 0,
        });
        let additive_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };
        let nebula_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Nebula Pipeline"),
            layout: Some(&nebula_pipe_layout),
            vertex: wgpu::VertexState {
                module: &nebula_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &nebula_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(additive_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // === 4. PARTICLE SWARM PIPELINE (ADDITIVE) ===
        let particle_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particles Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/particles.wgsl").into()),
        });
        let particle_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Particle Render Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let particle_bg = make_particle_bg(device, &particle_layout, &scene_buf, &particle_buf);
        let particle_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Particle Pipeline Layout"),
            bind_group_layouts: &[Some(&particle_layout)],
            immediate_size: 0,
        });
        let particle_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Particle Pipeline"),
            layout: Some(&particle_pipe_layout),
            vertex: wgpu::VertexState {
                module: &particle_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &particle_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(additive_blend),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // === 5. SCIENTIFIC 3D OVERLAYS PIPELINE (ALPHA-BLENDED LINES) ===
        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Overlays Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/overlays.wgsl").into()),
        });
        let overlay_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Overlay BG"),
            layout: &scene_only_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buf.as_entire_binding(),
            }],
        });
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Overlay Line Pipeline"),
            layout: Some(&backdrop_pipe_layout),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<OverlayVertex>() as u64,
                    step_mode: wgpu::VertexStepMode::Vertex,
                    attributes: &[
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x3,
                            offset: 0,
                            shader_location: 0,
                        },
                        wgpu::VertexAttribute {
                            format: wgpu::VertexFormat::Float32x4,
                            offset: 12,
                            shader_location: 1,
                        },
                    ],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &overlay_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::LineList,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // === 6. ANALYTIC 3D RAYCAST PROTOSTAR & PLANETS PIPELINE ===
        let planet_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Planets Raycast Shader"),
            source: wgpu::ShaderSource::Wgsl(include_str!("shaders/planets.wgsl").into()),
        });
        let planet_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Planets Layout"),
            entries: &[
                wgpu::BindGroupLayoutEntry {
                    binding: 0,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
                wgpu::BindGroupLayoutEntry {
                    binding: 1,
                    visibility: wgpu::ShaderStages::VERTEX_FRAGMENT,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let planet_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Planets BG"),
            layout: &planet_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: planet_buf.as_entire_binding(),
                },
            ],
        });
        let planet_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Planets Pipeline Layout"),
            bind_group_layouts: &[Some(&planet_layout)],
            immediate_size: 0,
        });
        let planet_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Planets Raycast Pipeline"),
            layout: Some(&planet_pipe_layout),
            vertex: wgpu::VertexState {
                module: &planet_shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &planet_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: HDR_FORMAT,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        let post = PostProcess::new(device, surface_format, surface_is_srgb, size);

        Self {
            scene_buf,
            compute_uniform_buf,
            grav_body_buf,
            gap_buf,
            giant_wake_buf,
            planet_buf,
            overlay_buf,
            particle_buf,
            particle_count: p_count,
            compute_layout,
            compute_bg,
            compute_pipeline,
            backdrop_bg,
            backdrop_pipeline,
            nebula_bg,
            nebula_pipeline,
            particle_layout,
            particle_bg,
            particle_pipeline,
            overlay_bg,
            overlay_pipeline,
            planet_bg,
            planet_pipeline,
            post,
            planet_scratch: Vec::with_capacity(MAX_GPU_BODIES + 1),
            planet_upload: Vec::with_capacity(MAX_GPU_BODIES + 1),
            overlay_verts: Vec::with_capacity(MAX_OVERLAY_VERTS),
            frame_index: 0,
            elapsed_sec: 0.0,
        }
    }

    pub fn particle_count(&self) -> u32 {
        self.particle_count
    }

    pub fn reseed_particles(&mut self, device: &wgpu::Device, sim: &Simulation, new_count: u32) {
        let count = new_count.clamp(MIN_PARTICLE_COUNT, MAX_PARTICLE_COUNT);
        let initial = seed_disk_particles(sim, count);
        if count != self.particle_count {
            self.particle_buf.destroy();
            self.particle_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Disk Particles Storage Buffer"),
                contents: bytemuck::cast_slice(&initial),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
            self.particle_count = count;
            self.compute_bg = make_compute_bg(
                device,
                &self.compute_layout,
                &self.compute_uniform_buf,
                &self.grav_body_buf,
                &self.gap_buf,
                &self.particle_buf,
            );
            self.particle_bg = make_particle_bg(
                device,
                &self.particle_layout,
                &self.scene_buf,
                &self.particle_buf,
            );
        } else {
            // Same count: avoid re-allocating bind groups, just re-upload!
            self.particle_buf.destroy();
            self.particle_buf = device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("Disk Particles Storage Buffer"),
                contents: bytemuck::cast_slice(&initial),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            });
            self.compute_bg = make_compute_bg(
                device,
                &self.compute_layout,
                &self.compute_uniform_buf,
                &self.grav_body_buf,
                &self.gap_buf,
                &self.particle_buf,
            );
            self.particle_bg = make_particle_bg(
                device,
                &self.particle_layout,
                &self.scene_buf,
                &self.particle_buf,
            );
        }
    }

    pub fn resize(&mut self, device: &wgpu::Device, size: (u32, u32)) {
        self.post.resize(device, size);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        swapchain_view: &wgpu::TextureView,
        sim: &mut Simulation,
        camera: &Camera,
        visual: &VisualSettings,
        real_dt_sec: f32,
        speed_mult: f32,
        paused: bool,
    ) {
        self.frame_index = self.frame_index.wrapping_add(1);
        if !paused {
            self.elapsed_sec += real_dt_sec;
        }

        // 1. Gather top massive bodies for GPU particle gravity & spiral wake carving
        let mut by_mass: Vec<usize> = (0..sim.bodies.len())
            .filter(|&i| sim.bodies[i].alive)
            .collect();
        by_mass.sort_by(|&a, &b| {
            sim.bodies[b]
                .total_mass_me()
                .total_cmp(&sim.bodies[a].total_mass_me())
        });

        let mut grav_bodies = [GpuGravBody::zeroed(); MAX_GRAV_BODIES];
        let grav_count = by_mass.len().min(MAX_GRAV_BODIES);
        for (slot, &idx) in by_mass.iter().take(grav_count).enumerate() {
            let b = &sim.bodies[idx];
            let r = b.pos.length().max(0.08);
            let rh = hill_radius_au(r, b.total_mass_me(), sim.config.star_mass_solar) as f32;
            grav_bodies[slot] = GpuGravBody {
                pos_mass: [
                    b.pos.x as f32,
                    b.pos.y as f32,
                    b.pos.z as f32,
                    b.total_mass_solar() as f32,
                ],
                radii: [
                    (b.visual_radius() as f32 * 0.72).max(0.025),
                    rh.max(0.04),
                    b.total_mass_me() as f32,
                    0.0,
                ],
            };
        }
        queue.write_buffer(&self.grav_body_buf, 0, bytemuck::cast_slice(&grav_bodies));
        queue.write_buffer(&self.gap_buf, 0, bytemuck::cast_slice(&sim.gap_profile));

        // Giant wakes (for volumetric nebula spiral arms)
        let mut wakes = [GpuGiantWake::zeroed(); MAX_GIANT_WAKES];
        let mut wake_count = 0usize;
        for &idx in &by_mass {
            if wake_count >= MAX_GIANT_WAKES {
                break;
            }
            let b = &sim.bodies[idx];
            let m = b.total_mass_me();
            if m < 5.0 {
                break;
            }
            wakes[wake_count] = GpuGiantWake {
                pos_r_mass: [
                    b.pos.x as f32,
                    b.pos.z as f32,
                    b.pos.xz().length() as f32,
                    m as f32,
                ],
            };
            wake_count += 1;
        }
        queue.write_buffer(&self.giant_wake_buf, 0, bytemuck::cast_slice(&wakes));

        // Check if any fresh giant impact wants an ejecta burst injected into GPU particles
        let mut impact_active = 0u32;
        let mut impact_pos = [0.0_f32; 4];
        let mut impact_vel = [0.0_f32; 4];
        for ev in &mut sim.impact_events {
            if !ev.ejecta_spawned {
                ev.ejecta_spawned = true;
                impact_active = 1;
                impact_pos = [
                    ev.pos.x as f32,
                    ev.pos.y as f32,
                    ev.pos.z as f32,
                    ev.intensity,
                ];
                impact_vel = [
                    ev.vel.x as f32,
                    ev.vel.y as f32,
                    ev.vel.z as f32,
                    ev.radius_au,
                ];
                break;
            }
        }

        // Compute uniforms
        let dt_compute = if paused {
            0.0
        } else {
            real_dt_sec.clamp(0.0, 0.04)
        };
        let dt_orb = dt_compute * 2.6 * speed_mult * (CODE_TIME_PER_YEAR as f32);
        let dt_myr = dt_compute * 0.185 * speed_mult;
        let compute_substeps = if paused { 1 } else { 2 };

        let compute_u = SimComputeUniforms {
            dt_and_star: [
                dt_orb / compute_substeps as f32,
                dt_myr / compute_substeps as f32,
                sim.config.star_mass_solar as f32,
                sim.gas_fraction as f32,
            ],
            disk_and_time: [
                sim.snow_line as f32,
                sim.config.disk_mass_mmsn as f32,
                self.elapsed_sec,
                self.particle_count as f32,
            ],
            counts: [grav_count as u32, impact_active, 0, self.frame_index],
            impact_pos,
            impact_vel,
        };
        queue.write_buffer(&self.compute_uniform_buf, 0, bytemuck::bytes_of(&compute_u));

        // 2. Scene uniforms
        let eye = camera.eye_position();
        let (right, up, forward) = camera.basis_vectors();
        let vp = camera.view_proj_matrix();
        let inv_vp = vp.inverse();

        let star_temp = star_effective_temp_k(sim.config.star_mass_solar, sim.age_myr);
        let star_rgb = blackbody_rgb(star_temp);
        let star_lum =
            effective_luminosity(sim.config.star_mass_solar, sim.age_myr, sim.gas_fraction);
        let star_vis_rad = (0.14
            + 0.065 * (sim.config.star_mass_solar as f32).powf(0.45)
            + 0.035 * (sim.gas_fraction as f32))
            .clamp(0.11, 0.28);

        let scene_u = SceneUniforms {
            view_proj: vp.to_cols_array_2d(),
            inv_view_proj: inv_vp.to_cols_array_2d(),
            camera_pos: [eye.x, eye.y, eye.z, 1.0],
            camera_right: [right.x, right.y, right.z, 0.0],
            camera_up: [up.x, up.y, up.z, 0.0],
            camera_forward: [forward.x, forward.y, forward.z, 0.0],
            time_and_disk: [
                self.elapsed_sec,
                sim.age_myr as f32,
                sim.gas_fraction as f32,
                sim.snow_line as f32,
            ],
            star_color_rad: [star_rgb[0], star_rgb[1], star_rgb[2], star_vis_rad],
            star_and_hz: [
                (star_lum as f32).clamp(0.15, 4.5),
                sim.star_flare,
                sim.hz_inner as f32,
                sim.hz_outer as f32,
            ],
            flags: [
                if visual.show_nebula { 1.0 } else { 0.0 },
                if visual.show_snow_line { 1.0 } else { 0.0 },
                if visual.show_habitable_zone { 1.0 } else { 0.0 },
                wake_count as f32,
            ],
        };
        queue.write_buffer(&self.scene_buf, 0, bytemuck::bytes_of(&scene_u));

        // 3. Build back-to-front sorted planet + protostar instance array
        self.planet_scratch.clear();
        self.planet_upload.clear();

        // Central Protostar (kind = 8.0)
        self.planet_scratch.push((
            eye.length_squared(),
            GpuPlanet {
                pos_rad: [0.0, 0.0, 0.0, star_vis_rad],
                comp: [0.0, 0.0, 0.0, 1.0],
                thermal_spin: [star_temp as f32, 0.0, self.elapsed_sec * 0.2, 0.0],
                meta: [8.0, 0.5, 0.0, 0.0],
            },
        ));

        for b in sim.bodies.iter().take(MAX_GPU_BODIES) {
            if !b.alive {
                continue;
            }
            let pos = Vec3::new(b.pos.x as f32, b.pos.y as f32, b.pos.z as f32);
            let total = b.total_mass_me().max(1e-9);
            let kind = b.classify();
            let selected = if sim.selected_body_id == Some(b.id) {
                1.0
            } else {
                0.0
            };
            self.planet_scratch.push((
                (pos - eye).length_squared(),
                GpuPlanet {
                    pos_rad: [pos.x, pos.y, pos.z, b.visual_radius() as f32],
                    comp: [
                        (b.iron_me / total) as f32,
                        (b.silicate_me / total) as f32,
                        (b.water_me / total) as f32,
                        (b.gas_me / total) as f32,
                    ],
                    thermal_spin: [
                        b.temperature_k as f32,
                        b.excess_heat_k as f32,
                        b.spin_angle as f32,
                        b.axial_tilt,
                    ],
                    meta: [kind.as_u32() as f32, b.seed, b.has_rings(), selected],
                },
            ));
        }

        // Back-to-front sort (largest camera distance first!)
        self.planet_scratch.sort_by(|a, b| b.0.total_cmp(&a.0));
        for (_, gp) in &self.planet_scratch {
            self.planet_upload.push(*gp);
        }
        queue.write_buffer(
            &self.planet_buf,
            0,
            bytemuck::cast_slice(&self.planet_upload),
        );

        // 4. Build dynamic 3D scientific overlays (Snow line, Habitable Zone, Orbit Ellipses, Impacts, Reticle)
        self.build_overlays(sim, camera, visual);
        let overlay_count = self.overlay_verts.len().min(MAX_OVERLAY_VERTS);
        if overlay_count > 0 {
            queue.write_buffer(
                &self.overlay_buf,
                0,
                bytemuck::cast_slice(&self.overlay_verts[..overlay_count]),
            );
        }

        // 5. Encode GPU commands
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Accreto Frame Encoder"),
        });

        // Compute pass (2D workgroup dispatch per WebGPU limits)
        if !paused || impact_active != 0 {
            let max_wg_x = device.limits().max_compute_workgroups_per_dimension;
            let total_groups = self.particle_count.div_ceil(WORKGROUP_SIZE);
            let groups_x = total_groups.min(max_wg_x);
            let groups_y = total_groups.div_ceil(groups_x);

            for s in 0..compute_substeps {
                // Only inject impact ejecta on the first substep
                if s == 1 && impact_active != 0 {
                    let mut u2 = compute_u;
                    u2.counts[1] = 0;
                    queue.write_buffer(&self.compute_uniform_buf, 0, bytemuck::bytes_of(&u2));
                }
                let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                    label: Some("Disk Particle Compute Pass"),
                    timestamp_writes: None,
                });
                cpass.set_pipeline(&self.compute_pipeline);
                cpass.set_bind_group(0, &self.compute_bg, &[]);
                cpass.dispatch_workgroups(groups_x, groups_y, 1);
            }
        }

        // Main HDR Scene Render Pass
        {
            let mut rpass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("HDR Scene Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.post.scene_view(),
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

            // (a) Deep-space starfield & molecular cloud
            rpass.set_pipeline(&self.backdrop_pipeline);
            rpass.set_bind_group(0, &self.backdrop_bg, &[]);
            rpass.draw(0..3, 0..1);

            // (b) Volumetric protoplanetary nebula disk + ALMA dark gaps + spiral wakes + T-Tauri jets
            if visual.show_nebula && sim.gas_fraction > 0.004 {
                rpass.set_pipeline(&self.nebula_pipeline);
                rpass.set_bind_group(0, &self.nebula_bg, &[]);
                rpass.draw(0..3, 0..1);
            }

            // (c) Additive HDR particle swarm (32k-131k pebbles/dust/ice/ejecta)
            rpass.set_pipeline(&self.particle_pipeline);
            rpass.set_bind_group(0, &self.particle_bg, &[]);
            rpass.draw(0..6, 0..self.particle_count);

            // (d) 3D scientific observatory overlays
            if overlay_count >= 2 {
                rpass.set_pipeline(&self.overlay_pipeline);
                rpass.set_bind_group(0, &self.overlay_bg, &[]);
                rpass.set_vertex_buffer(0, self.overlay_buf.slice(..));
                rpass.draw(0..overlay_count as u32, 0..1);
            }

            // (e) Analytic 3D raycast protostar, planets & shadowed rings (sorted back-to-front)
            if !self.planet_upload.is_empty() {
                rpass.set_pipeline(&self.planet_pipeline);
                rpass.set_bind_group(0, &self.planet_bg, &[]);
                rpass.draw(0..6, 0..self.planet_upload.len() as u32);
            }
        }

        // Bloom + ACES Filmic Composite -> Swapchain
        self.post
            .execute(queue, &mut encoder, swapchain_view, visual.bloom_strength);

        queue.submit(Some(encoder.finish()));
    }

    fn build_overlays(&mut self, sim: &Simulation, camera: &Camera, visual: &VisualSettings) {
        self.overlay_verts.clear();

        let push_seg = |verts: &mut Vec<OverlayVertex>, a: Vec3, b: Vec3, col: Vec4| {
            if verts.len() + 2 <= MAX_OVERLAY_VERTS {
                verts.push(OverlayVertex {
                    pos: a.to_array(),
                    color: col.to_array(),
                });
                verts.push(OverlayVertex {
                    pos: b.to_array(),
                    color: col.to_array(),
                });
            }
        };

        // 1. Water Snow Line dashed circle (170 K frost condensation boundary)
        if visual.show_snow_line {
            let r = sim.snow_line as f32;
            let segs = 128;
            let col = Vec4::new(0.45, 0.85, 1.25, 0.52);
            for i in 0..segs {
                if i % 2 == 1 {
                    continue; // crisp dashed line
                }
                let a0 = (i as f32 / segs as f32) * TAU;
                let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                push_seg(
                    &mut self.overlay_verts,
                    Vec3::new(r * a0.cos(), 0.0, r * a0.sin()),
                    Vec3::new(r * a1.cos(), 0.0, r * a1.sin()),
                    col,
                );
            }
        }

        // 2. Habitable Zone inner & outer emerald-teal rings
        if visual.show_habitable_zone {
            let rings = [
                (sim.hz_inner as f32, 0.42_f32),
                (sim.hz_outer as f32, 0.34_f32),
            ];
            let segs = 96;
            for (r, alpha) in rings {
                let col = Vec4::new(0.24, 0.92, 0.62, alpha);
                for i in 0..segs {
                    let a0 = (i as f32 / segs as f32) * TAU;
                    let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                    push_seg(
                        &mut self.overlay_verts,
                        Vec3::new(r * a0.cos(), 0.0, r * a0.sin()),
                        Vec3::new(r * a1.cos(), 0.0, r * a1.sin()),
                        col,
                    );
                }
            }
        }

        // 3. Keplerian orbit ellipses for the top 14 genuine planets (>= 0.20 M_earth) + selected body
        if visual.show_orbits {
            let segs = 96;
            let mut orbit_indices: Vec<usize> = sim
                .bodies
                .iter()
                .enumerate()
                .filter(|(_, b)| {
                    b.alive
                        && b.eccentricity < 0.92
                        && (b.total_mass_me() >= 0.20 || sim.selected_body_id == Some(b.id))
                })
                .map(|(i, _)| i)
                .collect();
            orbit_indices.sort_by(|&a, &b| {
                sim.bodies[b]
                    .total_mass_me()
                    .total_cmp(&sim.bodies[a].total_mass_me())
            });
            orbit_indices.truncate(14);
            // Always ensure selected body's orbit is visible even if small
            if let Some(sel_id) = sim.selected_body_id
                && let Some(sel_idx) = sim.bodies.iter().position(|b| b.alive && b.id == sel_id)
                && !orbit_indices.contains(&sel_idx)
            {
                orbit_indices.push(sel_idx);
            }

            for idx in orbit_indices {
                let b = &sim.bodies[idx];
                let a = b.semi_major_axis_au as f32;
                let e = b.eccentricity as f32;
                let p = a * (1.0 - e * e);
                let w_peri = b.periapsis_rad as f32;
                let is_sel = sim.selected_body_id == Some(b.id);
                let kind = b.classify();
                let base_col = match kind {
                    BodyKind::GasGiant => Vec3::new(1.05, 0.78, 0.44),
                    BodyKind::IceGiant => Vec3::new(0.38, 0.80, 1.05),
                    BodyKind::OceanWorld => Vec3::new(0.28, 0.88, 0.78),
                    BodyKind::MagmaWorld => Vec3::new(1.25, 0.46, 0.22),
                    _ => Vec3::new(0.75, 0.80, 0.90),
                };
                let alpha = if is_sel { 0.72 } else { 0.20 };
                let col = Vec4::new(base_col.x, base_col.y, base_col.z, alpha);

                // Compute planet's orbital plane normal from r x v for accurate 3D inclined ellipse!
                let h = b.pos.cross(b.vel).normalize_or_zero();
                let plane_n = Vec3::new(h.x as f32, h.y as f32, h.z as f32);
                let u_axis = Vec3::new(w_peri.cos(), 0.0, w_peri.sin());
                let u_proj = (u_axis - plane_n * u_axis.dot(plane_n)).normalize_or_zero();
                let v_proj = plane_n.cross(u_proj).normalize_or_zero();

                let mut prev = Vec3::ZERO;
                for i in 0..=segs {
                    let nu = (i as f32 / segs as f32) * TAU;
                    let r = p / (1.0 + e * nu.cos()).max(0.05);
                    let pt = (u_proj * nu.cos() + v_proj * nu.sin()) * r;
                    if i > 0 {
                        push_seg(&mut self.overlay_verts, prev, pt, col);
                    }
                    prev = pt;
                }
            }
        }

        // 4. Giant-Impact expanding incandescent shockwave rings!
        let (right, up, _) = camera.basis_vectors();
        for ev in &sim.impact_events {
            let t = (ev.age_sec / 2.2).clamp(0.0, 1.0);
            let r_ring = ev.radius_au * (0.25 + 3.2 * t.powf(0.62));
            let fade = (1.0 - t).powf(1.8) * ev.intensity;
            let col = Vec4::new(2.4 * fade, 1.05 * fade, 0.35 * fade, (1.0 - t) * 0.9);
            let center = Vec3::new(ev.pos.x as f32, ev.pos.y as f32, ev.pos.z as f32);
            let segs = 36;
            for i in 0..segs {
                let a0 = (i as f32 / segs as f32) * TAU;
                let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                let p0 = center + (right * a0.cos() + up * a0.sin()) * r_ring;
                let p1 = center + (right * a1.cos() + up * a1.sin()) * r_ring;
                push_seg(&mut self.overlay_verts, p0, p1, col);
            }
        }

        // 5. Crisp camera-facing observatory target reticle around selected planet!
        if let Some(sel_id) = sim.selected_body_id
            && let Some(b) = sim.body_by_id(sel_id)
        {
            let center = Vec3::new(b.pos.x as f32, b.pos.y as f32, b.pos.z as f32);
            let r_ret = (b.visual_radius() as f32 * 2.15).max(0.14);
            let col = Vec4::new(0.45, 0.92, 1.25, 0.92);
            let segs = 48;
            for i in 0..segs {
                let a0 = (i as f32 / segs as f32) * TAU;
                let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                let p0 = center + (right * a0.cos() + up * a0.sin()) * r_ret;
                let p1 = center + (right * a1.cos() + up * a1.sin()) * r_ret;
                push_seg(&mut self.overlay_verts, p0, p1, col);
            }
            // 4 crisp corner crosshair ticks
            for k in 0..4 {
                let a = (k as f32) * std::f32::consts::FRAC_PI_2;
                let dir = right * a.cos() + up * a.sin();
                push_seg(
                    &mut self.overlay_verts,
                    center + dir * (r_ret * 1.05),
                    center + dir * (r_ret * 1.48),
                    col,
                );
            }
        }
    }
}

fn make_compute_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    grav_body_buf: &wgpu::Buffer,
    gap_buf: &wgpu::Buffer,
    particle_buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Compute BG"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: grav_body_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 2,
                resource: gap_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 3,
                resource: particle_buf.as_entire_binding(),
            },
        ],
    })
}

fn make_particle_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    scene_buf: &wgpu::Buffer,
    particle_buf: &wgpu::Buffer,
) -> wgpu::BindGroup {
    device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("Particle Render BG"),
        layout,
        entries: &[
            wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buf.as_entire_binding(),
            },
            wgpu::BindGroupEntry {
                binding: 1,
                resource: particle_buf.as_entire_binding(),
            },
        ],
    })
}

/// Seed the initial protoplanetary dust, pebble, and icy-grain GPU swarm matching the active scenario.
fn seed_disk_particles(sim: &Simulation, count: u32) -> Vec<GpuParticle> {
    let mut rng = StdRng::seed_from_u64(sim.config.seed ^ 0xA55E_7711_u64);
    let m_star = sim.config.star_mass_solar as f32;
    let r_snow = sim.snow_line as f32;
    let mut out = Vec::with_capacity(count as usize);

    let r_min = 0.30_f32;
    let r_max = 42.0_f32;
    let ln_min = r_min.ln();
    let ln_max = r_max.ln();

    for i in 0..count {
        // Stratified log-radial distribution with richer inner/snow-line sampling
        let u = (i as f32 + rng.random::<f32>()) / count as f32;
        let r = (ln_min + u.powf(0.92) * (ln_max - ln_min)).exp();
        let angle = rng.random::<f32>() * TAU;

        // Flared disk vertical profile H(r) = 0.055 * r^1.2
        let h = 0.052 * r.powf(1.20);
        // Box-Muller-like approximation using sum of 3 uniforms
        let gauss = (rng.random::<f32>() + rng.random::<f32>() + rng.random::<f32>() - 1.5) * 0.9;
        let y = gauss * h;

        let v_k = (m_star / r).sqrt();
        let ecc_jit = (rng.random::<f32>() - 0.5) * 0.035;
        let pos = [r * angle.cos(), y, r * angle.sin()];
        let vel = [
            -v_k * angle.sin() * (1.0 + ecc_jit),
            (rng.random::<f32>() - 0.5) * v_k * 0.015,
            v_k * angle.cos() * (1.0 + ecc_jit),
        ];

        let comp = if r > r_snow { 1.0_f32 } else { 0.0_f32 };
        let heat = (0.55 / r.max(0.14)).powf(1.35).clamp(0.0, 1.0);
        // Stokes number distribution: mix of fine coupled dust (0.02) and faster-drifting pebbles (0.28)
        let stokes = 0.02 + 0.26 * rng.random::<f32>().powi(2);
        let size = 0.018 + 0.028 * rng.random::<f32>().powf(1.6);
        let bright = 0.45 + 0.70 * rng.random::<f32>();
        let seed = rng.random::<f32>();

        out.push(GpuParticle {
            pos_temp: [pos[0], pos[1], pos[2], heat],
            vel_size: [vel[0], vel[1], vel[2], size],
            meta: [comp, stokes, bright, seed],
        });
    }
    out
}
