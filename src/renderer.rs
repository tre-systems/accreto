//! WebGPU render passes in draw order.
//!
//! The compute pass advances dust tracers and emits impact debris.
//! The half-resolution nebula blends over the starfield. Particles,
//! orbit guides and raycast bodies share the full-resolution HDR target.
//! Post-processing applies bloom and tone mapping.

use crate::camera::Camera;
use crate::disk::GRID_BINS;
use crate::physics::{
    Body, BodyKind, ImpactEvent, ImpactRegime, MAX_GPU_BODIES, Moon, MoonComposition, OrbitGuide,
    Simulation, StarRole,
};
use crate::postprocess::{NEBULA_FORMAT, PostProcess};
use crate::units::{
    PlanetScaleMode, adaptive_zoom_scale, blackbody_rgb, effective_luminosity, hill_radius_au,
    star_effective_temp_k, star_radius_au,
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
const MAX_IMPACT_BURSTS: usize = 4;
const MAX_OVERLAY_SEGMENTS: usize = 12_288;
const MAX_PLANET_SLOTS: usize = MAX_GPU_BODIES + 4 + 16 + 64 + 12; // bodies + up to 3 bound stars & flyby + impact plumes + 3D moons + XUV tails

pub const DEFAULT_PARTICLE_COUNT: u32 = 60_032; // Exact multiple of WORKGROUP_SIZE (64)
pub const COMPACT_PARTICLE_COUNT: u32 = 28_032; // Mobile/tablet GPU default (exact multiple of 64)
pub const MIN_PARTICLE_COUNT: u32 = 16_384;
pub const MAX_PARTICLE_COUNT: u32 = 131_072;

#[inline]
pub fn align_particle_count(raw: u32) -> u32 {
    let clamped = raw.clamp(MIN_PARTICLE_COUNT, MAX_PARTICLE_COUNT);
    (clamped / WORKGROUP_SIZE) * WORKGROUP_SIZE
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SceneUniforms {
    pub view_proj: [[f32; 4]; 4],
    /// xy = render target size in pixels, zw = half-frustum tangents
    pub viewport: [f32; 4],
    /// xyz = camera position (AU), w = close-up focus blend
    pub camera_pos: [f32; 4],
    /// Camera offset from the selected body (AU), computed before rounding to f32.
    pub eye_from_focus: [f32; 4],
    /// xyz = camera_right, w = silicate dust sublimation radius (AU)
    pub camera_right: [f32; 4],
    /// xyz = camera_up, w = adaptive volumetric nebula raymarch step count (28 tablet / 40 desktop)
    pub camera_up: [f32; 4],
    /// xyz = camera_forward, w = compact GPU tier flag (1.0 on tablet/mobile, 0.0 on desktop)
    pub camera_forward: [f32; 4],
    /// x = time_sec, y = age_myr, z = gas_fraction, w = snow_line_au
    pub time_and_disk: [f32; 4],
    /// xyz = star linear RGB, w = star_visual_radius
    pub star_color_rad: [f32; 4],
    /// x = star_luminosity, y = star_flare, z = hz_inner, w = hz_outer
    pub star_and_hz: [f32; 4],
    /// x = show_nebula, y = r_in_au, z = r_out_au, w = giant_wake_count
    pub flags: [f32; 4],
    /// Up to 3 active stars (bound stars + flyby if < 3 bound): xyz = pos (AU), w = physical radius in AU (0 if inactive)
    pub star_pos_rad: [[f32; 4]; 3],
    /// Matching linear blackbody RGB + effective luminosity (L_sun): xyz = RGB, w = luminosity (0 if inactive)
    pub star_col_lum: [[f32; 4]; 3],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuImpactBurst {
    /// xyz = impact center pos (AU), w = intensity (0.5..2.5)
    pub pos_intensity: [f32; 4],
    /// xyz = COM velocity (AU/code), w = ejecta_speed_code
    pub vel_speed: [f32; 4],
    /// xyz = unit impact_axis (contact normal), w = b_param (0..1)
    pub axis_bparam: [f32; 4],
    /// xyz = unit rel_vel_dir, w = ice_fraction (0..1)
    pub rel_vel_ice: [f32; 4],
    /// xyz = unit plane_normal, w = seed
    pub plane_seed: [f32; 4],
    /// x = slice_start (u32), y = slice_quota (u32), z = regime (0..3), w = peak temperature bits
    pub slice_regime: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct SimComputeUniforms {
    /// x = dt_orb_total, y = dt_myr_total, z = host_mass_solar, w = gas_fraction
    pub dt_and_star: [f32; 4],
    /// x = snow_line_au, y = r_in_au, z = r_out_au, w = host_luminosity
    pub disk_and_lum: [f32; 4],
    /// x = particle_count, y = grav_body_count, z = substeps (1..16), w = frame_index
    pub counts: [u32; 4],
    /// x = burst_count (0..4), y = real_dt_sec.to_bits(), z = r_sublimation_au.to_bits(), w = is_circumbinary (0/1)
    pub burst_meta: [u32; 4],
    /// Up to 3 bound stars in disk-host frame: xyz = pos (AU), w = mass_solar (0 if inactive)
    pub stars: [[f32; 4]; 3],
    /// xyz = disk-host origin inertial acceleration (exact tidal frame), w = outer_trunc_au (0 if untruncated)
    pub origin_acc_trunc: [f32; 4],
    /// Up to 4 simultaneous disjoint workgroup-aligned anisotropic ejecta bursts
    pub bursts: [GpuImpactBurst; MAX_IMPACT_BURSTS],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuGravBody {
    /// xyz = pos (AU), w = mass_solar
    pub pos_mass: [f32; 4],
    /// x = capture_radius, y = hill_radius, z = total_mass_me, w = softening_sq
    pub radii: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuGiantWake {
    /// x = planet_azimuth_rad, y = radius_au, z = mass_weight, w = inv_width
    pub wake_params: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuParticle {
    /// xyz = pos (AU), w = heat
    pub pos_temp: [f32; 4],
    /// xyz = vel, w = visual_size
    pub vel_size: [f32; 4],
    /// x = comp (0=rock, 1=ice, 2=ejecta), y = stokes, z = brightness, w = seed
    pub props: [f32; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct GpuPlanet {
    /// xyz = pos (AU), w = visual_radius (AU)
    pub pos_rad: [f32; 4],
    /// For planets (`kind < 8.5`): x = iron_frac, y = total_mass_me, z = water_frac, w = gas_frac
    pub comp: [f32; 4],
    /// x = temp_k, y = excess_heat_k, z = spin_angle, w = axial_tilt
    pub thermal_spin: [f32; 4],
    /// x = kind (0..8 = BodyKind, 9 = protostar, 10 = impact flash), y = seed/age_t, z = ring_strength/intensity, w = selected
    pub props: [f32; 4],
    appearance: Appearance,
}

#[repr(C)]
#[derive(Default, Clone, Copy, Pod, Zeroable)]
struct Appearance {
    scars: [[f32; 4]; 4],
    scar_age: [f32; 4],
    // Outer radius, accretion disk weight, ice fraction, debris age fraction.
    rings: [f32; 4],
    // Atmosphere H/R and retention weight. For impacts, plane normal and peak K.
    medium: [f32; 4],
    visibility: [f32; 4],
    fill_direction: [f32; 4],
    fill_color: [f32; 4],
    // Moon centres and radii in physical host radii. Display orbits are compressed.
    satellites: [[f32; 4]; 4],
}

#[repr(C)]
#[derive(Clone, Copy, Pod, Zeroable)]
pub struct OverlaySegment {
    pub start: [f32; 3],
    pub end: [f32; 3],
    pub color: [f32; 4],
}

#[derive(Debug, Clone, Copy)]
pub struct VisualSettings {
    pub orbit_id: Option<u32>,
    pub flow: bool,
    pub flow_face: usize,
    pub show_nebula: bool,
    pub millimeter: bool,
    pub show_snow_line: bool,
    pub show_habitable_zone: bool,
    pub show_orbits: bool,
    pub show_axes: bool,
    pub bloom_strength: f32,
    pub scale_mode: PlanetScaleMode,
    pub compact_gpu: bool,
}

impl Default for VisualSettings {
    fn default() -> Self {
        // Gas disk and orbital paths are ON by default; Snow Line and Habitable Zone are opt-in via ⚙ or S/H.
        Self {
            orbit_id: None,
            flow: false,
            flow_face: 0,
            show_nebula: true,
            millimeter: false,
            show_snow_line: false,
            show_habitable_zone: false,
            show_orbits: true,
            show_axes: false,
            bloom_strength: 0.38,
            scale_mode: PlanetScaleMode::Adaptive,
            compact_gpu: false,
        }
    }
}

pub struct Renderer {
    scene_buf: wgpu::Buffer,
    compute_uniform_buf: wgpu::Buffer,
    grav_body_buf: wgpu::Buffer,
    disk_bins_buf: wgpu::Buffer,
    giant_wake_buf: wgpu::Buffer,
    planet_buf: wgpu::Buffer,
    overlay_buf: wgpu::Buffer,
    particle_buf: wgpu::Buffer,
    particle_count: u32,

    compute_layout: wgpu::BindGroupLayout,
    compute_bg: wgpu::BindGroup,
    compute_pipeline: wgpu::ComputePipeline,

    _mw_lut_tex: wgpu::Texture,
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

    // Reused across frames.
    by_mass_scratch: Vec<usize>,
    orbit_indices_scratch: Vec<usize>,
    planet_scratch: Vec<(f32, GpuPlanet)>,
    planet_upload: Vec<GpuPlanet>,
    overlay_segments: Vec<OverlaySegment>,
    frame_index: u32,
    elapsed_sec: f64,
    flow_sec: f32,
    ejecta_cursor: u32,
    compute_dirty: bool,
    last_focused_body_id: Option<u32>,
}

// Fraction of the source disk still visible. Treat the disks in their
// common tangent plane and handle concentric/total eclipses explicitly.
fn visible_disk(source: f32, blocker: f32, separation: f32) -> f32 {
    if separation >= source + blocker || source <= 0. {
        return 1.;
    }
    if separation <= (source - blocker).abs() {
        return (1. - (blocker / source).powi(2)).max(0.);
    }
    let x = (separation * separation + source * source - blocker * blocker) / (2. * separation);
    let a = (x / source).clamp(-1., 1.).acos();
    let b = ((separation - x) / blocker).clamp(-1., 1.).acos();
    let overlap = source * source * a + blocker * blocker * b - separation * source * a.sin();
    (1. - overlap / (std::f32::consts::PI * source * source)).clamp(0., 1.)
}

// Compute stellar eclipses once per body. Display magnification must never
// make an eclipse more likely. Triple overlaps use independent attenuation.
fn light_visibility(pos: Vec3, lights: &[[f32; 4]; 3], radii: &[f32; 3]) -> [f32; 4] {
    let mut visibility = [1.; 4];
    if radii[1] <= 0. {
        return visibility;
    }
    let rays = lights.map(|l| Vec4::from_array(l).truncate() - pos);
    for (i, ray) in rays.iter().enumerate() {
        if radii[i] <= 0. {
            continue;
        }
        let dist = ray.length().max(1e-7);
        for (j, other) in rays.iter().enumerate() {
            let d = other.length().max(1e-7);
            if d < dist && radii[j] > 0. {
                let sep = (*ray / dist - *other / d).length();
                visibility[i] *= visible_disk(radii[i] / dist, radii[j] / d, sep);
            }
        }
    }
    visibility
}

// The initial sparks and the plume share the rendered survivor's position
// between ticks. A grazing encounter has its own independent trajectory.
fn impact_origin<'a>(sim: &'a Simulation, ev: &ImpactEvent) -> (Vec3, Option<&'a Body>) {
    if ev.regime != ImpactRegime::HitAndRun
        && let Some(body) = sim.body_by_id(ev.survivor_id)
    {
        return (sim.display_position(body).as_vec3(), Some(body));
    }
    (ev.pos.as_vec3(), None)
}

// A bounded angular footprint keeps the initial flash resolvable in wide
// views. The ballistic particles still travel at their original world scale.
fn impact_display_radius(
    radius: f32,
    intensity: f32,
    host_distance: f32,
    depth: f32,
    zoom_scale: f32,
    mode: PlanetScaleMode,
) -> f32 {
    let local = (host_distance * 0.28).max(0.012);
    if mode == PlanetScaleMode::TrueScale {
        return (radius * 0.12).min(local);
    }
    let depth = depth.max(1e-5);
    let strength = ((intensity - 0.5) * 0.5).clamp(0., 1.).sqrt();
    let base = (radius * zoom_scale.clamp(0.10, 1.45)).min(local);
    let glow = (depth * (0.013 + 0.023 * strength)).min(0.46 * host_distance + 0.003 * depth);
    // Combine in quadrature to avoid a visible size change at the crossover.
    (base * base + glow * glow).sqrt().min(0.105 * depth)
}

impl Renderer {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        hdr_scene_format: wgpu::TextureFormat,
        surface_format: wgpu::TextureFormat,
        surface_is_srgb: bool,
        size: (u32, u32),
        sim: &Simulation,
        particle_count: u32,
    ) -> Self {
        let p_count = align_particle_count(particle_count);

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

        let disk_bins_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("DiskGrid GPU Bins Buffer"),
            size: (3 * GRID_BINS * std::mem::size_of::<[f32; 4]>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let giant_wake_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Giant Wake Storage Buffer"),
            size: (MAX_GIANT_WAKES * std::mem::size_of::<GpuGiantWake>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let planet_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Planets Storage Buffer"),
            size: (MAX_PLANET_SLOTS * std::mem::size_of::<GpuPlanet>()) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let overlay_buf = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("Overlays Vertex Buffer"),
            size: (MAX_OVERLAY_SEGMENTS * std::mem::size_of::<OverlaySegment>()) as u64,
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
            source: wgpu::ShaderSource::Wgsl(crate::shaders::DISK_COMPUTE.into()),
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
            &disk_bins_buf,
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

        // === 2. OBSIDIAN BACKDROP PIPELINE + ONE-SHOT PRE-BAKED MILKY WAY LUT ===
        let backdrop_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Backdrop Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::shaders::BACKDROP.into()),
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

        // Bake the static Milky Way once to keep noise sampling out of the frame loop.
        let mw_lut_tex = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("Milky Way Equirectangular LUT"),
            size: wgpu::Extent3d {
                width: 512,
                height: 256,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: NEBULA_FORMAT,
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let mw_lut_view = mw_lut_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let mw_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("Milky Way LUT Sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            address_mode_u: wgpu::AddressMode::Repeat,
            address_mode_v: wgpu::AddressMode::ClampToEdge,
            ..Default::default()
        });
        {
            let mw_bake_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
                label: Some("Milky Way Bake Pipeline Layout"),
                bind_group_layouts: &[],
                immediate_size: 0,
            });
            let mw_bake_pipe = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                label: Some("Milky Way Bake Pipeline"),
                layout: Some(&mw_bake_layout),
                vertex: wgpu::VertexState {
                    module: &backdrop_shader,
                    entry_point: Some("vs_main"),
                    buffers: &[],
                    compilation_options: Default::default(),
                },
                fragment: Some(wgpu::FragmentState {
                    module: &backdrop_shader,
                    entry_point: Some("fs_bake_mw"),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: NEBULA_FORMAT,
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
            let mut bake_enc = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("Milky Way LUT Bake Encoder"),
            });
            {
                let mut bpass = bake_enc.begin_render_pass(&wgpu::RenderPassDescriptor {
                    label: Some("Milky Way LUT Bake Pass"),
                    color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                        view: &mw_lut_view,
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
                bpass.set_pipeline(&mw_bake_pipe);
                bpass.draw(0..3, 0..1);
            }
            queue.submit(Some(bake_enc.finish()));
        }

        let backdrop_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("Backdrop LUT Layout"),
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
                    ty: wgpu::BindingType::Sampler(wgpu::SamplerBindingType::Filtering),
                    count: None,
                },
            ],
        });
        let backdrop_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Backdrop BG"),
            layout: &backdrop_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: scene_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(&mw_lut_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::Sampler(&mw_sampler),
                },
            ],
        });
        let backdrop_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Backdrop Pipeline Layout"),
            bind_group_layouts: &[Some(&backdrop_layout)],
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
                    format: hdr_scene_format,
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

        // === 3. HALF-RES VOLUMETRIC NEBULA DISK PIPELINE (WRITES PREMULTIPLIED RGBA TO HALF-RES TARGET) ===
        let nebula_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Nebula Disk Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::shaders::NEBULA_DISK.into()),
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
                    resource: disk_bins_buf.as_entire_binding(),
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
        let nebula_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Nebula Half-Res Pipeline"),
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
                    format: NEBULA_FORMAT,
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

        let additive_blend = wgpu::BlendState {
            color: wgpu::BlendComponent {
                src_factor: wgpu::BlendFactor::One,
                dst_factor: wgpu::BlendFactor::One,
                operation: wgpu::BlendOperation::Add,
            },
            alpha: wgpu::BlendComponent::OVER,
        };

        let premul_alpha_blend = wgpu::BlendState {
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

        // === 4. DIAMOND-CORE PARTICLE SWARM PIPELINE (3-VERTEX TRIANGLES, ADDITIVE) ===
        let particle_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Particles Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::shaders::PARTICLES.into()),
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
                    format: hdr_scene_format,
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

        // === 5. OPTIONAL 3D SCIENTIFIC OVERLAYS PIPELINE ===
        let overlay_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Overlays Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::shaders::OVERLAYS.into()),
        });
        let overlay_bg = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("Overlay BG"),
            layout: &scene_only_layout,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: scene_buf.as_entire_binding(),
            }],
        });
        let overlay_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Overlay Pipeline Layout"),
            bind_group_layouts: &[Some(&scene_only_layout)],
            immediate_size: 0,
        });
        let overlay_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Overlay Line Pipeline"),
            layout: Some(&overlay_pipe_layout),
            vertex: wgpu::VertexState {
                module: &overlay_shader,
                entry_point: Some("vs_main"),
                buffers: &[wgpu::VertexBufferLayout {
                    array_stride: std::mem::size_of::<OverlaySegment>() as u64,
                    step_mode: wgpu::VertexStepMode::Instance,
                    attributes: &wgpu::vertex_attr_array![0 => Float32x3, 1 => Float32x3, 2 => Float32x4],
                }],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &overlay_shader,
                entry_point: Some("fs_main"),
                targets: &[Some(wgpu::ColorTargetState {
                    format: hdr_scene_format,
                    blend: Some(wgpu::BlendState::ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState {
                topology: wgpu::PrimitiveTopology::TriangleStrip,
                ..Default::default()
            },
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview_mask: None,
            cache: None,
        });

        // === 6. PREMULTIPLIED ANALYTIC RAYCAST PROTOSTAR, PLANETS, GLINTS & SHOCKWAVES ===
        let planet_shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("Planets Raycast Shader"),
            source: wgpu::ShaderSource::Wgsl(crate::shaders::PLANETS.into()),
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
        let post = PostProcess::new(
            device,
            queue,
            hdr_scene_format,
            surface_format,
            surface_is_srgb,
            size,
        );

        let planet_pipe_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("Planets Pipeline Layout"),
            bind_group_layouts: &[Some(&planet_layout), Some(post.nebula_layout())],
            immediate_size: 0,
        });
        let planet_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("Planets Premultiplied Pipeline"),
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
                    format: hdr_scene_format,
                    blend: Some(premul_alpha_blend),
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

        Self {
            scene_buf,
            compute_uniform_buf,
            grav_body_buf,
            disk_bins_buf,
            giant_wake_buf,
            planet_buf,
            overlay_buf,
            particle_buf,
            particle_count: p_count,
            compute_layout,
            compute_bg,
            compute_pipeline,
            _mw_lut_tex: mw_lut_tex,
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
            by_mass_scratch: Vec::with_capacity(MAX_GPU_BODIES),
            orbit_indices_scratch: Vec::with_capacity(16),
            planet_scratch: Vec::with_capacity(MAX_PLANET_SLOTS),
            planet_upload: Vec::with_capacity(MAX_PLANET_SLOTS),
            overlay_segments: Vec::with_capacity(MAX_OVERLAY_SEGMENTS),
            frame_index: 0,
            elapsed_sec: 0.0,
            flow_sec: 0.,
            ejecta_cursor: 0,
            compute_dirty: true,
            last_focused_body_id: None,
        }
    }

    pub fn mark_dirty(&mut self) {
        self.compute_dirty = true;
    }

    pub fn particle_count(&self) -> u32 {
        self.particle_count
    }

    /// Reseed dust in place when the particle count is unchanged.
    pub fn reseed_particles(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        sim: &Simulation,
        new_count: u32,
    ) {
        let count = align_particle_count(new_count);
        let initial = seed_disk_particles(sim, count);
        self.compute_dirty = true;
        self.ejecta_cursor = 0;
        if count == self.particle_count {
            queue.write_buffer(&self.particle_buf, 0, bytemuck::cast_slice(&initial));
            return;
        }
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
            &self.disk_bins_buf,
            &self.particle_buf,
        );
        self.particle_bg = make_particle_bg(
            device,
            &self.particle_layout,
            &self.scene_buf,
            &self.particle_buf,
        );
    }

    pub fn resize(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        size: (u32, u32),
        bloom_strength: f32,
    ) {
        self.post.resize(device, queue, size, bloom_strength);
    }

    #[allow(clippy::too_many_arguments)]
    pub fn render(
        &mut self,
        device: &wgpu::Device,
        queue: &wgpu::Queue,
        swapchain_view: Option<&wgpu::TextureView>,
        sim: &mut Simulation,
        camera: &Camera,
        visual: &VisualSettings,
        real_dt_sec: f32,
        dt_orb_code: f32,
        dt_myr: f32,
        speed_mult: f32,
        paused: bool,
    ) {
        self.frame_index = self.frame_index.wrapping_add(1);
        // Fade moons at higher speeds to avoid strobing.
        let moon_vis = if paused {
            1.0_f32
        } else {
            ((0.18 - speed_mult) / 0.06).clamp(0.0, 1.0)
        };
        if !paused {
            // Drive gas shear from the orbital clock so it stays in phase with the planets.
            self.elapsed_sec += f64::from(dt_orb_code) / (2.6 * std::f64::consts::TAU);
        }

        // Gravity and wakes share a mass ranking when GPU slots are limited.
        self.by_mass_scratch.clear();
        for (i, b) in sim.bodies.iter().enumerate() {
            if b.alive {
                self.by_mass_scratch.push(i);
            }
        }
        self.by_mass_scratch.sort_by(|&a, &b| {
            sim.bodies[b]
                .total_mass_me()
                .total_cmp(&sim.bodies[a].total_mass_me())
        });

        if sim.selected_body_id.is_some() {
            self.last_focused_body_id = sim.selected_body_id;
        } else if camera.scale_blend < 0.005 {
            self.last_focused_body_id = None;
        }
        let blend_focus_id = sim.selected_body_id.or(self.last_focused_body_id);

        let eye = camera.eye_position();
        let eye_dist = eye.length() as f64;
        let free_zoom_scale = adaptive_zoom_scale(eye_dist);
        let star_vis_rad_f64 = sim.star_visual_radius_for_mode(eye_dist, visual.scale_mode);
        let star_vis_rad = star_vis_rad_f64 as f32;

        // Compute azimuths and weights once per planet instead of at each ray step.
        let mut wakes = [GpuGiantWake::zeroed(); MAX_GIANT_WAKES];
        let mut wake_count = 0usize;
        for &idx in &self.by_mass_scratch {
            if wake_count >= MAX_GIANT_WAKES {
                break;
            }
            let b = &sim.bodies[idx];
            let m = b.total_mass_me();
            if m < 5.0 {
                break;
            }
            if b.is_rogue || b.eccentricity >= 1.0 {
                continue;
            }
            let pos = sim.display_position(b);
            let radius = pos.xz().length().max(0.1);
            let rp = radius as f32;
            let pang = pos.z.atan2(pos.x) as f32;
            // Illustrative wake strength scales with planet mass in units of
            // the local thermal mass. Hotter, thicker disks open the spiral.
            let h = sim.disk.sample_h_over_r(radius).clamp(0.022, 0.12);
            let thermal_ratio = b.total_mass_solar() / (sim.host_mass_solar() * h.powi(3));
            let mass_w = (0.40 * thermal_ratio.ln_1p()).min(1.05) as f32;
            let inv_w = 1.0 / (rp * (2. * h.sqrt() as f32).clamp(0.26, 0.55)).max(0.06);
            wakes[wake_count] = GpuGiantWake {
                wake_params: [pang, rp, mass_w, inv_w],
            };
            wake_count += 1;
        }
        // Align the outer wake with the companion that truncates the disk.
        if wake_count < MAX_GIANT_WAKES
            && sim.disk.outer_trunc_au > 0.0
            && let Some(outer_s) = sim
                .stars
                .iter()
                .find(|s| s.role == StarRole::OuterCompanion)
        {
            let r_edge = (sim.disk.outer_trunc_au * 0.88) as f32;
            let s_ang = (outer_s.pos.z as f32).atan2(outer_s.pos.x as f32);
            wakes[wake_count] = GpuGiantWake {
                wake_params: [s_ang, r_edge, 0.58, 1.0 / (r_edge * 0.28).max(0.5)],
            };
            wake_count += 1;
        }

        // Assign each ejecta burst whole workgroups.
        let mut bursts = [GpuImpactBurst::zeroed(); MAX_IMPACT_BURSTS];
        let mut burst_count = 0usize;
        let max_quota = ((self.particle_count / 12) / WORKGROUP_SIZE).max(2) * WORKGROUP_SIZE;
        for index in 0..sim.impact_events.len() {
            let ev = &sim.impact_events[index];
            if !ev.ejecta_spawned && burst_count < MAX_IMPACT_BURSTS {
                let (origin, _) = impact_origin(sim, ev);
                let raw_quota =
                    (512.0 + 768.0 * ev.intensity.sqrt() + 420.0 * ev.ejecta_mass_me.sqrt())
                        .clamp(512.0, 1920.0) as u32;
                let quota = (raw_quota.div_ceil(WORKGROUP_SIZE) * WORKGROUP_SIZE).min(max_quota);
                let start =
                    (self.ejecta_cursor / WORKGROUP_SIZE) * WORKGROUP_SIZE % self.particle_count;
                self.ejecta_cursor = (start + quota) % self.particle_count;

                bursts[burst_count] = GpuImpactBurst {
                    pos_intensity: origin.extend(ev.intensity).to_array(),
                    vel_speed: [
                        ev.vel.x as f32,
                        ev.vel.y as f32,
                        ev.vel.z as f32,
                        ev.ejecta_speed_code,
                    ],
                    axis_bparam: [
                        ev.impact_axis.x as f32,
                        ev.impact_axis.y as f32,
                        ev.impact_axis.z as f32,
                        ev.impact_param_b,
                    ],
                    rel_vel_ice: [
                        ev.rel_vel_dir.x as f32,
                        ev.rel_vel_dir.y as f32,
                        ev.rel_vel_dir.z as f32,
                        ev.ice_fraction,
                    ],
                    plane_seed: [
                        ev.plane_normal.x as f32,
                        ev.plane_normal.y as f32,
                        ev.plane_normal.z as f32,
                        ev.seed,
                    ],
                    slice_regime: [start, quota, ev.regime as u32, ev.peak_temp_k.to_bits()],
                };
                sim.impact_events[index].ejecta_spawned = true;
                burst_count += 1;
            }
        }

        let host_mass = sim.host_mass_solar();
        let star_lum = sim.host_effective_luminosity() as f32;
        let is_cb = sim.config.star_architecture.is_circumbinary();
        let r_sub_vis = dust_inner_edge(sim, is_cb);

        let need_compute_upload =
            !sim.preview && (!paused || burst_count != 0 || self.compute_dirty);
        if need_compute_upload {
            let mut grav_bodies = [GpuGravBody::zeroed(); MAX_GRAV_BODIES];
            let mut grav_count = 0usize;
            for &idx in &self.by_mass_scratch {
                if grav_count >= MAX_GRAV_BODIES {
                    break;
                }
                let b = &sim.bodies[idx];
                // Small embryos still interact in the simulation. Only tracer gravity skips them.
                if b.total_mass_me() < 0.05 && !b.is_rogue {
                    continue;
                }
                let pos = sim.display_position(b);
                let r = pos.length().max(0.05);
                let rh = hill_radius_au(r, b.total_mass_me(), host_mass) as f32;
                let ref_r = b.visual_radius() as f32;
                // Capture and softening use Hill scales with fixed AU floors, independent of zoom.
                let r_cap = (rh * 0.18).min(ref_r * 0.45).max(0.005);
                let soft = (rh * 0.25).max(0.014);
                grav_bodies[grav_count] = GpuGravBody {
                    pos_mass: [
                        pos.x as f32,
                        pos.y as f32,
                        pos.z as f32,
                        b.total_mass_solar() as f32,
                    ],
                    radii: [r_cap, rh.max(0.015), b.total_mass_me() as f32, soft * soft],
                };
                grav_count += 1;
            }
            // A flyby takes priority over the lightest body if the buffer is full.
            if sim.flyby_star.active {
                let slot = if grav_count < MAX_GRAV_BODIES {
                    let s = grav_count;
                    grav_count += 1;
                    s
                } else {
                    MAX_GRAV_BODIES - 1
                };
                let fp = sim.flyby_star.pos;
                let soft = 0.42_f32;
                grav_bodies[slot] = GpuGravBody {
                    pos_mass: [
                        fp.x as f32,
                        fp.y as f32,
                        fp.z as f32,
                        sim.flyby_star.mass_solar as f32,
                    ],
                    radii: [
                        0.06,
                        2.5,
                        (sim.flyby_star.mass_solar / 3.003e-6) as f32,
                        soft * soft,
                    ],
                };
            }
            queue.write_buffer(&self.grav_body_buf, 0, bytemuck::cast_slice(&grav_bodies));
            queue.write_buffer(
                &self.disk_bins_buf,
                0,
                bytemuck::cast_slice(&sim.disk.gpu_bins),
            );
            if visual.flow {
                // One extra bank only in Flow. The first pair contains the
                // upwind face rate and converging cells, the second holds
                // markers for the four bodies gaining mass fastest.
                let mut bins = [[0_f32; 4]; GRID_BINS];
                for (k, bin) in bins.iter_mut().enumerate() {
                    bin[0] = sim.disk.flux[k] as f32;
                    bin[1] = f32::from(sim.disk.trap_at(k));
                }
                let mut feeding = [0_usize; MAX_GPU_BODIES];
                let count = self.by_mass_scratch.len().min(MAX_GPU_BODIES);
                let feeding = &mut feeding[..count];
                feeding.copy_from_slice(&self.by_mass_scratch[..count]);
                feeding.sort_unstable_by(|&i, &j| {
                    sim.bodies[j]
                        .accretion_rate
                        .total_cmp(&sim.bodies[i].accretion_rate)
                });
                for (bin, &i) in bins.iter_mut().zip(feeding.iter().take(4)) {
                    let b = &sim.bodies[i];
                    if b.accretion_rate > 0.001 && !b.is_rogue {
                        let pos = sim.display_position(b);
                        bin[2] = pos.x as f32;
                        bin[3] = pos.z as f32;
                    }
                }
                if !paused {
                    self.flow_sec += real_dt_sec;
                }
                bins[4][2] = self.flow_sec;
                bins[4][3] = visual.flow_face as f32;
                bins[5][2] = sim.disk.sublimated_me_myr as f32;
                queue.write_buffer(
                    &self.disk_bins_buf,
                    std::mem::size_of_val(&sim.disk.gpu_bins) as u64,
                    bytemuck::cast_slice(&bins),
                );
            }
            queue.write_buffer(&self.giant_wake_buf, 0, bytemuck::cast_slice(&wakes));

            // Limit the tracer step using the orbital time at the inner edge.
            let dt_gpu_safe = (0.28 * (sim.disk.r_in as f32).powf(1.5)
                / (host_mass as f32).max(0.1).sqrt())
            .clamp(0.024, 0.085);
            let gpu_substeps = if paused {
                1
            } else {
                ((dt_orb_code / dt_gpu_safe).ceil() as u32).clamp(1, 16)
            };

            let mut gpu_stars = [[0.0_f32; 4]; 3];
            for (si, st) in sim.stars.iter().take(3).enumerate() {
                gpu_stars[si] = st
                    .display_position(sim.display_dt())
                    .as_vec3()
                    .extend(st.mass_solar as f32)
                    .to_array();
            }

            let compute_u = SimComputeUniforms {
                dt_and_star: [
                    if paused { 0.0 } else { dt_orb_code },
                    if paused { 0.0 } else { dt_myr },
                    host_mass as f32,
                    sim.gas_fraction as f32,
                ],
                disk_and_lum: [
                    sim.snow_line as f32,
                    sim.disk.r_in as f32,
                    sim.disk.r_out as f32,
                    star_lum,
                ],
                counts: [
                    self.particle_count,
                    grav_count as u32,
                    gpu_substeps,
                    self.frame_index,
                ],
                burst_meta: [
                    burst_count as u32,
                    if paused {
                        0.0_f32.to_bits()
                    } else {
                        real_dt_sec.to_bits()
                    },
                    r_sub_vis.to_bits(),
                    if is_cb { 1 } else { 0 },
                ],
                stars: gpu_stars,
                origin_acc_trunc: [
                    sim.origin_acc.x as f32,
                    sim.origin_acc.y as f32,
                    sim.origin_acc.z as f32,
                    sim.disk.outer_trunc_au as f32,
                ],
                bursts,
            };
            queue.write_buffer(&self.compute_uniform_buf, 0, bytemuck::bytes_of(&compute_u));
            self.compute_dirty = false;
        }

        // Keep dust motion in sync even while Analysis covers the scene.
        let mut encoder = device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("Accreto Frame Encoder"),
        });

        // (1) Single fused-substep Compute Pass (2D workgroup dispatch per WebGPU limits)
        if !sim.preview && (!paused || burst_count != 0) {
            let max_wg_x = device.limits().max_compute_workgroups_per_dimension;
            let total_groups = self.particle_count.div_ceil(WORKGROUP_SIZE);
            let groups_x = total_groups.min(max_wg_x);
            let groups_y = total_groups.div_ceil(groups_x);

            let mut cpass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("Disk Particle Fused Compute Pass"),
                timestamp_writes: None,
            });
            cpass.set_pipeline(&self.compute_pipeline);
            cpass.set_bind_group(0, &self.compute_bg, &[]);
            cpass.dispatch_workgroups(groups_x, groups_y, 1);
        }

        let Some(swapchain_view) = swapchain_view else {
            queue.submit(Some(encoder.finish()));
            return;
        };

        // Scene lighting
        let (right, up, forward) = camera.basis_vectors();
        let vp = camera.view_proj_matrix();
        let (width, height) = self.post.size();
        let tan_y = (camera.fov_y * 0.5).tan();

        let star_temp = sim.host_weighted_temp_k();
        let star_rgb = blackbody_rgb(star_temp);

        let mut light_pos_rad = [[0.0_f32; 4]; 3];
        let mut light_col_lum = [[0.0_f32; 4]; 3];
        let mut light_radii = [0.; 3];
        let mut n_lights = 0usize;
        for (si, st) in sim.stars.iter().take(3).enumerate() {
            light_radii[si] = star_radius_au(st.mass_solar, sim.age_myr) as f32;
            let st_temp = star_effective_temp_k(st.mass_solar, sim.age_myr);
            let st_rgb = blackbody_rgb(st_temp);
            let st_gas = if st.role == StarRole::OuterCompanion {
                0.0
            } else {
                sim.gas_fraction
            };
            let st_lum = effective_luminosity(st.mass_solar, sim.age_myr, st_gas) as f32;
            light_pos_rad[n_lights] = st
                .display_position(sim.display_dt())
                .as_vec3()
                .extend(light_radii[si])
                .to_array();
            light_col_lum[n_lights] = [st_rgb[0], st_rgb[1], st_rgb[2], st_lum.max(0.002)];
            n_lights += 1;
        }
        // A flyby can fill a spare light slot.
        if sim.flyby_star.active && n_lights < 3 {
            light_radii[n_lights] = star_radius_au(sim.flyby_star.mass_solar, 100.) as f32;
            let fly_rgb = blackbody_rgb(sim.flyby_star.temp_k);
            let fly_lum = effective_luminosity(sim.flyby_star.mass_solar, 25.0, 0.0) as f32;
            light_pos_rad[n_lights] = [
                sim.flyby_star.pos.x as f32,
                sim.flyby_star.pos.y as f32,
                sim.flyby_star.pos.z as f32,
                light_radii[n_lights],
            ];
            light_col_lum[n_lights] = [fly_rgb[0], fly_rgb[1], fly_rgb[2], fly_lum.max(0.005)];
        }

        let nebula_steps = if visual.compact_gpu {
            28.0_f32
        } else {
            40.0_f32
        };
        let compact_flag = if visual.compact_gpu { 1.0_f32 } else { 0.0_f32 };

        let scene_u = SceneUniforms {
            view_proj: vp.to_cols_array_2d(),
            viewport: [width as f32, height as f32, camera.aspect * tan_y, tan_y],
            camera_pos: [eye.x, eye.y, eye.z, camera.scale_blend],
            eye_from_focus: camera.eye_from_focus().extend(0.0).to_array(),
            camera_right: [right.x, right.y, right.z, r_sub_vis],
            camera_up: [up.x, up.y, up.z, nebula_steps],
            camera_forward: [forward.x, forward.y, forward.z, compact_flag],
            time_and_disk: [
                self.elapsed_sec as f32,
                sim.age_myr as f32,
                sim.gas_fraction as f32,
                sim.snow_line as f32,
            ],
            star_color_rad: [star_rgb[0], star_rgb[1], star_rgb[2], star_vis_rad],
            star_and_hz: [
                star_lum.clamp(0.15, 4.5),
                sim.star_flare,
                sim.hz_inner as f32,
                sim.hz_outer as f32,
            ],
            flags: [
                if sim.preview {
                    0.
                } else if visual.flow {
                    3.
                } else if !visual.show_nebula {
                    0.
                } else if visual.millimeter {
                    2.
                } else {
                    1.
                },
                sim.disk.r_in as f32,
                sim.disk.r_out as f32,
                wake_count as f32,
            ],
            star_pos_rad: light_pos_rad,
            star_col_lum: light_col_lum,
        };
        queue.write_buffer(&self.scene_buf, 0, bytemuck::bytes_of(&scene_u));

        // 3. Build back-to-front sorted protostar(s) + planets + volumetric impact shockwaves
        self.planet_scratch.clear();
        self.planet_upload.clear();

        // All active bound stars (1 for Single, 2 for Close/Wide Binary, 3 for Hierarchical Trinary; kind = 9.0)
        for (si, st) in sim.stars.iter().enumerate() {
            let sp = st.display_position(sim.display_dt()).as_vec3();
            let st_rad = sim.star_display_radius_for_mode(si, eye_dist, visual.scale_mode) as f32;
            let st_temp = star_effective_temp_k(st.mass_solar, sim.age_myr);
            let st_rgb = blackbody_rgb(st_temp);
            let is_outer = if st.role == StarRole::OuterCompanion {
                1.0
            } else {
                0.0
            };
            let corona_tight = if sim.config.star_architecture.is_circumbinary()
                && st.role != StarRole::OuterCompanion
            {
                0.36
            } else {
                1.0
            };
            let st_seed = 0.50 + si as f32 * 0.27;
            self.planet_scratch.push((
                (sp - eye).length_squared(),
                GpuPlanet {
                    appearance: Appearance::default(),
                    pos_rad: [sp.x, sp.y, sp.z, st_rad],
                    comp: [st_rgb[0], st_rgb[1], st_rgb[2], corona_tight],
                    thermal_spin: [
                        st_temp as f32,
                        0.0,
                        self.elapsed_sec as f32 * (0.20 + 0.04 * si as f32),
                        0.0,
                    ],
                    props: [9.0, st_seed, 0.0, is_outer],
                },
            ));
        }

        // Kind 9 uses the flyby star’s colour.
        if sim.flyby_star.active {
            let fp = Vec3::new(
                sim.flyby_star.pos.x as f32,
                sim.flyby_star.pos.y as f32,
                sim.flyby_star.pos.z as f32,
            );
            let fly_rgb = blackbody_rgb(sim.flyby_star.temp_k);
            let phys_fly_rad = star_radius_au(sim.flyby_star.mass_solar, 100.0) as f32;
            let fly_rad = match visual.scale_mode {
                PlanetScaleMode::TrueScale => phys_fly_rad.max(0.0005),
                PlanetScaleMode::Adaptive => {
                    let base_fly = (0.11 + 0.045 * (sim.flyby_star.mass_solar as f32).powf(0.45))
                        .clamp(0.08, 0.17);
                    (base_fly * free_zoom_scale as f32).max(phys_fly_rad)
                }
            };
            self.planet_scratch.push((
                (fp - eye).length_squared(),
                GpuPlanet {
                    appearance: Appearance::default(),
                    pos_rad: [fp.x, fp.y, fp.z, fly_rad],
                    comp: [fly_rgb[0], fly_rgb[1], fly_rgb[2], 1.0],
                    thermal_spin: [
                        sim.flyby_star.temp_k as f32,
                        0.0,
                        self.elapsed_sec as f32 * 0.25,
                        0.0,
                    ],
                    props: [9.0, 0.73, 0.0, 1.0],
                },
            ));
        }

        let mut moon_slots_used = 0usize;
        let mut tail_slots_used = 0usize;
        for &idx in self.by_mass_scratch.iter().take(MAX_GPU_BODIES) {
            let b = &sim.bodies[idx];
            let pos = sim.display_position(b).as_vec3();
            let total = b.total_mass_me().max(1e-9);
            let kind = b.classify();
            let rings = b.rings(sim.gas_fraction, sim.age_myr, host_mass);
            let encoded_ring = rings.strength;
            let (height, air) = b.atmosphere();
            let visibility = light_visibility(pos, &light_pos_rad, &light_radii);
            // Irradiance from a nearby contact flash, cooling in blackbody color as the plume expands.
            let mut fill = Vec3::ZERO;
            let mut fill_direction = Vec3::ZERO;
            for ev in &sim.impact_events {
                if ev.age_t >= 0.56 {
                    continue;
                }
                let delta = if ev.survivor_id == b.id && ev.regime != ImpactRegime::HitAndRun {
                    // A light at the survivor's centre has no incident direction.
                    ev.impact_axis.as_vec3() * ev.radius_au * 0.5
                } else {
                    ev.pos.as_vec3() - pos
                };
                let attenuation = 1. + delta.length_squared() / ev.radius_au.powi(2);
                let fade = (1. - ev.age_t / 0.56).powi(3);
                let energy = ev.intensity * 1.25 * fade / attenuation;
                let cool_temp_k =
                    1400.0 + (f64::from(ev.peak_temp_k) - 1400.0).max(0.0) * f64::from(fade.sqrt());
                fill_direction += delta.normalize_or_zero() * energy;
                fill += Vec3::from_array(blackbody_rgb(cool_temp_k)) * energy;
            }
            let has_any_ring = encoded_ring.abs() > 0.05;
            // The planet shader uses the camera-to-focus vector for a close-up.
            // An Orrery marker is off-axis and must keep its own world position.
            let is_selected = sim.selected_body_id == Some(b.id);
            let is_focus_blended = blend_focus_id == Some(b.id);
            let disp_rad = camera.body_radius(
                b,
                star_vis_rad_f64,
                has_any_ring,
                free_zoom_scale,
                visual.scale_mode,
                is_focus_blended,
            ) as f32;
            let disp_rad = if visual.orbit_id == Some(b.id)
                && visual.scale_mode == PlanetScaleMode::Adaptive
            {
                disp_rad.max(camera.distance * 0.005)
            } else {
                disp_rad
            };
            let selected = if is_selected { 1.0 } else { 0.0 };
            let host_slot = self.planet_scratch.len();
            self.planet_scratch.push((
                (pos - eye).length_squared(),
                GpuPlanet {
                    appearance: Appearance {
                        scars: b.impact_scars,
                        scar_age: b
                            .scar_ages_myr
                            .map(|epoch| (sim.age_myr - epoch).max(0.) as f32),
                        rings: [
                            rings.outer_rp,
                            rings.accreting,
                            rings.ice,
                            b.debris_age(sim.age_myr).clamp(0., 1.) as f32,
                        ],
                        medium: [height, air, b.eq_temp_k as f32, b.envelope_opacity()],
                        visibility,
                        fill_direction: fill_direction.normalize_or_zero().extend(0.).to_array(),
                        fill_color: fill.extend(moon_vis).to_array(),
                        satellites: [[0.; 4]; 4],
                    },
                    pos_rad: [pos.x, pos.y, pos.z, disp_rad],
                    comp: [
                        (b.iron_me / total) as f32,
                        total as f32,
                        (b.water_me / total) as f32,
                        (b.gas_me / total) as f32,
                    ],
                    thermal_spin: [
                        b.temperature_k as f32,
                        b.excess_heat_k as f32,
                        b.spin_angle as f32,
                        b.axial_tilt,
                    ],
                    props: [kind.as_u32() as f32, b.seed, encoded_ring, selected],
                },
            ));

            // Moons (kind 11)
            // CPU-culled when moons on distant non-selected planets project sub-pixel (< 0.00055 rad).
            let body_dist = (pos - eye).length().max(0.05);
            let moon_proj = (disp_rad * 0.24) / body_dist;
            if moon_vis > 0.01
                && disp_rad >= 0.0018
                && !b.moons.is_empty()
                && moon_slots_used < 64
                && (is_selected || moon_proj >= 0.00055)
            {
                let r_orb_body = pos.length().max(0.05);
                let rh = hill_radius_au(r_orb_body as f64, total, host_mass) as f32;
                let max_moon_r =
                    ((r_orb_body - star_vis_rad) * 0.45).min((rh * 0.62).max(disp_rad * 5.6));
                let tilt_plane = b.axial_tilt;
                let ct = tilt_plane.cos();
                let st = tilt_plane.sin();
                // Orthonormal basis in host's true equatorial/ring plane: u_eq = +X, v_eq = rotate_x(+Z, tilt_plane)
                let u_eq = Vec3::X;
                let v_eq = Vec3::new(0.0, -st, ct);
                for (slot, (moon, m_orb_r)) in
                    moon_radii(&b.moons, disp_rad, max_moon_r, has_any_ring).enumerate()
                {
                    if moon_slots_used >= 64 {
                        break;
                    }
                    let theta = moon.display_phase(sim.moon_interpolation_years());
                    let direction = u_eq * theta.cos() - v_eq * theta.sin();
                    let m_pos = pos + direction * m_orb_r;
                    let moon_rp = (moon.radius_re / b.physical_radius_earth().max(0.01)) as f32;
                    self.planet_scratch[host_slot].1.appearance.satellites[slot] = (direction
                        * moon.orbit_rp as f32)
                        .extend(moon_rp)
                        .to_array();
                    let m_rad = (disp_rad
                        * (0.13 + 0.12 * (moon.radius_re as f32 / 0.42).clamp(0.35, 1.15)))
                    .clamp(disp_rad * 0.11, disp_rad * 0.26);
                    let comp_code = match moon.composition {
                        MoonComposition::Rocky => 0.0_f32,
                        MoonComposition::Volcanic => 1.0_f32,
                        MoonComposition::Icy => 2.0_f32,
                        MoonComposition::HazyTitan => 3.0_f32,
                    };
                    self.planet_scratch.push((
                        (m_pos - eye).length_squared(),
                        GpuPlanet {
                            appearance: Appearance {
                                visibility,
                                // Physical orbital distance in host radii for planetshine.
                                medium: [moon.orbit_rp as f32, air, moon_rp, 0.],
                                ..Default::default()
                            },
                            pos_rad: [m_pos.x, m_pos.y, m_pos.z, m_rad],
                            // The shader uses the host sphere to calculate eclipses.
                            comp: [pos.x, pos.y, pos.z, disp_rad],
                            thermal_spin: [comp_code, 0.0, theta, b.axial_tilt],
                            props: [11.0, moon.seed, moon_vis, selected],
                        },
                    ));
                    moon_slots_used += 1;
                }
            }

            // Sort the escaping atmosphere (kind 12) forward so the shader can clip it against the planet.
            if b.xuv_tail_strength > 0.12 && disp_rad >= 0.0018 && tail_slots_used < 12 {
                let r_body = pos.length().max(0.03);
                let anti_star = pos / r_body;
                let vel_dir =
                    Vec3::new(b.vel.x as f32, b.vel.y as f32, b.vel.z as f32).normalize_or_zero();
                let tail_len = (disp_rad * (4.4 + 3.6 * b.xuv_tail_strength))
                    .min((r_body * 0.85).max(disp_rad * 3.0))
                    .max(disp_rad * 2.6);
                let tail_sort_key = (body_dist - disp_rad * 0.15).max(0.0).powi(2);
                self.planet_scratch.push((
                    tail_sort_key,
                    GpuPlanet {
                        appearance: Appearance::default(),
                        pos_rad: [pos.x, pos.y, pos.z, disp_rad],
                        comp: [anti_star.x, anti_star.y, anti_star.z, tail_len],
                        thermal_spin: [vel_dir.x, vel_dir.y, vel_dir.z, b.temperature_k as f32],
                        props: [12.0, b.seed, b.xuv_tail_strength, 0.0],
                    },
                ));
                tail_slots_used += 1;
            }
        }

        // Impact plumes (kind 10) travel with the remnant.
        for ev in &sim.impact_events {
            let (pos, host) = impact_origin(sim, ev);
            let surface = host.map_or(0., |body| {
                let rings = body.rings(sim.gas_fraction, sim.age_myr, host_mass);
                camera.body_radius(
                    body,
                    star_vis_rad_f64,
                    rings.strength.abs() > 0.05,
                    free_zoom_scale,
                    visual.scale_mode,
                    blend_focus_id == Some(body.id),
                ) as f32
            });
            let offset = ev.impact_axis.as_vec3() * surface;
            let contact = pos + offset;
            let vel_dir = ev.rel_vel_dir.as_vec3();
            let regime_seed = (ev.regime as u32 as f32) + ev.seed.clamp(0.0, 0.98) * 0.5;
            let plume_rad = impact_display_radius(
                ev.radius_au,
                ev.intensity,
                pos.length(),
                (pos - eye).dot(forward),
                free_zoom_scale as f32,
                visual.scale_mode,
            );
            let plume_dist = (pos - eye).length();
            let plume_sort_key = (plume_dist - plume_rad * 0.45).max(0.0).powi(2);
            self.planet_scratch.push((
                plume_sort_key,
                GpuPlanet {
                    appearance: Appearance {
                        // Preserve the host offset and radius for ray occlusion.
                        rings: offset.extend(surface).to_array(),
                        medium: ev.plane_normal.as_vec3().extend(ev.peak_temp_k).to_array(),
                        ..Default::default()
                    },
                    pos_rad: contact.extend(plume_rad).to_array(),
                    comp: [
                        ev.impact_axis.x as f32,
                        ev.impact_axis.y as f32,
                        ev.impact_axis.z as f32,
                        ev.impact_param_b,
                    ],
                    thermal_spin: [vel_dir.x, vel_dir.y, vel_dir.z, ev.ice_fraction],
                    props: [10.0, ev.age_t.clamp(0.0, 1.0), ev.intensity, regime_seed],
                },
            ));
        }

        self.planet_scratch.sort_by(|a, b| b.0.total_cmp(&a.0));
        // If the buffer fills, keep the nearest entries.
        let skip = self.planet_scratch.len().saturating_sub(MAX_PLANET_SLOTS);
        for (_, gp) in self.planet_scratch.iter().skip(skip) {
            self.planet_upload.push(*gp);
        }
        queue.write_buffer(
            &self.planet_buf,
            0,
            bytemuck::cast_slice(&self.planet_upload),
        );

        self.build_overlays(sim, camera, visual, moon_vis);
        let overlay_count = self.overlay_segments.len().min(MAX_OVERLAY_SEGMENTS);
        if overlay_count > 0 {
            queue.write_buffer(
                &self.overlay_buf,
                0,
                bytemuck::cast_slice(&self.overlay_segments[..overlay_count]),
            );
        }

        // Half-resolution nebula
        let render_nebula =
            !sim.preview && (visual.flow || visual.show_nebula) && sim.gas_fraction > 0.004;
        if render_nebula {
            let mut npass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("Half-Res Volumetric Nebula Pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: self.post.nebula_half_view(),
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
            npass.set_pipeline(&self.nebula_pipeline);
            npass.set_bind_group(0, &self.nebula_bg, &[]);
            npass.draw(0..3, 0..1);
        }

        // (3) Main Full-Res HDR Scene Render Pass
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

            // (a) Obsidian starfield backdrop
            rpass.set_pipeline(&self.backdrop_pipeline);
            rpass.set_bind_group(0, &self.backdrop_bg, &[]);
            rpass.draw(0..3, 0..1);

            // Premultiplied dust obscures the stars behind it.
            if render_nebula {
                self.post.composite_nebula(&mut rpass);
            }

            // (c) Additive Galacto diamond-core 3-vertex triangle particle swarm
            if !sim.preview {
                rpass.set_pipeline(&self.particle_pipeline);
                rpass.set_bind_group(0, &self.particle_bg, &[]);
                rpass.draw(0..3, 0..self.particle_count);
            }

            // (d) Optional 3D scientific overlays (tapered orbital wakes, Snow Line, HZ, reticle)
            if overlay_count > 0 {
                rpass.set_pipeline(&self.overlay_pipeline);
                rpass.set_bind_group(0, &self.overlay_bg, &[]);
                rpass.set_vertex_buffer(0, self.overlay_buf.slice(..));
                rpass.draw(0..4, 0..overlay_count as u32);
            }

            // (e) Premultiplied raycast protostar, planets, embryo glints, PDS 70c sub-disks & impact flashes
            if !self.planet_upload.is_empty() {
                rpass.set_pipeline(&self.planet_pipeline);
                rpass.set_bind_group(0, &self.planet_bg, &[]);
                rpass.set_bind_group(1, self.post.nebula_group(), &[]);
                rpass.draw(0..6, 0..self.planet_upload.len() as u32);
            }
        }

        // (4) 3-Level Karis Progressive Bloom + AgX Filmic Tonemap -> Swapchain
        self.post
            .execute(queue, &mut encoder, swapchain_view, visual.bloom_strength);

        queue.submit(Some(encoder.finish()));
    }

    fn build_overlays(
        &mut self,
        sim: &Simulation,
        camera: &Camera,
        visual: &VisualSettings,
        moon_vis: f32,
    ) {
        self.overlay_segments.clear();

        let push_seg = |segments: &mut Vec<OverlaySegment>, a: Vec3, b: Vec3, col: Vec4| {
            if segments.len() < MAX_OVERLAY_SEGMENTS && col.w > 0.0 {
                segments.push(OverlaySegment {
                    start: a.to_array(),
                    end: b.to_array(),
                    color: col.to_array(),
                });
            }
        };

        // 0. Optional right-handed astronomical X, Y, Z axes (thin crimson).
        // Internal frame is right-handed Y-up (XZ = initial disk plane, +X -> -Z prograde, +Y = polar).
        // Map right-handedly to astronomical Z-up: X_astro = +X_int, Y_astro = -Z_int, Z_astro = +Y_int.
        if visual.show_axes {
            let span = visual
                .orbit_id
                .and_then(|id| sim.body_by_id(id))
                .filter(|b| b.resolved_orbit && !b.is_rogue)
                .map(|b| (b.semi_major_axis_au * (1.0 + b.eccentricity)) as f32 * 1.32)
                .unwrap_or_else(|| camera.distance * 0.42)
                .clamp(0.45, 45.0);
            let z_span = span * 0.65;
            let pos_xy = Vec4::new(0.96, 0.24, 0.26, 0.58);
            let neg_xy = Vec4::new(0.96, 0.24, 0.26, 0.20);
            let pos_z = Vec4::new(1.0, 0.34, 0.34, 0.70);
            let neg_z = Vec4::new(0.96, 0.24, 0.26, 0.22);
            let tick_col = Vec4::new(0.96, 0.26, 0.28, 0.42);
            let label_col = Vec4::new(1.0, 0.38, 0.38, 0.85);

            // X_astro (+X_int) and Y_astro (-Z_int) in the original disk plane; Z_astro (+Y_int) polar.
            let x_dir = Vec3::X;
            let y_dir = -Vec3::Z;
            let z_dir = Vec3::Y;

            push_seg(&mut self.overlay_segments, Vec3::ZERO, x_dir * span, pos_xy);
            push_seg(
                &mut self.overlay_segments,
                Vec3::ZERO,
                -x_dir * span,
                neg_xy,
            );
            push_seg(&mut self.overlay_segments, Vec3::ZERO, y_dir * span, pos_xy);
            push_seg(
                &mut self.overlay_segments,
                Vec3::ZERO,
                -y_dir * span,
                neg_xy,
            );
            push_seg(
                &mut self.overlay_segments,
                Vec3::ZERO,
                z_dir * z_span,
                pos_z,
            );
            push_seg(
                &mut self.overlay_segments,
                Vec3::ZERO,
                -z_dir * z_span,
                neg_z,
            );

            // Subtle AU reference ticks along +X and +Y in the disk plane
            let tick_h = span * 0.016;
            for &r in &[0.2_f32, 0.5, 1.0, 2.0, 5.0, 10.0, 20.0, 40.0] {
                if r > span * 0.06 && r < span * 0.94 {
                    push_seg(
                        &mut self.overlay_segments,
                        x_dir * r - y_dir * tick_h,
                        x_dir * r + y_dir * tick_h,
                        tick_col,
                    );
                    push_seg(
                        &mut self.overlay_segments,
                        y_dir * r - x_dir * tick_h,
                        y_dir * r + x_dir * tick_h,
                        tick_col,
                    );
                }
            }

            // Crisp camera-aligned vector-stroke X, Y, Z labels just past the positive tips
            let (cam_right, cam_up, _) = camera.basis_vectors();
            let eye = camera.eye_position();
            let draw_glyph = |segments: &mut Vec<OverlaySegment>,
                              center: Vec3,
                              strokes: &[([f32; 2], [f32; 2])]| {
                let s = ((center - eye).length() * 0.014).clamp(0.012, span * 0.08);
                for &(p0, p1) in strokes {
                    let a = center + cam_right * (p0[0] * s) + cam_up * (p0[1] * s);
                    let b = center + cam_right * (p1[0] * s) + cam_up * (p1[1] * s);
                    push_seg(segments, a, b, label_col);
                }
            };
            let tip_pad = (span * 0.055).max(0.04);
            draw_glyph(
                &mut self.overlay_segments,
                x_dir * (span + tip_pad),
                &[([-0.6, -0.8], [0.6, 0.8]), ([-0.6, 0.8], [0.6, -0.8])],
            );
            draw_glyph(
                &mut self.overlay_segments,
                y_dir * (span + tip_pad),
                &[
                    ([-0.6, 0.8], [0.0, 0.0]),
                    ([0.6, 0.8], [0.0, 0.0]),
                    ([0.0, 0.0], [0.0, -0.8]),
                ],
            );
            draw_glyph(
                &mut self.overlay_segments,
                z_dir * (z_span + tip_pad),
                &[
                    ([-0.6, 0.8], [0.6, 0.8]),
                    ([0.6, 0.8], [-0.6, -0.8]),
                    ([-0.6, -0.8], [0.6, -0.8]),
                ],
            );
        }

        // 1. Water Snow Line dashed circle (170 K frost condensation boundary)
        if visual.show_snow_line {
            let r = sim.snow_line as f32;
            let segs = 128;
            let col = Vec4::new(0.42, 0.84, 1.25, 0.50);
            for i in 0..segs {
                if i % 2 == 1 {
                    continue;
                }
                let a0 = (i as f32 / segs as f32) * TAU;
                let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                push_seg(
                    &mut self.overlay_segments,
                    Vec3::new(r * a0.cos(), 0.0, r * a0.sin()),
                    Vec3::new(r * a1.cos(), 0.0, r * a1.sin()),
                    col,
                );
            }
        }

        // 2. Kopparapu Habitable Zone inner & outer emerald-teal rings
        if visual.show_habitable_zone {
            let rings = [
                (sim.hz_inner as f32, 0.42_f32),
                (sim.hz_outer as f32, 0.32_f32),
            ];
            let segs = 256;
            for (r, alpha) in rings {
                let col = Vec4::new(0.24, 0.90, 0.60, alpha);
                for i in 0..segs {
                    let a0 = (i as f32 / segs as f32) * TAU;
                    let a1 = ((i + 1) as f32 / segs as f32) * TAU;
                    push_seg(
                        &mut self.overlay_segments,
                        Vec3::new(r * a0.cos(), 0.0, r * a0.sin()),
                        Vec3::new(r * a1.cos(), 0.0, r * a1.sin()),
                        col,
                    );
                }
            }
        }

        // Taper the trailing arc to show the direction of motion.
        if visual.show_orbits || sim.preview {
            if sim.stars.len() > 1 {
                let s_segs = 256;
                for st in &sim.stars {
                    let a_s = st.semi_major_axis_au as f32;
                    if a_s <= 0.01 {
                        continue;
                    }
                    let e_s = (st.eccentricity as f32).clamp(0.0, 0.85);
                    let p_s = a_s * (1.0 - e_s * e_s);
                    let s_pos = st.display_position(sim.display_dt()).as_vec3();
                    let s_vel = Vec3::new(st.vel.x as f32, st.vel.y as f32, st.vel.z as f32);
                    let h = s_pos.cross(s_vel);
                    let plane_n = h.normalize_or_zero();
                    if plane_n.length_squared() < 0.5 {
                        continue;
                    }
                    let mu_ref = match st.role {
                        StarRole::OuterCompanion => sim.total_bound_star_mass(),
                        _ => sim.host_mass_solar(),
                    };
                    // Compute exact periapsis direction u_proj from eccentricity vector for outer star,
                    // or use live radial/tangential basis for inner binary pair around COM
                    let u_proj = if st.role == StarRole::OuterCompanion {
                        let e_vec = st.vel.cross(st.pos.cross(st.vel)) / mu_ref.max(0.1)
                            - st.pos.normalize_or_zero();
                        let ef = Vec3::new(e_vec.x as f32, e_vec.y as f32, e_vec.z as f32);
                        if ef.length_squared() > 1e-6 {
                            ef.normalize()
                        } else {
                            s_pos.normalize_or_zero()
                        }
                    } else {
                        let s0 = sim.stars[0];
                        let s1 = sim.stars[1];
                        let r_rel = s1.pos - s0.pos;
                        let v_rel = s1.vel - s0.vel;
                        let e_vec = v_rel.cross(r_rel.cross(v_rel)) / mu_ref.max(0.1)
                            - r_rel.normalize_or_zero();
                        let sign = if st.id == 0 { -1.0_f32 } else { 1.0_f32 };
                        let ef = Vec3::new(e_vec.x as f32, e_vec.y as f32, e_vec.z as f32) * sign;
                        if ef.length_squared() > 1e-6 {
                            ef.normalize()
                        } else {
                            s_pos.normalize_or_zero()
                        }
                    };
                    let v_proj = plane_n.cross(u_proj).normalize_or_zero();
                    let col = if st.role == StarRole::OuterCompanion {
                        Vec4::new(1.05, 0.80, 0.46, 0.34)
                    } else {
                        Vec4::new(1.15, 0.88, 0.52, 0.42)
                    };
                    let mut prev_pt = u_proj * (p_s / (1.0 + e_s).max(0.05));
                    for i in 1..=s_segs {
                        let nu = (i as f32 / s_segs as f32) * TAU;
                        let r = p_s / (1.0 + e_s * nu.cos()).max(0.05);
                        let pt = (u_proj * nu.cos() + v_proj * nu.sin()) * r;
                        push_seg(&mut self.overlay_segments, prev_pt, pt, col);
                        prev_pt = pt;
                    }
                }
            }

            self.orbit_indices_scratch.clear();
            for (i, b) in sim.bodies.iter().enumerate() {
                if b.alive && (b.total_mass_me() >= 0.20 || sim.selected_body_id == Some(b.id)) {
                    self.orbit_indices_scratch.push(i);
                }
            }
            self.orbit_indices_scratch.sort_by(|&a, &b| {
                sim.bodies[b]
                    .total_mass_me()
                    .total_cmp(&sim.bodies[a].total_mass_me())
            });
            self.orbit_indices_scratch.truncate(14);
            if let Some(sel_id) = sim.selected_body_id.or(visual.orbit_id)
                && let Some(sel_idx) = sim.bodies.iter().position(|b| b.alive && b.id == sel_id)
                && !self.orbit_indices_scratch.contains(&sel_idx)
            {
                self.orbit_indices_scratch.push(sel_idx);
            }

            let arc_span = 225.0_f32.to_radians();
            for &idx in &self.orbit_indices_scratch {
                let b = &sim.bodies[idx];
                let is_sel = sim.selected_body_id.or(visual.orbit_id) == Some(b.id);
                let kind = b.classify();
                let base_col = match kind {
                    BodyKind::GasGiant => Vec3::new(1.05, 0.78, 0.44),
                    BodyKind::IceGiant => Vec3::new(0.38, 0.80, 1.05),
                    BodyKind::SubNeptune => Vec3::new(0.50, 0.72, 1.05),
                    BodyKind::OceanWorld => Vec3::new(0.28, 0.88, 0.78),
                    BodyKind::MagmaWorld => Vec3::new(1.25, 0.46, 0.22),
                    _ => Vec3::new(0.75, 0.80, 0.90),
                };
                let peak_alpha = if is_sel {
                    0.65 - 0.57 * camera.scale_blend
                } else {
                    0.34 * (1.0 - camera.scale_blend).powi(2)
                };
                if peak_alpha < 0.005 {
                    continue;
                }

                // The cached elements only change on disk ticks. Evaluate the
                // trail at the same fractional step as the planet.
                let dt = sim.display_dt();
                let Some(orbit) = OrbitArc::new(sim.orbit_guide(b, dt)) else {
                    continue;
                };

                // Fine angular spacing keeps zoomed-in arcs round as their heads advance.
                let segs = if is_sel { 384 } else { 192 };
                let mut prev = sim.display_position(b).as_vec3();
                for i in 1..=segs {
                    let frac = i as f32 / segs as f32;
                    let full = sim.preview && is_sel;
                    let pt = orbit.trailing_point(
                        frac * if full {
                            std::f32::consts::TAU
                        } else {
                            arc_span
                        },
                    );
                    let alpha = peak_alpha * (1.0 - frac + 0.5 / segs as f32).powf(1.65);
                    let col = if full {
                        Vec4::new(0.30, 0.88, 1.35, alpha + 0.28)
                    } else {
                        Vec4::new(base_col.x, base_col.y, base_col.z, alpha)
                    };
                    push_seg(&mut self.overlay_segments, prev, pt, col);
                    prev = pt;
                }
            }
        }

        // 4. Delicate ring-aware 4-arc observatory target bracket + moon orbital hairlines around selected planet
        if let Some(sel_id) = sim.selected_body_id.or(visual.orbit_id)
            && let Some(b) = sim.body_by_id(sel_id)
        {
            let (right, up, _) = camera.basis_vectors();
            let center = sim.display_position(b).as_vec3();
            let eye_dist = camera.eye_position().length() as f64;
            let free_zoom_scale = adaptive_zoom_scale(eye_dist);
            let star_vis_rad_f64 = sim.star_visual_radius_for_mode(eye_dist, visual.scale_mode);
            let has_r = b.has_visible_rings(sim);
            let disp_rad = camera.body_radius(
                b,
                star_vis_rad_f64,
                has_r,
                free_zoom_scale,
                visual.scale_mode,
                true,
            ) as f32;
            let ring_mult = if has_r { 3.15 } else { 2.15 };
            let r_ret = if sim.preview {
                (disp_rad * ring_mult).max(camera.distance * 0.014)
            } else {
                (disp_rad * ring_mult).max(0.025)
            };
            // Retire the locator when the body itself fills the view.
            let half_view = camera.distance * (camera.fov_y * 0.5).tan() * camera.aspect.min(1.);
            let locator = ((half_view / r_ret - 1.65) / 2.).clamp(0., 1.);
            let col = Vec4::new(0.48, 0.88, 1.18, 0.82 * locator);
            let arc_half = if sim.preview { 0.48 } else { 0.25_f32 }; // Leave space for rings.
            let arc_segs = 16;
            for q in 0..4 {
                let mid = (q as f32 + 0.5) * std::f32::consts::FRAC_PI_2;
                for s in 0..arc_segs {
                    let t0 = s as f32 / arc_segs as f32;
                    let t1 = (s + 1) as f32 / arc_segs as f32;
                    let a0 = mid - arc_half + 2.0 * arc_half * t0;
                    let a1 = mid - arc_half + 2.0 * arc_half * t1;
                    let p0 = center + (right * a0.cos() + up * a0.sin()) * r_ret;
                    let p1 = center + (right * a1.cos() + up * a1.sin()) * r_ret;
                    push_seg(&mut self.overlay_segments, p0, p1, col);
                }
            }
            for k in 0..4 {
                let a = (k as f32) * std::f32::consts::FRAC_PI_2;
                let dir = right * a.cos() + up * a.sin();
                push_seg(
                    &mut self.overlay_segments,
                    center + dir * (r_ret * 1.04),
                    center + dir * (r_ret * 1.28),
                    col,
                );
            }

            // Show moon orbits only for the selected host.
            if !sim.preview && visual.show_orbits && moon_vis > 0.01 && !b.moons.is_empty() {
                let r_orb_body = center.length().max(0.05);
                let rh = hill_radius_au(
                    r_orb_body as f64,
                    b.total_mass_me().max(1e-9),
                    sim.host_mass_solar(),
                ) as f32;
                let max_moon_r = ((r_orb_body - star_vis_rad_f64 as f32) * 0.45)
                    .min((rh * 0.62).max(disp_rad * 5.6));
                let tilt_plane = b.axial_tilt;
                let u_eq = Vec3::X;
                let v_eq = Vec3::new(0.0, -tilt_plane.sin(), tilt_plane.cos());
                let axis = (camera.eye_position() - center).normalize_or_zero();
                let m_segs = 192;
                for (_, m_orb_r) in moon_radii(&b.moons, disp_rad, max_moon_r, has_r) {
                    for s in 0..m_segs {
                        let a0 = (s as f32 / m_segs as f32) * TAU;
                        let a1 = ((s + 1) as f32 / m_segs as f32) * TAU;
                        let p0 = center + (u_eq * a0.cos() - v_eq * a0.sin()) * m_orb_r;
                        let p1 = center + (u_eq * a1.cos() - v_eq * a1.sin()) * m_orb_r;
                        // Feather projected guides near the disk, including
                        // the front arc. Keep the moon itself fully visible.
                        let rel = 0.5 * (p0 + p1) - center;
                        let sep = rel.cross(axis).length() / disp_rad.max(1e-6);
                        let fade = ((sep - 1.0) / 0.65).clamp(0., 1.);
                        let depth = 0.86 + 0.14 * rel.normalize_or_zero().dot(axis);
                        let alpha = 0.078 * moon_vis * depth * fade * fade * (3. - 2. * fade);
                        push_seg(
                            &mut self.overlay_segments,
                            p0,
                            p1,
                            Vec4::new(0.49, 0.68, 0.94, alpha),
                        );
                    }
                }
            }
        }
    }
}

