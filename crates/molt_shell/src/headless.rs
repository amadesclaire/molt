//! Rendering an app without a window: offscreen to RGBA8 pixels.

use std::num::NonZeroUsize;
use std::sync::mpsc;

use molt_widgets::IntoWidget;
use vello::peniko;
use vello::wgpu;
use vello::{AaConfig, AaSupport, RenderParams, Renderer, RendererOptions, Scene};

use crate::{AppConfig, AppRunner, ShellError, ViewConfig};

/// Bytes per RGBA8 pixel.
const BYTES_PER_PIXEL: u32 = 4;

/// A wgpu device with a vello renderer that renders scenes into offscreen
/// textures and reads them back.
///
/// Creating one compiles vello's shaders, which takes a while on a
/// software adapter, so keep it around.
pub struct OffscreenRenderer {
    device: wgpu::Device,
    queue: wgpu::Queue,
    renderer: Renderer,
    adapter_info: wgpu::AdapterInfo,
}

impl std::fmt::Debug for OffscreenRenderer {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("OffscreenRenderer")
            .field("adapter_info", &self.adapter_info)
            .finish_non_exhaustive()
    }
}

impl OffscreenRenderer {
    /// Picks an adapter (the default one, else a software fallback such as
    /// lavapipe), creates a device and builds a vello renderer. wgpu's
    /// environment variables such as `WGPU_BACKEND` apply.
    ///
    /// # Errors
    ///
    /// [`ShellError::NoAdapter`] if no adapter is found, or an error if
    /// device or renderer creation fails.
    pub fn new() -> Result<Self, ShellError> {
        pollster::block_on(Self::new_async())
    }

    async fn new_async() -> Result<Self, ShellError> {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor::new_without_display_handle_from_env());
        let adapter = if let Ok(adapter) = instance
            .request_adapter(&wgpu::RequestAdapterOptions::default())
            .await
        {
            adapter
        } else {
            let fallback = wgpu::RequestAdapterOptions {
                force_fallback_adapter: true,
                ..wgpu::RequestAdapterOptions::default()
            };
            instance
                .request_adapter(&fallback)
                .await
                .map_err(|_| ShellError::NoAdapter)?
        };
        let adapter_info = adapter.get_info();

        // The same device request as `vello::util::RenderContext`.
        let maybe_features = wgpu::Features::CLEAR_TEXTURE | wgpu::Features::PIPELINE_CACHE;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor {
                label: Some("molt_shell offscreen"),
                required_features: adapter.features() & maybe_features,
                required_limits: wgpu::Limits::default(),
                ..Default::default()
            })
            .await
            .map_err(ShellError::RequestDevice)?;
        let renderer = new_renderer(&device)?;
        Ok(Self {
            device,
            queue,
            renderer,
            adapter_info,
        })
    }

    /// The selected adapter: name, backend, driver.
    pub fn adapter_info(&self) -> &wgpu::AdapterInfo {
        &self.adapter_info
    }

    /// Renders `scene` over `base_color` into a `width` x `height` texture
    /// and returns tightly packed RGBA8 pixels, rows top to bottom.
    ///
    /// # Errors
    ///
    /// [`ShellError::InvalidSize`] if a dimension is zero or larger than the
    /// device allows, or an error if rendering or readback fails.
    pub fn render(
        &mut self,
        scene: &Scene,
        width: u32,
        height: u32,
        base_color: peniko::Color,
    ) -> Result<Vec<u8>, ShellError> {
        let max = self.device.limits().max_texture_dimension_2d;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(ShellError::InvalidSize { width, height });
        }
        let size = wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        };
        let texture = self.device.create_texture(&wgpu::TextureDescriptor {
            label: Some("molt_shell offscreen target"),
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
            label: Some("molt_shell readback"),
            size: u64::from(padded_row) * u64::from(height),
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("molt_shell readback copy"),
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
            // The receiver lives until after the poll below. A failed send
            // means nobody is waiting any more.
            let _ = sender.send(result);
        });
        self.device
            .poll(wgpu::PollType::Wait {
                submission_index: Some(submission),
                timeout: None,
            })
            .map_err(ShellError::Poll)?;
        receiver
            .recv()
            .map_err(|e| ShellError::BufferMap(e.to_string()))?
            .map_err(|e| ShellError::BufferMap(e.to_string()))?;

        let mut pixels = Vec::with_capacity(unpadded_row as usize * height as usize);
        {
            let mapped = buffer
                .get_mapped_range(..)
                .map_err(|e| ShellError::BufferMap(e.to_string()))?;
            for row in mapped.chunks_exact(padded_row as usize) {
                pixels.extend_from_slice(&row[..unpadded_row as usize]);
            }
        }
        buffer.unmap();
        Ok(pixels)
    }
}

