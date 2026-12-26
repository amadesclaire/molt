//! Headless GPU rendering of vello scenes into RGBA8 pixel buffers.

use std::num::NonZeroUsize;
use std::sync::{Mutex, OnceLock, mpsc};

use vello::peniko::Color;
use vello::wgpu;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

use crate::HarnessError;

/// Bytes per RGBA8 pixel.
const BYTES_PER_PIXEL: u32 = 4;

/// A wgpu device and queue with a vello renderer, for offscreen rendering.
///
/// Building one compiles vello's shaders, which takes a while on a software
/// adapter. Reuse a context across renders. The free function
/// [`render_scene_to_rgba`] shares one per process.
pub struct GpuContext {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    adapter_info: wgpu::AdapterInfo,
}

impl std::fmt::Debug for GpuContext {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("GpuContext")
            .field("adapter_info", &self.adapter_info)
            .finish_non_exhaustive()
    }
}

impl GpuContext {
    /// Picks an adapter, creates a device and builds a vello renderer.
    ///
    /// Tries the default adapter first, then a fallback (software) adapter
    /// such as lavapipe. Backends and instance flags can be overridden with
    /// wgpu's usual environment variables, for example `WGPU_BACKEND=vulkan`.
    ///
    /// # Errors
    ///
    /// [`HarnessError::NoAdapter`] if neither request finds an adapter, or an
    /// error if device or renderer creation fails.
    pub fn new() -> Result<Self, HarnessError> {
        pollster::block_on(Self::new_async())
    }

    async fn new_async() -> Result<Self, HarnessError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());

        let normal = wgpu::RequestAdapterOptions::default();
        let adapter = if let Ok(adapter) = instance.request_adapter(&normal).await {
            adapter
        } else {
            let fallback = wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..wgpu::RequestAdapterOptions::default()
            };
            instance
                .request_adapter(&fallback)
                .await
                .map_err(|_| HarnessError::NoAdapter)?
        };
        let adapter_info = adapter.get_info();

        // Same device request as `vello::util::RenderContext`: the optional
        // features vello can use if present, and default limits.
        let maybe_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("molt_harness"),
                required_features: adapter.features() & maybe_features,
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await
            .map_err(HarnessError::RequestDevice)?;

        let renderer = Renderer::new(
            &device,
            RendererOptions {
                use_cpu: false,
                antialiasing_support: AaSupport::area_only(),
                num_init_threads: NonZeroUsize::new(init_threads()),
                pipeline_cache: None,
            },
        )?;

        Ok(Self {
            device,
            queue,
            renderer,
            adapter_info,
        })
    }

    /// Information about the selected adapter: name, backend, driver.
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }

    /// Whether the adapter is a CPU (software) implementation such as lavapipe.
    pub fn is_software(&self) -> bool {
        self.adapter_info.device_type == wgpu::DeviceType::Cpu
    }

    /// Renders `scene` over `base_color` and returns tightly packed RGBA8
    /// pixels, `width * height * 4` bytes, rows top to bottom.
    ///
    /// # Errors
    ///
    /// [`HarnessError::InvalidSize`] if a dimension is zero or larger than the
    /// device allows, or an error if rendering or readback fails.
    pub fn render_scene_to_rgba(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        base_color: Color,
    ) -> Result<Vec<u8>, HarnessError> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(HarnessError::InvalidSize { width, height });
        }

        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("molt_harness target"),
            size,
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        self.renderer.render_to_texture(
            &self.device,
            &self.queue,
            scene,
            &view,
            &RenderParams {
                base_color,
                width,
                height,
                antialiasing_method: AaConfig::Area,
            },
        )?;

        let unpadded_row = width * BYTES_PER_PIXEL;
        let padded_row = unpadded_row.next_multiple_of(wgpu::COPY_BYTES_PER_ROW_ALIGNMENT);
        let buffer = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("molt_harness readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });

        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("molt_harness copy"),
            });
        encoder.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &buffer,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_row),
                    rows_per_image: None,
                },
            },
            size,
        );
        let submission = self.queue.submit([encoder.finish()]);

        let (sender, receiver) = mpsc::channel();
        buffer.map_async(wgpu::MapMode::Read, .., move |result| {
            // The receiver outlives the poll below, so a failed send only
            // means we already gave up, and there is nobody left to tell.
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .map_err(HarnessError::Poll)?;
        receiver
            .recv()
            .map_err(|e| HarnessError::BufferMap(e.to_string()))?
            .map_err(|e| HarnessError::BufferMap(e.to_string()))?;

        let mut pixels = Vec::with_capacity(unpadded_row as usize * height as usize);
        {
            let mapped = buffer
                .get_mapped_range(..)
                .map_err(|e| HarnessError::BufferMap(e.to_string()))?;
            for row in mapped.chunks_exact(padded_row as usize) {
                pixels.extend_from_slice(&row[..unpadded_row as usize]);
            }
        }
        buffer.unmap();
        Ok(pixels)
    }
}

/// Threads for shader compilation: all but one core, at least one, at most four.
fn init_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .saturating_sub(1)
        .clamp(1, 4)
}

/// The process-wide context used by [`render_scene_to_rgba`].
static SHARED: OnceLock<Result<Mutex<GpuContext>, String>> = OnceLock::new();

/// Renders `scene` over an opaque white background with a process-wide
/// shared [`GpuContext`] and returns tightly packed RGBA8 pixels.
///
/// The context is built on first use, so vello's shaders compile once per
/// test binary. Renders are serialized through a mutex.
///
/// # Panics
///
/// This is a test utility, so it panics instead of returning an error: if no
/// adapter is available, if the context cannot be built, if a dimension is
/// zero, or if rendering fails.
pub fn render_scene_to_rgba(scene: &Scene, width: u32, height: u32) -> Vec<u8> {
    let shared = SHARED.get_or_init(|| GpuContext::new().map(Mutex::new).map_err(|e| e.to_string()));
    let context = match shared {
        Ok(context) => context,
        Err(message) => panic!("molt_harness: could not create the GPU context: {message}"),
    };
    // A panic in another test while it held the lock does not corrupt the
    // context: every render builds its own texture and buffer.
    let mut context = context.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    match context.render_scene_to_rgba(scene, width, height, Color::WHITE) {
        Ok(pixels) => pixels,
        Err(e) => panic!("molt_harness: rendering a {width}x{height} scene failed: {e}"),
    }
}