/// Instantaneous Kepler ellipse in a body-centred radial/tangential basis.
/// The vector form stays continuous through circular orbits and angle wraps.
struct OrbitArc {
    focus: Vec3,
    radial: Vec3,
    tangent: Vec3,
    eccentricity: Vec3,
    semi_latus_rectum: f32,
}

impl OrbitArc {
    fn new(guide: OrbitGuide) -> Option<Self> {
        let OrbitGuide {
            focus,
            relative_pos: pos,
            relative_vel: vel,
            mu,
        } = guide;
        let h = pos.cross(vel);
        let radial = pos.try_normalize()?;
        let eccentricity = vel.cross(h) / mu - radial;
        if eccentricity.length_squared() >= 0.92 * 0.92 {
            return None;
        }
        Some(Self {
            focus: focus.as_vec3(),
            radial: radial.as_vec3(),
            tangent: h.try_normalize()?.cross(radial).as_vec3(),
            eccentricity: eccentricity.as_vec3(),
            semi_latus_rectum: (h.length_squared() / mu) as f32,
        })
    }

    fn trailing_point(&self, angle: f32) -> Vec3 {
        let (sin, cos) = angle.sin_cos();
        let dir = self.radial * cos - self.tangent * sin;
        self.focus + dir * (self.semi_latus_rectum / (1.0 + self.eccentricity.dot(dir)))
    }
}

