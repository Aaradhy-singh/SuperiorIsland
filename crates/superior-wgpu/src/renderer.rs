use crate::canvas::{SkiaCanvas, SkiaFontAtlas};
use bytemuck::{Pod, Zeroable};
use std::io::Write;
use std::path::Path;
use superior_core::controller::IslandController;
use superior_core::layout::{
    SHADOW_PAD, current_100ns_ticks, effective_dpi, effective_theme, scale_for_dpi,
};
use superior_core::painter::paint_layered;
use superior_core::theme::Theme;
use wgpu::CompositeAlphaMode;

const SHADER_WGSL: &str = include_str!("shader.wgsl");

#[repr(C)]
#[derive(Clone, Copy, Debug, Pod, Zeroable)]
pub struct ShaderFrameParams {
    pub canvas: [f32; 4],
    pub body: [f32; 4],
    pub scalars: [f32; 4],
    pub flags: [f32; 4],
    pub shadow: [f32; 4],
    pub top_color: [f32; 4],
    pub bottom_color: [f32; 4],
    pub accent_color: [f32; 4],
    pub secondary_color: [f32; 4],
    pub border_color: [f32; 4],
}

fn rgb_vec4(rgb: u32, a: f32) -> [f32; 4] {
    [
        ((rgb >> 16) & 0xFF) as f32 / 255.0,
        ((rgb >> 8) & 0xFF) as f32 / 255.0,
        (rgb & 0xFF) as f32 / 255.0,
        a,
    ]
}

impl ShaderFrameParams {
    #[allow(clippy::too_many_arguments)]
    pub fn build(
        canvas_w_px: u32,
        canvas_h_px: u32,
        win_w_px: i32,
        win_h_px: i32,
        body_x_px: f32,
        body_y_px: f32,
        body_w_px: f32,
        body_h_px: f32,
        radius_px: f32,
        time_sec: f32,
        expand_mix: f32,
        hover_glow: f32,
        audio_pulse: f32,
        clip_top_shadow: bool,
        theme: Theme,
        glass_alpha_override: Option<f32>,
    ) -> Self {
        Self {
            canvas: [
                canvas_w_px as f32,
                canvas_h_px as f32,
                win_w_px as f32,
                win_h_px as f32,
            ],
            body: [body_x_px, body_y_px, body_w_px, body_h_px],
            scalars: [radius_px, time_sec, expand_mix, hover_glow],
            flags: [
                audio_pulse,
                glass_alpha_override.unwrap_or_else(|| theme.glass_alpha()),
                theme.effect.shader_index(),
                if theme.is_light() { 1.0 } else { 0.0 },
            ],
            shadow: [if clip_top_shadow { 1.0 } else { 0.0 }, 1.0, 0.0, 0.0],
            top_color: rgb_vec4(theme.top_grad_rgb(), 1.0),
            bottom_color: rgb_vec4(theme.background, 1.0),
            accent_color: rgb_vec4(theme.accent, 1.0),
            secondary_color: rgb_vec4(theme.secondary, 1.0),
            border_color: rgb_vec4(theme.border_rgb(), 1.0),
        }
    }
}

pub struct WgpuCompositor {
    surface: wgpu::Surface<'static>,
    device: wgpu::Device,
    queue: wgpu::Queue,
    config: wgpu::SurfaceConfiguration,
    backdrop_pipeline: wgpu::RenderPipeline,
    ui_pipeline: wgpu::RenderPipeline,
    uniform_buffer: wgpu::Buffer,
    backdrop_bind_group: wgpu::BindGroup,
    ui_bind_group_layout: wgpu::BindGroupLayout,
    ui_sampler: wgpu::Sampler,
    ui_texture: wgpu::Texture,
    ui_bind_group: wgpu::BindGroup,
    ui_tex_size: (u32, u32),
}

