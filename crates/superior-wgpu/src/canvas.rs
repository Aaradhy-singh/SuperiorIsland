use fontdue::{Font, FontSettings};
use std::collections::HashMap;
use superior_core::surface::{
    Canvas2d, GradientRoundedSpec, RadialGlowSpec, RoundedBounds, ThumbnailSpec, VectorIcon,
    draw_vector_icon_fallback,
};
use tiny_skia::{
    Color, FillRule, GradientStop, LinearGradient, Mask, Paint, Path, PathBuilder, Pixmap,
    PixmapPaint, Point, RadialGradient, Rect, SpreadMode, Stroke, Transform,
};

const KAPPA: f32 = 0.5522848;

#[derive(Clone, Copy)]
struct CachedGlyph {
    width: usize,
    height: usize,
    xmin: i32,
    ymin: i32,
    advance_width: f32,
    bitmap_offset: usize,
    bitmap_len: usize,
}

pub struct SkiaFontAtlas {
    font: Option<Font>,
    glyph_cache: HashMap<(char, u16), CachedGlyph>,
    bitmap_arena: Vec<u8>,
}

impl Default for SkiaFontAtlas {
    fn default() -> Self {
        Self::new()
    }
}

impl SkiaFontAtlas {
    pub fn new() -> Self {
        let font = load_system_font();
        Self {
            font,
            glyph_cache: HashMap::new(),
            bitmap_arena: Vec::new(),
        }
    }

    fn rasterize_glyph(&mut self, ch: char, size_tenths: u16) -> Option<CachedGlyph> {
        if let Some(cached) = self.glyph_cache.get(&(ch, size_tenths)) {
            return Some(*cached);
        }
        let font = self.font.as_ref()?;
        let px_size = (size_tenths as f32) / 10.0;
        let (metrics, cov) = font.rasterize(ch, px_size);
        if self.bitmap_arena.len().saturating_add(cov.len()) > 4 * 1024 * 1024 {
            self.glyph_cache.clear();
            self.bitmap_arena.clear();
        }
        let offset = self.bitmap_arena.len();
        let len = cov.len();
        self.bitmap_arena.extend_from_slice(&cov);
        let entry = CachedGlyph {
            width: metrics.width,
            height: metrics.height,
            xmin: metrics.xmin,
            ymin: metrics.ymin,
            advance_width: metrics.advance_width,
            bitmap_offset: offset,
            bitmap_len: len,
        };
        self.glyph_cache.insert((ch, size_tenths), entry);
        Some(entry)
    }

    pub fn measure_width(&mut self, text: &str, size_px: f32) -> f32 {
        let size_tenths = (size_px.clamp(6.0, 72.0) * 10.0).round() as u16;
        if self.font.is_some() {
            let mut w = 0.0f32;
            for ch in text.chars() {
                if let Some(g) = self.rasterize_glyph(ch, size_tenths) {
                    w += g.advance_width;
                }
            }
            return w;
        }
        let step = (size_px * 0.56).max(4.0);
        text.chars().count() as f32 * step
    }
}

