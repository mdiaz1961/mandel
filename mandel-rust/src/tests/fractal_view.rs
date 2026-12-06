use super::*;

#[test]
fn accepted_render_repaints_after_a_pan_preview() {
    let mut view = FractalView::new(FractalKind::Mandelbrot);
    view.pan_preview = true;
    view.pan_preview_offset = eframe::egui::vec2(12.0, -4.0);

    view.accept_pan_preview([12.0, -4.0]);

    assert!(!view.pan_preview);
    assert_eq!(view.pan_preview_offset, eframe::egui::Vec2::ZERO);
}

#[test]
fn accepted_render_keeps_drag_motion_that_happened_while_rendering() {
    let mut view = FractalView::new(FractalKind::Mandelbrot);
    view.pan_preview = true;
    view.pan_preview_offset = eframe::egui::vec2(20.0, -10.0);

    view.accept_pan_preview([12.0, -4.0]);

    assert!(view.pan_preview);
    assert_eq!(view.pan_preview_offset, eframe::egui::vec2(8.0, -6.0));
}