impl WgpuCompositor {
    pub fn try_create<W>(window: W, width_px: u32, height_px: u32) -> Result<Self, String>
    where
        W: Into<wgpu::SurfaceTarget<'static>>,
    {
        let instance = wgpu::Instance::new(&wgpu::InstanceDescriptor::default());
        let surface = instance
            .create_surface(window.into())
            .map_err(|e| format!("create_surface failed: {e}"))?;
        let adapter =
            match pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::LowPower,
                compatible_surface: Some(&surface),
                force_fallback_adapter: false,
            })) {
                Ok(a) => a,
                Err(_) => {
                    pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
                        power_preference: wgpu::PowerPreference::LowPower,
                        compatible_surface: Some(&surface),
                        force_fallback_adapter: true,
                    }))
                    .map_err(|e| format!("request_adapter failed (hardware and fallback): {e}"))?
                }
            };

        let (device, queue) = pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor {
            label: Some("superior-wgpu-device"),
            required_features: wgpu::Features::empty(),
            required_limits:
                wgpu::Limits::downlevel_webgl2_defaults().using_resolution(adapter.limits()),
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            trace: wgpu::Trace::Off,
        }))
        .map_err(|e| format!("request_device failed: {e}"))?;

        let caps = surface.get_capabilities(&adapter);
        let format = caps
            .formats
            .iter()
            .copied()
            .find(|f| !f.is_srgb())
            .unwrap_or(caps.formats[0]);
        let alpha_mode = if caps
            .alpha_modes
            .contains(&CompositeAlphaMode::PreMultiplied)
        {
            CompositeAlphaMode::PreMultiplied
        } else if caps
            .alpha_modes
            .contains(&CompositeAlphaMode::PostMultiplied)
        {
            CompositeAlphaMode::PostMultiplied
        } else {
            caps.alpha_modes[0]
        };
        let present_mode = if caps.present_modes.contains(&wgpu::PresentMode::Fifo) {
            wgpu::PresentMode::Fifo
        } else {
            caps.present_modes[0]
        };
        let config = wgpu::SurfaceConfiguration {
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT,
            format,
            width: width_px.max(1),
            height: height_px.max(1),
            present_mode,
            alpha_mode,
            view_formats: vec![],
            desired_maximum_frame_latency: 1,
        };
        surface.configure(&device, &config);

        let shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("superior-shader-wgsl"),
            source: wgpu::ShaderSource::Wgsl(SHADER_WGSL.into()),
        });

        let uniform_buffer = device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("superior-frame-params"),
            size: std::mem::size_of::<ShaderFrameParams>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let backdrop_bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("backdrop-bgl"),
            entries: &[wgpu::BindGroupLayoutEntry {
                binding: 0,
                visibility: wgpu::ShaderStages::FRAGMENT,
                ty: wgpu::BindingType::Buffer {
                    ty: wgpu::BufferBindingType::Uniform,
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
                count: None,
            }],
        });
        let backdrop_bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("backdrop-bg"),
            layout: &backdrop_bgl,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: uniform_buffer.as_entire_binding(),
            }],
        });
        let backdrop_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("backdrop-layout"),
            bind_group_layouts: &[&backdrop_bgl],
            push_constant_ranges: &[],
        });
        let backdrop_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("backdrop-pipeline"),
            layout: Some(&backdrop_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("ps_main"),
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
            multiview: None,
            cache: None,
        });

        let ui_bind_group_layout =
            device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("ui-bgl"),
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
                ],
            });
        let ui_sampler = device.create_sampler(&wgpu::SamplerDescriptor {
            label: Some("ui-sampler"),
            mag_filter: wgpu::FilterMode::Linear,
            min_filter: wgpu::FilterMode::Linear,
            ..Default::default()
        });
        let (ui_texture, ui_bind_group) = Self::alloc_ui_texture(
            &device,
            &ui_bind_group_layout,
            &ui_sampler,
            config.width,
            config.height,
        );
        let ui_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("ui-layout"),
            bind_group_layouts: &[&ui_bind_group_layout],
            push_constant_ranges: &[],
        });
        let ui_pipeline = device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
            label: Some("ui-pipeline"),
            layout: Some(&ui_layout),
            vertex: wgpu::VertexState {
                module: &shader,
                entry_point: Some("vs_main"),
                buffers: &[],
                compilation_options: Default::default(),
            },
            fragment: Some(wgpu::FragmentState {
                module: &shader,
                entry_point: Some("ps_ui"),
                targets: &[Some(wgpu::ColorTargetState {
                    format,
                    blend: Some(wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING),
                    write_mask: wgpu::ColorWrites::ALL,
                })],
                compilation_options: Default::default(),
            }),
            primitive: wgpu::PrimitiveState::default(),
            depth_stencil: None,
            multisample: wgpu::MultisampleState::default(),
            multiview: None,
            cache: None,
        });

        Ok(Self {
            surface,
            device,
            queue,
            ui_tex_size: (config.width, config.height),
            config,
            backdrop_pipeline,
            ui_pipeline,
            uniform_buffer,
            backdrop_bind_group,
            ui_bind_group_layout,
            ui_sampler,
            ui_texture,
            ui_bind_group,
        })
    }

    fn alloc_ui_texture(
        device: &wgpu::Device,
        layout: &wgpu::BindGroupLayout,
        sampler: &wgpu::Sampler,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::BindGroup) {
        let texture = device.create_texture(&wgpu::TextureDescriptor {
            label: Some("superior-ui-tex"),
            size: wgpu::Extent3d {
                width: width.max(1),
                height: height.max(1),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
        let bind_group = device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("ui-bg"),
            layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(&view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::Sampler(sampler),
                },
            ],
        });
        (texture, bind_group)
    }

    pub fn surface_size(&self) -> (u32, u32) {
        (self.config.width, self.config.height)
    }

    pub fn resize(&mut self, width_px: u32, height_px: u32) {
        let w = width_px.max(1);
        let h = height_px.max(1);
        if self.config.width != w || self.config.height != h {
            self.config.width = w;
            self.config.height = h;
            self.surface.configure(&self.device, &self.config);
        }
    }

    pub fn render_frame(
        &mut self,
        params: ShaderFrameParams,
        ui_rgba: Option<(&[u8], u32, u32)>,
    ) -> Result<(), String> {
        if let Some((bytes, uw, uh)) = ui_rgba
            && uw > 0
            && uh > 0
            && bytes.len() >= (uw * uh * 4) as usize
        {
            if self.ui_tex_size != (uw, uh) {
                let (tex, bg) = Self::alloc_ui_texture(
                    &self.device,
                    &self.ui_bind_group_layout,
                    &self.ui_sampler,
                    uw,
                    uh,
                );
                self.ui_texture = tex;
                self.ui_bind_group = bg;
                self.ui_tex_size = (uw, uh);
            }
            self.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &self.ui_texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &bytes[..(uw * uh * 4) as usize],
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(uw * 4),
                    rows_per_image: Some(uh),
                },
                wgpu::Extent3d {
                    width: uw,
                    height: uh,
                    depth_or_array_layers: 1,
                },
            );
        }

        self.queue
            .write_buffer(&self.uniform_buffer, 0, bytemuck::bytes_of(&params));

        let frame = match self.surface.get_current_texture() {
            Ok(f) => f,
            Err(wgpu::SurfaceError::Lost | wgpu::SurfaceError::Outdated) => {
                self.surface.configure(&self.device, &self.config);
                match self.surface.get_current_texture() {
                    Ok(f) => f,
                    Err(_) => return Ok(()),
                }
            }
            Err(wgpu::SurfaceError::Timeout) => return Ok(()),
            Err(e) => return Err(format!("acquire frame failed: {e}")),
        };
        let view = frame
            .texture
            .create_view(&wgpu::TextureViewDescriptor::default());
        let mut encoder = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("superior-frame-enc"),
            });
        {
            let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                label: Some("superior-pass"),
                color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                    view: &view,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })],
                depth_stencil_attachment: None,
                occlusion_query_set: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.backdrop_pipeline);
            pass.set_bind_group(0, &self.backdrop_bind_group, &[]);
            pass.draw(0..3, 0..1);

            pass.set_pipeline(&self.ui_pipeline);
            pass.set_bind_group(0, &self.ui_bind_group, &[]);
            pass.draw(0..3, 0..1);
        }
        self.queue.submit(Some(encoder.finish()));
        frame.present();
        Ok(())
    }
}