fn load_system_font() -> Option<Font> {
    let candidates = [
        // Linux standard sans-serif fonts (Ubuntu/Debian/Fedora/Arch/openSUSE)
        "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/dejavu/DejaVuSans.ttf",
        "/usr/share/fonts/TTF/DejaVuSans.ttf",
        "/usr/share/fonts/truetype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/google-noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/truetype/liberation/LiberationSans-Regular.ttf",
        "/usr/share/fonts/liberation-sans/LiberationSans-Regular.ttf",
        "/usr/share/fonts/truetype/ubuntu/Ubuntu-R.ttf",
        "/usr/share/fonts/inter/Inter-Regular.ttf",
        "/usr/share/fonts/google-noto-vf/NotoSans[wght].ttf",
        "/usr/share/fonts/cantarell/Cantarell-Regular.otf",
        "/usr/share/fonts/Adwaita/AdwaitaSans-Regular.ttf",
        "/usr/share/fonts/opentype/noto/NotoSans-Regular.ttf",
        "/usr/share/fonts/TTF/NotoSans-Regular.ttf",
        "/run/current-system/sw/share/X11/fonts/DejaVuSans.ttf",
        // macOS system UI fonts (Ventura / Sonoma / Sequoia)
        "/System/Library/Fonts/SFNS.ttf",
        "/System/Library/Fonts/SFNSRounded.ttf",
        "/System/Library/Fonts/SFNSDisplay.ttf",
        "/System/Library/Fonts/Supplemental/Arial.ttf",
        "/Library/Fonts/Arial.ttf",
        "/System/Library/Fonts/HelveticaNeue.ttc",
        "/System/Library/Fonts/Helvetica.ttc",
        // Windows UI fonts
        r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arial.ttf",
    ];
    for path in candidates {
        if let Ok(bytes) = std::fs::read(path)
            && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
        {
            return Some(font);
        }
    }
    #[cfg(unix)]
    if let Some(font) = discover_unix_sans_font() {
        return Some(font);
    }
    None
}

#[cfg(unix)]
fn discover_unix_sans_font() -> Option<Font> {
    let mut stack = vec![(std::path::PathBuf::from("/usr/share/fonts"), 0usize)];
    let mut visited = 0usize;
    while let Some((dir, depth)) = stack.pop() {
        if depth > 3 || visited > 256 {
            continue;
        }
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            visited += 1;
            if visited > 256 {
                break;
            }
            let p = entry.path();
            if p.is_dir() {
                stack.push((p, depth + 1));
                continue;
            }
            let ext = p.extension().and_then(|e| e.to_str()).unwrap_or("");
            if !matches!(ext, "ttf" | "otf" | "TTF" | "OTF") {
                continue;
            }
            let name = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            if name.contains("mono")
                || name.contains("emoji")
                || name.contains("symbol")
                || name.contains("nerd")
            {
                continue;
            }
            if let Ok(bytes) = std::fs::read(&p)
                && let Ok(font) = Font::from_bytes(bytes, FontSettings::default())
            {
                return Some(font);
            }
        }
    }
    None
}

struct AlphaLayerEntry {
    saved_pixmap: Pixmap,
    opacity: f32,
}

struct ClipEntry {
    mask: Option<Mask>,
    origin_x: f32,
    origin_y: f32,
    scale: f32,
}

pub struct SkiaCanvas<'a> {
    pixmap: Pixmap,
    dpi_scale: f32,
    origin_x: f32,
    origin_y: f32,
    scale: f32,
    atlas: &'a mut SkiaFontAtlas,
    layers: Vec<AlphaLayerEntry>,
    clips: Vec<ClipEntry>,
}

struct TextDrawSpec<'a> {
    text: &'a str,
    x: f32,
    y: f32,
    width: f32,
    size_dip: f32,
    rgb: u32,
    centered: bool,
    height: f32,
}

impl<'a> SkiaCanvas<'a> {
    pub fn new(
        width_px: u32,
        height_px: u32,
        dpi_scale: f32,
        atlas: &'a mut SkiaFontAtlas,
    ) -> Self {
        let w = width_px.max(1);
        let h = height_px.max(1);
        let pixmap = Pixmap::new(w, h).expect("valid pixmap size");
        Self {
            pixmap,
            dpi_scale: dpi_scale.max(0.5),
            origin_x: 0.0,
            origin_y: 0.0,
            scale: 1.0,
            atlas,
            layers: Vec::new(),
            clips: Vec::new(),
        }
    }

    pub fn clear(&mut self) {
        self.pixmap.fill(Color::TRANSPARENT);
    }

    pub fn width(&self) -> u32 {
        self.pixmap.width()
    }

    pub fn height(&self) -> u32 {
        self.pixmap.height()
    }

    /// Returns premultiplied RGBA8 byte buffer (`width * height * 4`).
    pub fn data(&self) -> &[u8] {
        self.pixmap.data()
    }

