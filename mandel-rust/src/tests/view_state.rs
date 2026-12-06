use super::*;

#[test]
fn initial_mandelbrot_view_has_expected_center_and_scale() {
    let view = ViewState::mandelbrot();
    assert_eq!(view.center_x, -0.5);
    assert_eq!(view.center_x_low, 0.0);
    assert_eq!(view.center_y, 0.0);
    assert_eq!(view.center_y_low, 0.0);
    assert_eq!(view.scale, INITIAL_SCALE);
}

#[test]
fn deep_pan_keeps_sub_ulp_horizontal_and_vertical_motion() {
    let mut view = ViewState {
        center_x: 0.42883621390396764,
        center_x_low: 0.0,
        center_y: -0.23134282255078162,
        center_y_low: 0.0,
        scale: 1e-20,
    };
    let original = view;

    view.pan(egui::vec2(80.0, -30.0));

    let (delta_x, delta_y) = view.center_delta_from(original);
    assert_eq!(view.center_x, original.center_x);
    assert_eq!(view.center_y, original.center_y);
    assert!((delta_x / view.scale + 80.0).abs() < 1e-10);
    assert!((delta_y / view.scale - 30.0).abs() < 1e-10);
}

#[test]
fn zoom_keeps_the_complex_point_under_the_cursor_fixed() {
    let mut view = ViewState::mandelbrot();
    let rect = Rect::from_min_size(Pos2::ZERO, egui::vec2(800.0, 600.0));
    let cursor = Pos2::new(175.0, 420.0);
    let before = view.pixel_to_complex(cursor, rect);
    view.zoom_at(cursor, rect, 0.85);
    let after = view.pixel_to_complex(cursor, rect);
    assert!((before.0 - after.0).abs() < 1e-12);
    assert!((before.1 - after.1).abs() < 1e-12);
}