/// Renders an offscreen RGBA8 image via `SkiaCanvas` + `paint_layered` (used cleanly for headless diagnostics & screenshots).
pub fn render_software_rgba(
    controller: &mut IslandController,
    atlas: &mut SkiaFontAtlas,
    dpi: u32,
) -> (u32, u32, Vec<u8>) {
    let eff_dpi = effective_dpi(dpi, controller.settings.scale_percent);
    let (body_w, body_h) = controller.current_dims();
    let total_w_dip = body_w + SHADOW_PAD * 2;
    let total_h_dip = body_h + SHADOW_PAD * 2;
    let px_w = scale_for_dpi(total_w_dip, eff_dpi).max(1) as u32;
    let px_h = scale_for_dpi(total_h_dip, eff_dpi).max(1) as u32;
    let dpi_scale = eff_dpi.max(72) as f32 / 96.0;
    let mut canvas = SkiaCanvas::new(px_w, px_h, dpi_scale, atlas);
    controller.paint(&mut canvas, current_100ns_ticks());
    (px_w, px_h, canvas.into_rgba())
}

/// Renders only the foreground content onto a transparent premultiplied RGBA buffer for `WgpuCompositor`.
pub fn render_ui_foreground_rgba(
    controller: &mut IslandController,
    atlas: &mut SkiaFontAtlas,
    dpi: u32,
) -> (u32, u32, Vec<u8>) {
    let eff_dpi = effective_dpi(dpi, controller.settings.scale_percent);
    let (body_w, body_h) = controller.current_dims();
    let total_w_dip = body_w + SHADOW_PAD * 2;
    let total_h_dip = body_h + SHADOW_PAD * 2;
    let px_w = scale_for_dpi(total_w_dip, eff_dpi).max(1) as u32;
    let px_h = scale_for_dpi(total_h_dip, eff_dpi).max(1) as u32;
    let dpi_scale = eff_dpi.max(72) as f32 / 96.0;
    let mut canvas = SkiaCanvas::new(px_w, px_h, dpi_scale, atlas);
    let now_ticks = current_100ns_ticks();
    let cpu: Vec<u8> = controller.spark_cpu.iter().copied().collect();
    let gpu: Vec<u8> = controller.spark_gpu.iter().copied().collect();
    let net: Vec<u8> = controller.spark_net.iter().copied().collect();
    let now = std::time::Instant::now();
    let laps = controller.stopwatch.laps().to_vec();
    let state = superior_core::painter::PaintState {
        settings: &controller.settings,
        snapshots: &controller.snapshots,
        expanded: controller.expanded,
        pinned: controller.pinned,
        active_tab: controller.active_tab,
        style_page: controller.style_page,
        style_theme_scroll_px: controller.style_theme_scroll_px,
        timer_mode: controller.timer_mode,
        media_lyrics_view: controller.media_lyrics_view,
        lyrics_plain_scroll: controller.lyrics_plain_scroll,
        clipboard_filter: controller.clipboard_filter,
        clipboard_search_focused: controller.clipboard_search_focused,
        clipboard_search_query: &controller.clipboard_search_query,
        plan_page: controller.plan_page,
        tasks_rows: &controller.tasks_rows,
        tasks_scroll: controller.tasks_scroll,
        task_input: &controller.task_input,
        task_input_focused: controller.task_input_focused,
        task_due_preset: controller.task_due_preset,
        task_editing_line: controller.task_editing_line,
        task_status_msg: &controller.task_status_msg,
        notes_store: &controller.notes_store,
        selected_note_idx: controller.selected_note_idx,
        note_editor_focused: controller.note_editor_focused,
        note_status_msg: &controller.note_status_msg,
        tool_page: controller.tool_page,
        calendar_offset_months: controller.calendar_offset_months,
        shelf_app_picker_open: controller.shelf_app_picker_open,
        shelf_app_scroll: controller.shelf_app_scroll,
        qr_use_custom: controller.qr_use_custom,
        slim_maximized: controller.slim_maximized,
        lookup_open: controller.lookup_open,
        lookup_query: &controller.lookup_query,
        lookup_result: &controller.lookup_snapshot,
        hover_pos: controller.hover_pos,
        tab_pill_slot: controller.rig.tab_pill_slot.value,
        tab_slide_px: controller.rig.tab_slide_px.value,
        hover_glow_pct: controller.rig.hover_glow.value,
        countdown_seconds: controller.countdown.remaining_seconds(now),
        countdown_running: controller.countdown.is_running(),
        countdown_finished: controller.countdown.is_finished(),
        stopwatch_seconds: controller.stopwatch.elapsed_seconds(now),
        stopwatch_running: controller.stopwatch.is_running(),
        stopwatch_laps: &laps,
        focus_phase: controller.pomodoro.phase(),
        focus_completed_sessions: controller.pomodoro.completed_focus_sessions(),
        focus_remaining_seconds: controller.pomodoro.remaining_seconds(now),
        focus_running: controller.pomodoro.is_running(),
        water_seconds: controller.water_reminder.remaining_seconds(now),
        water_running: controller.water_reminder.is_running(),
        water_due: controller.water_reminder.is_due(),
        spark_cpu: &cpu,
        spark_gpu: &gpu,
        spark_net: &net,
        launch_targets: &controller.launch_targets,
        system_accent: controller.system_accent,
        autostart_enabled: controller.autostart_enabled,
        color_pick_preview: controller.color_pick_preview.as_ref(),
        ocr_text: &controller.ocr_text,
        shot_message: &controller.shot_message,
        now_ticks,
    };
    use superior_core::surface::Canvas2d as _;
    canvas.set_origin(SHADOW_PAD as f32, SHADOW_PAD as f32);
    superior_core::painter::paint_morph_content(
        &mut canvas,
        body_w,
        body_h,
        controller.rig.expand_mix.value,
        SHADOW_PAD as f32,
        &state,
    );
    controller.frames_presented = controller.frames_presented.saturating_add(1);
    controller.needs_repaint = false;
    (px_w, px_h, canvas.into_rgba())
}

