#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub enum VectorIcon {
    Prev,
    Play,
    Pause,
    Next,
    Pin,
    PinSmall,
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
    Minus,
    Plus,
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
    ImageIcon,
    Reset,
    Refresh,
    PowerExit,
    QrCode,
    CameraShot,
    ColorPicker,
    ChevronLeft,
    ChevronRight,
    LapFlag,
    Startup,
    Bell,
    TabMedia,
    TabVolume,
    TabClip,
    TabTimer,
    TabSystem,
    TabPlan,
    TabShelf,
    TabTools,
    TabStyle,
}

#[derive(Clone, Copy)]
pub struct ThumbnailSpec<'a> {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub img_w: u32,
    pub img_h: u32,
    pub bgra_top_down: &'a [u8],
}

#[derive(Clone, Copy)]
pub struct RectStrokeSpec {
    pub x: i32,
    pub y: i32,
    pub width: i32,
    pub height: i32,
    pub radius: f32,
    pub stroke_width: f32,
    pub rgb: u32,
}

#[derive(Clone, Copy)]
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

#[derive(Clone, Copy)]
pub struct RadialGlowSpec {
    pub cx: f32,
    pub cy: f32,
    pub rx: f32,
    pub ry: f32,
    pub rgb: u32,
    pub center_alpha: f32,
}

#[derive(Clone, Copy)]
pub struct RoundedBounds {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub radius: f32,
}

#[derive(Clone, Copy)]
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

/// Platform-neutral 2D drawing surface implemented by Direct2D/GDI (Windows) and `tiny-skia` (`superior-wgpu`).
pub trait Canvas2d {
    fn origin(&self) -> (f32, f32);
    fn set_origin(&mut self, ox: f32, oy: f32);
    fn push_alpha_layer(&mut self, opacity: f32, x: f32, y: f32, w: f32, h: f32);
    fn pop_alpha_layer(&mut self);
    #[allow(clippy::too_many_arguments)]
    fn push_clip_scale_translate(
        &mut self,
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        cx: f32,
        cy: f32,
        scale: f32,
        slide_dx: f32,
    );
    fn push_clip_translate(&mut self, x: f32, y: f32, w: f32, h: f32, slide_dx: f32) {
        self.push_clip_scale_translate(x, y, w, h, 0.0, 0.0, 1.0, slide_dx);
    }
    fn pop_clip_translate(&mut self, prev_slide_dx: f32);

    fn fill_rect(&mut self, x: i32, y: i32, width: i32, height: i32, rgb: u32) {
        self.fill_rect_alpha(x as f32, y as f32, width as f32, height as f32, rgb, 1.0);
    }
    fn fill_rect_alpha(&mut self, x: f32, y: f32, width: f32, height: f32, rgb: u32, alpha: f32);