    pub fn into_rgba(self) -> Vec<u8> {
        self.pixmap.take()
    }

    fn current_transform(&self) -> Transform {
        let s = self.dpi_scale * self.scale;
        Transform::from_scale(s, s).post_translate(
            self.origin_x * self.dpi_scale,
            self.origin_y * self.dpi_scale,
        )
    }

    fn current_mask(&self) -> Option<&Mask> {
        self.clips.iter().rev().find_map(|c| c.mask.as_ref())
    }

    fn color_from_rgb_alpha(rgb: u32, alpha: f32) -> Color {
        let r = ((rgb >> 16) & 0xFF) as u8;
        let g = ((rgb >> 8) & 0xFF) as u8;
        let b = (rgb & 0xFF) as u8;
        let a = (alpha.clamp(0.0, 1.0) * 255.0).round() as u8;
        Color::from_rgba8(r, g, b, a)
    }

    fn build_rounded_rect_path(x: f32, y: f32, w: f32, h: f32, r_in: f32) -> Option<Path> {
        if w <= 0.0 || h <= 0.0 {
            return None;
        }
        let r = r_in.min(w * 0.5).min(h * 0.5).max(0.0);
        if r <= 0.1 {
            return Rect::from_xywh(x, y, w, h).map(PathBuilder::from_rect);
        }
        let k = r * KAPPA;
        let mut pb = PathBuilder::new();
        pb.move_to(x + r, y);
        pb.line_to(x + w - r, y);
        pb.cubic_to(x + w - r + k, y, x + w, y + r - k, x + w, y + r);
        pb.line_to(x + w, y + h - r);
        pb.cubic_to(x + w, y + h - r + k, x + w - r + k, y + h, x + w - r, y + h);
        pb.line_to(x + r, y + h);
        pb.cubic_to(x + r - k, y + h, x, y + h - r + k, x, y + h - r);
        pb.line_to(x, y + r);
        pb.cubic_to(x, y + r - k, x + r - k, y, x + r, y);
        pb.close();
        pb.finish()
    }

