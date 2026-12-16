use std::ffi::c_void;
use std::io::Write;
use std::mem::size_of;
use std::path::Path;
use windows::Win32::Foundation::{COLORREF, RECT};
use windows::Win32::Graphics::Direct2D::Common::{
    D2D_POINT_2F, D2D_RECT_F, D2D_SIZE_U, D2D1_ALPHA_MODE_IGNORE, D2D1_ALPHA_MODE_PREMULTIPLIED,
    D2D1_COLOR_F, D2D1_PIXEL_FORMAT,
};
use windows::Win32::Graphics::Direct2D::{
    D2D1_BITMAP_INTERPOLATION_MODE_LINEAR, D2D1_BITMAP_PROPERTIES, D2D1_DRAW_TEXT_OPTIONS_CLIP,
    D2D1_ELLIPSE, D2D1_FACTORY_TYPE_SINGLE_THREADED, D2D1_FEATURE_LEVEL_DEFAULT,
    D2D1_RENDER_TARGET_PROPERTIES, D2D1_RENDER_TARGET_TYPE_DEFAULT, D2D1_RENDER_TARGET_USAGE_NONE,
    D2D1_ROUNDED_RECT, D2D1CreateFactory, ID2D1Brush, ID2D1DCRenderTarget, ID2D1Factory,
    ID2D1RenderTarget, ID2D1StrokeStyle,
};
use windows::Win32::Graphics::DirectWrite::{
    DWRITE_FACTORY_TYPE_SHARED, DWRITE_FONT_STRETCH_NORMAL, DWRITE_FONT_STYLE_NORMAL,
    DWRITE_FONT_WEIGHT_NORMAL, DWRITE_FONT_WEIGHT_SEMI_BOLD, DWRITE_MEASURING_MODE_NATURAL,
    DWRITE_PARAGRAPH_ALIGNMENT_CENTER, DWRITE_TEXT_ALIGNMENT_CENTER, DWRITE_WORD_WRAPPING_NO_WRAP,
    DWriteCreateFactory, IDWriteFactory, IDWriteTextFormat,
};
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, CLEARTYPE_QUALITY, CLIP_DEFAULT_PRECIS,
    CreateCompatibleDC, CreateDIBSection, CreateFontW, CreatePen, CreateRoundRectRgn,
    CreateSolidBrush, DEFAULT_CHARSET, DEFAULT_PITCH, DIB_RGB_COLORS, DeleteDC, DeleteObject,
    Ellipse, FF_SWISS, FW_NORMAL, FW_SEMIBOLD, FillRect, FillRgn, FrameRgn, GetStockObject,
    GetTextExtentPoint32W, HDC, HFONT, LineTo, MoveToEx, NULL_BRUSH, OUT_DEFAULT_PRECIS, PS_SOLID,
    SRCCOPY, SelectObject, SetBkMode, SetStretchBltMode, SetTextColor, StretchDIBits, TRANSPARENT,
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
    D2D1_COLOR_F {
        r: ((rgb >> 16) & 0xFF) as f32 / 255.0,
        g: ((rgb >> 8) & 0xFF) as f32 / 255.0,
        b: (rgb & 0xFF) as f32 / 255.0,
        a: 1.0,
    }
}

pub fn scale_for_dpi(value: i32, dpi: u32) -> i32 {
    ((value as i64 * dpi as i64 + 48) / 96) as i32
}

pub fn spring_settle(progress: f32) -> f32 {
    let t = progress.clamp(0.0, 1.0);
    if t <= 0.0 {
        return 0.0;
    }
    if t >= 1.0 {
        return 1.0;
    }
    let k = 7.5_f32;
    let raw = 1.0 - (1.0 + k * t) * (-k * t).exp();
    let max = 1.0 - (1.0 + k) * (-k).exp();
    (raw / max).clamp(0.0, 1.0)
}