pub fn build_frame_params_for_controller(
    controller: &IslandController,
    dpi: u32,
    time_sec: f32,
) -> ShaderFrameParams {
    let eff_dpi = effective_dpi(dpi, controller.settings.scale_percent);
    let (body_w, body_h) = controller.current_dims();
    let total_w_px = scale_for_dpi(body_w + SHADOW_PAD * 2, eff_dpi) as u32;
    let total_h_px = scale_for_dpi(body_h + SHADOW_PAD * 2, eff_dpi) as u32;
    let scale = eff_dpi.max(72) as f32 / 96.0;
    let body_x = SHADOW_PAD as f32 * scale;
    let body_y = SHADOW_PAD as f32 * scale;
    let body_w_px = body_w as f32 * scale;
    let body_h_px = body_h as f32 * scale;
    let radius_px = match controller.settings.shape {
        superior_core::settings::OverlayShape::Pill => (body_h_px * 0.5).min(24.0 * scale),
        superior_core::settings::OverlayShape::Rounded
        | superior_core::settings::OverlayShape::Floating => (body_h_px * 0.5).min(20.0 * scale),
        superior_core::settings::OverlayShape::Notch => (body_h_px * 0.5).min(22.0 * scale),
        superior_core::settings::OverlayShape::Square => 4.0 * scale,
    };
    let theme = effective_theme(
        &controller.settings,
        &controller.snapshots.media,
        controller.system_accent,
    );
    let glass_override = if controller.settings.backdrop_material
        == superior_core::settings::BackdropMaterial::None
    {
        None
    } else {
        Some((theme.glass_alpha() - 0.14).clamp(0.62, 0.88))
    };
    ShaderFrameParams::build(
        total_w_px,
        total_h_px,
        total_w_px as i32,
        total_h_px as i32,
        body_x,
        body_y,
        body_w_px,
        body_h_px,
        radius_px,
        time_sec,
        controller.rig.expand_mix.value,
        (controller.rig.hover_glow.value / 100.0).clamp(0.0, 1.0),
        controller.snapshots.spectrum.peak.clamp(0.0, 1.0),
        controller.settings.shape == superior_core::settings::OverlayShape::Notch
            && controller.settings.edge == superior_core::settings::EdgePosition::Top,
        theme,
        glass_override,
    )
}

