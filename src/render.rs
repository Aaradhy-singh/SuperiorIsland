use std::ffi::c_void;
use std::io::Write;
use std::mem::{ManuallyDrop, size_of};
use std::path::Path;
use windows::Foundation::Numerics::Matrix3x2;
use windows::Win32::Foundation::{BOOL, COLORREF, POINT, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_PREMULTIPLIED, D2D1_COLOR_F,
    D2D1_FIGURE_BEGIN_FILLED, D2D1_FIGURE_END_CLOSED, D2D1_GRADIENT_STOP, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_ANTIALIAS_MODE_PER_PRIMITIVE, D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
    D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP, D2D1_DRAW_TEXT_OPTIONS_NONE, D2D1_ELLIPSE,
    D2D1_EXTEND_MODE_CLAMP, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_GAMMA_2_2, D2D1_LAYER_PARAMETERS, D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES,
    D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES, D2D1_RENDER_TARGET_PROPERTIES,
    D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE, D2D1_ROUNDED_RECT,
    D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE, D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget,
    ID2D1Factory, ID2D1Geometry, ID2D1Layer, ID2D1RenderTarget, ID2D1SolidColorBrush,
    ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_MEDIUM, DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD,
    DWRITE_MEASURING_MODE_NATURAL, DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER,
    DWRITE_WORD_WRAPPING_NO_WRAP, DWriteCreateFactory, IDWriteFactory, IDWriteFontCollection,
    IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen, CreateRoundRectRgn,
    CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    Ellipse, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect, FillRgn, FrameRgn, GetStockObject,
    GetTextExtentPoint32W, HDC, HFONT, LineTo, MoveToEx, NULL_BRUSH, OUT_DEFAULT_PRECIS, PS_SOLID,
    Polygon, SRCCOPY, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchDIBits,
    TRANSPARENT,
};
use windows::core::{HRESULT, Interface, w};

const D2DERR_RECREATE_TARGET_CODE: HRESULT = HRESULT(0x8899_000Cu32 as i32);

pub fn colorref(rgb: u32) -> COLORREF {
    let red = (rgb >> 16) & 0xFF;
    let green = (rgb >> 8) & 0xFF;
    let blue = rgb & 0xFF;
    COLORREF(red | (green << 8) | (blue << 16))
}

pub fn rgb_from_colorref(value: COLORREF) -> u32 {
    ((value.0 & 0xFF) << 16) | (value.0 & 0xFF00) | ((value.0 >> 16) & 0xFF)
}

pub fn color_f(rgb: u32) -> D2D1_COLOR_F {
    color_f_alpha(rgb, 1.0)
}

pub fn color_f_alpha(rgb: u32, alpha: f32) -> D2D1_COLOR_F {
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: alpha.clamp(0.0, 1.0),
    }
}

pub fn scale_for_dpi(value: i32, dpi: u32) -> i32 {
    ((value as i64 * dpi as i64 + 48) / 96) as i32
}

pub fn adaptive_frame_interval_ms(monitor_hz: u32, target_fps: u32) -> u32 {
    let monitor = if monitor_hz == 0 {
        60
    } else {
        monitor_hz.clamp(30, 240)
    };
    let effective = if target_fps == 0 {
        monitor
    } else {
        monitor.min(target_fps.clamp(30, 240))
    };
    (1000 / effective).max(4)
}

#[derive(Clone, Copy, Debug)]
pub struct SpringValue {
    pub value: f32,
    pub velocity: f32,
    pub target: f32,
}

impl SpringValue {
    pub const fn new(initial: f32) -> Self {
        Self {
            value: initial,
            velocity: 0.0,
            target: initial,
        }
    }

    pub fn is_settling(self) -> bool {
        (self.value - self.target).abs() >= 0.02 || self.velocity.abs() >= 0.15
    }

    pub fn snap(&mut self, value: f32) {
        self.value = value;
        self.target = value;
        self.velocity = 0.0;
    }

    pub fn set_target(&mut self, target: f32) {
        self.target = target;
    }

    pub fn step(&mut self, dt_sec: f32, stiffness: f32, damping: f32) -> bool {
        let mut remaining = dt_sec.clamp(0.0005, 0.04);
        let max_step = 0.002_f32;
        while remaining > 0.0 {
            let dt = remaining.min(max_step);
            let disp = self.value - self.target;
            let accel = -stiffness * disp - damping * self.velocity;
            self.velocity += accel * dt;
            self.value += self.velocity * dt;
            remaining -= dt;
        }
        if (self.value - self.target).abs() < 0.02 && self.velocity.abs() < 0.15 {
            self.value = self.target;
            self.velocity = 0.0;
            false
        } else {
            true
        }
    }
}

pub struct DWriteBundle {
    _dwrite: IDWriteFactory,
    pub body_format: IDWriteTextFormat,
    pub title_format: IDWriteTextFormat,
    pub caption_format: IDWriteTextFormat,
    pub button_format: IDWriteTextFormat,
    pub micro_format: IDWriteTextFormat,
    pub fluent_sm: Option<IDWriteTextFormat>,
    pub fluent_md: Option<IDWriteTextFormat>,
    pub fluent_lg: Option<IDWriteTextFormat>,
    pub fluent_xl: Option<IDWriteTextFormat>,
}

impl DWriteBundle {
    pub fn try_create() -> Option<Self> {
        unsafe {
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let title_format =
                create_text_format(&dwrite, 13.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, false)?;
            let body_format = create_text_format(&dwrite, 11.5, DWRITE_FONT_WEIGHT_NORMAL, false)?;
            let caption_format =
                create_text_format(&dwrite, 9.5, DWRITE_FONT_WEIGHT_MEDIUM, false)?;
            let button_format =
                create_text_format(&dwrite, 10.5, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?;
            let micro_format =
                create_text_format(&dwrite, 9.0, DWRITE_FONT_WEIGHT_SEMI_BOLD, true)?;

            let icon_family = if font_family_exists(&dwrite, w!("Segoe Fluent Icons")) {
                Some(w!("Segoe Fluent Icons"))
            } else if font_family_exists(&dwrite, w!("Segoe MDL2 Assets")) {
                Some(w!("Segoe MDL2 Assets"))
            } else {
                None
            };
            let (fluent_sm, fluent_md, fluent_lg, fluent_xl) = if let Some(family) = icon_family {
                (
                    create_fluent_format(&dwrite, family, 12.5),
                    create_fluent_format(&dwrite, family, 15.0),
                    create_fluent_format(&dwrite, family, 18.0),
                    create_fluent_format(&dwrite, family, 21.0),
                )
            } else {
                (None, None, None, None)
            };

            Some(Self {
                _dwrite: dwrite,
                body_format,
                title_format,
                caption_format,
                button_format,
                micro_format,
                fluent_sm,
                fluent_md,
                fluent_lg,
                fluent_xl,
            })
        }
    }
}

unsafe fn font_family_exists(dwrite: &IDWriteFactory, family: windows::core::PCWSTR) -> bool {
    let mut coll: Option<IDWriteFontCollection> = None;
    unsafe { dwrite.GetSystemFontCollection(&mut coll, false) }.is_ok()
        && coll.as_ref().is_some_and(|c| {
            let mut idx = 0u32;
            let mut exists = BOOL(0);
            unsafe { c.FindFamilyName(family, &mut idx, &mut exists) }.is_ok() && exists.as_bool()
        })
}

unsafe fn create_fluent_format(
    dwrite: &IDWriteFactory,
    family: windows::core::PCWSTR,
    size_dip: f32,
) -> Option<IDWriteTextFormat> {
    let format = unsafe {
        dwrite.CreateTextFormat(
            family,
            None,
            DWRITE_FONT_WEIGHT_NORMAL,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_dip,
            w!("en-us"),
        )
    }
    .ok()?;
    let _ = unsafe { format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
    let _ = unsafe { format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER) };
    let _ = unsafe { format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER) };
    Some(format)
}

const fn fluent_glyph_for(icon: VectorIcon) -> Option<u16> {
    match icon {
        VectorIcon::Prev => Some(0xE892),
        VectorIcon::Play => Some(0xE768),
        VectorIcon::Pause => Some(0xE769),
        VectorIcon::Next => Some(0xE893),
        VectorIcon::Pin | VectorIcon::PinSmall => Some(0xE718),
        VectorIcon::Hide => Some(0xE70E),
        VectorIcon::Close => Some(0xE711),
        VectorIcon::Palette | VectorIcon::TabStyle => Some(0xE790),
        VectorIcon::Resize => Some(0xE740),
        VectorIcon::ModeClock => Some(0xE823),
        VectorIcon::ModeNet => Some(0xE968),
        VectorIcon::ModeCpu => Some(0xE950),
        VectorIcon::ModeWeather => Some(0xE753),
        VectorIcon::ModeBattery => Some(0xE850),
        VectorIcon::VolDown | VectorIcon::Minus => Some(0xE738),
        VectorIcon::VolUp | VectorIcon::Plus => Some(0xE710),
        VectorIcon::VolMute => Some(0xE74F),
        VectorIcon::Mic => Some(0xE720),
        VectorIcon::MicOff => Some(0xEC54),
        VectorIcon::BrightDown => Some(0xEC8A),
        VectorIcon::BrightUp => Some(0xE706),
        VectorIcon::Wifi => Some(0xE701),
        VectorIcon::Bluetooth => Some(0xE702),
        VectorIcon::NightTint => Some(0xE708),
        VectorIcon::LockScreen => Some(0xE72E),
        VectorIcon::OcrScan => Some(0xEE6F),
        VectorIcon::Search => Some(0xE721),
        VectorIcon::Trash => Some(0xE74D),
        VectorIcon::Copy => Some(0xE8C8),
        VectorIcon::ImageIcon => Some(0xEB9F),
        VectorIcon::Reset | VectorIcon::Refresh => Some(0xE72C),
        VectorIcon::PowerExit => Some(0xE7E8),
        VectorIcon::QrCode => Some(0xED14),
        VectorIcon::CameraShot => Some(0xE722),
        VectorIcon::ColorPicker => Some(0xEF3C),
        VectorIcon::ChevronLeft => Some(0xE76B),
        VectorIcon::ChevronRight => Some(0xE76C),
        VectorIcon::TabTools => Some(0xE9E9),
        VectorIcon::TabMedia => Some(0xE8D6),
        VectorIcon::TabVolume => Some(0xE995),
        VectorIcon::TabClip => Some(0xE77F),
        VectorIcon::TabTimer => Some(0xE916),
        VectorIcon::TabSystem => Some(0xE9D9),
        VectorIcon::TabPlan => Some(0xE787),
        VectorIcon::TabShelf => Some(0xE8B7),
        VectorIcon::Bell => Some(0xEA8F),
        VectorIcon::LapFlag | VectorIcon::Startup => None,
    }
}

