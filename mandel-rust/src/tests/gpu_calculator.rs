use super::*;

#[test]
fn compute_shader_matches_known_mandelbrot_and_julia_points() {
    let calculator = match GpuCalculator::new() {
        Ok(calculator) => calculator,
        Err(error) => {
            eprintln!("GPU test skipped; no usable adapter: {error}");
            return;
        }
    };

    let inside_view = ViewState {
        center_x: -0.45,
        center_x_low: 0.0,
        center_y: 0.05,
        center_y_low: 0.0,
        scale: 0.1,
    };
    let inside = calculator
        .compute(FractalKind::Mandelbrot, [1, 1], inside_view, (0.0, 0.0), 37)
        .expect("Mandelbrot compute should succeed");
    assert_eq!(inside, [37]);

    let outside_view = ViewState {
        center_x: 2.05,
        center_x_low: 0.0,
        center_y: 0.05,
        center_y_low: 0.0,
        scale: 0.1,
    };
    let outside = calculator
        .compute(
            FractalKind::Mandelbrot,
            [1, 1],
            outside_view,
            (0.0, 0.0),
            37,
        )
        .expect("Mandelbrot compute should succeed");
    assert!(outside[0] < 37);

    let julia_view = ViewState {
        center_x: -0.05,
        center_x_low: 0.0,
        center_y: 0.05,
        center_y_low: 0.0,
        scale: 0.1,
    };
    let julia = calculator
        .compute(FractalKind::Julia, [1, 1], julia_view, (-0.5, 0.0), 37)
        .expect("Julia compute should succeed");
    assert_eq!(julia, [37]);
}
