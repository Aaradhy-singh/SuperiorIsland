pub mod canvas;
pub mod renderer;

pub use canvas::{SkiaCanvas, SkiaFontAtlas};
pub use renderer::{
    ShaderFrameParams, WgpuCompositor, build_frame_params_for_controller, render_controller_bmp,
    render_software_rgba, render_ui_foreground_rgba, write_rgba_as_bmp,
};

#[cfg(test)]
mod tests {
    use super::{
        SkiaFontAtlas, build_frame_params_for_controller, render_controller_bmp,
        render_software_rgba,
    };
    use superior_core::controller::IslandController;
    use superior_core::settings::Settings;
    use superior_core::theme::Theme;

    const SHADER_WGSL_CHECK: &str = include_str!("shader.wgsl");

    #[test]
    fn wgsl_shader_source_contains_all_required_entry_points_and_modes() {
        let src = SHADER_WGSL_CHECK;
        assert!(src.contains("fn vs_main"));
        assert!(src.contains("fn ps_main"));
        assert!(src.contains("fn ps_ui"));
        assert!(src.contains("mode == 6"));
        assert!(src.contains("mode == 7"));
        assert!(src.contains("base_lum >= 0.015"));
    }

    #[test]
    fn software_canvas_renders_liquid_glass_snowfall_and_pitch_dark_collapsed_and_expanded() {
        let mut atlas = SkiaFontAtlas::new();
        for name in ["liquid-glass", "snowfall", "pitch-dark"] {
            let settings = Settings {
                theme: Theme::named(name).unwrap(),
                ..Settings::default()
            };
            let mut ctrl = IslandController::new(settings, Vec::new(), false);

            let (cw, ch, collapsed_rgba) = render_software_rgba(&mut ctrl, &mut atlas, 96);
            assert!(cw > 200 && ch > 40);
            assert_eq!(collapsed_rgba.len(), (cw * ch * 4) as usize);
            assert!(collapsed_rgba.as_chunks::<4>().0.iter().any(|p| p[3] > 0));

            let params = build_frame_params_for_controller(&ctrl, 96, 1.5);
            assert_eq!(params.flags[2], ctrl.settings.theme.effect.shader_index());

            ctrl.set_expanded(true);
            for _ in 0..180 {
                if !ctrl.step_animation(0.016) {
                    break;
                }
            }
            let (ew, eh, expanded_rgba) = render_software_rgba(&mut ctrl, &mut atlas, 144);
            assert_eq!((ew, eh), (780, 492));
            assert_eq!(expanded_rgba.len(), (ew * eh * 4) as usize);
        }

        let bmp = std::env::temp_dir().join("superior_wgpu_selftest.bmp");
        let _ = std::fs::remove_file(&bmp);
        let mut ctrl = IslandController::new(Settings::default(), Vec::new(), false);
        render_controller_bmp(&bmp, &mut ctrl, &mut atlas, 96).unwrap();
        let bytes = std::fs::read(&bmp).unwrap();
        assert_eq!(&bytes[0..2], b"BM");
        let _ = std::fs::remove_file(&bmp);
    }

    #[test]
    fn skia_canvas_clips_text_outside_active_clip_rect() {
        use superior_core::surface::Canvas2d as _;
        let mut atlas = SkiaFontAtlas::new();
        let mut canvas = crate::SkiaCanvas::new(120, 80, 1.0, &mut atlas);
        canvas.push_clip_scale_translate(0.0, 40.0, 120.0, 40.0, 0.0, 0.0, 1.0, 0.0);
        canvas.draw_text("CLIPPED HEADER TEXT", 4, 8, 110, 0xFF_FF_FF, true);
        canvas.pop_clip_translate(0.0);
        let rgba = canvas.into_rgba();
        let top_region_has_alpha = rgba[..(120 * 35 * 4)]
            .as_chunks::<4>()
            .0
            .iter()
            .any(|px| px[3] > 0);
        assert!(
            !top_region_has_alpha,
            "clipped text must not bleed above the clip rect"
        );
    }
}