pub fn write_rgba_as_bmp(path: &Path, width: u32, height: u32, rgba: &[u8]) -> std::io::Result<()> {
    if rgba.len() < (width * height * 4) as usize {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidInput,
            "RGBA buffer shorter than width * height * 4",
        ));
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let pixel_bytes = width * height * 4;
    let file_size = 54 + pixel_bytes;
    let mut header = [0u8; 54];
    header[0..2].copy_from_slice(b"BM");
    header[2..6].copy_from_slice(&file_size.to_le_bytes());
    header[10..14].copy_from_slice(&54u32.to_le_bytes());
    header[14..18].copy_from_slice(&40u32.to_le_bytes());
    header[18..22].copy_from_slice(&(width as i32).to_le_bytes());
    header[22..26].copy_from_slice(&(-(height as i32)).to_le_bytes()); // top-down
    header[26..28].copy_from_slice(&1u16.to_le_bytes());
    header[28..30].copy_from_slice(&32u16.to_le_bytes());
    header[34..38].copy_from_slice(&pixel_bytes.to_le_bytes());

    let mut file = std::fs::File::create(path)?;
    file.write_all(&header)?;
    let mut bgra = Vec::with_capacity(pixel_bytes as usize);
    for px in rgba[..pixel_bytes as usize].as_chunks::<4>().0 {
        bgra.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
    }
    file.write_all(&bgra)?;
    Ok(())
}

/// Renders one screenshot BMP directly using `paint_layered` + `SkiaCanvas`.
pub fn render_controller_bmp(
    path: &Path,
    controller: &mut IslandController,
    atlas: &mut SkiaFontAtlas,
    dpi: u32,
) -> std::io::Result<()> {
    let (w, h, rgba) = render_software_rgba(controller, atlas, dpi);
    let _ = paint_layered;
    write_rgba_as_bmp(path, w, h, &rgba)
}
