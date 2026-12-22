use crate::render::{DWriteBundle, DrawSurface, color_f, scale_for_dpi};
use crate::settings::OverlayShape;
use crate::theme::Theme;
use std::collections::VecDeque;
use std::ffi::c_void;
use std::mem::{ManuallyDrop, size_of};
use std::path::Path;
use std::time::{Duration, Instant};
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{HANDLE, HMODULE, HWND, S_OK};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_OPTIONS_CANNOT_DRAW, D2D1_BITMAP_OPTIONS_TARGET, D2D1_BITMAP_PROPERTIES1,
    D2D1_DEVICE_CONTEXT_OPTIONS_NONE, D2D1_FACTORY_TYPE_SINGLE_THREADED,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Bitmap1, ID2D1Device,
    ID2D1DeviceContext, ID2D1Factory, ID2D1Factory1, ID2D1Image, ID2D1RenderTarget,
    ID2D1SolidColorBrush,
};
use windows::Win32::Graphics::Direct3D::Fxc::D3DCompile;
use windows::Win32::Graphics::Direct3D::{
    D3D_DRIVER_TYPE_HARDWARE, D3D_DRIVER_TYPE_WARP, D3D_FEATURE_LEVEL_11_0,
    D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST, ID3DBlob,
};
use windows::Win32::Graphics::Direct3D11::{
    D3D11_BIND_CONSTANT_BUFFER, D3D11_BIND_RENDER_TARGET, D3D11_CPU_ACCESS_READ,
    D3D11_CPU_ACCESS_WRITE, D3D11_CREATE_DEVICE_BGRA_SUPPORT, D3D11_MAP_READ,
    D3D11_MAP_WRITE_DISCARD, D3D11_MAPPED_SUBRESOURCE, D3D11_RENDER_TARGET_VIEW_DESC,
    D3D11_RENDER_TARGET_VIEW_DESC_0, D3D11_RTV_DIMENSION_TEXTURE2D, D3D11_SDK_VERSION,
    D3D11_TEX2D_RTV, D3D11_TEXTURE2D_DESC, D3D11_USAGE_DEFAULT, D3D11_USAGE_DYNAMIC,
    D3D11_USAGE_STAGING, D3D11_VIEWPORT, D3D11CreateDevice, ID3D11Buffer, ID3D11Device,
    ID3D11DeviceContext, ID3D11PixelShader, ID3D11RenderTargetView, ID3D11Texture2D,
    ID3D11VertexShader,
};
use windows::Win32::Graphics::DirectComposition::{
    DCompositionCreateDevice, IDCompositionDevice, IDCompositionTarget, IDCompositionVisual,
};
use windows::Win32::Graphics::Dxgi::Common::{
    DXGI_ALPHA_MODE_PREMULTIPLIED, DXGI_FORMAT_B8G8R8A8_UNORM, DXGI_SAMPLE_DESC,
};
use windows::Win32::Graphics::Dxgi::{
    DXGI_ERROR_DEVICE_HUNG, DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET, DXGI_PRESENT,
    DXGI_SCALING_STRETCH, DXGI_SWAP_CHAIN_DESC1,
    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT, DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
    DXGI_USAGE_RENDER_TARGET_OUTPUT, IDXGIAdapter, IDXGIDevice, IDXGIFactory2, IDXGISurface,
    IDXGISwapChain1, IDXGISwapChain2,
};
use windows::core::{HRESULT, Interface, PCSTR};

pub const MAX_COMPOSITOR_REBUILDS: usize = 3;
pub const COMPOSITOR_REBUILD_WINDOW: Duration = Duration::from_secs(30);
const DXGI_STATUS_OCCLUDED_CODE: HRESULT = HRESULT(0x087A_0001u32 as i32);
const D2DERR_RECREATE_TARGET_CODE: HRESULT = HRESULT(0x8899_000Cu32 as i32);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PresentErrorClass {
    Ok,
    Skip,
    RecreateTarget,
    DeviceLost,
    Other,
}