    fn fill_rounded_rect(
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
    fn fill_rounded_rect_f(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        rgb: u32,
        alpha: f32,
    );
    fn fill_rounded_gradient_v(&mut self, spec: GradientRoundedSpec);
    fn fill_radial_glow(&mut self, cx: f32, cy: f32, rx: f32, ry: f32, rgb: u32, center_alpha: f32);
    fn fill_radial_glow_in_rounded(&mut self, glow: RadialGlowSpec, clip: RoundedBounds);

    fn draw_text(&mut self, text: &str, x: i32, y: i32, width: i32, rgb: u32, bold: bool);
    fn draw_caption(&mut self, text: &str, x: i32, y: i32, width: i32, rgb: u32);
    fn draw_caption_centered(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        rgb: u32,
    );
    fn draw_centered_text(&mut self, text: &str, x: i32, y: i32, width: i32, height: i32, rgb: u32);

    fn draw_bgra_thumbnail(&mut self, spec: ThumbnailSpec<'_>);

    fn draw_rounded_rect(&mut self, spec: RectStrokeSpec) {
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
    fn draw_rounded_rect_f(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    );

    fn fill_circle(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32) {
        self.fill_circle_alpha(cx, cy, radius, rgb, 1.0);
    }
    fn fill_circle_alpha(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32, alpha: f32);

    #[allow(clippy::too_many_arguments)]
    fn draw_line_alpha(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    );

    fn draw_circle(&mut self, cx: f32, cy: f32, radius: f32, stroke_width: f32, rgb: u32) {
        self.draw_circle_alpha(cx, cy, radius, stroke_width, rgb, 1.0);
    }
    fn draw_circle_alpha(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    );

    fn fill_triangle(&mut self, pts: [(f32, f32); 3], rgb: u32, alpha: f32);
    fn draw_icon(&mut self, icon: VectorIcon, cx: f32, cy: f32, size: f32, rgb: u32, alpha: f32);

    fn draw_island_chrome(&mut self, spec: ChromeSpec) {
        if spec.body_w <= 0.0 || spec.body_h <= 0.0 {
            return;
        }
        let (prev_x, prev_y) = self.origin();
        self.set_origin(0.0, 0.0);

        for (spread, y_off, alpha) in [
            (7.0_f32, 4.0_f32, 0.08_f32),
            (4.5, 2.5, 0.14),
            (2.2, 1.2, 0.22),
        ] {
            let shadow_y = if spec.clip_top_shadow {
                spec.body_y
            } else {
                spec.body_y - spread * 0.4 + y_off
            };
            self.fill_rounded_rect_f(
                spec.body_x - spread,
                shadow_y,
                spec.body_w + spread * 2.0,
                spec.body_h + spread * 1.4,
                spec.radius + spread * 0.7,
                0x000000,
                alpha,
            );
        }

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

        self.set_origin(prev_x, prev_y);
    }
}

/// Shared clean vector fallback painter for every `VectorIcon` (used by `superior-wgpu` and headless renderers).
pub fn draw_vector_icon_fallback(
    canvas: &mut dyn Canvas2d,
    icon: VectorIcon,
    cx: f32,
    cy: f32,
    size: f32,
    rgb: u32,
    alpha: f32,
) {
    let s = size * 0.5;
    let stroke = (size * 0.12).clamp(1.25, 2.4);
    match icon {
        VectorIcon::Play => {
            canvas.fill_triangle(
                [
                    (cx - s * 0.45, cy - s * 0.62),
                    (cx - s * 0.45, cy + s * 0.62),
                    (cx + s * 0.65, cy),
                ],
                rgb,
                alpha,
            );
        }
        VectorIcon::Pause => {
            let bw = (s * 0.34).max(2.0);
            let bh = s * 1.15;
            canvas.fill_rounded_rect_f(cx - s * 0.52, cy - bh * 0.5, bw, bh, 1.2, rgb, alpha);
            canvas.fill_rounded_rect_f(cx + s * 0.18, cy - bh * 0.5, bw, bh, 1.2, rgb, alpha);
        }
        VectorIcon::Prev => {
            let bw = (s * 0.22).max(1.8);
            canvas.fill_rounded_rect_f(cx - s * 0.65, cy - s * 0.55, bw, s * 1.1, 1.0, rgb, alpha);
            canvas.fill_triangle(
                [
                    (cx + s * 0.55, cy - s * 0.55),
                    (cx + s * 0.55, cy + s * 0.55),
                    (cx - s * 0.3, cy),
                ],
                rgb,
                alpha,
            );
        }
        VectorIcon::Next => {
            let bw = (s * 0.22).max(1.8);
            canvas.fill_rounded_rect_f(cx + s * 0.43, cy - s * 0.55, bw, s * 1.1, 1.0, rgb, alpha);
            canvas.fill_triangle(
                [
                    (cx - s * 0.55, cy - s * 0.55),
                    (cx - s * 0.55, cy + s * 0.55),
                    (cx + s * 0.3, cy),
                ],
                rgb,
                alpha,
            );
        }
        VectorIcon::Close => {
            let d = s * 0.55;
            canvas.draw_line_alpha(cx - d, cy - d, cx + d, cy + d, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx + d, cy - d, cx - d, cy + d, stroke, rgb, alpha);
        }
        VectorIcon::Hide => {
            let d = s * 0.55;
            canvas.draw_line_alpha(cx - d, cy + d * 0.3, cx, cy - d * 0.45, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx, cy - d * 0.45, cx + d, cy + d * 0.3, stroke, rgb, alpha);
        }
        VectorIcon::ChevronLeft => {
            let d = s * 0.45;
            canvas.draw_line_alpha(cx + d * 0.5, cy - d, cx - d * 0.5, cy, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx - d * 0.5, cy, cx + d * 0.5, cy + d, stroke, rgb, alpha);
        }
        VectorIcon::ChevronRight => {
            let d = s * 0.45;
            canvas.draw_line_alpha(cx - d * 0.5, cy - d, cx + d * 0.5, cy, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx + d * 0.5, cy, cx - d * 0.5, cy + d, stroke, rgb, alpha);
        }
        VectorIcon::Plus => {
            let d = s * 0.65;
            canvas.draw_line_alpha(cx - d, cy, cx + d, cy, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx, cy - d, cx, cy + d, stroke, rgb, alpha);
        }
        VectorIcon::Minus | VectorIcon::VolDown => {
            let d = s * 0.65;
            canvas.draw_line_alpha(cx - d, cy, cx + d, cy, stroke, rgb, alpha);
        }
        VectorIcon::VolUp | VectorIcon::TabVolume => {
            canvas.fill_triangle(
                [
                    (cx - s * 0.6, cy - s * 0.35),
                    (cx - s * 0.6, cy + s * 0.35),
                    (cx + s * 0.05, cy + s * 0.65),
                ],
                rgb,
                alpha,
            );
            canvas.fill_triangle(
                [
                    (cx - s * 0.6, cy - s * 0.35),
                    (cx + s * 0.05, cy - s * 0.65),
                    (cx + s * 0.05, cy + s * 0.65),
                ],
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.32,
                cy - s * 0.32,
                cx + s * 0.48,
                cy,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.48,
                cy,
                cx + s * 0.32,
                cy + s * 0.32,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::VolMute => {
            canvas.fill_triangle(
                [
                    (cx - s * 0.6, cy - s * 0.3),
                    (cx - s * 0.6, cy + s * 0.3),
                    (cx, cy + s * 0.55),
                ],
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.15,
                cy - s * 0.35,
                cx + s * 0.65,
                cy + s * 0.35,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.65,
                cy - s * 0.35,
                cx + s * 0.15,
                cy + s * 0.35,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::BrightUp | VectorIcon::BrightDown | VectorIcon::ModeWeather => {
            let r = if icon == VectorIcon::BrightDown {
                s * 0.34
            } else {
                s * 0.44
            };
            canvas.draw_circle_alpha(cx, cy, r, stroke, rgb, alpha);
            let outer = s * 0.84;
            let inner = r + s * 0.18;
            for step in 0..8 {
                let ang = (step as f32) * std::f32::consts::FRAC_PI_4;
                let (sn, cs) = ang.sin_cos();
                canvas.draw_line_alpha(
                    cx + cs * inner,
                    cy + sn * inner,
                    cx + cs * outer,
                    cy + sn * outer,
                    stroke * 0.85,
                    rgb,
                    alpha,
                );
            }
        }
        VectorIcon::ModeClock | VectorIcon::TabTimer => {
            canvas.draw_circle_alpha(cx, cy, s * 0.72, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx, cy, cx, cy - s * 0.42, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx, cy, cx + s * 0.34, cy + s * 0.16, stroke, rgb, alpha);
        }
        VectorIcon::ModeCpu | VectorIcon::TabSystem => {
            let w = s * 1.15;
            canvas.draw_rounded_rect_f(cx - w * 0.5, cy - w * 0.5, w, w, 2.5, stroke, rgb, alpha);
            canvas.fill_rounded_rect_f(
                cx - w * 0.25,
                cy - w * 0.25,
                w * 0.5,
                w * 0.5,
                1.2,
                rgb,
                alpha,
            );
        }
        VectorIcon::ModeNet | VectorIcon::Wifi => {
            canvas.fill_circle_alpha(cx, cy + s * 0.55, stroke * 0.9, rgb, alpha);
            for (r, dy) in [(s * 0.45, s * 0.28), (s * 0.82, s * 0.05)] {
                canvas.draw_line_alpha(
                    cx - r,
                    cy + dy - r * 0.35,
                    cx,
                    cy + dy - r * 0.65,
                    stroke,
                    rgb,
                    alpha,
                );
                canvas.draw_line_alpha(
                    cx,
                    cy + dy - r * 0.65,
                    cx + r,
                    cy + dy - r * 0.35,
                    stroke,
                    rgb,
                    alpha,
                );
            }
        }
        VectorIcon::ModeBattery => {
            let bw = s * 1.28;
            let bh = s * 0.8;
            canvas.draw_rounded_rect_f(
                cx - bw * 0.5,
                cy - bh * 0.5,
                bw,
                bh,
                2.0,
                stroke,
                rgb,
                alpha,
            );
            canvas.fill_rounded_rect_f(
                cx - bw * 0.35,
                cy - bh * 0.26,
                bw * 0.55,
                bh * 0.52,
                1.0,
                rgb,
                alpha,
            );
            canvas.fill_rect_alpha(cx + bw * 0.5, cy - bh * 0.2, stroke, bh * 0.4, rgb, alpha);
        }
        VectorIcon::TabMedia => {
            canvas.fill_circle_alpha(cx - s * 0.28, cy + s * 0.4, s * 0.24, rgb, alpha);
            canvas.fill_circle_alpha(cx + s * 0.35, cy + s * 0.25, s * 0.24, rgb, alpha);
            canvas.draw_line_alpha(
                cx - s * 0.08,
                cy + s * 0.35,
                cx - s * 0.08,
                cy - s * 0.55,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.55,
                cy + s * 0.2,
                cx + s * 0.55,
                cy - s * 0.68,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx - s * 0.08,
                cy - s * 0.55,
                cx + s * 0.55,
                cy - s * 0.68,
                stroke * 1.3,
                rgb,
                alpha,
            );
        }
        VectorIcon::Pin | VectorIcon::PinSmall => {
            canvas.draw_circle_alpha(cx, cy - s * 0.28, s * 0.36, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx, cy + s * 0.08, cx, cy + s * 0.72, stroke, rgb, alpha);
        }
        VectorIcon::PowerExit => {
            canvas.draw_circle_alpha(cx, cy + s * 0.08, s * 0.62, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx, cy - s * 0.75, cx, cy, stroke * 1.15, rgb, alpha);
        }
        VectorIcon::Palette | VectorIcon::TabStyle => {
            canvas.draw_circle_alpha(cx, cy, s * 0.7, stroke, rgb, alpha);
            canvas.fill_circle_alpha(cx - s * 0.28, cy - s * 0.2, stroke * 0.75, rgb, alpha);
            canvas.fill_circle_alpha(cx + s * 0.25, cy - s * 0.2, stroke * 0.75, rgb, alpha);
            canvas.fill_circle_alpha(cx + s * 0.22, cy + s * 0.25, stroke * 0.75, rgb, alpha);
        }
        VectorIcon::Resize => {
            let d = s * 0.6;
            canvas.draw_line_alpha(cx - d, cy + d, cx + d, cy - d, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx + d * 0.2, cy - d, cx + d, cy - d, stroke, rgb, alpha);
            canvas.draw_line_alpha(cx + d, cy - d, cx + d, cy - d * 0.2, stroke, rgb, alpha);
        }
        VectorIcon::Trash => {
            let w = s * 0.9;
            canvas.draw_line_alpha(
                cx - w * 0.65,
                cy - s * 0.45,
                cx + w * 0.65,
                cy - s * 0.45,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_rounded_rect_f(
                cx - w * 0.45,
                cy - s * 0.35,
                w * 0.9,
                s * 1.0,
                1.5,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::Copy | VectorIcon::TabClip => {
            let w = s * 0.85;
            canvas.draw_rounded_rect_f(
                cx - s * 0.55,
                cy - s * 0.55,
                w,
                w * 1.15,
                2.0,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_rounded_rect_f(
                cx - s * 0.25,
                cy - s * 0.25,
                w,
                w * 1.15,
                2.0,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::TabPlan => {
            let w = s * 1.25;
            canvas.draw_rounded_rect_f(cx - w * 0.5, cy - w * 0.45, w, w, 2.0, stroke, rgb, alpha);
            canvas.draw_line_alpha(
                cx - w * 0.5,
                cy - s * 0.12,
                cx + w * 0.5,
                cy - s * 0.12,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::TabShelf => {
            let w = s * 1.3;
            canvas.draw_rounded_rect_f(
                cx - w * 0.5,
                cy - s * 0.4,
                w,
                s * 0.95,
                2.2,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx - w * 0.5,
                cy - s * 0.12,
                cx,
                cy - s * 0.12,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::Reset | VectorIcon::Refresh => {
            canvas.draw_circle_alpha(cx, cy, s * 0.58, stroke, rgb, alpha);
            canvas.fill_triangle(
                [
                    (cx + s * 0.2, cy - s * 0.78),
                    (cx + s * 0.72, cy - s * 0.36),
                    (cx + s * 0.24, cy - s * 0.25),
                ],
                rgb,
                alpha,
            );
        }
        VectorIcon::LapFlag => {
            canvas.draw_line_alpha(
                cx - s * 0.42,
                cy - s * 0.65,
                cx - s * 0.42,
                cy + s * 0.68,
                stroke,
                rgb,
                alpha,
            );
            canvas.fill_triangle(
                [
                    (cx - s * 0.4, cy - s * 0.62),
                    (cx - s * 0.4, cy + s * 0.04),
                    (cx + s * 0.58, cy - s * 0.28),
                ],
                rgb,
                alpha,
            );
        }
        VectorIcon::Bluetooth => {
            canvas.draw_line_alpha(cx, cy - s * 0.72, cx, cy + s * 0.72, stroke, rgb, alpha);
            canvas.draw_line_alpha(
                cx,
                cy - s * 0.72,
                cx + s * 0.45,
                cy - s * 0.28,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.45,
                cy - s * 0.28,
                cx - s * 0.35,
                cy + s * 0.32,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx,
                cy + s * 0.72,
                cx + s * 0.45,
                cy + s * 0.28,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx + s * 0.45,
                cy + s * 0.28,
                cx - s * 0.35,
                cy - s * 0.32,
                stroke,
                rgb,
                alpha,
            );
        }
        VectorIcon::Mic | VectorIcon::MicOff => {
            canvas.draw_rounded_rect_f(
                cx - s * 0.25,
                cy - s * 0.62,
                s * 0.5,
                s * 0.85,
                s * 0.25,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(cx, cy + s * 0.45, cx, cy + s * 0.72, stroke, rgb, alpha);
            if icon == VectorIcon::MicOff {
                canvas.draw_line_alpha(
                    cx - s * 0.6,
                    cy + s * 0.6,
                    cx + s * 0.6,
                    cy - s * 0.6,
                    stroke,
                    rgb,
                    alpha,
                );
            }
        }
        VectorIcon::NightTint => {
            canvas.draw_circle_alpha(cx - s * 0.08, cy, s * 0.58, stroke, rgb, alpha);
            canvas.fill_circle_alpha(cx + s * 0.3, cy - s * 0.2, s * 0.28, rgb, alpha);
        }
        VectorIcon::LockScreen => {
            let bw = s * 0.95;
            canvas.draw_rounded_rect_f(
                cx - bw * 0.5,
                cy - s * 0.05,
                bw,
                s * 0.72,
                2.0,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_circle_alpha(cx, cy - s * 0.25, s * 0.32, stroke, rgb, alpha);
        }
        VectorIcon::Bell => {
            canvas.draw_rounded_rect_f(
                cx - s * 0.42,
                cy - s * 0.48,
                s * 0.84,
                s * 0.78,
                s * 0.36,
                stroke,
                rgb,
                alpha,
            );
            canvas.draw_line_alpha(
                cx - s * 0.56,
                cy + s * 0.30,
                cx + s * 0.56,
                cy + s * 0.30,
                stroke,
                rgb,
                alpha,
            );
            canvas.fill_circle_alpha(cx, cy + s * 0.48, (s * 0.16).max(1.4), rgb, alpha);
        }
        VectorIcon::ColorPicker
        | VectorIcon::CameraShot
        | VectorIcon::OcrScan
        | VectorIcon::TabTools
        | VectorIcon::QrCode
        | VectorIcon::Search
        | VectorIcon::ImageIcon
        | VectorIcon::Startup => {
            canvas.draw_circle_alpha(cx, cy, s * 0.55, stroke, rgb, alpha);
            canvas.fill_circle_alpha(cx, cy, s * 0.22, rgb, alpha);
        }
    }
}