pub fn lerp_i32(from: i32, to: i32, t: f32) -> i32 {
    let t = t.clamp(0.0, 1.0);
    (from as f32 + (to - from) as f32 * t).round() as i32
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

struct D2dResources {
    _factory: ID2D1Factory,
    _dwrite: IDWriteFactory,
    target: ID2D1DCRenderTarget,
    body_format: IDWriteTextFormat,
    title_format: IDWriteTextFormat,
    button_format: IDWriteTextFormat,
}

impl D2dResources {
    fn try_create() -> Option<Self> {
        unsafe {
            let factory: ID2D1Factory =
                D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None).ok()?;
            let dwrite: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED).ok()?;
            let props = D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_DEFAULT,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                usage: D2D1_RENDER_TARGET_USAGE_NONE,
                minLevel: D2D1_FEATURE_LEVEL_DEFAULT,
            };
            let target = factory.CreateDCRenderTarget(&props).ok()?;
            let body_format = create_text_format(&dwrite, 12.0, false, false)?;
            let title_format = create_text_format(&dwrite, 13.0, true, false)?;
            let button_format = create_text_format(&dwrite, 11.5, true, true)?;
            Some(Self {
                _factory: factory,
                _dwrite: dwrite,
                target,
                body_format,
                title_format,
                button_format,
            })
        }
    }
}