pub fn classify_present_error(hr: HRESULT) -> PresentErrorClass {
    if hr == DXGI_STATUS_OCCLUDED_CODE {
        PresentErrorClass::Skip
    } else if hr == S_OK || hr.0 >= 0 {
        PresentErrorClass::Ok
    } else if hr == D2DERR_RECREATE_TARGET_CODE {
        PresentErrorClass::RecreateTarget
    } else if hr == DXGI_ERROR_DEVICE_REMOVED
        || hr == DXGI_ERROR_DEVICE_RESET
        || hr == DXGI_ERROR_DEVICE_HUNG
    {
        PresentErrorClass::DeviceLost
    } else {
        PresentErrorClass::Other
    }
}

#[derive(Clone, Debug)]
pub struct PresentError {
    pub class: PresentErrorClass,
    pub message: String,
}

impl PresentError {
    fn from_code(code: HRESULT, message: impl Into<String>) -> Self {
        Self {
            class: classify_present_error(code),
            message: message.into(),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RebuildDecision {
    Allow,
    ExhaustedJustNow,
    ExhaustedAlready,
}

#[derive(Default)]
pub struct CompositorRebuildBudget {
    attempts: VecDeque<Instant>,
    exhausted: bool,
}

impl CompositorRebuildBudget {
    pub fn is_exhausted(&self) -> bool {
        self.exhausted
    }

    pub fn try_consume(&mut self, now: Instant) -> RebuildDecision {
        if self.exhausted {
            return RebuildDecision::ExhaustedAlready;
        }
        while let Some(&oldest) = self.attempts.front() {
            if now.duration_since(oldest) >= COMPOSITOR_REBUILD_WINDOW {
                self.attempts.pop_front();
            } else {
                break;
            }
        }
        if self.attempts.len() >= MAX_COMPOSITOR_REBUILDS {
            self.exhausted = true;
            return RebuildDecision::ExhaustedJustNow;
        }
        self.attempts.push_back(now);
        RebuildDecision::Allow
    }
}

const SHADER_SOURCE: &str = include_str!("shader.hlsl");

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ShaderFrameParams {
    pub canvas: [f32; 4],  // canvas_w, canvas_h, win_w, win_h
    pub body: [f32; 4],    // body_x, body_y, body_w, body_h
    pub scalars: [f32; 4], // radius_px, time_sec, expand_mix, hover_glow
    pub flags: [f32; 4],   // audio_pulse, glass_alpha, shader_mode, is_light
    pub shadow: [f32; 4],  // clip_top_shadow, shadow_strength, 0, 0
    pub top_color: [f32; 4],
    pub bottom_color: [f32; 4],
    pub accent_color: [f32; 4],
    pub secondary_color: [f32; 4],
    pub border_color: [f32; 4],
}

fn rgb_vec4(rgb: u32, a: f32) -> [f32; 4] {
    let c = color_f(rgb);
    [c.r, c.g, c.b, a]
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

struct ShaderPipeline {
    device: ID3D11Device,
    context: ID3D11DeviceContext,
    vs: ID3D11VertexShader,
    ps: ID3D11PixelShader,
    cbuffer: ID3D11Buffer,
    d2d_factory: ID2D1Factory,
    d2d_device: ID2D1Device,
    d2d_ctx: ID2D1DeviceContext,
    d2d_target: ID2D1RenderTarget,
    solid_brush: ID2D1SolidColorBrush,
    fonts: DWriteBundle,
}

unsafe fn compile_shader(entry: &[u8], target: &[u8]) -> Result<ID3DBlob, String> {
    let mut blob: Option<ID3DBlob> = None;
    let mut err: Option<ID3DBlob> = None;
    let src = SHADER_SOURCE.as_bytes();
    let res = unsafe {
        D3DCompile(
            src.as_ptr().cast(),
            src.len(),
            PCSTR(c"shader.hlsl".as_ptr().cast()),
            None,
            None,
            PCSTR(entry.as_ptr()),
            PCSTR(target.as_ptr()),
            0,
            0,
            &mut blob,
            Some(&mut err),
        )
    };
    if let Err(e) = res {
        let msg = err
            .map(|b| unsafe {
                let ptr = b.GetBufferPointer() as *const u8;
                let len = b.GetBufferSize();
                String::from_utf8_lossy(std::slice::from_raw_parts(ptr, len)).into_owned()
            })
            .unwrap_or_else(|| format!("{e:?}"));
        return Err(msg);
    }
    blob.ok_or_else(|| "D3DCompile returned null blob".to_owned())
}

impl ShaderPipeline {
    fn try_create() -> Result<Self, String> {
        unsafe {
            let mut device: Option<ID3D11Device> = None;
            let mut context: Option<ID3D11DeviceContext> = None;
            let levels = [D3D_FEATURE_LEVEL_11_0];
            let mut created = D3D11CreateDevice(
                None,
                D3D_DRIVER_TYPE_HARDWARE,
                HMODULE::default(),
                D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                Some(&levels),
                D3D11_SDK_VERSION,
                Some(&mut device),
                None,
                Some(&mut context),
            );
            if created.is_err() {
                created = D3D11CreateDevice(
                    None,
                    D3D_DRIVER_TYPE_WARP,
                    HMODULE::default(),
                    D3D11_CREATE_DEVICE_BGRA_SUPPORT,
                    Some(&levels),
                    D3D11_SDK_VERSION,
                    Some(&mut device),
                    None,
                    Some(&mut context),
                );
            }
            created.map_err(|e| format!("D3D11CreateDevice: {e:?}"))?;
            let device = device.ok_or("Missing ID3D11Device")?;
            let context = context.ok_or("Missing ID3D11DeviceContext")?;

            let vs_blob = compile_shader(b"vs_main\0", b"vs_4_0\0")?;
            let ps_blob = compile_shader(b"ps_main\0", b"ps_4_0\0")?;
            let vs_bytes = std::slice::from_raw_parts(
                vs_blob.GetBufferPointer() as *const u8,
                vs_blob.GetBufferSize(),
            );
            let ps_bytes = std::slice::from_raw_parts(
                ps_blob.GetBufferPointer() as *const u8,
                ps_blob.GetBufferSize(),
            );
            let mut vs: Option<ID3D11VertexShader> = None;
            device
                .CreateVertexShader(vs_bytes, None, Some(&mut vs))
                .map_err(|e| format!("CreateVertexShader: {e:?}"))?;
            let vs = vs.ok_or("Missing vs")?;
            let mut ps: Option<ID3D11PixelShader> = None;
            device
                .CreatePixelShader(ps_bytes, None, Some(&mut ps))
                .map_err(|e| format!("CreatePixelShader: {e:?}"))?;
            let ps = ps.ok_or("Missing ps")?;

            let cb_desc = windows::Win32::Graphics::Direct3D11::D3D11_BUFFER_DESC {
                ByteWidth: size_of::<ShaderFrameParams>() as u32,
                Usage: D3D11_USAGE_DYNAMIC,
                BindFlags: D3D11_BIND_CONSTANT_BUFFER.0 as u32,
                CPUAccessFlags: D3D11_CPU_ACCESS_WRITE.0 as u32,
                MiscFlags: 0,
                StructureByteStride: 0,
            };
            let mut cbuffer: Option<ID3D11Buffer> = None;
            device
                .CreateBuffer(&cb_desc, None, Some(&mut cbuffer))
                .map_err(|e| format!("CreateBuffer: {e:?}"))?;
            let cbuffer = cbuffer.ok_or("Missing cbuffer")?;

            let factory1: ID2D1Factory1 =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)
                    .map_err(|e| format!("D2D1CreateFactory: {e:?}"))?;
            let dxgi_dev: IDXGIDevice = device
                .cast()
                .map_err(|e| format!("IDXGIDevice cast: {e:?}"))?;
            let d2d_device = factory1
                .CreateDevice(&dxgi_dev)
                .map_err(|e| format!("D2D CreateDevice: {e:?}"))?;
            let d2d_ctx = d2d_device
                .CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)
                .map_err(|e| format!("D2D CreateDeviceContext: {e:?}"))?;
            d2d_ctx.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let d2d_factory: ID2D1Factory = factory1.cast().map_err(|e| format!("{e:?}"))?;
            let d2d_target: ID2D1RenderTarget = d2d_ctx.cast().map_err(|e| format!("{e:?}"))?;
            let solid_brush = d2d_target
                .CreateSolidColorBrush(&color_f(0xFFFFFF), None)
                .map_err(|e| format!("CreateSolidColorBrush: {e:?}"))?;
            let fonts = DWriteBundle::try_create().ok_or("DWriteBundle::try_create failed")?;

            Ok(Self {
                device,
                context,
                vs,
                ps,
                cbuffer,
                d2d_factory,
                d2d_device,
                d2d_ctx,
                d2d_target,
                solid_brush,
                fonts,
            })
        }
    }

    unsafe fn draw_shader_pass(
        &self,
        rtv: &ID3D11RenderTargetView,
        width: u32,
        height: u32,
        params: &ShaderFrameParams,
    ) {
        unsafe {
            let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
            if self
                .context
                .Map(
                    &self.cbuffer,
                    0,
                    D3D11_MAP_WRITE_DISCARD,
                    0,
                    Some(&mut mapped),
                )
                .is_ok()
                && !mapped.pData.is_null()
            {
                std::ptr::copy_nonoverlapping(
                    params as *const ShaderFrameParams,
                    mapped.pData.cast(),
                    1,
                );
                self.context.Unmap(&self.cbuffer, 0);
            }

            let clear = [0.0_f32, 0.0, 0.0, 0.0];
            self.context.ClearRenderTargetView(rtv, &clear);
            let views = [Some(rtv.clone())];
            self.context.OMSetRenderTargets(Some(&views), None);
            let vp = [D3D11_VIEWPORT {
                TopLeftX: 0.0,
                TopLeftY: 0.0,
                Width: width as f32,
                Height: height as f32,
                MinDepth: 0.0,
                MaxDepth: 1.0,
            }];
            self.context.RSSetViewports(Some(&vp));
            self.context
                .IASetPrimitiveTopology(D3D11_PRIMITIVE_TOPOLOGY_TRIANGLELIST);
            self.context.VSSetShader(&self.vs, None);
            self.context.PSSetShader(&self.ps, None);
            let cbs = [Some(self.cbuffer.clone())];
            self.context.PSSetConstantBuffers(0, Some(&cbs));
            self.context.Draw(3, 0);
            self.context.OMSetRenderTargets(None, None);
        }
    }

    unsafe fn draw_d2d_overlay_hr(
        &self,
        surface: &IDXGISurface,
        dpi: u32,
        mut draw: impl FnMut(&mut DrawSurface<'_>),
    ) -> Result<(), PresentError> {
        unsafe {
            let props = D2D1_BITMAP_PROPERTIES1 {
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: dpi as f32,
                dpiY: dpi as f32,
                bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET | D2D1_BITMAP_OPTIONS_CANNOT_DRAW,
                colorContext: ManuallyDrop::new(None),
            };
            let bitmap: ID2D1Bitmap1 = self
                .d2d_ctx
                .CreateBitmapFromDxgiSurface(surface, Some(&props))
                .map_err(|e| {
                    PresentError::from_code(e.code(), format!("CreateBitmapFromDxgiSurface: {e:?}"))
                })?;
            let image: ID2D1Image = bitmap
                .cast()
                .map_err(|e| PresentError::from_code(e.code(), format!("{e:?}")))?;
            self.d2d_ctx.SetTarget(&image);
            self.d2d_ctx.SetDpi(dpi as f32, dpi as f32);
            self.d2d_target.BeginDraw();
            self.d2d_target.SetTransform(&Matrix3x2::identity());
            {
                let mut s = DrawSurface::D2d {
                    factory: &self.d2d_factory,
                    target: &self.d2d_target,
                    solid_brush: &self.solid_brush,
                    fonts: &self.fonts,
                    origin_x: 0.0,
                    origin_y: 0.0,
                    clip_depth: 0,
                    layer_depth: 0,
                };
                draw(&mut s);
            }
            let res = self.d2d_target.EndDraw(None, None);
            self.d2d_ctx.SetTarget(None);
            let _ = &self.d2d_device;
            res.map_err(|e| PresentError::from_code(e.code(), format!("D2D EndDraw: {e:?}")))
        }
    }

    unsafe fn draw_d2d_overlay(
        &self,
        surface: &IDXGISurface,
        dpi: u32,
        draw: impl FnMut(&mut DrawSurface<'_>),
    ) -> Result<(), String> {
        unsafe { self.draw_d2d_overlay_hr(surface, dpi, draw) }.map_err(|e| e.message)
    }
}

pub struct GpuCompositor {
    pipeline: ShaderPipeline,
    _dcomp: IDCompositionDevice,
    _target: IDCompositionTarget,
    _visual: IDCompositionVisual,
    swap_chain: IDXGISwapChain1,
    waitable: isize,
    cap_w: u32,
    cap_h: u32,
}

impl GpuCompositor {
    pub fn try_create(hwnd: HWND, max_w_px: u32, max_h_px: u32) -> Option<Self> {
        let pipeline = ShaderPipeline::try_create().ok()?;
        let cap_w = max_w_px.max(64);
        let cap_h = max_h_px.max(64);
        unsafe {
            let dxgi_dev: IDXGIDevice = pipeline.device.cast().ok()?;
            let adapter: IDXGIAdapter = dxgi_dev.GetAdapter().ok()?;
            let factory2: IDXGIFactory2 = adapter.GetParent().ok()?;

            let desc = DXGI_SWAP_CHAIN_DESC1 {
                Width: cap_w,
                Height: cap_h,
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                Stereo: false.into(),
                SampleDesc: DXGI_SAMPLE_DESC {
                    Count: 1,
                    Quality: 0,
                },
                BufferUsage: DXGI_USAGE_RENDER_TARGET_OUTPUT,
                BufferCount: 2,
                Scaling: DXGI_SCALING_STRETCH,
                SwapEffect: DXGI_SWAP_EFFECT_FLIP_SEQUENTIAL,
                AlphaMode: DXGI_ALPHA_MODE_PREMULTIPLIED,
                Flags: DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT.0 as u32,
            };
            let swap_chain = factory2
                .CreateSwapChainForComposition(&pipeline.device, &desc, None)
                .ok()?;
            let waitable = if let Ok(sc2) = swap_chain.cast::<IDXGISwapChain2>() {
                let _ = sc2.SetMaximumFrameLatency(1);
                sc2.GetFrameLatencyWaitableObject().0 as isize
            } else {
                0
            };

            let dcomp: IDCompositionDevice = DCompositionCreateDevice(&dxgi_dev).ok()?;
            let target = dcomp.CreateTargetForHwnd(hwnd, true).ok()?;
            let visual = dcomp.CreateVisual().ok()?;
            visual.SetContent(&swap_chain).ok()?;
            target.SetRoot(&visual).ok()?;
            dcomp.Commit().ok()?;

            Some(Self {
                pipeline,
                _dcomp: dcomp,
                _target: target,
                _visual: visual,
                swap_chain,
                waitable,
                cap_w,
                cap_h,
            })
        }
    }

    pub fn waitable_handle(&self) -> HANDLE {
        HANDLE(self.waitable as *mut c_void)
    }

    pub fn ensure_capacity(&mut self, needed_w: u32, needed_h: u32) -> bool {
        if needed_w <= self.cap_w && needed_h <= self.cap_h {
            return true;
        }
        let next_w = needed_w.max(self.cap_w).saturating_add(128);
        let next_h = needed_h.max(self.cap_h).saturating_add(128);
        unsafe {
            if self
                .swap_chain
                .ResizeBuffers(
                    2,
                    next_w,
                    next_h,
                    DXGI_FORMAT_B8G8R8A8_UNORM,
                    DXGI_SWAP_CHAIN_FLAG_FRAME_LATENCY_WAITABLE_OBJECT,
                )
                .is_ok()
            {
                self.cap_w = next_w;
                self.cap_h = next_h;
                true
            } else {
                false
            }
        }
    }

    pub fn capacity(&self) -> (u32, u32) {
        (self.cap_w, self.cap_h)
    }

    pub fn render_and_present(
        &mut self,
        dpi: u32,
        params: &ShaderFrameParams,
        draw: impl FnMut(&mut DrawSurface<'_>),
    ) -> Result<(), PresentError> {
        unsafe {
            let back: ID3D11Texture2D = self
                .swap_chain
                .GetBuffer(0)
                .map_err(|e| PresentError::from_code(e.code(), format!("GetBuffer(0): {e:?}")))?;
            let rtv_desc = D3D11_RENDER_TARGET_VIEW_DESC {
                Format: DXGI_FORMAT_B8G8R8A8_UNORM,
                ViewDimension: D3D11_RTV_DIMENSION_TEXTURE2D,
                Anonymous: D3D11_RENDER_TARGET_VIEW_DESC_0 {
                    Texture2D: D3D11_TEX2D_RTV { MipSlice: 0 },
                },
            };
            let mut rtv: Option<ID3D11RenderTargetView> = None;
            self.pipeline
                .device
                .CreateRenderTargetView(&back, Some(&rtv_desc), Some(&mut rtv))
                .map_err(|e| {
                    PresentError::from_code(e.code(), format!("CreateRenderTargetView: {e:?}"))
                })?;
            let rtv = rtv.ok_or_else(|| {
                PresentError::from_code(
                    windows::Win32::Foundation::E_FAIL,
                    "Missing backbuffer RTV",
                )
            })?;
            self.pipeline
                .draw_shader_pass(&rtv, self.cap_w, self.cap_h, params);
            drop(rtv);

            let surface: IDXGISurface = back
                .cast()
                .map_err(|e| PresentError::from_code(e.code(), format!("IDXGISurface: {e:?}")))?;
            self.pipeline.draw_d2d_overlay_hr(&surface, dpi, draw)?;
            drop(surface);
            drop(back);

            let hr = self.swap_chain.Present(1, DXGI_PRESENT(0));
            match classify_present_error(hr) {
                PresentErrorClass::Ok | PresentErrorClass::Skip => Ok(()),
                class => Err(PresentError {
                    class,
                    message: format!("Present: {hr:?}"),
                }),
            }
        }
    }
}

impl Drop for GpuCompositor {
    fn drop(&mut self) {
        unsafe {
            let _ = self._target.SetRoot(None);
            let _ = self._dcomp.Commit();
        }
    }
}

// Safety: GpuCompositor is constructed and invoked exclusively on the UI thread behind GPU_COMPOSITOR.
unsafe impl Send for GpuCompositor {}

pub struct ShaderBmpSpec<'a> {
    pub path: &'a Path,
    pub width_dip: i32,
    pub height_dip: i32,
    pub pad_dip: i32,
    pub dpi: u32,
    pub theme: Theme,
    pub shape: OverlayShape,
    pub time_sec: f32,
}

pub fn render_shader_bmp(
    spec: ShaderBmpSpec<'_>,
    draw: impl FnMut(&mut DrawSurface<'_>),
) -> Result<&'static str, String> {
    let total_w_dip = spec.width_dip + spec.pad_dip * 2;
    let total_h_dip = spec.height_dip + spec.pad_dip * 2;
    let px_w = scale_for_dpi(total_w_dip, spec.dpi).max(1) as u32;
    let px_h = scale_for_dpi(total_h_dip, spec.dpi).max(1) as u32;
    let pad_px = scale_for_dpi(spec.pad_dip, spec.dpi) as f32;
    let body_w_px = scale_for_dpi(spec.width_dip, spec.dpi) as f32;
    let body_h_px = scale_for_dpi(spec.height_dip, spec.dpi) as f32;
    let radius_dip = match spec.shape {
        OverlayShape::Pill => (spec.height_dip as f32 * 0.5).min(24.0),
        OverlayShape::Rounded | OverlayShape::Floating => (spec.height_dip as f32 * 0.5).min(20.0),
        OverlayShape::Notch => (spec.height_dip as f32 * 0.5).min(22.0),
        OverlayShape::Square => 4.0,
    };
    let radius_px = radius_dip * (spec.dpi as f32 / 96.0);

    let pipeline = ShaderPipeline::try_create()?;
    unsafe {
        let tex_desc = D3D11_TEXTURE2D_DESC {
            Width: px_w,
            Height: px_h,
            MipLevels: 1,
            ArraySize: 1,
            Format: DXGI_FORMAT_B8G8R8A8_UNORM,
            SampleDesc: DXGI_SAMPLE_DESC {
                Count: 1,
                Quality: 0,
            },
            Usage: D3D11_USAGE_DEFAULT,
            BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32,
            CPUAccessFlags: 0,
            MiscFlags: 0,
        };
        let mut rt_tex: Option<ID3D11Texture2D> = None;
        pipeline
            .device
            .CreateTexture2D(&tex_desc, None, Some(&mut rt_tex))
            .map_err(|e| format!("CreateTexture2D rt: {e:?}"))?;
        let rt_tex = rt_tex.ok_or("Missing rt_tex")?;

        let mut rtv: Option<ID3D11RenderTargetView> = None;
        pipeline
            .device
            .CreateRenderTargetView(&rt_tex, None, Some(&mut rtv))
            .map_err(|e| format!("CreateRenderTargetView: {e:?}"))?;
        let rtv = rtv.ok_or("Missing rtv")?;

        let params = ShaderFrameParams::build(
            px_w,
            px_h,
            px_w as i32,
            px_h as i32,
            pad_px,
            pad_px,
            body_w_px,
            body_h_px,
            radius_px,
            spec.time_sec,
            if spec.height_dip > 80 { 1.0 } else { 0.0 },
            0.0,
            0.0,
            spec.shape == OverlayShape::Notch,
            spec.theme,
            None,
        );
        pipeline.draw_shader_pass(&rtv, px_w, px_h, &params);
        drop(rtv);

        let surface: IDXGISurface = rt_tex.cast().map_err(|e| format!("IDXGISurface: {e:?}"))?;
        pipeline.draw_d2d_overlay(&surface, spec.dpi, draw)?;
        drop(surface);

        let mut staging_desc = tex_desc;
        staging_desc.Usage = D3D11_USAGE_STAGING;
        staging_desc.BindFlags = 0;
        staging_desc.CPUAccessFlags = D3D11_CPU_ACCESS_READ.0 as u32;
        let mut staging: Option<ID3D11Texture2D> = None;
        pipeline
            .device
            .CreateTexture2D(&staging_desc, None, Some(&mut staging))
            .map_err(|e| format!("CreateTexture2D staging: {e:?}"))?;
        let staging = staging.ok_or("Missing staging")?;
        pipeline.context.CopyResource(&staging, &rt_tex);

        let mut mapped = D3D11_MAPPED_SUBRESOURCE::default();
        pipeline
            .context
            .Map(&staging, 0, D3D11_MAP_READ, 0, Some(&mut mapped))
            .map_err(|e| format!("Map staging: {e:?}"))?;
        let mut out_bgra = vec![0u8; px_w as usize * px_h as usize * 4];
        for y in 0..px_h as usize {
            let src_row = std::slice::from_raw_parts(
                (mapped.pData as *const u8).add(y * mapped.RowPitch as usize),
                px_w as usize * 4,
            );
            for x in 0..px_w as usize {
                let s = x * 4;
                let a = src_row[s + 3] as f32 / 255.0;
                let inv = 1.0 - a;
                let bg_r = 12.0 + 14.0 * (y as f32 / px_h.max(1) as f32);
                let bg_g = 20.0 + 18.0 * (x as f32 / px_w.max(1) as f32);
                let bg_b = 34.0 + 22.0 * (y as f32 / px_h.max(1) as f32);
                let dst = &mut out_bgra[(y * px_w as usize + x) * 4..];
                dst[0] = (src_row[s] as f32 + bg_b * inv).clamp(0.0, 255.0) as u8;
                dst[1] = (src_row[s + 1] as f32 + bg_g * inv).clamp(0.0, 255.0) as u8;
                dst[2] = (src_row[s + 2] as f32 + bg_r * inv).clamp(0.0, 255.0) as u8;
                dst[3] = 255;
            }
        }
        pipeline.context.Unmap(&staging, 0);

        crate::render::write_bmp_file(spec.path, px_w, px_h, &out_bgra)
            .map_err(|e| format!("write_bmp_file: {e}"))?;
        Ok("D3D11+HLSL+Direct2D")
    }
}

#[cfg(test)]
mod tests {
    use super::{
        COMPOSITOR_REBUILD_WINDOW, CompositorRebuildBudget, D2DERR_RECREATE_TARGET_CODE,
        DXGI_STATUS_OCCLUDED_CODE, MAX_COMPOSITOR_REBUILDS, PresentErrorClass, RebuildDecision,
        ShaderBmpSpec, classify_present_error, render_shader_bmp,
    };
    use crate::settings::OverlayShape;
    use crate::theme::Theme;
    use std::time::{Duration, Instant};
    use windows::Win32::Foundation::{E_FAIL, S_OK};
    use windows::Win32::Graphics::Dxgi::{DXGI_ERROR_DEVICE_REMOVED, DXGI_ERROR_DEVICE_RESET};

    #[test]
    fn classify_present_error_handles_expected_hresults() {
        assert_eq!(classify_present_error(S_OK), PresentErrorClass::Ok);
        assert_eq!(
            classify_present_error(DXGI_STATUS_OCCLUDED_CODE),
            PresentErrorClass::Skip
        );
        assert_eq!(
            classify_present_error(DXGI_ERROR_DEVICE_REMOVED),
            PresentErrorClass::DeviceLost
        );
        assert_eq!(
            classify_present_error(DXGI_ERROR_DEVICE_RESET),
            PresentErrorClass::DeviceLost
        );
        assert_eq!(
            classify_present_error(D2DERR_RECREATE_TARGET_CODE),
            PresentErrorClass::RecreateTarget
        );
        assert_eq!(classify_present_error(E_FAIL), PresentErrorClass::Other);
    }

    #[test]
    fn compositor_rebuild_budget_limits_rebuilds_per_window() {
        let mut budget = CompositorRebuildBudget::default();
        let t0 = Instant::now();
        for i in 0..MAX_COMPOSITOR_REBUILDS {
            assert_eq!(
                budget.try_consume(t0 + Duration::from_secs(i as u64)),
                RebuildDecision::Allow
            );
        }
        assert_eq!(
            budget.try_consume(t0 + Duration::from_secs(5)),
            RebuildDecision::ExhaustedJustNow
        );
        assert_eq!(
            budget.try_consume(t0 + Duration::from_secs(6)),
            RebuildDecision::ExhaustedAlready
        );
        assert!(budget.is_exhausted());

        let mut aged = CompositorRebuildBudget::default();
        assert_eq!(aged.try_consume(t0), RebuildDecision::Allow);
        assert_eq!(
            aged.try_consume(t0 + Duration::from_secs(1)),
            RebuildDecision::Allow
        );
        let after_window = t0 + COMPOSITOR_REBUILD_WINDOW + Duration::from_secs(1);
        assert_eq!(aged.try_consume(after_window), RebuildDecision::Allow);
        assert_eq!(
            aged.try_consume(after_window + Duration::from_secs(1)),
            RebuildDecision::Allow
        );
    }

    #[test]
    fn hlsl_shaders_compile_and_render_distinct_visual_themes() {
        for name in ["liquid", "aurora", "cyber", "nebula", "prism", "frosted"] {
            let theme = Theme::named(name).unwrap();
            let out = std::env::temp_dir().join(format!("superior_gpu_{name}.bmp"));
            let _ = std::fs::remove_file(&out);
            let backend = render_shader_bmp(
                ShaderBmpSpec {
                    path: &out,
                    width_dip: 220,
                    height_dip: 46,
                    pad_dip: 10,
                    dpi: 96,
                    theme,
                    shape: OverlayShape::Pill,
                    time_sec: 0.75,
                },
                |s| {
                    s.set_origin(10.0, 10.0);
                    s.fill_circle(24.0, 23.0, 5.0, theme.accent);
                    s.draw_text("17:15", 40, 12, 100, theme.text, true);
                },
            )
            .unwrap();
            assert_eq!(backend, "D3D11+HLSL+Direct2D");
            let bytes = std::fs::read(&out).unwrap();
            assert_eq!(&bytes[0..2], b"BM");
            assert!(bytes.len() > 54);
            let _ = std::fs::remove_file(&out);
        }
    }
}