/// Mesh centres and orbit overlays share a logarithmic display scale.
fn moon_radii(
    moons: &[Moon],
    radius: f32,
    limit: f32,
    rings: bool,
) -> impl Iterator<Item = (&Moon, f32)> {
    let n = moons.len().min(4);
    let inner = (radius * if rings { 3.25 } else { 2.05 })
        .min(limit * 0.72)
        .max(radius * 1.6);
    let span = radius * (0.78 * n.saturating_sub(1) as f32 + 0.22);
    let outer = (inner + span).min(limit).max(inner);
    let first = moons.first().map_or(1., |m| m.orbit_rp);
    let last = moons.get(n.saturating_sub(1)).map_or(first, |m| m.orbit_rp);
    let log_span = (last / first).ln().max(1e-6);
    moons.iter().take(n).map(move |moon| {
        let frac = ((moon.orbit_rp / first).ln() / log_span) as f32;
        (moon, inner + (outer - inner) * frac)
    })
}

fn make_compute_bg(
    device: &wgpu::Device,
    layout: &wgpu::BindGroupLayout,
    uniform_buf: &wgpu::Buffer,
    grav_body_buf: &wgpu::Buffer,
    disk_bins_buf: &wgpu::Buffer,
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
                resource: disk_bins_buf.as_entire_binding(),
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

// Particle seeding, sublimation and shading use the same inner edge.
fn dust_inner_edge(sim: &Simulation, is_cb: bool) -> f32 {
    if is_cb && sim.disk.inner_cavity_au > 0.0 {
        (sim.disk.inner_cavity_au as f32 * 0.94).max(sim.disk.r_in as f32 * 1.15)
    } else {
        (sim.disk.r_silicate as f32 * 0.72).clamp(
            (sim.disk.r_in as f32) * 1.65,
            (sim.snow_line as f32 * 0.35)
                .max(0.045)
                .max(sim.disk.r_in as f32 * 1.65),
        )
    }
}

fn seed_disk_particles(sim: &Simulation, count: u32) -> Vec<GpuParticle> {
    let mut rng = StdRng::seed_from_u64(sim.config.seed ^ 0xA55E_7711_u64);
    let m_star = sim.host_mass_solar() as f32;
    let r_snow = sim.snow_line as f32;
    let l_star = sim.host_effective_luminosity() as f32;
    let mut out = Vec::with_capacity(count as usize);

    let is_cb = sim.config.star_architecture.is_circumbinary();
    let r_sub_vis = dust_inner_edge(sim, is_cb);
    let mut r_min = if is_cb && sim.disk.inner_cavity_au > 0.0 {
        (sim.disk.inner_cavity_au as f32 * 1.06).max(r_sub_vis)
    } else {
        r_sub_vis.max(sim.disk.r_in as f32 * 2.0)
    };
    let mut r_max = (sim.disk.r_out as f32 * 0.62).clamp(9.0, 28.5);
    if sim.disk.outer_trunc_au > 0.0 {
        r_max = r_max
            .min(sim.disk.outer_trunc_au as f32 * 1.06)
            .max(r_min * 2.4);
    }
    if r_min >= r_max * 0.9 {
        r_min = r_max * 0.35;
    }
    let ln_min = r_min.ln();
    let ln_max = r_max.ln();

    let num_wg = (count / WORKGROUP_SIZE).max(1);
    for i in 0..count {
        // Keep nearby radii in one workgroup. Golden-ratio spacing distributes
        // consecutive groups across the disk when an impact replaces their dust.
        let wg_idx = i / WORKGROUP_SIZE;
        let lane = i % WORKGROUP_SIZE;
        let u_wg = ((wg_idx as f32 + 0.5) * 0.618_034).fract();
        let lane_jit =
            (lane as f32 + rng.random::<f32>()) / (WORKGROUP_SIZE as f32 * num_wg as f32);
        let u = (u_wg + lane_jit).clamp(0.0, 0.999_999);
        let r_log = (ln_min + u * (ln_max - ln_min)).exp();
        let r_pow = r_min + (r_max - r_min) * u.powf(1.38);
        let r = 0.5 * r_log + 0.5 * r_pow;
        let angle = rng.random::<f32>() * TAU;

        // Stokes number seeded from live DiskGrid Birnstiel fragmentation/drift law with scatter
        let base_st = sim.disk.sample_stokes(r as f64) as f32;
        let stokes = (base_st * (0.45 + 1.15 * rng.random::<f32>())).clamp(0.015, 0.25);

        // Equilibrium dust scale height H_p = H * sqrt(alpha / (alpha + St))
        let h_gas = 0.048 * r.powf(1.20);
        let h_dust = h_gas * (2.0e-3 / (2.0e-3 + stokes)).sqrt();
        let gauss = (rng.random::<f32>() + rng.random::<f32>() + rng.random::<f32>() - 1.5) * 0.85;
        let y = gauss * h_dust;

        let v_k = (m_star / r).sqrt();
        let ecc_jit = (rng.random::<f32>() - 0.5) * 0.03;
        let pos = [r * angle.cos(), y, r * angle.sin()];
        // Prograde about +Y.
        let vel = [
            v_k * angle.sin() * (1.0 + ecc_jit),
            (rng.random::<f32>() - 0.5) * v_k * 0.012,
            -v_k * angle.cos() * (1.0 + ecc_jit),
        ];

        let comp = if r > r_snow { 1.0_f32 } else { 0.0_f32 };
        let t_scale = l_star.powf(0.25) / r.max(0.08).sqrt();
        let heat = (t_scale * 0.62).powf(1.6).clamp(0.0, 1.15);
        let size = 0.014 + 0.022 * rng.random::<f32>().powf(1.8);
        let bright = 0.42 + 0.68 * rng.random::<f32>();
        let seed = rng.random::<f32>();

        out.push(GpuParticle {
            pos_temp: [pos[0], pos[1], pos[2], heat],
            vel_size: [vel[0], vel[1], vel[2], size],
            props: [comp, stokes, bright, seed],
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::scenarios::{ScenarioId, SimConfig};
    use glam::DVec3;

    #[test]
    fn impact_glow_resolves_in_a_wide_view_and_stays_local_up_close() {
        let adaptive = |power, orbit, depth| {
            impact_display_radius(0.06, power, orbit, depth, 1., PlanetScaleMode::Adaptive)
        };
        let depth = 30.;
        let small = adaptive(0.5, 3., depth);
        let giant = adaptive(2.5, 3., depth);
        let px = 540. / (2. * depth * (21_f32.to_radians()).tan());
        assert!(small * px > 8. && giant * px < 28.);
        assert!(small < giant);
        assert!(adaptive(2.5, 0.1, depth) < small);
        assert!(adaptive(2.5, 3., 0.025) <= 0.105 * 0.025);
        let exact = |power, distance| {
            impact_display_radius(0.06, power, 3., distance, 1., PlanetScaleMode::TrueScale)
        };
        assert_eq!(exact(0.5, depth), exact(2.5, 1.));
        assert_eq!(exact(0.5, depth), 0.06 * 0.12);
    }

    #[test]
    fn stellar_eclipses_use_physical_radii_and_front_to_back_order() {
        assert_eq!(visible_disk(1., 2., 0.5), 0.);
        assert_eq!(visible_disk(1., 0.5, 0.), 0.75);
        assert_eq!(visible_disk(1., 1., 2.), 1.);
        assert!((visible_disk(1., 1., 1.) - 0.609).abs() < 0.001);
        let lights = [[2., 0., 0., 10.], [1., 0., 0., 5.], [0.; 4]];
        let result = light_visibility(Vec3::ZERO, &lights, &[0.01, 0.01, 0.]);
        assert_eq!(result[..2], [0., 1.]);
    }

    #[test]
    fn trail_stays_on_the_same_ellipse_as_its_head_advances() {
        // Inclined orbit with p = 1, e = 0.6 and mu = 1.
        let x = DVec3::X;
        let y = DVec3::new(0.0, 0.6, -0.8);
        let arc_for = |pos, vel| {
            OrbitArc::new(OrbitGuide {
                focus: DVec3::ZERO,
                relative_pos: pos,
                relative_vel: vel,
                mu: 1.,
            })
        };
        for angle in [-0.01_f64, 0.0, 0.74, 3.26, 5.4] {
            let (sin, cos) = angle.sin_cos();
            let pos = (x * cos + y * sin) / (1.0 + 0.6 * cos);
            let vel = -x * sin + y * (0.6 + cos);
            let arc = arc_for(pos, vel).unwrap();
            assert!(arc.trailing_point(0.0).distance(pos.as_vec3()) < 1e-6);
            assert!(arc.trailing_point(angle as f32).distance(Vec3::X / 1.6) < 1e-6);
        }
        assert!(arc_for(x, y * 2.0).is_none());
        assert!(arc_for(x, x).is_none());
    }

    #[test]
    fn stellar_reflex_does_not_flex_outer_trails_or_shift_belt_edges() {
        // Hold a circular outer system fixed about the star–giant barycentre.
        // In host coordinates every distant body shares the same reflex motion.
        let mut sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        sim.bodies.truncate(8);
        sim.gas_fraction = 0.;
        let star = sim.host_mass_solar();
        sim.bodies[0].gas_me = 1200.;
        let giant = sim.bodies[0].total_mass_solar();
        let mass = star + giant;
        for phase in [0_f64, 1.6, 3.1, 4.7] {
            let (s, c) = phase.sin_cos();
            let p = DVec3::new(c, 0., -s) * 0.08;
            let v = DVec3::new(-s, 0., -c) * (mass / 0.08).sqrt();
            sim.bodies[0].pos = p;
            sim.bodies[0].vel = v;
            for (i, b) in sim.bodies.iter_mut().enumerate().skip(1) {
                let r = if i == 7 { 26. } else { 17. + i as f64 };
                b.iron_me = 0.;
                b.silicate_me = if i == 7 { 1. } else { 0.04 };
                b.water_me = 0.;
                b.gas_me = 0.;
                b.pos = DVec3::X * r + p * (giant / mass);
                b.vel = -DVec3::Z * ((mass + b.total_mass_solar()) / r).sqrt() + v * (giant / mass);
                let el = crate::units::compute_orbital_elements(
                    b.pos,
                    b.vel,
                    star,
                    b.total_mass_solar(),
                );
                b.semi_major_axis_au = el.semi_major_axis_au;
                b.resolved_orbit = el.resolved_axis();
            }
            let outer = &sim.bodies[7];
            let arc = OrbitArc::new(sim.orbit_guide(outer, 0.)).unwrap();
            assert!(arc.trailing_point(0.).distance(outer.pos.as_vec3()) < 1e-5);
            assert!(arc.eccentricity.length() < 1e-6);
            let snap = sim.snapshot();
            let plotted = snap.chart_bodies.iter().find(|b| b.id == outer.id).unwrap();
            assert_eq!(plotted.semi_major_axis_au, outer.semi_major_axis_au);
            assert!((plotted.guide_axis_au - 26.).abs() < 1e-8);
            assert_eq!(snap.belts.len(), 1);
            assert!((snap.belts[0].inner_au - 18.).abs() < 1e-8);
            assert!((snap.belts[0].outer_au - 23.).abs() < 1e-8);
        }
    }

    #[test]
    fn particle_count_is_workgroup_aligned_and_seeded_particles_are_finite() {
        assert_eq!(DEFAULT_PARTICLE_COUNT % WORKGROUP_SIZE, 0);
        for raw in [1000, 16_384, 50_000, 60_000, 99_999, 200_000] {
            let aligned = align_particle_count(raw);
            assert_eq!(aligned % WORKGROUP_SIZE, 0);
            assert!((MIN_PARTICLE_COUNT..=MAX_PARTICLE_COUNT).contains(&aligned));
        }
        let sim = Simulation::new(SimConfig::for_scenario(ScenarioId::SolarAnalog));
        let count = align_particle_count(20_000);
        let particles = seed_disk_particles(&sim, count);
        assert_eq!(particles.len(), count as usize);
        for p in &particles {
            assert!(p.pos_temp.iter().all(|v| v.is_finite()));
            assert!(p.vel_size.iter().all(|v| v.is_finite()));
            assert!(p.props.iter().all(|v| v.is_finite()));
        }
    }
}