struct D2dResources {
    factory: ID2D1Factory,
    dc_target: ID2D1DCRenderTarget,
    render_target: ID2D1RenderTarget,
    solid_brush: ID2D1SolidColorBrush,
    fonts: DWriteBundle,
}

impl D2dResources {
    fn try_create() -> Option<Self> {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let fonts = DWriteBundle::try_create()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let dc_target = factory.CreateDCRenderTarget(&props).ok()?;
            dc_target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_GRAYSCALE);
            let render_target: ID2D1RenderTarget = dc_target.cast().ok()?;
            let solid_brush = render_target
                .CreateSolidColorBrush(&color_f(0xFFFFFF), None)
                .ok()?;
            Some(Self {
                factory,
                dc_target,
                render_target,
                solid_brush,
                fonts,
            })
        }
    }
}

unsafe fn create_text_format(
    dwrite: &IDWriteFactory,
    size_dip: f32,
    weight: windows::Win32::Graphics::DirectWrite::DWRITE_FONT_WEIGHT,
    centered: bool,
) -> Option<IDWriteTextFormat> {
    let format = unsafe {
        dwrite.CreateTextFormat(
            w!("Segoe UI"),
            None,
            weight,
            DWRITE_FONT_STYLE_NORMAL,
            DWRITE_FONT_STRETCH_NORMAL,
            size_dip,
            w!("en-us"),
        )
    }
    .ok()?;
    let _ = unsafe { format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP) };
    if centered {
        let _ = unsafe { format.SetTextAlignment(DWRITE_TEXT_ALIGNMENT_CENTER) };
        let _ = unsafe { format.SetParagraphAlignment(DWRITE_PARAGRAPH_ALIGNMENT_CENTER) };
    }
    Some(format)
}

#[derive(Default)]
pub struct Renderer {
    d2d: Option<D2dResources>,
}

impl Renderer {
    pub fn render_hdc(
        &mut self,
        dc: HDC,
        width_dip: i32,
        height_dip: i32,
        dpi: u32,
        mut draw: impl FnMut(&mut DrawSurface<'_>),
    ) -> &'static str {
        let px_w = scale_for_dpi(width_dip, dpi).max(1);
        let px_h = scale_for_dpi(height_dip, dpi).max(1);
        if self.d2d.is_none() {
            self.d2d = D2dResources::try_create();
        }
        if let Some(d2d) = self.d2d.as_ref() {
            let bind_rect = RECT {
                left: 0,
                top: 0,
                right: px_w,
                bottom: px_h,
            };
            unsafe {
                d2d.dc_target.SetDpi(dpi as f32, dpi as f32);
                if d2d.dc_target.BindDC(dc, &bind_rect).is_ok() {
                    d2d.render_target.BeginDraw();
                    d2d.render_target.SetTransform(&Matrix3x2::identity());
                    d2d.render_target.Clear(Some(&D2D1_COLOR_F {
                        r: 0.0,
                        g: 0.0,
                        b: 0.0,
                        a: 0.0,
                    }));
                    {
                        let mut surface = DrawSurface::D2d {
                            factory: &d2d.factory,
                            target: &d2d.render_target,
                            solid_brush: &d2d.solid_brush,
                            fonts: &d2d.fonts,
                            origin_x: 0.0,
                            origin_y: 0.0,
                            clip_depth: 0,
                            layer_depth: 0,
                        };
                        draw(&mut surface);
                    }
                    match d2d.render_target.EndDraw(None, None) {
                        Ok(()) => return "Direct2D+DirectWrite",
                        Err(err) if err.code() == D2DERR_RECREATE_TARGET_CODE => {
                            self.d2d = None;
                        }
                        Err(_) => {
                            self.d2d = None;
                        }
                    }
                } else {
                    self.d2d = None;
                }
            }
        }

        let _font_guard = GdiFonts::new(dpi);
        unsafe {
            let _ = SetBkMode(dc, TRANSPARENT);
            let mut surface = DrawSurface::Gdi {
                dc,
                dpi,
                body_font: _font_guard.body,
                title_font: _font_guard.title,
                dx: 0,
                dy: 0,
            };
            draw(&mut surface);
        }
        "GDI-Fallback"
    }
}

struct GdiFonts {
    body: HFONT,
    title: HFONT,
}

impl GdiFonts {
    fn new(dpi: u32) -> Self {
        unsafe {
            Self {
                body: create_gdi_font(scale_for_dpi(12, dpi), false),
                title: create_gdi_font(scale_for_dpi(13, dpi), true),
            }
        }
    }
}

impl Drop for GdiFonts {
    fn drop(&mut self) {
        unsafe {
            if !self.body.0.is_null() {
                let _ = DeleteObject(self.body);
            }
            if !self.title.0.is_null() {
                let _ = DeleteObject(self.title);
            }
        }
    }
}

unsafe fn create_gdi_font(px_height: i32, bold: bool) -> HFONT {
    let weight = if bold { FW_SEMIBOLD.0 } else { FW_NORMAL.0 } as i32;
    unsafe {
        CreateFontW(
            -px_height.max(8),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET.0 as u32,
            OUT_DEFAULT_PRECIS.0 as u32,
            CLIP_DEFAULT_PRECIS.0 as u32,
            CLEARTYPE_QUALITY.0 as u32,
            (FF_SWISS.0 | DEFAULT_PITCH.0) as u32,
            w!("Segoe UI"),
        )
    }
}

#[derive(Clone, Copy)]
pub enum VectorIcon {
    Prev,
    Play,
    Pause,
    Next,
    Pin,
    Hide,
    Close,
    Palette,
    Resize,
    ModeClock,
    ModeNet,
    ModeCpu,
    ModeWeather,
    ModeBattery,
    VolDown,
    VolUp,
    VolMute,
    Mic,
    MicOff,
    BrightDown,
    BrightUp,
    Wifi,
    Bluetooth,
    NightTint,
    LockScreen,
    OcrScan,
    Search,
    Trash,
    Copy,
    PinSmall,
    ImageIcon,
    Reset,
    LapFlag,
    Plus,
    Minus,
    Refresh,
    PowerExit,
    Startup,
    QrCode,
    CameraShot,
    ColorPicker,
    ChevronLeft,
    ChevronRight,
    TabTools,
    TabMedia,
    TabVolume,
    TabClip,
    TabTimer,
    TabSystem,
    TabPlan,
    TabShelf,
    TabStyle,
    Bell,
}

pub enum DrawSurface<'a> {
    D2d {
        factory: &'a ID2D1Factory,
        target: &'a ID2D1RenderTarget,
        solid_brush: &'a ID2D1SolidColorBrush,
        fonts: &'a DWriteBundle,
        origin_x: f32,
        origin_y: f32,
        clip_depth: usize,
        layer_depth: usize,
    },
    Gdi {
        dc: HDC,
        dpi: u32,
        body_font: HFONT,
        title_font: HFONT,
        dx: i32,
        dy: i32,
    },
}

pub struct ThumbnailSpec<'a> {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub img_w: u32,
    pub img_h: u32,
    pub bgra_top_down: &'a [u8],
}

pub struct RectStrokeSpec {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub stroke_width: f32,
    pub rgb: u32,
}

pub struct GradientRoundedSpec {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub top_rgb: u32,
    pub top_alpha: f32,
    pub bottom_rgb: u32,
    pub bottom_alpha: f32,
}

pub struct RadialGlowSpec {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub rgb: u32,
    pub center_alpha: f32,
}

pub struct RoundedBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

pub struct ChromeSpec {
    pub body_x: f32,
    pub body_y: f32,
    pub body_w: f32,
    pub body_h: f32,
    pub radius: f32,
    pub top_rgb: u32,
    pub bottom_rgb: u32,
    pub border_rgb: u32,
    pub accent_rgb: u32,
    pub glass_alpha: f32,
    pub light_theme: bool,
    pub clip_top_shadow: bool,
}