unsafe fn create_text_format(
    dwrite: &IDWriteFactory,
    size_dip: f32,
    bold: bool,
    centered: bool,
) -> Option<IDWriteTextFormat> {
    let weight = if bold {
        DWRITE_FONT_WEIGHT_SEMI_BOLD
    } else {
        DWRITE_FONT_WEIGHT_NORMAL
    };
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
                d2d.target.SetDpi(dpi as f32, dpi as f32);
                if d2d.target.BindDC(dc, &bind_rect).is_ok() {
                    d2d.target.BeginDraw();
                    {
                        let mut surface = DrawSurface::D2d {
                            target: &d2d.target,
                            body_format: &d2d.body_format,
                            title_format: &d2d.title_format,
                            button_format: &d2d.button_format,
                        };
                        draw(&mut surface);
                    }
                    match d2d.target.EndDraw(None, None) {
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

pub enum DrawSurface<'a> {
    D2d {
        target: &'a ID2D1RenderTarget,
        body_format: &'a IDWriteTextFormat,
        title_format: &'a IDWriteTextFormat,
        button_format: &'a IDWriteTextFormat,
    },
    Gdi {
        dc: HDC,
        dpi: u32,
        body_font: HFONT,
        title_font: HFONT,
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

pub struct LineSpec {
    pub x1: f32,
    pub y1: f32,
    pub x2: f32,
    pub y2: f32,
    pub stroke_width: f32,
    pub rgb: u32,
}

impl DrawSurface<'_> {
    pub fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, rgb: u32) {
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let color = color_f(rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let rect = D2D_RECT_F {
                        left: x as f32,
                        top: y as f32,
                        right: (x + width) as f32,
                        bottom: (y + height) as f32,
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.FillRectangle(&rect, &brush_base);
                }
            },
            Self::Gdi { dc, dpi, .. } => unsafe {
                let rect = RECT {
                    left: scale_for_dpi(x, *dpi),
                    top: scale_for_dpi(y, *dpi),
                    right: scale_for_dpi(x + width, *dpi),
                    bottom: scale_for_dpi(y + height, *dpi),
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
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let color = color_f(rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let rounded = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: x as f32,
                            top: y as f32,
                            right: (x + width) as f32,
                            bottom: (y + height) as f32,
                        },
                        radiusX: radius,
                        radiusY: radius,
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.FillRoundedRectangle(&rounded, &brush_base);
                }
            },
            Self::Gdi { dc, dpi, .. } => unsafe {
                let r_px = scale_for_dpi((radius * 2.0).round() as i32, *dpi);
                let region = CreateRoundRectRgn(
                    scale_for_dpi(x, *dpi),
                    scale_for_dpi(y, *dpi),
                    scale_for_dpi(x + width, *dpi),
                    scale_for_dpi(y + height, *dpi),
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
                body_format,
                title_format,
                ..
            } => unsafe {
                let target = *target;
                let color = color_f(rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let rect = D2D_RECT_F {
                        left: x as f32,
                        top: y as f32,
                        right: (x + max_width.max(40)) as f32,
                        bottom: (y + 24) as f32,
                    };
                    let fmt = if title_style {
                        *title_format
                    } else {
                        *body_format
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.DrawText(
                        &units,
                        fmt,
                        &rect,
                        &brush_base,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            },
            Self::Gdi {
                dc,
                dpi,
                body_font,
                title_font,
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
                    scale_for_dpi(x, *dpi),
                    scale_for_dpi(y, *dpi),
                    &units,
                );
                if let Some(prev) = prev {
                    let _ = SelectObject(*dc, prev);
                }
            },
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
                button_format,
                ..
            } => unsafe {
                let target = *target;
                let color = color_f(rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let rect = D2D_RECT_F {
                        left: x as f32,
                        top: y as f32,
                        right: (x + width) as f32,
                        bottom: (y + height) as f32,
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.DrawText(
                        &units,
                        *button_format,
                        &rect,
                        &brush_base,
                        D2D1_DRAW_TEXT_OPTIONS_CLIP,
                        DWRITE_MEASURING_MODE_NATURAL,
                    );
                }
            },
            Self::Gdi {
                dc, dpi, body_font, ..
            } => unsafe {
                let prev = if !body_font.0.is_null() {
                    Some(SelectObject(*dc, *body_font))
                } else {
                    None
                };
                let mut size = windows::Win32::Foundation::SIZE::default();
                let measured = GetTextExtentPoint32W(*dc, &units, &mut size).as_bool();
                let px_x = scale_for_dpi(x, *dpi);
                let px_y = scale_for_dpi(y, *dpi);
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
            Self::Gdi { dc, dpi, .. } => unsafe {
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
                    scale_for_dpi(spec.x, *dpi),
                    scale_for_dpi(spec.y, *dpi),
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
        if spec.width <= 0 || spec.height <= 0 {
            return;
        }
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let color = color_f(spec.rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let inset = spec.stroke_width * 0.5;
                    let rounded = D2D1_ROUNDED_RECT {
                        rect: D2D_RECT_F {
                            left: spec.x as f32 + inset,
                            top: spec.y as f32 + inset,
                            right: (spec.x + spec.width) as f32 - inset,
                            bottom: (spec.y + spec.height) as f32 - inset,
                        },
                        radiusX: spec.radius,
                        radiusY: spec.radius,
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.DrawRoundedRectangle(
                        &rounded,
                        &brush_base,
                        spec.stroke_width,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
            },
            Self::Gdi { dc, dpi, .. } => unsafe {
                let r_px = scale_for_dpi((spec.radius * 2.0).round() as i32, *dpi);
                let stroke = scale_for_dpi(spec.stroke_width.round() as i32, *dpi).max(1);
                let region = CreateRoundRectRgn(
                    scale_for_dpi(spec.x, *dpi),
                    scale_for_dpi(spec.y, *dpi),
                    scale_for_dpi(spec.x + spec.width, *dpi),
                    scale_for_dpi(spec.y + spec.height, *dpi),
                    r_px,
                    r_px,
                );
                let brush = CreateSolidBrush(colorref(spec.rgb));
                let _ = FrameRgn(*dc, region, brush, stroke, stroke);
                let _ = DeleteObject(brush);
                let _ = DeleteObject(region);
            },
        }
    }

    pub fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32) {
        if radius <= 0.0 {
            return;
        }
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let color = color_f(rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let ellipse = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: radius,
                        radiusY: radius,
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.FillEllipse(&ellipse, &brush_base);
                }
            },
            Self::Gdi { dc, dpi, .. } => unsafe {
                let brush = CreateSolidBrush(colorref(rgb));
                let pen = CreatePen(PS_SOLID, 1, colorref(rgb));
                let old_b = SelectObject(*dc, brush);
                let old_p = SelectObject(*dc, pen);
                let _ = Ellipse(
                    *dc,
                    scale_for_dpi((cx - radius).round() as i32, *dpi),
                    scale_for_dpi((cy - radius).round() as i32, *dpi),
                    scale_for_dpi((cx + radius).round() as i32, *dpi),
                    scale_for_dpi((cy + radius).round() as i32, *dpi),
                );
                let _ = SelectObject(*dc, old_p);
                let _ = SelectObject(*dc, old_b);
                let _ = DeleteObject(pen);
                let _ = DeleteObject(brush);
            },
        }
    }

    pub fn draw_line(&mut self, spec: LineSpec) {
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let color = color_f(spec.rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.DrawLine(
                        D2D_POINT_2F {
                            x: spec.x1,
                            y: spec.y1,
                        },
                        D2D_POINT_2F {
                            x: spec.x2,
                            y: spec.y2,
                        },
                        &brush_base,
                        spec.stroke_width.max(1.0),
                        None::<&ID2D1StrokeStyle>,
                    );
                }
            },
            Self::Gdi { dc, dpi, .. } => unsafe {
                let stroke = scale_for_dpi(spec.stroke_width.round() as i32, *dpi).max(1);
                let pen = CreatePen(PS_SOLID, stroke, colorref(spec.rgb));
                let old_p = SelectObject(*dc, pen);
                let _ = MoveToEx(
                    *dc,
                    scale_for_dpi(spec.x1.round() as i32, *dpi),
                    scale_for_dpi(spec.y1.round() as i32, *dpi),
                    None,
                );
                let _ = LineTo(
                    *dc,
                    scale_for_dpi(spec.x2.round() as i32, *dpi),
                    scale_for_dpi(spec.y2.round() as i32, *dpi),
                );
                let _ = SelectObject(*dc, old_p);
                let _ = DeleteObject(pen);
            },
        }
    }

    pub fn draw_circle(&mut self, cx: f32, cy: f32, radius: f32, stroke_width: f32, rgb: u32) {
        if radius <= 0.0 {
            return;
        }
        match self {
            Self::D2d { target, .. } => unsafe {
                let target = *target;
                let color = color_f(rgb);
                if let Ok(brush) = target.CreateSolidColorBrush(&color, None) {
                    let ellipse = D2D1_ELLIPSE {
                        point: D2D_POINT_2F { x: cx, y: cy },
                        radiusX: radius,
                        radiusY: radius,
                    };
                    let brush_base: ID2D1Brush = brush.cast().unwrap();
                    target.DrawEllipse(
                        &ellipse,
                        &brush_base,
                        stroke_width,
                        None::<&ID2D1StrokeStyle>,
                    );
                }
            },
            Self::Gdi { dc, dpi, .. } => unsafe {
                let stroke = scale_for_dpi(stroke_width.round() as i32, *dpi).max(1);
                let pen = CreatePen(PS_SOLID, stroke, colorref(rgb));
                let null_brush = GetStockObject(NULL_BRUSH);
                let old_b = SelectObject(*dc, null_brush);
                let old_p = SelectObject(*dc, pen);
                let _ = Ellipse(
                    *dc,
                    scale_for_dpi((cx - radius).round() as i32, *dpi),
                    scale_for_dpi((cy - radius).round() as i32, *dpi),
                    scale_for_dpi((cx + radius).round() as i32, *dpi),
                    scale_for_dpi((cy + radius).round() as i32, *dpi),
                );
                let _ = SelectObject(*dc, old_p);
                let _ = SelectObject(*dc, old_b);
                let _ = DeleteObject(pen);
            },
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
    let pixels = unsafe { std::slice::from_raw_parts(bits.cast::<u8>(), byte_len) };
    let write_res = write_bmp_file(path, px_w as u32, px_h as u32, pixels);

    unsafe {
        let _ = SelectObject(mem_dc, old);
        let _ = DeleteObject(dib);
        let _ = DeleteDC(mem_dc);
    }
    write_res?;
    Ok(backend)
}

fn write_bmp_file(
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
    use super::{adaptive_frame_interval_ms, lerp_i32, render_to_bmp, spring_settle};

    #[test]
    fn spring_curve_starts_at_zero_ends_at_one_and_is_monotonic() {
        assert_eq!(spring_settle(0.0), 0.0);
        assert_eq!(spring_settle(1.0), 1.0);
        let mut prev = 0.0;
        for step in 1..=20 {
            let next = spring_settle(step as f32 / 20.0);
            assert!(next >= prev && next <= 1.0);
            prev = next;
        }
        assert_eq!(lerp_i32(180, 380, 0.5), 280);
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
