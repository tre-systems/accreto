//! WebGPU context initialization, canvas surface configuration, device-loss/error
//! reporting, and limit-clamped resize handling (wgpu 29).

use crate::console_log;
use crate::error::AppError;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

pub struct Graphics {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub size: (u32, u32),
    pub surface_is_srgb: bool,
    /// `Rg11b10ufloat` (32 bpp, half bandwidth) when adapter supports `RG11B10UFLOAT_RENDERABLE`,
    /// falling back transparently to `Rgba16Float` (64 bpp).
    pub hdr_scene_format: wgpu::TextureFormat,
    pub max_tex_dim: u32,
    pub device_lost: Arc<AtomicBool>,
}

impl Graphics {
    pub async fn new(canvas: web_sys::HtmlCanvasElement) -> Result<Self, AppError> {
        console_log!(
            "Accreto v{}: initializing WebGPU...",
            env!("CARGO_PKG_VERSION")
        );

        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends: wgpu::Backends::BROWSER_WEBGPU,
            flags: wgpu::InstanceFlags::default(),
            backend_options: wgpu::BackendOptions::default(),
            memory_budget_thresholds: wgpu::MemoryBudgetThresholds::default(),
            display: None,
        });

        let surface = create_canvas_surface(&instance, &canvas)?;

        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })
            .await
            .map_err(|e| AppError::Graphics(format!("No WebGPU adapter available: {e:?}")))?;

        let info = adapter.get_info();
        console_log!(
            "Accreto: WebGPU adapter {:?} ({:?})",
            info.name,
            info.device_type
        );

        let supports_rg11b10 = adapter
            .features()
            .contains(wgpu::Features::RG11B10UFLOAT_RENDERABLE);
        let required_features = if supports_rg11b10 {
            wgpu::Features::RG11B10UFLOAT_RENDERABLE
        } else {
            wgpu::Features::empty()
        };
        let hdr_scene_format = if supports_rg11b10 {
            wgpu::TextureFormat::Rg11b10Ufloat
        } else {
            wgpu::TextureFormat::Rgba16Float
        };

        let required_limits = wgpu::Limits::downlevel_defaults().using_resolution(adapter.limits());
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("Accreto WebGPU Device"),
                required_features,
                required_limits,
                ..Default::default()
            })
            .await
            .map_err(|e| AppError::Graphics(format!("Failed to create WebGPU device: {e:?}")))?;

        let device_lost = Arc::new(AtomicBool::new(false));
        install_error_handlers(&device, Arc::clone(&device_lost));

        let max_tex_dim = device.limits().max_texture_dimension_2d;
        let size = (
            canvas.width().clamp(1, max_tex_dim),
            canvas.height().clamp(1, max_tex_dim),
        );
        let surface_caps = surface.get_capabilities(&adapter);

        let surface_format = surface_caps
            .formats
            .iter()
            .find(|f| !f.is_srgb())
            .copied()
            .or_else(|| surface_caps.formats.first().copied())
            .ok_or_else(|| AppError::Graphics("WebGPU surface reported no formats".into()))?;
        let surface_is_srgb = surface_format.is_srgb();

        let present_mode = surface_caps
            .present_modes
            .iter()
            .copied()
            .find(|&m| m == wgpu::PresentMode::Fifo)
            .or_else(|| surface_caps.present_modes.first().copied())
            .unwrap_or(wgpu::PresentMode::Fifo);

        let alpha_mode = surface_caps
            .alpha_modes
            .iter()
            .copied()
            .find(|&m| m == wgpu::CompositeAlphaMode::Opaque)
            .or_else(|| surface_caps.alpha_modes.first().copied())
            .unwrap_or(wgpu::CompositeAlphaMode::Auto);

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.0,
            height: size.1,
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 2,
        };

        surface.configure(&device, &config);

        Ok(Self {
            surface,
            device,
            queue,
            config,
            size,
            surface_is_srgb,
            hdr_scene_format,
            max_tex_dim,
            device_lost,
        })
    }

    pub fn is_device_lost(&self) -> bool {
        self.device_lost.load(Ordering::Relaxed)
    }

    pub fn resize(&mut self, new_width: u32, new_height: u32) -> bool {
        if new_width == 0 || new_height == 0 || self.is_device_lost() {
            return false;
        }
        let w = new_width.clamp(1, self.max_tex_dim);
        let h = new_height.clamp(1, self.max_tex_dim);
        if self.size == (w, h) {
            return false;
        }
        self.size = (w, h);
        self.config.width = w;
        self.config.height = h;
        self.surface.configure(&self.device, &self.config);
        true
    }

    pub fn reconfigure(&self) {
        if !self.is_device_lost() {
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn max_texture_dim(&self) -> u32 {
        self.max_tex_dim
    }
}

fn install_error_handlers(device: &wgpu::Device, lost_flag: Arc<AtomicBool>) {
    device.on_uncaptured_error(Arc::new(|err| {
        let msg = format!("{err}");
        console_log!("Accreto WebGPU uncaptured error: {msg}");
        dispatch_window_event("accreto-gpu-error", &msg);
    }));

    device.set_device_lost_callback(move |reason, msg| {
        lost_flag.store(true, Ordering::Relaxed);
        let detail = format!("WebGPU device lost ({reason:?}): {msg}");
        console_log!("Accreto: {detail}");
        dispatch_window_event("accreto-device-lost", &detail);
    });
}

#[cfg(target_arch = "wasm32")]
fn dispatch_window_event(name: &str, detail: &str) {
    if let Some(window) = web_sys::window() {
        let init = web_sys::CustomEventInit::new();
        init.set_detail(&wasm_bindgen::JsValue::from_str(detail));
        if let Ok(ev) = web_sys::CustomEvent::new_with_event_init_dict(name, &init) {
            let _ = window.dispatch_event(&ev);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn dispatch_window_event(_name: &str, _detail: &str) {}

#[cfg(target_arch = "wasm32")]
fn create_canvas_surface(
    instance: &wgpu::Instance,
    canvas: &web_sys::HtmlCanvasElement,
) -> Result<wgpu::Surface<'static>, AppError> {
    instance
        .create_surface(wgpu::SurfaceTarget::Canvas(canvas.clone()))
        .map_err(|e| AppError::Graphics(format!("Failed to create canvas surface: {e:?}")))
}

#[cfg(not(target_arch = "wasm32"))]
fn create_canvas_surface(
    _instance: &wgpu::Instance,
    _canvas: &web_sys::HtmlCanvasElement,
) -> Result<wgpu::Surface<'static>, AppError> {
    Err(AppError::Graphics(
        "Canvas surface is only supported on wasm32".into(),
    ))
}