impl DrawSurface<'_> {
    pub fn set_origin(&mut self, ox: f32, oy: f32) {
        match self {
            Self::D2d {
                target,
                origin_x,
                origin_y,
                ..
            } => unsafe {
                *origin_x = ox;
                *origin_y = oy;
                let mat = Matrix3x2::translation(ox, oy);
                target.SetTransform(&mat);
            },
            Self::Gdi { dx, dy, .. } => {
                *dx = ox.round() as i32;
                *dy = oy.round() as i32;
            }
        }
    }

    pub fn push_alpha_layer(&mut self, opacity: f32, x: f32, y: f32, w: f32, h: f32) {
        if let Self::D2d {
            target,
            layer_depth,
            ..
        } = self
        {
            let params = D2D1_LAYER_PARAMETERS {
                contentBounds: D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w.max(1.0),
                    bottom: y + h.max(1.0),
                },
                geometricMask: ManuallyDrop::new(None),
                maskAntialiasMode: D2D1_ANTIALIAS_MODE_PER_PRIMITIVE,
                maskTransform: Matrix3x2::identity(),
                opacity: opacity.clamp(0.0, 1.0),
                opacityBrush: ManuallyDrop::new(None),
                layerOptions: Default::default(),
            };
            unsafe {
                target.PushLayer(&params, None::<&ID2D1Layer>);
            }
            *layer_depth += 1;
        }
    }

    pub fn pop_alpha_layer(&mut self) {
        if let Self::D2d {
            target,
            layer_depth,
            ..
        } = self
            && *layer_depth > 0
        {
            unsafe {
                target.PopLayer();
            }
            *layer_depth -= 1;
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn push_clip_scale_translate(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cx: f32,
        cy: f32,
        scale: f32,
        slide_dx: f32,
    ) {
        match self {
            Self::D2d {
                target,
                origin_x,
                origin_y,
                clip_depth,
                ..
            } => unsafe {
                let clip_mat = Matrix3x2::translation(*origin_x, *origin_y);
                target.SetTransform(&clip_mat);
                let clip = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + w.max(1.0),
                    bottom: y + h.max(1.0),
                };
                target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
                *clip_depth += 1;
                let s = scale.clamp(0.5, 1.5);
                let tx = *origin_x + cx * (1.0 - s) + slide_dx;
                let ty = *origin_y + cy * (1.0 - s);
                let mat = Matrix3x2 {
                    M11: s,
                    M12: 0.0,
                    M21: 0.0,
                    M22: s,
                    M31: tx,
                    M32: ty,
                };
                target.SetTransform(&mat);
            },
            Self::Gdi { dx, .. } => {
                *dx += slide_dx.round() as i32;
            }
        }
    }

    pub fn push_clip_translate(&mut self, x: f32, y: f32, w: f32, h: f32, slide_dx: f32) {
        self.push_clip_scale_translate(x, y, w, h, 0.0, 0.0, 1.0, slide_dx);
    }

    pub fn pop_clip_translate(&mut self, prev_slide_dx: f32) {
        match self {
            Self::D2d {
                target,
                origin_x,
                origin_y,
                clip_depth,
                ..
            } => unsafe {
                let mat = Matrix3x2::translation(*origin_x, *origin_y);
                target.SetTransform(&mat);
                if *clip_depth > 0 {
                    target.PopAxisAlignedClip();
                    *clip_depth -= 1;
                }
            },
            Self::Gdi { dx, .. } => {
                *dx -= prev_slide_dx.round() as i32;
            }
        }
    }

    pub fn draw_island_chrome(&mut self, spec: ChromeSpec) {
        if spec.body_w <= 0.0 || spec.body_h <= 0.0 {
            return;
        }
        let (prev_x, prev_y) = match self {
            Self::D2d {
                origin_x, origin_y, ..
            } => (*origin_x, *origin_y),
            Self::Gdi { dx, dy, .. } => (*dx as f32, *dy as f32),
        };
        self.set_origin(0.0, 0.0);

        if spec.clip_top_shadow
            && let Self::D2d { target, .. } = self
        {
            unsafe {
                let clip = D2D_RECT_F {
                    left: 0.0,
                    top: spec.body_y,
                    right: spec.body_x + spec.body_w + 24.0,
                    bottom: spec.body_y + spec.body_h + 24.0,
                };
                target.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_PER_PRIMITIVE);
            }
        }

        // Multi-ring soft ambient shadow halo outside the island body
        for (spread, y_off, alpha) in [
            (7.0_f32, 4.0_f32, 0.08_f32),
            (4.5, 2.5, 0.14),
            (2.2, 1.2, 0.22),
        ] {
            self.fill_rounded_rect_f(
                spec.body_x - spread,
                spec.body_y - spread * 0.4 + y_off,
                spec.body_w + spread * 2.0,
                spec.body_h + spread * 1.4,
                spec.radius + spread * 0.7,
                0x000000,
                alpha,
            );
        }

        // Rich vertical gradient body
        self.fill_rounded_gradient_v(GradientRoundedSpec {
            x: spec.body_x,
            y: spec.body_y,
            width: spec.body_w,
            height: spec.body_h,
            radius: spec.radius,
            top_rgb: spec.top_rgb,
            top_alpha: spec.glass_alpha,
            bottom_rgb: spec.bottom_rgb,
            bottom_alpha: (spec.glass_alpha + 0.04).min(0.98),
        });

        // Subtle ambient accent glow wash strictly inside the rounded body silhouette
        self.fill_radial_glow_in_rounded(
            RadialGlowSpec {
                cx: spec.body_x + spec.body_w * 0.18,
                cy: spec.body_y + 18.0,
                rx: spec.body_w * 0.55,
                ry: spec.body_h * 0.75,
                rgb: spec.accent_rgb,
                center_alpha: if spec.light_theme { 0.10 } else { 0.16 },
            },
            RoundedBounds {
                x: spec.body_x,
                y: spec.body_y,
                width: spec.body_w,
                height: spec.body_h,
                radius: spec.radius,
            },
        );

        // Crisp translucent outer rim stroke
        self.draw_rounded_rect_f(
            spec.body_x,
            spec.body_y,
            spec.body_w,
            spec.body_h,
            spec.radius,
            1.0,
            spec.border_rgb,
            if spec.light_theme { 0.55 } else { 0.75 },
        );

        // Top catchlight highlight line for glass edge specular sheen
        if !spec.clip_top_shadow && spec.body_w > 60.0 {
            let inset = (spec.radius * 0.65).max(16.0).min(spec.body_w * 0.3);
            self.draw_line_alpha(
                spec.body_x + inset,
                spec.body_y + 1.0,
                spec.body_x + spec.body_w - inset,
                spec.body_y + 1.0,
                1.0,
                0xFFFFFF,
                if spec.light_theme { 0.60 } else { 0.22 },
            );
        }

        if spec.clip_top_shadow
            && let Self::D2d { target, .. } = self
        {
            unsafe {
                target.PopAxisAlignedClip();
            }
        }

        self.set_origin(prev_x, prev_y);
    }

    pub fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, rgb: u32) {
        self.fill_rect_alpha(x as f32, y as f32, width as f32, height as f32, rgb, 1.0);
    }

    pub fn fill_rect_alpha(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if width <= 0.0 || height <= 0.0 || alpha <= 0.0 {
            return;
        }
        match self {
            Self::D2d {
                target,
                solid_brush,
                ..
            } => unsafe {
                let color = color_f_alpha(rgb, alpha);
                solid_brush.SetColor(&color);
                let rect = D2D_RECT_F {
                    left: x,
                    top: y,
                    right: x + width,
                    bottom: y + height,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.FillRectangle(&rect, &brush_base);
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ix = x.round() as i32 + *dx;
                let iy = y.round() as i32 + *dy;
                let rect = RECT {
                    left: scale_for_dpi(ix, *dpi),
                    top: scale_for_dpi(iy, *dpi),
                    right: scale_for_dpi(ix + width.round() as i32, *dpi),
                    bottom: scale_for_dpi(iy + height.round() as i32, *dpi),
                };
                let brush = CreateSolidBrush(colorref(rgb));
                let _ = FillRect(*dc, &rect, brush);
                let _ = DeleteObject(brush);
            },
        }
    }

    pub fn fill_rounded_rect(
        &mut self,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        radius: f32,
        rgb: u32,
    ) {
        self.fill_rounded_rect_f(
            x as f32,
            y as f32,
            width as f32,
            height as f32,
            radius,
            rgb,
            1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn fill_rounded_rect_f(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if width <= 0.0 || height <= 0.0 || alpha <= 0.0 {
            return;
        }
        let r = radius.min(width * 0.5).min(height * 0.5).max(0.0);
        match self {
            Self::D2d {
                target,
                solid_brush,
                ..
            } => unsafe {
                let color = color_f_alpha(rgb, alpha);
                solid_brush.SetColor(&color);
                let rounded = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x,
                        top: y,
                        right: x + width,
                        bottom: y + height,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.FillRoundedRectangle(&rounded, &brush_base);
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ix = x.round() as i32 + *dx;
                let iy = y.round() as i32 + *dy;
                let r_px = scale_for_dpi((r * 2.0).round() as i32, *dpi);
                let region = CreateRoundRectRgn(
                    scale_for_dpi(ix, *dpi),
                    scale_for_dpi(iy, *dpi),
                    scale_for_dpi(ix + width.round() as i32, *dpi),
                    scale_for_dpi(iy + height.round() as i32, *dpi),
                    r_px,
                    r_px,
                );
                let brush = CreateSolidBrush(colorref(rgb));
                let _ = FillRgn(*dc, region, brush);
                let _ = DeleteObject(brush);
                let _ = DeleteObject(region);
            },
        }
    }

    pub fn fill_rounded_gradient_v(&mut self, spec: GradientRoundedSpec) {
        if spec.width <= 0.0 || spec.height <= 0.0 {
            return;
        }
        let r = spec
            .radius
            .min(spec.width * 0.5)
            .min(spec.height * 0.5)
            .max(0.0);
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color_f_alpha(spec.top_rgb, spec.top_alpha),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color_f_alpha(spec.bottom_rgb, spec.bottom_alpha),
                    },
                ];
                if let Ok(stop_collection) = target.CreateGradientStopCollection(
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    let props = D2D1_LINEAR_GRADIENT_BRUSH_PROPERTIES {
                        startPoint: D2D_POINT_2F {
                            x: spec.x,
                            y: spec.y,
                        },
                        endPoint: D2D_POINT_2F {
                            x: spec.x,
                            y: spec.y + spec.height,
                        },
                    };
                    if let Ok(brush) =
                        target.CreateLinearGradientBrush(&props, None, &stop_collection)
                    {
                        let rounded = D2D1_ROUNDED_RECT {
                            rect: D2D_RECT_F {
                                left: spec.x,
                                top: spec.y,
                                right: spec.x + spec.width,
                                bottom: spec.y + spec.height,
                            },
                            radiusX: r,
                            radiusY: r,
                        };
                        let brush_base: ID2D1Brush = brush.cast().unwrap();
                        target.FillRoundedRectangle(&rounded, &brush_base);
                    }
                }
            },
            Self::Gdi { .. } => {
                self.fill_rounded_rect_f(
                    spec.x,
                    spec.y,
                    spec.width,
                    spec.height,
                    r,
                    spec.bottom_rgb,
                    spec.bottom_alpha,
                );
            }
        }
    }

    pub fn fill_radial_glow(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        rgb: u32,
        center_alpha: f32,
    ) {
        self.fill_radial_glow_impl(
            RadialGlowSpec {
                cx,
                cy,
                rx,
                ry,
                rgb,
                center_alpha,
            },
            None,
        );
    }

    pub fn fill_radial_glow_in_rounded(&mut self, glow: RadialGlowSpec, clip: RoundedBounds) {
        self.fill_radial_glow_impl(glow, Some(clip));
    }

    fn fill_radial_glow_impl(&mut self, glow: RadialGlowSpec, clip: Option<RoundedBounds>) {
        if glow.rx <= 0.0 || glow.ry <= 0.0 || glow.center_alpha <= 0.0 {
            return;
        }
        if let Self::D2d { target, .. } = self {
            unsafe {
                let target = *target;
                let stops = [
                    D2D1_GRADIENT_STOP {
                        position: 0.0,
                        color: color_f_alpha(glow.rgb, glow.center_alpha),
                    },
                    D2D1_GRADIENT_STOP {
                        position: 1.0,
                        color: color_f_alpha(glow.rgb, 0.0),
                    },
                ];
                if let Ok(stop_collection) = target.CreateGradientStopCollection(
                    &stops,
                    D2D1_GAMMA_2_2,
                    D2D1_EXTEND_MODE_CLAMP,
                ) {
                    let props = D2D1_RADIAL_GRADIENT_BRUSH_PROPERTIES {
                        center: D2D_POINT_2F {
                            x: glow.cx,
                            y: glow.cy,
                        },
                        gradientOriginOffset: D2D_POINT_2F { x: 0.0, y: 0.0 },
                        radiusX: glow.rx,
                        radiusY: glow.ry,
                    };
                    if let Ok(brush) =
                        target.CreateRadialGradientBrush(&props, None, &stop_collection)
                    {
                        let brush_base: ID2D1Brush = brush.cast().unwrap();
                        if let Some(bounds) = clip {
                            let rounded = D2D1_ROUNDED_RECT {
                                rect: D2D_RECT_F {
                                    left: bounds.x,
                                    top: bounds.y,
                                    right: bounds.x + bounds.width,
                                    bottom: bounds.y + bounds.height,
                                },
                                radiusX: bounds
                                    .radius
                                    .min(bounds.width * 0.5)
                                    .min(bounds.height * 0.5),
                                radiusY: bounds
                                    .radius
                                    .min(bounds.width * 0.5)
                                    .min(bounds.height * 0.5),
                            };
                            target.FillRoundedRectangle(&rounded, &brush_base);
                        } else {
                            let ellipse = D2D1_ELLIPSE {
                                point: D2D_POINT_2F {
                                    x: glow.cx,
                                    y: glow.cy,
                                },
                                radiusX: glow.rx,
                                radiusY: glow.ry,
                            };
                            target.FillEllipse(&ellipse, &brush_base);
                        }
                    }
                }
            }
        }
    }

    pub fn draw_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        max_width: i32,
        rgb: u32,
        title_style: bool,
    ) {
        let units = text.encode_utf16().collect::<Vec<_>>();
        match self {
            Self::D2d {
                target,
                solid_brush,
                fonts,
                ..
            } => unsafe {
                let color = color_f(rgb);
                solid_brush.SetColor(&color);
                let rect = D2D_RECT_F {
                    left: x as f32,
                    top: y as f32,
                    right: (x + max_width.max(40)) as f32,
                    bottom: (y + 24) as f32,
                };
                let fmt = if title_style {
                    &fonts.title_format
                } else {
                    &fonts.body_format
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawText(
                    &units,
                    fmt,
                    &rect,
                    &brush_base,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            },
            Self::Gdi {
                dc,
                dpi,
                body_font,
                title_font,
                dx,
                dy,
            } => unsafe {
                let font = if title_style { *title_font } else { *body_font };
                let prev = if !font.0.is_null() {
                    Some(SelectObject(*dc, font))
                } else {
                    None
                };
                let _ = SetTextColor(*dc, colorref(rgb));
                let _ = windows::Win32::Graphics::Gdi::TextOutW(
                    *dc,
                    scale_for_dpi(x + *dx, *dpi),
                    scale_for_dpi(y + *dy, *dpi),
                    &units,
                );
                if let Some(prev) = prev {
                    let _ = SelectObject(*dc, prev);
                }
            },
        }
    }

    pub fn draw_caption(&mut self, text: &str, x: i32, y: i32, width: i32, rgb: u32) {
        let units = text.encode_utf16().collect::<Vec<_>>();
        match self {
            Self::D2d {
                target,
                solid_brush,
                fonts,
                ..
            } => unsafe {
                let color = color_f(rgb);
                solid_brush.SetColor(&color);
                let rect = D2D_RECT_F {
                    left: x as f32,
                    top: y as f32,
                    right: (x + width.max(20)) as f32,
                    bottom: (y + 18) as f32,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawText(
                    &units,
                    &fonts.caption_format,
                    &rect,
                    &brush_base,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            },
            Self::Gdi { .. } => self.draw_text(text, x, y, width, rgb, false),
        }
    }

    pub fn draw_caption_centered(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        rgb: u32,
    ) {
        let units = text.encode_utf16().collect::<Vec<_>>();
        match self {
            Self::D2d {
                target,
                solid_brush,
                fonts,
                ..
            } => unsafe {
                let color = color_f(rgb);
                solid_brush.SetColor(&color);
                let rect = D2D_RECT_F {
                    left: x as f32,
                    top: y as f32,
                    right: (x + width) as f32,
                    bottom: (y + height) as f32,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawText(
                    &units,
                    &fonts.micro_format,
                    &rect,
                    &brush_base,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            },
            Self::Gdi { .. } => self.draw_centered_text(text, x, y, width, height, rgb),
        }
    }

    pub fn draw_centered_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        rgb: u32,
    ) {
        let units = text.encode_utf16().collect::<Vec<_>>();
        match self {
            Self::D2d {
                target,
                solid_brush,
                fonts,
                ..
            } => unsafe {
                let color = color_f(rgb);
                solid_brush.SetColor(&color);
                let rect = D2D_RECT_F {
                    left: x as f32,
                    top: y as f32,
                    right: (x + width) as f32,
                    bottom: (y + height) as f32,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawText(
                    &units,
                    &fonts.button_format,
                    &rect,
                    &brush_base,
                    D2D1_DRAW_TEXT_OPTIONS_CLIP,
                    DWRITE_MEASURING_MODE_NATURAL,
                );
            },
            Self::Gdi {
                dc,
                dpi,
                body_font,
                dx,
                dy,
                ..
            } => unsafe {
                let prev = if !body_font.0.is_null() {
                    Some(SelectObject(*dc, *body_font))
                } else {
                    None
                };
                let mut size = windows::Win32::Foundation::SIZE::default();
                let measured = GetTextExtentPoint32W(*dc, &units, &mut size).as_bool();
                let px_x = scale_for_dpi(x + *dx, *dpi);
                let px_y = scale_for_dpi(y + *dy, *dpi);
                let px_w = scale_for_dpi(width, *dpi);
                let px_h = scale_for_dpi(height, *dpi);
                let text_x = if measured {
                    px_x + (px_w - size.cx) / 2
                } else {
                    px_x + scale_for_dpi(6, *dpi)
                };
                let text_y = if measured {
                    px_y + (px_h - size.cy) / 2
                } else {
                    px_y + scale_for_dpi(4, *dpi)
                };
                let _ = SetTextColor(*dc, colorref(rgb));
                let _ = windows::Win32::Graphics::Gdi::TextOutW(*dc, text_x, text_y, &units);
                if let Some(prev) = prev {
                    let _ = SelectObject(*dc, prev);
                }
            },
        }
    }

    pub fn draw_bgra_thumbnail(&mut self, spec: ThumbnailSpec<'_>) {
        if spec.img_w == 0
            || spec.img_h == 0
            || spec.bgra_top_down.len() < (spec.img_w as usize * spec.img_h as usize * 4)
        {
            return;
        }
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let props = D2D1_BITMAP_PROPERTIES {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                };
                if let Ok(bitmap) = target.CreateBitmap(
                    D2D_SIZE_U {
                        width: spec.img_w,
                        height: spec.img_h,
                    },
                    Some(spec.bgra_top_down.as_ptr().cast()),
                    spec.img_w * 4,
                    &props,
                ) {
                    let dest = D2D_RECT_F {
                        left: spec.x as f32,
                        top: spec.y as f32,
                        right: (spec.x + spec.width) as f32,
                        bottom: (spec.y + spec.height) as f32,
                    };
                    target.DrawBitmap(
                        &bitmap,
                        Some(&dest),
                        1.0,
                        D2D1_BITMAP_INTERPOLATION_MODE_LINEAR,
                        None,
                    );
                }
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let bmi = BITMAPINFO {
                    bmiHeader: BITMAPINFOHEADER {
                        biSize: size_of::<BITMAPINFOHEADER>() as u32,
                        biWidth: spec.img_w as i32,
                        biHeight: -(spec.img_h as i32),
                        biPlanes: 1,
                        biBitCount: 32,
                        biCompression: BI_RGB.0,
                        ..Default::default()
                    },
                    ..Default::default()
                };
                let _ = SetStretchBltMode(*dc, windows::Win32::Graphics::Gdi::HALFTONE);
                let _ = StretchDIBits(
                    *dc,
                    scale_for_dpi(spec.x + *dx, *dpi),
                    scale_for_dpi(spec.y + *dy, *dpi),
                    scale_for_dpi(spec.width, *dpi),
                    scale_for_dpi(spec.height, *dpi),
                    0,
                    0,
                    spec.img_w as i32,
                    spec.img_h as i32,
                    Some(spec.bgra_top_down.as_ptr().cast()),
                    &bmi,
                    DIB_RGB_COLORS,
                    SRCCOPY,
                );
            },
        }
    }

    pub fn draw_rounded_rect(&mut self, spec: RectStrokeSpec) {
        self.draw_rounded_rect_f(
            spec.x as f32,
            spec.y as f32,
            spec.width as f32,
            spec.height as f32,
            spec.radius,
            spec.stroke_width,
            spec.rgb,
            1.0,
        );
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_rounded_rect_f(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if width <= 0.0 || height <= 0.0 || alpha <= 0.0 {
            return;
        }
        let r = radius.min(width * 0.5).min(height * 0.5).max(0.0);
        match self {
            Self::D2d {
                target,
                solid_brush,
                ..
            } => unsafe {
                let color = color_f_alpha(rgb, alpha);
                solid_brush.SetColor(&color);
                let inset = stroke_width * 0.5;
                let rounded = D2D1_ROUNDED_RECT {
                    rect: D2D_RECT_F {
                        left: x + inset,
                        top: y + inset,
                        right: x + width - inset,
                        bottom: y + height - inset,
                    },
                    radiusX: r,
                    radiusY: r,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawRoundedRectangle(
                    &rounded,
                    &brush_base,
                    stroke_width,
                    None::<&ID2D1StrokeStyle>,
                );
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ix = x.round() as i32 + *dx;
                let iy = y.round() as i32 + *dy;
                let r_px = scale_for_dpi((r * 2.0).round() as i32, *dpi);
                let stroke = scale_for_dpi(stroke_width.round() as i32, *dpi).max(1);
                let region = CreateRoundRectRgn(
                    scale_for_dpi(ix, *dpi),
                    scale_for_dpi(iy, *dpi),
                    scale_for_dpi(ix + width.round() as i32, *dpi),
                    scale_for_dpi(iy + height.round() as i32, *dpi),
                    r_px,
                    r_px,
                );
                let brush = CreateSolidBrush(colorref(rgb));
                let _ = FrameRgn(*dc, region, brush, stroke, stroke);
                let _ = DeleteObject(brush);
                let _ = DeleteObject(region);
            },
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32) {
        self.fill_circle_alpha(cx, cy, radius, rgb, 1.0);
    }

    pub fn fill_circle_alpha(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32, alpha: f32) {
        if radius <= 0.0 || alpha <= 0.0 {
            return;
        }
        match self {
            Self::D2d {
                target,
                solid_brush,
                ..
            } => unsafe {
                let color = color_f_alpha(rgb, alpha);
                solid_brush.SetColor(&color);
                let ellipse = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.FillEllipse(&ellipse, &brush_base);
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ox = *dx as f32;
                let oy = *dy as f32;
                let brush = CreateSolidBrush(colorref(rgb));
                let pen = CreatePen(PS_SOLID, 1, colorref(rgb));
                let old_b = SelectObject(*dc, brush);
                let old_p = SelectObject(*dc, pen);
                let _ = Ellipse(
                    *dc,
                    scale_for_dpi((cx + ox - radius).round() as i32, *dpi),
                    scale_for_dpi((cy + oy - radius).round() as i32, *dpi),
                    scale_for_dpi((cx + ox + radius).round() as i32, *dpi),
                    scale_for_dpi((cy + oy + radius).round() as i32, *dpi),
                );
                let _ = SelectObject(*dc, old_p);
                let _ = SelectObject(*dc, old_b);
                let _ = DeleteObject(pen);
                let _ = DeleteObject(brush);
            },
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn draw_line_alpha(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if alpha <= 0.0 {
            return;
        }
        match self {
            Self::D2d {
                target,
                solid_brush,
                ..
            } => unsafe {
                let color = color_f_alpha(rgb, alpha);
                solid_brush.SetColor(&color);
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawLine(
                    D2D_POINT_2F { x: x1, y: y1 },
                    D2D_POINT_2F { x: x2, y: y2 },
                    &brush_base,
                    stroke_width.max(1.0),
                    None::<&ID2D1StrokeStyle>,
                );
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ox = *dx as f32;
                let oy = *dy as f32;
                let stroke = scale_for_dpi(stroke_width.round() as i32, *dpi).max(1);
                let pen = CreatePen(PS_SOLID, stroke, colorref(rgb));
                let old_p = SelectObject(*dc, pen);
                let _ = MoveToEx(
                    *dc,
                    scale_for_dpi((x1 + ox).round() as i32, *dpi),
                    scale_for_dpi((y1 + oy).round() as i32, *dpi),
                    None,
                );
                let _ = LineTo(
                    *dc,
                    scale_for_dpi((x2 + ox).round() as i32, *dpi),
                    scale_for_dpi((y2 + oy).round() as i32, *dpi),
                );
                let _ = SelectObject(*dc, old_p);
                let _ = DeleteObject(pen);
            },
        }
    }

    pub fn draw_circle(&mut self, cx: f32, cy: f32, radius: f32, stroke_width: f32, rgb: u32) {
        self.draw_circle_alpha(cx, cy, radius, stroke_width, rgb, 1.0);
    }

    pub fn draw_circle_alpha(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if radius <= 0.0 || alpha <= 0.0 {
            return;
        }
        match self {
            Self::D2d {
                target,
                solid_brush,
                ..
            } => unsafe {
                let color = color_f_alpha(rgb, alpha);
                solid_brush.SetColor(&color);
                let ellipse = D2D1_ELLIPSE {
                    point: D2D_POINT_2F { x: cx, y: cy },
                    radiusX: radius,
                    radiusY: radius,
                };
                let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                target.DrawEllipse(
                    &ellipse,
                    &brush_base,
                    stroke_width,
                    None::<&ID2D1StrokeStyle>,
                );
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ox = *dx as f32;
                let oy = *dy as f32;
                let stroke = scale_for_dpi(stroke_width.round() as i32, *dpi).max(1);
                let pen = CreatePen(PS_SOLID, stroke, colorref(rgb));
                let null_brush = GetStockObject(NULL_BRUSH);
                let old_b = SelectObject(*dc, null_brush);
                let old_p = SelectObject(*dc, pen);
                let _ = Ellipse(
                    *dc,
                    scale_for_dpi((cx + ox - radius).round() as i32, *dpi),
                    scale_for_dpi((cy + oy - radius).round() as i32, *dpi),
                    scale_for_dpi((cx + ox + radius).round() as i32, *dpi),
                    scale_for_dpi((cy + oy + radius).round() as i32, *dpi),
                );
                let _ = SelectObject(*dc, old_p);
                let _ = SelectObject(*dc, old_b);
                let _ = DeleteObject(pen);
            },
        }
    }

    pub fn fill_triangle(&mut self, pts: [(f32, f32); 3], rgb: u32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        match self {
            Self::D2d {
                factory,
                target,
                solid_brush,
                ..
            } => unsafe {
                if let Ok(geom) = factory.CreatePathGeometry()
                    && let Ok(sink) = geom.Open()
                {
                    sink.BeginFigure(
                        D2D_POINT_2F {
                            x: pts[0].0,
                            y: pts[0].1,
                        },
                        D2D1_FIGURE_BEGIN_FILLED,
                    );
                    sink.AddLines(&[
                        D2D_POINT_2F {
                            x: pts[1].0,
                            y: pts[1].1,
                        },
                        D2D_POINT_2F {
                            x: pts[2].0,
                            y: pts[2].1,
                        },
                    ]);
                    sink.EndFigure(D2D1_FIGURE_END_CLOSED);
                    if sink.Close().is_ok() {
                        solid_brush.SetColor(&color_f_alpha(rgb, alpha));
                        let g: ID2D1Geometry = geom.cast().unwrap();
                        let b: ID2D1Brush = solid_brush.cast().unwrap();
                        target.FillGeometry(&g, &b, None);
                    }
                }
            },
            Self::Gdi {
                dc, dpi, dx, dy, ..
            } => unsafe {
                let ox = *dx as f32;
                let oy = *dy as f32;
                let brush = CreateSolidBrush(colorref(rgb));
                let pen = CreatePen(PS_SOLID, 1, colorref(rgb));
                let old_b = SelectObject(*dc, brush);
                let old_p = SelectObject(*dc, pen);
                let poly = [
                    POINT {
                        x: scale_for_dpi((pts[0].0 + ox).round() as i32, *dpi),
                        y: scale_for_dpi((pts[0].1 + oy).round() as i32, *dpi),
                    },
                    POINT {
                        x: scale_for_dpi((pts[1].0 + ox).round() as i32, *dpi),
                        y: scale_for_dpi((pts[1].1 + oy).round() as i32, *dpi),
                    },
                    POINT {
                        x: scale_for_dpi((pts[2].0 + ox).round() as i32, *dpi),
                        y: scale_for_dpi((pts[2].1 + oy).round() as i32, *dpi),
                    },
                ];
                let _ = Polygon(*dc, &poly);
                let _ = SelectObject(*dc, old_p);
                let _ = SelectObject(*dc, old_b);
                let _ = DeleteObject(pen);
                let _ = DeleteObject(brush);
            },
        }
    }

    pub fn draw_icon(
        &mut self,
        icon: VectorIcon,
        cx: f32,
        cy: f32,
        size: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if let Some(glyph) = fluent_glyph_for(icon)
            && let Self::D2d {
                target,
                solid_brush,
                fonts,
                ..
            } = self
        {
            let fmt = if size <= 13.2 {
                fonts.fluent_sm.as_ref()
            } else if size <= 16.2 {
                fonts.fluent_md.as_ref()
            } else if size <= 19.5 {
                fonts.fluent_lg.as_ref()
            } else {
                fonts.fluent_xl.as_ref()
            };
            if let Some(fmt) = fmt {
                unsafe {
                    solid_brush.SetColor(&color_f_alpha(rgb, alpha));
                    let box_r = (size * 1.15).max(14.0);
                    let rect = D2D_RECT_F {
                        left: cx - box_r,
                        top: cy - box_r,
                        right: cx + box_r,
                        bottom: cy + box_r,
                    };
                    let brush_base: ID2D1Brush = solid_brush.cast().unwrap();
                    let units = [glyph];
                    target.DrawText(
                        &units,
                        fmt,
                        &rect,
                        &brush_base,
                        D2D1_DRAW_TEXT_OPTIONS_NONE,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
                return;
            }
        }
        let r = size * 0.5;
        let s = (size * 0.088).clamp(1.25, 1.85);
        match icon {
            VectorIcon::Play => {
                self.fill_triangle(
                    [
                        (cx - r * 0.45, cy - r * 0.65),
                        (cx + r * 0.65, cy),
                        (cx - r * 0.45, cy + r * 0.65),
                    ],
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Pause => {
                let bw = (size * 0.22).max(2.0);
                let bh = size * 0.68;
                let gap = (size * 0.14).max(1.5);
                self.fill_rounded_rect_f(cx - gap - bw, cy - bh * 0.5, bw, bh, 1.5, rgb, alpha);
                self.fill_rounded_rect_f(cx + gap, cy - bh * 0.5, bw, bh, 1.5, rgb, alpha);
            }
            VectorIcon::Prev => {
                let bar_w = (size * 0.16).max(2.0);
                self.fill_rounded_rect_f(
                    cx - r * 0.68,
                    cy - r * 0.55,
                    bar_w,
                    r * 1.1,
                    1.0,
                    rgb,
                    alpha,
                );
                self.fill_triangle(
                    [
                        (cx + r * 0.58, cy - r * 0.55),
                        (cx - r * 0.34, cy),
                        (cx + r * 0.58, cy + r * 0.55),
                    ],
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Next => {
                let bar_w = (size * 0.16).max(2.0);
                self.fill_rounded_rect_f(
                    cx + r * 0.68 - bar_w,
                    cy - r * 0.55,
                    bar_w,
                    r * 1.1,
                    1.0,
                    rgb,
                    alpha,
                );
                self.fill_triangle(
                    [
                        (cx - r * 0.58, cy - r * 0.55),
                        (cx + r * 0.34, cy),
                        (cx - r * 0.58, cy + r * 0.55),
                    ],
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Pin => {
                self.draw_circle_alpha(cx, cy - r * 0.25, r * 0.4, s, rgb, alpha);
                self.draw_line_alpha(cx, cy + r * 0.15, cx, cy + r * 0.75, s, rgb, alpha);
            }
            VectorIcon::Hide => {
                self.draw_line_alpha(
                    cx - r * 0.55,
                    cy + r * 0.25,
                    cx,
                    cy - r * 0.35,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx,
                    cy - r * 0.35,
                    cx + r * 0.55,
                    cy + r * 0.25,
                    s * 1.1,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Close => {
                self.draw_line_alpha(
                    cx - r * 0.5,
                    cy - r * 0.5,
                    cx + r * 0.5,
                    cy + r * 0.5,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.5,
                    cy - r * 0.5,
                    cx - r * 0.5,
                    cy + r * 0.5,
                    s * 1.1,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Palette | VectorIcon::TabStyle => {
                // Crisp artist palette ring + 4 balanced color swatch nodes + inner thumb ring
                self.draw_circle_alpha(cx, cy, r * 0.72, s, rgb, alpha);
                self.fill_circle_alpha(cx - r * 0.34, cy - r * 0.10, r * 0.13, rgb, alpha);
                self.fill_circle_alpha(cx - r * 0.14, cy - r * 0.38, r * 0.13, rgb, alpha);
                self.fill_circle_alpha(cx + r * 0.20, cy - r * 0.36, r * 0.13, rgb, alpha);
                self.fill_circle_alpha(cx + r * 0.36, cy - r * 0.06, r * 0.13, rgb, alpha);
                self.draw_circle_alpha(cx + r * 0.18, cy + r * 0.28, r * 0.15, s, rgb, alpha);
            }
            VectorIcon::Resize => {
                self.draw_line_alpha(
                    cx - r * 0.5,
                    cy + r * 0.5,
                    cx + r * 0.5,
                    cy - r * 0.5,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.05,
                    cy - r * 0.5,
                    cx + r * 0.5,
                    cy - r * 0.5,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.5,
                    cy - r * 0.5,
                    cx + r * 0.5,
                    cy - r * 0.05,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::ModeClock => {
                self.draw_circle_alpha(cx, cy, r * 0.65, s, rgb, alpha);
                self.draw_line_alpha(cx, cy, cx, cy - r * 0.35, s, rgb, alpha);
                self.draw_line_alpha(cx, cy, cx + r * 0.3, cy + r * 0.12, s, rgb, alpha);
            }
            VectorIcon::ModeNet => {
                self.draw_line_alpha(
                    cx - r * 0.28,
                    cy + r * 0.4,
                    cx - r * 0.28,
                    cy - r * 0.45,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.28,
                    cy - r * 0.4,
                    cx + r * 0.28,
                    cy + r * 0.45,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_circle_alpha(cx - r * 0.28, cy - r * 0.45, r * 0.16, rgb, alpha);
                self.fill_circle_alpha(cx + r * 0.28, cy + r * 0.45, r * 0.16, rgb, alpha);
            }
            VectorIcon::ModeCpu => {
                self.draw_rounded_rect_f(
                    cx - r * 0.48,
                    cy - r * 0.48,
                    r * 0.96,
                    r * 0.96,
                    2.0,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_rounded_rect_f(
                    cx - r * 0.22,
                    cy - r * 0.22,
                    r * 0.44,
                    r * 0.44,
                    1.0,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::ModeWeather => {
                self.draw_circle_alpha(cx - r * 0.18, cy - r * 0.22, r * 0.32, s, rgb, alpha);
                self.fill_rounded_rect_f(
                    cx - r * 0.45,
                    cy,
                    r * 1.05,
                    r * 0.44,
                    r * 0.22,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::ModeBattery => {
                self.draw_rounded_rect_f(
                    cx - r * 0.65,
                    cy - r * 0.38,
                    r * 1.18,
                    r * 0.76,
                    2.0,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_rounded_rect_f(
                    cx - r * 0.48,
                    cy - r * 0.2,
                    r * 0.72,
                    r * 0.4,
                    1.0,
                    rgb,
                    alpha,
                );
                self.fill_rounded_rect_f(
                    cx + r * 0.56,
                    cy - r * 0.16,
                    r * 0.15,
                    r * 0.32,
                    1.0,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::VolDown | VectorIcon::Minus => {
                self.draw_line_alpha(cx - r * 0.5, cy, cx + r * 0.5, cy, s * 1.2, rgb, alpha);
            }
            VectorIcon::VolUp | VectorIcon::Plus => {
                self.draw_line_alpha(cx - r * 0.5, cy, cx + r * 0.5, cy, s * 1.2, rgb, alpha);
                self.draw_line_alpha(cx, cy - r * 0.5, cx, cy + r * 0.5, s * 1.2, rgb, alpha);
            }
            VectorIcon::VolMute => {
                self.fill_triangle(
                    [
                        (cx - r * 0.6, cy - r * 0.25),
                        (cx - r * 0.02, cy - r * 0.55),
                        (cx - r * 0.02, cy + r * 0.55),
                    ],
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.22,
                    cy - r * 0.28,
                    cx + r * 0.62,
                    cy + r * 0.28,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.62,
                    cy - r * 0.28,
                    cx + r * 0.22,
                    cy + r * 0.28,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Mic => {
                self.fill_rounded_rect_f(
                    cx - r * 0.22,
                    cy - r * 0.58,
                    r * 0.44,
                    r * 0.72,
                    r * 0.22,
                    rgb,
                    alpha,
                );
                self.draw_circle_alpha(cx, cy - r * 0.06, r * 0.46, s, rgb, alpha);
                self.draw_line_alpha(cx, cy + r * 0.4, cx, cy + r * 0.72, s, rgb, alpha);
            }
            VectorIcon::MicOff => {
                self.fill_rounded_rect_f(
                    cx - r * 0.22,
                    cy - r * 0.58,
                    r * 0.44,
                    r * 0.72,
                    r * 0.22,
                    rgb,
                    alpha * 0.75,
                );
                self.draw_line_alpha(cx, cy + r * 0.36, cx, cy + r * 0.72, s, rgb, alpha * 0.75);
                self.draw_line_alpha(
                    cx - r * 0.58,
                    cy - r * 0.52,
                    cx + r * 0.58,
                    cy + r * 0.52,
                    s * 1.25,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::BrightDown => {
                self.draw_circle_alpha(cx, cy, r * 0.34, s * 1.05, rgb, alpha);
                self.fill_circle_alpha(cx, cy - r * 0.64, r * 0.08, rgb, alpha * 0.7);
                self.fill_circle_alpha(cx, cy + r * 0.64, r * 0.08, rgb, alpha * 0.7);
                self.fill_circle_alpha(cx - r * 0.64, cy, r * 0.08, rgb, alpha * 0.7);
                self.fill_circle_alpha(cx + r * 0.64, cy, r * 0.08, rgb, alpha * 0.7);
            }
            VectorIcon::BrightUp => {
                self.fill_circle_alpha(cx, cy, r * 0.32, rgb, alpha);
                for i in 0..8 {
                    let angle = i as f32 * std::f32::consts::FRAC_PI_4;
                    let dx = angle.cos();
                    let dy = angle.sin();
                    self.draw_line_alpha(
                        cx + dx * r * 0.48,
                        cy + dy * r * 0.48,
                        cx + dx * r * 0.78,
                        cy + dy * r * 0.78,
                        s * 1.1,
                        rgb,
                        alpha,
                    );
                }
            }
            VectorIcon::Wifi => {
                self.fill_circle_alpha(cx, cy + r * 0.42, r * 0.16, rgb, alpha);
                self.draw_line_alpha(
                    cx - r * 0.36,
                    cy + r * 0.08,
                    cx,
                    cy - r * 0.15,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx,
                    cy - r * 0.15,
                    cx + r * 0.36,
                    cy + r * 0.08,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.62,
                    cy - r * 0.22,
                    cx,
                    cy - r * 0.52,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx,
                    cy - r * 0.52,
                    cx + r * 0.62,
                    cy - r * 0.22,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Bluetooth => {
                self.draw_line_alpha(cx, cy - r * 0.62, cx, cy + r * 0.62, s, rgb, alpha);
                self.draw_line_alpha(
                    cx,
                    cy - r * 0.62,
                    cx + r * 0.42,
                    cy - r * 0.22,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.42,
                    cy - r * 0.22,
                    cx - r * 0.38,
                    cy + r * 0.32,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx,
                    cy + r * 0.62,
                    cx + r * 0.42,
                    cy + r * 0.22,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.42,
                    cy + r * 0.22,
                    cx - r * 0.38,
                    cy - r * 0.32,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::NightTint => {
                // Crisp crescent moon fallback
                self.draw_circle_alpha(cx, cy, r * 0.52, s * 1.05, rgb, alpha);
                self.fill_circle_alpha(cx + r * 0.24, cy - r * 0.24, r * 0.36, 0x090C14, alpha);
            }
            VectorIcon::LockScreen => {
                // Shackle arch + rounded lock body + center keyhole
                self.draw_rounded_rect_f(
                    cx - r * 0.34,
                    cy - r * 0.68,
                    r * 0.68,
                    r * 0.64,
                    r * 0.34,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_rounded_rect_f(
                    cx - r * 0.54,
                    cy - r * 0.12,
                    r * 1.08,
                    r * 0.78,
                    2.6,
                    rgb,
                    alpha,
                );
                self.fill_circle_alpha(cx, cy + r * 0.25, r * 0.14, 0x090C14, alpha * 0.92);
            }
            VectorIcon::OcrScan => {
                // Four viewfinder corners + two horizontal text scan bars
                let b = r * 0.64;
                let arm = r * 0.30;
                self.draw_line_alpha(cx - b, cy - b, cx - b + arm, cy - b, s, rgb, alpha);
                self.draw_line_alpha(cx - b, cy - b, cx - b, cy - b + arm, s, rgb, alpha);
                self.draw_line_alpha(cx + b - arm, cy - b, cx + b, cy - b, s, rgb, alpha);
                self.draw_line_alpha(cx + b, cy - b, cx + b, cy - b + arm, s, rgb, alpha);
                self.draw_line_alpha(cx - b, cy + b, cx - b + arm, cy + b, s, rgb, alpha);
                self.draw_line_alpha(cx - b, cy + b - arm, cx - b, cy + b, s, rgb, alpha);
                self.draw_line_alpha(cx + b - arm, cy + b, cx + b, cy + b, s, rgb, alpha);
                self.draw_line_alpha(cx + b, cy + b - arm, cx + b, cy + b, s, rgb, alpha);
                self.draw_line_alpha(
                    cx - r * 0.36,
                    cy - r * 0.14,
                    cx + r * 0.36,
                    cy - r * 0.14,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.36,
                    cy + r * 0.20,
                    cx + r * 0.18,
                    cy + r * 0.20,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Search => {
                self.draw_circle_alpha(cx - r * 0.12, cy - r * 0.12, r * 0.42, s, rgb, alpha);
                self.draw_line_alpha(
                    cx + r * 0.18,
                    cy + r * 0.18,
                    cx + r * 0.58,
                    cy + r * 0.58,
                    s * 1.1,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Trash => {
                self.draw_line_alpha(
                    cx - r * 0.24,
                    cy - r * 0.56,
                    cx + r * 0.24,
                    cy - r * 0.56,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.58,
                    cy - r * 0.36,
                    cx + r * 0.58,
                    cy - r * 0.36,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_rounded_rect_f(
                    cx - r * 0.42,
                    cy - r * 0.34,
                    r * 0.84,
                    r * 0.94,
                    2.0,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.16,
                    cy - r * 0.12,
                    cx - r * 0.16,
                    cy + r * 0.38,
                    s * 0.9,
                    rgb,
                    alpha * 0.85,
                );
                self.draw_line_alpha(
                    cx + r * 0.16,
                    cy - r * 0.12,
                    cx + r * 0.16,
                    cy + r * 0.38,
                    s * 0.9,
                    rgb,
                    alpha * 0.85,
                );
            }
            VectorIcon::Copy => {
                // Crisp overlapping double-document icon (clean L-bracket back sheet + front sheet)
                self.draw_line_alpha(
                    cx - r * 0.56,
                    cy - r * 0.56,
                    cx + r * 0.22,
                    cy - r * 0.56,
                    s * 0.95,
                    rgb,
                    alpha * 0.92,
                );
                self.draw_line_alpha(
                    cx - r * 0.56,
                    cy - r * 0.56,
                    cx - r * 0.56,
                    cy + r * 0.24,
                    s * 0.95,
                    rgb,
                    alpha * 0.92,
                );
                self.fill_rounded_rect_f(
                    cx - r * 0.20,
                    cy - r * 0.20,
                    r * 0.78,
                    r * 0.80,
                    1.2,
                    rgb,
                    alpha * 0.16,
                );
                self.draw_rounded_rect_f(
                    cx - r * 0.20,
                    cy - r * 0.20,
                    r * 0.78,
                    r * 0.80,
                    1.2,
                    s * 0.95,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::PinSmall => {
                self.draw_circle_alpha(cx, cy - r * 0.2, r * 0.32, s, rgb, alpha);
                self.draw_line_alpha(cx, cy + r * 0.12, cx, cy + r * 0.65, s, rgb, alpha);
            }
            VectorIcon::ImageIcon | VectorIcon::CameraShot => {
                self.draw_rounded_rect_f(
                    cx - r * 0.6,
                    cy - r * 0.45,
                    r * 1.2,
                    r * 0.9,
                    2.0,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_circle_alpha(cx - r * 0.2, cy - r * 0.12, r * 0.15, rgb, alpha);
            }
            VectorIcon::Reset | VectorIcon::Refresh => {
                self.draw_circle_alpha(cx, cy, r * 0.56, s, rgb, alpha);
                self.fill_circle_alpha(cx + r * 0.5, cy - r * 0.2, r * 0.16, rgb, alpha);
            }
            VectorIcon::LapFlag => {
                self.draw_line_alpha(
                    cx - r * 0.35,
                    cy - r * 0.55,
                    cx - r * 0.35,
                    cy + r * 0.58,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_triangle(
                    [
                        (cx - r * 0.35, cy - r * 0.55),
                        (cx + r * 0.5, cy - r * 0.25),
                        (cx - r * 0.35, cy + r * 0.05),
                    ],
                    rgb,
                    alpha,
                );
            }
            VectorIcon::PowerExit => {
                self.draw_circle_alpha(cx, cy + r * 0.08, r * 0.54, s, rgb, alpha);
                self.draw_line_alpha(cx, cy - r * 0.62, cx, cy + r * 0.05, s * 1.1, rgb, alpha);
            }
            VectorIcon::Startup => {
                self.draw_line_alpha(cx, cy + r * 0.52, cx, cy - r * 0.52, s * 1.1, rgb, alpha);
                self.draw_line_alpha(
                    cx - r * 0.38,
                    cy - r * 0.15,
                    cx,
                    cy - r * 0.55,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.38,
                    cy - r * 0.15,
                    cx,
                    cy - r * 0.55,
                    s * 1.1,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::QrCode => {
                self.draw_rounded_rect_f(
                    cx - r * 0.55,
                    cy - r * 0.55,
                    r * 0.45,
                    r * 0.45,
                    1.0,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_rounded_rect_f(
                    cx + r * 0.1,
                    cy - r * 0.55,
                    r * 0.45,
                    r * 0.45,
                    1.0,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_rounded_rect_f(
                    cx - r * 0.55,
                    cy + r * 0.1,
                    r * 0.45,
                    r * 0.45,
                    1.0,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_rounded_rect_f(
                    cx + r * 0.15,
                    cy + r * 0.15,
                    r * 0.4,
                    r * 0.4,
                    1.0,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::ColorPicker => {
                // Pipette dropper fallback
                self.draw_line_alpha(
                    cx - r * 0.54,
                    cy + r * 0.54,
                    cx + r * 0.18,
                    cy - r * 0.18,
                    s * 1.15,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.04,
                    cy - r * 0.34,
                    cx + r * 0.34,
                    cy + r * 0.04,
                    s * 1.25,
                    rgb,
                    alpha,
                );
                self.fill_circle_alpha(cx + r * 0.38, cy - r * 0.38, r * 0.24, rgb, alpha);
            }
            VectorIcon::ChevronLeft => {
                self.draw_line_alpha(
                    cx + r * 0.25,
                    cy - r * 0.45,
                    cx - r * 0.28,
                    cy,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.28,
                    cy,
                    cx + r * 0.25,
                    cy + r * 0.45,
                    s * 1.1,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::ChevronRight => {
                self.draw_line_alpha(
                    cx - r * 0.25,
                    cy - r * 0.45,
                    cx + r * 0.28,
                    cy,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.28,
                    cy,
                    cx - r * 0.25,
                    cy + r * 0.45,
                    s * 1.1,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::TabTools => {
                // Three crisp staggered horizontal precision sliders
                let sliders = [
                    (cy - r * 0.44, cx - r * 0.24),
                    (cy, cx + r * 0.26),
                    (cy + r * 0.44, cx - r * 0.06),
                ];
                let left = cx - r * 0.62;
                let right = cx + r * 0.62;
                let knob = (r * 0.19).max(1.8);
                for (sy, kx) in sliders {
                    self.draw_line_alpha(left, sy, right, sy, s * 0.88, rgb, alpha * 0.78);
                    self.fill_circle_alpha(kx, sy, knob, rgb, alpha);
                }
            }
            VectorIcon::TabMedia => {
                // Double beamed music note: sharp two-note glyph with balanced stems & beam
                self.fill_circle_alpha(cx - r * 0.38, cy + r * 0.42, r * 0.22, rgb, alpha);
                self.fill_circle_alpha(cx + r * 0.36, cy + r * 0.28, r * 0.22, rgb, alpha);
                self.draw_line_alpha(
                    cx - r * 0.18,
                    cy + r * 0.42,
                    cx - r * 0.18,
                    cy - r * 0.44,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.56,
                    cy + r * 0.28,
                    cx + r * 0.56,
                    cy - r * 0.60,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.18,
                    cy - r * 0.44,
                    cx + r * 0.56,
                    cy - r * 0.60,
                    s * 1.45,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::TabVolume => {
                // Clean speaker cone (crisp body + angled horn) + 2 distinct sound wave arcs
                self.fill_rounded_rect_f(
                    cx - r * 0.68,
                    cy - r * 0.24,
                    r * 0.34,
                    r * 0.48,
                    1.2,
                    rgb,
                    alpha,
                );
                self.fill_triangle(
                    [
                        (cx - r * 0.40, cy - r * 0.22),
                        (cx + r * 0.02, cy - r * 0.56),
                        (cx + r * 0.02, cy + r * 0.56),
                    ],
                    rgb,
                    alpha,
                );
                self.fill_triangle(
                    [
                        (cx - r * 0.40, cy - r * 0.22),
                        (cx - r * 0.40, cy + r * 0.22),
                        (cx + r * 0.02, cy + r * 0.56),
                    ],
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.26,
                    cy - r * 0.26,
                    cx + r * 0.40,
                    cy,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.40,
                    cy,
                    cx + r * 0.26,
                    cy + r * 0.26,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.50,
                    cy - r * 0.46,
                    cx + r * 0.72,
                    cy,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.72,
                    cy,
                    cx + r * 0.50,
                    cy + r * 0.46,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::TabClip => {
                // Distinct clipboard outline + raised metal clip + crisp inner document lines
                self.draw_rounded_rect_f(
                    cx - r * 0.54,
                    cy - r * 0.50,
                    r * 1.08,
                    r * 1.22,
                    2.2,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_rounded_rect_f(
                    cx - r * 0.26,
                    cy - r * 0.70,
                    r * 0.52,
                    r * 0.26,
                    1.6,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.28,
                    cy - r * 0.02,
                    cx + r * 0.28,
                    cy - r * 0.02,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.28,
                    cy + r * 0.28,
                    cx + r * 0.16,
                    cy + r * 0.28,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::TabTimer => {
                // Crisp stopwatch: top crown pusher + circular dial + sharp L-hands
                self.draw_line_alpha(
                    cx - r * 0.22,
                    cy - r * 0.72,
                    cx + r * 0.22,
                    cy - r * 0.72,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(cx, cy - r * 0.72, cx, cy - r * 0.52, s, rgb, alpha);
                self.draw_circle_alpha(cx, cy + r * 0.10, r * 0.60, s, rgb, alpha);
                self.draw_line_alpha(cx, cy + r * 0.10, cx, cy - r * 0.26, s, rgb, alpha);
                self.draw_line_alpha(
                    cx,
                    cy + r * 0.10,
                    cx + r * 0.30,
                    cy + r * 0.24,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::TabSystem => {
                // Symmetric ECG telemetry pulse waveform
                self.draw_line_alpha(cx - r * 0.74, cy, cx - r * 0.34, cy, s, rgb, alpha);
                self.draw_line_alpha(
                    cx - r * 0.34,
                    cy,
                    cx - r * 0.12,
                    cy - r * 0.54,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.12,
                    cy - r * 0.54,
                    cx + r * 0.14,
                    cy + r * 0.52,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.14,
                    cy + r * 0.52,
                    cx + r * 0.34,
                    cy,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(cx + r * 0.34, cy, cx + r * 0.74, cy, s, rgb, alpha);
            }
            VectorIcon::TabPlan => {
                // Clean Calendar: top binding rings, header divider, and 3x2 day squares
                self.draw_rounded_rect_f(
                    cx - r * 0.62,
                    cy - r * 0.46,
                    r * 1.24,
                    r * 1.12,
                    2.2,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.28,
                    cy - r * 0.68,
                    cx - r * 0.28,
                    cy - r * 0.34,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx + r * 0.28,
                    cy - r * 0.68,
                    cx + r * 0.28,
                    cy - r * 0.34,
                    s * 1.1,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.58,
                    cy - r * 0.16,
                    cx + r * 0.58,
                    cy - r * 0.16,
                    s,
                    rgb,
                    alpha,
                );
                for gx in [-0.30_f32, 0.0, 0.30] {
                    for gy in [0.12_f32, 0.38] {
                        self.fill_rounded_rect_f(
                            cx + r * gx - r * 0.08,
                            cy + r * gy - r * 0.08,
                            r * 0.16,
                            r * 0.16,
                            0.8,
                            rgb,
                            alpha,
                        );
                    }
                }
            }
            VectorIcon::TabShelf => {
                // Clean Folder / File Shelf tray: tab ear + crisp rectangular folder body + center bar
                self.fill_rounded_rect_f(
                    cx - r * 0.62,
                    cy - r * 0.56,
                    r * 0.54,
                    r * 0.24,
                    1.4,
                    rgb,
                    alpha,
                );
                self.draw_rounded_rect_f(
                    cx - r * 0.64,
                    cy - r * 0.34,
                    r * 1.28,
                    r * 0.94,
                    2.2,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.34,
                    cy + r * 0.14,
                    cx + r * 0.34,
                    cy + r * 0.14,
                    s,
                    rgb,
                    alpha,
                );
            }
            VectorIcon::Bell => {
                self.draw_rounded_rect_f(
                    cx - r * 0.42,
                    cy - r * 0.48,
                    r * 0.84,
                    r * 0.78,
                    r * 0.36,
                    s,
                    rgb,
                    alpha,
                );
                self.draw_line_alpha(
                    cx - r * 0.56,
                    cy + r * 0.30,
                    cx + r * 0.56,
                    cy + r * 0.30,
                    s,
                    rgb,
                    alpha,
                );
                self.fill_circle_alpha(cx, cy + r * 0.48, (r * 0.16).max(1.4), rgb, alpha);
            }
        }
    }
}

pub fn render_to_bmp(
    path: &Path,
    width_dip: i32,
    height_dip: i32,
    dpi: u32,
    draw: impl FnMut(&mut DrawSurface<'_>),
) -> std::io::Result<&'static str> {
    let px_w = scale_for_dpi(width_dip, dpi).max(1);
    let px_h = scale_for_dpi(height_dip, dpi).max(1);
    let bmi = BITMAPINFO {
        bmiHeader: BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: px_w,
            biHeight: -px_h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        },
        ..Default::default()
    };

    let mem_dc = unsafe { CreateCompatibleDC(HDC::default()) };
    if mem_dc.0.is_null() {
        return Err(std::io::Error::other("CreateCompatibleDC failed"));
    }

    let mut bits: *mut c_void = std::ptr::null_mut();
    let dib = unsafe { CreateDIBSection(mem_dc, &bmi, DIB_RGB_COLORS, &mut bits, None, 0) }
        .map_err(|err| {
            unsafe {
                let _ = DeleteDC(mem_dc);
            }
            std::io::Error::other(err.to_string())
        })?;
    if bits.is_null() {
        unsafe {
            let _ = DeleteObject(dib);
            let _ = DeleteDC(mem_dc);
        }
        return Err(std::io::Error::other("CreateDIBSection returned null"));
    }

    let old = unsafe { SelectObject(mem_dc, dib) };
    let mut renderer = Renderer::default();
    let backend = renderer.render_hdc(mem_dc, width_dip, height_dip, dpi, draw);

    let byte_len = px_w as usize * px_h as usize * 4;
    let pixels = unsafe { std::slice::from_raw_parts_mut(bits.cast::<u8>(), byte_len) };
    // Composite premultiplied BGRA over a clean dark desktop backdrop for BMP inspection
    let h_f = (px_h - 1).max(1) as f32;
    for y in 0..px_h {
        let t = y as f32 / h_f;
        let bg_b = 26.0 + t * 18.0;
        let bg_g = 17.0 + t * 12.0;
        let bg_r = 12.0 + t * 8.0;
        let row = y as usize * px_w as usize * 4;
        for x in 0..px_w as usize {
            let idx = row + x * 4;
            let a = pixels[idx + 3] as f32 / 255.0;
            let inv = 1.0 - a;
            pixels[idx] = (pixels[idx] as f32 + bg_b * inv).min(255.0) as u8;
            pixels[idx + 1] = (pixels[idx + 1] as f32 + bg_g * inv).min(255.0) as u8;
            pixels[idx + 2] = (pixels[idx + 2] as f32 + bg_r * inv).min(255.0) as u8;
            pixels[idx + 3] = 255;
        }
    }
    let write_res = write_bmp_file(path, px_w as u32, px_h as u32, pixels);

    unsafe {
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem_dc);
    }
    write_res?;
    Ok(backend)
}

pub fn write_bmp_file(
    path: &Path,
    width: u32,
    height: u32,
    bgra_top_down: &[u8],
) -> std::io::Result<()> {
    if let Some(parent) = path.parent()
        && !parent.as_os_str().is_empty()
    {
        std::fs::create_dir_all(parent)?;
    }
    let pixel_bytes = bgra_top_down.len() as u32;
    let file_size = 54 + pixel_bytes;
    let mut file = std::fs::File::create(path)?;
    file.write_all(b"BM")?;
    file.write_all(&file_size.to_le_bytes())?;
    file.write_all(&0u32.to_le_bytes())?;
    file.write_all(&54u32.to_le_bytes())?;
    file.write_all(&40u32.to_le_bytes())?;
    file.write_all(&(width as i32).to_le_bytes())?;
    file.write_all(&(-(height as i32)).to_le_bytes())?;
    file.write_all(&1u16.to_le_bytes())?;
    file.write_all(&32u16.to_le_bytes())?;
    file.write_all(&0u32.to_le_bytes())?;
    file.write_all(&pixel_bytes.to_le_bytes())?;
    file.write_all(&0u32.to_le_bytes())?;
    file.write_all(&0u32.to_le_bytes())?;
    file.write_all(&0u32.to_le_bytes())?;
    file.write_all(&0u32.to_le_bytes())?;
    file.write_all(bgra_top_down)?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::{SpringValue, adaptive_frame_interval_ms, render_to_bmp};

    #[test]
    fn spring_value_converges_and_snaps_cleanly() {
        let mut spring = SpringValue::new(0.0);
        spring.set_target(100.0);
        let mut active = false;
        for _ in 0..120 {
            active = spring.step(0.016, 320.0, 30.0);
        }
        assert!(!active);
        assert_eq!(spring.value, 100.0);
        assert_eq!(spring.velocity, 0.0);

        spring.snap(42.0);
        assert_eq!(spring.value, 42.0);
        assert_eq!(spring.target, 42.0);
    }

    #[test]
    fn adaptive_frame_pacing_respects_monitor_and_target_fps() {
        assert_eq!(adaptive_frame_interval_ms(60, 60), 16);
        assert_eq!(adaptive_frame_interval_ms(144, 0), 6);
        assert_eq!(adaptive_frame_interval_ms(144, 60), 16);
        assert_eq!(adaptive_frame_interval_ms(0, 0), 16);
    }

    #[test]
    fn screenshot_render_writes_valid_bmp_at_mixed_dpi() {
        let out = std::env::temp_dir().join("superior_island_render_test.bmp");
        let _ = std::fs::remove_file(&out);
        let backend = render_to_bmp(&out, 180, 48, 144, |surface| {
            surface.fill_rect(0, 0, 180, 48, 0x202431);
            surface.fill_rounded_rect(10, 10, 160, 28, 10.0, 0x8297FF);
            surface.draw_text("SUPERIOR", 20, 14, 140, 0xF4F6FC, true);
        })
        .unwrap();
        assert!(!backend.is_empty());
        let bytes = std::fs::read(&out).unwrap();
        assert_eq!(&bytes[0..2], b"BM");
        // 180 * 1.5 = 270 px, 48 * 1.5 = 72 px => 54 + 270 * 72 * 4 = 77814
        assert_eq!(bytes.len(), 54 + 270 * 72 * 4);
        let _ = std::fs::remove_file(&out);
    }
}