    fn draw_text_impl(&mut self, spec: TextDrawSpec<'_>) {
        let TextDrawSpec {
            text,
            x,
            y,
            width,
            size_dip,
            rgb,
            centered,
            height,
        } = spec;
        if text.is_empty() || width <= 1.0 {
            return;
        }
        let total_scale = self.dpi_scale * self.scale;
        let px_size = (size_dip * total_scale).clamp(6.0, 72.0);
        let size_tenths = (px_size * 10.0).round() as u16;
        let text_w_px = self.atlas.measure_width(text, px_size);

        let base_x_px = (self.origin_x * self.dpi_scale)
            + (x * total_scale)
            + if centered {
                ((width * total_scale) - text_w_px) * 0.5
            } else {
                0.0
            };
        let baseline_y_px = (self.origin_y * self.dpi_scale)
            + (y * total_scale)
            + if centered {
                (height * total_scale + px_size * 0.72) * 0.5
            } else {
                px_size * 0.96
            };

        let clip_left = ((self.origin_x * self.dpi_scale) + x * total_scale).floor() as i32;
        let clip_right =
            ((self.origin_x * self.dpi_scale) + (x + width) * total_scale).ceil() as i32;
        let r_col = (rgb >> 16) & 0xFF;
        let g_col = (rgb >> 8) & 0xFF;
        let b_col = rgb & 0xFF;

        let active_mask = self.current_mask().cloned();
        if self.atlas.font.is_some() {
            let mut pen_x = base_x_px;
            for ch in text.chars() {
                let Some(glyph) = self.atlas.rasterize_glyph(ch, size_tenths) else {
                    continue;
                };
                if glyph.width > 0 && glyph.height > 0 {
                    let gx0 = (pen_x + glyph.xmin as f32).round() as i32;
                    let gy0 =
                        (baseline_y_px - glyph.ymin as f32 - glyph.height as f32).round() as i32;
                    let pw = self.pixmap.width() as i32;
                    let ph = self.pixmap.height() as i32;
                    let mask_slice = active_mask.as_ref().map(|m| m.data());
                    let data = self.pixmap.data_mut();
                    let cov = &self.atlas.bitmap_arena
                        [glyph.bitmap_offset..glyph.bitmap_offset + glyph.bitmap_len];

                    for row in 0..glyph.height {
                        let py = gy0 + row as i32;
                        if py < 0 || py >= ph {
                            continue;
                        }
                        for col in 0..glyph.width {
                            let px = gx0 + col as i32;
                            if px < clip_left.max(0) || px >= clip_right.min(pw) {
                                continue;
                            }
                            let mut alpha = cov[row * glyph.width + col] as u32;
                            if let Some(mdata) = mask_slice {
                                let mcov = mdata[(py * pw + px) as usize] as u32;
                                alpha = (alpha * mcov + 127) / 255;
                            }
                            if alpha == 0 {
                                continue;
                            }
                            let idx = ((py * pw + px) * 4) as usize;
                            let inv = 255 - alpha;
                            data[idx] =
                                ((r_col * alpha + data[idx] as u32 * inv + 127) / 255) as u8;
                            data[idx + 1] =
                                ((g_col * alpha + data[idx + 1] as u32 * inv + 127) / 255) as u8;
                            data[idx + 2] =
                                ((b_col * alpha + data[idx + 2] as u32 * inv + 127) / 255) as u8;
                            data[idx + 3] =
                                (alpha + ((data[idx + 3] as u32 * inv + 127) / 255)).min(255) as u8;
                        }
                    }
                }
                pen_x += glyph.advance_width;
            }
            return;
        }

        // Crisp fallback tiny geometric stroke for headless Linux/CI environments lacking system TTFs
        let mut cx = base_x_px.max(clip_left as f32);
        let top_px = baseline_y_px - px_size * 0.72;
        let dot_w = (px_size * 0.14).max(1.0);
        let adv = px_size * 0.52;
        let mut paint = Paint::default();
        paint.set_color(Self::color_from_rgb_alpha(rgb, 0.92));
        for ch in text.chars() {
            if cx + adv > clip_right as f32 {
                break;
            }
            if !ch.is_whitespace()
                && let Some(rect) = Rect::from_xywh(
                    cx,
                    top_px,
                    (adv - dot_w).max(1.5),
                    (px_size * 0.68).max(2.0),
                )
            {
                let mut pb = PathBuilder::new();
                pb.push_rect(rect);
                if let Some(p) = pb.finish() {
                    let stroke = Stroke {
                        width: dot_w,
                        ..Stroke::default()
                    };
                    self.pixmap.stroke_path(
                        &p,
                        &paint,
                        &stroke,
                        Transform::identity(),
                        active_mask.as_ref(),
                    );
                }
            }
            cx += adv;
        }
    }
}

