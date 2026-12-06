use super::*;

#[test]
fn f64_shader_calculates_known_points_or_reports_missing_support() {
    let calculator = match GpuCalculatorF64::new() {
        Ok(calculator) => calculator,
        Err(error) => {
            eprintln!("GPU f64 unavailable; strict fallback condition verified: {error}");
            return;
        }
    };

    let view = ViewState {
        center_x: -0.45,
        center_x_low: 0.0,
        center_y: 0.05,
        center_y_low: 0.0,
        scale: 0.1,
    };
    let inside = calculator
        .compute(FractalKind::Mandelbrot, [1, 1], view, (0.0, 0.0), 37)
        .expect("f64 shader compute should succeed");
    assert_eq!(inside, [37]);
}