/// Builds a vello renderer with area antialiasing, the only mode molt uses.
pub(crate) fn new_renderer(device: &wgpu::Device) -> Result<Renderer, ShellError> {
    Ok(Renderer::new(
        device,
        RendererOptions {
            use_cpu: false,
            antialiasing_support: AaSupport::area_only(),
            num_init_threads: NonZeroUsize::new(init_threads()),
            pipeline_cache: None,
        },
    )?)
}

/// Threads for shader compilation: all but one core, between one and four.
fn init_threads() -> usize {
    std::thread::available_parallelism()
        .map_or(1, NonZeroUsize::get)
        .saturating_sub(1)
        .clamp(1, 4)
}

/// An [`AppRunner`] with an offscreen renderer: the target for screenshots
/// and visual tests.
///
/// The GPU renderer is created on the first
/// [`render_to_rgba`](Self::render_to_rgba), so a headless app that only
/// handles events and draws frames needs no GPU.
#[derive(Debug)]
pub struct HeadlessApp {
    runner: AppRunner,
    renderer: Option<OffscreenRenderer>,
}

impl HeadlessApp {
    /// Mounts `root` on a surface described by `config`.
    ///
    /// # Errors
    ///
    /// [`ShellError::Build`] if the first build reports an error.
    pub fn new<M>(root: impl IntoWidget<M>, config: AppConfig) -> Result<Self, ShellError> {
        Ok(Self::from_runner(AppRunner::new(root, config)?))
    }

    /// Mounts `root` inside a `MediaQuery` and `DefaultTargetPlatform`
    /// built from `config` and `view`, as the window does. See
    /// [`AppRunner::new_in_view`].
    ///
    /// # Errors
    ///
    /// [`ShellError::Build`] if the first build reports an error.
    pub fn new_in_view<M>(
        root: impl IntoWidget<M>,
        config: AppConfig,
        view: ViewConfig,
    ) -> Result<Self, ShellError> {
        Ok(Self::from_runner(AppRunner::new_in_view(root, config, view)?))
    }

    /// Wraps an existing runner.
    pub fn from_runner(runner: AppRunner) -> Self {
        Self {
            runner,
            renderer: None,
        }
    }

    /// The app core.
    pub fn runner(&self) -> &AppRunner {
        &self.runner
    }

    /// The app core, mutably, for sending events or swapping the root.
    pub fn runner_mut(&mut self) -> &mut AppRunner {
        &mut self.runner
    }

    /// Unwraps the runner.
    pub fn into_runner(self) -> AppRunner {
        self.runner
    }

    /// Draws the current frame (see [`AppRunner::draw_frame`]) and renders
    /// it to tightly packed RGBA8 pixels. Returns `(pixels, width, height)`
    /// in physical pixels. Renders even when the frame is unchanged.
    ///
    /// # Errors
    ///
    /// A frame error, [`ShellError::InvalidSize`] for an empty surface, or a
    /// GPU error.
    pub fn render_to_rgba(&mut self) -> Result<(Vec<u8>, u32, u32), ShellError> {
        let renderer = match &mut self.renderer {
            Some(renderer) => renderer,
            None => self.renderer.insert(OffscreenRenderer::new()?),
        };
        let frame = self.runner.draw_frame()?;
        let (width, height) = (frame.physical_width, frame.physical_height);
        let pixels = renderer.render(frame.scene, width, height, frame.base_color)?;
        Ok((pixels, width, height))
    }
}
