//! WebGPU context initialization, canvas surface configuration, and resize handling (wgpu 29).

use crate::console_log;
use crate::error::AppError;

pub struct Graphics {
    pub surface: wgpu::Surface<'static>,
    pub device: wgpu::Device,
    pub queue: wgpu::Queue,
    pub config: wgpu::SurfaceConfiguration,
    pub size: (u32, u32),
    pub surface_is_srgb: bool,
}

impl Graphics {
    pub async fn new(canvas: web_sys::HtmlCanvasElement) -> Result<Self, AppError> {
        console_log!("Accreto: initializing WebGPU...");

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

        // Request only default limits & features so Accreto runs reliably across all WebGPU devices.
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|e| AppError::Graphics(format!("Failed to create WebGPU device: {e:?}")))?;

        let size = (canvas.width().max(1), canvas.height().max(1));
        let surface_caps = surface.get_capabilities(&adapter);

        // Prefer non-sRGB surface so post.wgsl handles explicit ACES + linear->sRGB gamma encoding.
        let surface_format = surface_caps
            .formats
            .iter()
            .find(|f| !f.is_srgb())
            .copied()
            .or_else(|| surface_caps.formats.first().copied())
            .ok_or_else(|| AppError::Graphics("WebGPU surface reported no formats".into()))?;
        let surface_is_srgb = surface_format.is_srgb();

        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format: surface_format,
            width: size.0,
            height: size.1,
            present_mode: surface_caps.present_modes[0],
            alpha_mode: surface_caps.alpha_modes[0],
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
        })
    }

    pub fn resize(&mut self, new_width: u32, new_height: u32) -> bool {
        if new_width == 0 || new_height == 0 {
            return false;
        }
        if self.size == (new_width, new_height) {
            return false;
        }
        self.size = (new_width, new_height);
        self.config.width = new_width;
        self.config.height = new_height;
        self.surface.configure(&self.device, &self.config);
        true
    }

    pub fn reconfigure(&self) {
        self.surface.configure(&self.device, &self.config);
    }
}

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