impl Canvas2d for SkiaCanvas<'_> {
    fn origin(&self) -> (f32, f32) {
        (self.origin_x, self.origin_y)
    }

    fn set_origin(&mut self, ox: f32, oy: f32) {
        self.origin_x = ox;
        self.origin_y = oy;
    }

    fn push_alpha_layer(&mut self, opacity: f32, _x: f32, _y: f32, _w: f32, _h: f32) {
        let w = self.pixmap.width();
        let h = self.pixmap.height();
        let temp = Pixmap::new(w, h).expect("valid layer pixmap");
        let saved = std::mem::replace(&mut self.pixmap, temp);
        self.layers.push(AlphaLayerEntry {
            saved_pixmap: saved,
            opacity: opacity.clamp(0.0, 1.0),
        });
    }

    fn pop_alpha_layer(&mut self) {
        if let Some(mut entry) = self.layers.pop() {
            let paint = PixmapPaint {
                opacity: entry.opacity,
                ..PixmapPaint::default()
            };
            entry.saved_pixmap.draw_pixmap(
                0,
                0,
                self.pixmap.as_ref(),
                &paint,
                Transform::identity(),
                None,
            );
            self.pixmap = entry.saved_pixmap;
        }
    }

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
    ) {
        let mut mask = Mask::new(self.pixmap.width(), self.pixmap.height());
        if let Some(m) = mask.as_mut()
            && let Some(rect) = Rect::from_xywh(
                (self.origin_x + x) * self.dpi_scale,
                (self.origin_y + y) * self.dpi_scale,
                w.max(1.0) * self.dpi_scale,
                h.max(1.0) * self.dpi_scale,
            )
        {
            let path = PathBuilder::from_rect(rect);
            m.fill_path(&path, FillRule::Winding, true, Transform::identity());
        }
        let s = scale.clamp(0.5, 1.5);
        self.clips.push(ClipEntry {
            mask,
            origin_x: self.origin_x,
            origin_y: self.origin_y,
            scale: self.scale,
        });
        self.origin_x += cx * (1.0 - s) + slide_dx;
        self.origin_y += cy * (1.0 - s);
        self.scale *= s;
    }

    fn pop_clip_translate(&mut self, _prev_slide_dx: f32) {
        if let Some(prev) = self.clips.pop() {
            self.origin_x = prev.origin_x;
            self.origin_y = prev.origin_y;
            self.scale = prev.scale;
        }
    }

    fn fill_rect_alpha(&mut self, x: f32, y: f32, width: f32, height: f32, rgb: u32, alpha: f32) {
        if width <= 0.0 || height <= 0.0 || alpha <= 0.0 {
            return;
        }
        if let Some(rect) = Rect::from_xywh(x, y, width, height) {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let ts = self.current_transform();
            let path = PathBuilder::from_rect(rect);
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, Some(&mask));
            } else {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, None);
            }
        }
    }

    fn fill_rounded_rect_f(
        &mut self,
        x: f32,
        y: f32,
        width: f32,
        height: f32,
        radius: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if alpha <= 0.0 {
            return;
        }
        if let Some(path) = Self::build_rounded_rect_path(x, y, width, height, radius) {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, Some(&mask));
            } else {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, None);
            }
        }
    }

    fn fill_rounded_gradient_v(&mut self, spec: GradientRoundedSpec) {
        let Some(path) =
            Self::build_rounded_rect_path(spec.x, spec.y, spec.width, spec.height, spec.radius)
        else {
            return;
        };
        let stops = vec![
            GradientStop::new(
                0.0,
                Self::color_from_rgb_alpha(spec.top_rgb, spec.top_alpha),
            ),
            GradientStop::new(
                1.0,
                Self::color_from_rgb_alpha(spec.bottom_rgb, spec.bottom_alpha),
            ),
        ];
        if let Some(shader) = LinearGradient::new(
            Point::from_xy(spec.x, spec.y),
            Point::from_xy(spec.x, spec.y + spec.height),
            stops,
            SpreadMode::Pad,
            Transform::identity(),
        ) {
            let paint = Paint {
                shader,
                anti_alias: true,
                ..Paint::default()
            };
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, Some(&mask));
            } else {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, None);
            }
        }
    }

    fn fill_radial_glow(
        &mut self,
        cx: f32,
        cy: f32,
        rx: f32,
        ry: f32,
        rgb: u32,
        center_alpha: f32,
    ) {
        if rx <= 0.0 || ry <= 0.0 || center_alpha <= 0.0 {
            return;
        }
        let r = rx.max(ry);
        if let Some(path) = PathBuilder::from_circle(cx, cy, r) {
            let stops = vec![
                GradientStop::new(0.0, Self::color_from_rgb_alpha(rgb, center_alpha)),
                GradientStop::new(1.0, Self::color_from_rgb_alpha(rgb, 0.0)),
            ];
            if let Some(shader) = RadialGradient::new(
                Point::from_xy(cx, cy),
                0.0,
                Point::from_xy(cx, cy),
                r,
                stops,
                SpreadMode::Pad,
                Transform::identity(),
            ) {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                let ts = self.current_transform();
                if let Some(mask) = self.current_mask().cloned() {
                    self.pixmap
                        .fill_path(&path, &paint, FillRule::Winding, ts, Some(&mask));
                } else {
                    self.pixmap
                        .fill_path(&path, &paint, FillRule::Winding, ts, None);
                }
            }
        }
    }

    fn fill_radial_glow_in_rounded(&mut self, glow: RadialGlowSpec, clip: RoundedBounds) {
        if let Some(clip_path) =
            Self::build_rounded_rect_path(clip.x, clip.y, clip.width, clip.height, clip.radius)
            && let Some(mut mask) = Mask::new(self.pixmap.width(), self.pixmap.height())
        {
            mask.fill_path(
                &clip_path,
                FillRule::Winding,
                true,
                self.current_transform(),
            );
            let r = glow.rx.max(glow.ry).max(1.0);
            if let Some(path) = PathBuilder::from_circle(glow.cx, glow.cy, r)
                && let Some(shader) = RadialGradient::new(
                    Point::from_xy(glow.cx, glow.cy),
                    0.0,
                    Point::from_xy(glow.cx, glow.cy),
                    r,
                    vec![
                        GradientStop::new(
                            0.0,
                            Self::color_from_rgb_alpha(glow.rgb, glow.center_alpha),
                        ),
                        GradientStop::new(1.0, Self::color_from_rgb_alpha(glow.rgb, 0.0)),
                    ],
                    SpreadMode::Pad,
                    Transform::identity(),
                )
            {
                let paint = Paint {
                    shader,
                    anti_alias: true,
                    ..Paint::default()
                };
                self.pixmap.fill_path(
                    &path,
                    &paint,
                    FillRule::Winding,
                    self.current_transform(),
                    Some(&mask),
                );
            }
        }
    }

    fn draw_text(&mut self, text: &str, x: i32, y: i32, width: i32, rgb: u32, bold: bool) {
        let size = if bold { 12.2 } else { 11.4 };
        self.draw_text_impl(TextDrawSpec {
            text,
            x: x as f32,
            y: y as f32,
            width: width as f32,
            size_dip: size,
            rgb,
            centered: false,
            height: 18.0,
        });
    }

    fn draw_caption(&mut self, text: &str, x: i32, y: i32, width: i32, rgb: u32) {
        self.draw_text_impl(TextDrawSpec {
            text,
            x: x as f32,
            y: y as f32,
            width: width as f32,
            size_dip: 10.2,
            rgb,
            centered: false,
            height: 16.0,
        });
    }

    fn draw_caption_centered(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        rgb: u32,
    ) {
        self.draw_text_impl(TextDrawSpec {
            text,
            x: x as f32,
            y: y as f32,
            width: width as f32,
            size_dip: 9.6,
            rgb,
            centered: true,
            height: height as f32,
        });
    }

    fn draw_centered_text(
        &mut self,
        text: &str,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        rgb: u32,
    ) {
        self.draw_text_impl(TextDrawSpec {
            text,
            x: x as f32,
            y: y as f32,
            width: width as f32,
            size_dip: 11.5,
            rgb,
            centered: true,
            height: height as f32,
        });
    }

    fn draw_bgra_thumbnail(&mut self, spec: ThumbnailSpec<'_>) {
        if spec.img_w == 0
            || spec.img_h == 0
            || spec.bgra_top_down.len() < (spec.img_w * spec.img_h * 4) as usize
        {
            return;
        }
        let Some(mut src) = Pixmap::new(spec.img_w, spec.img_h) else {
            return;
        };
        let dst = src.data_mut();
        for (idx, px) in spec.bgra_top_down[..(spec.img_w * spec.img_h * 4) as usize]
            .as_chunks::<4>()
            .0
            .iter()
            .enumerate()
        {
            let o = idx * 4;
            dst[o] = px[2];
            dst[o + 1] = px[1];
            dst[o + 2] = px[0];
            dst[o + 3] = px[3];
        }
        let sx = (spec.width as f32 / spec.img_w as f32) * self.dpi_scale * self.scale;
        let sy = (spec.height as f32 / spec.img_h as f32) * self.dpi_scale * self.scale;
        let ts = Transform::from_scale(sx, sy).post_translate(
            (self.origin_x + spec.x as f32) * self.dpi_scale,
            (self.origin_y + spec.y as f32) * self.dpi_scale,
        );
        let mask = self.current_mask().cloned();
        self.pixmap.draw_pixmap(
            0,
            0,
            src.as_ref(),
            &PixmapPaint::default(),
            ts,
            mask.as_ref(),
        );
    }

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
    ) {
        if alpha <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        let inset = stroke_width * 0.5;
        if let Some(path) = Self::build_rounded_rect_path(
            x + inset,
            y + inset,
            width - stroke_width,
            height - stroke_width,
            radius,
        ) {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let stroke = Stroke {
                width: stroke_width,
                ..Stroke::default()
            };
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .stroke_path(&path, &paint, &stroke, ts, Some(&mask));
            } else {
                self.pixmap.stroke_path(&path, &paint, &stroke, ts, None);
            }
        }
    }

    fn fill_circle_alpha(&mut self, cx: f32, cy: f32, radius: f32, rgb: u32, alpha: f32) {
        if radius <= 0.0 || alpha <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, Some(&mask));
            } else {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, None);
            }
        }
    }

    fn draw_line_alpha(
        &mut self,
        x1: f32,
        y1: f32,
        x2: f32,
        y2: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if alpha <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(x1, y1);
        pb.line_to(x2, y2);
        if let Some(path) = pb.finish() {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let stroke = Stroke {
                width: stroke_width.max(0.8),
                ..Stroke::default()
            };
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .stroke_path(&path, &paint, &stroke, ts, Some(&mask));
            } else {
                self.pixmap.stroke_path(&path, &paint, &stroke, ts, None);
            }
        }
    }

    fn draw_circle_alpha(
        &mut self,
        cx: f32,
        cy: f32,
        radius: f32,
        stroke_width: f32,
        rgb: u32,
        alpha: f32,
    ) {
        if radius <= 0.0 || alpha <= 0.0 || stroke_width <= 0.0 {
            return;
        }
        if let Some(path) = PathBuilder::from_circle(cx, cy, radius) {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let stroke = Stroke {
                width: stroke_width,
                ..Stroke::default()
            };
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .stroke_path(&path, &paint, &stroke, ts, Some(&mask));
            } else {
                self.pixmap.stroke_path(&path, &paint, &stroke, ts, None);
            }
        }
    }

    fn fill_triangle(&mut self, pts: [(f32, f32); 3], rgb: u32, alpha: f32) {
        if alpha <= 0.0 {
            return;
        }
        let mut pb = PathBuilder::new();
        pb.move_to(pts[0].0, pts[0].1);
        pb.line_to(pts[1].0, pts[1].1);
        pb.line_to(pts[2].0, pts[2].1);
        pb.close();
        if let Some(path) = pb.finish() {
            let mut paint = Paint {
                anti_alias: true,
                ..Paint::default()
            };
            paint.set_color(Self::color_from_rgb_alpha(rgb, alpha));
            let ts = self.current_transform();
            if let Some(mask) = self.current_mask().cloned() {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, Some(&mask));
            } else {
                self.pixmap
                    .fill_path(&path, &paint, FillRule::Winding, ts, None);
            }
        }
    }

    fn draw_icon(&mut self, icon: VectorIcon, cx: f32, cy: f32, size: f32, rgb: u32, alpha: f32) {
        draw_vector_icon_fallback(self, icon, cx, cy, size, rgb, alpha);
    }
}
